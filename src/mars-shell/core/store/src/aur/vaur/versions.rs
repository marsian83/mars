use std::collections::HashMap;
use std::collections::HashSet;

use serde_json::Value;

use super::INFO_URL;
use super::VerificationError;
use super::VerificationError::Unavailable;
use super::rpc;

#[derive(Debug, PartialEq, Eq)]
struct Version {
    base: String,
    version: String,
}

pub(super) struct Reviews(HashMap<String, Version>);

impl Reviews {
    pub(super) fn matches(&self, name: &str, base: &str, version: &str) -> bool {
        self.0
            .get(name)
            .is_some_and(|entry| entry.base == base && entry.version == version)
    }
}

pub(crate) async fn matching(names: &[&str]) -> Result<HashSet<String>, VerificationError> {
    let mut matched = HashSet::new();
    for batch in names.chunks(rpc::MOST_NAMES_PER_INFO) {
        let aur_url = rpc::info_url(rpc::INFO_URL, batch);
        let vaur_url = rpc::info_url(INFO_URL, batch);
        let aur = rpc::request(&aur_url);
        let vaur = rpc::request(&vaur_url);
        let (original, mirror) =
            tokio::try_join!(aur.get_async(), vaur.get_async()).map_err(|error| {
                log::warn!("checking AUR and VAUR versions: {error}");
                Unavailable
            })?;
        let available = versions(&original, |_| true)?;
        let reviews = reviewed(&mirror)?;
        for &name in batch {
            if let Some(record) = available.get(name)
                && reviews.matches(name, &record.base, &record.version)
            {
                matched.insert(name.to_string());
            }
        }
    }
    Ok(matched)
}

pub(super) fn reviewed(body: &[u8]) -> Result<Reviews, VerificationError> {
    versions(body, |row| {
        row["ReviewedBy"].as_array().is_some_and(|names| {
            names
                .iter()
                .any(|name| name.as_str().is_some_and(|who| !who.trim().is_empty()))
        })
    })
    .map(Reviews)
}

fn versions(
    body: &[u8],
    include: impl Fn(&Value) -> bool,
) -> Result<HashMap<String, Version>, VerificationError> {
    let reply: Value = serde_json::from_slice(body).map_err(|_| Unavailable)?;
    if reply["type"] != "multiinfo" {
        return Err(Unavailable);
    }
    let rows = reply["results"].as_array().ok_or(Unavailable)?;
    let mut versions = HashMap::new();
    for row in rows.iter().filter(|row| include(row)) {
        let field = |key: &str| {
            row[key]
                .as_str()
                .filter(|value| !value.is_empty())
                .map(String::from)
                .ok_or(Unavailable)
        };
        let name = field("Name")?;
        let entry = Version {
            base: field("PackageBase")?,
            version: field("Version")?,
        };
        if versions.insert(name, entry).is_some() {
            return Err(Unavailable);
        }
    }
    Ok(versions)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reviews_belong_to_one_package_base_and_version() {
        let body = json!({"type": "multiinfo", "results": [
            {"Name": "otf-geist", "PackageBase": "geist-font", "Version": "1.2-1", "ReviewedBy": ["reviewer"]},
            {"Name": "unreviewed", "PackageBase": "geist-font", "Version": "1.2-1", "ReviewedBy": [" "]}
        ]});
        let reviews = reviewed(body.to_string().as_bytes()).expect("valid reviews");
        assert!(reviews.matches("otf-geist", "geist-font", "1.2-1"));
        assert!(!reviews.matches("unreviewed", "geist-font", "1.2-1"));
        assert!(!reviews.matches("otf-geist", "unrelated", "1.2-1"));
        assert!(!reviews.matches("otf-geist", "geist-font", "1.2-2"));
        assert!(reviewed(br#"{"type":"error","results":[]}"#).is_err());
        assert!(reviewed(b"{}").is_err());
    }
}
