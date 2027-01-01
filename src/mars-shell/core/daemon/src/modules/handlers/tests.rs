use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::commands::Read;
use super::defaults_watch::{Changes, LONGEST_WAIT, QUIET, Settling};
use super::opening::{Launch, OpenRequest, launches, sorted};
use super::search_path::SearchPath;
use super::terminals;
use super::uri_opener::{AppOpening, Opened, Opening, default_opening};
use crate::modules::files::mime::MimeDb;
use crate::util::desktop::{self, AppIndex, LauncherFolders};
use crate::util::inotify::{Event, Happened};

struct World {
    root: PathBuf,
    search: SearchPath,
}

impl World {
    fn new(name: &str) -> World {
        let root = env::temp_dir().join(format!("mars-handlers-{}-{name}", process::id()));
        if root.exists() {
            fs::remove_dir_all(&root).unwrap();
        }
        let search = SearchPath {
            config_home: root.join("config"),
            config_dirs: vec![root.join("etc")],
            data_dirs: vec![root.join("home-data"), root.join("usr")],
            desktops: vec!["Hyprland".into()],
        };
        for dir in [&search.config_home, &search.config_dirs[0]] {
            fs::create_dir_all(dir).unwrap();
        }
        for dir in &search.data_dirs {
            fs::create_dir_all(dir.join("applications")).unwrap();
        }
        World { root, search }
    }

    fn app(&self, id: &str, extra: &str) {
        self.app_running(id, "true %U", extra);
    }

    fn app_running(&self, id: &str, exec: &str, extra: &str) {
        let text = format!("[Desktop Entry]\nType=Application\nName={id}\nExec={exec}\n{extra}\n");
        let path = self.search.data_dirs[1].join("applications").join(id);
        fs::write(path, text).unwrap();
    }

    fn config_list(&self, name: &str) -> PathBuf {
        self.search.config_home.join(name)
    }

    fn read(&self) -> Read {
        let apps = AppIndex::read(
            &self.search.data_dirs,
            &["C".to_string()],
            &desktop::path_dirs(),
        );
        let types = MimeDb::from_folders(vec![PathBuf::from("/usr/share/mime")]);
        Read::now(self.search.clone(), Arc::new(apps), Arc::new(types)).unwrap()
    }

    fn file(&self, name: &str) -> String {
        let path = self.root.join(name);
        fs::write(&path, "x").unwrap();
        path.to_string_lossy().into_owned()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn write(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
}

fn ids(apps: &Value) -> Vec<String> {
    apps.as_array()
        .unwrap()
        .iter()
        .map(|app| app["id"].as_str().unwrap().to_string())
        .collect()
}

fn default_id(read: &Read, mime: &str) -> Option<String> {
    read.choices(mime).default
}

fn request(args: &Value) -> OpenRequest {
    OpenRequest::parse(args).unwrap()
}

#[test]
fn a_desktop_specific_list_beats_the_generic_one_and_config_beats_data() {
    let world = World::new("order");
    for id in ["a.desktop", "b.desktop", "c.desktop"] {
        world.app(id, "MimeType=text/plain;");
    }
    let data_list = world.search.data_dirs[0].join("applications/mimeapps.list");
    write(&data_list, "[Default Applications]\ntext/plain=c.desktop\n");
    assert_eq!(
        default_id(&world.read(), "text/plain").as_deref(),
        Some("c.desktop")
    );
    write(
        &world.config_list("mimeapps.list"),
        "[Default Applications]\ntext/plain=a.desktop\n",
    );
    assert_eq!(
        default_id(&world.read(), "text/plain").as_deref(),
        Some("a.desktop")
    );
    write(
        &world.config_list("hyprland-mimeapps.list"),
        "[Default Applications]\ntext/plain=b.desktop\n",
    );
    assert_eq!(
        default_id(&world.read(), "text/plain").as_deref(),
        Some("b.desktop")
    );
}

#[test]
fn an_uninstalled_default_falls_through_to_the_next() {
    let world = World::new("uninstalled");
    world.app("a.desktop", "MimeType=text/plain;");
    world.app("b.desktop", "MimeType=image/png;");
    write(
        &world.config_list("mimeapps.list"),
        "[Default Applications]\ntext/plain=gone.desktop;b.desktop\nimage/png=gone.desktop\n",
    );
    let read = world.read();
    assert_eq!(
        default_id(&read, "text/plain").as_deref(),
        Some("b.desktop")
    );
    assert_eq!(default_id(&read, "image/png").as_deref(), Some("b.desktop"));
}

#[test]
fn added_ids_come_first_in_order_and_removed_ones_block_only_lower_levels() {
    let world = World::new("associations");
    for id in ["a.desktop", "b.desktop", "c.desktop", "d.desktop"] {
        world.app(id, "MimeType=text/plain;");
    }
    write(
        &world.config_list("mimeapps.list"),
        "[Added Associations]\ntext/plain=c.desktop;a.desktop;\n",
    );
    write(
        &world.search.config_dirs[0].join("mimeapps.list"),
        "[Removed Associations]\ntext/plain=a.desktop;b.desktop;\n",
    );
    let listed = world.read().list("text/plain");
    assert_eq!(
        ids(&listed["recommended"]),
        ["c.desktop", "a.desktop", "d.desktop"]
    );
    assert_eq!(listed["default"]["id"], "c.desktop");
}

#[test]
fn a_subclass_offers_its_parents_apps_as_related() {
    let world = World::new("related");
    world.app("editor.desktop", "MimeType=text/plain;");
    world.app("python.desktop", "MimeType=text/x-python;");
    let listed = world.read().list("text/x-python3");
    assert_eq!(listed["mime"], "text/x-python3");
    assert_eq!(ids(&listed["recommended"]), Vec::<String>::new());
    assert_eq!(
        ids(&listed["related"]),
        ["python.desktop", "editor.desktop"]
    );
    assert_eq!(listed["default"]["id"], "python.desktop");
}

#[test]
fn hidden_apps_and_apps_that_take_no_files_are_not_offered() {
    let world = World::new("shown");
    world.app("hidden.desktop", "MimeType=text/plain;\nNoDisplay=true");
    world.app("named.desktop", "MimeType=text/plain;\nNoDisplay=true");
    world.app("elsewhere.desktop", "MimeType=text/plain;\nOnlyShowIn=KDE;");
    world.app("plain.desktop", "MimeType=text/plain;");
    write(
        &world.search.data_dirs[1].join("applications/nofiles.desktop"),
        "[Desktop Entry]\nType=Application\nName=n\nExec=true\nMimeType=text/plain;\n",
    );
    write(
        &world.config_list("mimeapps.list"),
        "[Added Associations]\ntext/plain=nofiles.desktop;named.desktop;\n",
    );
    let read = world.read();
    let listed = read.list("text/plain");
    assert_eq!(
        ids(&listed["recommended"]),
        ["named.desktop", "plain.desktop"]
    );
    assert_eq!(listed["default"]["id"], "named.desktop");
    assert_eq!(ids(&read.all()["apps"]), ["plain.desktop"]);
}

#[test]
fn runnable_files_open_as_their_text_type_or_not_at_all() {
    let world = World::new("runnable");
    world.app("editor.desktop", "MimeType=text/plain;");
    world.app(
        "runner.desktop",
        "MimeType=application/x-desktop;application/x-executable;",
    );
    let read = world.read();
    let listed = read.list("application/x-desktop");
    assert_eq!(listed["mime"], "text/plain");
    assert_eq!(listed["default"]["id"], "editor.desktop");
    let listed = read.list("application/x-executable");
    assert_eq!(listed["default"], Value::Null);
    assert_eq!(ids(&listed["recommended"]), ["runner.desktop"]);
    let entry = world.file("start.desktop");
    let planned = launches(&read, request(&json!({"paths": [entry]}))).unwrap();
    assert_eq!(planned[0].app, "editor.desktop");
}

#[test]
fn files_are_grouped_by_their_default_app() {
    let world = World::new("grouped");
    world.app("editor.desktop", "MimeType=text/plain;");
    world.app("viewer.desktop", "MimeType=image/png;");
    let (a, b, c) = (
        world.file("a.txt"),
        world.file("b.png"),
        world.file("c.txt"),
    );
    let planned = launches(&world.read(), request(&json!({"paths": [a, b, c]}))).unwrap();
    assert_eq!(
        planned,
        [
            Launch {
                app: "editor.desktop".into(),
                paths: vec![a, c]
            },
            Launch {
                app: "viewer.desktop".into(),
                paths: vec![b]
            },
        ]
    );
    let unknown = world.file("d.unknownsuffix");
    let refused = launches(&world.read(), request(&json!({"paths": [unknown]}))).unwrap_err();
    assert_eq!(refused.code, "no_app");
    assert_eq!(
        refused.detail,
        Some(json!({"mimes": ["application/octet-stream"]}))
    );
}

#[test]
fn bad_open_requests_are_refused() {
    for args in [
        json!({}),
        json!({"paths": []}),
        json!({"paths": ["relative.txt"]}),
        json!({"paths": ["phone://key/1"]}),
        json!({"paths": ["/a"], "remember": true}),
        json!({"paths": ["/a"], "remember": "yes"}),
    ] {
        assert_eq!(
            OpenRequest::parse(&args).unwrap_err().code,
            "bad_request",
            "{args}"
        );
    }
    let world = World::new("refused");
    let read = world.read();
    let missing = world.root.join("missing.txt");
    let refused = launches(&read, request(&json!({"paths": [missing]}))).unwrap_err();
    assert_eq!(refused.code, "not_found");
    let file = world.file("a.txt");
    let refused = launches(
        &read,
        request(&json!({"paths": [file], "app": "x.desktop"})),
    );
    assert_eq!(refused.unwrap_err().code, "not_found");
}

#[test]
fn remembering_puts_the_app_first_among_added_ones() {
    let world = World::new("remember");
    world.app("editor.desktop", "MimeType=text/plain;");
    world.app("other.desktop", "");
    write(
        &world.config_list("mimeapps.list"),
        "[Added Associations]\ntext/plain=editor.desktop;other.desktop;\n",
    );
    let file = world.file("a.txt");
    let open = json!({"paths": [file], "app": "other.desktop", "remember": true});
    let planned = launches(&world.read(), request(&open)).unwrap();
    assert_eq!(planned[0].app, "other.desktop");
    assert_eq!(
        fs::read_to_string(world.config_list("mimeapps.list")).unwrap(),
        "[Added Associations]\ntext/plain=other.desktop;editor.desktop;\n"
    );
}

const USER_LIST: &str = "\
# kept as written
[Default Applications]
text/plain=old.desktop
image/png=viewer.desktop

[X-Unknown Group]
text/plain=stays.desktop;

[Removed Associations]
text/plain=editor.desktop;other.desktop;
";

const USER_LIST_AFTER: &str = "\
# kept as written
[Default Applications]
text/plain=editor.desktop;
image/png=viewer.desktop

[X-Unknown Group]
text/plain=stays.desktop;

[Removed Associations]
text/plain=other.desktop;

[Added Associations]
text/plain=editor.desktop;
";

#[test]
fn setting_a_default_changes_only_its_keys_and_keeps_the_rest() {
    let world = World::new("set-default");
    world.app("editor.desktop", "MimeType=text/plain;");
    write(&world.config_list("mimeapps.list"), USER_LIST);
    write(
        &world.config_list("hyprland-mimeapps.list"),
        "[Default Applications]\ntext/plain=old.desktop;\n",
    );
    world
        .read()
        .set_default("text/plain", "editor.desktop")
        .unwrap();
    assert_eq!(
        fs::read_to_string(world.config_list("mimeapps.list")).unwrap(),
        USER_LIST_AFTER
    );
    assert_eq!(
        fs::read_to_string(world.config_list("hyprland-mimeapps.list")).unwrap(),
        "[Default Applications]\ntext/plain=editor.desktop;\n"
    );
    assert_eq!(
        default_id(&world.read(), "text/plain").as_deref(),
        Some("editor.desktop")
    );
    let names: Vec<String> = fs::read_dir(&world.search.config_home)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|name| !name.contains(".mars-")),
        "{names:?}"
    );
}

#[test]
fn a_symlinked_list_is_written_at_its_target() {
    let world = World::new("symlink");
    world.app("editor.desktop", "MimeType=text/plain;");
    let stowed = world.root.join("stowed-mimeapps.list");
    write(&stowed, "[Default Applications]\n");
    symlink(&stowed, world.config_list("mimeapps.list")).unwrap();
    world
        .read()
        .set_default("text/plain", "editor.desktop")
        .unwrap();
    let link = fs::symlink_metadata(world.config_list("mimeapps.list")).unwrap();
    assert!(link.file_type().is_symlink());
    assert_eq!(
        fs::read_to_string(&stowed).unwrap(),
        "[Default Applications]\ntext/plain=editor.desktop;\n\n[Added Associations]\ntext/plain=editor.desktop;\n"
    );
    let refused = world.read().set_default("text/plain", "gone.desktop");
    assert_eq!(refused.unwrap_err().code, "not_found");
}

const GIO_SAYS: &str = include_str!("../../../tests/fixtures/handlers/gio_mime.tsv");
const DOCUMENTS_GIO_OPENS_AS_ARCHIVES: [&str; 1] =
    ["application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"];

fn gio_fixture_read() -> Read {
    let fixture = Path::new(GIO_FIXTURE);
    let search = SearchPath {
        config_home: fixture.join("config"),
        config_dirs: vec![fixture.join("etc")],
        data_dirs: vec![fixture.join("data-home"), fixture.join("data")],
        desktops: vec!["Hyprland".into()],
    };
    let apps = AppIndex::read(&search.data_dirs, &["C".to_string()], &desktop::path_dirs());
    let types = MimeDb::from_folders(vec![fixture.join("data/mime")]);
    Read::now(search, Arc::new(apps), Arc::new(types)).unwrap()
}

#[test]
fn documents_differ_from_gio_by_not_inheriting_the_archive_default() {
    let read = gio_fixture_read();
    for mime in DOCUMENTS_GIO_OPENS_AS_ARCHIVES {
        let gio_default = GIO_SAYS
            .lines()
            .find_map(|line| line.strip_prefix(mime)?.strip_prefix('\t'))
            .and_then(|rest| rest.split('\t').next())
            .unwrap();
        assert_eq!(gio_default, "archives.desktop", "{mime}");
        let choices = read.choices(mime);
        assert_eq!(choices.default, None, "{mime}");
        assert!(
            choices.recommended.is_empty() && choices.related.is_empty(),
            "{mime}"
        );
    }
    assert_eq!(
        read.choices("application/zip").default.as_deref(),
        Some("archives.desktop")
    );
    assert_eq!(
        read.choices("application/epub+zip").default.as_deref(),
        Some("archives.desktop")
    );
}

const GIO_FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../daemon/tests/fixtures/handlers/gio"
);

#[test]
fn associations_match_what_gio_answers_for_the_same_lists() {
    let read = gio_fixture_read();
    let mut differ = Vec::new();
    for line in GIO_SAYS.lines() {
        let [mime, default, recommended] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("a golden line has three fields: {line}");
        };
        if DOCUMENTS_GIO_OPENS_AS_ARCHIVES.contains(&mime) {
            continue;
        }
        let choices = read.choices(mime);
        let ours = (
            choices.default.unwrap_or_default(),
            choices.recommended.join(","),
        );
        if ours != (default.to_string(), recommended.to_string()) {
            differ.push(format!("{mime}: {ours:?} (gio {default} / {recommended})"));
        }
    }
    assert!(differ.is_empty(), "{differ:#?}");
}

const BINARY: &str = "application/octet-stream";

fn opening(app: &str, argument: &str) -> Opening {
    Opening::App(AppOpening {
        app: app.into(),
        argument: argument.into(),
    })
}

fn shown(file: &str, opened_as: &str, folder: Option<(&str, &str)>) -> Opening {
    Opening::ShowInFolder {
        file: file.into(),
        opened_as: opened_as.into(),
        folder: folder.map(|(app, folder)| AppOpening {
            app: app.into(),
            argument: folder.into(),
        }),
        offer: None,
    }
}

fn offered(opening: Opening) -> Option<(String, String)> {
    let Opening::ShowInFolder { offer, .. } = opening else {
        panic!("{opening:?} shows nothing in a folder");
    };
    offer.map(|offer| (offer.app.to_string(), offer.noun.to_string()))
}

#[test]
fn a_uri_names_a_file_a_link_or_nothing_openable() {
    assert_eq!(Opened::of("/a b"), Opened::File("/a b".into()));
    for local in ["file:///a%20b", "file://localhost/a%20b", "FILE:/a%20b"] {
        assert_eq!(Opened::of(local), Opened::File("/a b".into()), "{local}");
    }
    assert_eq!(
        Opened::of("HTTPS://example.org/"),
        Opened::Link {
            scheme: "https".into(),
            uri: "HTTPS://example.org/".into()
        }
    );
    assert_eq!(
        Opened::of("git+ssh://host/repo"),
        Opened::Link {
            scheme: "git+ssh".into(),
            uri: "git+ssh://host/repo".into()
        }
    );
    for unopenable in [
        "notes.txt",
        "relative/dir",
        "~/notes.txt",
        "file://elsewhere/a",
        "file:a",
        "1up:x",
        ":x",
        "a b:c",
    ] {
        assert_eq!(Opened::of(unopenable), Opened::Unknown, "{unopenable}");
    }
}

#[test]
fn a_uri_opens_in_the_default_app_for_its_scheme_or_file_type() {
    let world = World::new("uri");
    world.app("browser.desktop", "MimeType=x-scheme-handler/https;");
    world.app("mail.desktop", "MimeType=x-scheme-handler/mailto;");
    world.app("editor.desktop", "MimeType=text/plain;");
    world.app("folders.desktop", "MimeType=inode/directory;");
    let read = world.read();
    let link = "https://example.org/?q=a&b";
    assert_eq!(
        default_opening(&read, link).unwrap(),
        opening("browser.desktop", link)
    );
    assert_eq!(
        default_opening(&read, "mailto:someone@example.org").unwrap(),
        opening("mail.desktop", "mailto:someone@example.org")
    );
    let notes = world.file("notes.txt");
    assert_eq!(
        default_opening(&read, &notes).unwrap(),
        opening("editor.desktop", &notes)
    );
    assert_eq!(
        default_opening(&read, &format!("file://{notes}")).unwrap(),
        opening("editor.desktop", &notes)
    );
    let folder = world.root.to_string_lossy().into_owned();
    assert_eq!(
        default_opening(&read, &folder).unwrap(),
        opening("folders.desktop", &folder)
    );
}

#[test]
fn a_uri_without_a_default_app_or_a_file_is_not_opened_here() {
    let world = World::new("uri-none");
    world.app(
        "runner.desktop",
        "MimeType=application/x-executable;x-scheme-handler/steam;",
    );
    let read = world.read();
    assert_eq!(
        default_opening(&read, "gopher://example.org/").unwrap(),
        Opening::UnhandledLink("gopher://example.org/".into())
    );
    for not_absolute in ["notes.txt", "Downloads/received.bin", "file://elsewhere/a"] {
        assert_eq!(
            default_opening(&read, not_absolute).unwrap_err().code,
            "bad_request",
            "{not_absolute}"
        );
    }
    let missing = world.root.join("missing.txt");
    assert_eq!(
        default_opening(&read, &missing.to_string_lossy())
            .unwrap_err()
            .code,
        "not_found"
    );
    assert_eq!(
        default_opening(&read, "steam://run/1").unwrap(),
        opening("runner.desktop", "steam://run/1")
    );
}

#[test]
fn a_file_no_app_opens_shows_its_folder_and_is_never_left_to_xdg_open() {
    let world = World::new("uri-folder");
    world.app("browser.desktop", "MimeType=text/html;");
    world.app("folders.desktop", "MimeType=inode/directory;");
    world.app("runner.desktop", "MimeType=application/x-executable;");
    let read = world.read();
    let folder = world.root.to_string_lossy().into_owned();
    let page_named_as_data = world.file("received.bin");
    fs::write(&page_named_as_data, "<!DOCTYPE html><html></html>").unwrap();
    let shown_page = shown(
        &page_named_as_data,
        BINARY,
        Some(("folders.desktop", &folder)),
    );
    for uri in [
        page_named_as_data.clone(),
        format!("file://localhost{page_named_as_data}"),
        format!("FILE:{page_named_as_data}"),
    ] {
        assert_eq!(default_opening(&read, &uri).unwrap(), shown_page, "{uri}");
    }
    let program = world.file("tool.appimage");
    assert_eq!(
        default_opening(&read, &format!("file://{program}")).unwrap(),
        shown(
            &program,
            "application/vnd.appimage",
            Some(("folders.desktop", &folder))
        )
    );
    assert_eq!(
        default_opening(&read, &folder).unwrap(),
        opening("folders.desktop", &folder)
    );
}

#[test]
fn a_file_no_app_opens_is_still_shown_when_no_app_is_set_for_folders() {
    let world = World::new("uri-no-folders");
    let read = world.read();
    let unknown = world.file("received.bin");
    let folder = world.root.to_string_lossy().into_owned();
    assert_eq!(
        default_opening(&read, &unknown).unwrap(),
        shown(&unknown, BINARY, None)
    );
    assert_eq!(default_opening(&read, &folder).unwrap_err().code, "no_app");
}

#[test]
fn documents_never_fall_to_the_app_that_opens_zip_files() {
    let world = World::new("documents");
    world.app("archives.desktop", "MimeType=application/zip;");
    world.app("folders.desktop", "MimeType=inode/directory;");
    let read = world.read();
    let zip = world.file("a.zip");
    assert_eq!(
        default_opening(&read, &zip).unwrap(),
        opening("archives.desktop", &zip)
    );
    for name in ["a.docx", "a.xlsx", "a.pptx", "a.odt", "a.ods", "a.epub"] {
        let document = world.file(name);
        let shown = default_opening(&read, &document).unwrap();
        assert!(
            matches!(shown, Opening::ShowInFolder { .. }),
            "{name}: {shown:?}"
        );
    }
}

#[test]
fn an_app_declaring_a_document_type_or_the_users_pick_still_opens_it() {
    let world = World::new("documents-claimed");
    world.app("archives.desktop", "MimeType=application/zip;");
    world.app(
        "office.desktop",
        "MimeType=application/vnd.oasis.opendocument.text;",
    );
    world.app("reader.desktop", "MimeType=application/epub+zip;");
    let read = world.read();
    let text = world.file("a.odt");
    assert_eq!(
        default_opening(&read, &text).unwrap(),
        opening("office.desktop", &text)
    );
    let book = world.file("a.epub");
    assert_eq!(
        default_opening(&read, &book).unwrap(),
        opening("reader.desktop", &book)
    );
    let sheet = world.file("a.xlsx");
    fs::write(
        world.config_list("mimeapps.list"),
        "[Default Applications]\napplication/vnd.openxmlformats-officedocument.spreadsheetml.sheet=archives.desktop;\n",
    )
    .unwrap();
    assert_eq!(
        default_opening(&world.read(), &sheet).unwrap(),
        opening("archives.desktop", &sheet)
    );
}

#[test]
fn rich_text_goes_to_a_text_editor_only_when_nothing_declares_it() {
    let world = World::new("rtf");
    world.app("editor.desktop", "MimeType=text/plain;");
    world.app("folders.desktop", "MimeType=inode/directory;");
    let read = world.read();
    let rich = world.file("a.rtf");
    assert!(matches!(
        default_opening(&read, &rich).unwrap(),
        Opening::ShowInFolder { .. }
    ));
    let note = world.file("a.txt");
    assert_eq!(
        default_opening(&read, &note).unwrap(),
        opening("editor.desktop", &note)
    );
    world.app("word.desktop", "MimeType=application/rtf;");
    assert_eq!(
        default_opening(&world.read(), &rich).unwrap(),
        opening("word.desktop", &rich)
    );
}

#[test]
fn a_document_nothing_opens_comes_with_the_app_to_suggest() {
    let world = World::new("offers");
    world.app("folders.desktop", "MimeType=inode/directory;");
    let read = world.read();
    let suggested = |name: &str| offered(default_opening(&read, &world.file(name)).unwrap());
    let word = Some((
        "org.libreoffice.LibreOffice".to_string(),
        "documents".to_string(),
    ));
    assert_eq!(suggested("a.docx"), word);
    assert_eq!(suggested("a.doc"), word);
    assert_eq!(
        suggested("a.xls").map(|(_, noun)| noun),
        Some("spreadsheets".to_string())
    );
    assert_eq!(
        suggested("a.pptx").map(|(_, noun)| noun),
        Some("presentations".to_string())
    );
    assert_eq!(
        suggested("a.odt").map(|(_, noun)| noun),
        Some("documents".to_string())
    );
    assert_eq!(
        suggested("a.epub"),
        Some((
            "com.github.johnfactotum.Foliate".to_string(),
            "e-books".to_string()
        ))
    );
    assert_eq!(suggested("a.bin"), None);
    assert_eq!(suggested("a.7z"), None);
}

#[test]
fn opening_files_with_no_app_offers_a_suggestion_only_for_known_types() {
    let world = World::new("offer-open");
    let word = world.file("a.docx");
    let blob = world.file("a.bin");
    let sheet = world.file("a.xlsx");
    let note = world.file("a.txt");
    world.app("editor.desktop", "MimeType=text/plain;");
    let read = world.read();
    let stuck = sorted(&read, &[note.clone(), word.clone(), sheet.clone()]).unwrap();
    assert_eq!(
        stuck.launches,
        [Launch {
            app: "editor.desktop".into(),
            paths: vec![note]
        }]
    );
    let found = stuck.offer(&read.types).unwrap();
    assert_eq!(found.files, [word.clone(), sheet]);
    assert_eq!(found.app_name, "LibreOffice");
    let stuck = sorted(&read, &[blob, word.clone()]).unwrap();
    assert_eq!(stuck.offer(&read.types), None);
    world.app(
        "office.desktop",
        "MimeType=application/vnd.openxmlformats-officedocument.wordprocessingml.document;",
    );
    assert!(sorted(&world.read(), &[word]).unwrap().all_open());
}

#[test]
fn the_apps_stamp_changes_only_with_the_offered_apps() {
    let world = World::new("stamp");
    world.app("plain.desktop", "MimeType=text/plain;");
    let before = world.read();
    let stamp = before.all()["stamp"].clone();
    assert_eq!(before.list("text/plain")["apps_stamp"], stamp);
    assert_eq!(before.list("image/png")["apps_stamp"], stamp);
    assert_eq!(world.read().all()["stamp"], stamp);
    world.app("viewer.desktop", "MimeType=image/png;");
    let after = world.read();
    assert_ne!(after.all()["stamp"], stamp);
    assert_eq!(after.list("text/plain")["apps_stamp"], after.all()["stamp"]);
}

const BROWSER_TYPES: [&str; 4] = [
    "x-scheme-handler/http",
    "x-scheme-handler/https",
    "text/html",
    "application/xhtml+xml",
];

fn role<'defaults>(defaults: &'defaults Value, key: &str) -> &'defaults Value {
    defaults["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|role| role["role"] == key)
        .unwrap()
}

fn elsewhere(role: &Value) -> Vec<(String, u64)> {
    role["elsewhere"]
        .as_array()
        .unwrap()
        .iter()
        .map(|other| {
            (
                other["app"]["id"].as_str().unwrap().to_string(),
                other["count"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn user_list(world: &World) -> String {
    fs::read_to_string(world.config_list("mimeapps.list")).unwrap_or_default()
}

#[test]
fn a_browser_takes_the_links_and_pages_it_declares_and_leaves_the_rest() {
    let world = World::new("role-browser");
    let every_type =
        "MimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;application/xhtml+xml;";
    world.app("zen.desktop", every_type);
    world.app(
        "lynx.desktop",
        "MimeType=x-scheme-handler/http;x-scheme-handler/https;",
    );
    world.read().set_role("browser", "zen.desktop").unwrap();
    let read = world.read();
    for mime in BROWSER_TYPES {
        assert_eq!(
            default_id(&read, mime).as_deref(),
            Some("zen.desktop"),
            "{mime}"
        );
    }
    read.set_role("browser", "lynx.desktop").unwrap();
    let read = world.read();
    for (mime, app) in BROWSER_TYPES.into_iter().zip([
        "lynx.desktop",
        "lynx.desktop",
        "zen.desktop",
        "zen.desktop",
    ]) {
        assert_eq!(default_id(&read, mime).as_deref(), Some(app), "{mime}");
    }
    let defaults = read.defaults(None);
    let browser = role(&defaults, "browser");
    assert_eq!(browser["app"]["id"], "lynx.desktop");
    assert!(elsewhere(browser).is_empty());
}

#[test]
fn a_role_shows_its_main_type_and_names_the_apps_holding_the_rest() {
    let world = World::new("role-mixed");
    let both = "MimeType=x-scheme-handler/http;x-scheme-handler/https;";
    world.app("a.desktop", both);
    world.app("b.desktop", both);
    write(
        &world.config_list("mimeapps.list"),
        "[Default Applications]\nx-scheme-handler/http=a.desktop;\nx-scheme-handler/https=b.desktop;\n",
    );
    let defaults = world.read().defaults(None);
    let browser = role(&defaults, "browser");
    assert_eq!(browser["app"]["id"], "a.desktop");
    assert_eq!(browser["app"]["name"], "a.desktop");
    assert_eq!(elsewhere(browser), vec![("b.desktop".to_string(), 1)]);
}

#[test]
fn a_family_shows_its_main_types_default_not_the_most_common_one() {
    let world = World::new("role-family-shown");
    world.app("viewer.desktop", "MimeType=image/png;");
    world.app(
        "browser.desktop",
        "MimeType=image/jpeg;image/gif;image/webp;",
    );
    let defaults = world.read().defaults(None);
    let images = role(&defaults, "images");
    assert_eq!(images["app"]["id"], "viewer.desktop");
    assert_eq!(ids(&images["choices"]), vec!["viewer.desktop"]);
}

#[test]
fn a_text_editor_takes_the_old_editors_types_but_not_a_third_apps_or_another_roles() {
    let world = World::new("role-text");
    world.app(
        "vim.desktop",
        "MimeType=text/plain;text/x-c;\nCategories=TextEditor;",
    );
    world.app("code.desktop", "Categories=Development;TextEditor;");
    world.app(
        "geany.desktop",
        "MimeType=text/x-python;text/html;application/xml;image/svg+xml;",
    );
    write(
        &world.config_list("mimeapps.list"),
        "[Default Applications]\ntext/x-python=geany.desktop;\n",
    );
    let read = world.read();
    assert_eq!(
        default_id(&read, "text/x-c").as_deref(),
        Some("vim.desktop")
    );
    let defaults = read.defaults(None);
    assert_eq!(
        ids(&role(&defaults, "text")["choices"]),
        vec!["code.desktop", "vim.desktop"]
    );
    read.set_role("text", "code.desktop").unwrap();
    let read = world.read();
    for (mime, app) in [
        ("text/plain", "code.desktop"),
        ("text/x-c", "code.desktop"),
        ("text/x-python", "geany.desktop"),
        ("text/html", "geany.desktop"),
        ("image/svg+xml", "geany.desktop"),
    ] {
        assert_eq!(default_id(&read, mime).as_deref(), Some(app), "{mime}");
    }
    let list = user_list(&world);
    assert!(!list.contains("text/html"), "{list}");
    assert!(!list.contains("image/svg+xml"), "{list}");
    let defaults = read.defaults(None);
    let text = role(&defaults, "text");
    assert_eq!(text["app"]["id"], "code.desktop");
    assert_eq!(elsewhere(text), vec![("geany.desktop".to_string(), 2)]);
    let refused = read.set_role("text", "geany.desktop");
    assert_eq!(refused.unwrap_err().code, "bad_request");
}

#[test]
fn a_family_pick_leaves_a_type_given_to_a_third_app_until_used_for_all() {
    let world = World::new("role-family-third");
    world.app("old.desktop", "MimeType=image/png;image/jpeg;");
    world.app("new.desktop", "MimeType=image/png;image/gif;image/tiff;");
    world.app("gifview.desktop", "MimeType=image/gif;");
    world.app("tiffy.desktop", "MimeType=image/tiff;");
    write(
        &world.config_list("mimeapps.list"),
        "[Default Applications]\nimage/png=old.desktop;\nimage/gif=gifview.desktop;\n",
    );
    write(
        &world.search.config_dirs[0].join("mimeapps.list"),
        "[Added Associations]\nimage/tiff=tiffy.desktop;\n",
    );
    world.read().set_role("images", "new.desktop").unwrap();
    let read = world.read();
    for (mime, app) in [
        ("image/png", "new.desktop"),
        ("image/jpeg", "old.desktop"),
        ("image/gif", "gifview.desktop"),
        ("image/tiff", "new.desktop"),
    ] {
        assert_eq!(default_id(&read, mime).as_deref(), Some(app), "{mime}");
    }
    let defaults = read.defaults(None);
    assert_eq!(
        elsewhere(role(&defaults, "images")),
        vec![("gifview.desktop".to_string(), 1)]
    );
    read.set_role("images", "new.desktop").unwrap();
    let read = world.read();
    assert_eq!(
        default_id(&read, "image/gif").as_deref(),
        Some("new.desktop")
    );
    assert_eq!(
        default_id(&read, "image/jpeg").as_deref(),
        Some("old.desktop")
    );
    assert!(elsewhere(role(&read.defaults(None), "images")).is_empty());
}

#[test]
fn a_pick_pins_the_types_it_already_opened_without_being_named() {
    let world = World::new("role-pin");
    world.app("vlc.desktop", "MimeType=video/mp4;video/x-matroska;");
    world.read().set_role("video", "vlc.desktop").unwrap();
    let list = user_list(&world);
    assert!(list.contains("video/matroska=vlc.desktop;"), "{list}");
    world.app("celluloid.desktop", "MimeType=video/x-matroska;");
    let read = world.read();
    assert_eq!(
        default_id(&read, "video/x-matroska").as_deref(),
        Some("vlc.desktop")
    );
    assert!(elsewhere(role(&read.defaults(None), "video")).is_empty());
}

#[test]
fn only_the_users_own_lists_keep_a_type_on_a_third_app() {
    let world = World::new("role-system-third");
    let video = "MimeType=video/mp4;video/webm;";
    world.app("mpv.desktop", video);
    world.app("vlc.desktop", video);
    world.app("celluloid.desktop", video);
    write(
        &world.search.config_dirs[0].join("mimeapps.list"),
        "[Default Applications]\nvideo/mp4=mpv.desktop;\nvideo/webm=mpv.desktop;\n",
    );
    write(
        &world.config_list("mimeapps.list"),
        "[Default Applications]\nvideo/mp4=vlc.desktop;\n",
    );
    let read = world.read();
    let defaults = read.defaults(None);
    let shown = role(&defaults, "video");
    assert_eq!(shown["app"]["id"], "vlc.desktop");
    assert!(elsewhere(shown).is_empty());
    read.set_role("video", "celluloid.desktop").unwrap();
    let read = world.read();
    for mime in ["video/mp4", "video/webm"] {
        assert_eq!(
            default_id(&read, mime).as_deref(),
            Some("celluloid.desktop"),
            "{mime}"
        );
    }
    assert!(elsewhere(role(&read.defaults(None), "video")).is_empty());
}

#[test]
fn category_apps_are_offered_and_a_hidden_one_only_while_it_is_the_default() {
    let world = World::new("role-category");
    world.app("mailer.desktop", "Categories=Network;Email;");
    world.app("hidden.desktop", "Categories=Email;\nNoDisplay=true");
    world.app_running("files-only.desktop", "true %F", "Categories=Email;");
    let defaults = world.read().defaults(None);
    let mail = role(&defaults, "mail");
    assert_eq!(ids(&mail["choices"]), vec!["mailer.desktop"]);
    assert!(mail["app"].is_null());
    write(
        &world.config_list("mimeapps.list"),
        "[Default Applications]\nx-scheme-handler/mailto=hidden.desktop;\n",
    );
    let defaults = world.read().defaults(None);
    let mail = role(&defaults, "mail");
    assert_eq!(mail["app"]["id"], "hidden.desktop");
    assert_eq!(
        ids(&mail["choices"]),
        vec!["hidden.desktop", "mailer.desktop"]
    );
}

#[test]
fn a_written_type_replaces_its_aliases_and_duplicates_in_one_line() {
    let world = World::new("alias-keys");
    world.app("player.desktop", "MimeType=audio/flac;");
    write(
        &world.config_list("mimeapps.list"),
        "[Default Applications]\n# kept\naudio/x-flac=old.desktop;\naudio/flac=older.desktop;\naudio/flac=oldest.desktop;\n",
    );
    world
        .read()
        .set_default("audio/flac", "player.desktop")
        .unwrap();
    assert_eq!(
        user_list(&world),
        "[Default Applications]\n# kept\naudio/flac=player.desktop;\n\n[Added Associations]\naudio/flac=player.desktop;\n"
    );
}

#[test]
fn a_chosen_terminal_goes_first_and_the_other_lines_stay() {
    let world = World::new("terminal-choose");
    world.app(
        "ghostty.desktop",
        "Categories=TerminalEmulator;\nActions=new-window;\n\n[Desktop Action new-window]\nName=New window\nExec=true",
    );
    let list = world.config_list("xdg-terminals.list");
    write(
        &list,
        "foot.desktop\n-xterm.desktop\n/execarg_default:-e\nghostty.desktop\n",
    );
    world
        .read()
        .set_role("terminal", "ghostty.desktop")
        .unwrap();
    assert_eq!(
        fs::read_to_string(&list).unwrap(),
        "ghostty.desktop:new-window\nfoot.desktop\n-xterm.desktop\n/execarg_default:-e\n"
    );
    let read = world.read();
    let defaults = read.defaults(Some("gone.desktop"));
    let terminal = role(&defaults, "terminal");
    assert_eq!(terminal["app"]["id"], "gone.desktop");
    assert_eq!(terminal["app"]["installed"], false);
    assert_eq!(ids(&terminal["choices"]), vec!["ghostty.desktop"]);
    assert!(terminals::is_terminal(
        read.apps.entry("ghostty.desktop").unwrap()
    ));
}

#[test]
fn choosing_a_terminal_keeps_a_line_that_is_not_text() {
    let world = World::new("terminal-bytes");
    world.app("foot.desktop", "Categories=TerminalEmulator;");
    let list = world.config_list("xdg-terminals.list");
    fs::write(&list, b"# caf\xe9\nfoot.desktop\nkitty.desktop\n").unwrap();
    world.read().set_role("terminal", "foot.desktop").unwrap();
    assert_eq!(
        fs::read(&list).unwrap(),
        b"foot.desktop\n# caf\xe9\nkitty.desktop\n"
    );
}

#[test]
fn a_burst_of_changes_publishes_once_it_is_quiet_or_has_waited_the_longest() {
    let start = Instant::now();
    let mut settling = Settling::default();
    assert_eq!(settling.due(), None);
    settling.changed(start);
    assert_eq!(settling.due(), Some(start + QUIET));
    let later = start + Duration::from_millis(100);
    settling.changed(later);
    assert_eq!(settling.due(), Some(later + QUIET));
    let last = start + LONGEST_WAIT - Duration::from_millis(10);
    settling.changed(last);
    assert_eq!(settling.due(), Some(start + LONGEST_WAIT));
}

#[test]
fn an_own_write_publishes_at_once_and_later_changes_do_not_delay_it() {
    let start = Instant::now();
    let mut settling = Settling::default();
    settling.changed(start);
    settling.at_once(start + Duration::from_millis(50));
    assert_eq!(settling.due(), Some(start));
    settling.changed(start + Duration::from_millis(60));
    assert_eq!(settling.due(), Some(start));
    let mut fresh = Settling::default();
    fresh.at_once(start);
    fresh.changed(start + Duration::from_millis(10));
    assert_eq!(fresh.due(), Some(start));
}

fn event(wd: i32, name: Option<&str>, flags: Happened) -> Event {
    Event {
        wd,
        name: name.map(Into::into),
        flags,
    }
}

#[test]
fn an_overflowed_queue_counts_as_everything_changed() {
    let config = Some(1);
    let apps = LauncherFolders::of_watches(vec![2, 3]);
    let quiet = [event(2, Some("notes.txt"), Happened::CLOSE_WRITE)];
    assert_eq!(Changes::of(&quiet, config, &apps), Changes::default());
    let list = [event(1, Some("mimeapps.list"), Happened::MOVED_TO)];
    assert!(Changes::of(&list, config, &apps).lists);
    let entry = [event(3, Some("zed.desktop"), Happened::CLOSE_WRITE)];
    let entry_changes = Changes::of(&entry, config, &apps);
    assert!(entry_changes.apps && !entry_changes.folders);
    let overflow = [event(-1, None, Happened::QUEUE_OVERFLOW)];
    assert_eq!(
        Changes::of(&overflow, config, &apps),
        Changes {
            apps: true,
            folders: true,
            lists: true,
        }
    );
}
