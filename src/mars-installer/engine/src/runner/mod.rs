mod child_fds;
mod dry_run;
#[cfg(feature = "test-support")]
mod fake;
mod locked_bytes;
mod real;
mod tool_call;
mod tool_paths;

pub use dry_run::DryRunner;
#[cfg(feature = "test-support")]
pub use fake::FakeRunner;
#[cfg(feature = "test-support")]
pub use fake::RecordedCall;
pub use locked_bytes::LOCKED_CAPACITY;
pub use locked_bytes::LockedBytes;
pub use real::RealRunner;
pub use tool_call::ChildFd;
pub use tool_call::Effect;
pub use tool_call::Interruption;
pub use tool_call::RunError;
pub use tool_call::SecretInput;
pub use tool_call::SecretKind;
pub use tool_call::ToolCall;
pub use tool_call::ToolOutput;
pub use tool_paths::ARCH_CHROOT;
pub use tool_paths::BASH;
pub use tool_paths::BLKID;
pub use tool_paths::BLOCKDEV;
pub use tool_paths::BOOTCTL;
pub use tool_paths::BTRFS;
pub use tool_paths::BTRFSTUNE;
pub use tool_paths::CHPASSWD;
pub use tool_paths::CRYPTENROLL;
pub use tool_paths::CRYPTSETUP;
pub use tool_paths::DMSETUP;
pub use tool_paths::DUMPE2FS;
pub use tool_paths::E2FSCK;
pub use tool_paths::EFIBOOTMGR;
pub use tool_paths::ENV;
pub use tool_paths::FINDMNT;
pub use tool_paths::FSCK_FAT;
pub use tool_paths::HEAD;
pub use tool_paths::LOCALE_GEN;
pub use tool_paths::LSBLK;
pub use tool_paths::LSINITCPIO;
pub use tool_paths::MDIR;
pub use tool_paths::MKFS_VFAT;
pub use tool_paths::MKINITCPIO;
pub use tool_paths::MOUNT;
pub use tool_paths::NTFSCAT;
pub use tool_paths::NTFSINFO;
pub use tool_paths::NTFSLS;
pub use tool_paths::NTFSRESIZE;
pub use tool_paths::PACMAN;
pub use tool_paths::PACMAN_KEY;
pub use tool_paths::PARTX;
pub use tool_paths::PASSWD;
pub use tool_paths::RESIZE2FS;
pub use tool_paths::SBCTL;
pub use tool_paths::SFDISK;
pub use tool_paths::SH;
pub use tool_paths::SYNC;
pub use tool_paths::SYSTEMCTL;
pub use tool_paths::UDEVADM;
pub use tool_paths::UMOUNT;
pub use tool_paths::USERADD;
pub use tool_paths::USERDEL;
pub use tool_paths::USERMOD;
pub use tool_paths::WIPEFS;
pub use tool_paths::XFS_REPAIR;

pub trait Runner {
    fn run(&self, call: &ToolCall<'_>)
    -> impl Future<Output = Result<ToolOutput, RunError>> + Send;
}
