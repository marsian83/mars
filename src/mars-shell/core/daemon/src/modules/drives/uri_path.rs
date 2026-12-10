use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::modules::files::places;
use crate::util::file_uri;
use crate::util::wire_path::{path_from_text, wire_path};

const FILE_SCHEME: &str = "file:";
const GVFS_PROBE: Duration = Duration::from_secs(2);

#[must_use]
pub(crate) fn absolute_path(text: &str) -> Option<String> {
    let path = if text.starts_with(FILE_SCHEME) {
        file_uri::uri_path_buf(text)?
    } else {
        path_from_text(text)
    };
    if !path.is_absolute() {
        return None;
    }
    Some(wire_path(&path).into_owned())
}

pub(crate) async fn gvfs_mounts() -> Vec<String> {
    let folder = places::gvfs_folder();
    let listed = tokio::task::spawn_blocking(move || mount_names(&folder));
    match tokio::time::timeout(GVFS_PROBE, listed).await {
        Ok(Ok(names)) => names,
        Ok(Err(error)) => {
            log::warn!("drives: listing network mounts: {error}");
            Vec::new()
        }
        Err(_) => {
            log::warn!("drives: network mounts took over {GVFS_PROBE:?} to list");
            Vec::new()
        }
    }
}

fn mount_names(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect()
}

#[must_use]
pub(crate) fn is_share(uri: &str) -> bool {
    Remote::of(uri).is_some()
}

#[must_use]
pub(crate) fn local_path(uri: &str, mounts: &[String]) -> Option<String> {
    if let Some(remote) = Remote::of(uri) {
        let path = remote.mounted_at(mounts, &places::gvfs_folder())?;
        return Some(wire_path(&path).into_owned());
    }
    if !uri.starts_with("file:") {
        return None;
    }
    absolute_path(uri)
}

#[derive(Debug, PartialEq, Eq)]
struct Remote<'a> {
    scheme: &'a str,
    user: Option<&'a str>,
    host: &'a str,
    port: Option<&'a str>,
    path: &'a str,
}

impl<'a> Remote<'a> {
    fn of(uri: &'a str) -> Option<Remote<'a>> {
        let (scheme, rest) = uri.split_once("://")?;
        if !matches!(scheme, "smb" | "sftp") {
            return None;
        }
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let (user, host_port) = match authority.rsplit_once('@') {
            Some((user, host_port)) => (Some(user.split(';').next_back()?), host_port),
            None => (None, authority),
        };
        let (host, port) = match host_port.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (host_port, None),
        };
        if host.is_empty() {
            return None;
        }
        let path = path.split(['?', '#']).next().unwrap_or_default();
        Some(Remote {
            scheme,
            user,
            host,
            port,
            path,
        })
    }

    fn mounted_at(&self, mounts: &[String], gvfs: &Path) -> Option<PathBuf> {
        let (mount, inside) = mounts
            .iter()
            .find_map(|mount| self.inside(mount).map(|inside| (mount, inside)))?;
        let mut path = gvfs.join(mount);
        for part in inside.split('/').filter(|part| !part.is_empty()) {
            let decoded = file_uri::percent_decode(part);
            if decoded == b".." || decoded == b"." || decoded.contains(&b'/') {
                return None;
            }
            path.push(OsStr::from_bytes(&decoded));
        }
        Some(path)
    }

    fn inside(&self, mount: &str) -> Option<&'a str> {
        let (kind, settings) = mount.split_once(':')?;
        let setting = |key: &str| {
            settings
                .split(',')
                .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
        };
        let same_host = setting("server")
            .or_else(|| setting("host"))
            .is_some_and(|host| host.eq_ignore_ascii_case(self.host));
        let same = |key: &str, wanted: Option<&str>| {
            wanted.is_none_or(|wanted| setting(key) == Some(wanted))
        };
        match (self.scheme, kind) {
            ("smb", "smb-share") => {
                let path = self.path.trim_start_matches('/');
                let (share, inside) = path.split_at(path.find('/').unwrap_or(path.len()));
                let same_share = setting("share").is_some_and(|wanted| {
                    file_uri::percent_decode_lossy(share).eq_ignore_ascii_case(wanted)
                });
                (same_host && same_share && same("user", self.user)).then_some(inside)
            }
            ("sftp", "sftp") => (same_host && same("user", self.user) && same("port", self.port))
                .then_some(self.path),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Remote, local_path};

    fn mounts() -> Vec<String> {
        vec![
            "smb-share:server=nas,share=photos".into(),
            "sftp:host=box,user=me".into(),
            "sftp:host=other,port=2222".into(),
        ]
    }

    #[test]
    fn file_uris_decode_to_paths() {
        assert_eq!(
            local_path("file:///t/a%3Bb", &[]).as_deref(),
            Some("/t/a;b")
        );
        assert_eq!(
            local_path("file://localhost/t/a", &[]).as_deref(),
            Some("/t/a")
        );
        assert_eq!(local_path("file://elsewhere/t/a", &[]), None);
        assert_eq!(
            local_path("file:///t/caf%e9", &[]).as_deref(),
            Some("\0/t/caf%E9"),
            "not UTF-8: kept exactly"
        );
        assert_eq!(local_path("http://host/a", &[]), None);
        assert_eq!(local_path("/t/a", &[]), None, "a bus caller sends URIs");
    }

    #[test]
    fn network_uris_map_to_their_mounted_folder() {
        let gvfs = Path::new("/run/user/1/gvfs");
        let mapped = |uri: &str| Remote::of(uri)?.mounted_at(&mounts(), gvfs);
        assert_eq!(
            mapped("smb://NAS/photos/2024/a%20b.jpg"),
            Some(gvfs.join("smb-share:server=nas,share=photos/2024/a b.jpg"))
        );
        assert_eq!(
            mapped("sftp://me@box/home/me"),
            Some(gvfs.join("sftp:host=box,user=me/home/me"))
        );
        assert_eq!(
            mapped("sftp://other:2222/srv"),
            Some(gvfs.join("sftp:host=other,port=2222/srv"))
        );
        assert_eq!(mapped("sftp://x/y"), None, "not mounted");
        assert_eq!(mapped("sftp://you@box/y"), None, "another user's mount");
        assert_eq!(mapped("smb://nas/music/a"), None, "another share");
        assert_eq!(mapped("smb://nas/photos/../../etc"), None);
        assert_eq!(mapped("smb://nas/photos/a%2F..%2Fb"), None);
    }
}
