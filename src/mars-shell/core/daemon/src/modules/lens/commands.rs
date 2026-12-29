use std::sync::Arc;

use mars_core_proto::Role;
use serde_json::{Value, json};
use tokio::fs;
use tokio::sync::Semaphore;

use super::acts;
use super::language;
use super::ocr;
use super::picture::{self, Picture};
use super::sections::SectionFinder;
use super::selection::{self, Chosen, Selection};
use super::session::{Lens, Opened, Overlay, Screen, Step, language_name};
use super::shot::{self, Area};
use super::translate;
use crate::mailbox::{Cmd, CmdError};
use crate::util::xdg;

const LARGEST_PICTURE_BYTES: u64 = 64 << 20;
static READING_FILES: Semaphore = Semaphore::const_new(2);

fn number(args: &Value, key: &str) -> Result<f64, CmdError> {
    args.get(key)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .ok_or_else(|| CmdError::bad_request(format!("{key}: a number")))
}

fn text<'args>(args: &'args Value, key: &str) -> Result<&'args str, CmdError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::bad_request(format!("{key}: a string")))
}

fn area_of(args: &Value) -> Result<Area, CmdError> {
    Ok(Area {
        x: number(args, "x")?,
        y: number(args, "y")?,
        w: number(args, "w")?,
        h: number(args, "h")?,
    })
}

fn failed(error: &dyn std::fmt::Display) -> CmdError {
    CmdError::new("failed", error.to_string())
}

fn not_open() -> CmdError {
    CmdError::unavailable("lens isn't open".into())
}

fn nothing_chosen() -> CmdError {
    CmdError::unavailable("nothing is chosen".into())
}

async fn cropped(shot: Arc<shot::Shot>, area: Area) -> Result<Picture, CmdError> {
    tokio::task::spawn_blocking(move || shot.crop(area))
        .await
        .map_err(|e| failed(&e))
}

async fn text_in_file(args: &Value) -> Result<Value, CmdError> {
    let path = text(args, "path")?;
    let _turn = READING_FILES.acquire().await.map_err(|e| failed(&e))?;
    let file = fs::metadata(path).await.map_err(|e| failed(&e))?;
    if !file.is_file() || file.len() > LARGEST_PICTURE_BYTES {
        return Err(CmdError::bad_request(
            "path: a PPM file of at most 64 MB".into(),
        ));
    }
    let bytes = fs::read(path).await.map_err(|e| failed(&e))?;
    let picture = tokio::task::spawn_blocking(move || Picture::from_ppm(bytes))
        .await
        .map_err(|e| failed(&e))?
        .map_err(|e| failed(&e))?;
    let words = ocr::read(Arc::new(picture)).await.map_err(|e| failed(&e))?;
    Ok(json!({"text": ocr::text_of(&words)}))
}

impl Lens {
    pub(super) async fn command(&mut self, cmd: Cmd) {
        if cmd.verb == "lens.read_picture" {
            tokio::spawn(async move { cmd.reply.send(text_in_file(&cmd.args).await) });
            return;
        }
        let answer = match cmd.verb.as_str() {
            "lens.open" if cmd.from.role != Some(Role::Ui) => Err(CmdError::denied(
                "only the shell opens lens: its picture is shown, never handed out".into(),
            )),
            "lens.open" => self.open().await,
            "lens.close" => {
                self.close().await;
                Ok(json!({}))
            }
            "lens.select" => self.select(&cmd.args).await,
            "lens.pick" => self.pick(&cmd.args).await,
            "lens.clear" => self.clear(),
            "lens.section" => self.section(&cmd.args).await,
            "lens.translate" => self.translate(&cmd.args),
            "lens.translate_screen" => self.translate_screen(&cmd.args),
            "lens.language" => self.choose_language(&cmd.args).await,
            verb if verb.starts_with("lens.") => match self.ctx.acting() {
                Ok(()) => self.act(verb, &cmd.args).await,
                Err(denied) => Err(denied),
            },
            other => Err(CmdError::unknown(format!("no command {other}"))),
        };
        cmd.reply.send(answer);
    }

    fn opened(&mut self) -> Result<&mut Opened, CmdError> {
        self.opened.as_mut().ok_or_else(not_open)
    }

    async fn open(&mut self) -> Result<Value, CmdError> {
        self.close().await;
        self.generation += 1;
        fs::create_dir_all(&self.dir)
            .await
            .map_err(|e| failed(&e))?;
        let path = self.dir.join(format!("screen-{}.ppm", self.generation));
        let shot = match shot::take(&self.ctx.hub, &path).await {
            Ok(shot) => Arc::new(shot),
            Err(error) => {
                self.ctx.hub.tell(
                    "notify",
                    "notify.post",
                    json!({"app": "Lens", "summary": "Screen capture failed", "body": error.to_string()}),
                );
                return Err(failed(&error));
            }
        };
        let answer = shot.json();
        self.opened = Some(Opened {
            generation: self.generation,
            shot,
            screen: Screen::Reading,
            codes: Vec::new(),
            selection: None,
            translation: None,
            overlay: Overlay::Off,
            overlay_request: 0,
            finder: None,
            tasks: Vec::new(),
            next_selection: 0,
        });
        self.start_screen_reading();
        self.publish_all();
        Ok(answer)
    }

    async fn close(&mut self) {
        if self.opened.take().is_none() {
            return;
        }
        fs::remove_dir_all(&self.dir).await.ok();
        self.publish_all();
    }

    fn new_selection_id(&mut self) -> Result<(u64, Arc<shot::Shot>), CmdError> {
        let opened = self.opened()?;
        opened.next_selection += 1;
        opened.translation = None;
        Ok((opened.next_selection, Arc::clone(&opened.shot)))
    }

    async fn select(&mut self, args: &Value) -> Result<Value, CmdError> {
        let area = area_of(args)?;
        let (id, shot) = self.new_selection_id()?;
        let thumb = self.dir.join(format!("thumb-{id}.png"));
        let picture = cropped(shot, area).await?;
        let opened = self.opened()?;
        let known: Vec<_> = match &opened.screen {
            Screen::Read { words, .. } => words
                .iter()
                .filter(|w| selection::inside(area, w.centre_x(), w.centre_y()))
                .cloned()
                .collect(),
            Screen::Reading | Screen::Failed(_) => Vec::new(),
        };
        let codes = opened
            .codes
            .iter()
            .filter(|c| selection::inside(area, c.bounds.centre_x(), c.bounds.centre_y()))
            .map(|c| c.text.clone())
            .collect();
        let chosen = Chosen {
            id,
            picture,
            thumb: thumb.clone(),
        };
        let chosen = Selection::of_area(chosen, &known, codes);
        let picture = Arc::clone(&chosen.picture);
        opened.selection = Some(chosen);
        self.start_area_reading(id, &picture, thumb);
        self.publish();
        Ok(json!({}))
    }

    async fn pick(&mut self, args: &Value) -> Result<Value, CmdError> {
        let first = picture::whole(number(args, "first")?);
        let last = picture::whole(number(args, "last")?);
        let Some(Screen::Read { words, .. }) = self.opened.as_ref().map(|o| &o.screen) else {
            return Err(CmdError::unavailable("the screen isn't read yet".into()));
        };
        let (first, last) = (first.min(last), first.max(last));
        let chosen = words
            .get(first..=last)
            .ok_or_else(|| CmdError::not_found(format!("no words {first}..{last}")))?
            .to_vec();
        let (id, shot) = self.new_selection_id()?;
        let area = selection::words_area(&shot, &chosen);
        let thumb = self.dir.join(format!("thumb-{id}.png"));
        let picture = cropped(shot, area).await?;
        let picked = Chosen {
            id,
            picture,
            thumb: thumb.clone(),
        };
        let picked = Selection::of_words(picked, &chosen);
        let picture = Arc::clone(&picked.picture);
        self.opened()?.selection = Some(picked);
        self.start_thumbnail(id, &picture, thumb);
        self.publish();
        Ok(json!({}))
    }

    fn clear(&mut self) -> Result<Value, CmdError> {
        let opened = self.opened()?;
        opened.selection = None;
        opened.translation = None;
        self.publish();
        Ok(json!({}))
    }

    async fn section(&mut self, args: &Value) -> Result<Value, CmdError> {
        let (x, y) = (number(args, "x")?, number(args, "y")?);
        let opened = self.opened()?;
        let shot = Arc::clone(&opened.shot);
        let words = match &opened.screen {
            Screen::Read { words, .. } => Arc::clone(words),
            Screen::Reading | Screen::Failed(_) => Arc::from(Vec::new()),
        };
        let finder = opened.finder.clone();
        let (finder, found) = tokio::task::spawn_blocking(move || {
            let finder = finder.unwrap_or_else(|| {
                Arc::new(SectionFinder::new(&shot.picture, shot.width, shot.height))
            });
            let found = finder.find(x, y, &words);
            (finder, found)
        })
        .await
        .map_err(|e| failed(&e))?;
        self.opened()?.finder = Some(finder);
        Ok(json!({ "box": found.map(|a| json!([a.x, a.y, a.w, a.h])) }))
    }

    fn translate(&mut self, args: &Value) -> Result<Value, CmdError> {
        let words = text(args, "text")?.to_string();
        let language = text(args, "language")?.to_string();
        let steps = self.steps.clone();
        let opened = self.opened.as_mut().ok_or_else(not_open)?;
        let id = opened.selection.as_ref().ok_or_else(nothing_chosen)?.id;
        opened.translation = Some(json!({"state": "working", "meta": "translating…"}));
        let generation = opened.generation;
        opened.keep(self.ctx.spawn(async move {
            let answer = translation_answer(&words, &language).await;
            steps
                .send(Step::Translated {
                    generation,
                    id,
                    answer,
                })
                .ok();
        }));
        self.publish();
        Ok(json!({}))
    }

    fn translate_screen(&mut self, args: &Value) -> Result<Value, CmdError> {
        let language = args.get("language").and_then(Value::as_str);
        let opened = self.opened()?;
        if let Some(language) = language {
            self.start_screen_translation(language.to_string());
        } else {
            opened.overlay_request += 1;
            opened.overlay = Overlay::Off;
        }
        self.publish_overlay();
        Ok(json!({}))
    }

    async fn choose_language(&mut self, args: &Value) -> Result<Value, CmdError> {
        let code = text(args, "code")?;
        if !language::known(code) {
            return Err(CmdError::bad_request(format!("no language {code}")));
        }
        self.language = code.to_string();
        self.publish();
        language::save(code).await.map_err(|e| failed(&e))?;
        Ok(json!({}))
    }

    async fn act(&mut self, verb: &str, args: &Value) -> Result<Value, CmdError> {
        match verb {
            "lens.copy" => acts::copy_text(text(args, "text")?)
                .await
                .map_err(|e| failed(&e))?,
            "lens.search" => self.open_uri(&acts::search_url(text(args, "text")?)),
            "lens.open_link" => self.open_uri(text(args, "url")?),
            "lens.copy_image" => acts::copy_image(self.chosen()?)
                .await
                .map_err(|e| failed(&e))?,
            "lens.image_search" => {
                let page = acts::image_search_page(self.chosen()?)
                    .await
                    .map_err(|e| failed(&e))?;
                self.open_uri(&format!("file://{}", page.display()));
                self.ctx.spawn(async move {
                    tokio::time::sleep(acts::KEEP_UPLOAD_PAGE).await;
                    fs::remove_file(page).await.ok();
                });
            }
            "lens.save" => {
                let path = acts::save(self.chosen()?).await.map_err(|e| failed(&e))?;
                let body = xdg::tilde(&path);
                self.ctx.hub.tell(
                    "notify",
                    "notify.post",
                    json!({"app": "Lens", "summary": "Saved selection", "body": body}),
                );
            }
            other => return Err(CmdError::unknown(format!("no command {other}"))),
        }
        Ok(json!({}))
    }

    fn chosen(&mut self) -> Result<Arc<Picture>, CmdError> {
        let opened = self.opened()?;
        let chosen = opened.selection.as_ref().ok_or_else(nothing_chosen)?;
        Ok(Arc::clone(&chosen.picture))
    }

    fn open_uri(&self, uri: &str) {
        self.ctx
            .hub
            .tell("spawn", "spawn.open", json!({ "uri": uri }));
    }
}

async fn translation_answer(words: &str, language: &str) -> Value {
    let name = language_name(language);
    match translate::translate(words, language).await {
        Err(error) => {
            json!({"state": "failed", "meta": "translation failed", "text": error.to_string()})
        }
        Ok(found) if found.same_language || translate::same_text(&found.text, words) => json!({
            "state": "same",
            "meta": format!("already in {name}"),
            "text": format!("This is already in {name}. Pick another language with the → {name} button or ⇧T."),
        }),
        Ok(found) => json!({
            "state": "done",
            "meta": format!("{} → {}", found.source, found.target),
            "text": found.text,
        }),
    }
}
