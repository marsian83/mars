use serde_json::Value;

use crate::mailbox::CmdError;

pub fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str, CmdError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::bad_request(format!("{key}: a string")))
}

pub fn flag(args: &Value, key: &str) -> Result<bool, CmdError> {
    args.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| CmdError::bad_request(format!("{key}: true or false")))
}

pub fn filled_text<'a>(args: &'a Value, key: &str) -> Result<&'a str, CmdError> {
    let filled = crate::util::py::strip(text(args, key)?);
    if filled.is_empty() {
        return Err(CmdError::bad_request(format!("{key}: not empty")));
    }
    Ok(filled)
}

pub fn optional_text<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, CmdError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(CmdError::bad_request(format!("{key}: a string"))),
    }
}

pub fn activation_token(args: &Value) -> Result<Option<String>, CmdError> {
    Ok(optional_text(args, "token")?
        .filter(|token| !token.is_empty())
        .map(String::from))
}

#[must_use]
pub fn lenient_text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn required_text_must_be_a_string() {
        let args = json!({"a": "x", "n": 1});
        assert_eq!(text(&args, "a").unwrap(), "x");
        assert!(text(&args, "n").is_err());
        assert!(text(&args, "missing").is_err());
    }

    #[test]
    fn a_flag_must_be_true_or_false() {
        let args = json!({"on": true, "off": false, "word": "true"});
        assert!(flag(&args, "on").unwrap());
        assert!(!flag(&args, "off").unwrap());
        assert!(flag(&args, "word").is_err());
        assert!(flag(&args, "missing").is_err());
    }

    #[test]
    fn filled_text_is_trimmed_and_not_blank() {
        let args = json!({"a": "  x ", "b": "  "});
        assert_eq!(filled_text(&args, "a").unwrap(), "x");
        assert!(filled_text(&args, "b").is_err());
    }

    #[test]
    fn an_empty_activation_token_is_no_token() {
        assert_eq!(
            activation_token(&json!({"token": "t"})).unwrap(),
            Some("t".into())
        );
        assert_eq!(activation_token(&json!({"token": ""})).unwrap(), None);
        assert_eq!(activation_token(&json!({})).unwrap(), None);
        assert!(activation_token(&json!({"token": 1})).is_err());
    }

    #[test]
    fn optional_text_tells_missing_from_wrong() {
        let args = json!({"a": "x", "n": 1, "z": null});
        assert_eq!(optional_text(&args, "a").unwrap(), Some("x"));
        assert_eq!(optional_text(&args, "z").unwrap(), None);
        assert_eq!(optional_text(&args, "missing").unwrap(), None);
        assert!(optional_text(&args, "n").is_err());
    }

    #[test]
    fn lenient_text_ignores_wrong_types() {
        let args = json!({"a": "x", "n": 1});
        assert_eq!(lenient_text(&args, "a"), Some("x"));
        assert_eq!(lenient_text(&args, "n"), None);
    }
}
