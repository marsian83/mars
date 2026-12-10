use std::iter;

use serde_json::Value;
use thiserror::Error;

const TARGET: &str = "target";
const DEPENDENCY: &str = "dependency";
const BUILD_TOOL: &str = "build_tool";
const REPO_SOURCE: &str = "repo";
const AUR_SOURCE: &str = "aur";
const REPO_FLAG: &str = "--repo";
const TARGET_FLAG: &str = "--target";
const SYSTEM_FIRST_FLAG: &str = "--system-first";
const ANYWAY_FLAG: &str = "--anyway";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verb {
    Install,
    Remove,
    Update,
    InstallBuilt,
    Repair,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct HelperCall {
    pub(crate) verb: Verb,
    pub(crate) arguments: Vec<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub(crate) enum CallError {
    #[error("a plan of kind {0:?} can't run")]
    UnknownKind(Option<String>),
    #[error("the plan names no package to change")]
    NoTarget,
    #[error("the plan's AUR build {0} has no base or commit")]
    UnreadableBuild(String),
}

struct PlanRows<'plan> {
    packages: &'plan [Value],
    builds: Vec<String>,
    behind: bool,
}

struct BuildGroup<'plan> {
    source: String,
    packages: Vec<&'plan str>,
}

impl Verb {
    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Verb::Install => "install",
            Verb::Remove => "remove",
            Verb::Update => "update",
            Verb::InstallBuilt => "install-built",
            Verb::Repair => "repair",
        }
    }

    #[must_use]
    pub(crate) fn waits_for_pacman(self) -> bool {
        match self {
            Verb::Install | Verb::Remove | Verb::Update | Verb::InstallBuilt => true,
            Verb::Repair => false,
        }
    }
}

impl HelperCall {
    pub(crate) fn for_plan(plan: &Value) -> Result<HelperCall, CallError> {
        let rows = PlanRows::of(plan)?;
        let ends_holds = plan.get("ends_holds").and_then(Value::as_bool) == Some(true);
        match plan.get("kind").and_then(Value::as_str) {
            Some("install") if ends_holds => rows.install_anyway(),
            Some("install") => rows.install(),
            Some("remove") => Ok(HelperCall {
                verb: Verb::Remove,
                arguments: rows.targets()?,
            }),
            Some("update_all") => Ok(HelperCall {
                verb: Verb::Update,
                arguments: Vec::new(),
            }),
            Some("repair") => Ok(HelperCall {
                verb: Verb::Repair,
                arguments: Vec::new(),
            }),
            other => Err(CallError::UnknownKind(other.map(String::from))),
        }
    }

    #[must_use]
    pub(crate) fn argv(&self) -> Vec<&str> {
        iter::once(self.verb.as_str())
            .chain(self.arguments.iter().map(String::as_str))
            .collect()
    }
}

impl<'plan> PlanRows<'plan> {
    fn of(plan: &'plan Value) -> Result<PlanRows<'plan>, CallError> {
        let listed = |field: &str| {
            plan.get(field)
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice)
        };
        Ok(PlanRows {
            packages: listed("packages"),
            builds: built_arguments(listed("aur"))?,
            behind: plan.get("system_first").is_some_and(Value::is_object),
        })
    }

    fn install(self) -> Result<HelperCall, CallError> {
        if !self.builds.is_empty() {
            let repo = self.names_from(REPO_SOURCE, &[TARGET, DEPENDENCY, BUILD_TOOL]);
            return Ok(self.install_built(repo));
        }
        let targets = self.targets()?;
        let verb = if self.behind {
            Verb::Update
        } else {
            Verb::Install
        };
        Ok(HelperCall {
            verb,
            arguments: targets,
        })
    }

    fn install_anyway(&self) -> Result<HelperCall, CallError> {
        let mut arguments = vec![ANYWAY_FLAG.to_string()];
        arguments.extend(self.targets()?);
        Ok(HelperCall {
            verb: Verb::Update,
            arguments,
        })
    }

    fn install_built(self, repo: Vec<String>) -> HelperCall {
        let mut targets = self.names_from(REPO_SOURCE, &[TARGET]);
        targets.extend(self.names_from(AUR_SOURCE, &[TARGET]));
        let mut arguments = self.builds;
        push_flagged(&mut arguments, REPO_FLAG, repo);
        push_flagged(&mut arguments, TARGET_FLAG, targets);
        if self.behind {
            arguments.push(SYSTEM_FIRST_FLAG.to_string());
        }
        HelperCall {
            verb: Verb::InstallBuilt,
            arguments,
        }
    }

    fn targets(&self) -> Result<Vec<String>, CallError> {
        let targets = self.names_from(REPO_SOURCE, &[TARGET]);
        if targets.is_empty() {
            return Err(CallError::NoTarget);
        }
        Ok(targets)
    }

    fn names_from(&self, source: &str, reasons: &[&str]) -> Vec<String> {
        self.packages
            .iter()
            .filter(|row| row.get("source").and_then(Value::as_str) == Some(source))
            .filter(|row| {
                row.get("reason")
                    .and_then(Value::as_str)
                    .is_some_and(|reason| reasons.contains(&reason))
            })
            .filter_map(|row| row.get("name").and_then(Value::as_str))
            .map(String::from)
            .collect()
    }
}

fn push_flagged(arguments: &mut Vec<String>, flag: &str, names: Vec<String>) {
    if names.is_empty() {
        return;
    }
    arguments.push(flag.to_string());
    arguments.extend(names);
}

fn built_arguments(aur: &[Value]) -> Result<Vec<String>, CallError> {
    let mut groups: Vec<BuildGroup<'_>> = Vec::new();
    for build in aur {
        let text = |field: &str| build.get(field).and_then(Value::as_str);
        let package = text("package").unwrap_or_default();
        let (Some(base), Some(commit)) = (text("base"), text("commit")) else {
            return Err(CallError::UnreadableBuild(package.to_string()));
        };
        let source = format!("{base}@{commit}");
        if let Some(group) = groups.last_mut().filter(|group| group.source == source) {
            group.packages.push(package);
            continue;
        }
        groups.push(BuildGroup {
            source,
            packages: vec![package],
        });
    }
    Ok(groups
        .into_iter()
        .map(|group| format!("{}/{}", group.source, group.packages.join(",")))
        .collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TOOL_COMMIT: &str = "1111111111111111111111111111111111111111";
    const LIB_COMMIT: &str = "2222222222222222222222222222222222222222";

    fn row(name: &str, source: &str, reason: &str) -> Value {
        json!({"name": name, "source": source, "reason": reason})
    }

    fn argv_of(plan: &Value) -> Vec<String> {
        let call = HelperCall::for_plan(plan).unwrap();
        call.argv().into_iter().map(String::from).collect()
    }

    fn aur_install(system_first: &Value) -> Value {
        json!({
            "kind": "install",
            "packages": [
                row("gtk4", "repo", "dependency"),
                row("cargo", "repo", "build_tool"),
                row("libtool-bin", "aur", "dependency"),
                row("tool", "aur", "target"),
                row("tool-cli", "aur", "dependency"),
            ],
            "aur": [
                {"package": "libtool-bin", "base": "libtool-bin", "commit": LIB_COMMIT},
                {"package": "tool", "base": "tool", "commit": TOOL_COMMIT},
                {"package": "tool-cli", "base": "tool", "commit": TOOL_COMMIT},
            ],
            "system_first": system_first,
        })
    }

    #[test]
    fn a_repo_app_with_an_aur_companion_names_both_as_targets_of_one_built_install() {
        let plan = json!({
            "kind": "install",
            "packages": [
                row("steam", "repo", "target"),
                row("lib32-mesa", "repo", "dependency"),
                row("ge-proton", "aur", "target"),
            ],
            "aur": [{"package": "ge-proton", "base": "ge-proton", "commit": TOOL_COMMIT}],
            "system_first": null,
        });
        let built = format!("ge-proton@{TOOL_COMMIT}/ge-proton");
        assert_eq!(
            argv_of(&plan),
            [
                "install-built",
                built.as_str(),
                "--repo",
                "steam",
                "lib32-mesa",
                "--target",
                "steam",
                "ge-proton"
            ]
        );
    }

    #[test]
    fn a_repo_install_installs_only_its_target() {
        let plan = json!({
            "kind": "install",
            "packages": [row("gimp", "repo", "target"), row("babl", "repo", "dependency")],
            "aur": [],
            "system_first": null,
        });
        assert_eq!(argv_of(&plan), ["install", "gimp"]);
    }

    #[test]
    fn an_install_behind_the_mirrors_updates_the_system_with_it() {
        let plan = json!({
            "kind": "install",
            "packages": [row("gimp", "repo", "target"), row("glibc", "repo", "update")],
            "aur": [],
            "system_first": {"count": 1, "download": 10, "restart": true},
        });
        assert_eq!(argv_of(&plan), ["update", "gimp"]);
    }

    #[test]
    fn install_anyway_updates_the_system_with_its_target_after_ending_the_hold() {
        let plan = json!({
            "kind": "install",
            "ends_holds": true,
            "packages": [row("firefox", "repo", "target"), row("glibc", "repo", "update")],
            "aur": [],
            "system_first": {"count": 1, "download": 10, "restart": true},
        });
        assert_eq!(argv_of(&plan), ["update", "--anyway", "firefox"]);
        let without_target = json!({"kind": "install", "ends_holds": true, "packages": []});
        assert_eq!(
            HelperCall::for_plan(&without_target),
            Err(CallError::NoTarget)
        );
    }

    #[test]
    fn a_remove_names_its_target_and_leaves_dependencies_to_pacman() {
        let plan = json!({
            "kind": "remove",
            "packages": [row("gimp", "repo", "target"), row("babl", "repo", "dependency")],
        });
        assert_eq!(argv_of(&plan), ["remove", "gimp"]);
    }

    #[test]
    fn update_all_and_repair_take_no_names() {
        let update_all =
            json!({"kind": "update_all", "packages": [row("glibc", "repo", "update")]});
        assert_eq!(argv_of(&update_all), ["update"]);
        assert_eq!(argv_of(&json!({"kind": "repair"})), ["repair"]);
    }

    #[test]
    fn an_aur_install_builds_in_order_and_groups_split_packages_of_one_base() {
        let lib = format!("libtool-bin@{LIB_COMMIT}/libtool-bin");
        let tool = format!("tool@{TOOL_COMMIT}/tool,tool-cli");
        assert_eq!(
            argv_of(&aur_install(&Value::Null)),
            [
                "install-built",
                lib.as_str(),
                tool.as_str(),
                "--repo",
                "gtk4",
                "cargo",
                "--target",
                "tool"
            ]
        );
    }

    #[test]
    fn an_aur_install_behind_the_mirrors_builds_under_install_built_with_the_system_first() {
        let behind = json!({"count": 3, "download": 0, "restart": false});
        let lib = format!("libtool-bin@{LIB_COMMIT}/libtool-bin");
        let tool = format!("tool@{TOOL_COMMIT}/tool,tool-cli");
        assert_eq!(
            argv_of(&aur_install(&behind)),
            [
                "install-built",
                lib.as_str(),
                tool.as_str(),
                "--repo",
                "gtk4",
                "cargo",
                "--target",
                "tool",
                "--system-first"
            ]
        );
    }

    #[test]
    fn a_split_group_names_only_the_target_package_as_the_app() {
        let plan = json!({
            "kind": "install",
            "packages": [row("tool-cli", "aur", "dependency"), row("tool", "aur", "target")],
            "aur": [
                {"package": "tool-cli", "base": "tool", "commit": TOOL_COMMIT},
                {"package": "tool", "base": "tool", "commit": TOOL_COMMIT},
            ],
            "system_first": null,
        });
        let tool = format!("tool@{TOOL_COMMIT}/tool-cli,tool");
        assert_eq!(
            argv_of(&plan),
            ["install-built", tool.as_str(), "--target", "tool"]
        );
    }

    #[test]
    fn a_plan_without_a_target_or_a_known_kind_is_refused() {
        let empty_install = json!({"kind": "install", "packages": []});
        assert_eq!(
            HelperCall::for_plan(&empty_install),
            Err(CallError::NoTarget)
        );
        assert_eq!(
            HelperCall::for_plan(&json!({"kind": "downgrade"})),
            Err(CallError::UnknownKind(Some("downgrade".to_string())))
        );
    }

    #[test]
    fn an_aur_build_without_its_commit_is_refused() {
        let plan = json!({
            "kind": "install",
            "aur": [{"package": "tool", "base": "tool"}],
        });
        assert_eq!(
            HelperCall::for_plan(&plan),
            Err(CallError::UnreadableBuild("tool".to_string()))
        );
    }

    #[test]
    fn every_verb_waits_for_pacman_except_repair_which_clears_a_stale_lock() {
        assert!(Verb::Install.waits_for_pacman());
        assert!(!Verb::Repair.waits_for_pacman());
    }
}
