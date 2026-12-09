use serde_json::{Value, json};

use super::*;

fn args_of(pick: &Pick) -> Value {
    serde_json::to_value(&pick.args).unwrap_or_default()
}

fn answer(answer: Value) -> PickAnswer {
    serde_json::from_value(answer).unwrap_or_default()
}

fn glob(text: &str) -> WirePattern {
    WirePattern {
        kind: GLOB,
        text: text.into(),
    }
}

fn mime(text: &str) -> WirePattern {
    WirePattern {
        kind: MIME,
        text: text.into(),
    }
}

fn filter(name: &str, patterns: Vec<WirePattern>) -> WireFilter {
    WireFilter {
        name: name.into(),
        patterns,
    }
}

fn asked(method: Method, options: ChooserOptions) -> Asked {
    Asked {
        method,
        pick: "/request/1".into(),
        app: AskingApp::of_id("org.example.App"),
        title: "Open".into(),
        options,
    }
}

fn with_nul(text: &str) -> Vec<u8> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

#[test]
fn open_file_options_become_a_pick() {
    let images = filter(
        "Images",
        vec![
            glob("*.png"),
            mime("image/jpeg"),
            WirePattern {
                kind: 7,
                text: "?".into(),
            },
        ],
    );
    let options = ChooserOptions {
        accept_label: Some("_Open".into()),
        multiple: Some(true),
        filters: Some(vec![filter("All", vec![glob("*")]), images.clone()]),
        current_filter: Some(images),
        current_folder: Some(with_nul("/home/me/Pictures")),
        ..ChooserOptions::default()
    };
    let pick = Pick::of(asked(Method::OpenFile, options));
    assert_eq!(
        args_of(&pick),
        json!({
            "pick": "/request/1",
            "mode": "open",
            "app": {"id": "org.example.App"},
            "title": "Open",
            "accept": "_Open",
            "multiple": true,
            "filters": [
                {"name": "All", "patterns": [{"glob": "*"}]},
                {"name": "Images", "patterns": [{"glob": "*.png"}, {"mime": "image/jpeg"}]},
            ],
            "filter": 1,
            "folder": "/home/me/Pictures",
        })
    );
}

#[test]
fn a_folder_pick_and_a_current_filter_missing_from_the_list() {
    let options = ChooserOptions {
        directory: Some(true),
        filters: Some(vec![filter("Text", vec![glob("*.txt")])]),
        current_filter: Some(filter("Logs", vec![glob("*.log")])),
        ..ChooserOptions::default()
    };
    let pick = Pick::of(asked(Method::OpenFile, options));
    assert_eq!(args_of(&pick)["mode"], "folder");
    assert_eq!(args_of(&pick)["multiple"], false);
    assert_eq!(args_of(&pick)["filters"][1]["name"], "Logs");
    assert_eq!(args_of(&pick)["filter"], 1);
    let results = pick.results(&answer(json!({"paths": ["/tmp/x"], "filter": 1})));
    assert_eq!(
        results.current_filter,
        Some(filter("Logs", vec![glob("*.log")]))
    );
}

#[test]
fn save_file_takes_its_folder_and_name_from_the_current_file() {
    let options = ChooserOptions {
        accept_label: Some("Save __as".into()),
        current_name: Some("Untitled.txt".into()),
        current_folder: Some(with_nul("/tmp")),
        current_file: Some(with_nul("/home/me/notes/today.md")),
        ..ChooserOptions::default()
    };
    let pick = Pick::of(asked(Method::SaveFile, options));
    assert_eq!(args_of(&pick)["mode"], "save");
    assert_eq!(args_of(&pick)["accept"], "Save __as");
    assert_eq!(args_of(&pick)["folder"], "/home/me/notes");
    assert_eq!(args_of(&pick)["name"], "today.md");
    assert_eq!(args_of(&pick)["file"], "/home/me/notes/today.md");
    assert_eq!(args_of(&pick)["multiple"], false);
}

#[test]
fn save_files_sends_each_name() {
    let options = ChooserOptions {
        files: Some(vec![with_nul("a.txt"), with_nul("b c.txt")]),
        ..ChooserOptions::default()
    };
    let pick = Pick::of(asked(Method::SaveFiles, options));
    assert_eq!(args_of(&pick)["mode"], "save_many");
    assert_eq!(args_of(&pick)["names"], json!(["a.txt", "b c.txt"]));
    let results = pick.results(&answer(
        json!({"paths": ["/home/me/Out/a.txt", "/home/me/Out/b c.txt"]}),
    ));
    let uris = ["file:///home/me/Out/a.txt", "file:///home/me/Out/b%20c.txt"];
    assert_eq!(results.uris, Some(uris.map(String::from).to_vec()));
}

#[test]
fn choices_pass_through_and_come_back_as_answered() {
    let choice = |id: &str, default: &str| Choice {
        id: id.into(),
        label: id.into(),
        options: vec![ChoiceOption {
            id: "x".into(),
            label: "X".into(),
        }],
        default: default.into(),
    };
    let options = ChooserOptions {
        choices: Some(vec![
            choice("encoding", "utf8"),
            choice("reencode", "false"),
        ]),
        ..ChooserOptions::default()
    };
    let pick = Pick::of(asked(Method::OpenFile, options));
    assert_eq!(
        args_of(&pick)["choices"][0],
        json!(["encoding", "encoding", [["x", "X"]], "utf8"])
    );
    let answered_choices =
        json!({"paths": ["/a"], "choices": [["encoding", "utf8"], ["reencode", "true"]]});
    let results = pick.results(&answer(answered_choices));
    let answered = |id: &str, value: &str| ChoiceAnswer {
        id: id.into(),
        value: value.into(),
    };
    assert_eq!(
        results,
        Results {
            uris: Some(vec!["file:///a".into()]),
            current_filter: None,
            choices: Some(vec![
                answered("encoding", "utf8"),
                answered("reencode", "true")
            ]),
            writable: Some(true),
        }
    );
}
