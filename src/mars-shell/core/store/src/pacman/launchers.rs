use mars_pacman::launchers_in;

const APPLICATIONS_FOLDER: &str = "usr/share/applications/";
const ENTRY_GROUP: &str = "[Desktop Entry]";

pub(super) fn shown_launchers(
    files_list: &str,
    entry_text: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    launchers_in(files_list)
        .filter(|name| !name.contains('/'))
        .filter(|name| {
            entry_text(&format!("{APPLICATIONS_FOLDER}{name}"))
                .is_some_and(|text| is_shown_application(&text))
        })
        .map(str::to_owned)
        .collect()
}

fn is_shown_application(entry: &str) -> bool {
    let mut in_entry_group = false;
    let mut application = false;
    for line in entry.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry_group = line == ENTRY_GROUP;
            continue;
        }
        if !in_entry_group {
            continue;
        }
        match line
            .split_once('=')
            .map(|(key, value)| (key.trim(), value.trim()))
        {
            Some(("Type", kind)) => application = kind == "Application",
            Some(("NoDisplay" | "Hidden", "true")) => return false,
            _ => {}
        }
    }
    application
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES_LIST: &str = "%FILES%\nopt/\nopt/Kiro/kiro\nusr/\nusr/share/\n\
        usr/share/applications/\nusr/share/applications/kiro-url-handler.desktop\n\
        usr/share/applications/kiro.desktop\nusr/share/applications/old/x.desktop\n\
        usr/share/applications/mimeinfo.cache\n\n%BACKUP%\netc/kiro.conf\tabc\n\n";

    fn entry_of(path: &str) -> Option<String> {
        match path {
            "usr/share/applications/kiro.desktop" => {
                Some("[Desktop Entry]\nType=Application\nName=Kiro\nExec=kiro\n".to_owned())
            }
            "usr/share/applications/kiro-url-handler.desktop" => {
                Some("[Desktop Entry]\nType=Application\nNoDisplay=true\nExec=kiro %U\n".to_owned())
            }
            _ => None,
        }
    }

    #[test]
    fn only_visible_applications_the_package_installed_are_launchers() {
        assert_eq!(shown_launchers(FILES_LIST, entry_of), ["kiro.desktop"]);
    }

    #[test]
    fn a_hidden_key_in_an_action_group_does_not_hide_the_entry() {
        let entry = "[Desktop Entry]\nType=Application\n\n[Desktop Action New]\nNoDisplay=true\n";
        assert!(is_shown_application(entry));
        assert!(!is_shown_application(
            "[Desktop Entry]\nType=Link\nURL=https://example.org\n"
        ));
        assert!(!is_shown_application(
            "[Desktop Entry]\nType=Application\nHidden=true\n"
        ));
    }

    #[test]
    fn a_package_without_launchers_has_none() {
        assert!(shown_launchers("%FILES%\nusr/\nusr/bin/claude\n\n", entry_of).is_empty());
    }
}
