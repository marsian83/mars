use mars_core_kit::{args, hub, mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_files::modules::files;
    use mars_core_launch::modules::launch;
    use mars_core_viewer::modules::viewer;

    pub mod handlers;
    pub mod spawn;
}
