use std::path::Path;

pub(crate) fn cached(file: &Path) -> Option<String> {
    file.metadata()
        .is_ok_and(|m| m.len() > 0)
        .then(|| file.to_string_lossy().into_owned())
}
