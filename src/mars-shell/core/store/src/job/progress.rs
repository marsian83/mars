use jiff::Timestamp;
use serde_json::Value;
use serde_json::json;

const MOST_WARNINGS: usize = 20;
const WARNING_PREFIX: &str = "warning: ";
const PACNEW_SUFFIX: &str = ".pacnew";
const HOOK_FAILED: &str = "error: command failed to execute correctly";
const HOOK_RUNNING_SUFFIX: &str = "...";
const PKEXEC_REFUSED_EXITS: [i32; 2] = [126, 127];
const CANCELED: &str = "canceled";
const AUTH_REFUSED: &str = "auth_refused";
const PACMAN_FAILED: &str = "pacman_failed";
const UNCHANGED: &str = "Your system is unchanged.";
const HALF_DONE: &str = "Repair finishes the job.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    WaitingLock,
    WaitingOther,
    Auth,
    Plan,
    Download,
    Build,
    Install,
    Remove,
    Done,
    Failed,
    Canceled,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Step {
    n: u64,
    of: u64,
    package: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Failure {
    code: String,
    msg: String,
    unchanged: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HelperLine {
    Started,
    Stage(Stage),
    BytesDone(u64),
    Step(Step),
    Changing,
    Log(String),
    Done { unchanged: bool },
    Failed(Failure),
}

pub(crate) struct Progress {
    id: String,
    kind: String,
    title: String,
    apps: Vec<String>,
    restart: bool,
    stage: Stage,
    helper_started: bool,
    step: Option<Step>,
    bytes_done: u64,
    bytes_total: u64,
    changing: bool,
    notes: LogNotes,
    error: Option<Failure>,
    started: i64,
    end: Option<End>,
}

struct End {
    unchanged: bool,
    at: i64,
}

#[derive(Default)]
struct LogNotes {
    hook_errors: Vec<String>,
    running_hook: Option<String>,
    pacnew: u64,
    warnings: Vec<String>,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::WaitingLock => "waiting_lock",
            Stage::WaitingOther => "waiting_other",
            Stage::Auth => "auth",
            Stage::Plan => "plan",
            Stage::Download => "download",
            Stage::Build => "build",
            Stage::Install => "install",
            Stage::Remove => "remove",
            Stage::Done => "done",
            Stage::Failed => "failed",
            Stage::Canceled => "canceled",
        }
    }

    fn told_by_helper(name: &str) -> Option<Stage> {
        match name {
            "download" => Some(Stage::Download),
            "build" => Some(Stage::Build),
            "install" => Some(Stage::Install),
            "remove" => Some(Stage::Remove),
            _ => None,
        }
    }
}

impl Step {
    fn fraction(&self) -> f64 {
        self.n.saturating_sub(1) as f64 / self.of.max(1) as f64
    }

    fn to_json(&self) -> Value {
        json!({"n": self.n, "of": self.of, "package": self.package})
    }
}

impl Failure {
    fn ours(code: &str, reason: &str, unchanged: bool) -> Failure {
        let tail = if unchanged { UNCHANGED } else { HALF_DONE };
        Failure {
            code: code.to_string(),
            msg: format!("{reason} {tail}"),
            unchanged,
        }
    }

    #[must_use]
    pub(crate) fn not_set_up() -> Failure {
        Failure::ours(
            PACMAN_FAILED,
            "The Store isn't set up on this computer yet.",
            true,
        )
    }
}

impl HelperLine {
    #[must_use]
    pub(crate) fn parsed(line: &str) -> Option<HelperLine> {
        let said: Value = serde_json::from_str(line).ok()?;
        let (key, field) = said.as_object()?.iter().next()?;
        match key.as_str() {
            "started" => Some(HelperLine::Started),
            "stage" => Stage::told_by_helper(field.as_str()?).map(HelperLine::Stage),
            "bytes_done" => field.as_u64().map(HelperLine::BytesDone),
            "step" => Some(HelperLine::Step(Step {
                n: field.get("n")?.as_u64()?,
                of: field.get("of")?.as_u64()?,
                package: field.get("package")?.as_str()?.to_string(),
            })),
            "changing" => Some(HelperLine::Changing),
            "log" => field.as_str().map(|text| HelperLine::Log(text.to_string())),
            "done" => Some(HelperLine::Done {
                unchanged: is_true(field.get("unchanged")),
            }),
            "failed" => Some(HelperLine::Failed(Failure {
                code: field.get("code")?.as_str()?.to_string(),
                msg: field.get("msg")?.as_str()?.to_string(),
                unchanged: is_true(field.get("unchanged")),
            })),
            _ => None,
        }
    }
}

impl Progress {
    #[must_use]
    pub(crate) fn for_plan(id: String, plan: &Value) -> Progress {
        let text = |field: &str| {
            plan.get(field)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let apps = plan
            .get("apps")
            .and_then(Value::as_array)
            .map(|apps| {
                apps.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        Progress {
            id,
            kind: text("kind"),
            title: text("title"),
            apps,
            restart: is_true(plan.get("restart")),
            stage: Stage::Auth,
            helper_started: false,
            step: None,
            bytes_done: 0,
            bytes_total: plan
                .get("download")
                .and_then(Value::as_u64)
                .unwrap_or_default(),
            changing: false,
            notes: LogNotes::default(),
            error: None,
            started: Timestamp::now().as_second(),
            end: None,
        }
    }

    pub(crate) fn enter(&mut self, stage: Stage) {
        self.stage = stage;
    }

    pub(crate) fn heard(&mut self, line: HelperLine) {
        match line {
            HelperLine::Started => {
                self.helper_started = true;
                self.stage = Stage::Plan;
            }
            HelperLine::Stage(stage) => {
                self.stage = stage;
                self.step = None;
            }
            HelperLine::BytesDone(bytes) => self.bytes_done = bytes,
            HelperLine::Step(step) => self.step = Some(step),
            HelperLine::Changing => self.changing = true,
            HelperLine::Log(text) => self.notes.heard(&text),
            HelperLine::Done { unchanged } => self.ended(Stage::Done, unchanged, None),
            HelperLine::Failed(failure) => {
                let stage = if failure.code == CANCELED {
                    Stage::Canceled
                } else {
                    Stage::Failed
                };
                self.ended(stage, failure.unchanged, Some(failure));
            }
        }
    }

    pub(crate) fn canceled_before_helper(&mut self) {
        let failure = Failure::ours(CANCELED, "Canceled.", true);
        self.ended(Stage::Canceled, true, Some(failure));
    }

    pub(crate) fn failed_before_helper(&mut self, failure: Failure) {
        self.ended(Stage::Failed, true, Some(failure));
    }

    pub(crate) fn helper_exited(&mut self, exit_code: Option<i32>) {
        if self.end.is_some() {
            return;
        }
        let refused = !self.helper_started
            && exit_code.is_some_and(|code| PKEXEC_REFUSED_EXITS.contains(&code));
        let (stage, failure) = if refused {
            (
                Stage::Canceled,
                Failure::ours(AUTH_REFUSED, "The password wasn't given.", true),
            )
        } else {
            (
                Stage::Failed,
                Failure::ours(PACMAN_FAILED, "Something went wrong.", !self.changing),
            )
        };
        let unchanged = failure.unchanged;
        self.ended(stage, unchanged, Some(failure));
    }

    #[must_use]
    pub(crate) fn changed_system(&self) -> bool {
        self.changing || self.end.as_ref().is_some_and(|end| !end.unchanged)
    }

    #[must_use]
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind,
            "title": self.title,
            "apps": self.apps,
            "stage": self.stage.name(),
            "step": self.step.as_ref().map(Step::to_json),
            "fraction": self.fraction(),
            "bytes_done": self.bytes_done,
            "bytes_total": self.bytes_total,
            "cancellable": !self.changing && self.end.is_none(),
            "outcome": self.end.as_ref().map(|end| self.outcome(end)),
            "error": self.error.as_ref().map(|failure| {
                json!({"code": failure.code, "msg": failure.msg})
            }),
            "started": self.started,
            "ended": self.end.as_ref().map(|end| end.at),
        })
    }

    fn ended(&mut self, stage: Stage, unchanged: bool, failure: Option<Failure>) {
        self.stage = stage;
        self.step = None;
        self.error = failure;
        self.end = Some(End {
            unchanged,
            at: Timestamp::now().as_second(),
        });
    }

    fn fraction(&self) -> Option<f64> {
        match self.stage {
            Stage::Download if self.bytes_total > 0 => {
                Some((self.bytes_done as f64 / self.bytes_total as f64).min(1.0))
            }
            Stage::Build | Stage::Install | Stage::Remove => self.step.as_ref().map(Step::fraction),
            Stage::WaitingLock
            | Stage::WaitingOther
            | Stage::Auth
            | Stage::Plan
            | Stage::Download
            | Stage::Done
            | Stage::Failed
            | Stage::Canceled => None,
        }
    }

    fn outcome(&self, end: &End) -> Value {
        json!({
            "unchanged": end.unchanged,
            "restart": self.restart && self.stage == Stage::Done && !end.unchanged,
            "hook_errors": self.notes.hook_errors,
            "pacnew": self.notes.pacnew,
            "lines": self.notes.warnings,
        })
    }
}

impl LogNotes {
    fn heard(&mut self, line: &str) {
        if line == HOOK_FAILED {
            let hook = self.running_hook.as_deref().unwrap_or(line).to_string();
            self.hook_errors.push(hook);
            return;
        }
        if let Some(hook) = running_hook(line) {
            self.running_hook = Some(hook.to_string());
            return;
        }
        let Some(warning) = line.strip_prefix(WARNING_PREFIX) else {
            return;
        };
        if warning.ends_with(PACNEW_SUFFIX) {
            self.pacnew += 1;
        }
        if self.warnings.len() < MOST_WARNINGS {
            self.warnings.push(warning.to_string());
        }
    }
}

fn running_hook(line: &str) -> Option<&str> {
    let counted = line.strip_prefix('(')?.strip_suffix(HOOK_RUNNING_SUFFIX)?;
    let (_, hook) = counted.split_once(") ")?;
    Some(hook)
}

fn is_true(field: Option<&Value>) -> bool {
    field.and_then(Value::as_bool).unwrap_or_default()
}

#[cfg(test)]
mod tests;
