use std::fs;
use std::io;
use std::io::ErrorKind;
use std::path::Path;

use super::added_entry::{LOGIN, MARS_APP, login_exec};
use super::autostart_file::{AutostartFile, ENTRY_GROUP, EXEC};
use crate::util::kept_lines::KeptLines;
use crate::util::shell_words::shell_argv;

pub(super) fn added_entries_name_mars_app_by_name(user: &Path) {
    let names = match fs::read_dir(user) {
        Ok(names) => names,
        Err(error) if error.kind() == ErrorKind::NotFound => return,
        Err(error) => {
            log::warn!("startup: {}: {error}", user.display());
            return;
        }
    };
    for name in names.flatten() {
        let path = name.path();
        let Some(app_id) = app_started_by_path(&AutostartFile::read(path.clone())) else {
            continue;
        };
        if let Err(error) = exec_replaced(&path, &login_exec(&app_id)) {
            log::warn!("startup: {}: {error}", path.display());
        }
    }
}

fn app_started_by_path(file: &AutostartFile) -> Option<String> {
    if !file.added_by_mars() {
        return None;
    }
    let words = shell_argv(file.field(EXEC)?)?;
    let [program, login, app_id] = words.as_slice() else {
        return None;
    };
    let program = Path::new(program);
    let names_mars_app = program.is_absolute() && program.file_name()? == MARS_APP;
    (names_mars_app && login == LOGIN).then(|| app_id.clone())
}

fn exec_replaced(path: &Path, exec: &str) -> io::Result<()> {
    let Some(mut lines) = KeptLines::read(path)? else {
        return Ok(());
    };
    lines.set(ENTRY_GROUP, EXEC, Some(exec));
    lines.write(path)
}
