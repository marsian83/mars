use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use thiserror::Error;

use super::info::{
    self, CHARGE_TYPE_CUSTOM, CHARGE_TYPE_STANDARD, ChargeTypes, FULL, FirmwareSwitch,
};
use super::sys::{self, CHARGE_START, CHARGE_TYPES, ModeSource, PROFILE, Sys};
use crate::util::root_socket::{self, RootFailure};
use crate::util::sysfs;

const ROOT_ANSWER_WITHIN: Duration = Duration::from_secs(5);
const START_BELOW_LIMIT: i64 = 10;
const START_UNDER_FULL: i64 = 99;
pub(super) const NO_ACCESS: &str = "This account can't change power settings.";
const HELD_AT_FULL_SPEED: &str = "the CPU's governor is set to \"performance\", which runs it at full speed, so only Performance works until that changes";

#[derive(Debug, Error)]
pub(super) enum ApplyError {
    #[error("{NO_ACCESS}")]
    NoAccess,
    #[error("Couldn't apply: {0}")]
    Failed(String),
}

impl From<io::Error> for ApplyError {
    fn from(error: io::Error) -> ApplyError {
        if error.kind() == io::ErrorKind::PermissionDenied {
            return ApplyError::NoAccess;
        }
        let message = error.to_string();
        let reason = message.split(" (os error").next().unwrap_or(&message);
        ApplyError::Failed(reason.to_string())
    }
}

impl From<RootFailure> for ApplyError {
    fn from(failure: RootFailure) -> ApplyError {
        match failure {
            RootFailure::Io(error) => ApplyError::from(error),
            RootFailure::Refused(_) | RootFailure::Unanswered => {
                ApplyError::Failed(failure.to_string())
            }
        }
    }
}

fn not_a_mode(profile: &str) -> RootFailure {
    RootFailure::Refused(format!("{profile} is not a mode of this machine"))
}

fn preference_write_failure(error: io::Error) -> RootFailure {
    if error.kind() == io::ErrorKind::ResourceBusy {
        return RootFailure::Refused(HELD_AT_FULL_SPEED.into());
    }
    RootFailure::Io(error)
}

fn no_limit_file() -> RootFailure {
    RootFailure::Refused("no charge_control_end_threshold on this battery".into())
}

impl Sys {
    pub(super) fn write(&self, file: &Path, value: &str) -> Result<(), RootFailure> {
        let socket = self.path(mars_power_state::ROOT_SOCKET);
        if socket.exists() {
            let request = format!("{} {value}", file.display());
            return root_socket::asked(&socket, &request, ROOT_ANSWER_WITHIN);
        }
        Ok(fs::write(file, value)?)
    }

    pub(super) fn write_mode(&self, profile: &str) -> Result<(), RootFailure> {
        match &self.modes {
            ModeSource::Firmware => self.write(&self.path(PROFILE), profile),
            ModeSource::CpuPreference(cpu) => {
                let offered = cpu.choices.iter().any(|choice| choice == profile);
                let preference = info::resting_preference(profile, self.powered_by());
                let Some(preference) = preference.filter(|_| offered) else {
                    return Err(not_a_mode(profile));
                };
                self.rest_cpus_at(preference)
                    .map_err(preference_write_failure)?;
                Ok(sys::replace_file(&self.kept_mode_file(), profile)?)
            }
            ModeSource::Absent => Err(not_a_mode(profile)),
        }
    }

    fn rest_cpus_at(&self, preference: &str) -> io::Result<()> {
        let mut rested = Ok(());
        for file in sys::energy_preference_files(&self.root) {
            if fs::read_to_string(&file).is_ok_and(|c| c.trim() == preference) {
                continue;
            }
            if let Err(error) = fs::write(&file, preference) {
                log::debug!("power: {}: {error}", file.display());
                rested = Err(error);
            }
        }
        rested
    }

    pub(super) fn set_profile(&self, profile: &str) -> Result<(), ApplyError> {
        self.write_mode(profile)?;
        let powered_by = self.powered_by();
        if matches!(self.modes, ModeSource::Firmware)
            && let Some(preference) = info::resting_preference(profile, powered_by)
        {
            self.set_energy_preference_where_allowed(preference);
        }
        self.save_state(vec![(powered_by.kept_mode_key(), profile.into())])?;
        Ok(())
    }

    pub(super) fn set_energy_preference_where_allowed(&self, preference: &str) {
        self.rest_cpus_at(preference).ok();
    }

    pub(super) fn write_limit(&self, level: i64) -> Result<(), RootFailure> {
        let limits = self.limit_paths();
        if limits.is_empty() {
            return Err(no_limit_file());
        }
        limits
            .iter()
            .try_for_each(|limit| self.write_limit_at(limit, level))
    }

    fn write_limit_at(&self, limit: &Path, level: i64) -> Result<(), RootFailure> {
        let start = limit.with_file_name(CHARGE_START);
        let start_wanted = if level < FULL {
            level - START_BELOW_LIMIT
        } else {
            START_UNDER_FULL
        };
        let start_set = sysfs::int(&start).filter(|at| *at > 0);
        if start_set.is_some_and(|at| at > start_wanted) {
            self.move_start_level(&start, start_wanted);
        }
        self.write(limit, &level.to_string())?;
        if start_set.is_some_and(|at| at < start_wanted) {
            self.move_start_level(&start, start_wanted);
        }
        self.use_charge_type_for(&limit.with_file_name(CHARGE_TYPES), level)
    }

    fn move_start_level(&self, start: &Path, level: i64) {
        if let Err(failure) = self.write(start, &level.to_string()) {
            log::debug!("power: {}: {failure}", start.display());
        }
    }

    fn use_charge_type_for(&self, charge_types: &Path, level: i64) -> Result<(), RootFailure> {
        let Some(content) = sysfs::text(charge_types) else {
            return Ok(());
        };
        let types = ChargeTypes(&content);
        let custom_active = types.active() == Some(CHARGE_TYPE_CUSTOM);
        let change = match (level < FULL, custom_active) {
            (true, false) => Some(CHARGE_TYPE_CUSTOM),
            (false, true) => Some(CHARGE_TYPE_STANDARD),
            _ => None,
        };
        match change.filter(|to| types.lists(to)) {
            Some(to) => self.write(charge_types, to),
            None => Ok(()),
        }
    }

    pub(super) fn set_limit(&self, limit: i64) -> Result<(), ApplyError> {
        self.write_limit(limit)?;
        self.save_state(vec![
            ("charge_limit", limit.into()),
            ("full_once", Value::Null),
        ])?;
        Ok(())
    }

    pub(super) fn set_full_once(&self, on: bool) -> Result<(), ApplyError> {
        let limit = self.saved_limit(&self.load_state());
        self.write_limit(if on { FULL } else { limit.whole() })?;
        self.save_state(vec![
            ("charge_limit", limit.into()),
            ("full_once", if on { true.into() } else { Value::Null }),
        ])?;
        Ok(())
    }

    pub(super) fn set_firmware_switch(
        &self,
        switch: &FirmwareSwitch,
        on: bool,
    ) -> Result<(), ApplyError> {
        let (file, content) = self.switch_file(switch).ok_or_else(|| {
            ApplyError::Failed(format!("this machine has no {} switch", switch.id))
        })?;
        if switch.file.is_on(&content) == on {
            return Ok(());
        }
        Ok(self.write(&file, switch.file.value(on))?)
    }
}

#[cfg(test)]
mod tests {
    use rustix::io::Errno;

    use super::*;

    #[test]
    fn a_preference_the_kernel_calls_busy_names_what_holds_the_cpu() {
        let busy = io::Error::from_raw_os_error(Errno::BUSY.raw_os_error());
        assert_eq!(
            ApplyError::from(preference_write_failure(busy)).to_string(),
            format!("Couldn't apply: {HELD_AT_FULL_SPEED}")
        );
    }

    #[test]
    fn any_other_failed_preference_write_keeps_its_own_reason() {
        let denied = io::Error::from_raw_os_error(Errno::ACCESS.raw_os_error());
        assert_eq!(
            ApplyError::from(preference_write_failure(denied)).to_string(),
            NO_ACCESS
        );
    }
}
