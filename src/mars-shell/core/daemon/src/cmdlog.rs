use serde_json::Value;

use crate::mailbox::Cmd;

const HIDDEN: &str = "<redacted>";

const SECRET_NAMES: [&str; 4] = ["secret", "password", "old", "new"];
const SECRET_METHODS: [&str; 2] = ["Password", "SignIn"];
const PASSED_THROUGH: &[&str] = &["args"];
const SECRET_TEXT: &[&str] = &["text"];
const TEXT_VERBS: [&str; 2] = ["prompt.answer", "hotspot.qr"];

pub fn log(cmd: &Cmd) {
    if !log::log_enabled!(target: "mars_core::cmd", log::Level::Debug) {
        return;
    }
    let who = match cmd.from.role {
        Some(role) => format!("{} {}", role.as_str(), cmd.from.client),
        None => "front door".into(),
    };
    log::debug!(target: "mars_core::cmd", "{who}: {} {}", cmd.verb, redact(&cmd.verb, &cmd.args));
}

#[must_use]
fn redact(verb: &str, args: &Value) -> Value {
    let Value::Object(fields) = args else {
        return args.clone();
    };
    let hidden = hidden_args(verb, args);
    let shown = fields
        .iter()
        .map(|(name, value)| {
            let secret = SECRET_NAMES.contains(&name.as_str()) || hidden.contains(&name.as_str());
            let value = if secret {
                Value::String(HIDDEN.into())
            } else {
                value.clone()
            };
            (name.clone(), value)
        })
        .collect();
    Value::Object(shown)
}

fn hidden_args(verb: &str, args: &Value) -> &'static [&'static str] {
    if TEXT_VERBS.contains(&verb) {
        return SECRET_TEXT;
    }
    let sensitive = args.get("sensitive").and_then(Value::as_bool) == Some(true);
    if verb == "clipboard.copy" && sensitive {
        return SECRET_TEXT;
    }
    let secret_method = args
        .get("method")
        .and_then(Value::as_str)
        .is_some_and(|method| SECRET_METHODS.iter().any(|secret| method.contains(secret)));
    if verb == "inbox.call_method" && secret_method {
        return PASSED_THROUGH;
    }
    &[]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_copy_marked_sensitive_is_hidden() {
        let r = redact("clipboard.copy", &json!({"text":"pw","sensitive":true}));
        assert_eq!(r, json!({"text":"<redacted>","sensitive":true}));
        let r = redact("clipboard.copy", &json!({"text":"hello"}));
        assert_eq!(r, json!({"text":"hello"}));
    }

    #[test]
    fn secrets_never_reach_the_log() {
        let r = redact("prompt.answer", &json!({"id":"p7","text":"hunter2"}));
        assert_eq!(r, json!({"id":"p7","text":"<redacted>"}));
        let r = redact("wifi.join_hidden", &json!({"name":"Home","password":"pw"}));
        assert_eq!(r, json!({"name":"Home","password":"<redacted>"}));
        let r = redact("hotspot.set", &json!({"name":"Mars"}));
        assert_eq!(r, json!({"name":"Mars"}));
        let r = redact(
            "inbox.call_method",
            &json!({"service":"telegram","method":"CheckPassword","args":["pw"]}),
        );
        assert_eq!(r["args"], json!("<redacted>"));
        let r = redact(
            "inbox.call_method",
            &json!({"service":"Gmail","method":"SignIn","args":["a@b.c","pw"]}),
        );
        assert_eq!(r["args"], json!("<redacted>"));
        let r = redact(
            "inbox.account_sign_in",
            &json!({"service":"Gmail","address":"a@b.c","password":"pw"}),
        );
        assert_eq!(
            r,
            json!({"service":"Gmail","address":"a@b.c","password":"<redacted>"})
        );
        let r = redact(
            "drives.answer",
            &json!({"id":"c1","user":"me","password":"pw"}),
        );
        assert_eq!(r, json!({"id":"c1","user":"me","password":"<redacted>"}));
        let r = redact("audio.set", &json!({"volume":0.5}));
        assert_eq!(r, json!({"volume":0.5}));
        let r = redact("hotspot.qr", &json!({"text":"WIFI:T:WPA;S:x;P:pw;;"}));
        assert_eq!(r, json!({"text":"<redacted>"}));
        let r = redact("lock.check", &json!({"secret":"pw"}));
        assert_eq!(r, json!({"secret":"<redacted>"}));
        let r = redact("users.password", &json!({"old":"a","new":"b"}));
        assert_eq!(r, json!({"old":"<redacted>","new":"<redacted>"}));
        let r = redact("future.verb", &json!({"password":"pw","name":"x"}));
        assert_eq!(r, json!({"password":"<redacted>","name":"x"}));
    }
}
