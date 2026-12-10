mod guest_script;

use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use anyhow::Context;

pub(crate) use guest_script::disk_paths;
pub(crate) use guest_script::run_prepared;
use guest_script::script_with_disks;

use crate::guest::Agent;
use crate::guest::DiskRequest;
use crate::guest::FileCheck;
use crate::guest::Snapshot;
use crate::guest::standin;
use crate::hex;
use crate::matrix::DiskSpec;
use crate::matrix::FixtureSpec;
use crate::matrix::MachineOptions;
use crate::qemu::AttachedDisk;
use crate::qemu::BootFrom;
use crate::qemu::LiveIso;
use crate::qemu::Machine;
use crate::qemu::MachineSpec;
use crate::qemu::copy_empty_vars;
use crate::workspace::Workspace;

const FIXTURE_DIR: &str = "fixtures";
const LIBRARY: &str = "lib.sh";
const SNAPSHOT_TOOL: &str = "guest/usr/lib/mars-vmtest/snapshot";
const SNAPSHOT_FILE: &str = "snapshot.json";
const VARS_FILE: &str = "vars.fd";
const KEY_CHARACTERS: usize = 16;
const AGENT_WAIT: Duration = Duration::from_secs(600);
const BUILD_LIMIT: Duration = Duration::from_secs(3 * 3600);
const POWER_OFF_WAIT: Duration = Duration::from_secs(180);
const STANDIN_DIR: &str = "/run/mars-vmtest";

pub(crate) struct BuiltFixture {
    pub(crate) name: String,
    pub(crate) spec: FixtureSpec,
    pub(crate) dir: PathBuf,
    pub(crate) before: Snapshot,
}

impl BuiltFixture {
    pub(crate) fn image(&self, disk: &DiskSpec) -> PathBuf {
        image_in(&self.dir, disk)
    }

    pub(crate) fn vars(&self) -> PathBuf {
        self.dir.join(VARS_FILE)
    }
}

pub(crate) fn ensure(
    workspace: &Workspace,
    live: &LiveIso,
    name: &str,
    spec: &FixtureSpec,
) -> anyhow::Result<BuiltFixture> {
    let source = workspace.source.join(FIXTURE_DIR);
    let script = match &spec.script {
        Some(file) => read(&source.join(file))?,
        None => String::new(),
    };
    let library = read(&source.join(LIBRARY))?;
    let snapshot_tool = read(&workspace.source.join(SNAPSHOT_TOOL))?;
    let key = hex::sha256(&[
        &serde_json::to_vec(spec)?,
        library.as_bytes(),
        script.as_bytes(),
        snapshot_tool.as_bytes(),
    ]);
    let dir = workspace
        .cache
        .join(FIXTURE_DIR)
        .join(format!("{name}-{}", &key[..KEY_CHARACTERS]));
    if !dir.join(SNAPSHOT_FILE).exists() {
        let partial = dir.with_extension("partial");
        if partial.exists() {
            fs::remove_dir_all(&partial)?;
        }
        fs::create_dir_all(&partial)?;
        let body = format!("{library}\n{script}");
        build(workspace, live, spec, &partial, &body)
            .with_context(|| format!("building fixture {name} (logs in {})", partial.display()))?;
        fs::rename(&partial, &dir)?;
    }
    let before: Snapshot = serde_json::from_str(&read(&dir.join(SNAPSHOT_FILE))?)?;
    Ok(BuiltFixture {
        name: name.to_owned(),
        spec: spec.clone(),
        dir,
        before,
    })
}

fn build(
    workspace: &Workspace,
    live: &LiveIso,
    spec: &FixtureSpec,
    dir: &Path,
    body: &str,
) -> anyhow::Result<()> {
    for disk in &spec.disks {
        create_image(&image_in(dir, disk), &disk.size)?;
    }
    let vars = dir.join(VARS_FILE);
    copy_empty_vars(&vars)?;
    let disks: Vec<AttachedDisk<'_>> = spec
        .disks
        .iter()
        .map(|disk| AttachedDisk {
            spec: disk,
            image: image_in(dir, disk),
        })
        .collect();
    let options = MachineOptions::default();
    let logs = dir.join("logs");
    let machine_spec = MachineSpec {
        logs: &logs,
        firmware: spec.firmware,
        vars: &vars,
        disks: &disks,
        boot: BootFrom::Live { iso: live },
        options: &options,
    };
    let mut machine = Machine::start(&machine_spec, &workspace.sockets)?;
    let mut agent = machine.agent(AGENT_WAIT)?;
    let paths = disk_paths(&mut agent, spec)?;
    place_standins(&mut agent, spec)?;
    let ran = agent.run(&script_with_disks(spec, &paths, body), &[], BUILD_LIMIT)?;
    fs::write(logs.join("build.out"), &ran.stdout)?;
    fs::write(logs.join("build.err"), &ran.stderr)?;
    if !ran.succeeded() {
        anyhow::bail!(
            "the fixture script ended with {:?}:\n{}",
            ran.exit,
            ran.stderr_tail()
        );
    }
    let requests: Vec<DiskRequest> = spec
        .disks
        .iter()
        .map(|disk| DiskRequest {
            serial: disk.serial(),
            whole: true,
        })
        .collect();
    let snapshot = Snapshot::take(&mut agent, &requests, FileCheck::Skip)?;
    agent.output("systemctl poweroff --no-block", Duration::from_secs(30))?;
    if !machine.wait_for_exit(POWER_OFF_WAIT)? {
        anyhow::bail!("the fixture machine didn't power off within {POWER_OFF_WAIT:?}");
    }
    fs::write(
        dir.join(SNAPSHOT_FILE),
        serde_json::to_vec_pretty(&snapshot)?,
    )?;
    Ok(())
}

fn place_standins(agent: &mut Agent, spec: &FixtureSpec) -> anyhow::Result<()> {
    for name in &spec.standins {
        let script = format!("install -D -m 0644 /dev/stdin {STANDIN_DIR}/standin-{name}.efi");
        let ran = agent.run(&script, &standin(name), Duration::from_secs(30))?;
        if !ran.succeeded() {
            anyhow::bail!("placing stand-in {name}: {}", ran.stderr_tail());
        }
    }
    Ok(())
}

pub(crate) fn standin_path(name: &str) -> String {
    format!("{STANDIN_DIR}/standin-{name}.efi")
}

pub(crate) fn create_overlay(base: &Path, overlay: &Path) -> anyhow::Result<()> {
    let mut command = Command::new("qemu-img");
    command
        .args(["create", "-q", "-f", "qcow2", "-F", "qcow2", "-b"])
        .arg(base)
        .arg(overlay);
    run_tool(&mut command)
}

fn create_image(path: &Path, size: &str) -> anyhow::Result<()> {
    let mut command = Command::new("qemu-img");
    command
        .args(["create", "-q", "-f", "qcow2"])
        .arg(path)
        .arg(size);
    run_tool(&mut command)
}

fn run_tool(command: &mut Command) -> anyhow::Result<()> {
    let output = command
        .output()
        .with_context(|| format!("running {command:?}"))?;
    if !output.status.success() {
        anyhow::bail!(
            "{command:?}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

fn image_in(dir: &Path, disk: &DiskSpec) -> PathBuf {
    dir.join(format!("disk-{}.qcow2", disk.name))
}

fn read(path: &Path) -> anyhow::Result<String> {
    fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
}
