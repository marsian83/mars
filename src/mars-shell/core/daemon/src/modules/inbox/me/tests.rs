use super::*;

#[test]
fn today_and_this_week_end_at_midnight() {
    let tz = TimeZone::get("Europe/Berlin").unwrap();
    let wednesday_noon = 1_763_550_000;
    let pills = clear_after(wednesday_noon, &tz);
    let seconds: Vec<i64> = pills
        .iter()
        .map(|p| p["seconds"].as_i64().unwrap())
        .collect();
    let to_midnight = midnight_after(wednesday_noon, 1, &tz) - wednesday_noon;
    assert_eq!(seconds[..4], [0, 1800, 3600, 14_400]);
    assert_eq!(seconds[4], to_midnight);
    assert_eq!(seconds[5], to_midnight + 4 * 86_400);
    assert_eq!(
        (&pills[5]["name"], &pills[5]["ends"]),
        (&json!("This week"), &json!("week"))
    );
}

#[test]
fn your_own_status_says_when_it_ends() {
    let tz = TimeZone::get("Asia/Kolkata").unwrap();
    let now = 1_763_470_800;
    let me = json!({"presence": "active", "paused_until": now + 600, "emoji": ":shipit:",
                        "emoji_file": "/c/s.png", "text": "Shipping", "until": now + 3600});
    let fields = me_fields(me.as_object().unwrap(), now, &tz);
    assert_eq!(fields["mark"], "active-paused");
    let at = |t| look::fmt(t, &tz, "%H:%M");
    assert_eq!(fields["until_line"], format!("until {}", at(now + 3600)));
    assert_eq!(
        fields["paused_line"],
        format!("Paused until {}", at(now + 600))
    );
    let later = me_fields(me.as_object().unwrap(), now + 700, &tz);
    assert_eq!(
        (&later["mark"], &later["paused_line"]),
        (&json!("active"), &json!(""))
    );
}
