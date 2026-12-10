use std::collections::HashMap;

use super::Devices;
use super::ExclusiveOpen;
use crate::scan::DeviceNumber;

#[derive(Default)]
pub struct FakeDevices {
    devices: HashMap<String, (DeviceNumber, ExclusiveOpen)>,
}

impl FakeDevices {
    pub fn attach(&mut self, path: &str, number: DeviceNumber) {
        self.devices
            .insert(path.to_owned(), (number, ExclusiveOpen::Free));
    }

    pub fn answer(&mut self, path: &str, answer: ExclusiveOpen) {
        if let Some(device) = self.devices.get_mut(path) {
            device.1 = answer;
        }
    }
}

impl Devices for FakeDevices {
    fn try_exclusive_open(&self, path: &str, expected: DeviceNumber) -> ExclusiveOpen {
        match self.devices.get(path) {
            None => ExclusiveOpen::Unreadable,
            Some((number, _)) if *number != expected => ExclusiveOpen::NotThatDevice,
            Some((_, answer)) => *answer,
        }
    }
}
