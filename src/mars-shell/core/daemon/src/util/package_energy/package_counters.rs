use std::collections::HashMap;

const PACKAGE_NAME_PREFIX: &str = "package";
const MMIO_CONTROL_SUFFIX: &str = "-mmio";
const MICROJOULES_PER_JOULE: f64 = 1_000_000.0;

#[derive(Clone, Copy)]
struct Counter {
    microjoules: u64,
    wraps_at: u64,
}

impl Counter {
    fn microjoules_since(self, earlier: Counter) -> u64 {
        if self.microjoules >= earlier.microjoules {
            self.microjoules - earlier.microjoules
        } else {
            self.microjoules + self.wraps_at.saturating_sub(earlier.microjoules)
        }
    }
}

struct Zone {
    id: String,
    name: String,
    counter: Counter,
}

impl Zone {
    fn is_package(&self) -> bool {
        self.name.starts_with(PACKAGE_NAME_PREFIX)
    }

    fn is_mmio(&self) -> bool {
        self.id
            .split(':')
            .next()
            .is_some_and(|control| control.ends_with(MMIO_CONTROL_SUFFIX))
    }

    fn from_published_line(line: &str) -> Option<Zone> {
        let mut fields = line.split_whitespace();
        let id = fields.next()?.to_owned();
        let name = fields.next()?.to_owned();
        let microjoules = fields.next()?.parse().ok()?;
        let wraps_at = fields.next()?.parse().ok()?;
        Some(Zone {
            id,
            name,
            counter: Counter {
                microjoules,
                wraps_at,
            },
        })
    }
}

#[derive(Default)]
pub struct PackageCounters(HashMap<String, Counter>);

impl PackageCounters {
    pub(super) fn from_published(text: &str) -> PackageCounters {
        PackageCounters::from_zones(text.lines().filter_map(Zone::from_published_line).collect())
    }

    fn from_zones(zones: Vec<Zone>) -> PackageCounters {
        let packages: Vec<Zone> = zones.into_iter().filter(Zone::is_package).collect();
        let msr_present = packages.iter().any(|zone| !zone.is_mmio());
        PackageCounters(
            packages
                .into_iter()
                .filter(|zone| !(msr_present && zone.is_mmio()))
                .map(|zone| (zone.id, zone.counter))
                .collect(),
        )
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn joules_since(&self, earlier: &PackageCounters) -> f64 {
        let microjoules: u64 = self
            .0
            .iter()
            .filter_map(|(id, now)| Some(now.microjoules_since(*earlier.0.get(id)?)))
            .sum();
        microjoules as f64 / MICROJOULES_PER_JOULE
    }
}
