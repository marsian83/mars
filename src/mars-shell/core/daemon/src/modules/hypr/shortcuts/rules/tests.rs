    use super::*;
    use crate::modules::hypr::bindings::State;
    use crate::modules::hypr::key_combo::Modifier::{Alt, Ctrl, Shift, Super};
    use crate::modules::hypr::shortcuts::LayoutNames;

    const ESCAPE: u32 = 9;
    const DIGIT_ROW: RangeInclusive<u32> = 10..=19;
    const ONE: u32 = 10;
    const W: u32 = 25;
    const R: u32 = 27;
    const T: u32 = 28;
    const A: u32 = 38;
    const F: u32 = 41;
    const L: u32 = 46;
    const C: u32 = 54;
    const SLASH: u32 = 61;
    const SPACE: u32 = 65;
    const F1: u32 = 67;
    const F5: u32 = 71;
    const PRINT: u32 = 107;
    const COPILOT: u32 = 201;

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

    fn workspace_family(family: &str, description: &str, held: &str) -> Vec<Shortcut> {
        DIGIT_ROW
            .map(|keycode| {
                shortcut(
                    &format!("{family}/{keycode}"),
                    description,
                    &[format!("{held}+code:{keycode}").as_str()],
                    Some(family),
                )
            })
            .collect()
    }

    fn registry() -> Registry {
        let mut apply_updates = shortcut(
            "shell.apply-updates",
            "Apply updates",
            &["SUPER+SHIFT+r"],
            None,
        );
        apply_updates.kept = true;
        let mut shortcuts = vec![
            shortcut("window.close", "Close window", &["SUPER+w"], None),
            shortcut("shell.keys", "Keyboard shortcuts", &["SUPER+slash"], None),
            apply_updates,
        ];
        shortcuts.extend(workspace_family("workspace.go", "Go to workspace", "SUPER"));
        shortcuts.extend(workspace_family(
            "workspace.move",
            "Move window to workspace",
            "SUPER+SHIFT",
        ));
        Registry {
            shortcuts,
            others: vec![("SUPER+ALT+l".into(), "Lock".into())],
        }
    }

    fn chord(held: &[Modifier], keycode: u32) -> Chord {
        Chord {
            modifiers: Modifiers::of(held),
            keycode,
        }
    }

    fn verdict(held: &[Modifier], keycode: u32) -> Verdict {
        let (registry, keymap) = (registry(), us());
        Rules::new(&registry, &keymap, &["ALT+space"], None)
            .verdict(chord(held, keycode), "window.close")
    }

    #[test]
    fn a_typing_key_needs_super_or_two_of_ctrl_alt_and_shift() {
        let refused: [(&[Modifier], u32); 4] = [(&[Ctrl], C), (&[Alt], F), (&[Shift], A), (&[], A)];
        for (held, keycode) in refused {
            assert_eq!(verdict(held, keycode), Verdict::NeedsModifier);
        }
        assert_eq!(
            Verdict::NeedsModifier.sentence().as_deref(),
            Some("Add Super, or two of Ctrl, Alt and Shift, to this key.")
        );
    }

    #[test]
    fn two_modifiers_or_a_key_that_stands_alone_is_enough() {
        assert_eq!(verdict(&[Ctrl, Alt], T), Verdict::Free);
        assert_eq!(verdict(&[Shift], F5), Verdict::Free);
        assert_eq!(verdict(&[], PRINT), Verdict::Free);
    }

    #[test]
    fn a_recorded_keycode_clashes_with_a_default_spelled_by_symbol() {
        let used = verdict(&[Super], SLASH);
        assert_eq!(
            used,
            Verdict::Used {
                keys: "SUPER+slash".into(),
                by: "Keyboard shortcuts".into()
            }
        );
        assert_eq!(
            used.sentence().as_deref(),
            Some("Super+/ is used by Keyboard shortcuts.")
        );
    }

    #[test]
    fn a_live_bind_without_an_id_clashes_by_its_name() {
        assert_eq!(verdict(&[Super, Alt], L).by(), Some("Lock"));
    }

    #[test]
    fn a_combo_the_shortcut_holds_is_not_a_clash() {
        assert_eq!(verdict(&[Super], W), Verdict::Free);
    }

    #[test]
    fn kept_combos_name_what_keeps_them() {
        let apply = verdict(&[Super, Shift], R);
        assert_eq!(
            apply.sentence().as_deref(),
            Some("Super+Shift+R is kept for Apply updates.")
        );
        assert_eq!(verdict(&[Ctrl, Alt], F1).by(), Some(SWITCH_TO_CONSOLE));
        assert_eq!(verdict(&[Alt], SPACE).by(), Some(SWITCH_LAYOUT));
        assert_eq!(verdict(&[Alt], SPACE).refusal(), Some("kept"));
    }

    #[test]
    fn the_copilot_key_is_kept_for_dictation_only_while_its_binds_name_it() {
        const OTHER_TRIGGER: u32 = 202;
        let keymap = us();
        let unbound = registry();
        let mut bound = registry();
        let mut hold = shortcut(DICTATION_HOLD, "Dictate", &["CTRL+SHIFT+code:202"], None);
        hold.kept = true;
        bound.shortcuts.push(hold);
        let holding = Rules::new(&bound, &keymap, &[], Some("CTRL+SHIFT+Escape"));
        let tapped = Rules::new(&bound, &keymap, &[], None);
        let off = Rules::new(&unbound, &keymap, &[], Some("CTRL+SHIFT+Escape"));
        let judged = |rules: &Rules<'_>, held: &[Modifier], keycode| {
            rules.verdict(chord(held, keycode), "window.close")
        };
        assert_eq!(
            judged(&holding, &[Super, Alt, Shift], OTHER_TRIGGER).by(),
            Some(DICTATION)
        );
        assert_eq!(
            judged(&holding, &[Ctrl, Shift], ESCAPE).by(),
            Some(DICTATION)
        );
        assert_eq!(judged(&holding, &[], ESCAPE).by(), Some(DICTATION));
        assert_eq!(judged(&holding, &[Super, Shift], ESCAPE), Verdict::Free);
        assert_eq!(
            judged(&holding, &[Super, Alt, Shift], COPILOT),
            Verdict::Free
        );
        assert_eq!(judged(&tapped, &[Ctrl, Shift], ESCAPE), Verdict::Free);
        assert_eq!(judged(&tapped, &[], ESCAPE).by(), Some(DICTATION));
        assert_eq!(judged(&off, &[Ctrl, Shift], ESCAPE), Verdict::Free);
        assert_eq!(
            judged(&off, &[Super, Alt, Shift], OTHER_TRIGGER),
            Verdict::Free
        );
    }

    #[test]
    fn a_family_is_checked_member_by_member() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        assert_eq!(
            rules.family_verdict(Modifiers::of(&[Super, Shift]), "workspace.go"),
            Verdict::Used {
                keys: "SUPER+SHIFT+code:10".into(),
                by: "Move window to workspace".into()
            }
        );
        assert_eq!(
            rules.family_verdict(Modifiers::of(&[Ctrl, Alt]), "workspace.go"),
            Verdict::Free
        );
        assert_eq!(
            rules.family_verdict(Modifiers::of(&[Super]), "workspace.go"),
            Verdict::Free
        );
        assert_eq!(
            rules.family_verdict(Modifiers::of(&[Shift]), "workspace.go"),
            Verdict::NeedsModifier
        );
    }

    #[test]
    fn a_key_a_default_uses_keeps_that_spelling() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        assert_eq!(
            rules.spelling(chord(&[Super, Shift], SLASH)),
            "SUPER+SHIFT+slash"
        );
        assert_eq!(rules.spelling(chord(&[Ctrl, Alt], ONE)), "CTRL+ALT+code:10");
        assert_eq!(rules.spelling(chord(&[Super], A)), "SUPER+a");
        assert_eq!(rules.spelling(chord(&[], PRINT)), "print");
    }

    #[test]
    fn a_stored_combo_is_respelled_the_way_its_key_is_named_now() {
        let (registry, keymap) = (registry(), us());
        let rules = Rules::new(&registry, &keymap, &[], None);
        assert_eq!(rules.respelled("SUPER+ALT+1"), "SUPER+ALT+code:10");
        assert_eq!(rules.respelled("SUPER+code:61"), "SUPER+slash");
        assert_eq!(rules.respelled("SUPER+mouse:272"), "SUPER+mouse:272");
    }

    #[test]
    fn only_shortcuts_marked_kept_keep_their_combos() {
        let (mut registry, keymap) = (registry(), us());
        for shortcut in &mut registry.shortcuts {
            shortcut.kept = false;
        }
        let rules = Rules::new(&registry, &keymap, &[], None);
        assert_eq!(
            rules.verdict(chord(&[Super, Shift], R), "window.close"),
            Verdict::Used {
                keys: "SUPER+SHIFT+r".into(),
                by: "Apply updates".into()
            }
        );
    }
