use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mars-inbox-slack-{name}-{}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}
fn made_up_profile(root: &Path, compressed: bool) -> PathBuf {
    let profile = root.join("Profiles/abc.Default (release)");
    fs::create_dir_all(profile.join("storage/default/https+++app.slack.com/ls")).unwrap();
    fs::write(
            root.join("profiles.ini"),
            "[Profile1]\nName=Other\nIsRelative=1\nPath=Profiles/zzz.other\n\n\
             [Profile0]\nName=Default (release)\nIsRelative=1\nPath=Profiles/abc.Default (release)\nDefault=1\n\n\
             [Install6ED35B3CA1B3DD9C]\nDefault=Profiles/abc.Default (release)\nLocked=1\n\n[General]\nVersion=2\n",
        )
        .unwrap();
    let cookies = Connection::open(profile.join("cookies.sqlite")).unwrap();
    cookies.pragma_update(None, "journal_mode", "WAL").unwrap();
    cookies
            .execute_batch(
                "CREATE TABLE moz_cookies (id INTEGER PRIMARY KEY, originAttributes TEXT NOT NULL DEFAULT '', name TEXT,
                    value TEXT, host TEXT, path TEXT, lastAccessed INTEGER);
                 INSERT INTO moz_cookies (originAttributes, name, value, host, path, lastAccessed) VALUES
                    ('', 'd', 'xoxd-abc%2Bdef%2F%3D', '.slack.com', '/', 20),
                    ('^userContextId=2', 'd', 'xoxd-container', '.slack.com', '/', 30),
                    ('', 'd', 'other-site', '.example.com', '/', 40),
                    ('', 'd-s', '1700000000', '.slack.com', '/', 50);",
            )
            .unwrap();
    std::mem::forget(cookies);
    let config = serde_json::json!({
        "teams": {
            "T0AAA": {"id": "T0AAA", "name": "Made Up", "url": "https://madeup.slack.com/", "domain": "madeup",
                      "token": "xoxc-1-2-3-abc", "user_id": "U0ME", "icon": {"image_44": "https://a/44.png", "image_88": "https://a/88.png"}},
            "E0ORG": {"id": "E0ORG", "name": "An Org", "url": "https://org.enterprise.slack.com/", "token": "xoxc-org"},
            "T0BBB": {"id": "T0BBB", "name": "Another", "url": "https://another.slack.com/", "token": "", "icon": "https://b/i.png"}
        }
    });
    let text = config.to_string();
    let (compression, value) = if compressed {
        (1, literal_snappy(text.as_bytes()))
    } else {
        (0, text.into_bytes())
    };
    let storage =
        Connection::open(profile.join("storage/default/https+++app.slack.com/ls/data.sqlite"))
            .unwrap();
    storage
            .execute_batch(
                "CREATE TABLE data (key TEXT PRIMARY KEY, utf16_length INTEGER, conversion_type INTEGER,
                    compression_type INTEGER, last_access_time INTEGER, value BLOB);",
            )
            .unwrap();
    storage
            .execute(
                "INSERT INTO data (key, utf16_length, conversion_type, compression_type, last_access_time, value)
                 VALUES ('localConfig_v2', 0, 1, ?1, 0, ?2)",
                rusqlite::params![compression, value],
            )
            .unwrap();
    profile
}
fn literal_snappy(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut n = bytes.len();
    loop {
        let low = u8::try_from(n & 0x7f).unwrap();
        n >>= 7;
        if n == 0 {
            out.push(low);
            break;
        }
        out.push(low | 0x80);
    }
    for chunk in bytes.chunks(60) {
        out.push(u8::try_from(chunk.len() - 1).unwrap() << 2);
        out.extend_from_slice(chunk);
    }
    out
}

#[test]
fn the_session_zen_holds_is_read_from_copies() {
    for compressed in [true, false] {
        let root = scratch(&format!("zen-{compressed}"));
        let profile = made_up_profile(&root, compressed);
        assert_eq!(zen_profile(&root).unwrap(), profile);
        let (d, teams) = read_zen(&profile, &root.join("copies")).unwrap();
        assert_eq!(d, "xoxd-abc%2Bdef%2F%3D");
        assert_eq!(
            teams.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["T0BBB", "T0AAA"]
        );
        let made_up = &teams[1];
        assert_eq!(
            (made_up.host(), made_up.domain.as_str()),
            ("madeup.slack.com".to_string(), "madeup")
        );
        assert_eq!(
            (made_up.token.as_str(), made_up.user_id.as_str()),
            ("xoxc-1-2-3-abc", "U0ME")
        );
        assert_eq!(made_up.icon, "https://a/88.png");
        assert_eq!(
            (teams[0].domain.as_str(), teams[0].icon.as_str()),
            ("another", "https://b/i.png")
        );
        assert!(fs::read_dir(root.join("copies")).unwrap().next().is_none());
        fs::write(
            profile.join("storage/default/https+++app.slack.com/ls/data.sqlite"),
            b"not a database",
        )
        .unwrap();
        assert!(read_zen(&profile, &root.join("copies")).is_err());
        assert!(fs::read_dir(root.join("copies")).unwrap().next().is_none());
        fs::remove_dir_all(&root).ok();
    }
}

#[test]
fn profiles_ini_without_an_install_section() {
    let ini =
        "[Profile0]\nName=a\nPath=Profiles/a\n\n[Profile1]\nName=b\nPath=Profiles/b\nDefault=1\n";
    assert_eq!(default_profile(ini).as_deref(), Some("Profiles/b"));
    assert_eq!(
        default_profile("[Profile0]\nPath=only\n").as_deref(),
        Some("only")
    );
    assert_eq!(default_profile("[General]\nVersion=2\n"), None);
}

#[test]
fn a_token_in_the_workspaces_page() {
    let page =
        r#"<script>var boot_data = {"api_token":"xoxc-1234-5678-9012-abcdef","other":1};</script>"#;
    assert_eq!(
        token_in_page(page).as_deref(),
        Some("xoxc-1234-5678-9012-abcdef")
    );
    assert_eq!(token_in_page(r#"<a href="/signin">Sign in</a>"#), None);
    assert_eq!(token_in_page(r#""api_token":"xoxc-<script>""#), None);
}

#[test]
fn the_session_file_is_yours_alone() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = scratch("session");
    let team = Team {
        id: "T1".into(),
        name: "W".into(),
        url: "https://w.slack.com/".into(),
        domain: "w".into(),
        token: "xoxc-1".into(),
        ..Team::default()
    };
    let session = Session::of(&team, "xoxd-1");
    session.save(&dir).unwrap();
    assert_eq!(Session::load(&dir), Some(session.clone()));
    assert_eq!(
        fs::metadata(dir.join(FILE)).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(session.host(), "w.slack.com");
    Session::forget(&dir).unwrap();
    assert_eq!(Session::load(&dir), None);
    Session::forget(&dir).unwrap();
    fs::remove_dir_all(&dir).ok();
}
