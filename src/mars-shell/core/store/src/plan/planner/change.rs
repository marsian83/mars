use std::slice;

use mars_store_catalog::Catalog;
use mars_store_catalog::Source;
use serde_json::Value;

use super::companions;
use super::errors::AskError;
use crate::aur::AurRecord;
use crate::aur::Variant;
use crate::pages::PACKAGE_ID_PREFIX;

pub(super) const UPDATE_ALL_TITLE: &str = "Update all";
pub(super) const REPAIR_TITLE: &str = "Repair";

#[derive(Debug)]
pub(crate) struct Target {
    pub(super) id: String,
    pub(super) package: String,
    pub(super) name: String,
    pub(super) source: Source,
    pub(super) aur: Option<AurRecord>,
    pub(super) repo_targets: Vec<String>,
    pub(super) aur_with: Option<String>,
}

#[derive(Debug)]
pub(crate) struct Packages {
    title: String,
    names: Vec<String>,
}

#[derive(Debug)]
pub(crate) enum Change {
    Install(Target),
    InstallAnyway(Target),
    Remove(Target),
    InstallPackages(Packages),
    RemovePackages(Packages),
    UpdateAll,
    Repair,
}

impl Change {
    pub(crate) fn asked(args: &Value, catalog: Option<&Catalog>) -> Result<Change, AskError> {
        let target = || {
            let id = args
                .get("id")
                .and_then(Value::as_str)
                .ok_or(AskError::NoTarget)?;
            Target::of(id, catalog)
        };
        match args.get("kind").and_then(Value::as_str) {
            Some("install") => Ok(Change::Install(target()?)),
            Some("install_anyway") => Ok(Change::InstallAnyway(target()?)),
            Some("remove") => Ok(Change::Remove(target()?)),
            Some("packages") => Packages::asked(args),
            Some("update_all") => Ok(Change::UpdateAll),
            Some("repair") => Ok(Change::Repair),
            _ => Err(AskError::UnknownKind),
        }
    }

    pub(super) fn kind_name(&self) -> &'static str {
        match self {
            Change::Install(_) | Change::InstallAnyway(_) | Change::InstallPackages(_) => "install",
            Change::Remove(_) | Change::RemovePackages(_) => "remove",
            Change::UpdateAll => "update_all",
            Change::Repair => "repair",
        }
    }

    pub(super) fn title(&self) -> &str {
        match self {
            Change::Install(target) | Change::InstallAnyway(target) | Change::Remove(target) => {
                &target.name
            }
            Change::InstallPackages(packages) | Change::RemovePackages(packages) => &packages.title,
            Change::UpdateAll => UPDATE_ALL_TITLE,
            Change::Repair => REPAIR_TITLE,
        }
    }

    pub(super) fn apps(&self) -> Vec<&str> {
        match self {
            Change::Install(target) | Change::InstallAnyway(target) | Change::Remove(target) => {
                vec![target.id.as_str()]
            }
            Change::InstallPackages(_)
            | Change::RemovePackages(_)
            | Change::UpdateAll
            | Change::Repair => Vec::new(),
        }
    }

    pub(super) fn ends_holds(&self) -> bool {
        matches!(self, Change::InstallAnyway(_))
    }

    #[must_use]
    pub(crate) fn aur_install(&self) -> Option<&str> {
        match self {
            Change::Install(target) if target.source == Source::Aur => Some(&target.package),
            Change::Install(_)
            | Change::InstallAnyway(_)
            | Change::Remove(_)
            | Change::InstallPackages(_)
            | Change::RemovePackages(_)
            | Change::UpdateAll
            | Change::Repair => None,
        }
    }

    #[must_use]
    pub(crate) fn app_id(&self) -> &str {
        match self {
            Change::Install(target) | Change::InstallAnyway(target) | Change::Remove(target) => {
                &target.id
            }
            Change::InstallPackages(_)
            | Change::RemovePackages(_)
            | Change::UpdateAll
            | Change::Repair => "",
        }
    }

    #[must_use]
    pub(crate) fn installing(self, pick: Variant) -> Change {
        match self {
            Change::Install(target) => Change::Install(Target {
                id: target.id,
                repo_targets: vec![pick.package.clone()],
                package: pick.package,
                name: target.name,
                source: pick.source,
                aur: pick.record,
                aur_with: None,
            }),
            other => other,
        }
    }

    pub(super) fn targets(&self) -> &[String] {
        match self {
            Change::Install(target) => &target.repo_targets,
            Change::InstallAnyway(target) | Change::Remove(target) => {
                slice::from_ref(&target.package)
            }
            Change::InstallPackages(packages) | Change::RemovePackages(packages) => &packages.names,
            Change::UpdateAll | Change::Repair => &[],
        }
    }

    pub(super) fn is_target(&self, package: &str) -> bool {
        self.targets().iter().any(|target| target == package)
            || matches!(self, Change::Install(target) if target.aur_with.as_deref() == Some(package))
    }

    pub(super) fn removes(&self) -> bool {
        matches!(self, Change::Remove(_) | Change::RemovePackages(_))
    }
}

impl Packages {
    fn asked(args: &Value) -> Result<Change, AskError> {
        let title = args
            .get("title")
            .and_then(Value::as_str)
            .filter(|title| !title.is_empty())
            .ok_or(AskError::NoPackages)?;
        let names = |field: &str| -> Option<Vec<String>> {
            let names: Vec<String> = args
                .get(field)?
                .as_array()?
                .iter()
                .map(|name| {
                    name.as_str()
                        .filter(|name| !name.is_empty())
                        .map(String::from)
                })
                .collect::<Option<Vec<String>>>()?;
            (!names.is_empty()).then_some(names)
        };
        let packages = |listed| Packages {
            title: title.to_string(),
            names: listed,
        };
        match (names("install"), names("remove")) {
            (Some(install), None) => Ok(Change::InstallPackages(packages(install))),
            (None, Some(remove)) => Ok(Change::RemovePackages(packages(remove))),
            _ => Err(AskError::NoPackages),
        }
    }
}

impl Target {
    fn of(id: &str, catalog: Option<&Catalog>) -> Result<Target, AskError> {
        if let Some(package) = id.strip_prefix(PACKAGE_ID_PREFIX) {
            let in_aur = match catalog {
                Some(catalog) => catalog.find_aur(package)?.is_some(),
                None => false,
            };
            return Ok(Target {
                id: id.to_string(),
                package: package.to_string(),
                name: package.to_string(),
                source: if in_aur { Source::Aur } else { Source::Repo },
                aur: None,
                repo_targets: vec![package.to_string()],
                aur_with: None,
            });
        }
        let unknown = || AskError::UnknownApp(id.to_string());
        let catalog = catalog.ok_or_else(unknown)?;
        let index = catalog.find_app(id)?.ok_or_else(unknown)?;
        let app = catalog.app(index)?;
        let mut repo_targets = vec![app.package.to_string()];
        let mut aur_with = None;
        if app.source == Source::Repo {
            for companion in companions::of(id) {
                if catalog.find_aur(&companion)?.is_none() {
                    repo_targets.push(companion);
                } else if aur_with.is_none() {
                    aur_with = Some(companion);
                }
            }
        }
        Ok(Target {
            id: id.to_string(),
            package: app.package.to_string(),
            name: app.name.to_string(),
            source: app.source,
            aur: None,
            repo_targets,
            aur_with,
        })
    }
}
