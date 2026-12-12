use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use mars_install_proto::Machine as ScannedMachine;
use mars_install_proto::Request;

use super::install::INSTALL_LIMIT;
use crate::engine::Autopilot;
use crate::engine::EngineSession;
use crate::engine::Stop;
use crate::fixtures::BuiltFixture;
use crate::fixtures::disk_paths;
use crate::fixtures::run_prepared;
use crate::fixtures::script_with_disks;
use crate::guest::Agent;
use crate::matrix::DiskSpec;
use crate::matrix::FirmwareKind;
use crate::matrix::FixtureSpec;
use crate::matrix::MachineOptions;
use crate::qemu::AttachedDisk;
use crate::qemu::BootFrom;
use crate::qemu::ImageFormat;
use crate::qemu::LiveIso;
use crate::qemu::Machine;
use crate::qemu::MachineSpec;
use crate::qemu::StickRecipe;
use crate::qemu::copy_empty_vars;
use crate::qemu::create_image;
use crate::qemu::create_overlay;
use crate::qemu::enroll_microsoft_keys;
use crate::qemu::enroll_mok;
use crate::qemu::file_copy_stick;
use crate::qemu::file_sha256;
use crate::qemu::firmware_boot_credentials;
use crate::qemu::installed_check_credentials;
use crate::qemu::tampered_medium;
use crate::qemu::turn_secure_boot_off;
use crate::qemu::ventoy_stick;
use crate::report::Timings;
use crate::workspace::Workspace;

pub(crate) const AGENT_WAIT: Duration = Duration::from_mins(10);
const ENGINE_WAIT: Duration = Duration::from_mins(5);
const SCAN_WAIT: Duration = Duration::from_mins(10);
const POWER_OFF_WAIT: Duration = Duration::from_mins(3);
const QUICK_COMMAND: Duration = Duration::from_secs(30);
const GUEST_INSTALL_LOG: &str = "/run/mars-install/engine/install.log";
const ENGINE_READY_TOOL: &str = "/usr/lib/mars-vmtest/engine-ready";
const TPM_STATE: &str = "tpm";
const MOK_CERTIFICATE: &str = "mok.cer";
const TAMPERED_MEDIUM: &str = "medium.qcow2";
const STICK_VARS: &str = "vars.fd";
const STICK_LIMIT: Duration = Duration::from_mins(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BootKind {
    Live,
    Firmware,
    Disks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scan {
    AsBooted,
    Fresh,
}

pub(crate) struct CaseRun<'run> {
    pub(crate) workspace: &'run Workspace,
    pub(crate) fixture: &'run BuiltFixture,
    pub(crate) logs: PathBuf,
    pub(crate) timings: Timings,
    live: &'run LiveIso,
    firmware: FirmwareKind,
    vars: PathBuf,
    images: Vec<PathBuf>,
    medium_image: Option<PathBuf>,
    boots: u32,
}

pub(crate) struct LiveSession {
    pub(crate) machine: Machine,
    pub(crate) agent: Agent,
    pub(crate) engine: EngineSession,
    pub(crate) paths: BTreeMap<String, String>,
}

impl<'run> CaseRun<'run> {
    pub(crate) fn new(
        workspace: &'run Workspace,
        live: &'run LiveIso,
        fixture: &'run BuiltFixture,
        logs: PathBuf,
    ) -> anyhow::Result<Self> {
        fs::create_dir_all(&logs)?;
        let images = fixture
            .spec
            .disks
            .iter()
            .map(|disk| {
                let overlay = logs.join(format!("disk-{}.qcow2", disk.name));
                create_overlay(&fixture.image(disk), ImageFormat::Qcow2, &overlay)?;
                Ok(overlay)
            })
            .collect::<anyhow::Result<Vec<PathBuf>>>()?;
        let vars = logs.join("vars.fd");
        fs::copy(fixture.vars(), &vars).context("copying the fixture's firmware variables")?;
        Ok(Self {
            workspace,
            fixture,
            logs,
            timings: Timings::default(),
            live,
            firmware: fixture.spec.firmware,
            vars,
            images,
            medium_image: None,
            boots: 0,
        })
    }

    pub(crate) fn disk(&self, name: &str) -> anyhow::Result<&'run DiskSpec> {
        self.fixture
            .spec
            .disk(name)
            .with_context(|| format!("fixture {} has no disk {name}", self.fixture.name))
    }

    pub(crate) fn boot_live(&mut self, options: &MachineOptions) -> anyhow::Result<Machine> {
        self.boot(BootKind::Live, options)
    }

    pub(crate) fn boot_disks(&mut self, options: &MachineOptions) -> anyhow::Result<Machine> {
        self.boot(BootKind::Disks, options)
    }

    pub(crate) fn boot_firmware(&mut self, options: &MachineOptions) -> anyhow::Result<Machine> {
        self.boot(BootKind::Firmware, options)
    }

    pub(crate) fn enroll_microsoft_keys(&mut self) -> anyhow::Result<()> {
        enroll_microsoft_keys(&self.vars)?;
        self.firmware = FirmwareKind::SetupMode;
        Ok(())
    }

    pub(crate) fn enroll_mok_from_medium(&mut self) -> anyhow::Result<()> {
        let certificate = self.logs.join(MOK_CERTIFICATE);
        fs::write(&certificate, self.live.iso_file(MOK_CERTIFICATE)?)
            .with_context(|| format!("writing {}", certificate.display()))?;
        enroll_mok(&self.vars, &certificate)
    }

    pub(crate) fn turn_secure_boot_off(&mut self) -> anyhow::Result<()> {
        turn_secure_boot_off(&self.vars)
    }

    pub(crate) fn tamper_boot_image(&mut self) -> anyhow::Result<()> {
        let overlay = self.logs.join(TAMPERED_MEDIUM);
        tampered_medium(self.live, &overlay)?;
        self.medium_image = Some(overlay);
        Ok(())
    }

    pub(crate) fn make_ventoy_stick(&mut self, release: &Path) -> anyhow::Result<()> {
        let iso_sha256 = file_sha256(&self.live.iso)?;
        let tarball =
            fs::read(release).with_context(|| format!("reading {}", release.display()))?;
        self.make_stick(ventoy_stick(self.iso_bytes()?, &iso_sha256, tarball))
    }

    pub(crate) fn make_file_copy_stick(&mut self) -> anyhow::Result<()> {
        self.make_stick(file_copy_stick(self.iso_bytes()?))
    }

    fn iso_bytes(&self) -> anyhow::Result<u64> {
        Ok(fs::metadata(&self.live.iso)
            .with_context(|| format!("reading {}", self.live.iso.display()))?
            .len())
    }

    fn make_stick(&mut self, recipe: StickRecipe) -> anyhow::Result<()> {
        let stick = self.logs.join(format!("{}.qcow2", recipe.name));
        create_image(&stick, &recipe.disk.size)?;
        let logs = self.logs.join(format!("00-{}", recipe.name));
        fs::create_dir_all(&logs)?;
        let vars = logs.join(STICK_VARS);
        copy_empty_vars(&vars)?;
        let spec = FixtureSpec {
            disks: vec![recipe.disk],
            script: None,
            env: BTreeMap::new(),
            firmware: FirmwareKind::Plain,
            standins: Vec::new(),
            neighbours: BTreeMap::new(),
        };
        let disks = [AttachedDisk {
            spec: &spec.disks[0],
            image: stick.clone(),
        }];
        let options = MachineOptions::default();
        let machine_spec = MachineSpec {
            logs: &logs,
            firmware: FirmwareKind::Plain,
            vars: &vars,
            disks: &disks,
            boot: BootFrom::Live { iso: self.live },
            options: &options,
        };
        self.medium_image = Some(stick);
        let mut machine = Machine::start(&machine_spec, &self.workspace.sockets)?;
        let mut agent = machine.agent(AGENT_WAIT)?;
        let paths = disk_paths(&mut agent, &spec)?;
        let script = script_with_disks(&spec, &paths, &recipe.script);
        let ran = agent.run(&script, &recipe.input, STICK_LIMIT)?;
        fs::write(logs.join("stick.out"), &ran.stdout)?;
        fs::write(logs.join("stick.err"), &ran.stderr)?;
        if !ran.succeeded() {
            anyhow::bail!(
                "making the {} stick ended with {:?}:\n{}",
                recipe.name,
                ran.exit,
                ran.stderr_tail()
            );
        }
        agent.output("systemctl poweroff --no-block", Duration::from_secs(30))?;
        if !machine.wait_for_exit(POWER_OFF_WAIT)? {
            anyhow::bail!(
                "the machine making the {} stick didn't power off within {POWER_OFF_WAIT:?}",
                recipe.name
            );
        }
        fs::remove_file(&vars).with_context(|| format!("removing {}", vars.display()))?;
        self.timings.mark("stick", machine.started());
        Ok(())
    }

    pub(crate) fn discard_disks(&self) -> anyhow::Result<()> {
        for file in self
            .images
            .iter()
            .chain([&self.vars])
            .chain(&self.medium_image)
        {
            unless_missing(fs::remove_file(file))
                .with_context(|| format!("removing {}", file.display()))?;
        }
        let tpm = self.vars.with_file_name(TPM_STATE);
        unless_missing(fs::remove_dir_all(&tpm))
            .with_context(|| format!("removing {}", tpm.display()))?;
        Ok(())
    }

    pub(crate) fn open_live(
        &mut self,
        options: &MachineOptions,
        prepare: &[String],
    ) -> anyhow::Result<LiveSession> {
        let machine = self.boot_live(options)?;
        let mut agent = machine.agent(AGENT_WAIT)?;
        let paths = disk_paths(&mut agent, &self.fixture.spec)?;
        run_prepared(
            &mut agent,
            &self.workspace.source,
            prepare,
            &self.fixture.spec,
            &paths,
        )?;
        agent.output(ENGINE_READY_TOOL, ENGINE_WAIT)?;
        let engine = EngineSession::open(&machine.engine_socket(), ENGINE_WAIT)?;
        self.timings.mark("boot_to_engine", machine.started());
        Ok(LiveSession {
            machine,
            agent,
            engine,
            paths,
        })
    }

    fn boot(&mut self, kind: BootKind, options: &MachineOptions) -> anyhow::Result<Machine> {
        self.boots += 1;
        let label = match kind {
            BootKind::Live => "live",
            BootKind::Firmware => "firmware",
            BootKind::Disks => "disks",
        };
        let logs = self.logs.join(format!("{:02}-{label}", self.boots));
        fs::create_dir_all(&logs)?;
        let credentials = match kind {
            BootKind::Live => Vec::new(),
            BootKind::Firmware => firmware_boot_credentials(&self.workspace.source, &logs)?,
            BootKind::Disks => installed_check_credentials(&self.workspace.source, &logs)?,
        };
        let boot = match kind {
            BootKind::Live => BootFrom::Live { iso: self.live },
            BootKind::Firmware => BootFrom::Firmware {
                iso: self.live,
                medium_image: self.medium_image.as_deref(),
                credentials: &credentials,
            },
            BootKind::Disks => BootFrom::Disks {
                credentials: &credentials,
            },
        };
        let disks: Vec<AttachedDisk<'_>> = self
            .fixture
            .spec
            .disks
            .iter()
            .zip(&self.images)
            .map(|(spec, image)| AttachedDisk {
                spec,
                image: image.clone(),
            })
            .collect();
        let spec = MachineSpec {
            logs: &logs,
            firmware: self.firmware,
            vars: &self.vars,
            disks: &disks,
            boot,
            options,
        };
        Machine::start(&spec, &self.workspace.sockets)
    }
}

fn unless_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

impl LiveSession {
    pub(crate) fn scan(&mut self, scan: Scan) -> anyhow::Result<ScannedMachine> {
        self.engine
            .wait_for(SCAN_WAIT, "the scan", |session| session.scan.is_some())?;
        if scan == Scan::Fresh {
            self.engine.scan = None;
            self.engine.expect_taken(Request::Rescan, "rescan")?;
            self.engine
                .wait_for(SCAN_WAIT, "the scan", |session| session.scan.is_some())?;
        }
        self.engine.scan.clone().context("the engine sent no scan")
    }

    pub(crate) fn drive_install(
        &mut self,
        mut autopilot: Autopilot<'_>,
        kept: &Path,
    ) -> anyhow::Result<Stop> {
        let stop = autopilot.drive(&mut self.engine, INSTALL_LIMIT, &mut |_| Ok(false));
        let log = self
            .agent
            .output(&format!("cat {GUEST_INSTALL_LOG}"), QUICK_COMMAND)
            .unwrap_or_else(|error| format!("the guest's install log wasn't read: {error:#}\n"));
        let kept_log = fs::write(kept, log)
            .with_context(|| format!("couldn't keep the install log at {}", kept.display()));
        let stop = stop?;
        kept_log?;
        Ok(stop)
    }

    pub(crate) fn power_off(mut self) -> anyhow::Result<()> {
        self.agent
            .output("systemctl poweroff --no-block", QUICK_COMMAND)?;
        if !self.machine.wait_for_exit(POWER_OFF_WAIT)? {
            anyhow::bail!("the live system didn't power off within {POWER_OFF_WAIT:?}");
        }
        Ok(())
    }
}
