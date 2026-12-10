use mars_core_kit::{args, hub, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_handlers::modules::spawn;
    use mars_core_launcher::modules::launcher;

    pub mod calendar;
}
