use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use rustix::io::Errno;

use crate::Guid;
use crate::Variable;
use crate::VariableName;
use crate::VariableStore;
use crate::store::not_a_variable;
use crate::store::refuse_unless_ours;
use crate::variable_files;
use crate::variable_files::VariableFiles;

pub struct DirStore {
    dir: PathBuf,
    full: AtomicBool,
    immutable: Mutex<BTreeSet<PathBuf>>,
}

impl DirStore {
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            full: AtomicBool::new(false),
            immutable: Mutex::new(BTreeSet::new()),
        }
    }

    pub fn put(&self, name: &VariableName, variable: &Variable) -> io::Result<()> {
        let path = self.path_of(name);
        fs::write(&path, variable.to_efivarfs())?;
        if name.vendor == Guid::MARS_VENDOR {
            self.immutable_paths().insert(path);
        }
        Ok(())
    }

    pub fn remove(&self, name: &VariableName) -> io::Result<()> {
        let path = self.path_of(name);
        self.immutable_paths().remove(&path);
        fs::remove_file(path)
    }

    pub fn fill_up(&self) {
        self.full.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_immutable(&self, name: &VariableName) -> bool {
        self.immutable_paths().contains(&self.path_of(name))
    }

    fn path_of(&self, name: &VariableName) -> PathBuf {
        self.dir.join(name.to_string())
    }

    fn immutable_paths(&self) -> MutexGuard<'_, BTreeSet<PathBuf>> {
        self.immutable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn errno(errno: Errno) -> io::Error {
    io::Error::from_raw_os_error(errno.raw_os_error())
}

impl VariableFiles for DirStore {
    fn clear_immutable(&self, path: &Path) -> io::Result<()> {
        self.immutable_paths().remove(path);
        Ok(())
    }

    fn write_contents(&self, path: &Path, bytes: &[u8]) -> io::Result<usize> {
        if self.immutable_paths().contains(path) {
            return Err(errno(Errno::PERM));
        }
        if self.full.load(Ordering::Relaxed) {
            return Err(errno(Errno::NOSPC));
        }
        let created = !path.exists();
        fs::write(path, bytes)?;
        if created {
            self.immutable_paths().insert(path.to_owned());
        }
        Ok(bytes.len())
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        if self.immutable_paths().contains(path) {
            return Err(errno(Errno::PERM));
        }
        fs::remove_file(path)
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
        match fs::read(self.path_of(name)) {
            Ok(bytes) => Variable::from_efivarfs(&bytes)
                .map(Some)
                .map_err(|_| not_a_variable(&name.to_string())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn write(&self, name: &VariableName, variable: &Variable) -> io::Result<()> {
        refuse_unless_ours(name)?;
        variable_files::replace_variable(self, &self.path_of(name), name, variable)
    }

    fn delete(&self, name: &VariableName) -> io::Result<()> {
        refuse_unless_ours(name)?;
        variable_files::delete_variable(self, &self.path_of(name))
    }
}
