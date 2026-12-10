use mars_core_kit::{hub, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_bar::modules::bar;
    use mars_core_input::modules::input;
    use mars_core_launch::modules::launch;
    use mars_core_theme_settings::modules::theme;
    use mars_core_windows::modules::windows;

    pub mod hypr;
}
