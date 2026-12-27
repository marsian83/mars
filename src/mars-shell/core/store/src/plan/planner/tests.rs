use super::change::UPDATE_ALL_TITLE;
use super::rows::Reason;
use super::rows::row_reason;
use super::*;
use crate::aur::AurWaiting;
use crate::installed::AurAnswer;

fn printed(names: &[&str]) -> Vec<Printed> {
    names
        .iter()
        .map(|name| Printed {
            name: (*name).to_string(),
            version: "1.0-1".to_string(),
            repo: "extra".to_string(),
            download: 1_000,
        })
        .collect()
}

#[test]
fn an_install_that_upgrades_an_installed_package_puts_the_system_first() {
    let installed = ["glib2", "bash"];
    let is_installed = |name: &str| installed.contains(&name);
    assert!(!is_behind(
        &printed(&["obs-studio", "ffmpeg"]),
        is_installed
    ));
    assert!(is_behind(&printed(&["obs-studio", "glib2"]), is_installed));
    assert!(!is_behind(&[], is_installed));
}

#[test]
fn rows_name_the_target_new_dependencies_and_updates() {
    assert_eq!(row_reason(true, true), Reason::Target);
    assert_eq!(row_reason(true, false), Reason::Target);
    assert_eq!(row_reason(false, true), Reason::Update);
    assert_eq!(row_reason(false, false), Reason::Dependency);
}

#[test]
fn plan_requests_need_a_known_kind_and_an_id_to_install_or_remove() {
    let package = Change::asked(&json!({"kind": "install", "id": "pkg:zip"}), None).unwrap();
    assert_eq!(package.title(), "zip");
    assert_eq!(package.targets(), ["zip"]);
    let update = Change::asked(&json!({"kind": "update_all"}), None).unwrap();
    assert_eq!(update.title(), UPDATE_ALL_TITLE);
    let missing = Change::asked(&json!({"kind": "remove"}), None).unwrap_err();
    assert_eq!(missing.code(), "bad_request");
    let unknown = Change::asked(&json!({"kind": "install", "id": "org.example.App"}), None);
    assert_eq!(unknown.unwrap_err().code(), "not_found");
    let kind = Change::asked(&json!({"kind": "upgrade"}), None).unwrap_err();
    assert_eq!(kind.code(), "bad_request");
}

#[test]
fn install_anyway_is_an_install_that_ends_the_hold_on_its_package() {
    let asked = json!({"kind": "install_anyway", "id": "pkg:firefox"});
    let anyway = Change::asked(&asked, None).unwrap();
    assert_eq!(anyway.kind_name(), "install");
    assert_eq!(anyway.targets(), ["firefox"]);
    assert_eq!(anyway.apps(), ["pkg:firefox"]);
    assert!(anyway.ends_holds());
    assert!(anyway.aur_install().is_none());
    let install = Change::asked(&json!({"kind": "install", "id": "pkg:firefox"}), None);
    assert!(!install.unwrap().ends_holds());
}

#[test]
fn install_anyway_names_every_held_package_its_target_needs() {
    let anyway = Change::asked(
        &json!({"kind": "install_anyway", "id": "pkg:firefox"}),
        None,
    )
    .unwrap();
    let resolved = printed(&["firefox", "icu", "nss"]);
    let held = ["firefox", "icu", "mesa"];
    let named = named_past_holds(&anyway, &resolved, |name, _| held.contains(&name));
    assert_eq!(named, ["firefox", "icu"]);
    let changes = RepoChanges {
        printed: printed(&["firefox", "icu", "glibc"]),
        named_past_holds: named,
        ..RepoChanges::default()
    };
    assert!(changes.is_target(&anyway, "icu"));
    assert!(!changes.is_target(&anyway, "glibc"));
    assert_eq!(
        changes.holds_ended(&anyway),
        json!({"version": "1.0", "also": [{"name": "icu", "version": "1.0"}]})
    );
    let install = Change::asked(&json!({"kind": "install", "id": "pkg:firefox"}), None);
    assert!(changes.holds_ended(&install.unwrap()).is_null());
}

#[test]
fn a_packages_plan_installs_or_removes_named_packages_under_its_title() {
    let asked = json!({"kind": "packages", "title": "NVIDIA driver",
                           "install": ["nvidia-open", "libva-nvidia-driver"]});
    let install = Change::asked(&asked, None).unwrap();
    assert_eq!(install.kind_name(), "install");
    assert_eq!(install.title(), "NVIDIA driver");
    assert!(install.is_target("libva-nvidia-driver"));
    assert!(install.apps().is_empty());
    let asked = json!({"kind": "packages", "title": "NVIDIA driver", "remove": ["nvidia-open"]});
    assert!(Change::asked(&asked, None).unwrap().removes());
    for refused in [
        json!({"kind": "packages", "title": "T", "install": ["a"], "remove": ["b"]}),
        json!({"kind": "packages", "title": "T", "install": []}),
        json!({"kind": "packages", "title": "T", "install": [""]}),
        json!({"kind": "packages", "install": ["a"]}),
    ] {
        assert_eq!(
            Change::asked(&refused, None).unwrap_err().code(),
            "bad_request"
        );
    }
}

#[test]
fn asks_keep_their_order_and_a_choice_knows_a_later_one_waits() {
    let mut plans = KeptPlans::default();
    let answer = AurAnswer {
        waiting: &AurWaiting::default(),
        reached: true,
    };
    let offer = AurOffer::made(&answer, &PackageDbs::default(), None);
    plans.keep(KeptPlan {
        plan: json!({"id": "plan-1", "kind": "update_all"}),
        offer: Some(Arc::new(offer)),
    });
    let choice = || {
        let args = json!({"plan": "plan-1", "bases": []});
        Question::ChooseAur(AurChoice::asked(&args, &plans).unwrap())
    };
    let (asks, asked) = mpsc::channel();
    let questions = [
        choice(),
        Question::Plan(Box::new(Change::UpdateAll), Filter::All),
        choice(),
    ];
    for (call, question) in (1..).zip(questions) {
        asks.send(Ask { call, question }).unwrap();
    }
    drop(asks);
    let mut waiting = VecDeque::new();
    let first = next_ask(&asked, &mut waiting).unwrap();
    assert_eq!(first.call, 1);
    assert!(waiting.iter().any(Ask::is_choice));
    assert_eq!(next_ask(&asked, &mut waiting).unwrap().call, 2);
    assert_eq!(next_ask(&asked, &mut waiting).unwrap().call, 3);
    assert!(waiting.is_empty());
    assert!(next_ask(&asked, &mut waiting).is_none());
}
