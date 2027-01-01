use mars_store_catalog::Categories;
use mars_store_catalog::Category;
use mars_store_catalog::is_generic_homepage;
use mars_store_catalog::is_subcategory;
use mars_store_catalog::normalized_homepage;
use mars_store_catalog::package_matches_app;
use mars_store_catalog::plain_licence;
use mars_store_catalog::sentence_case;
use mars_store_catalog::short_homepage;
use mars_store_catalog::stripped_name;

#[test]
fn freedesktop_ids_read_as_sentences() {
    let cases = [
        ("RasterGraphics", "Raster graphics"),
        ("WebBrowser", "Web browser"),
        ("Photography", "Photography"),
        ("3DGraphics", "3D graphics"),
        ("TV", "TV"),
        ("IRCClient", "IRC client"),
        ("P2P", "P2P"),
        ("MP3Player", "MP3 player"),
        ("raster-graphics", "Raster graphics"),
        ("raster_graphics", "Raster graphics"),
        ("rasterGraphics", "Raster graphics"),
        ("GUIDesigner", "GUI designer"),
    ];
    for (id, sentence) in cases {
        assert_eq!(sentence_case(id), sentence, "{id}");
    }
}

#[test]
fn licences_read_as_plain_words() {
    let cases = [
        ("GPL-3.0-or-later", "GPL 3.0 or later"),
        ("GPL-3.0+", "GPL 3.0 or later"),
        ("GPL-2.0-only", "GPL 2.0"),
        ("LicenseRef-proprietary", "Proprietary"),
        ("MIT", "MIT"),
        ("Apache-2.0", "Apache 2.0"),
        ("MIT OR Apache-2.0", "MIT or Apache 2.0"),
        ("(LGPL-2.1-or-later AND MIT)", "(LGPL 2.1 or later and MIT)"),
        ("BSD-3-Clause", "BSD-3-Clause"),
        ("CC-BY-SA-4.0", "CC-BY-SA 4.0"),
    ];
    for (spdx, plain) in cases {
        assert_eq!(plain_licence(spdx), plain, "{spdx}");
    }
}

#[test]
fn freedesktop_ids_map_to_their_category() {
    assert_eq!(
        Category::of_freedesktop("Photography"),
        Some(Category::Graphics)
    );
    assert_eq!(Category::of_freedesktop("Chat"), Some(Category::Internet));
    assert_eq!(
        Category::of_freedesktop("System"),
        Some(Category::Utilities)
    );
    assert_eq!(Category::of_freedesktop("RasterGraphics"), None);
    assert_eq!(
        Category::first_listed(&["GTK", "Science", "Game"]),
        Some(Category::Education)
    );
}

#[test]
fn an_app_belongs_to_every_category_it_names() {
    let categories = Categories::of(&["AudioVideo", "Network", "Player"]);
    assert!(categories.contains(Category::AudioVideo));
    assert!(categories.contains(Category::Internet));
    assert!(!categories.contains(Category::Graphics));
}

#[test]
fn only_finer_ids_are_subcategories() {
    assert!(is_subcategory("RasterGraphics"));
    assert!(is_subcategory("Photography"));
    assert!(!is_subcategory("Graphics"));
    assert!(!is_subcategory("GTK"));
    assert!(!is_subcategory("X-GNOME-Utilities"));
}

#[test]
fn category_ids_round_trip() {
    for category in Category::ALL {
        assert_eq!(Category::from_id(category.id()), Some(category));
    }
}

#[test]
fn homepages_compare_after_normalizing() {
    let cases = [
        ("https://www.GIMP.org/", "gimp.org"),
        ("http://example.org/app/index.html", "example.org/app"),
        ("https://example.org/app/?ref=aur#top", "example.org/app"),
        (
            "https://github.com/localsend/localsend.git",
            "github.com/localsend/localsend",
        ),
        (
            "https://github.com/owner/project/tree/main/app",
            "github.com/owner/project",
        ),
        ("git+https://example.org/", "git+https://example.org"),
    ];
    for (url, normalized) in cases {
        assert_eq!(normalized_homepage(url), normalized, "{url}");
    }
}

#[test]
fn a_short_homepage_keeps_its_case_and_leaves_out_what_a_reader_skips() {
    let cases = [
        (
            "https://www.example.org/en-GB/?from=Store",
            "example.org/en-GB",
        ),
        (
            "HTTP://example.org/Projects/MyApp#top",
            "example.org/Projects/MyApp",
        ),
        ("example.org/", "example.org"),
    ];
    for (url, short) in cases {
        assert_eq!(short_homepage(url), short, "{url}");
    }
}

#[test]
fn forge_owners_and_project_pages_are_generic() {
    for generic in [
        "",
        "github.com",
        "github.com/kde",
        "someone.github.io",
        "sourceforge.net/x",
    ] {
        assert!(is_generic_homepage(generic), "{generic}");
    }
    for specific in [
        "github.com/kde/kate",
        "gimp.org",
        "someone.github.io/app/docs",
    ] {
        assert!(!is_generic_homepage(specific), "{specific}");
    }
}

#[test]
fn variant_suffixes_strip_up_to_three_deep() {
    assert_eq!(stripped_name("LocalSend-bin"), "localsend");
    assert_eq!(stripped_name("foo-git-wayland-bin"), "foo");
    assert_eq!(stripped_name("foo_beta"), "foo");
    assert_eq!(stripped_name("cabin"), "cabin");
}

#[test]
fn package_matches_app_by_name_or_last_id_segment() {
    assert!(package_matches_app(
        "localsend-bin",
        "org.localsend.localsend_app",
        "LocalSend"
    ));
    assert!(package_matches_app(
        "obs-studio-git",
        "com.obsproject.Studio",
        "OBS Studio"
    ));
    assert!(package_matches_app("kate", "org.kde.kate.desktop", "Kate"));
    assert!(!package_matches_app(
        "gimp-plugin-gmic",
        "org.gimp.GIMP",
        "GNU Image Manipulation Program"
    ));
}
