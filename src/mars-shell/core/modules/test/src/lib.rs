use mars_core_kit::{mailbox, module};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_notify::modules::notify;

    pub mod test;
}
