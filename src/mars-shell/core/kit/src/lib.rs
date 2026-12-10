#[path = "../../daemon/src/args.rs"]
pub mod args;
#[path = "../../daemon/src/cmdlog.rs"]
pub mod cmdlog;
#[path = "../../daemon/src/hang_up.rs"]
pub mod hang_up;
#[path = "../../daemon/src/hub/mod.rs"]
pub mod hub;
#[path = "../../daemon/src/mailbox.rs"]
pub mod mailbox;
#[path = "../../daemon/src/module.rs"]
pub mod module;
#[path = "../../daemon/src/options.rs"]
pub mod options;
#[path = "../../daemon/src/stall.rs"]
pub mod stall;
#[path = "../../daemon/src/util/mod.rs"]
pub mod util;

pub const EXIT_PANICKED: i32 = 101;

#[cfg(test)]
helper_child_test!(util::helper::tests::answer);

#[cfg(test)]
mars_core_testkit::dead_mount_holder_test!();
