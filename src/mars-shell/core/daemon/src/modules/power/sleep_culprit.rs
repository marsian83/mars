use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

const SLOW_TO_WAKE: Duration = Duration::from_secs(2);
const WHOLE_SECONDS_FROM: Duration = Duration::from_secs(10);
const TASKS_NAMED_IN_FULL: usize = 3;
const TASKS_NAMED_BEFORE_MORE: usize = 2;
const ACTION_HEADER: &str = "mars-sleep: ";
const SUSPEND: &str = "suspend";
const HIBERNATE: &str = "hibernate";
const DEVICE_SAYS: &str = ": PM: ";
const TIMESTAMP_END: &str = "] ";
const REFUSING_TO_FREEZE: &str = "refusing to freeze";
const FREEZE_FAILED: &str = " failed after ";
const TASKS_THAWED: &str = "Restarting tasks";
const TASK_NAME: &str = "task:";
const TASK_STATE: &str = " state:";
const TASK_PROCESS: &str = " tgid:";
const WAKING_CALLBACK: &str = "resume";
const SLEEP_VERBS: [&str; 3] = ["suspend", "freeze", "hibernate"];
const WAKE_VERBS: [&str; 2] = ["resume", "restore"];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Device {
    driver: String,
    name: String,
}

impl fmt::Display for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.driver.is_empty() {
            return f.write_str(&self.name);
        }
        write!(f, "{} ({})", self.driver, self.name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RefusingTask {
    name: String,
    process: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SleepCulprit {
    StoppedSleep(Device),
    WouldNotPause(Vec<RefusingTask>),
    FailedToWake(Device),
    SlowToWake { device: Device, took: Duration },
}

struct DeviceLine<'log> {
    device: Device,
    said: &'log str,
}

fn sleep_action(kernel_log: &str) -> Option<&str> {
    kernel_log.lines().next()?.strip_prefix(ACTION_HEADER)
}

#[must_use]
pub(super) fn followed_hibernation(kernel_log: &str) -> bool {
    sleep_action(kernel_log) == Some(HIBERNATE)
}

fn device_line(line: &str) -> Option<DeviceLine<'_>> {
    let (subject, said) = line.split_once(DEVICE_SAYS)?;
    let subject = subject
        .rsplit_once(TIMESTAMP_END)
        .map_or(subject, |(_, subject)| subject);
    let (driver, name) = subject.split_once(' ').unwrap_or(("", subject));
    Some(DeviceLine {
        device: Device {
            driver: driver.to_string(),
            name: name.to_string(),
        },
        said,
    })
}

fn failed_verb(said: &str) -> Option<&str> {
    let failure = said.strip_prefix("failed to ")?;
    let (attempt, _error) = failure.split_once(": error ")?;
    attempt.split(' ').next()
}

fn waking_time(said: &str) -> Option<Duration> {
    let (call, microseconds) = said.strip_suffix(" usecs")?.rsplit_once(" after ")?;
    let (callback, _result) = call.split_once(" returned ")?;
    if !callback.contains(WAKING_CALLBACK) {
        return None;
    }
    microseconds.parse().ok().map(Duration::from_micros)
}

fn refusing_task(line: &str) -> Option<RefusingTask> {
    let (_, task) = line.split_once(TASK_NAME)?;
    let (name, rest) = task.rsplit_once(TASK_STATE)?;
    let process = rest
        .split_once(TASK_PROCESS)
        .and_then(|(_, process)| process.split(' ').next()?.parse().ok());
    Some(RefusingTask {
        name: name.trim_end().to_string(),
        process,
    })
}

#[derive(Default)]
struct Sleep {
    listing_refusing_tasks: bool,
    stopped_by: Option<Device>,
    refusing_tasks: Vec<RefusingTask>,
    failed_to_wake: Option<Device>,
    waking: BTreeMap<Device, Duration>,
}

impl Sleep {
    fn read(&mut self, line: &str) {
        if line.contains(REFUSING_TO_FREEZE) && line.contains(FREEZE_FAILED) {
            self.listing_refusing_tasks = true;
        } else if line.contains(TASKS_THAWED) {
            self.listing_refusing_tasks = false;
        }
        if self.listing_refusing_tasks
            && let Some(task) = refusing_task(line)
        {
            self.refusing_tasks.push(task);
        }
        let Some(DeviceLine { device, said }) = device_line(line) else {
            return;
        };
        match failed_verb(said) {
            Some(verb) if SLEEP_VERBS.contains(&verb) => {
                self.stopped_by.get_or_insert(device);
            }
            Some(verb) if WAKE_VERBS.contains(&verb) => {
                self.failed_to_wake.get_or_insert(device);
            }
            Some(_) => {}
            None => {
                if let Some(took) = waking_time(said) {
                    *self.waking.entry(device).or_default() += took;
                }
            }
        }
    }

    fn slowest_to_wake(self) -> Option<SleepCulprit> {
        let (device, took) = self.waking.into_iter().max_by_key(|(_, took)| *took)?;
        (took >= SLOW_TO_WAKE).then_some(SleepCulprit::SlowToWake { device, took })
    }

    fn culprit(self, action: Option<&str>) -> Option<SleepCulprit> {
        if let Some(device) = self.stopped_by {
            return Some(SleepCulprit::StoppedSleep(device));
        }
        if !self.refusing_tasks.is_empty() {
            return Some(SleepCulprit::WouldNotPause(self.refusing_tasks));
        }
        if let Some(device) = self.failed_to_wake {
            return Some(SleepCulprit::FailedToWake(device));
        }
        if action != Some(SUSPEND) {
            return None;
        }
        self.slowest_to_wake()
    }
}

fn seconds_shown(took: Duration) -> String {
    let tenths = (took.as_secs_f64() * 10.0).round() / 10.0;
    if tenths < WHOLE_SECONDS_FROM.as_secs_f64() {
        format!("{tenths:.1} s")
    } else {
        format!("{tenths:.0} s")
    }
}

fn names_once(tasks: &[RefusingTask]) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for task in tasks {
        if !names.contains(&task.name.as_str()) {
            names.push(&task.name);
        }
    }
    names
}

fn listed(names: &[&str]) -> String {
    let named = if names.len() > TASKS_NAMED_IN_FULL {
        TASKS_NAMED_BEFORE_MORE
    } else {
        names.len().saturating_sub(1)
    };
    let (first, rest) = names.split_at(named);
    let last = match rest {
        [only] => (*only).to_string(),
        more => format!("{} more", more.len()),
    };
    if first.is_empty() {
        return last;
    }
    format!("{} and {last}", first.join(", "))
}

impl SleepCulprit {
    #[must_use]
    pub(super) fn named_in(kernel_log: &str) -> Option<SleepCulprit> {
        let mut sleep = Sleep::default();
        for line in kernel_log.lines() {
            sleep.read(line);
        }
        sleep.culprit(sleep_action(kernel_log))
    }

    #[must_use]
    pub(super) fn with_processes_named(
        self,
        mut name_of: impl FnMut(u32) -> Option<String>,
    ) -> SleepCulprit {
        let SleepCulprit::WouldNotPause(mut tasks) = self else {
            return self;
        };
        for task in &mut tasks {
            if let Some(name) = task.process.and_then(&mut name_of) {
                task.name = name;
            }
        }
        SleepCulprit::WouldNotPause(tasks)
    }

    #[must_use]
    pub(super) fn slow_device(&self) -> Option<&Device> {
        match self {
            SleepCulprit::SlowToWake { device, .. } => Some(device),
            SleepCulprit::StoppedSleep(_)
            | SleepCulprit::WouldNotPause(_)
            | SleepCulprit::FailedToWake(_) => None,
        }
    }

    #[must_use]
    pub(super) fn title(&self) -> &'static str {
        match self {
            SleepCulprit::StoppedSleep(_) | SleepCulprit::WouldNotPause(_) => "Couldn't sleep",
            SleepCulprit::FailedToWake(_) => "Device failed to wake",
            SleepCulprit::SlowToWake { .. } => "Slow to wake",
        }
    }

    #[must_use]
    pub(super) fn told(&self) -> String {
        match self {
            SleepCulprit::StoppedSleep(device) => format!("{device} stopped the sleep"),
            SleepCulprit::WouldNotPause(tasks) => {
                format!("{} wouldn't pause for sleep", listed(&names_once(tasks)))
            }
            SleepCulprit::FailedToWake(device) => format!("{device} didn't come back"),
            SleepCulprit::SlowToWake { device, took } => {
                format!("{device} took {} to wake", seconds_shown(*took))
            }
        }
    }
}

#[cfg(test)]
mod tests;
