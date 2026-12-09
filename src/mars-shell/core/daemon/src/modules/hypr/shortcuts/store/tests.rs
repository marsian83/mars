
use super::*;

const SAMPLE: &str = r#"
[keys]
"window.close" = ["SUPER+q"]
"app.terminal" = ["SUPER+return", "SUPER+t", "CTRL+ALT+t"]
"shell.night-light" = []

[modifiers]
"workspace.go" = "CTRL+ALT"

[[added]]
id = "mine.1"
name = "Spotify"
keys = ["SUPER+m"]
app = "spotify"
"#;

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(ToString::to_string).collect()
}

fn sample() -> Mine {
    Mine::parsed(SAMPLE).expect("the sample parses")
}

#[test]
fn the_sample_reads_into_its_parts() {
    let mine = sample();
    assert_eq!(mine.keys["window.close"], list(&["SUPER+q"]));
    assert!(mine.keys["shell.night-light"].is_empty());
    assert_eq!(mine.modifiers["workspace.go"], "CTRL+ALT");
    assert_eq!(
        mine.added,
        vec![Added {
            id: "mine.1".into(),
            name: "Spotify".into(),
            keys: list(&["SUPER+m"]),
            run: Run::App("spotify".into()),
        }]
    );
}

#[test]
fn written_toml_reads_back_the_same() {
    let mut mine = sample();
    mine.add(
        "Top".into(),
        list(&["SUPER+ALT+b"]),
        Run::Command("btop \"x\" \\ y".into()),
    );
    let again = Mine::parsed(&mine.toml()).expect("written TOML parses");
    assert_eq!(again, mine);
    assert_eq!(again.toml(), mine.toml());
}

#[test]
fn an_empty_file_is_no_changes() {
    assert_eq!(Mine::parsed("").expect("empty parses"), Mine::default());
}

#[test]
fn a_wrong_shape_is_unreadable() {
    for text in [
        "keys = 3",
        "[keys]\n\"window.close\" = \"SUPER+q\"",
        "[modifiers]\n\"workspace.go\" = [\"SUPER\"]",
        "[[added]]\nid = \"mine.1\"\nname = \"A\"\nkeys = []",
        "[[added]]\nid = \"mine.1\"\nname = \"A\"\nkeys = []\napp = \"a b\"",
        "[[added]]\nid = \"mine.1\"\nname = \"A\"\nkeys = []\napp = \"a\"\ncommand = \"b\"",
    ] {
        assert!(
            matches!(Mine::parsed(text), Err(Unreadable::Shape(_))),
            "{text}"
        );
    }
    assert!(matches!(Mine::parsed("[keys"), Err(Unreadable::Toml(_))));
}

#[test]
fn the_sample_renders_as_data_only_lua() {
    let expected = format!(
            "{HEADER}
return {{
    keys = {{
        [\"app.terminal\"] = {{ \"SUPER+return\", \"SUPER+t\", \"CTRL+ALT+t\" }},
        [\"shell.night-light\"] = {{}},
        [\"window.close\"] = {{ \"SUPER+q\" }},
    }},
    modifiers = {{
        [\"workspace.go\"] = \"CTRL+ALT\",
    }},
    added = {{
        {{ id = \"mine.1\", name = \"Spotify\", keys = {{ \"SUPER+m\" }}, run = \"mars-app spotify\" }},
    }},
}}
"
        );
    assert_eq!(sample().lua(), expected);
}

#[test]
fn nothing_set_renders_empty_tables() {
    assert_eq!(
        Mine::default().lua(),
        format!(
            "{HEADER}\nreturn {{\n    keys = {{}},\n    modifiers = {{}},\n    added = {{}},\n}}\n"
        )
    );
}

#[test]
fn a_command_renders_as_it_is() {
    let mut mine = Mine::default();
    mine.add("Top".into(), vec![], Run::Command("kitty -e btop".into()));
    assert!(mine.lua().contains("run = \"kitty -e btop\""));
}

#[test]
fn lua_strings_escape_what_would_end_or_bend_them() {
    assert_eq!(lua_string("a\"b"), r#""a\"b""#);
    assert_eq!(lua_string("a\\b"), r#""a\\b""#);
    assert_eq!(lua_string("a\nb\rc"), r#""a\nb\rc""#);
    assert_eq!(lua_string("]]"), r#""]]""#);
    assert_eq!(lua_string("a\u{1}1\u{7f}"), r#""a\0011\127""#);
    assert_eq!(lua_string("Café ✓"), "\"Café ✓\"");
}

#[test]
fn reset_all_keeps_added_shortcuts() {
    let mut mine = sample();
    mine.reset_all();
    assert!(mine.keys.is_empty());
    assert!(mine.modifiers.is_empty());
    assert_eq!(mine.added.len(), 1);
}

#[test]
fn reset_one_drops_its_keys_and_its_family_members() {
    let mut mine = sample();
    mine.set_keys("workspace.go/1", list(&["SUPER+a"]));
    mine.reset("workspace.go");
    mine.reset("window.close");
    assert!(!mine.modifiers.contains_key("workspace.go"));
    assert!(!mine.keys.contains_key("workspace.go/1"));
    assert!(!mine.keys.contains_key("window.close"));
    assert!(mine.keys.contains_key("app.terminal"));
}

#[test]
fn a_family_change_leaves_no_member_overrides() {
    let mut mine = Mine::default();
    mine.set_keys("workspace.go/1", list(&["SUPER+a"]));
    mine.set_modifiers("workspace.go", "SUPER+ALT".into());
    assert!(mine.keys.is_empty());
    assert_eq!(mine.modifiers["workspace.go"], "SUPER+ALT");
}

#[test]
fn added_shortcuts_take_the_next_free_id() {
    let mut mine = sample();
    let id = mine.add("B".into(), vec![], Run::App("b".into()));
    assert_eq!(id.as_deref(), Some("mine.2"));
    assert!(mine.remove_added("mine.1"));
    let next = mine.add("C".into(), vec![], Run::App("c".into()));
    assert_eq!(next.as_deref(), Some("mine.3"));
    assert!(!mine.remove_added("mine.1"));
}

#[test]
fn the_newest_added_id_is_never_given_again() {
    let mut mine = sample();
    let newest = mine
        .add("B".into(), vec![], Run::App("b".into()))
        .expect("an id is free");
    assert!(mine.remove_added(&newest));
    let mut again = Mine::parsed(&mine.toml()).expect("written TOML parses");
    let next = again.add("C".into(), vec![], Run::App("c".into()));
    assert_eq!(next.as_deref(), Some("mine.3"));
}

#[test]
fn no_id_is_given_past_the_last_number() {
    let mut mine = Mine {
        last_added: u32::MAX,
        ..Mine::default()
    };
    assert_eq!(mine.add("B".into(), vec![], Run::App("b".into())), None);
    assert!(mine.added.is_empty());
    assert_eq!(mine.last_added, u32::MAX);
    let mut held = Mine::default();
    held.added.push(Added {
        id: format!("{ADDED_ID_PREFIX}{}", u32::MAX),
        name: "A".into(),
        keys: vec![],
        run: Run::App("a".into()),
    });
    assert_eq!(held.add("B".into(), vec![], Run::App("b".into())), None);
    assert_eq!(held.added.len(), 1);
}

#[test]
fn a_file_past_the_lua_readers_limits_is_unreadable() {
    let added = |fields: &str| format!("[[added]]\nid = \"mine.1\"\nkeys = []\n{fields}");
    let long_app = format!("app = \"{}\"", "a".repeat(limits::LONGEST_RUN_BYTES));
    let many_keys = ["\"SUPER+q\""; limits::MOST_KEYS + 1].join(", ");
    for text in [
        "[keys]\n\"window close\" = []".to_string(),
        "[keys]\n\"window.close\" = [\"SUPER+ä\"]".to_string(),
        "[keys]\n\"window.close\" = [\"SUPER+q+w\"]".to_string(),
        format!("[keys]\n\"window.close\" = [{many_keys}]"),
        "[modifiers]\n\"workspace.go\" = \"\"".to_string(),
        "[modifiers]\n\"workspace.go\" = \"SUPER+q\"".to_string(),
        added(&format!("name = \"A\"\n{long_app}")),
        added("name = \"\"\napp = \"a\""),
        added("name = \"A\"\ncommand = \"\""),
        format!(
            "{}\n{}",
            added("name = \"A\"\napp = \"a\""),
            added("name = \"B\"\napp = \"b\"")
        ),
        "last_added = -1".to_string(),
    ] {
        assert!(
            matches!(Mine::parsed(&text), Err(Unreadable::Shape(_))),
            "{text}"
        );
    }
}

#[test]
fn replacing_an_added_shortcut_keeps_its_id() {
    let mut mine = sample();
    assert!(mine.replace_added(
        "mine.1",
        "Music".into(),
        list(&["SUPER+ALT+m"]),
        Run::Command("spotify".into())
    ));
    let one = mine.added("mine.1").expect("still there");
    assert_eq!(one.name, "Music");
    assert_eq!(one.run, Run::Command("spotify".into()));
    assert!(!mine.replace_added("mine.9", "X".into(), vec![], Run::App("x".into())));
}

#[test]
fn app_ids_are_plain_names() {
    for good in ["spotify", "org.gnome.Nautilus", "zen_browser-2"] {
        assert!(is_app_id(good), "{good}");
    }
    for bad in ["", "a b", "a;rm", "$(x)", "-e", "a/b"] {
        assert!(!is_app_id(bad), "{bad}");
    }
}
