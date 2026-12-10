use std::fs;
use std::path::Path;

const LID_FOLDER: &str = "proc/acpi/button/lid";
const STATE_FILE: &str = "state";
const SHUT_WORD: &str = "closed";

#[must_use]
pub fn is_shut(root: &Path) -> bool {
    fs::read_dir(root.join(LID_FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|lid| fs::read_to_string(lid.path().join(STATE_FILE)).ok())
        .any(|state| state.contains(SHUT_WORD))
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    #[test]
    fn any_lid_saying_closed_is_shut() {
        let root = env::temp_dir().join(format!("mars-util-lid-{}", process::id()));
        fs::remove_dir_all(&root).ok();
        assert!(!is_shut(&root));
        let first = root.join(LID_FOLDER).join("LID0");
        let second = root.join(LID_FOLDER).join("LID1");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(first.join(STATE_FILE), "state:      open\n").unwrap();
        fs::write(second.join(STATE_FILE), "state:      open\n").unwrap();
        let open = is_shut(&root);
        fs::write(second.join(STATE_FILE), "state:      closed\n").unwrap();
        let shut = is_shut(&root);
        fs::remove_dir_all(&root).unwrap();
        assert!(!open);
        assert!(shut);
    }
}
