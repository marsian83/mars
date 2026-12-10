use mars_core_kit::{hub, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_display::modules::display;
    use mars_core_idle::modules::idle;

    pub mod power;
}
