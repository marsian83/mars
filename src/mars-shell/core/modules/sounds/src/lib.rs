use mars_core_kit::{mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_clicks::modules::clicks;
    use mars_core_theme_settings::modules::theme;

    pub mod sounds;
}
