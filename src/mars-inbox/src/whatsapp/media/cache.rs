use std::path::PathBuf;

use crate::whatsapp::Wa;

pub(in crate::whatsapp) fn file_name(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

pub(in crate::whatsapp) fn keep_thumb(wa: &Wa, chat: &str, id: &str, preview: &[u8]) -> String {
    let path = wa
        .media
        .join(file_name(chat))
        .join(format!("{}.thumb", file_name(id)));
    if !path.exists() {
        std::fs::create_dir_all(path.parent().unwrap_or(&wa.media)).ok();
        std::fs::write(&path, preview).ok();
    }
    path.to_string_lossy().into_owned()
}

pub(super) fn poster_path(wa: &Wa, chat: &str, id: &str) -> PathBuf {
    wa.media
        .join(file_name(chat))
        .join(format!("{}.poster.jpg", file_name(id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_stays_in_its_folder() {
        assert_eq!(file_name("12@g.us/../x"), "12_g_us____x");
    }
}
