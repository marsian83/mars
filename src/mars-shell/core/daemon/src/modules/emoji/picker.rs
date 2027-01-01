use std::collections::HashSet;
use std::fs;
use std::io::BufReader;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;

use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;
use tokio::task;
use tokio::time::Instant;

use super::child;
use super::data;
use super::data::Data;
use super::data::Emoji;
use super::data::Kao;
use super::data::Kitchen;
use super::data::State;
use super::face;
use super::output;
use super::output::StickerUse;
use super::paths;
use super::place;
use super::place::OpenedBy;
use super::place::PickerSize;
use super::query::Query;
use super::stickers;
use super::stickers::Fetched;
use super::stickers::StickerFile;
use super::stickers::Stickers;
use super::watches::Changed;
use super::watches::Watches;
use crate::hub::Shown;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::mailbox::Reply;
use crate::module::Ctx;
use crate::util;
use crate::util::send_if_listening;

const SHOWN_SURFACE: &str = "emoji";
const NO_TONE: i64 = 0;
const KITCHEN_READ_BUFFER_BYTES: usize = 64 * 1024;
const KITCHEN_FETCHER: &str = "mars-emoji-data";
const FETCHING: &str = "Getting the Emoji Kitchen list…\n(one time, ~100MB download)";

enum KitchenState {
    Off,
    Fetching,
    Loading,
    Ready(Kitchen),
    Failed,
}

impl KitchenState {
    fn ready(&self) -> Option<&Kitchen> {
        match self {
            KitchenState::Ready(kitchen) => Some(kitchen),
            KitchenState::Off
            | KitchenState::Fetching
            | KitchenState::Loading
            | KitchenState::Failed => None,
        }
    }

    fn json(&self) -> Value {
        match self {
            KitchenState::Off => json!({"state": "off", "msg": null}),
            KitchenState::Fetching => json!({"state": "loading", "msg": FETCHING}),
            KitchenState::Loading => json!({"state": "loading", "msg": "Loading…"}),
            KitchenState::Ready(_) => json!({"state": "ready", "msg": null}),
            KitchenState::Failed => {
                json!({"state": "failed", "msg": "Couldn't get the Emoji Kitchen list\n(no internet?)"})
            }
        }
    }
}

fn read_kitchen_bases(file: &Path) -> Option<HashSet<String>> {
    let list = fs::File::open(file).ok()?;
    Some(data::kitchen_bases(BufReader::with_capacity(
        KITCHEN_READ_BUFFER_BYTES,
        list,
    )))
}

fn fetch_kitchen_list() {
    let mut fetcher = Command::new(KITCHEN_FETCHER);
    fetcher
        .arg("--update-kitchen")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    child::stop_with_core(&mut fetcher);
    match fetcher.status() {
        Ok(status) if status.success() => {}
        Ok(status) => log::warn!("emoji: {KITCHEN_FETCHER} --update-kitchen ended with {status}"),
        Err(error) => log::warn!("emoji: {KITCHEN_FETCHER}: {error}"),
    }
}

async fn replace_state_file(saved: &str) -> std::io::Result<()> {
    let file = paths::state_file();
    if let Some(folder) = file.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    let tmp = file.with_extension("tmp");
    tokio::fs::write(&tmp, saved).await?;
    tokio::fs::rename(&tmp, &file).await
}

async fn save_state(state: &State) {
    if let Err(e) = replace_state_file(&state.saved()).await {
        log::warn!("emoji: saving {}: {e}", paths::state_file().display());
    }
}

async fn read_state() -> State {
    let saved = tokio::fs::read_to_string(paths::state_file())
        .await
        .unwrap_or_default();
    data::load_state(&saved, util::now_s())
}

fn table_rows(data: &Data, state: &State, kitchen_bases: Option<&HashSet<String>>) -> Vec<Value> {
    data.emoji
        .iter()
        .map(|emoji| {
            json!({"id": emoji.base, "glyph": emoji.glyph(state.tone(emoji)), "name": emoji.name,
                   "group": emoji.group, "tones": emoji.tones, "mix": data::mixable(kitchen_bases, emoji)})
        })
        .collect()
}

fn kaomoji_rows(data: &Data) -> Vec<Value> {
    data.kaomoji
        .iter()
        .map(|kao| json!({"id": kao.text, "section": kao.section, "name": kao.name}))
        .collect()
}

async fn downloaded(file_found: StickerFile) -> Result<PathBuf, CmdError> {
    file_found
        .await
        .ok()
        .flatten()
        .ok_or_else(|| CmdError::new("failed", "couldn't download it".into()))
}

fn whole_number(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|float| float.is_finite())
            .map(data::int_toward_zero)
    })
}

struct Loaded {
    emoji: Vec<Emoji>,
    kaomoji: Vec<Kao>,
    kitchen_bases: Option<HashSet<String>>,
}

fn load_data() -> Loaded {
    let dir = paths::data_dir();
    let emoji = fs::read_to_string(dir.join("emoji.tsv")).unwrap_or_default();
    let kaomoji = fs::read_to_string(dir.join("kaomoji.tsv")).unwrap_or_default();
    let emoji = data::load_emoji(&emoji);
    if emoji.is_empty() {
        log::info!("no emoji data at {}", dir.join("emoji.tsv").display());
    }
    Loaded {
        emoji,
        kaomoji: data::load_kaomoji(&kaomoji),
        kitchen_bases: read_kitchen_bases(&paths::kitchen_file()),
    }
}

pub(super) struct Picker {
    ctx: Ctx,
    data: Data,
    state: State,
    kitchen_bases: Option<HashSet<String>>,
    query: Query,
    kitchen: KitchenState,
    stickers: Stickers,
    shown: watch::Receiver<Shown>,
    kitchen_tx: UnboundedSender<Option<Kitchen>>,
    kitchen_rx: UnboundedReceiver<Option<Kitchen>>,
    bases_tx: UnboundedSender<Option<HashSet<String>>>,
    bases_rx: UnboundedReceiver<Option<HashSet<String>>>,
    fetched_rx: UnboundedReceiver<Fetched>,
}

impl Picker {
    pub(super) async fn start(ctx: Ctx) -> anyhow::Result<Picker> {
        let (emoji_face, loaded) =
            tokio::join!(face::system_emoji_face(), task::spawn_blocking(load_data));
        let Loaded {
            emoji,
            kaomoji,
            kitchen_bases,
        } = loaded?;
        let drawable =
            task::spawn_blocking(move || face::drawable(emoji, emoji_face.as_ref())).await?;
        let data = Data::new(drawable, kaomoji);
        let (kitchen_tx, kitchen_rx) = mpsc::unbounded_channel();
        let (bases_tx, bases_rx) = mpsc::unbounded_channel();
        let (fetched_tx, fetched_rx) = mpsc::unbounded_channel();
        let picker = Picker {
            shown: ctx.shown(),
            stickers: Stickers::new(ctx.opts.profile, fetched_tx),
            ctx,
            data,
            state: read_state().await,
            kitchen_bases,
            query: Query::default(),
            kitchen: KitchenState::Off,
            kitchen_tx,
            kitchen_rx,
            bases_tx,
            bases_rx,
            fetched_rx,
        };
        picker.publish_table();
        picker.ctx.list("emoji.kaomoji", kaomoji_rows(&picker.data));
        picker.publish_results();
        picker.publish_kitchen();
        Ok(picker)
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let watches = Watches::new()?;
        loop {
            tokio::select! {
                events = watches.events(), if watches.any() => {
                    let changed = watches.changed(&events?);
                    self.files_changed(&changed).await;
                }
                bases = self.bases_rx.recv() => self.kitchen_bases_read(bases.flatten()),
                changed = self.shown.changed() => {
                    changed?;
                    self.shown_changed();
                }
                loaded = self.kitchen_rx.recv() => self.kitchen_loaded(loaded.flatten()),
                Some(fetched) = self.fetched_rx.recv() => self.stickers.fetched(&self.ctx, &fetched),
                cmd = self.ctx.cmd() => self.command(cmd).await,
            }
        }
    }

    fn is_shown(&self) -> bool {
        self.shown.borrow().contains(SHOWN_SURFACE)
    }

    fn publish_table(&self) {
        let rows = table_rows(&self.data, &self.state, self.kitchen_bases.as_ref());
        self.ctx.list("emoji.table", rows);
    }

    fn publish_results(&self) {
        let results = self
            .query
            .results(&self.data, &self.state, self.kitchen.ready());
        self.ctx.state("emoji.results", results);
    }

    fn publish_kitchen(&self) {
        self.ctx.state("emoji.kitchen", self.kitchen.json());
    }

    async fn files_changed(&mut self, changed: &Changed) {
        if changed.state {
            self.state_file_changed().await;
        }
        if changed.kitchen_list {
            let bases = self.bases_tx.clone();
            task::spawn_blocking(move || {
                send_if_listening(&bases, read_kitchen_bases(&paths::kitchen_file()));
            });
        }
    }

    async fn state_file_changed(&mut self) {
        let now = read_state().await;
        if now == self.state {
            return;
        }
        self.state = now;
        self.publish_table();
        self.publish_results();
    }

    fn kitchen_bases_read(&mut self, bases: Option<HashSet<String>>) {
        if bases == self.kitchen_bases {
            return;
        }
        self.kitchen_bases = bases;
        self.publish_table();
    }

    fn shown_changed(&mut self) {
        let held = matches!(self.kitchen, KitchenState::Ready(_) | KitchenState::Failed);
        if !self.is_shown() && held {
            self.kitchen = KitchenState::Off;
            self.publish_kitchen();
        }
    }

    fn load_kitchen(&mut self) {
        if !matches!(self.kitchen, KitchenState::Off) {
            return;
        }
        let fetch = !paths::kitchen_file().exists() && self.ctx.opts.may_act(self.ctx.id);
        self.kitchen = if fetch {
            KitchenState::Fetching
        } else {
            KitchenState::Loading
        };
        self.publish_kitchen();
        let loaded = self.kitchen_tx.clone();
        task::spawn_blocking(move || {
            if fetch {
                fetch_kitchen_list();
            }
            let kitchen = fs::read_to_string(paths::kitchen_file())
                .ok()
                .map(Kitchen::parse);
            send_if_listening(&loaded, kitchen);
        });
    }

    fn kitchen_loaded(&mut self, loaded: Option<Kitchen>) {
        if let Some(kitchen) = &loaded {
            self.stickers
                .publish(&self.ctx, &self.data, &self.state, kitchen);
        }
        self.kitchen = match loaded {
            Some(_) if !self.is_shown() => KitchenState::Off,
            Some(kitchen) => KitchenState::Ready(kitchen),
            None => KitchenState::Failed,
        };
        self.publish_kitchen();
        if self.query.wants_kitchen() {
            self.publish_results();
        }
    }

    async fn command(&mut self, cmd: Cmd) {
        let Cmd {
            verb, args, reply, ..
        } = cmd;
        match verb.as_str() {
            "topic.open" => self.open_mixes(args["topic"].as_str().unwrap_or_default()),
            "topic.close" => self
                .stickers
                .close(args["topic"].as_str().unwrap_or_default()),
            "emoji.query" => {
                self.query = Query::from_args(&args);
                if self.query.wants_kitchen() {
                    self.load_kitchen();
                }
                self.publish_results();
                reply.ok(json!({}));
            }
            "emoji.suggest" => reply.ok(self.suggestions(args["word"].as_str().unwrap_or(""))),
            "emoji.place" => self.place(&args, reply),
            "emoji.sticker" => self.sticker(&args, reply),
            "emoji.paste_sticker" => self.paste_sticker(&args, reply),
            "emoji.tone" => reply.send(self.set_tone(&args).await),
            "emoji.type" | "emoji.copy" => self.put_out(&verb, &args, reply),
            "emoji.use" => reply.send(self.count_use(&args).await),
            verb if verb.starts_with("emoji.") => {
                let unbuilt = self.ctx.acting().and_then(|()| {
                    Err(CmdError::unavailable(format!(
                        "{verb} isn't built yet (emoji is read-only)"
                    )))
                });
                reply.send(unbuilt);
            }
            other => reply.err(CmdError::unknown(format!("no command {other}"))),
        }
    }

    fn open_mixes(&mut self, topic: &str) {
        let base = stickers::mixes_topic_base(&self.data, topic);
        let rows = match (base, self.kitchen.ready()) {
            (Some(base), Some(kitchen)) => {
                let rows = stickers::mix_rows(&self.data, &self.state, kitchen, base);
                self.ctx.list(topic, rows.clone());
                rows
            }
            (None, _) => {
                self.ctx.list(topic, Vec::new());
                Vec::new()
            }
            (Some(_), None) => {
                self.load_kitchen();
                Vec::new()
            }
        };
        self.stickers.open(topic.to_string(), base, rows);
    }

    fn suggestions(&self, word: &str) -> Value {
        let items: Vec<Value> = self
            .data
            .suggest(word, &self.state, util::now_s())
            .into_iter()
            .map(|found| json!({"id": found.id, "glyph": found.glyph, "name": found.name}))
            .collect();
        json!({"items": items})
    }

    fn place(&self, args: &Value, reply: Reply) {
        let (Some(width), Some(height)) =
            (whole_number(&args["width"]), whole_number(&args["height"]))
        else {
            reply.err(CmdError::bad_request(
                "width, height: the picker's size in px".into(),
            ));
            return;
        };
        let by = if args["typed"].as_bool().unwrap_or(true) {
            OpenedBy::Typing
        } else {
            OpenedBy::Click
        };
        let size = PickerSize { width, height };
        self.ctx
            .spawn(async move { reply.ok(place::ask(size, by).await.json()) });
    }

    fn put_out(&self, verb: &str, args: &Value, reply: Reply) {
        if let Err(denied) = self.ctx.acting() {
            reply.err(denied);
            return;
        }
        let Some(text) = args["text"].as_str().map(String::from) else {
            reply.err(CmdError::bad_request("text: what to type".into()));
            return;
        };
        let typing = verb == "emoji.type";
        self.ctx.spawn(async move {
            let done = if typing {
                output::type_text(&text).await
            } else {
                output::copy(&text).await
            };
            reply.send(
                done.map(|()| json!({}))
                    .map_err(|e| CmdError::new("failed", e.to_string())),
            );
        });
    }

    async fn count_use(&mut self, args: &Value) -> Result<Value, CmdError> {
        self.ctx.acting()?;
        let glyph = args["glyph"]
            .as_str()
            .ok_or_else(|| CmdError::bad_request("glyph: an emoji".into()))?;
        if !self.data.by_base.contains_key(glyph) {
            return Err(CmdError::not_found(format!("no emoji {glyph}")));
        }
        self.state.count_use(glyph, util::now_s());
        save_state(&self.state).await;
        self.publish_results();
        Ok(json!({}))
    }

    fn sticker_file(&mut self, args: &Value) -> Result<StickerFile, CmdError> {
        self.ctx.acting()?;
        let id = args["id"]
            .as_str()
            .ok_or_else(|| CmdError::bad_request("id: a sticker's id (emoji.mixes)".into()))?;
        self.stickers.file(&self.ctx, id.to_string())
    }

    fn sticker(&mut self, args: &Value, reply: Reply) {
        let file_found = match self.sticker_file(args) {
            Ok(file_found) => file_found,
            Err(refused) => {
                reply.err(refused);
                return;
            }
        };
        self.ctx.spawn(async move {
            let found = downloaded(file_found)
                .await
                .map(|file| json!({"path": file.to_string_lossy()}));
            reply.send(found);
        });
    }

    fn paste_sticker(&mut self, args: &Value, reply: Reply) {
        let asked = Instant::now();
        let sticker_use = if args["copy"].as_bool().unwrap_or(false) {
            StickerUse::Copy
        } else {
            StickerUse::Paste
        };
        let file_found = match self.sticker_file(args) {
            Ok(file_found) => file_found,
            Err(refused) => {
                reply.err(refused);
                return;
            }
        };
        self.ctx.spawn(async move {
            let put = match downloaded(file_found).await {
                Ok(file) => output::put_sticker(&file, asked, sticker_use)
                    .await
                    .map(|()| json!({}))
                    .map_err(|e| CmdError::new("failed", e.to_string())),
                Err(failed) => Err(failed),
            };
            reply.send(put);
        });
    }

    async fn set_tone(&mut self, args: &Value) -> Result<Value, CmdError> {
        self.ctx.acting()?;
        let glyph = args["glyph"]
            .as_str()
            .ok_or_else(|| CmdError::bad_request("glyph: an emoji".into()))?;
        let tone = args["tone"]
            .as_i64()
            .filter(|tone| *tone == NO_TONE || data::SKIN_TONES.contains(tone))
            .ok_or_else(|| CmdError::bad_request("tone: 0 (none) to 5".into()))?;
        if !self.data.by_base.contains_key(glyph) {
            return Err(CmdError::not_found(format!("no emoji {glyph}")));
        }
        if tone == NO_TONE {
            self.state.tones.remove(glyph);
        } else {
            self.state.tones.insert(glyph.to_string(), tone);
        }
        save_state(&self.state).await;
        self.publish_table();
        self.publish_results();
        Ok(json!({}))
    }
}
