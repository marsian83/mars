use mars_core_kit::{mailbox, module, util};

#[path = "../../../daemon/src/modules"]
pub mod modules {
    pub mod theme {
        pub mod choice;
        pub mod colors;
        pub mod ghostty_file;
        pub mod reduced_transparency;
        pub mod rendering;
        pub mod schemes;
        pub mod settings_file;
        pub mod trial;
    }
}
