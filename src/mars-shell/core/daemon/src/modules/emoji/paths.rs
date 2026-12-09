use std::path::PathBuf;

use crate::util::xdg;

pub(super) fn data_dir() -> PathBuf {
    mars_prefix::share().join("data")
}

pub(super) fn state_file() -> PathBuf {
    xdg::state().join("mars/emoji.json")
}

pub(super) fn kitchen_file() -> PathBuf {
    xdg::cache().join("mars/emoji-kitchen-v2.tsv")
}

pub(super) fn sticker_dir() -> PathBuf {
    kitchen_file().with_file_name("emoji-kitchen")
}
