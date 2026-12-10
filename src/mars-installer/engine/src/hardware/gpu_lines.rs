use std::collections::BTreeMap;

use super::GpuMaker;

const PACKAGES_TXT: &str = include_str!("../../../../../packages.txt");
const OPTIONAL_MARK: &str = "optional:";
const GONE_MARK: &str = "gone:";
const AUR_MARK: &str = "aur:";

pub(super) fn gpu_packages() -> BTreeMap<GpuMaker, Vec<String>> {
    gpu_packages_in(PACKAGES_TXT)
}

fn gpu_packages_in(packages_txt: &str) -> BTreeMap<GpuMaker, Vec<String>> {
    let mut packages: BTreeMap<GpuMaker, Vec<String>> = BTreeMap::new();
    for line in packages_txt.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some((mark, rest)) = words.split_first() else {
            continue;
        };
        let Some(maker) = GpuMaker::with_mark(mark) else {
            continue;
        };
        let rest = rest.strip_prefix(&[OPTIONAL_MARK]).unwrap_or(rest);
        if rest.first() == Some(&GONE_MARK) {
            continue;
        }
        let names = rest.strip_prefix(&[AUR_MARK]).unwrap_or(rest);
        packages
            .entry(maker)
            .or_default()
            .extend(names.iter().map(|name| package_name(name)));
    }
    packages
}

fn package_name(word: &str) -> String {
    word.split(['<', '>', '='])
        .next()
        .unwrap_or(word)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_maker_gets_the_names_on_its_lines() {
        let text = "# gpu-intel: not this\nmesa\ngpu-intel: vulkan-intel intel-media-driver\n\
            gpu-amd: optional: vulkan-radeon>=25.0\ngpu-amd: gone: amdvlk\ngpu-nvidia: vulkan-nouveau\n";
        let packages = gpu_packages_in(text);
        assert_eq!(
            packages[&GpuMaker::Intel],
            ["vulkan-intel", "intel-media-driver"]
        );
        assert_eq!(packages[&GpuMaker::Amd], ["vulkan-radeon"]);
        assert_eq!(packages[&GpuMaker::Nvidia], ["vulkan-nouveau"]);
    }

    #[test]
    fn the_repo_lists_packages_for_every_maker() {
        let packages = gpu_packages();
        for maker in [GpuMaker::Intel, GpuMaker::Amd, GpuMaker::Nvidia] {
            assert!(
                packages.get(&maker).is_some_and(|names| !names.is_empty()),
                "{maker:?}"
            );
        }
    }
}
