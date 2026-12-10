use mars_core_kit::{args, hub, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_display::modules::display;

    pub mod osd;
}
