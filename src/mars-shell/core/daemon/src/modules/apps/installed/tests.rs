use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

use mars_pacman::OwnPackages;
use serde_json::{Value, json};

use super::packages::Packages;
use super::rows::rows;
use crate::util::desktop::{AppIndex, Entry};

struct Machine {
    local: PathBuf,
}

impl Machine {
    fn new(name: &str) -> Machine {
        let local = env::temp_dir().join(format!("mars-apps-installed-{}-{name}", process::id()));
        fs::create_dir_all(&local).unwrap();
        Machine { local }
    }

    fn on_purpose(&self, name: &str, files: &[&str]) {
        self.package(name, "", files);
    }

    fn with_another(&self, name: &str, files: &[&str]) {
        self.package(name, "%REASON%\n1\n\n", files);
    }

    fn with_another_providing(&self, name: &str, provides: &str, files: &[&str]) {
        let more = format!("%REASON%\n1\n\n%PROVIDES%\n{provides}\n\n");
        self.package(name, &more, files);
    }

    fn bundle(&self, name: &str, more: &str, needs: &str) {
        self.package(name, &format!("{more}%DEPENDS%\n{needs}\n\n"), &[]);
    }

    fn package(&self, name: &str, more: &str, files: &[&str]) {
        let folder = self.local.join(format!("{name}-1:2.5-1"));
        fs::create_dir_all(&folder).unwrap();
        let desc = format!("%NAME%\n{name}\n\n%VERSION%\n1:2.5-1\n\n%SIZE%\n35000000\n\n{more}");
        fs::write(folder.join("desc"), desc).unwrap();
        let files = files.join("\n");
        fs::write(folder.join("files"), format!("%FILES%\n{files}\n\n")).unwrap();
    }

    fn rows(&self, entries: &[Entry], own: &OwnPackages) -> Vec<Value> {
        rows(
            &AppIndex::of(entries),
            &Packages::read(&self.local),
            own,
            &[],
        )
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.local).unwrap();
    }
}

fn launcher(id: &str, name: &str) -> Entry {
    Entry {
        id: id.into(),
        name: name.into(),
        data_dir: Path::new("/usr/share").into(),
        ..Entry::default()
    }
}

fn file(id: &str) -> String {
    format!("usr/share/applications/{id}")
}

fn came<'rows>(rows: &'rows [Value], id: &str) -> &'rows str {
    rows.iter().find(|row| row["id"] == id).unwrap()["came"]
        .as_str()
        .unwrap()
}

fn installed_from_packages(needed: &str) -> OwnPackages {
    let machine = Machine::new(&format!("desktop-{needed}"));
    let root = machine.local.join("pacman");
    let desktop = root.join("local/mars-1-1");
    fs::create_dir_all(&desktop).unwrap();
    let desc = format!("%NAME%\nmars\n\n%DEPENDS%\n{needed}\n\n%OPTDEPENDS%\nplayer: films\n\n");
    fs::write(desktop.join("desc"), desc).unwrap();
    OwnPackages::read(&root, &root.join("no-list"))
}

#[test]
fn a_row_says_what_pacman_knows_of_the_app() {
    let machine = Machine::new("row");
    let launchers = ["writer.desktop", "calc.desktop", "repair.desktop"].map(file);
    machine.on_purpose("office", &launchers.each_ref().map(String::as_str));
    let entries = [
        Entry {
            no_display: true,
            ..launcher("repair.desktop", "Repair")
        },
        launcher("writer.desktop", "Writer"),
        launcher("calc.desktop", "Calc"),
    ];
    let rows = machine.rows(&entries, &OwnPackages::default());
    assert_eq!(
        rows[2],
        json!({"id": "writer.desktop", "name": "Writer", "icon": null, "came": "asked",
            "mars": false, "package": "office", "version": "2.5", "bytes": 35_000_000,
            "shares": ["Calc"], "removable": true, "terminal": false,
            "themed_browser": null, "from": "package"})
    );
    assert_eq!(rows[0]["name"], "Calc");
}

#[test]
fn an_app_only_another_package_brought_came_with_others() {
    let machine = Machine::new("reason");
    machine.on_purpose("pad", &[&file("pad.desktop")]);
    machine.with_another("java", &[&file("java/console.desktop")]);
    let entries = [
        launcher("pad.desktop", "Pad"),
        launcher("java-console.desktop", "Java Console"),
        launcher("made-here.desktop", "Made here"),
        Entry {
            no_display: true,
            ..launcher("handler.desktop", "Opens links")
        },
        Entry {
            only_show_in: vec!["Elsewhere".into()],
            ..launcher("elsewhere.desktop", "For another desktop")
        },
    ];
    let rows = machine.rows(&entries, &OwnPackages::default());
    assert_eq!(came(&rows, "pad.desktop"), "asked");
    assert_eq!(came(&rows, "java-console.desktop"), "with_others");
    assert_eq!(came(&rows, "made-here.desktop"), "asked");
    assert_eq!(came(&rows, "handler.desktop"), "hidden");
    assert_eq!(came(&rows, "elsewhere.desktop"), "hidden");
}

#[test]
fn what_mars_needs_came_with_it_on_a_checkout_and_the_reason_decides_elsewhere() {
    let machine = Machine::new("needed");
    machine.on_purpose("printing", &[&file("printing.desktop")]);
    machine.with_another("terminal", &[&file("terminal.desktop")]);
    machine.with_another("player", &[&file("player.desktop")]);
    machine.with_another("mars-shell", &[&file("com.marslinux.files.desktop")]);
    machine.bundle("mars", "", "printing\nterminal\nmars-shell");
    let entries = [
        launcher("printing.desktop", "Printing"),
        launcher("terminal.desktop", "Terminal"),
        launcher("player.desktop", "Player"),
        launcher("com.marslinux.files.desktop", "Files"),
    ];
    let checkout = OwnPackages::listed("printing\nterminal\nmars-shell\nplayer optional\n");
    let on_a_checkout = machine.rows(&entries, &checkout);
    let own = installed_from_packages("printing\nterminal\nmars-shell");
    let from_packages = machine.rows(&entries, &own);
    assert_eq!(came(&on_a_checkout, "printing.desktop"), "with_others");
    assert_eq!(came(&from_packages, "printing.desktop"), "asked");
    for rows in [&on_a_checkout, &from_packages] {
        assert_eq!(came(rows, "terminal.desktop"), "with_others");
        assert_eq!(came(rows, "player.desktop"), "asked");
        assert_eq!(came(rows, "com.marslinux.files.desktop"), "asked");
        for row in rows {
            assert_eq!(row["mars"], row["id"] != "player.desktop", "{row}");
            assert_eq!(row["removable"], row["id"] == "player.desktop", "{row}");
        }
    }
}

#[test]
fn the_apps_of_a_bundle_somebody_installed_were_asked_for() {
    let machine = Machine::new("bundle");
    machine.bundle("everything", "", "graphics>=2\npen");
    machine.with_another_providing("inkpen", "pen=3", &[&file("inkpen.desktop")]);
    machine.bundle("graphics", "%REASON%\n1\n\n", "paint");
    machine.bundle("unwanted", "%REASON%\n1\n\n", "scanner");
    machine.with_another("paint", &[&file("paint.desktop")]);
    machine.with_another("scanner", &[&file("scanner.desktop")]);
    let entries = [
        launcher("paint.desktop", "Paint"),
        launcher("scanner.desktop", "Scanner"),
        launcher("inkpen.desktop", "Inkpen"),
    ];
    let rows = machine.rows(&entries, &OwnPackages::default());
    assert_eq!(came(&rows, "paint.desktop"), "asked");
    assert_eq!(came(&rows, "inkpen.desktop"), "asked");
    assert_eq!(came(&rows, "scanner.desktop"), "with_others");
}

#[test]
fn an_app_without_a_package_says_where_it_is_from() {
    let machine = Machine::new("from");
    machine.on_purpose("paint", &[&file("paint.desktop")]);
    let flatpak = Entry {
        data_dir: Path::new("/var/lib/flatpak/exports/share").into(),
        ..launcher("paint.desktop", "Paint")
    };
    let replaced_by_the_user = Entry {
        data_dir: Path::new("/home/alice/.local/share").into(),
        ..launcher("paint.desktop", "Paint")
    };
    let game = Entry {
        exec: "steam steam://rungameid/70".into(),
        ..launcher("game.desktop", "A game")
    };
    let own = OwnPackages::default();
    let rows = machine.rows(&[flatpak, game], &own);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["from"], "flatpak");
    assert_eq!(rows[0]["bytes"], Value::Null);
    assert_eq!(rows[0]["removable"], false);
    let rows = machine.rows(&[replaced_by_the_user], &own);
    assert_eq!(rows[0]["package"], "paint");
    let rows = machine.rows(&[launcher("webapp.desktop", "")], &own);
    assert_eq!(rows[0]["from"], "hand");
    assert_eq!(rows[0]["name"], "webapp");
    let rows = machine.rows(&[launcher("com.marslinux.files.desktop", "Files")], &own);
    assert_eq!(rows[0]["mars"], true);
}

#[test]
fn an_app_of_mars_s_own_says_no_size_as_it_shares_its_package_with_the_rest_of_mars() {
    let machine = Machine::new("own-size");
    let files = file("com.marslinux.files.desktop");
    let store = file("com.marslinux.store.desktop");
    machine.on_purpose("mars-shell", &[&files, &store]);
    let entries = [
        launcher("com.marslinux.files.desktop", "Files"),
        launcher("com.marslinux.store.desktop", "Store"),
    ];
    for row in machine.rows(&entries, &installed_from_packages("mars-shell")) {
        assert_eq!(row["package"], "mars-shell");
        assert_eq!(row["bytes"], Value::Null);
        assert_eq!(row["version"], Value::Null);
        assert_eq!(row["shares"], serde_json::json!([]));
    }
}

#[test]
fn a_browser_mars_can_colour_is_known_by_its_package_or_its_program() {
    let machine = Machine::new("browser");
    let files = [&file("web.desktop"), "usr/bin/firefox"];
    machine.on_purpose("web-bin", &files);
    let entries = [
        Entry {
            executable: "/opt/web/web-real".into(),
            ..launcher("web.desktop", "Web")
        },
        Entry {
            executable: "/home/alice/bin/firefox".into(),
            ..launcher("own.desktop", "Own build")
        },
        launcher("other.desktop", "Other"),
    ];
    let rows = machine.rows(&entries, &OwnPackages::default());
    let themed: Vec<&Value> = rows
        .iter()
        .filter(|row| row["themed_browser"] == "firefox")
        .map(|row| &row["id"])
        .collect();
    assert_eq!(themed, ["own.desktop", "web.desktop"]);
}
