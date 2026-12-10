use mars_core_kit::{args, hub, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_handlers::modules::spawn;
    use mars_core_hypr_socket::modules::hypr;
    use mars_core_idle::modules::idle;
    use mars_core_settings::modules::settings;
    use mars_core_theme_settings::modules::theme;

    pub mod arrangement;
    pub mod link;
}
