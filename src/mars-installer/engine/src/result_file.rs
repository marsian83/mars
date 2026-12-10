use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;

const PARTIAL_SUFFIX: &str = ".partial";

#[derive(Debug, thiserror::Error)]
pub(crate) enum ResultFileError {
    #[error("reading {}: {source}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{} is not a whole result: {source}", path.display())]
    Corrupt {
        path: PathBuf,
        source: serde_json::Error,
    },
}

pub(crate) fn write_result<T: Serialize>(dir: &Path, name: &str, result: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(result).map_err(io::Error::other)?;
    let partial = dir.join(format!("{name}{PARTIAL_SUFFIX}"));
    fs::write(&partial, bytes)?;
    fs::rename(&partial, dir.join(name))
}

pub(crate) async fn read_result<T: DeserializeOwned>(
    dir: &Path,
    name: &str,
) -> Result<Option<T>, ResultFileError> {
    let path = dir.join(name);
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(ResultFileError::Read { path, source }),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|source| ResultFileError::Corrupt { path, source })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_now(dir: &Path, name: &str) -> Result<Option<Vec<u32>>, ResultFileError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(read_result(dir, name))
    }

    #[test]
    fn a_result_reads_back_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        write_result(dir.path(), "result.json", &vec![1_u32, 2, 3]).unwrap();
        assert_eq!(
            read_now(dir.path(), "result.json").unwrap(),
            Some(vec![1, 2, 3])
        );
        assert_eq!(read_now(dir.path(), "other.json").unwrap(), None);
        assert!(!dir.path().join("result.json.partial").exists());
    }

    #[test]
    fn a_corrupt_result_is_an_error_not_a_missing_one() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("result.json"), b"[1, 2,").unwrap();
        assert!(matches!(
            read_now(dir.path(), "result.json"),
            Err(ResultFileError::Corrupt { .. })
        ));
    }
}
