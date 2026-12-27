use std::time::Duration;

use mars_fetch::http::HttpErr;
use mars_fetch::http::Request;
use serde_json::Value;
use thiserror::Error;

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
pub(super) const INFO_URL: &str = "https://aur.archlinux.org/rpc/v5/info";
const SEARCH_URL: &str = "https://aur.archlinux.org/rpc/v5/search";
const AGENT: &str = "mars-store/1.0";
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
const MOST_ANSWER_BYTES: u64 = 4 * 1024 * 1024;
pub(super) const MOST_NAMES_PER_INFO: usize = 100;
const ERROR_ANSWER: &str = "error";
const UNRESERVED_MARKS: &[u8] = b"-._~";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AurRecord {
    pub(crate) name: String,
    pub(crate) base: String,
    pub(crate) version: String,
    pub(crate) url: String,
    pub(crate) maintainer: Option<String>,
    pub(crate) out_of_date: bool,
    pub(crate) votes: u64,
    pub(crate) first_submitted: Option<u64>,
    pub(crate) last_modified: Option<u64>,
    pub(crate) provides: Vec<String>,
    pub(crate) build_tools: Vec<String>,
}

pub(crate) const UNREACHED: &str =
    "Couldn't reach the AUR. Check your internet connection, then try again.";

#[derive(Debug, Error)]
pub(crate) enum RpcError {
    #[error("the AUR can't be reached: {0}")]
    Offline(String),
    #[error("asking the AUR: {0}")]
    Failed(HttpErr),
    #[error("the AUR's answer isn't JSON: {0}")]
    Unreadable(#[from] serde_json::Error),
    #[error("the AUR refused the question: {0}")]
    Refused(String),
}

impl From<HttpErr> for RpcError {
    fn from(error: HttpErr) -> RpcError {
        match error {
            HttpErr::Offline(said) => RpcError::Offline(said),
            other => RpcError::Failed(other),
        }
    }
}

pub(crate) fn info(names: &[&str]) -> Result<Vec<AurRecord>, RpcError> {
    let mut records = Vec::new();
    for chunk in names.chunks(MOST_NAMES_PER_INFO) {
        let answer = asked(&info_url(INFO_URL, chunk))?;
        records.extend(
            results(&answer)?
                .iter()
                .filter_map(record)
                .filter(|entry| chunk.contains(&entry.name.as_str())),
        );
    }
    Ok(records)
}

pub(super) fn info_url(endpoint: &str, names: &[&str]) -> String {
    let query: Vec<String> = names
        .iter()
        .map(|name| format!("arg%5B%5D={}", percent_encoded(name)))
        .collect();
    format!("{endpoint}?{}", query.join("&"))
}

pub(crate) fn providers(name: &str) -> Result<Vec<String>, RpcError> {
    let answer = asked(&format!(
        "{SEARCH_URL}/{}?by=provides",
        percent_encoded(name)
    ))?;
    Ok(results(&answer)?
        .iter()
        .filter_map(|result| result.get("Name")?.as_str().map(String::from))
        .collect())
}

fn asked(url: &str) -> Result<Value, RpcError> {
    let body = request(url).get()?;
    Ok(serde_json::from_slice(&body)?)
}

pub(super) fn request(url: &str) -> Request<'_> {
    Request::new(url, AGENT)
        .within(ANSWER_WITHIN)
        .up_to(MOST_ANSWER_BYTES)
        .https_only()
}

fn results(answer: &Value) -> Result<&[Value], RpcError> {
    if answer.get("type").and_then(Value::as_str) == Some(ERROR_ANSWER) {
        let said = answer.get("error").and_then(Value::as_str);
        return Err(RpcError::Refused(said.unwrap_or_default().to_string()));
    }
    Ok(answer
        .get("results")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice))
}

fn record(result: &Value) -> Option<AurRecord> {
    let text = |key: &str| result.get(key).and_then(Value::as_str);
    let list = |key: &str| -> Vec<String> {
        result
            .get(key)
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    };
    Some(AurRecord {
        name: text("Name")?.to_string(),
        base: text("PackageBase")?.to_string(),
        version: text("Version").unwrap_or_default().to_string(),
        url: text("URL").unwrap_or_default().to_string(),
        maintainer: text("Maintainer").map(String::from),
        out_of_date: result
            .get("OutOfDate")
            .is_some_and(|stamp| !stamp.is_null()),
        votes: result
            .get("NumVotes")
            .and_then(Value::as_u64)
            .unwrap_or_default(),
        first_submitted: result.get("FirstSubmitted").and_then(Value::as_u64),
        last_modified: result.get("LastModified").and_then(Value::as_u64),
        provides: list("Provides"),
        build_tools: list("MakeDepends"),
    })
}

fn percent_encoded(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || UNRESERVED_MARKS.contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn info_results_become_records_and_an_error_answer_is_a_refusal() {
        let answer = json!({"type": "multiinfo", "results": [{
            "Name": "localsend-bin", "PackageBase": "localsend-bin", "Version": "1.19.0-2",
            "URL": "https://github.com/localsend/localsend", "Maintainer": "someone",
            "OutOfDate": null, "NumVotes": 158, "Provides": ["localsend"],
            "FirstSubmitted": 1_670_000_000, "LastModified": 1_765_000_000,
        }, {"Name": "orphan", "PackageBase": "orphan", "Maintainer": null, "OutOfDate": 1_700_000_000,
            "MakeDepends": ["cargo", "cmake>=3"]}]});
        let records: Vec<AurRecord> = results(&answer)
            .unwrap()
            .iter()
            .filter_map(record)
            .collect();
        assert_eq!(records[0].provides, ["localsend"]);
        assert_eq!(records[0].maintainer.as_deref(), Some("someone"));
        assert!(!records[0].out_of_date);
        assert_eq!(records[0].votes, 158);
        assert_eq!(records[0].first_submitted, Some(1_670_000_000));
        assert_eq!(records[0].last_modified, Some(1_765_000_000));
        assert_eq!(records[1].maintainer, None);
        assert_eq!(records[1].last_modified, None);
        assert!(records[1].out_of_date);
        assert_eq!(records[1].build_tools, ["cargo", "cmake>=3"]);
        let refused = json!({"type": "error", "error": "Too many package results."});
        assert!(matches!(results(&refused), Err(RpcError::Refused(_))));
    }

    #[test]
    fn names_are_encoded_for_the_query() {
        assert_eq!(percent_encoded("gtk+3"), "gtk%2B3");
        assert_eq!(percent_encoded("lib32-foo_bar.x"), "lib32-foo_bar.x");
    }
}
