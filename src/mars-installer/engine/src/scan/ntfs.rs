use std::time::Duration;

use mars_install_proto::Refusal;

use super::tool_text::Ran;
use super::tool_text::first_number;
use super::tool_text::run_bytes;
use super::tool_text::value_after;
use crate::runner::BASH;
use crate::runner::HEAD;
use crate::runner::NTFSCAT;
use crate::runner::NTFSINFO;
use crate::runner::NTFSLS;
use crate::runner::NTFSRESIZE;
use crate::runner::Runner;
use crate::runner::ToolCall;

const PEEK_SCRIPT: &str = r#""$2" -- "$1" /hiberfil.sys 2>/dev/null | "$3" -c 4096"#;
const NTFS_TIMEOUT: Duration = Duration::from_mins(5);
const PEEK_BYTES: usize = 4096;
const DIRTY_BIT: u64 = 0x1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hiberfil {
    Absent,
    Clean,
    Hibernated,
    CantTell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NtfsResizeInfo {
    pub(crate) volume_bytes: u64,
    pub(crate) min_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NtfsFacts {
    pub(crate) hiberfil: Hiberfil,
    pub(crate) dirty: Option<bool>,
    pub(crate) resize: Option<NtfsResizeInfo>,
}

impl NtfsFacts {
    pub(crate) fn refusal(&self, device: &str) -> Option<Refusal> {
        let device = device.to_owned();
        if self.hiberfil != Hiberfil::Absent && self.hiberfil != Hiberfil::Clean {
            return Some(Refusal::Hibernated { device });
        }
        if self.dirty != Some(false) || self.resize.is_none() {
            return Some(Refusal::NtfsDirty { device });
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DirtyFlag {
    Refused,
    SetByOurResize,
}

pub(crate) fn ntfsresize_info_call(device: &str, dirty: DirtyFlag) -> ToolCall<'static> {
    let args: &[&str] = match dirty {
        DirtyFlag::Refused => &["--info", "--no-progress-bar", device],
        DirtyFlag::SetByOurResize => &["--info", "--force", "--no-progress-bar", device],
    };
    ToolCall::new(NTFSRESIZE, args, NTFS_TIMEOUT)
}

pub(crate) async fn read_ntfs_facts<R: Runner>(runner: &R, device: &str) -> NtfsFacts {
    let (resize, said_hibernated) = read_resize_info(runner, device).await;
    let mut hiberfil = read_hiberfil(runner, device).await;
    if said_hibernated {
        hiberfil = Hiberfil::Hibernated;
    }
    NtfsFacts {
        hiberfil,
        dirty: read_dirty(runner, device).await,
        resize,
    }
}

async fn read_resize_info<R: Runner>(runner: &R, device: &str) -> (Option<NtfsResizeInfo>, bool) {
    let Some(ran) = run_bytes(runner, &ntfsresize_info_call(device, DirtyFlag::Refused)).await
    else {
        return (None, false);
    };
    let text = ran.text();
    let said_hibernated = format!("{text}{}", ran.stderr)
        .to_ascii_lowercase()
        .contains("hibernat");
    if ran.exit_code != 0 {
        return (None, said_hibernated);
    }
    (parse_resize_info(&text), said_hibernated)
}

pub(crate) fn parse_resize_info(text: &str) -> Option<NtfsResizeInfo> {
    let volume_bytes = first_number(value_after(text, "Current volume size")?)?;
    let at = text.find("You might resize at ")? + "You might resize at ".len();
    let min_bytes = first_number(&text[at..])?;
    (min_bytes <= volume_bytes).then_some(NtfsResizeInfo {
        volume_bytes,
        min_bytes,
    })
}

async fn read_dirty<R: Runner>(runner: &R, device: &str) -> Option<bool> {
    let call = ToolCall::new(NTFSINFO, &["-m", device], NTFS_TIMEOUT);
    let ran = run_bytes(runner, &call).await?;
    if ran.exit_code != 0 {
        return None;
    }
    let text = ran.text();
    let flags = value_after(&text, "Volume Flags")?;
    let hex = flags.split_whitespace().next()?.strip_prefix("0x")?;
    let bits = u64::from_str_radix(hex, 16).ok()?;
    Some(bits & DIRTY_BIT != 0)
}

async fn read_hiberfil<R: Runner>(runner: &R, device: &str) -> Hiberfil {
    let listing = ToolCall::new(NTFSLS, &[device], NTFS_TIMEOUT);
    let Some(ran) = run_bytes(runner, &listing).await else {
        return Hiberfil::CantTell;
    };
    if ran.exit_code != 0 {
        return Hiberfil::CantTell;
    }
    let listed = ran
        .text()
        .lines()
        .any(|name| name.trim().eq_ignore_ascii_case("hiberfil.sys"));
    if !listed {
        return Hiberfil::Absent;
    }
    let peek = ToolCall::new(
        BASH,
        &["-c", PEEK_SCRIPT, "bash", device, NTFSCAT, HEAD],
        NTFS_TIMEOUT,
    );
    match run_bytes(runner, &peek).await {
        Some(Ran {
            exit_code: 0,
            stdout,
            ..
        }) => classify_hiberfil(&stdout),
        _ => Hiberfil::CantTell,
    }
}

pub(crate) fn classify_hiberfil(head: &[u8]) -> Hiberfil {
    if head.len() != PEEK_BYTES {
        return Hiberfil::CantTell;
    }
    let magic = head[..4].to_ascii_lowercase();
    if magic == b"hibr" || magic == b"rstr" {
        Hiberfil::Hibernated
    } else if magic == b"wake" || head.iter().all(|byte| *byte == 0) {
        Hiberfil::Clean
    } else {
        Hiberfil::CantTell
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_floor_and_size_come_from_the_info_text() {
        let text = "Cluster size       : 4096 bytes\nCurrent volume size: 53687087616 bytes (53688 MB)\nYou might resize at 7257796608 bytes or 7258 MB (freeing 46430 MB).\n";
        assert_eq!(
            parse_resize_info(text),
            Some(NtfsResizeInfo {
                volume_bytes: 53_687_087_616,
                min_bytes: 7_257_796_608
            })
        );
    }

    #[test]
    fn only_a_full_head_is_judged() {
        assert_eq!(classify_hiberfil(b"HIBR"), Hiberfil::CantTell);
        let mut head = vec![0; PEEK_BYTES];
        assert_eq!(classify_hiberfil(&head), Hiberfil::Clean);
        head[..4].copy_from_slice(b"rStR");
        assert_eq!(classify_hiberfil(&head), Hiberfil::Hibernated);
        head[..4].copy_from_slice(b"WAKE");
        assert_eq!(classify_hiberfil(&head), Hiberfil::Clean);
        head[..4].copy_from_slice(b"abcd");
        assert_eq!(classify_hiberfil(&head), Hiberfil::CantTell);
    }
}
