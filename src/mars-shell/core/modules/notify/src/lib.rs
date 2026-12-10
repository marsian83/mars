use mars_core_kit::{args, mailbox, module, options, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_sounds::modules::sounds;

    pub mod notify;
}
