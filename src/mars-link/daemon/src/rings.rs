use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;

use mars_link_core::DeviceView;
use mars_link_core::lock;
use serde_json::Value;

const RINGING: &str = "ringing";

#[derive(Clone, Default)]
pub(crate) struct Rings {
    ringing: Arc<Mutex<HashSet<String>>>,
}

impl Rings {
    pub(crate) fn told(&self, device: &str, body: &Value) -> bool {
        match body.get(RINGING).and_then(Value::as_bool) {
            Some(true) => lock(&self.ringing).insert(device.to_owned()),
            Some(false) => self.stopped(device),
            None => false,
        }
    }

    pub(crate) fn stopped(&self, device: &str) -> bool {
        lock(&self.ringing).remove(device)
    }

    pub(crate) fn keep_linked(&self, devices: &[DeviceView]) {
        lock(&self.ringing).retain(|key| {
            devices
                .iter()
                .any(|device| device.key == *key && device.is_linked())
        });
    }

    pub(crate) fn is_ringing(&self, device: &str) -> bool {
        lock(&self.ringing).contains(device)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_device_is_ringing_from_when_it_says_so_until_it_says_it_stopped() {
        let rings = Rings::default();
        assert!(rings.told("a", &json!({"ringing": true})));
        assert!(!rings.told("a", &json!({"ringing": true})));
        assert!(rings.is_ringing("a"));
        assert!(rings.told("a", &json!({"ringing": false})));
        assert!(!rings.is_ringing("a"));
    }

    #[test]
    fn a_body_without_the_word_changes_nothing() {
        let rings = Rings::default();
        rings.told("a", &json!({"ringing": true}));
        assert!(!rings.told("a", &json!({"ringing": "no"})));
        assert!(rings.is_ringing("a"));
    }
}
