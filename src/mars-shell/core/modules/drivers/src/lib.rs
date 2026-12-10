use mars_core_kit::{args, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_about::modules::about;
    use mars_core_activity::modules::activity;

    pub mod drivers;
}
