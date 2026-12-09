use super::*;

#[test]
fn alpha_reads_as_python_three_significant_digits() {
    let glow = Colour::from_hex("#40FFA9AE").unwrap();
    assert_eq!(
        glow.formatted(Some("css")).unwrap(),
        "rgba(64, 255, 169, 0.682)"
    );
    assert_eq!(
        Colour::from_hex("#00000080")
            .unwrap()
            .formatted(Some("alpha"))
            .unwrap(),
        "0.502"
    );
    assert_eq!(
        Colour::from_hex("#00000001")
            .unwrap()
            .formatted(Some("alpha"))
            .unwrap(),
        "0.00392"
    );
    assert_eq!(
        Colour::from_hex("#0000001A")
            .unwrap()
            .formatted(Some("alpha"))
            .unwrap(),
        "0.102"
    );
    assert_eq!(
        Colour::from_hex("#2e3440")
            .unwrap()
            .formatted(Some("css"))
            .unwrap(),
        "#2E3440"
    );
    assert_eq!(three_significant(0.1), "0.1");
}

#[test]
fn names_resolve_through_references_and_unknown_ones_fail() {
    let raw: BTreeMap<String, String> = [("bg", "#2E3440"), ("background", "bg"), ("loop", "loop")]
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .into();
    assert_eq!(
        rendered("x {{ background.strip }} y", &Palette::of(&raw)).unwrap(),
        "x 2E3440 y"
    );
    assert_eq!(
        rendered("{{loop}}", &Palette::of(&raw)).unwrap_err(),
        "{{loop}}"
    );
    let raw: BTreeMap<String, String> = [
        ("accent", "#88C0D0"),
        ("glow", "accent/ae"),
        ("faint", "glow/40"),
        ("bad", "accent/4"),
    ]
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .into();
    assert_eq!(
        rendered("{{glow.rgba}}", &Palette::of(&raw)).unwrap(),
        "88C0D0AE"
    );
    assert_eq!(
        rendered("{{faint.rgba}}", &Palette::of(&raw)).unwrap(),
        "88C0D040"
    );
    assert_eq!(
        rendered("{{bad}}", &Palette::of(&raw)).unwrap_err(),
        "{{bad}}"
    );
    assert_eq!(
        rendered("{{wallpaper}}", &Palette::of(&raw)).unwrap_err(),
        "{{wallpaper}}"
    );
}

#[test]
fn in_between_shades_mix_as_mars_theme_does() {
    let raw: BTreeMap<String, String> = [
        ("bg", "#2E3440"),
        ("fg", "#D8DEE9"),
        ("comment", "#7184AA"),
        ("overlay", "#4C566A"),
    ]
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .into();
    let palette = Palette::of(&raw);
    let shade = |template: &str| rendered(template, &palette).unwrap();
    assert_eq!(shade("{{fg_2}}"), "#BEC8D9");
    assert_eq!(shade("{{fg_4}}"), "#8B9ABA");
    assert_eq!(shade("{{faint}}"), "#627290");
    assert_eq!(shade("{{bg_deep}}"), "#282E38");
    assert_eq!(channel_mixed(1, 0.5, 2), 2);
    assert_eq!(channel_mixed(3, 0.5, 2), 2);
}
