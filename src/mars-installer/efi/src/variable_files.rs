use std::io;
use std::path::Path;

use crate::Variable;
use crate::VariableName;

pub(crate) trait VariableFiles {
    fn clear_immutable(&self, path: &Path) -> io::Result<()>;
    fn write_contents(&self, path: &Path, bytes: &[u8]) -> io::Result<usize>;
    fn remove(&self, path: &Path) -> io::Result<()>;
}

pub(crate) fn replace_variable(
    files: &impl VariableFiles,
    path: &Path,
    name: &VariableName,
    variable: &Variable,
) -> io::Result<()> {
    files.clear_immutable(path)?;
    let bytes = variable.to_efivarfs();
    let written = files.write_contents(path, &bytes)?;
    if written == bytes.len() {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::WriteZero,
        format!(
            "the firmware took {written} of {} bytes of {name}",
            bytes.len()
        ),
    ))
}

pub(crate) fn delete_variable(files: &impl VariableFiles, path: &Path) -> io::Result<()> {
    files.clear_immutable(path)?;
    match files.remove(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
