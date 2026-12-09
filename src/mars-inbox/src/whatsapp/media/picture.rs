use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore_binary::JidExt;
use whatsapp_rust::{Client, ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType};

use super::cache::file_name;
use crate::whatsapp::{LOOKUP, Wa};

const PICTURE_AGE: Duration = Duration::from_hours(168);

fn picture_path(pictures: &Path, who: &str) -> PathBuf {
    pictures.join(format!("{}.jpg", file_name(who)))
}

pub(in crate::whatsapp) fn cached_picture(pictures: &Path, who: &str) -> String {
    let path = picture_path(pictures, who);
    match std::fs::metadata(&path) {
        Ok(meta) if meta.len() > 0 => path.to_string_lossy().into_owned(),
        _ => String::new(),
    }
}

pub(in crate::whatsapp) fn picture_known(pictures: &Path, who: &str) -> bool {
    picture_path(pictures, who).exists()
}

pub(in crate::whatsapp) fn forget_picture(pictures: &Path, who: &str) {
    std::fs::remove_file(picture_path(pictures, who)).ok();
}

pub(in crate::whatsapp) async fn picture(wa: &Wa, client: &Client, who: &Jid) -> Option<PathBuf> {
    let path = picture_path(&wa.pictures, &who.to_non_ad_string());
    let fresh = std::fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < PICTURE_AGE));
    if fresh {
        return std::fs::metadata(&path)
            .is_ok_and(|meta| meta.len() > 0)
            .then_some(path);
    }
    let target = if who.is_group() {
        ProfilePictureTarget::Group(who)
    } else {
        ProfilePictureTarget::Contact(who)
    };
    let request = ProfilePictureRequest::new(target, ProfilePictureType::Preview);
    let found = tokio::time::timeout(LOOKUP, client.pictures().lookup(request))
        .await
        .ok()?
        .ok()?;
    let Some(url) = found.found().map(|picture| picture.url.clone()) else {
        std::fs::write(&path, b"").ok();
        return None;
    };
    let fetch = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        Ok(ureq::get(&url).call()?.body_mut().read_to_vec()?)
    });
    let bytes = tokio::time::timeout(LOOKUP, fetch).await.ok()?.ok()?.ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}
