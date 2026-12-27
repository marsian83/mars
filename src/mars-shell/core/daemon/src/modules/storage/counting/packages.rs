use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use mars_pacman::{OwnPackages, Record};

const KERNELS: &str = "usr/lib/modules";
const KERNEL_NAME_FILE: &str = "pkgbase";
const HEADERS: &str = "-headers";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Installed {
    pub(super) mars: u64,
    pub(super) apps: Vec<(String, u64)>,
}

fn kernels(root: &Path) -> Vec<String> {
    let Ok(versions) = fs::read_dir(root.join(KERNELS)) else {
        return Vec::new();
    };
    versions
        .flatten()
        .filter_map(|version| fs::read_to_string(version.path().join(KERNEL_NAME_FILE)).ok())
        .map(|name| name.trim().to_string())
        .flat_map(|name| [format!("{name}{HEADERS}"), name])
        .collect()
}

#[must_use]
pub(super) fn installed(root: &Path, pacman_db: &Path, own: &OwnPackages) -> Installed {
    let Ok(folders) = fs::read_dir(pacman_db.join("local")) else {
        return Installed::default();
    };
    let packages: Vec<Record> = folders
        .flatten()
        .filter_map(|folder| fs::read(folder.path().join("desc")).ok())
        .map(|desc| Record::of(&String::from_utf8_lossy(&desc)))
        .collect();
    let kernels = kernels(root);
    split(&packages, |name| {
        own.is_needed(name) || kernels.iter().any(|kernel| kernel == name)
    })
}

fn split(packages: &[Record], is_needed: impl Fn(&str) -> bool) -> Installed {
    let mut answers: HashMap<&str, Vec<usize>> = HashMap::new();
    for (at, package) in packages.iter().enumerate() {
        for name in package.answers_to() {
            answers.entry(name).or_default().push(at);
        }
    }
    let mut mars: HashSet<usize> = HashSet::new();
    let mut to_look_at: Vec<usize> = (0..packages.len())
        .filter(|at| is_needed(&packages[*at].name))
        .collect();
    while let Some(at) = to_look_at.pop() {
        if mars.insert(at) {
            let needs = packages[at].needs.iter();
            to_look_at.extend(
                needs
                    .filter_map(|name| answers.get(name.as_str()))
                    .flatten(),
            );
        }
    }
    let mut found = Installed::default();
    for (at, package) in packages.iter().enumerate() {
        if mars.contains(&at) {
            found.mars += package.bytes;
        } else {
            found.apps.push((package.name.clone(), package.bytes));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mars_is_its_own_packages_and_all_they_need_by_any_name() {
        let packages = [
            "%NAME%\nmars-part\n\n%SIZE%\n10\n\n%DEPENDS%\nlibsound.so=1-64\nshell>=2\n\n",
            "%NAME%\nsound\n\n%SIZE%\n20\n\n%PROVIDES%\nlibsound.so=1-64\n\n%DEPENDS%\nbase-lib\n\n",
            "%NAME%\nbase-lib\n\n%SIZE%\n30\n\n%DEPENDS%\nsound\n\n",
            "%NAME%\nshell\n\n%SIZE%\n40\n\n",
            "%NAME%\neditor\n\n%SIZE%\n500\n\n%DEPENDS%\nbase-lib\n\n",
        ];
        let found = split(&packages.map(Record::of), |name| name == "mars-part");
        assert_eq!(found.mars, 100);
        assert_eq!(found.apps, [("editor".to_string(), 500)]);
    }
}
