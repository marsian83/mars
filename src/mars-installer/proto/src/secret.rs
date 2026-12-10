use serde::Deserialize;
use serde::Serialize;
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    #[must_use]
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn travels_on_the_wire_as_a_plain_string() {
        let secret = Secret::new("correct horse".to_owned());
        let wire = serde_json::to_string(&secret).unwrap();
        assert_eq!(wire, "\"correct horse\"");
        let back: Secret = serde_json::from_str(&wire).unwrap();
        assert_eq!(back.expose(), "correct horse");
    }
}
