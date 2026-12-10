use mars_core_kit::{args, hub, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_theme_settings::modules::theme;

    pub mod fingerprint;
}
