use std::fs;
use std::path::Path;

use tokio::task;

use crate::util::people::who_can_sign_in;
use crate::util::root_socket;
use crate::util::root_socket::READ_WITHIN;
use crate::util::system_root;

const DESKTOPS: &str = "run/mars/desktops.sock";
const LAST: &str = "var/lib/mars-desktops/last";
const USED: &str = "used";

pub(super) async fn told() {
    let telling = task::spawn_blocking(|| {
        let root = system_root();
        if !is_news(&root, rustix::process::getuid().as_raw()) {
            return;
        }
        if let Err(error) = root_socket::asked(&root.join(DESKTOPS), USED, READ_WITHIN) {
            log::warn!("session: who used the computer last isn't kept: {error}");
        }
    });
    if let Err(error) = telling.await {
        log::warn!("session: who used the computer last isn't kept: {error}");
    }
}

fn is_news(root: &Path, my_uid: u32) -> bool {
    let people = who_can_sign_in(root);
    let last = fs::read_to_string(root.join(LAST)).unwrap_or_default();
    people.len() > 1
        && people
            .iter()
            .any(|person| person.uid == my_uid && person.name != last.trim())
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    const ALICE: &str = "alice:x:1000:1000::/home/alice:/usr/bin/zsh\n";
    const BOB: &str = "bob:x:1001:1001::/home/bob:/usr/bin/zsh\n";

    #[test]
    fn only_another_person_than_the_last_one_is_news_and_nobody_is_with_one_person() {
        let root = env::temp_dir().join(format!("mars-core-used-{}", process::id()));
        fs::create_dir_all(root.join("etc")).unwrap();
        fs::create_dir_all(root.join("var/lib/mars-desktops")).unwrap();
        fs::write(root.join("etc/passwd"), ALICE).unwrap();
        assert!(!is_news(&root, 1000));
        fs::write(root.join("etc/passwd"), format!("{ALICE}{BOB}")).unwrap();
        assert!(is_news(&root, 1000));
        fs::write(root.join(LAST), "alice\n").unwrap();
        assert!(!is_news(&root, 1000));
        assert!(is_news(&root, 1001));
        assert!(!is_news(&root, 970));
        fs::remove_dir_all(&root).unwrap();
    }
}
