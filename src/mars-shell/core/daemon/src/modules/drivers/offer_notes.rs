use std::collections::{BTreeSet, HashSet};
use std::mem;

use tokio::task::{JoinError, JoinHandle};

use super::attached;
use super::catalog::Catalog;
use super::choice::{Action, Choice};
use super::devices::{self, Device};
use super::facts::{Facts, Kept};
use super::module_drivers;
use super::notice;
use super::pci_function;
use super::places::Places;
use super::watches::Watched;
use crate::hub::Hub;
use crate::module::Ctx;
use crate::util::offered_record::{self, RecordUnreadable};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Due {
    NewDevices,
    Everything,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DriverOffer {
    pub(super) device_id: String,
    pub(super) device_name: String,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum LookFailed {
    #[error(transparent)]
    Record(#[from] RecordUnreadable),
    #[error("looking for drivers to offer: {0}")]
    Task(#[from] JoinError),
}

#[derive(Debug, Default)]
pub(super) struct Look {
    pub(super) offers: Vec<DriverOffer>,
    pub(super) offered_before: BTreeSet<String>,
    pub(super) unoffered_here: BTreeSet<String>,
    pub(super) installed_already: BTreeSet<String>,
    pub(super) kept: Option<Kept>,
}

pub(super) struct OfferNotes {
    unoffered_here: BTreeSet<String>,
    due: Option<Due>,
    record_unreadable: bool,
    pub(super) looking: Option<JoinHandle<Result<Look, LookFailed>>>,
}

impl Default for OfferNotes {
    fn default() -> OfferNotes {
        OfferNotes {
            unoffered_here: BTreeSet::new(),
            due: Some(Due::Everything),
            record_unreadable: false,
            looking: None,
        }
    }
}

impl OfferNotes {
    fn want(&mut self, due: Due) {
        self.due = self.due.max(Some(due));
    }

    pub(super) fn want_after(&mut self, watched: Watched) {
        match watched {
            Watched::Trial => {}
            Watched::Catalog | Watched::Packages => self.want(Due::Everything),
            Watched::Devices => self.want(Due::NewDevices),
        }
    }

    #[must_use]
    pub(super) fn ready_to_look(&self) -> bool {
        self.due.is_some() && self.looking.is_none()
    }

    pub(super) fn start_looking(&mut self, ctx: &Ctx, places: &Places, kept: Kept) {
        let known = match self.due.take() {
            Some(Due::NewDevices) => self.unoffered_here.clone(),
            Some(Due::Everything) | None => BTreeSet::new(),
        };
        let hub = ctx.acting().is_ok().then(|| ctx.hub.clone());
        self.looking = Some(ctx.spawn(look_and_offer(hub, places.clone(), kept, known)));
    }

    pub(super) fn looked(
        &mut self,
        looked: Result<Result<Look, LookFailed>, JoinError>,
    ) -> Option<Kept> {
        self.looking = None;
        match looked.unwrap_or_else(|error| Err(LookFailed::Task(error))) {
            Ok(look) => {
                self.record_unreadable = false;
                self.unoffered_here = look.unoffered_here;
                look.kept
            }
            Err(error @ LookFailed::Record(_)) => {
                if !mem::replace(&mut self.record_unreadable, true) {
                    log::warn!("drivers: offering nothing: {error}");
                }
                None
            }
            Err(error @ LookFailed::Task(_)) => {
                log::warn!("drivers: {error}");
                None
            }
        }
    }
}

pub(super) async fn look_and_offer(
    hub: Option<Hub>,
    places: Places,
    kept: Kept,
    known: BTreeSet<String>,
) -> Result<Look, LookFailed> {
    let reading = places.clone();
    let mut look =
        tokio::task::spawn_blocking(move || fresh_look(&reading, kept, &known)).await??;
    let Some(hub) = hub else {
        for offer in &look.offers {
            log::info!(
                "drivers (observing): would offer a driver for {}",
                offer.device_id
            );
        }
        return Ok(look);
    };
    let posted = posted_offers(&hub, &look.offers).await;
    for offer in &look.offers {
        if !posted.contains(&offer.device_id) {
            look.unoffered_here.remove(&offer.device_id);
        }
    }
    let before = look.offered_before.clone();
    let settled: BTreeSet<String> = posted.union(&look.installed_already).cloned().collect();
    let remembered =
        tokio::task::spawn_blocking(move || places.offered_record().remember(&before, &settled))
            .await?;
    if let Err(error) = remembered {
        log::warn!("drivers: remembering the drivers offered: {error}");
    }
    Ok(look)
}

pub(super) fn fresh_look(
    places: &Places,
    kept: Kept,
    known: &BTreeSet<String>,
) -> Result<Look, RecordUnreadable> {
    let offered_before = places.offered_record().read()?;
    let unoffered_here = unoffered_devices(places, &offered_before);
    if unoffered_here.is_subset(known) {
        return Ok(Look {
            offered_before,
            unoffered_here,
            ..Look::default()
        });
    }
    let facts = Facts::read(places, true, HashSet::new(), kept);
    let (installed, others): (Vec<Device>, Vec<Device>) = devices::devices(&facts)
        .into_iter()
        .filter(|device| unoffered_here.contains(&device.id))
        .partition(|device| device.choices.iter().any(Choice::is_an_installed_driver));
    Ok(Look {
        offers: install_offers(others),
        installed_already: installed.into_iter().map(|device| device.id).collect(),
        offered_before,
        unoffered_here,
        kept: Some(facts.kept()),
    })
}

fn unoffered_devices(places: &Places, offered: &BTreeSet<String>) -> BTreeSet<String> {
    let catalog = Catalog::read(places.catalogs());
    let root = places.system("/");
    let grouped = pci_function::grouped_functions(&root);
    let in_the_catalog = attached::catalog_matches(&root, &catalog, &grouped)
        .into_iter()
        .map(|attached| attached.device_id);
    grouped
        .iter()
        .filter(|function| module_drivers::may_have_a_driver(function))
        .map(|function| pci_function::id_of(&function.address))
        .chain(in_the_catalog)
        .filter(|device_id| !offered.contains(device_id))
        .collect()
}

fn install_offers(devices: Vec<Device>) -> Vec<DriverOffer> {
    devices
        .into_iter()
        .filter(|device| {
            device
                .choices
                .iter()
                .any(|choice| choice.action == Some(Action::Install) && choice.waits_to_be_chosen())
        })
        .map(|device| DriverOffer {
            device_id: device.id,
            device_name: device.name,
        })
        .collect()
}

async fn posted_offers(hub: &Hub, offers: &[DriverOffer]) -> BTreeSet<String> {
    let mut posted = BTreeSet::new();
    for offer in offers {
        let note = notice::offer_note(&offer.device_id, &offer.device_name);
        let offering = format!("drivers: offering a driver for {}", offer.device_id);
        if offered_record::note_posted(hub, note, &offering).await {
            posted.insert(offer.device_id.clone());
        }
    }
    posted
}
