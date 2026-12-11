use serde_json::Value;

use crate::mailbox::CmdError;

const ON_NEEDED: &str = "on: true or false";
const LENS_NEEDED: &str = "lens: a lens the device has";
const ID_NEEDED: &str = "id: a transfer's id";
const THE_LAPTOP: &str = "";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Switch {
    Display { key: String, on: bool },
    Speaker { key: String, on: bool },
    CameraOffered { key: String, on: bool },
    CameraLens { key: String, lens: String },
    MicrophoneSource(String),
    CancelTransfer(u64),
}

pub(super) fn switch_for(verb: &str, args: &Value) -> Option<Result<Switch, CmdError>> {
    let switch = match verb {
        "link.extend" => keyed(args).map(|(key, on)| Switch::Display { key, on }),
        "link.sound" => keyed(args).map(|(key, on)| Switch::Speaker { key, on }),
        "link.webcam" => keyed(args).map(|(key, on)| Switch::CameraOffered { key, on }),
        "link.lens" => lens(args).map(|(key, lens)| Switch::CameraLens { key, lens }),
        "link.microphone" => keyed(args).map(|(key, on)| Switch::MicrophoneSource(source(key, on))),
        "link.cancel_transfer" => args
            .get("id")
            .and_then(Value::as_u64)
            .map(Switch::CancelTransfer)
            .ok_or_else(|| CmdError::bad_request(ID_NEEDED.into())),
        _ => return None,
    };
    Some(switch)
}

fn source(key: String, on: bool) -> String {
    if on { key } else { THE_LAPTOP.to_string() }
}

pub(super) fn on(args: &Value) -> Result<bool, CmdError> {
    args.get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| CmdError::bad_request(ON_NEEDED.into()))
}

fn keyed(args: &Value) -> Result<(String, bool), CmdError> {
    let key = super::send::key(args)?.to_string();
    Ok((key, on(args)?))
}

fn lens(args: &Value) -> Result<(String, String), CmdError> {
    let key = super::send::key(args)?.to_string();
    let lens = args
        .get("lens")
        .and_then(Value::as_str)
        .filter(|lens| !lens.is_empty())
        .ok_or_else(|| CmdError::bad_request(LENS_NEEDED.into()))?;
    Ok((key, lens.to_string()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn switched(verb: &str, args: &Value) -> Switch {
        switch_for(verb, args).unwrap().unwrap()
    }

    #[test]
    fn each_switch_names_its_call() {
        let on = json!({"key": "k", "on": true});
        let off = json!({"key": "k", "on": false});
        assert_eq!(
            switched("link.extend", &on),
            Switch::Display {
                key: "k".into(),
                on: true
            }
        );
        assert_eq!(
            switched("link.sound", &off),
            Switch::Speaker {
                key: "k".into(),
                on: false
            }
        );
        assert_eq!(
            switched("link.webcam", &off),
            Switch::CameraOffered {
                key: "k".into(),
                on: false
            }
        );
        assert_eq!(
            switched("link.lens", &json!({"key": "k", "lens": "back"})),
            Switch::CameraLens {
                key: "k".into(),
                lens: "back".into()
            }
        );
        assert_eq!(
            switched("link.microphone", &on),
            Switch::MicrophoneSource("k".into())
        );
        assert_eq!(
            switched("link.microphone", &off),
            Switch::MicrophoneSource(String::new())
        );
        assert_eq!(
            switched("link.cancel_transfer", &json!({"id": 9})),
            Switch::CancelTransfer(9)
        );
    }

    #[test]
    fn missing_words_are_bad_requests_and_other_verbs_are_not_switches() {
        let refused = switch_for("link.sound", &json!({"key": "k"})).unwrap();
        assert_eq!(refused.unwrap_err().code, "bad_request");
        let refused = switch_for("link.extend", &json!({"on": true})).unwrap();
        assert_eq!(refused.unwrap_err().code, "bad_request");
        let refused = switch_for("link.webcam", &json!({"on": true})).unwrap();
        assert_eq!(refused.unwrap_err().code, "bad_request");
        let refused = switch_for("link.lens", &json!({"key": "k", "lens": ""})).unwrap();
        assert_eq!(refused.unwrap_err().code, "bad_request");
        assert!(switch_for("link.pair", &json!({})).is_none());
    }
}
