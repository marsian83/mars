use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::Context;
use anyhow::bail;
use mars_install_proto::Availability;
use mars_install_proto::DiskEffect;
use mars_install_proto::Refusal;
use mars_install_proto::UnfinishedInstall;
use rustix::process::DumpableBehavior;

use super::disk_swap::active_disk_swap;
use super::install_log::InstallLog;
use super::install_log::described;
use super::live_paths::LivePaths;
use super::live_steps::LiveContext;
use super::live_steps::LiveSteps;
use super::one_shot::run_to_end;
use super::unfinished;
use super::write_access;
use crate::answers::AnswerRules;
use crate::catalog::CatalogSources;
use crate::catalog::SCHEMES;
use crate::catalog::WALLPAPERS;
use crate::catalog::read_themes;
use crate::scan;

const PROC_SWAPS: &str = "/proc/swaps";
const PROC_CMDLINE: &str = "/proc/cmdline";
const ISO_BUILD_PARAMETER: &str = "archisosearchuuid=";

pub struct Live {
    pub steps: LiveSteps,
    pub rules: AnswerRules,
    pub unfinished: Option<UnfinishedInstall>,
}

pub fn start() -> anyhow::Result<Live> {
    let swaps = fs::read_to_string(PROC_SWAPS).context("reading the active swap")?;
    if let Some(swap) = active_disk_swap(&swaps) {
        bail!("swap on {swap} is on; the installer doesn't start while a disk holds swap");
    }
    rustix::process::set_dumpable_behavior(DumpableBehavior::NotDumpable)
        .context("keeping the engine's memory out of core dumps")?;
    let rules = answer_rules()?;
    let cmdline = fs::read_to_string(PROC_CMDLINE).context("reading the kernel command line")?;
    let iso_build = iso_build(&cmdline)
        .with_context(|| format!("the kernel command line names no {ISO_BUILD_PARAMETER}"))?;
    let paths = LivePaths::live();
    fs::create_dir_all(&paths.work).with_context(|| format!("making {}", paths.work.display()))?;
    let log = InstallLog::create(&paths.install_log)
        .with_context(|| format!("making {}", paths.install_log.display()))?;
    log.line(&format!("the engine starts on ISO build {iso_build}"));
    let mut steps = LiveSteps::new(paths, iso_build.to_owned(), log, None);
    let (found, held) = run_to_end(async {
        let found = unfinished::find(&steps.ctx, &steps.log).await;
        let held = hold_disks_read_only(&steps.ctx, &steps.log).await;
        (found, held)
    })?;
    steps.ctx.system.held_read_only = held;
    *steps.found.get_mut() = found.found;
    Ok(Live {
        steps,
        rules,
        unfinished: found.offered,
    })
}

fn answer_rules() -> anyhow::Result<AnswerRules> {
    let themes = read_themes(Path::new(SCHEMES), Path::new(WALLPAPERS))
        .with_context(|| format!("reading the themes in {SCHEMES}"))?;
    Ok(CatalogSources::default().answer_rules(themes)?)
}

fn iso_build(cmdline: &str) -> Option<&str> {
    cmdline
        .split_whitespace()
        .find_map(|word| word.strip_prefix(ISO_BUILD_PARAMETER))
        .filter(|build| !build.is_empty())
}

async fn hold_disks_read_only(ctx: &LiveContext, log: &InstallLog) -> BTreeSet<String> {
    let mut held = BTreeSet::new();
    let scanned = match scan::scan(&ctx.runner, &ctx.devices, &ctx.system).await {
        Ok(scanned) => scanned,
        Err(error) => {
            log.line(&format!("no disk made read-only: {error}"));
            return held;
        }
    };
    for disk in scanned
        .disks
        .iter()
        .filter(|disk| !in_use(&disk.view.whole))
    {
        let mut devices = vec![disk.view.path.as_str()];
        devices.extend(
            disk.view
                .partitions
                .iter()
                .map(|partition| partition.path.as_str()),
        );
        match write_access::made_read_only(ctx, &devices, &DiskEffect::Untouched).await {
            Ok(switched) => held.extend(switched),
            Err(error) => log.line(&format!(
                "{} stays writable: {}",
                disk.view.path,
                described(&error)
            )),
        }
    }
    held
}

fn in_use(whole: &Availability) -> bool {
    matches!(
        whole,
        Availability::Refused {
            why: Refusal::Mounted { .. }
                | Refusal::SwapOn { .. }
                | Refusal::Held { .. }
                | Refusal::Busy { .. }
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_iso_build_is_the_search_uuid() {
        let cmdline = "initrd=\\arch\\boot\\x86_64\\initramfs-linux.img archisobasedir=mars archisosearchuuid=2026-12-10-17-03-00-00 quiet\n";
        assert_eq!(iso_build(cmdline), Some("2026-12-10-17-03-00-00"));
        assert_eq!(iso_build("quiet splash"), None);
        assert_eq!(iso_build("archisosearchuuid= quiet"), None);
    }

    #[test]
    fn a_disk_in_use_keeps_its_write_access() {
        let mounted = Availability::Refused {
            why: Refusal::Mounted {
                device: "/dev/sdb1".to_owned(),
                at: "/run/media".to_owned(),
            },
        };
        assert!(in_use(&mounted));
        assert!(!in_use(&Availability::Available));
        assert!(!in_use(&Availability::Refused {
            why: Refusal::SharedId
        }));
    }
}
