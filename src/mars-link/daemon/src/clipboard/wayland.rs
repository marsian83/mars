use std::io;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::process::Child;
use tokio::process::ChildStdout;
use tokio::process::Command;
use tokio::time;

pub(crate) const LONGEST_TEXT: usize = 1 << 20;
pub(crate) const LARGEST_PICTURE: usize = 16 << 20;
pub(crate) const TEXT_TYPE: &str = "text/plain;charset=utf-8";
pub(crate) const IMAGE_PREFIX: &str = "image/";

const ANSWER_WAIT: Duration = Duration::from_secs(3);
const PASSWORD_HINT: &str = "x-kde-passwordManagerHint";
const TEXT_TARGETS: &[&str] = &["UTF8_STRING", "STRING", "TEXT"];
const TEXT_PREFIX: &str = "text/plain";
const VECTOR_IMAGE: &str = "image/svg+xml";
const PICTURE_PREFERENCE: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];
const LIST_TYPES_ON_EACH_COPY: &str = "exec </dev/null; wl-paste --list-types | tr '\\n' ' '; echo";

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Offer {
    Nothing,
    Secret,
    Text,
    Picture(String),
}

pub(crate) fn choose(types: &str) -> Offer {
    let types: Vec<&str> = types.split_whitespace().collect();
    if types.contains(&PASSWORD_HINT) {
        return Offer::Secret;
    }
    if types
        .iter()
        .any(|kind| kind.starts_with(TEXT_PREFIX) || TEXT_TARGETS.contains(kind))
    {
        return Offer::Text;
    }
    PICTURE_PREFERENCE
        .iter()
        .find(|preferred| types.contains(preferred))
        .copied()
        .or_else(|| {
            types
                .iter()
                .find(|kind| kind.starts_with(IMAGE_PREFIX) && **kind != VECTOR_IMAGE)
                .copied()
        })
        .map_or(Offer::Nothing, |mime| Offer::Picture(mime.to_owned()))
}

pub(crate) fn watch_types() -> io::Result<(Child, ChildStdout)> {
    let mut watcher = Command::new("wl-paste")
        .args(["--watch", "sh", "-c", LIST_TYPES_ON_EACH_COPY])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let output = watcher.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    Ok((watcher, output))
}

pub(crate) async fn offered() -> io::Result<Offer> {
    let types = paste(&["--list-types"], LONGEST_TEXT).await?;
    let types = types.unwrap_or_default();
    Ok(choose(&String::from_utf8_lossy(&types)))
}

pub(crate) async fn read(kind: &str, largest: usize) -> io::Result<Option<Vec<u8>>> {
    paste(&["--no-newline", "--type", kind], largest).await
}

async fn paste(args: &[&str], largest: usize) -> io::Result<Option<Vec<u8>>> {
    time::timeout(ANSWER_WAIT, run_paste(args, largest)).await?
}

async fn run_paste(args: &[&str], largest: usize) -> io::Result<Option<Vec<u8>>> {
    let mut reader = Command::new("wl-paste")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let output = reader.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let limit = u64::try_from(largest).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    output.take(limit).read_to_end(&mut bytes).await?;
    if bytes.len() > largest {
        log::debug!("a copy over {largest} bytes stays on the laptop");
        return Ok(None);
    }
    reader.wait().await?;
    Ok((!bytes.is_empty()).then_some(bytes))
}

pub(crate) async fn read_text() -> io::Result<Option<String>> {
    let bytes = read("text", LONGEST_TEXT).await?;
    Ok(bytes.and_then(|bytes| String::from_utf8(bytes).ok()))
}

pub(crate) async fn set(kind: &str, bytes: &[u8]) {
    let copied = async {
        let mut copier = Command::new("wl-copy")
            .args(["--type", kind])
            .stdin(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut input = copier.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        input.write_all(bytes).await?;
        drop(input);
        copier.wait().await
    };
    let copied = time::timeout(ANSWER_WAIT, copied)
        .await
        .unwrap_or_else(|late| Err(late.into()));
    match copied {
        Ok(status) if status.success() => {}
        Ok(status) => log::warn!("wl-copy failed: {status}"),
        Err(error) => log::warn!("wl-copy: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_managers_copy_is_never_read() {
        assert_eq!(
            choose("text/plain;charset=utf-8 x-kde-passwordManagerHint "),
            Offer::Secret
        );
    }

    #[test]
    fn text_wins_over_a_picture_of_it() {
        assert_eq!(choose("image/png text/html UTF8_STRING"), Offer::Text);
        assert_eq!(choose("text/plain image/png"), Offer::Text);
    }

    #[test]
    fn a_png_is_preferred_then_any_bitmap() {
        assert_eq!(
            choose("text/html image/bmp image/jpeg image/png"),
            Offer::Picture("image/png".to_owned())
        );
        assert_eq!(
            choose("image/svg+xml image/avif"),
            Offer::Picture("image/avif".to_owned())
        );
        assert_eq!(choose("image/svg+xml text/html"), Offer::Nothing);
        assert_eq!(choose(""), Offer::Nothing);
    }
}
