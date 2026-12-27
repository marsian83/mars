pub mod desc;
mod desc_archive;
#[cfg(any(test, feature = "test-fixtures"))]
pub mod fixtures;
mod own_packages;
mod relation;
mod repos;
mod sync_db;
mod vercmp;
mod zstd_frames;

pub use desc_archive::DamagedArchive;
pub use desc_archive::for_each_desc;
pub use own_packages::OwnPackages;
pub use relation::Bound;
pub use relation::Relation;
pub use repos::Ignored;
pub use repos::PACMAN_CONF;
pub use repos::config_files;
pub use repos::configured_repos;
pub use repos::log_file;
pub use repos::repo_servers;
pub use sync_db::SYNC_FOLDER;
pub use sync_db::SyncDbError;
pub use sync_db::db_file;
pub use sync_db::versions_in;
pub use vercmp::vercmp;
