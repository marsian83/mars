use std::path::PathBuf;

use serde_json::Value;

use crate::args;
use crate::mailbox::CmdError;
use crate::util::icon_rect::IconRect;

pub(super) struct Args<'args>(pub(super) &'args Value);

impl Args<'_> {
    pub(super) fn text(&self, key: &str) -> Result<Option<String>, CmdError> {
        Ok(args::optional_text(self.0, key)?.map(String::from))
    }

    pub(super) fn non_empty_text(&self, key: &str) -> Result<Option<String>, CmdError> {
        Ok(self.text(key)?.filter(|text| !text.is_empty()))
    }

    pub(super) fn flag(&self, key: &str) -> Result<bool, CmdError> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(_) => Err(CmdError::bad_request(format!("{key}: true or false"))),
        }
    }

    pub(super) fn strings(&self, key: &str) -> Result<Vec<String>, CmdError> {
        let wrong = || CmdError::bad_request(format!("{key}: a list of strings"));
        let list = self
            .0
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(wrong)?;
        list.iter()
            .map(|item| item.as_str().map(String::from).ok_or_else(wrong))
            .collect()
    }

    pub(super) fn icon_rect(&self, key: &str) -> Result<Option<IconRect>, CmdError> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => IconRect::of_json(value).map(Some).ok_or_else(|| {
                CmdError::bad_request(format!("{key}: [x, y, w, h] in logical pixels"))
            }),
        }
    }

    pub(super) fn process_id(&self, key: &str) -> Result<u32, CmdError> {
        self.0
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|&pid| pid > 0)
            .ok_or_else(|| CmdError::bad_request(format!("{key}: a process id")))
    }

    pub(super) fn absolute_path(&self, key: &str) -> Result<PathBuf, CmdError> {
        self.non_empty_text(key)?
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| CmdError::bad_request(format!("{key}: an absolute path")))
    }

    pub(super) fn absolute_paths(&self, key: &str) -> Result<Vec<String>, CmdError> {
        if matches!(self.0.get(key), None | Some(Value::Null)) {
            return Ok(Vec::new());
        }
        let paths = self.strings(key)?;
        if paths.iter().any(|path| !path.starts_with('/')) {
            return Err(CmdError::bad_request(format!("{key}: absolute paths")));
        }
        Ok(paths)
    }
}
