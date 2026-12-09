mod app_index;
mod entry;
mod entry_file;
mod environment;
mod finding;
mod installed_apps;

pub(crate) use app_index::{App, AppIndex};
#[cfg(test)]
pub(crate) use entry::Action;
pub(crate) use entry::{Entry, StartError};
pub(crate) use entry_file::{icon_string, installed, localized, semicolon_list};
pub(crate) use environment::{current_desktops, data_dirs, languages, path_dirs};
pub(crate) use finding::{all, find};
pub(crate) use installed_apps::{
    application_folders_changed_at, forget_installed_apps, installed_apps,
};

pub(crate) const VSCODE_DESKTOP_IDS: [&str; 4] = [
    "com.microsoft.VSCode.desktop",
    "code.desktop",
    "code-oss.desktop",
    "visual-studio-code.desktop",
];

#[cfg(test)]
mod tests;
