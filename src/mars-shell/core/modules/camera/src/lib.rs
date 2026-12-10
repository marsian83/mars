use mars_core_kit::{args, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_settings::modules::settings;
    use mars_core_theme_settings::modules::theme;

    pub mod camera;
}
