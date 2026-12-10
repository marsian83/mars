use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use crate::Variable;
use crate::VariableName;
use crate::VariableStore;
use crate::store::not_a_variable;
use crate::store::refuse_unless_ours;

pub struct DirStore {
    dir: PathBuf,
    full: AtomicBool,
}

impl DirStore {
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            full: AtomicBool::new(false),
        }
    }

    pub fn put(&self, name: &VariableName, variable: &Variable) -> io::Result<()> {
        fs::write(self.dir.join(name.to_string()), variable.to_efivarfs())
    }

    pub fn remove(&self, name: &VariableName) -> io::Result<()> {
        fs::remove_file(self.dir.join(name.to_string()))
    }

    pub fn fill_up(&self) {
        self.full.store(true, Ordering::Relaxed);
    }
}

impl VariableStore for DirStore {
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
        match fs::read(self.dir.join(name.to_string())) {
            Ok(bytes) => Variable::from_efivarfs(&bytes)
                .map(Some)
                .map_err(|_| not_a_variable(&name.to_string())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn write(&self, name: &VariableName, variable: &Variable) -> io::Result<()> {
        refuse_unless_ours(name)?;
        if self.full.load(Ordering::Relaxed) {
            return Err(io::Error::from_raw_os_error(
                rustix::io::Errno::NOSPC.raw_os_error(),
            ));
        }
        self.put(name, variable)
    }

    fn delete(&self, name: &VariableName) -> io::Result<()> {
        refuse_unless_ours(name)?;
        match self.remove(name) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}
