use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use thiserror::Error;
use tokio::fs;

use super::picture::{Picture, PictureError, whole};
use super::resample::Filter;
use crate::util::base64;
use crate::util::clipboard::{self, CopyError};
use crate::util::xdg;

const SEARCH_URL: &str = "https://www.google.com/search?q=";
const SEARCH_MOST_CHARS: usize = 500;
const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
const IMAGE_SEARCH_UPLOAD: &str = "https://lens.google.com/v3/upload";
const IMAGE_SEARCH_LARGEST_SIDE: usize = 2000;
const SAVE_FOLDER: &str = "screenshots";
const UPLOAD_FOLDER: &str = "mars-lens";
pub(super) const KEEP_UPLOAD_PAGE: Duration = Duration::from_mins(1);

#[derive(Debug, Error)]
pub(super) enum ActError {
    #[error("{program}: {source}")]
    Run {
        program: &'static str,
        source: io::Error,
    },
    #[error("{0} failed")]
    Failed(&'static str),
    #[error("{0}")]
    Picture(#[from] PictureError),
    #[error("writing {path}: {source}")]
    Write { path: String, source: io::Error },
}

fn copy_failed(error: CopyError) -> ActError {
    match error {
        CopyError::Run(source) => ActError::Run {
            program: "wl-copy",
            source,
        },
        CopyError::Failed => ActError::Failed("wl-copy"),
    }
}

pub(super) async fn copy_text(text: &str) -> Result<(), ActError> {
    clipboard::copy_text(text).await.map_err(copy_failed)
}

pub(super) async fn copy_image(picture: Arc<Picture>) -> Result<(), ActError> {
    let png = blocking(move || picture.to_png()).await?;
    clipboard::copy_bytes(Some("image/png"), &png)
        .await
        .map_err(copy_failed)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, PictureError> + Send + 'static,
) -> Result<T, ActError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| ActError::Run {
            program: "lens",
            source: io::Error::other(e),
        })?
        .map_err(ActError::from)
}

async fn unused_path(folder: &Path, stem: &str) -> PathBuf {
    let mut path = folder.join(format!("{stem}.png"));
    let mut count = 1;
    while fs::try_exists(&path).await.unwrap_or(false) {
        count += 1;
        path = folder.join(format!("{stem}-{count}.png"));
    }
    path
}

pub(super) async fn save(picture: Arc<Picture>) -> Result<PathBuf, ActError> {
    let pictures = xdg::user_dir_named("PICTURES").unwrap_or_else(|| xdg::home().join("Pictures"));
    let folder = pictures.join(SAVE_FOLDER);
    let stamp = jiff::Zoned::now().strftime("%Y-%m-%d-%H%M%S").to_string();
    let written = |path: &Path, source| ActError::Write {
        path: xdg::tilde(path),
        source,
    };
    fs::create_dir_all(&folder)
        .await
        .map_err(|e| written(&folder, e))?;
    let png = blocking(move || picture.to_png()).await?;
    let path = unused_path(&folder, &format!("lens-{stamp}")).await;
    fs::write(&path, png).await.map_err(|e| written(&path, e))?;
    Ok(path)
}

fn quoted(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b' ' => out.push('+'),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => {
                out.push(char::from(byte));
            }
            _ => {
                out.push('%');
                out.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
                out.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
            }
        }
    }
    out
}

#[must_use]
pub(super) fn search_url(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line: String = words.join(" ").chars().take(SEARCH_MOST_CHARS).collect();
    format!("{SEARCH_URL}{}", quoted(&line))
}

fn upload_page(png: &[u8], action: &str) -> String {
    let data = base64::encode(png);
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Google Lens</title>
<body style=\"background:#111;color:#aaa;font:14px sans-serif\">uploading to Google Lens…
<form id=\"f\" method=\"POST\" enctype=\"multipart/form-data\" action=\"{action}\">
<input type=\"file\" name=\"encoded_image\" id=\"i\" hidden></form>
<script>
const bin = atob(\"{data}\");
const bytes = new Uint8Array(bin.length);
for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
const dt = new DataTransfer();
dt.items.add(new File([bytes], \"image.png\", {{type: \"image/png\"}}));
document.getElementById(\"i\").files = dt.files;
document.getElementById(\"f\").submit();
</script>
"
    )
}

fn upload_png(picture: &Picture) -> Result<Vec<u8>, PictureError> {
    let largest = picture.width.max(picture.height);
    if largest <= IMAGE_SEARCH_LARGEST_SIDE {
        return picture.to_png();
    }
    let fit = |side: usize| {
        whole(((side * IMAGE_SEARCH_LARGEST_SIDE) as f64 / largest as f64).round()).max(1)
    };
    picture
        .resized(fit(picture.width), fit(picture.height), Filter::Bicubic)
        .to_png()
}

#[must_use]
pub(super) fn upload_folder() -> PathBuf {
    xdg::user_cache().join(UPLOAD_FOLDER)
}

pub(super) async fn image_search_page(picture: Arc<Picture>) -> Result<PathBuf, ActError> {
    let png = blocking(move || upload_png(&picture)).await?;
    let folder = upload_folder();
    let now = jiff::Timestamp::now().as_millisecond();
    let path = folder.join(format!("lens-upload-{now}.html"));
    let written = |source| ActError::Write {
        path: xdg::tilde(&path),
        source,
    };
    let action = format!("{IMAGE_SEARCH_UPLOAD}?hl=en&st={now}");
    fs::create_dir_all(&folder).await.map_err(written)?;
    fs::write(&path, upload_page(&png, &action))
        .await
        .map_err(written)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_quotes_like_a_form() {
        assert_eq!(
            search_url("  what is\n a  café?&x "),
            "https://www.google.com/search?q=what+is+a+caf%C3%A9%3F%26x"
        );
    }
}
