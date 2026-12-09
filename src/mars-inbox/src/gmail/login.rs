//! The account's address and app password, kept in its state folder, readable by you alone.

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::Result;

const FILE: &str = "login";

#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    pub address: String,
    pub password: String,
}

impl Login {
    /// As typed: an app password is shown in groups of four, and works without the spaces.
    pub fn typed(address: &str, password: &str) -> Self {
        Self {
            address: address.trim().to_string(),
            password: password.chars().filter(|c| !c.is_whitespace()).collect(),
        }
    }

    fn file(dir: &Path) -> PathBuf {
        dir.join(FILE)
    }

    pub fn load(dir: &Path) -> Option<Self> {
        let kept = fs::read_to_string(Self::file(dir)).ok()?;
        let (address, password) = kept.split_once('\n')?;
        Some(Self::typed(address, password))
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(Self::file(dir))?;
        file.write_all(format!("{}\n{}\n", self.address, self.password).as_bytes())?;
        Ok(())
    }

    pub fn forget(dir: &Path) -> Result<()> {
        match fs::remove_file(Self::file(dir)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::Login;

    #[test]
    fn a_login_is_kept_for_you_alone_and_read_back_as_typed() {
        let dir = std::env::temp_dir().join(format!("mars-inbox-login-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let login = Login::typed(" you@example.com ", "abcd efgh ijkl mnop");
        assert_eq!(login.password, "abcdefghijklmnop");
        login.save(&dir).unwrap();
        assert_eq!(
            std::fs::metadata(dir.join("login"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(Login::load(&dir), Some(login));
        Login::forget(&dir).unwrap();
        assert_eq!(Login::load(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
