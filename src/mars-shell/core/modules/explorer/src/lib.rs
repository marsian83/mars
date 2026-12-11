use mars_core_kit::{args, hub, mailbox, module, options, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_files::modules::drives;
    use mars_core_files::modules::fileops;
    use mars_core_files::modules::files;
    use mars_core_settings::modules::settings;
    use mars_core_theme_settings::modules::theme;

    pub mod explorer;
}

#[cfg(test)]
mars_core_testkit::dead_mount_holder_test!();
