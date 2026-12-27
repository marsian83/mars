use mars_core_kit::{mailbox, module};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_theme_settings::modules::theme;

    pub mod accessibility;
}
