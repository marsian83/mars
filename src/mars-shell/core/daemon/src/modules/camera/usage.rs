use std::path::Path;

use serde_json::{Value, json};

use crate::util::package_energy;
use crate::util::package_energy::PackageReading;

const TENTHS: f64 = 10.0;

pub(super) struct Sample {
    pub camera: String,
    package_energy: Option<PackageReading>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Usage {
    pub watts: Option<f64>,
}

fn tenths(number: f64) -> f64 {
    (number * TENTHS).round() / TENTHS
}

impl Sample {
    #[must_use]
    pub(super) fn taken(root: &Path, camera: String) -> Sample {
        Sample {
            camera,
            package_energy: package_energy::read_once(root),
        }
    }

    #[must_use]
    pub(super) fn usage_since(&self, earlier: &Sample) -> Usage {
        let watts = earlier
            .package_energy
            .as_ref()
            .zip(self.package_energy.as_ref())
            .and_then(|(before, after)| after.watts_since(before))
            .map(tenths);
        Usage { watts }
    }
}

impl Usage {
    #[must_use]
    pub(super) fn to_json(self) -> Value {
        json!({"watts": self.watts})
    }
}
