mod dead_mount;
mod fuse_holder;
mod own_repository;
pub mod steam_app_info;
mod test_process;

pub use dead_mount::DeadMount;
pub use fuse_holder::hold_when_started_as_the_holder;
pub use own_repository::git;
pub use own_repository::without_git_variables;
pub use test_process::running_only;

#[macro_export]
macro_rules! dead_mount_holder_test {
    () => {
        #[test]
        fn dead_mount_holder() {
            $crate::hold_when_started_as_the_holder();
        }
    };
}

#[cfg(test)]
dead_mount_holder_test!();
