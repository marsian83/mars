use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

const PARTIAL_SUFFIX: &str = ".partial";

pub(crate) fn write_result<T: Serialize>(dir: &Path, name: &str, result: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(result).map_err(io::Error::other)?;
    let partial = dir.join(format!("{name}{PARTIAL_SUFFIX}"));
    fs::write(&partial, bytes)?;
    fs::rename(&partial, dir.join(name))
}

pub(crate) async fn read_result<T: DeserializeOwned>(dir: &Path, name: &str) -> Option<T> {
    let bytes = tokio::fs::read(dir.join(name)).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_reads_back_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        write_result(dir.path(), "result.json", &vec![1_u32, 2, 3]).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let read: Option<Vec<u32>> = runtime.block_on(read_result(dir.path(), "result.json"));
        assert_eq!(read, Some(vec![1, 2, 3]));
        let missing: Option<Vec<u32>> = runtime.block_on(read_result(dir.path(), "other.json"));
        assert_eq!(missing, None);
        assert!(!dir.path().join("result.json.partial").exists());
    }
}
