use std::borrow::Cow;
use std::ffi::OsString;
use std::fmt::{self, Write as _};
use std::iter;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::file_uri;

const BYTES_MARK: char = '\0';
const PATHS_APART: char = '\0';

#[must_use]
pub fn wire_path(path: &Path) -> Cow<'_, str> {
    match path.to_str() {
        Some(text) => Cow::Borrowed(text),
        None => Cow::Owned(marked_bytes(path.as_os_str().as_bytes())),
    }
}

fn marked_bytes(bytes: &[u8]) -> String {
    let mut out = String::from(BYTES_MARK);
    for chunk in bytes.utf8_chunks() {
        for character in chunk.valid().chars() {
            if character == '%' {
                out.push_str("%25");
            } else {
                out.push(character);
            }
        }
        for byte in chunk.invalid() {
            write!(out, "%{byte:02X}").expect("writing to a String can't fail");
        }
    }
    out
}

#[must_use]
pub fn path_from_text(text: &str) -> PathBuf {
    match text.strip_prefix(BYTES_MARK) {
        Some(escaped) => path_from_escaped(escaped),
        None => PathBuf::from(text),
    }
}

fn path_from_escaped(escaped: &str) -> PathBuf {
    PathBuf::from(OsString::from_vec(file_uri::percent_decode(escaped)))
}

#[must_use]
pub fn paths_from_joined(joined: &str) -> Vec<PathBuf> {
    let mut parts = joined.split(PATHS_APART);
    let next_path = || match parts.next()? {
        "" => parts.next().map(path_from_escaped),
        text => Some(PathBuf::from(text)),
    };
    iter::from_fn(next_path).collect()
}

#[must_use]
pub fn path_from_wire(value: &Value) -> Option<PathBuf> {
    value.as_str().map(path_from_text)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredPath(PathBuf);

impl StoredPath {
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_os_str().as_bytes()
    }
}

impl From<&Path> for StoredPath {
    fn from(path: &Path) -> StoredPath {
        StoredPath(path.to_path_buf())
    }
}

impl From<StoredPath> for PathBuf {
    fn from(stored: StoredPath) -> PathBuf {
        stored.0
    }
}

impl Serialize for StoredPath {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&wire_path(&self.0))
    }
}

impl<'de> Deserialize<'de> for StoredPath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<StoredPath, D::Error> {
        deserializer.deserialize_any(StoredPathVisitor)
    }
}

struct StoredPathVisitor;

impl<'de> Visitor<'de> for StoredPathVisitor {
    type Value = StoredPath;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a path as text, or as the byte array older journals wrote")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<StoredPath, E> {
        Ok(StoredPath(path_from_text(text)))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut bytes: A) -> Result<StoredPath, A::Error> {
        let mut exact = Vec::with_capacity(bytes.size_hint().unwrap_or(0));
        while let Some(byte) = bytes.next_element::<u8>()? {
            exact.push(byte);
        }
        Ok(StoredPath(PathBuf::from(OsString::from_vec(exact))))
    }
}

pub mod one {
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Deserializer, Serializer};

    use super::{StoredPath, wire_path};

    pub fn serialize<S: Serializer, P: AsRef<Path>>(
        path: &P,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&wire_path(path.as_ref()))
    }

    pub fn deserialize<'de, D: Deserializer<'de>, P: From<PathBuf>>(
        deserializer: D,
    ) -> Result<P, D::Error> {
        StoredPath::deserialize(deserializer).map(|stored| P::from(PathBuf::from(stored)))
    }
}

pub mod many {
    use std::path::PathBuf;

    use serde::{Deserialize, Deserializer, Serializer};

    use super::{StoredPath, wire_path};

    pub fn serialize<S: Serializer>(paths: &[PathBuf], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(paths.iter().map(|path| wire_path(path)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<PathBuf>, D::Error> {
        let stored = Vec::<StoredPath>::deserialize(deserializer)?;
        Ok(stored.into_iter().map(PathBuf::from).collect())
    }
}

pub mod maybe {
    use std::path::PathBuf;

    use serde::{Deserialize, Deserializer, Serializer};

    use super::{StoredPath, wire_path};

    pub fn serialize<S: Serializer>(
        path: &Option<PathBuf>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match path {
            Some(path) => serializer.serialize_some(&wire_path(path)),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<PathBuf>, D::Error> {
        Ok(Option::<StoredPath>::deserialize(deserializer)?.map(PathBuf::from))
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use serde_json::json;

    use super::*;

    fn path_of(bytes: &[u8]) -> &Path {
        Path::new(OsStr::from_bytes(bytes))
    }

    #[test]
    fn text_paths_go_as_they_are() {
        let path = Path::new("/home/u/50% off ✓.txt");
        assert_eq!(wire_path(path), "/home/u/50% off ✓.txt");
        assert_eq!(path_from_text(&wire_path(path)), path);
    }

    #[test]
    fn byte_paths_come_back_exactly() {
        for bytes in [
            &b"/home/u/caf\xe9.txt"[..],
            b"/tmp/50%25 \xff\xfe/\xe9%",
            b"relative/\x80name",
            "/日本/\u{fffd}x".as_bytes(),
        ] {
            let path = path_of(bytes);
            let text = wire_path(path);
            assert_eq!(
                path_from_text(&text).as_os_str().as_bytes(),
                bytes,
                "{text:?}"
            );
        }
    }

    #[test]
    fn byte_paths_keep_their_readable_parts() {
        assert_eq!(
            wire_path(path_of(b"/a/caf\xe9 50%.txt")),
            "\0/a/caf%E9 50%25.txt"
        );
    }

    #[test]
    fn paths_joined_in_one_text_come_back_wherever_the_one_that_is_not_utf8_is() {
        let odd = path_of(b"/a/caf\xe9 50%");
        let (one, two) = (Path::new("/one"), Path::new("/two"));
        for paths in [
            [odd, one, two],
            [one, odd, two],
            [one, two, odd],
            [odd, odd, one],
        ] {
            let joined = paths.map(|path| wire_path(path).into_owned()).join("\0");
            assert_eq!(paths_from_joined(&joined), paths, "{joined:?}");
        }
        assert!(paths_from_joined("").is_empty());
    }

    #[test]
    fn stored_paths_are_the_same_text() {
        let path = path_of(b"/a/caf\xe9");
        let stored = serde_json::to_value(StoredPath::from(path)).expect("a path serializes");
        assert_eq!(stored, json!(wire_path(path)));
        let back: StoredPath = serde_json::from_value(stored).expect("the text parses");
        assert_eq!(PathBuf::from(back), path);
    }

    #[test]
    fn byte_arrays_older_journals_wrote_read_as_the_same_bytes() {
        let old = json!([47, 97, 47, 99, 97, 102, 233, 37, 50, 70]);
        let back: StoredPath = serde_json::from_value(old).expect("the bytes parse");
        assert_eq!(back.as_bytes(), b"/a/caf\xe9%2F");
        assert!(serde_json::from_value::<StoredPath>(json!([256])).is_err());
        assert!(serde_json::from_value::<StoredPath>(json!(7)).is_err());
    }
}
