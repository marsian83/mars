    use super::*;
    use crate::modules::hypr::shortcuts::LayoutNames;
    use crate::modules::hypr::shortcuts::keymap::Keymap;
    use crate::modules::hypr::shortcuts::store::Run;

    const Q: u32 = 24;
    const W: u32 = 25;

    fn us() -> Keymap {
        Keymap::of(&LayoutNames {
            rules: "evdev".into(),
            model: "pc105".into(),
            layout: "us".into(),
            variant: String::new(),
            options: String::new(),
        })
        .expect("xkeyboard-config has the us layout")
    }

    fn shortcut(id: &str, description: &str, keys: &[&str], family: Option<&str>) -> Shortcut {
        let keys: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
        Shortcut {
            id: Some(id.into()),
            group: "Windows".into(),
            description: description.into(),
            demo: String::new(),
            keys: keys.clone(),
            defaults: keys,
            state: State::Default,
            family: family.map(str::to_string),
            pointer: false,
            kept: false,
        }
    }

    fn registry() -> Registry {
        let mut drag = shortcut(
            "window.drag-move",
            "Move window",
            &["SUPER+mouse:272"],
            None,
        );
        drag.pointer = true;
        let mut added = shortcut("mine.1", "Music", &["SUPER+ALT+m"], None);
        added.state = State::Added;
        let mut apply_updates = shortcut(
            "shell.apply-updates",
            "Apply updates",
            &["SUPER+SHIFT+r"],
            None,
        );
        apply_updates.kept = true;
        Registry {
            shortcuts: vec![
                shortcut("window.close", "Close window", &["SUPER+w"], None),
                apply_updates,
                shortcut(
                    "workspace.go/1",
                    "Go to workspace 1",
                    &["SUPER+code:10"],
                    Some("workspace.go"),
                ),
                drag,
                added,
            ],
            others: Vec::new(),
        }
    }

    fn edit(edit: Edit, mine: &mut Mine) -> Result<Option<String>, CmdError> {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        edited(edit, mine, &registry, &rules)
    }

    fn set_keys(id: &str, keys: &[&str]) -> Edit {
        Edit::Set {
            id: id.into(),
            change: Change::Keys(keys.iter().map(|key| (*key).to_string()).collect()),
        }
    }

    fn refusal(edit_asked: Edit) -> String {
        edit(edit_asked, &mut Mine::default()).unwrap_err().msg
    }

    #[test]
    fn a_free_combo_is_written_in_the_keymaps_spelling() {
        let mut mine = Mine::default();
        edit(set_keys("window.close", &["SUPER+Q"]), &mut mine).unwrap();
        assert_eq!(mine.keys["window.close"], vec!["SUPER+q".to_string()]);
        edit(set_keys("window.close", &[]), &mut mine).unwrap();
        assert!(mine.keys["window.close"].is_empty());
    }

    #[test]
    fn a_taken_combo_is_refused_with_the_sentence() {
        assert_eq!(
            refusal(set_keys("window.close", &["SUPER+SHIFT+r"])),
            "Super+Shift+R is kept for Apply updates."
        );
        assert_eq!(
            refusal(set_keys("window.close", &["CTRL+q"])),
            "Add Super, or two of Ctrl, Alt and Shift, to this key."
        );
    }

    #[test]
    fn only_editable_ids_are_changed_and_only_in_their_own_way() {
        for id in [
            "shell.apply-updates",
            "window.drag-move",
            "workspace.go/1",
            "no.such",
            "mine.1",
        ] {
            let mut mine = Mine::default();
            assert!(edit(set_keys(id, &["SUPER+q"]), &mut mine).is_err(), "{id}");
            assert_eq!(mine, Mine::default(), "{id}");
        }
        assert!(edit(set_keys("workspace.go", &["SUPER+q"]), &mut Mine::default()).is_err());
        let modifiers = Edit::Set {
            id: "window.close".into(),
            change: Change::Modifiers("CTRL".parse().unwrap()),
        };
        assert!(edit(modifiers, &mut Mine::default()).is_err());
    }

    #[test]
    fn a_family_takes_new_modifiers() {
        let mut mine = Mine::default();
        let held = "CTRL+ALT".parse().unwrap();
        edit(
            Edit::Set {
                id: "workspace.go".into(),
                change: Change::Modifiers(held),
            },
            &mut mine,
        )
        .unwrap();
        assert_eq!(mine.modifiers["workspace.go"], "CTRL+ALT");
    }

    #[test]
    fn an_added_shortcut_gets_an_id_and_can_be_replaced_and_removed() {
        let mut mine = Mine::default();
        let wanted = |name: &str| Wanted {
            name: name.into(),
            run: Run::App("spotify".into()),
            keys: vec!["SUPER+ALT+n".into()],
        };
        let id = edit(
            Edit::Add {
                id: None,
                wanted: wanted("Music"),
            },
            &mut mine,
        )
        .unwrap();
        assert_eq!(id.as_deref(), Some("mine.1"));
        edit(
            Edit::Add {
                id: Some("mine.1".into()),
                wanted: wanted("Songs"),
            },
            &mut mine,
        )
        .unwrap();
        assert_eq!(mine.added("mine.1").unwrap().name, "Songs");
        edit(
            Edit::Remove {
                id: "mine.1".into(),
            },
            &mut mine,
        )
        .unwrap();
        assert!(mine.added.is_empty());
        assert!(
            edit(
                Edit::Remove {
                    id: "mine.1".into()
                },
                &mut mine
            )
            .is_err()
        );
    }

    #[test]
    fn stored_combos_are_respelled_by_key_and_kept_once() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        let mut mine = Mine::default();
        mine.set_keys(
            "window.close",
            vec![
                "SUPER+ALT+1".into(),
                "SUPER+ALT+code:10".into(),
                "SUPER+Q".into(),
            ],
        );
        mine.add("Music".into(), vec!["SUPER+1".into()], Run::App("a".into()));
        respell(&mut mine, &rules);
        assert_eq!(
            mine.keys["window.close"],
            vec!["SUPER+ALT+code:10".to_string(), "SUPER+q".to_string()]
        );
        assert_eq!(mine.added[0].keys, vec!["SUPER+code:10".to_string()]);
    }

    #[test]
    fn a_new_shortcut_is_named_and_judged_without_an_owner() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        let chord = Chord {
            modifiers: "SUPER".parse().unwrap(),
            keycode: W,
        };
        let new = named(&registry, &rules, None, chord).unwrap();
        assert_eq!(new["refused"], "used");
        assert_eq!(new["by"], "Close window");
        let own = named(&registry, &rules, Some("window.close"), chord).unwrap();
        assert_eq!(own["refused"], Value::Null);
        assert_eq!(own["keys"], "SUPER+w");
        assert_eq!(own["caps"], json!(["Super", "W"]));
        let free = named(
            &registry,
            &rules,
            None,
            Chord {
                keycode: Q,
                ..chord
            },
        )
        .unwrap();
        assert_eq!(free["keys"], "SUPER+q");
    }
