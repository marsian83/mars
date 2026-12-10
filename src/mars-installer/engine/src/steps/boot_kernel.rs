use super::Scope;
use super::StepError;
use super::target::EspPlace;
use super::target::TargetFiles;
use super::target::boot_files;
use super::target::boot_files::Kernel;
use super::target::failures;

const KERNEL: &str = "find the kernel";
const PACKAGE_DATABASE: &str = "/var/lib/pacman/local";
const PACKAGE_FILE_LIST: &str = "files";

pub(crate) async fn kernel_to_start(
    files: &TargetFiles<'_>,
    esp: &EspPlace,
    scope: Scope,
) -> Result<Kernel, StepError> {
    let kernels = kernels_in_modules(files).await?;
    let kernel = match scope {
        Scope::Fresh => only_one(kernels, files)?,
        Scope::Repair => the_one_mars_starts(kernels, files, esp).await?,
    };
    if is_package_name(&kernel.package) {
        Ok(kernel)
    } else {
        Err(failures::not_as_planned(
            KERNEL,
            "its pkgbase is not a package name",
            files.effect,
        ))
    }
}

async fn kernels_in_modules(files: &TargetFiles<'_>) -> Result<Vec<Kernel>, StepError> {
    let mut kernels = Vec::new();
    for version in files.names_in(boot_files::MODULES).await? {
        let package_file = format!("{}/{version}/pkgbase", boot_files::MODULES);
        if files.is_regular_file(&package_file).await? {
            let package = files.read_text(&package_file).await?.trim().to_owned();
            kernels.push(Kernel { version, package });
        }
    }
    Ok(kernels)
}

fn only_one(kernels: Vec<Kernel>, files: &TargetFiles<'_>) -> Result<Kernel, StepError> {
    match <[Kernel; 1]>::try_from(kernels) {
        Ok([kernel]) => Ok(kernel),
        Err(kernels) => Err(failures::not_as_planned(
            KERNEL,
            &format!("the system holds {} kernels, not one", kernels.len()),
            files.effect,
        )),
    }
}

async fn the_one_mars_starts(
    kernels: Vec<Kernel>,
    files: &TargetFiles<'_>,
    esp: &EspPlace,
) -> Result<Kernel, StepError> {
    let mut installed = Vec::new();
    for kernel in kernels {
        if installed_by_its_package(files, &kernel).await? {
            installed.push(kernel);
        }
    }
    if installed.len() <= 1 {
        return only_one(installed, files);
    }
    let mut preset_for_mars = Vec::new();
    for kernel in installed {
        if preset_builds_marss_image(files, &kernel, esp).await? {
            preset_for_mars.push(kernel);
        }
    }
    only_one(preset_for_mars, files)
}

async fn installed_by_its_package(
    files: &TargetFiles<'_>,
    kernel: &Kernel,
) -> Result<bool, StepError> {
    let image = kernel.image_in_modules();
    let listed_as = image.trim_start_matches('/');
    for folder in files.names_in(PACKAGE_DATABASE).await? {
        if package_name_of(&folder) != Some(kernel.package.as_str()) {
            continue;
        }
        let list_path = format!("{PACKAGE_DATABASE}/{folder}/{PACKAGE_FILE_LIST}");
        let list = files.read_text(&list_path).await?;
        if list.lines().any(|line| line == listed_as) {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn preset_builds_marss_image(
    files: &TargetFiles<'_>,
    kernel: &Kernel,
    esp: &EspPlace,
) -> Result<bool, StepError> {
    let preset = kernel.preset_path();
    if !files.is_regular_file(&preset).await? {
        return Ok(false);
    }
    let wanted = boot_files::uki_line(esp);
    let text = files.read_text(&preset).await?;
    Ok(text.lines().any(|line| line.trim() == wanted))
}

fn package_name_of(database_folder: &str) -> Option<&str> {
    database_folder.rsplitn(3, '-').nth(2)
}

fn is_package_name(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && name.chars().all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || "._+-".contains(character)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_database_folder_names_its_package_before_version_and_release() {
        assert_eq!(package_name_of("linux-6.18.1.arch1-1"), Some("linux"));
        assert_eq!(package_name_of("linux-lts-6.12.9-1"), Some("linux-lts"));
        assert_eq!(
            package_name_of("linux-zen-6.18.1.zen1-1"),
            Some("linux-zen")
        );
        assert_eq!(package_name_of("ALPM_DB_VERSION"), None);
        assert_eq!(package_name_of("a-1"), None);
    }
}
