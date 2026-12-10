use mars_core_kit::{mailbox, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    pub mod theme {
        pub mod choice;
        pub mod colors;
        pub mod rendering;
        pub mod schemes;
        pub mod settings_file;
        pub mod trial;
    }
}
