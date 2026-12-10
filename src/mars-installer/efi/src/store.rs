use std::io;

use crate::Guid;
use crate::Variable;
use crate::VariableName;

pub trait VariableStore: Send + Sync {
    fn names(&self) -> io::Result<Vec<VariableName>>;
    fn read(&self, name: &VariableName) -> io::Result<Option<Variable>>;
    fn write(&self, name: &VariableName, variable: &Variable) -> io::Result<()>;
    fn delete(&self, name: &VariableName) -> io::Result<()>;
}

pub(crate) fn refuse_unless_ours(name: &VariableName) -> io::Result<()> {
    if name.vendor == Guid::MARS_VENDOR {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{name} is not a Mars variable; boot entries change only through efibootmgr"),
        ))
    }
}

pub(crate) fn not_a_variable(text: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{text} is not an EFI variable"),
    )
}
