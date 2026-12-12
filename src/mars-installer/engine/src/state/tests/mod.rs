mod confirm;
mod flow;
mod handover;
mod keys;
mod log_targets;
mod repair;
mod shrink_checks;
mod survey;
mod validity;

use std::collections::BTreeMap;

use mars_install_proto::Answer;
use mars_install_proto::Availability;
use mars_install_proto::CatalogKeyboard;
use mars_install_proto::CatalogTheme;
use mars_install_proto::CatalogZone;
use mars_install_proto::Contents;
use mars_install_proto::Disk;
use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::ErrorCode;
use mars_install_proto::Firmware;
use mars_install_proto::FoundMars;
use mars_install_proto::Machine;
use mars_install_proto::Partition;
use mars_install_proto::PartitionRole;
use mars_install_proto::Phase;
use mars_install_proto::Plan;
use mars_install_proto::PlanBody;
use mars_install_proto::PlanKind;
use mars_install_proto::PlannedPartition;
use mars_install_proto::RepairAction;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;
use mars_install_proto::Step;
use mars_install_proto::Transport;
use mars_install_proto::TypedWord;
use mars_install_proto::UnfinishedInstall;

use super::Command;
use super::Confirmation;
use super::ConnId;
use super::Effect;
use super::Event;
use super::Install;
use super::Job;
use super::PassphraseCheck;
use super::PlanRequest;
use super::Requester;
use super::RunId;
use super::effect::JobGroup;
use super::effect::StepNews;
use crate::answers::AnswerRules;
use crate::answers::TypableSet;
use crate::steps::StepError;

const ALICE: ConnId = ConnId(1);
const TB: u64 = 1_000_204_886_016;
const DIGEST: &str = "digest-of-the-reviewed-plan";

struct Driver {
    install: Install,
    requests: u64,
}

fn answer_rules() -> AnswerRules {
    let keyboard = |layout: &str, name: &str| CatalogKeyboard {
        layout: layout.to_owned(),
        variant: String::new(),
        name: name.to_owned(),
        console_keymap: layout.to_owned(),
    };
    AnswerRules {
        keyboards: vec![keyboard("us", "English (US)"), keyboard("de", "German")],
        zones: vec![CatalogZone {
            id: "Europe/Berlin".to_owned(),
            country_code: "DE".to_owned(),
        }],
        locales: vec!["en_US.UTF-8".to_owned()],
        themes: vec![CatalogTheme {
            id: "mars".to_owned(),
            name: "Mars".to_owned(),
            dark: true,
            colors: BTreeMap::from([("bg".to_owned(), "#121212".to_owned())]),
            wallpaper: None,
        }],
    }
}

impl Driver {
    fn booting() -> Self {
        Self::starting_with(None)
    }

    fn starting_with(unfinished: Option<UnfinishedInstall>) -> Self {
        let mut driver = Self::with_unchecked_medium(unfinished);
        driver.event(Event::MediumChecked { result: Ok(()) });
        driver
    }

    fn with_unchecked_medium(unfinished: Option<UnfinishedInstall>) -> Self {
        let mut install = Install::new(answer_rules(), unfinished);
        install.start();
        Self {
            install,
            requests: 0,
        }
    }

    fn requester(&self) -> Requester {
        Requester {
            conn: ALICE,
            id: self.requests,
        }
    }

    fn send(&mut self, command: Command) -> Vec<Effect> {
        self.requests += 1;
        let requester = self.requester();
        self.install.handle(requester, command)
    }

    fn event(&mut self, event: Event) -> Vec<Effect> {
        self.install.on_event(event)
    }

    fn phase(&self) -> Phase {
        self.install.phase
    }

    fn run(&self) -> RunId {
        self.install.work.as_ref().unwrap().run
    }

    fn step(&mut self, step: Step, news: StepNews) -> Vec<Effect> {
        let run = self.run();
        self.event(Event::Step { run, step, news })
    }

    fn steps_pass(&mut self, steps: &[Step]) -> Vec<Effect> {
        let mut effects = Vec::new();
        for step in steps {
            effects.extend(self.step(*step, StepNews::Started));
            effects.extend(self.step(*step, StepNews::Done));
        }
        effects
    }

    fn work_ends(&mut self) {
        while self.install.work_jobs > 0 {
            self.event(Event::JobEnded {
                group: JobGroup::InstallWork,
            });
        }
    }

    fn scanned_with(mut self, machine: Machine) -> Self {
        self.event(Event::Scanned {
            requester: None,
            result: Ok(machine),
        });
        self
    }

    fn scanning() -> Self {
        Self::booting().scanned_with(machine(Vec::new()))
    }

    fn planned(mut self, encrypt: bool) -> Self {
        let request = PlanRequest {
            disk: DiskId("serial-A".to_owned()),
            sequence: 3,
            kind: PlanKind::Whole,
            encrypt,
        };
        self.send(Command::Plan(request.clone()));
        let requester = self.requester();
        self.event(Event::Planned {
            requester,
            request,
            result: Box::new(Ok(plan(encrypt))),
        });
        self
    }

    fn reviewing(encrypt: bool) -> Self {
        Self::scanning().planned(encrypt)
    }

    fn committing(encrypt: bool) -> Self {
        let mut driver = Self::reviewing(encrypt);
        let refused = refusal(&driver.send(Command::Confirm(right_confirmation())));
        assert_eq!(refused, None);
        driver
    }

    fn asking(encrypt: bool) -> Self {
        let mut driver = Self::committing(encrypt);
        driver.steps_pass(&[Step::Preflight, Step::Partition]);
        driver
    }

    fn answered(mut self) -> Self {
        for answer in needed_answers() {
            let effects = self.send(Command::Answer(answer));
            assert_eq!(refusal(&effects), None);
        }
        self.event(Event::KeymapRead {
            keymap: "us".to_owned(),
            typable: Some(TypableSet::printable_ascii()),
        });
        self
    }

    fn writing() -> Self {
        let mut driver = Self::asking(false).answered();
        assert_eq!(refusal(&driver.send(Command::Finish)), None);
        driver
    }

    fn applying() -> Self {
        let mut driver = Self::writing();
        driver.steps_pass(&[Step::Format, Step::WriteImage]);
        driver
    }

    fn repairing(found: Vec<FoundMars>) -> Self {
        let mut driver = Self::scanning();
        driver.send(Command::Repair(RepairAction::Start));
        let requester = driver.requester();
        let run = driver.install.repair.as_ref().unwrap().run;
        driver.event(Event::MarsFound {
            requester,
            run,
            result: Ok(found),
        });
        driver
    }
}

fn right_confirmation() -> Confirmation {
    Confirmation {
        plan_id: 1,
        plan_digest: DIGEST.to_owned(),
        typed: "ERASE".to_owned(),
        bitlocker_key_ack: false,
    }
}

fn needed_answers() -> Vec<Answer> {
    vec![
        Answer::Keyboard {
            layout: "us".to_owned(),
            variant: String::new(),
            keymap: "us".to_owned(),
        },
        Answer::Language {
            locale: "en_US.UTF-8".to_owned(),
        },
        Answer::Timezone {
            zone: "Europe/Berlin".to_owned(),
        },
        Answer::Hostname {
            name: "alice-laptop".to_owned(),
        },
        Answer::User {
            name: "alice".to_owned(),
            full_name: "Alice Example".to_owned(),
            password: Secret::new("hunter2".to_owned()),
        },
    ]
}

fn passphrase(value: &str) -> Command {
    Command::Answer(Answer::DiskPassphrase {
        value: Secret::new(value.to_owned()),
        repeat: Secret::new(value.to_owned()),
        accept_weak: false,
        accept_untypable: false,
    })
}

fn disk(id: &str, path: &str, partitions: Vec<Partition>) -> Disk {
    Disk {
        id: DiskId(id.to_owned()),
        path: path.to_owned(),
        model: "Example SSD".to_owned(),
        size_bytes: TB,
        logical_sector_bytes: 512,
        physical_sector_bytes: 512,
        sequence: Some(3),
        transport: Transport::Nvme,
        removable: false,
        signature: None,
        partitions,
        whole: Availability::Available,
        beside: Vec::new(),
    }
}

fn partition(path: &str, number: u32, contents: Contents) -> Partition {
    Partition {
        path: path.to_owned(),
        number: Some(number),
        start_bytes: 1 << 20,
        size_bytes: 1 << 30,
        contents,
        system: None,
    }
}

fn machine(other_disk_partitions: Vec<Partition>) -> Machine {
    Machine {
        firmware: Firmware::Uefi,
        secure_boot: false,
        disks: vec![
            disk("serial-A", "/dev/nvme0n1", Vec::new()),
            disk("serial-B", "/dev/sda", other_disk_partitions),
        ],
    }
}

fn plan(encrypt: bool) -> Plan {
    let planned = |number, role, name: &str| PlannedPartition {
        number,
        role,
        start_bytes: u64::from(number) << 30,
        size_bytes: 1 << 30,
        type_guid: "c12a7328-f81f-11d2-ba4b-00a0c93ec93b".to_owned(),
        name: name.to_owned(),
        partuuid: format!("0000000{number}-0000-4000-8000-000000000000"),
        no_auto: role == PartitionRole::Root,
    };
    Plan {
        body: PlanBody {
            disk: DiskId("serial-A".to_owned()),
            path: "/dev/nvme0n1".to_owned(),
            model: "Example SSD".to_owned(),
            size_bytes: TB,
            typed_word: Some(TypedWord::Erase),
            encrypt,
            partitions: vec![
                planned(1, PartitionRole::Esp, "mars-efi"),
                planned(2, PartitionRole::Root, "mars-installing"),
            ],
            esp_volume_id: "1234abcd".to_owned(),
            luks_uuid: encrypt.then(|| "11111111-2222-4333-8444-555555555555".to_owned()),
            signature: None,
            lost: Vec::new(),
            beside: None,
        },
        digest: DIGEST.to_owned(),
    }
}

fn refusal(effects: &[Effect]) -> Option<RequestRefusal> {
    effects.iter().find_map(|effect| match effect {
        Effect::Reply {
            refused: Some(why), ..
        } => Some(why.clone()),
        _ => None,
    })
}

fn replied_ok(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, Effect::Reply { refused: None, .. }))
}

fn jobs(effects: &[Effect]) -> Vec<&Job> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Start(job) => Some(job),
            _ => None,
        })
        .filter(|job| !matches!(job, Job::LogTargets { .. }))
        .collect()
}

fn tool_error() -> StepError {
    StepError {
        code: ErrorCode::ToolFailed,
        disk_effect: DiskEffect::Untouched,
        detail: None,
    }
}
