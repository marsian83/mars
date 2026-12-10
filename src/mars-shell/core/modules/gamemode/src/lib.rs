use mars_core_kit::{mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_handlers::modules::spawn;
    use mars_core_theme_settings::modules::theme;

    pub mod gamemode;
}
