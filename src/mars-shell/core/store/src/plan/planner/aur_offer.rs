use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

use mars_store_catalog::CatalogError;
use serde_json::Value;
use serde_json::json;

use super::change::Change;
use super::errors::ChoiceError;
use super::kept_plans::KeptPlan;
use super::kept_plans::KeptPlans;
use crate::aur;
use crate::aur::AlsoBuilt;
use crate::aur::AurPlan;
use crate::aur::AurUpdate;
use crate::aur::vaur::Filter;
use crate::installed::AurAnswer;
use crate::installed::package_shown;
use crate::installed::still_waits;
use crate::pacman::PackageDbs;
use crate::pages::PACKAGE_ID_PREFIX;
use crate::pages::Pages;
use sent_files::SentFiles;

mod sent_files;
#[cfg(test)]
mod tests;

pub(crate) struct AurChoice {
    pub(super) builds: AurPlan,
    pub(super) filter: Filter,
    pub(super) offer: Arc<AurOffer>,
    bases: Vec<String>,
}

pub(crate) struct AurOffer {
    updates: Vec<OfferedUpdate>,
    unread: Vec<String>,
    reached: bool,
}

struct OfferedUpdate {
    id: String,
    name: String,
    update: AurUpdate,
}

struct AppName {
    id: String,
    name: String,
}

impl AurChoice {
    pub(crate) fn asked(args: &Value, plans: &KeptPlans) -> Result<AurChoice, ChoiceError> {
        let bases: Vec<String> = args["bases"]
            .as_array()
            .and_then(|bases| {
                bases
                    .iter()
                    .map(|base| base.as_str().map(String::from))
                    .collect()
            })
            .ok_or(ChoiceError::Unreadable)?;
        let kept = kept_update_all(args, plans)?;
        let offer = kept.offer.as_ref().ok_or(ChoiceError::StillChecking)?;
        Ok(AurChoice {
            builds: offer.builds_of(&bases)?,
            filter: Filter::asked(&kept.plan),
            offer: Arc::clone(offer),
            bases,
        })
    }

    pub(super) fn put_into(&self, plan: &mut Value) {
        self.offer.put_into(plan);
        let chosen: Vec<&str> = self
            .offer
            .all()
            .map(|update| update.base.as_str())
            .filter(|base| self.bases.iter().any(|chosen| chosen == base))
            .collect();
        plan["aur_chosen"] = json!(chosen);
    }
}

pub(crate) fn kept_update_all<'plans>(
    args: &Value,
    plans: &'plans KeptPlans,
) -> Result<&'plans KeptPlan, ChoiceError> {
    let id = args["plan"].as_str().ok_or(ChoiceError::Unreadable)?;
    let kept = plans.kept(id).ok_or(ChoiceError::PlanGone)?;
    if is_update_all(&kept.plan) {
        Ok(kept)
    } else {
        Err(ChoiceError::NotUpdateAll)
    }
}

#[must_use]
pub(crate) fn removes_blockers(plan: &Value) -> bool {
    plan["removes"]
        .as_array()
        .is_some_and(|blockers| !blockers.is_empty())
}

#[must_use]
pub(crate) fn is_update_all(plan: &Value) -> bool {
    plan["kind"] == Change::UpdateAll.kind_name()
}

impl AurOffer {
    #[must_use]
    pub(crate) fn made(
        answer: &AurAnswer<'_>,
        packages: &PackageDbs,
        pages: Option<&Pages<'_>>,
    ) -> AurOffer {
        let waiting = answer.waiting;
        let updates: Vec<&AurUpdate> = waiting
            .updates
            .iter()
            .filter(|update| still_waits(&update.packages, &update.to, packages))
            .collect();
        let wanted: HashSet<&str> = updates
            .iter()
            .flat_map(|update| &update.packages)
            .chain(&waiting.unread)
            .map(String::as_str)
            .collect();
        let names = app_names(pages, &wanted);
        let mut unread: Vec<String> = waiting
            .unread
            .iter()
            .filter(|package| packages.checks_aur(package))
            .map(|package| {
                names
                    .get(package)
                    .map_or_else(|| package.clone(), |app| app.name.clone())
            })
            .collect();
        unread.sort_by_cached_key(|name| name.to_lowercase());
        unread.dedup();
        let mut updates: Vec<OfferedUpdate> = updates
            .into_iter()
            .map(|update| OfferedUpdate::named(update.clone(), &names))
            .collect();
        updates.sort_by_cached_key(|offered| offered.name.to_lowercase());
        AurOffer {
            updates,
            unread,
            reached: answer.reached,
        }
    }

    pub(crate) fn put_into(&self, plan: &mut Value) {
        let updates: Vec<Value> = self
            .updates
            .iter()
            .map(|offered| offered.to_json(self.updates.len()))
            .collect();
        plan["aur_updates"] = json!(updates);
        plan["aur_unread"] = json!(self.unread);
        plan["aur_checked"] = json!(self.reached);
        plan["aur_checking"] = json!(false);
    }

    pub(crate) fn has_updates(&self) -> bool {
        !self.updates.is_empty()
    }

    fn builds_of(&self, bases: &[String]) -> Result<AurPlan, ChoiceError> {
        if let Some(unknown) = bases
            .iter()
            .find(|base| self.all().all(|update| update.base != **base))
        {
            return Err(ChoiceError::UnknownUpdate(unknown.clone()));
        }
        let offered: Vec<&AurUpdate> = self.all().collect();
        let choice = aur::choice(&offered, |update| bases.contains(&update.base));
        if let Some(left_out) = choice.left_out_too.first() {
            let needs: Vec<&str> = left_out
                .needs
                .iter()
                .map(|base| self.name_of(base))
                .collect();
            return Err(ChoiceError::NeedsAnother {
                update: self.name_of(&left_out.update.base).to_string(),
                needs: needs.join(", "),
            });
        }
        Ok(aur::merged(&choice.chosen))
    }

    fn all(&self) -> impl Iterator<Item = &AurUpdate> {
        self.updates.iter().map(|offered| &offered.update)
    }

    fn name_of<'name>(&'name self, base: &'name str) -> &'name str {
        self.updates
            .iter()
            .find(|offered| offered.update.base == base)
            .map_or(base, |offered| offered.name.as_str())
    }
}

fn app_names(pages: Option<&Pages<'_>>, wanted: &HashSet<&str>) -> HashMap<String, AppName> {
    let Some(pages) = pages.filter(|_| !wanted.is_empty()) else {
        return HashMap::new();
    };
    installed_app_names(pages, wanted).unwrap_or_else(|error| {
        log::warn!("naming the AUR's updates by their packages: {error}");
        HashMap::new()
    })
}

fn installed_app_names(
    pages: &Pages<'_>,
    wanted: &HashSet<&str>,
) -> Result<HashMap<String, AppName>, CatalogError> {
    let mut names = HashMap::new();
    for (package, index) in pages.installed_apps_by_package()? {
        if wanted.contains(package) {
            let app = pages.catalog.app(index)?;
            let name = AppName {
                id: app.id.to_string(),
                name: app.name.to_string(),
            };
            names.insert(package.to_string(), name);
        }
    }
    Ok(names)
}

impl OfferedUpdate {
    fn named(update: AurUpdate, names: &HashMap<String, AppName>) -> OfferedUpdate {
        let package = package_shown(&update.packages, |package| names.contains_key(package))
            .unwrap_or(&update.base);
        let (id, name) = names.get(package).map_or_else(
            || (format!("{PACKAGE_ID_PREFIX}{package}"), package.to_string()),
            |app| (app.id.clone(), app.name.clone()),
        );
        OfferedUpdate { id, name, update }
    }

    fn to_json(&self, updates_in_plan: usize) -> Value {
        let update = &self.update;
        let minutes = minutes_of(&update.plan);
        let mut sent = SentFiles::of_one_update_among(updates_in_plan);
        let files = sent.files_json(&update.files);
        let also_builds: Vec<Value> = update
            .also_builds
            .iter()
            .map(|also| also_built_json(also, &mut sent))
            .collect();
        json!({
            "base": update.base,
            "id": self.id,
            "name": self.name,
            "packages": update.packages,
            "from": update.from,
            "to": update.to,
            "maintainer": update.maintainer,
            "commit": update.commit,
            "mark": update.mark(),
            "selected": update.is_routine(),
            "builds": minutes.is_some(),
            "minutes": minutes,
            "files": files,
            "needs": update.needed_updates(),
            "also_builds": also_builds,
        })
    }
}

fn also_built_json(also: &AlsoBuilt, sent: &mut SentFiles) -> Value {
    json!({
        "base": also.base,
        "packages": also.packages,
        "to": also.to,
        "maintainer": also.maintainer,
        "commit": also.commit,
        "update": also.is_update,
        "files": sent.files_json(&also.files),
    })
}

fn minutes_of(plan: &AurPlan) -> Option<u64> {
    let mut by_base: HashMap<&str, u64> = HashMap::new();
    for build in &plan.builds {
        if let Some(minutes) = build.time.minutes() {
            let longest = by_base.entry(&build.base).or_default();
            *longest = minutes.max(*longest);
        }
    }
    (!by_base.is_empty()).then(|| by_base.values().sum())
}
