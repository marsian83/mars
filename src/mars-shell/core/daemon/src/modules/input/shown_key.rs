use serde_json::json;

use super::copilot_key::CopilotKey;

const COPILOT: &str = "copilot";
const SLOW_COPILOT: &str = "copilot-slow";
const NUMBER_PAD: &str = "number-pad";
const RECORD_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ShownKey {
    NumberPad { keyboard: String },
    Copilot { record: String },
    SlowCopilot,
}

impl ShownKey {
    #[must_use]
    pub(super) fn heard(said: &str) -> Option<ShownKey> {
        let (key, about) = said.trim().split_once(' ')?;
        match key {
            NUMBER_PAD => Some(ShownKey::NumberPad {
                keyboard: about.to_string(),
            }),
            SLOW_COPILOT => Some(ShownKey::SlowCopilot),
            COPILOT => copilot_record(about).map(|record| ShownKey::Copilot { record }),
            _ => None,
        }
    }
}

fn copilot_record(about: &str) -> Option<String> {
    let mut words = about.splitn(4, ' ');
    let holds: bool = words.next()?.parse().ok()?;
    let burst_ms: u32 = words.next()?.parse().ok()?;
    let press: Vec<u16> = words
        .next()?
        .split(',')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let device = words.next()?;
    let record = json!({
        "version": RECORD_VERSION,
        "device": device,
        "press": press,
        "holds": holds,
        "burst_ms": burst_ms,
    })
    .to_string();
    CopilotKey::parsed(&record).map(|_| record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copilot_press_becomes_a_record_the_key_is_read_from() {
        let heard = ShownKey::heard("copilot true 3 125,42,193 at-translated-set-2-keyboard\n");
        let Some(ShownKey::Copilot { record }) = heard else {
            panic!("a copilot press");
        };
        assert!(CopilotKey::parsed(&record).is_some());
        assert!(record.contains(r#""press":[125,42,193]"#), "{record}");
    }

    #[test]
    fn a_number_pad_press_names_its_keyboard() {
        assert_eq!(
            ShownKey::heard("number-pad acme-k8"),
            Some(ShownKey::NumberPad {
                keyboard: "acme-k8".into()
            })
        );
    }

    #[test]
    fn a_copilot_press_too_slow_for_firmware_makes_no_record() {
        assert_eq!(
            ShownKey::heard("copilot-slow acme-k8"),
            Some(ShownKey::SlowCopilot)
        );
    }

    #[test]
    fn anything_else_is_nothing() {
        for said in [
            "",
            "number-pad",
            "volume acme",
            "copilot true 3 125,42 acme",
            "copilot yes 3 125,193 acme",
            "copilot true 3 125,x acme",
        ] {
            assert_eq!(ShownKey::heard(said), None, "{said}");
        }
    }
}
