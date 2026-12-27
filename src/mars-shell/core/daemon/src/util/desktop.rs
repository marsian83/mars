mod app_index;
mod entry;
mod entry_file;
mod environment;
mod finding;
mod installed_apps;
mod launcher_folders;

pub use app_index::{App, AppIndex};
pub use entry::Action;
pub use entry::{Entry, StartError};
pub use entry_file::{icon_string, installed, localized, semicolon_list};
pub use environment::{current_desktops, data_dirs, languages, path_dirs};
pub use finding::all;
pub use installed_apps::{
    INSTALLED_APPS_TOPIC, application_folders_changed_at, forget_installed_apps, installed_apps,
};
pub use launcher_folders::{LauncherFolders, LauncherNews};

pub const VSCODE_DESKTOP_IDS: [&str; 4] = [
    "com.microsoft.VSCode.desktop",
    "code.desktop",
    "code-oss.desktop",
    "visual-studio-code.desktop",
];

#[cfg(test)]
mod tests;
