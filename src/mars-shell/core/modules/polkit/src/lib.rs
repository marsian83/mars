use mars_core_kit::{hub, mailbox, module, options, stall, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_fingerprint::modules::fingerprint;

    pub mod polkit;
}
