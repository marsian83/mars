use mars_core_kit::{hub, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_handlers::modules::spawn;
    use mars_core_hypr_socket::modules::hypr;
    use mars_core_launch::modules::launch;
    use mars_core_theme_settings::modules::theme;
    use mars_core_windows::modules::windows;

    pub mod dock;
    pub mod switcher;
}
