use mars_core_kit::{mailbox, module};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    use mars_core_files::modules::drives;
    use mars_core_settings::modules::settings;

    pub mod viewer;
}
