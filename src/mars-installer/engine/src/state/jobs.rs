use std::sync::Arc;

use mars_install_proto::Progress;
use mars_install_proto::ShrinkCheckStatus;
use mars_install_proto::Step;
use mars_install_proto::UnlockedMars;
use tokio::sync::mpsc::UnboundedSender;

use super::Confirmed;
use super::Event;
use super::InstallSteps;
use super::Job;
use super::RepairSteps;
use super::Requester;
use super::RunId;
use super::ShrinkTarget;
use super::TerminalClose;
use super::effect::KeyChange;
use super::effect::StepNews;
use super::finish_step::FinishStep;
use super::repair_steps::RepairOrder;
use crate::answers::FinalAnswers;
use crate::steps::StepError;
use crate::test_hooks;

#[derive(Clone)]
pub(super) struct EventSink(pub(super) UnboundedSender<Event>);

impl EventSink {
    fn send_if_listening(&self, event: Event) {
        self.0.send(event).ok();
    }
}

struct Reporter<'sink> {
    sink: &'sink EventSink,
    run: RunId,
}

impl Reporter<'_> {
    async fn started(&self, step: Step) {
        test_hooks::before_step(step).await;
        self.news(step, StepNews::Started);
    }

    fn news(&self, step: Step, news: StepNews) {
        self.sink.send_if_listening(Event::Step {
            run: self.run,
            step,
            news,
        });
    }

    fn progress_of(&self, step: Step) -> impl Fn(Progress) + Send + Sync + '_ {
        move |progress| self.news(step, StepNews::Progress(progress))
    }

    fn finished<T>(&self, step: Step, result: Result<T, StepError>) -> Option<T> {
        match result {
            Ok(value) => {
                self.news(step, StepNews::Done);
                Some(value)
            }
            Err(error) => {
                self.news(step, StepNews::Failed(error));
                None
            }
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per job kind, each handing one call's result back"
)]
pub(super) async fn run_job<S: InstallSteps>(steps: Arc<S>, job: Job, sink: EventSink) {
    let steps = steps.as_ref();
    let event = match job {
        Job::Scan { requester } => Event::Scanned {
            requester,
            result: steps.scan().await,
        },
        Job::Plan { requester, request } => {
            let result = steps.plan(&request).await;
            Event::Planned {
                requester,
                request,
                result: Box::new(result),
            }
        }
        Job::LoadKeymap { keymap } => {
            let typable = steps.typable_characters(&keymap).await;
            Event::KeymapRead { keymap, typable }
        }
        Job::ReadWifi { requester, asked } => Event::WifiRead {
            requester,
            asked,
            connected: steps.connected_wifi().await,
        },
        Job::RollBack { requester, install } => Event::RolledBack {
            requester,
            result: steps.roll_back(&install).await,
        },
        Job::Unfinished {
            requester,
            found,
            action,
        } => Event::UnfinishedResolved {
            requester,
            action,
            result: steps.resolve_unfinished(&found, action).await,
        },
        Job::CheckMedium => Event::MediumChecked {
            result: steps.medium_check().await,
        },
        Job::LogTargets { run, in_use } => Event::LogTargetsRead {
            run,
            result: steps.log_targets(&in_use).await,
        },
        Job::SaveLog {
            requester,
            to,
            in_use,
        } => Event::LogSaved {
            requester,
            result: steps.save_log(&to, &in_use).await,
        },
        Job::LogReport { requester } => {
            let (result, connected_wifi) = tokio::join!(steps.log_facts(), steps.connected_wifi());
            Event::LogReportRead {
                requester,
                result,
                connected_wifi,
            }
        }
        Job::TryMars { requester } => Event::TriedMars {
            requester,
            result: steps.try_mars().await,
        },
        Job::Power { requester, action } => Event::Powered {
            requester,
            result: steps.power(action).await,
        },
        Job::FindMars { requester, run } => Event::MarsFound {
            requester,
            run,
            result: steps.find_mars().await,
        },
        Job::Unlock {
            requester,
            mars,
            secret,
        } => Event::Unlocked {
            requester,
            result: steps.unlock(&mars, secret.as_ref()).await,
        },
        Job::OpenTerminal {
            requester,
            run,
            mars,
            close,
        } => Event::TerminalClosed {
            requester,
            run,
            result: open_terminal(steps, &mars, close, requester, run, &sink).await,
        },
        Job::Lock { requester } => Event::Locked {
            requester,
            result: steps.lock().await,
        },
        Job::Repair { run, mars, order } => Event::Repaired {
            run,
            result: repair(steps, &mars, order, run, &sink).await,
        },
        Job::CheckShrink { run, target } => return check_shrink(steps, run, target, &sink).await,
        Job::ForgetInstall { install } => return steps.forget_install(&install).await,
        Job::Commit { run, install } => {
            return commit(steps, &install, &Reporter { sink: &sink, run }).await;
        }
        Job::WriteImage { run, install } => {
            return write_image(steps, &install, &Reporter { sink: &sink, run }).await;
        }
        Job::Keys {
            run,
            install,
            change,
        } => return keys(steps, &install, change, &Reporter { sink: &sink, run }).await,
        Job::Finish {
            run,
            install,
            answers,
            from,
        } => {
            return finish(
                steps,
                &install,
                &answers,
                from,
                &Reporter { sink: &sink, run },
            )
            .await;
        }
    };
    sink.send_if_listening(event);
}

async fn check_shrink<S: InstallSteps>(
    steps: &S,
    run: RunId,
    target: ShrinkTarget,
    sink: &EventSink,
) {
    let report = |progress| {
        sink.send_if_listening(Event::ShrinkChecked {
            run,
            target: target.clone(),
            status: ShrinkCheckStatus::Running {
                progress: Some(progress),
            },
        });
    };
    let status = match steps.check_shrink(&target, &report).await {
        Ok(bounds) => ShrinkCheckStatus::Done {
            min_keep_bytes: bounds.min_keep_bytes,
            max_keep_bytes: bounds.max_keep_bytes,
        },
        Err(why) => ShrinkCheckStatus::Failed { why },
    };
    sink.send_if_listening(Event::ShrinkChecked {
        run,
        target,
        status,
    });
}

#[expect(
    clippy::too_many_arguments,
    reason = "the terminal job needs the steps, the unlocked Mars and its close signal, plus the requester, run and sink its events go to"
)]
async fn open_terminal<S: RepairSteps>(
    steps: &S,
    mars: &UnlockedMars,
    close: TerminalClose,
    requester: Requester,
    run: RunId,
    sink: &EventSink,
) -> Result<(), StepError> {
    let opened_on = |vt| sink.send_if_listening(Event::TerminalOpened { requester, run, vt });
    steps.open_terminal(mars, &opened_on, close).await
}

async fn commit<S: InstallSteps>(steps: &S, install: &Confirmed, report: &Reporter<'_>) {
    report.started(Step::Preflight).await;
    if report
        .finished(Step::Preflight, steps.preflight(install).await)
        .is_none()
    {
        return;
    }
    if install.shrinks() {
        report.started(Step::Shrink).await;
        let progress = report.progress_of(Step::Shrink);
        if report
            .finished(Step::Shrink, steps.shrink(install, &progress).await)
            .is_none()
        {
            return;
        }
    }
    report.started(Step::Partition).await;
    report.finished(Step::Partition, steps.partition(install).await);
}

async fn write_image<S: InstallSteps>(steps: &S, install: &Confirmed, report: &Reporter<'_>) {
    report.started(Step::Format).await;
    if report
        .finished(Step::Format, steps.format(install).await)
        .is_none()
    {
        return;
    }
    report.started(Step::WriteImage).await;
    let progress = report.progress_of(Step::WriteImage);
    report.finished(
        Step::WriteImage,
        steps.write_image(install, &progress).await,
    );
}

async fn keys<S: InstallSteps>(
    steps: &S,
    install: &Confirmed,
    change: KeyChange,
    report: &Reporter<'_>,
) {
    report.started(Step::Keys).await;
    let result = match change {
        KeyChange::Enrol { passphrase } => {
            steps.enrol_keys(install, &passphrase).await.map(|key| {
                report.sink.send_if_listening(Event::RecoveryKey {
                    run: report.run,
                    key,
                });
            })
        }
        KeyChange::Replace { old, new } => steps.replace_passphrase(install, &old, &new).await,
    };
    report.finished(Step::Keys, result);
}

async fn finish<S: InstallSteps>(
    steps: &S,
    install: &Confirmed,
    answers: &FinalAnswers,
    from: FinishStep,
    report: &Reporter<'_>,
) {
    for finish_step in from.onward() {
        let step = finish_step.step();
        report.started(step).await;
        let result = match finish_step {
            FinishStep::ApplyAnswers => steps.apply_answers(install, answers).await,
            FinishStep::MachinePackages => steps.machine_packages(install).await,
            FinishStep::BootSetup => steps.boot_setup(install).await,
            FinishStep::Checks => steps.checks(install).await,
            FinishStep::FirmwareEntry => steps.firmware_entry(install).await,
            FinishStep::Finalize => steps.finalize(install).await,
        };
        if report.finished(step, result).is_none() {
            return;
        }
    }
}

async fn repair<S: RepairSteps>(
    steps: &S,
    mars: &UnlockedMars,
    order: RepairOrder,
    run: RunId,
    sink: &EventSink,
) -> Result<UnlockedMars, StepError> {
    match order {
        RepairOrder::FixStartup => steps.fix_startup(mars).await,
        RepairOrder::UndoTo { snapshot, when } => steps.undo_to(mars, snapshot, when).await,
        RepairOrder::ReinstallKeepingFiles => {
            let progress =
                |progress| sink.send_if_listening(Event::RepairProgress { run, progress });
            steps.reinstall_keeping_files(mars, &progress).await
        }
    }
}
