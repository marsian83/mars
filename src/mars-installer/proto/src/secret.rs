use std::fmt;
use std::ops::RangeInclusive;

use serde::Deserialize;
use serde::Deserializer;
use serde::Serialize;
use serde::de;
use serde::de::IgnoredAny;
use serde::de::MapAccess;
use serde::de::Unexpected;
use serde::de::Visitor;
use zeroize::Zeroizing;

const RAW_VALUE: &str = "$serde_json::private::RawValue";
const HIGH_SURROGATES: RangeInclusive<u32> = 0xd800..=0xdbff;
const LOW_SURROGATES: RangeInclusive<u32> = 0xdc00..=0xdfff;
const HEX_DIGITS: usize = 4;

#[derive(Serialize, PartialEq, Eq)]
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

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_newtype_struct(RAW_VALUE, SecretVisitor)
    }
}

struct SecretVisitor;

impl<'de> Visitor<'de> for SecretVisitor {
    type Value = Secret;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a string")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Secret, A::Error> {
        if map.next_key::<IgnoredAny>()?.is_none() {
            return Err(de::Error::invalid_length(0, &self));
        }
        map.next_value::<RawText>().map(|raw| raw.0)
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(self, inner: D) -> Result<Secret, D::Error> {
        inner.deserialize_string(PlainVisitor)
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Secret, E> {
        PlainVisitor.visit_str(value)
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Secret, E> {
        PlainVisitor.visit_string(value)
    }
}

struct PlainVisitor;

impl Visitor<'_> for PlainVisitor {
    type Value = Secret;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a string")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Secret, E> {
        Ok(Secret(Zeroizing::new(value.to_owned())))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Secret, E> {
        Ok(Secret(Zeroizing::new(value)))
    }
}

struct RawText(Secret);

impl<'de> Deserialize<'de> for RawText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(RawTextVisitor)
    }
}

struct RawTextVisitor;

impl Visitor<'_> for RawTextVisitor {
    type Value = RawText;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the JSON text of a string")
    }

    fn visit_str<E: de::Error>(self, raw: &str) -> Result<RawText, E> {
        unescaped(raw).map(RawText)
    }

    fn visit_string<E: de::Error>(self, raw: String) -> Result<RawText, E> {
        let raw = Zeroizing::new(raw);
        unescaped(&raw).map(RawText)
    }
}

fn unescaped<E: de::Error>(raw: &str) -> Result<Secret, E> {
    let Some(body) = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return Err(E::invalid_type(
            Unexpected::Other("a JSON value"),
            &"a string",
        ));
    };
    let mut out = Zeroizing::new(String::with_capacity(body.len()));
    let mut rest = body;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let (character, after) = escape(&rest[at + 1..])?;
        out.push(character);
        rest = after;
    }
    out.push_str(rest);
    Ok(Secret(out))
}

fn escape<E: de::Error>(after_backslash: &str) -> Result<(char, &str), E> {
    let mut chars = after_backslash.chars();
    let simple = match chars.next() {
        Some('"') => '"',
        Some('\\') => '\\',
        Some('/') => '/',
        Some('b') => '\u{8}',
        Some('f') => '\u{c}',
        Some('n') => '\n',
        Some('r') => '\r',
        Some('t') => '\t',
        Some('u') => return unicode_escape(chars.as_str()),
        _ => return Err(E::custom("a bad escape in a string")),
    };
    Ok((simple, chars.as_str()))
}

fn unicode_escape<E: de::Error>(after_u: &str) -> Result<(char, &str), E> {
    let (first, rest) = hex_unit(after_u)?;
    if LOW_SURROGATES.contains(&first) {
        return Err(lone_surrogate());
    }
    if !HIGH_SURROGATES.contains(&first) {
        return Ok((scalar(first)?, rest));
    }
    let Some(low_escape) = rest.strip_prefix("\\u") else {
        return Err(lone_surrogate());
    };
    let (second, rest) = hex_unit(low_escape)?;
    if !LOW_SURROGATES.contains(&second) {
        return Err(lone_surrogate());
    }
    let code = 0x1_0000 + ((first - HIGH_SURROGATES.start()) << 10)
        + (second - LOW_SURROGATES.start());
    Ok((scalar(code)?, rest))
}

fn hex_unit<E: de::Error>(text: &str) -> Result<(u32, &str), E> {
    let digits = text
        .get(..HEX_DIGITS)
        .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| E::custom("a bad \\u escape in a string"))?;
    let unit = u32::from_str_radix(digits, 16).map_err(E::custom)?;
    Ok((unit, &text[HEX_DIGITS..]))
}

fn scalar<E: de::Error>(code: u32) -> Result<char, E> {
    char::from_u32(code).ok_or_else(|| E::custom("a bad \\u escape in a string"))
}

fn lone_surrogate<E: de::Error>() -> E {
    E::custom("a lone surrogate in a string")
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

    #[test]
    fn escapes_are_undone_by_the_secret_itself() {
        let line = r#""pa\"ss é \u00e9 \\ \/ \t\n \ud83d\ude00 x""#;
        let secret: Secret = serde_json::from_slice(line.as_bytes()).unwrap();
        assert_eq!(secret.expose(), "pa\"ss é é \\ / \t\n 😀 x");
        let plain: Secret = serde_json::from_str("\"pa ss é\"").unwrap();
        assert_eq!(plain.expose(), "pa ss é");
    }

    #[test]
    fn a_secret_reads_the_same_from_a_value_and_inside_a_tagged_enum() {
        #[derive(Deserialize)]
        #[serde(tag = "t")]
        enum Tagged {
            Key { key: Secret },
        }
        let value = serde_json::json!("pa\"ss é");
        let secret: Secret = serde_json::from_value(value).unwrap();
        assert_eq!(secret.expose(), "pa\"ss é");
        let Tagged::Key { key } =
            serde_json::from_str(r#"{"t":"Key","key":"pa\"ss é"}"#).unwrap();
        assert_eq!(key.expose(), "pa\"ss é");
    }

    #[test]
    fn a_lone_surrogate_or_a_bad_escape_does_not_read() {
        for line in [
            r#""\ud83d""#,
            r#""\ude00""#,
            r#""\ud83dA""#,
            r#""\u00g1""#,
            "5",
        ] {
            assert!(serde_json::from_str::<Secret>(line).is_err(), "{line}");
        }
    }
}
