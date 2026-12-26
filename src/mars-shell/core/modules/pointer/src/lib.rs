use mars_core_kit::{mailbox, module, options, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_hypr_socket::modules::hypr;
    use mars_core_theme_settings::modules::theme;

    pub mod pointer;
}

#[cfg(test)]
mars_core_kit::helper_child_test!(modules::pointer::stage_pointer);
