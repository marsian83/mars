use std::fs;

use serde_json::Value;
use serde_json::json;

use crate::modules::hypr::socket;
use crate::util::shell_words;
use crate::util::xdg;

const OS_RELEASE: [&str; 2] = ["/etc/os-release", "/usr/lib/os-release"];
const VERSION_KEYS: [&str; 3] = ["VERSION", "VERSION_ID", "BUILD_ID"];
const KERNEL_RELEASE: &str = "/proc/sys/kernel/osrelease";
const MS_PER_SECOND: i64 = 1000;
const DEPLOYED: &str = "mars/deployed";
const DEV_CHECKOUT: &str = "dev-checkout";
const CHANGES_MARK: &str = "+changes";

#[must_use]
pub(super) fn os_json() -> Value {
    let release = OS_RELEASE
        .iter()
        .find_map(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    let field = |key: &str| os_release_field(&release, key);
    json!({
        "name": field("NAME"),
        "version": VERSION_KEYS.into_iter().find_map(field),
    })
}

fn os_release_field(release: &str, key: &str) -> Option<String> {
    let value = release
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))?;
    shell_words::shell_argv(value)?.into_iter().next()
}

#[must_use]
pub(super) fn kernel_release() -> Option<String> {
    Some(fs::read_to_string(KERNEL_RELEASE).ok()?.trim().to_string())
}

pub(super) async fn mars_json() -> Value {
    deployed_from_checkout().await.unwrap_or_else(
        || json!({"version": option_env!("MARS_BUILD").unwrap_or(env!("CARGO_PKG_VERSION")), "changes": false, "deployed": Value::Null}),
    )
}

async fn deployed_from_checkout() -> Option<Value> {
    tokio::fs::metadata(mars_prefix::share().join(DEV_CHECKOUT))
        .await
        .ok()?;
    let line = tokio::fs::read_to_string(xdg::user_state().join(DEPLOYED))
        .await
        .ok()?;
    deployed_json(&line)
}

fn deployed_json(line: &str) -> Option<Value> {
    let (commit, seconds) = line.trim().split_once(' ')?;
    let seconds: i64 = seconds.parse().ok()?;
    let (commit, changes) = match commit.strip_suffix(CHANGES_MARK) {
        Some(commit) => (commit, true),
        None => (commit, false),
    };
    Some(json!({"version": commit, "changes": changes, "deployed": seconds * MS_PER_SECOND}))
}

pub(super) async fn hyprland_version() -> Option<String> {
    let answer = socket::query("version").await.ok()?;
    Some(answer.get("version")?.as_str()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = "NAME=\"Mars\"\nID=mars\nVERSION_ID=2\nBUILD_ID=rolling\n";

    #[test]
    fn os_release_values_lose_their_quotes() {
        assert_eq!(os_release_field(RELEASE, "NAME").as_deref(), Some("Mars"));
        assert_eq!(os_release_field(RELEASE, "ID").as_deref(), Some("mars"));
    }

    #[test]
    fn a_key_never_matches_a_longer_key() {
        assert_eq!(os_release_field(RELEASE, "VERSION"), None);
        assert_eq!(
            os_release_field(RELEASE, "VERSION_ID").as_deref(),
            Some("2")
        );
    }

    #[test]
    fn a_deployed_line_gives_hash_changes_and_milliseconds() {
        assert_eq!(
            deployed_json("abc1234 1700000000\n"),
            Some(json!({
                "version": "abc1234",
                "changes": false,
                "deployed": 1_700_000_000_000_i64,
            }))
        );
        assert_eq!(
            deployed_json("abc1234+changes 1700000000\n"),
            Some(json!({
                "version": "abc1234",
                "changes": true,
                "deployed": 1_700_000_000_000_i64,
            }))
        );
        assert_eq!(deployed_json(""), None);
    }
}
