use super::*;

const FEED: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0"><channel><title>Arch Linux: Recent news updates</title>
<link>https://archlinux.org/news/</link>
<item><title>Mkinitcpio &gt;=42 requires manual intervention for TPM2 unlocking</title>
<link>https://archlinux.org/news/mkinitcpio-42/</link>
<description>&lt;p&gt;Run &lt;code&gt;systemd-pcrlock-make-policy.service&lt;/code&gt; first.&lt;/p&gt;</description>
<pubDate>Tue, 22 Sep 2026 09:09:27 +0000</pubDate></item>
<item><title>NVIDIA 590 driver drops Pascal support</title>
<link>https://archlinux.org/news/nvidia-590/</link>
<description>&lt;p&gt;Replace &lt;code&gt;nvidia&lt;/code&gt; with &lt;a href="https://archlinux.org/packages/extra/x86_64/nvidia-open/"&gt;open&lt;/a&gt;.&lt;/p&gt;</description>
<pubDate>Mon, 03 Aug 2026 10:00:00 +0000</pubDate></item>
<item><title>Breaking changes for all users of `varnish`, which is renamed</title>
<link>https://archlinux.org/news/varnish/</link>
<description>&lt;p&gt;Users need manual intervention.&lt;/p&gt;</description>
<pubDate>Wed, 21 Oct 2026 13:52:37 +0000</pubDate></item>
</channel></rss>"#;

fn items() -> Vec<NewsItem> {
    parsed_feed(FEED.as_bytes()).unwrap()
}

fn ids(notes: &[Value]) -> Vec<&str> {
    notes
        .iter()
        .map(|note| note["id"].as_str().unwrap())
        .collect()
}

fn item(title: &str, description: &str) -> NewsItem {
    OpenItem {
        title: title.to_string(),
        link: "https://archlinux.org/news/one/".to_string(),
        description: description.to_string(),
        date: "Wed, 21 Oct 2026 13:52:37 +0000".to_string(),
    }
    .finished()
    .unwrap()
}

#[test]
fn items_tell_the_packages_they_are_about_from_the_ones_they_mention() {
    let items = items();
    assert_eq!(items.len(), 3);
    assert!(items[0].manual);
    assert!(items[0].about.contains("mkinitcpio"));
    assert!(
        items[0]
            .mentioned
            .contains("systemd-pcrlock-make-policy.service")
    );
    assert!(!items[1].manual);
    assert!(items[1].mentioned.contains("nvidia"));
    assert!(items[1].about.contains("nvidia"), "a version follows it");
    assert!(items[1].about.contains("nvidia-open"), "linked");
    assert!(items[2].manual);
    assert_eq!(items[2].about, HashSet::from(["varnish".to_string()]));
}

#[test]
fn a_word_of_the_title_that_is_also_a_package_shows_the_note_but_blocks_nothing() {
    let notes_with = |item: &NewsItem, package: &str| {
        relevant_notes(
            std::slice::from_ref(item),
            None,
            |name| name == package,
            &HashSet::new(),
        )
    };
    let varnish = &items()[2];
    assert_eq!(notes_with(varnish, "which")[0]["blocking"], false);
    assert_eq!(notes_with(varnish, "varnish")[0]["blocking"], true);

    let additions = item(
        "virtualbox-ext-vnc requires manual intervention",
        "<p>Run <code>pacman</code> again.</p>",
    );
    assert_eq!(notes_with(&additions, "pacman")[0]["blocking"], false);
    assert_eq!(
        notes_with(&additions, "virtualbox-ext-vnc")[0]["blocking"],
        true
    );

    let newer = item("kea ≥ 3.0.3 requires manual intervention", "");
    assert_eq!(notes_with(&newer, "kea")[0]["blocking"], true);

    let group = item("base-devel needs manual intervention", "");
    assert_eq!(notes_with(&group, "base-devel")[0]["blocking"], true);
}

#[test]
fn only_news_since_the_last_upgrade_naming_an_installed_package_shows() {
    let installed = ["mkinitcpio", "nvidia-open"];
    let since = "2026-09-01T00:00:00Z".parse().ok();
    let notes = relevant_notes(
        &items(),
        since,
        |name| installed.contains(&name),
        &HashSet::new(),
    );
    assert_eq!(ids(&notes), ["https://archlinux.org/news/mkinitcpio-42/"]);
    let all = relevant_notes(
        &items(),
        None,
        |name| installed.contains(&name),
        &HashSet::new(),
    );
    assert_eq!(all.len(), 2);
}

#[test]
fn unread_manual_intervention_blocks_and_reading_it_unblocks() {
    let installed = |name: &str| name == "varnish" || name == "nvidia";
    let unread = relevant_notes(&items(), None, installed, &HashSet::new());
    let blocking: Vec<bool> = unread
        .iter()
        .map(|note| note["blocking"].as_bool().unwrap())
        .collect();
    assert_eq!(blocking, [false, true]);
    let read = HashSet::from(["https://archlinux.org/news/varnish/".to_string()]);
    let opened = relevant_notes(&items(), None, installed, &read);
    assert!(opened.iter().all(|note| note["blocking"] == false));
    assert_eq!(opened.len(), 2);
}
