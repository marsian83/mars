use std::io::ErrorKind;
use std::path::Path;

use tokio::fs::OpenOptions;

pub(crate) async fn first_this_login(login_dir: &Path, name: &str) -> bool {
    let mark = login_dir.join(name);
    let made = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&mark)
        .await;
    match made {
        Ok(_) => true,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => false,
        Err(error) => {
            log::warn!("{}: {error}", mark.display());
            false
        }
    }
}
