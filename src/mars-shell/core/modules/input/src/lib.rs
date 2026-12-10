use mars_core_kit::{mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_gesture::modules::gesture;
    use mars_core_hypr_socket::modules::hypr;
    use mars_core_theme_settings::modules::theme;

    pub mod input;
}
