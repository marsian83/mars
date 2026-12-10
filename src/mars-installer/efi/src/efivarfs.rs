use std::fs;
use std::fs::File;
use std::io;
use std::path::PathBuf;

use rustix::fs::IFlags;
use rustix::fs::Mode;
use rustix::fs::OFlags;

use crate::Variable;
use crate::VariableName;
use crate::VariableStore;
use crate::store::not_a_variable;
use crate::store::refuse_unless_ours;

const EFIVARFS: &str = "/sys/firmware/efi/efivars";
const NEW_VARIABLE_MODE: u32 = 0o644;

pub struct Efivarfs {
    dir: PathBuf,
}

impl Efivarfs {
    #[must_use]
    pub fn live() -> Self {
        Self {
            dir: PathBuf::from(EFIVARFS),
        }
    }

    fn path_of(&self, name: &VariableName) -> PathBuf {
        self.dir.join(name.to_string())
    }
}

impl VariableStore for Efivarfs {
    fn names(&self) -> io::Result<Vec<VariableName>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let file_name = entry?.file_name();
            let text = file_name.to_string_lossy();
            names.push(text.parse().map_err(|_| not_a_variable(&text))?);
        }
        names.sort();
        Ok(names)
    }

    fn read(&self, name: &VariableName) -> io::Result<Option<Variable>> {
        let bytes = match fs::read(self.path_of(name)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        Variable::from_efivarfs(&bytes)
            .map(Some)
            .map_err(|_| not_a_variable(&name.to_string()))
    }

    fn write(&self, name: &VariableName, variable: &Variable) -> io::Result<()> {
        refuse_unless_ours(name)?;
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::CLOEXEC;
        let file = rustix::fs::open(
            self.path_of(name),
            flags,
            Mode::from_raw_mode(NEW_VARIABLE_MODE),
        )?;
        let bytes = variable.to_efivarfs();
        let written = rustix::io::write(&file, &bytes)?;
        if written == bytes.len() {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::WriteZero,
                format!(
                    "the firmware took {written} of {} bytes of {name}",
                    bytes.len()
                ),
            ))
        }
    }

    fn delete(&self, name: &VariableName) -> io::Result<()> {
        refuse_unless_ours(name)?;
        let path = self.path_of(name);
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let flags = rustix::fs::ioctl_getflags(&file)?;
        if flags.contains(IFlags::IMMUTABLE) {
            rustix::fs::ioctl_setflags(&file, flags - IFlags::IMMUTABLE)?;
        }
        fs::remove_file(path)
    }
}
