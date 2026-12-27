use crate::desc::sections;

const APPLICATIONS_FOLDER: &str = "usr/share/applications/";
const DESKTOP_SUFFIX: &str = ".desktop";
const FILES_SECTION: &str = "FILES";

pub fn launchers_in(files_list: &str) -> impl Iterator<Item = &str> {
    sections(files_list)
        .filter(|section| section.key == FILES_SECTION)
        .flat_map(|section| section.value.lines())
        .filter_map(|path| path.strip_prefix(APPLICATIONS_FOLDER))
        .filter(|name| name.ends_with(DESKTOP_SUFFIX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launcher_is_a_desktop_file_anywhere_under_the_applications_folder() {
        let files = "%FILES%\nopt/pad/pad.desktop\nusr/share/applications/\n\
            usr/share/applications/pad.desktop\nusr/share/applications/old/pad.desktop\n\
            usr/share/applications/mimeinfo.cache\n\n%BACKUP%\n\
            usr/share/applications/kept.desktop\tabc\n\n";
        let found: Vec<&str> = launchers_in(files).collect();
        assert_eq!(found, ["pad.desktop", "old/pad.desktop"]);
        assert_eq!(launchers_in("").count(), 0);
    }
}
