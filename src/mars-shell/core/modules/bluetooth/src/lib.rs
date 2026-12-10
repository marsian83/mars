use mars_core_kit::{mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_idle::modules::idle;
    use mars_core_media::modules::media;

    pub mod bluetooth;
}
