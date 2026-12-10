use mars_core_kit::{mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_hypr_socket::modules::hypr;

    pub mod gesture;
}
