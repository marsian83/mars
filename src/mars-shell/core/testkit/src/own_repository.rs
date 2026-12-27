use std::env;
use std::path::Path;
use std::process::Command;

const GIT_VARIABLES: &[u8] = b"GIT_";
const ALONE: [(&str, &str); 6] = [
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_AUTHOR_NAME", "Alice"),
    ("GIT_AUTHOR_EMAIL", "alice@example.org"),
    ("GIT_COMMITTER_NAME", "Alice"),
    ("GIT_COMMITTER_EMAIL", "alice@example.org"),
];

pub fn without_git_variables(command: &mut Command) -> &mut Command {
    for (name, _) in env::vars_os() {
        if name.as_encoded_bytes().starts_with(GIT_VARIABLES) {
            command.env_remove(name);
        }
    }
    command
}

#[expect(
    clippy::must_use_candidate,
    reason = "most calls are made for what they do to the repository"
)]
pub fn git(folder: &Path, arguments: &[&str]) -> String {
    let above = folder.parent().expect("a test's repository has a folder");
    let output = without_git_variables(&mut Command::new("git"))
        .envs(ALONE)
        .env("GIT_CEILING_DIRECTORIES", above)
        .arg("-C")
        .arg(folder)
        .args(arguments)
        .output()
        .expect("git starts");
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "git {arguments:?}: {said}");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process;

    use super::*;
    use crate::running_only;

    const FOLDER: &str = "MARS_TEST_REPOSITORY";

    struct Folder(PathBuf);

    impl Folder {
        fn made(name: &str) -> Folder {
            let folder = env::temp_dir().join(format!("mars-own-repo-{}-{name}", process::id()));
            fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }

        fn sub(&self, name: &str) -> PathBuf {
            let folder = self.0.join(name);
            fs::create_dir_all(&folder).unwrap();
            folder
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    fn started(folder: &Path) {
        git(folder, &["init", "--quiet"]);
        fs::write(folder.join("kept"), "text").unwrap();
        git(folder, &["add", "kept"]);
        git(folder, &["commit", "--quiet", "--message", "first"]);
    }

    #[test]
    fn a_repository_is_made_where_the_child_was_told() {
        if let Some(folder) = env::var_os(FOLDER) {
            started(Path::new(&folder));
        }
    }

    #[test]
    fn the_repository_the_environment_names_is_left_alone() {
        let world = Folder::made("named");
        let (named, own) = (world.sub("named"), world.sub("own"));
        started(&named);
        let index = fs::read(named.join(".git/index")).unwrap();
        let ran =
            running_only("own_repository::tests::a_repository_is_made_where_the_child_was_told")
                .env("GIT_DIR", named.join(".git"))
                .env("GIT_WORK_TREE", &named)
                .env("GIT_INDEX_FILE", named.join(".git/index"))
                .env(FOLDER, &own)
                .status()
                .unwrap();
        assert!(ran.success());
        assert_eq!(git(&own, &["rev-list", "--count", "HEAD"]), "1");
        assert_eq!(git(&named, &["rev-list", "--count", "--all"]), "1");
        assert_eq!(fs::read(named.join(".git/index")).unwrap(), index);
    }

    #[test]
    #[should_panic(expected = "not a git repository")]
    fn a_repository_above_the_folder_is_not_used() {
        let world = Folder::made("above");
        started(&world.0);
        git(&world.sub("inside"), &["status"]);
    }
}
