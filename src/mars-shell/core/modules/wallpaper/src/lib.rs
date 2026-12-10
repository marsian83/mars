use mars_core_kit::{hub, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_depth::modules::depth;
    use mars_core_theme_settings::modules::theme;

    pub mod wallpaper;
}
