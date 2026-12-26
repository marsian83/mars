use std::io;
use std::process::Child;
use std::str;
use std::time::Duration;
use std::time::Instant;

use flate2::Decompress;
use flate2::FlushDecompress;
use flate2::Status;
use mars_fetch::http;
use mars_fetch::http::HttpErr;
use mars_fetch::http::Quoting;
use mars_fetch::http::Request;
use rustix::event;
use rustix::event::PollFd;
use rustix::event::PollFlags;
use rustix::event::Timespec;
use rustix::process;
use rustix::process::Pid;
use rustix::process::PidfdFlags;
use sha1::Digest;
use sha1::Sha1;
use thiserror::Error;

use super::super::pinned;
use super::super::repository::Repository;

const VAUR: &str = "https://vaur.butterfly.so";
const AGENT: &str = "mars-store/1.0";
const BRANCH: &str = "refs/heads/master";
const OBJECT_PREFIX: usize = 2;
const MAX_REFS_BYTES: u64 = 64 * 1024;
const MAX_COMPRESSED_BYTES: u64 = 256 * 1024;
const MAX_COMMIT_BYTES: usize = 1024 * 1024;
const REQUEST_LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug, Error)]
pub(super) enum TreeError {
    #[error("The VAUR check timed out.")]
    Expired,
    #[error("Couldn't read the pinned AUR tree. {0}")]
    Git(#[from] io::Error),
    #[error("The pinned AUR tree is unavailable.")]
    NoTree,
    #[error("Couldn't read the VAUR repository. {0}")]
    Unavailable(#[from] HttpErr),
    #[error("VAUR didn't identify a unique master branch.")]
    BadRefs,
    #[error("VAUR returned an invalid Git commit.")]
    BadCommit,
}

pub(super) fn matches(base: &str, commit: &str, deadline: Instant) -> Result<bool, TreeError> {
    if !pinned::is_package_name(base) || !pinned::is_object_id(commit) {
        return Err(TreeError::NoTree);
    }
    let tree = pinned_tree(base, commit, deadline)?;
    let repo = format!("{VAUR}/{}.git", http::quote(base, Quoting::Path));
    let refs = fetch(&format!("{repo}/info/refs"), MAX_REFS_BYTES, deadline)?;
    let head = master(&refs)?;
    let (prefix, rest) = head.split_at(OBJECT_PREFIX);
    let url = format!("{repo}/objects/{prefix}/{rest}");
    let compressed = fetch(&url, MAX_COMPRESSED_BYTES, deadline)?;
    let reviewed = commit_tree(&compressed, head)?;
    if Instant::now() >= deadline {
        return Err(TreeError::Expired);
    }
    Ok(tree == reviewed)
}

fn fetch(url: &str, limit: u64, deadline: Instant) -> Result<Vec<u8>, TreeError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.as_secs() == 0 {
        return Err(TreeError::Expired);
    }
    Ok(Request::new(url, AGENT)
        .https_only()
        .within(remaining.min(REQUEST_LIMIT))
        .up_to(limit)
        .get()?)
}

fn pinned_tree(base: &str, commit: &str, deadline: Instant) -> Result<String, TreeError> {
    if Instant::now() >= deadline {
        return Err(TreeError::Expired);
    }
    let mut child = Repository::at(&pinned::clone_folder(base))
        .piped()
        .args(["rev-parse", "--verify"])
        .arg(format!("{commit}^{{tree}}"))
        .spawn()?;
    if !finished(&child, deadline) {
        child.kill().ok();
        child.wait()?;
        return Err(TreeError::Expired);
    }
    let output = child.wait_with_output()?;
    let tree = str::from_utf8(&output.stdout)
        .ok()
        .and_then(|text| text.strip_suffix('\n'))
        .filter(|tree| output.status.success() && pinned::is_object_id(tree))
        .ok_or(TreeError::NoTree)?;
    Ok(tree.to_owned())
}

fn finished(child: &Child, deadline: Instant) -> bool {
    let Ok(exit) = process::pidfd_open(Pid::from_child(child), PidfdFlags::empty()) else {
        return false;
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    let Ok(wait) = Timespec::try_from(remaining) else {
        return false;
    };
    matches!(
        event::poll(&mut [PollFd::new(&exit, PollFlags::IN)], Some(&wait)),
        Ok(1)
    )
}

fn master(refs: &[u8]) -> Result<&str, TreeError> {
    let text = str::from_utf8(refs).map_err(|_| TreeError::BadRefs)?;
    let mut head = None;
    for line in text.lines() {
        let (id, name) = line.split_once('\t').ok_or(TreeError::BadRefs)?;
        if !pinned::is_object_id(id) || !name.starts_with("refs/") {
            return Err(TreeError::BadRefs);
        }
        if name == BRANCH && head.replace(id).is_some() {
            return Err(TreeError::BadRefs);
        }
    }
    head.ok_or(TreeError::BadRefs)
}

fn commit_tree(compressed: &[u8], head: &str) -> Result<String, TreeError> {
    let mut decoder = Decompress::new(true);
    let mut bytes = vec![0; MAX_COMMIT_BYTES];
    let status = decoder
        .decompress(compressed, &mut bytes, FlushDecompress::Finish)
        .map_err(|_| TreeError::BadCommit)?;
    if status != Status::StreamEnd || decoder.total_in() != compressed.len() as u64 {
        return Err(TreeError::BadCommit);
    }
    bytes.truncate(usize::try_from(decoder.total_out()).map_err(|_| TreeError::BadCommit)?);
    if http::hex(&Sha1::digest(&bytes)) != head {
        return Err(TreeError::BadCommit);
    }
    let end = bytes
        .iter()
        .position(|&b| b == 0)
        .ok_or(TreeError::BadCommit)?;
    let body = &bytes[end + 1..];
    if &bytes[..end] != format!("commit {}", body.len()).as_bytes() {
        return Err(TreeError::BadCommit);
    }
    let newline = body
        .iter()
        .position(|&b| b == b'\n')
        .ok_or(TreeError::BadCommit)?;
    let tree = body[..newline]
        .strip_prefix(b"tree ")
        .and_then(|id| str::from_utf8(id).ok())
        .filter(|id| pinned::is_object_id(id))
        .ok_or(TreeError::BadCommit)?;
    Ok(tree.to_owned())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::ZlibEncoder;

    use super::*;

    const TREE: &str = "1234567890abcdef1234567890abcdef12345678";

    fn compressed(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn commit(body: &str) -> Vec<u8> {
        format!("commit {}\0{body}", body.len()).into_bytes()
    }

    fn read(bytes: &[u8]) -> Result<String, TreeError> {
        commit_tree(&compressed(bytes), &http::hex(&Sha1::digest(bytes)))
    }

    #[test]
    fn only_a_unique_master_branch_identifies_the_reviewed_commit() {
        let branch = format!("{TREE}\trefs/heads/master\n");
        let tag = format!("{TREE}\trefs/tags/master\n");
        assert_eq!(master(format!("{tag}{branch}").as_bytes()).unwrap(), TREE);
        for invalid in [
            tag,
            branch.repeat(2),
            branch.to_uppercase(),
            branch[1..].into(),
        ] {
            assert!(master(invalid.as_bytes()).is_err());
        }
    }

    #[test]
    fn different_commit_messages_can_describe_the_same_tree() {
        for message in ["Published", "Reviewed"] {
            let bytes = commit(&format!("tree {TREE}\n\n{message}\n"));
            assert_eq!(read(&bytes).unwrap(), TREE);
        }
    }

    #[test]
    fn the_object_must_be_the_advertised_commit_with_one_complete_zlib_stream() {
        let bytes = commit(&format!("tree {TREE}\n\nReviewed\n"));
        let id = http::hex(&Sha1::digest(&bytes));
        let mut packed = compressed(&bytes);
        assert!(commit_tree(&packed, TREE).is_err());
        assert!(commit_tree(&packed[..packed.len() - 1], &id).is_err());
        packed.push(0);
        assert!(commit_tree(&packed, &id).is_err());
        assert!(read(&commit(&"x".repeat(MAX_COMMIT_BYTES))).is_err());
    }

    #[test]
    fn a_matching_digest_cannot_replace_the_commit_header_or_tree_line() {
        for bytes in [
            format!("blob 46\0tree {TREE}\n").into_bytes(),
            format!("commit 47\0tree {TREE}\n").into_bytes(),
            commit(&format!("author Sample\n\ntree {TREE}\n")),
            commit(&format!("tree {TREE}0\n")),
            commit(&format!("tree {}\n", TREE.to_uppercase())),
        ] {
            assert!(read(&bytes).is_err());
        }
    }
}
