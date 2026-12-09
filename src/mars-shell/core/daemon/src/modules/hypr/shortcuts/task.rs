use std::fmt::Display;
use std::io;
use std::mem;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::fs;
use tokio::sync::mpsc;
use tokio::task::{self, JoinSet};

use super::LayoutNames;
use super::answers;
use super::ask::{Ask, Edit};
use super::keymap::Keymap;
use super::rules::Rules;
use super::store::{Mine, Unreadable};
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::module::Ctx;
use crate::modules::arrangement::files::written_if_changed;
use crate::modules::hypr::bindings;
use crate::modules::hypr::bindings::{Group, Registry};
use crate::modules::hypr::key_combo::Combo;
use crate::modules::hypr::socket;
use crate::modules::input::layout_switch_combos;
use crate::modules::theme::settings_file;

const TOML_FILE: &str = "shortcuts.toml";
const LUA_FILE: &str = "shortcuts.lua";
const BROKEN_SUFFIX: &str = "broken";
const APPLY: &str = "mars_apply_shortcuts";
const APPLY_WITHIN: Duration = Duration::from_secs(1);
const APPLIED: &str = "ok";
const NOT_DEFINED_YET: &str = "attempt to call a nil value";
const LUA_ERROR_PREFIX: &str = "error: ";
const PROBLEM_PREFIX: &str = "Shortcuts: ";
const OPTION_TEXT: &str = "str";
const OPTION_NOT_SET: &str = "[[EMPTY]]";
const KB_RULES: &str = "input:kb_rules";
const KB_MODEL: &str = "input:kb_model";
const KB_LAYOUT: &str = "input:kb_layout";
const KB_VARIANT: &str = "input:kb_variant";
const KB_OPTIONS: &str = "input:kb_options";
const COPILOT_ESCAPE: &str =
    "return ((mars_copilot_key and mars_copilot_key.escape or ''):gsub('%s', ''))";

pub(crate) struct Shortcuts {
    asks: mpsc::UnboundedSender<Asked>,
}

struct Asked {
    ask: Ask,
    reply: Reply,
}

impl Shortcuts {
    pub(crate) fn started(tasks: &mut JoinSet<()>, ctx: &Ctx) -> Shortcuts {
        let (asks, waiting) = mpsc::unbounded_channel();
        let owner = Owner {
            files: Files::of_user(),
            acting: ctx.acting().is_ok(),
            set_aside: false,
        };
        tasks.spawn(owning(waiting, owner));
        Shortcuts { asks }
    }

    pub(crate) fn answer(&self, ctx: &Ctx, cmd: Cmd) {
        let ask = match permitted(ctx, Ask::of(&cmd.verb, &cmd.args)) {
            Ok(ask) => ask,
            Err(refused) => {
                cmd.reply.err(refused);
                return;
            }
        };
        let asked = Asked {
            ask,
            reply: cmd.reply,
        };
        if let Err(closed) = self.asks.send(asked) {
            let refusal = CmdError::unavailable("shortcuts are starting again".into());
            closed.0.reply.err(refusal);
        }
    }
}

fn permitted(ctx: &Ctx, ask: Result<Ask, CmdError>) -> Result<Ask, CmdError> {
    let ask = ask?;
    if matches!(ask, Ask::Edit(_)) {
        ctx.acting()?;
    }
    Ok(ask)
}

struct Files {
    toml: PathBuf,
    lua: PathBuf,
}

impl Files {
    fn of_user() -> Files {
        let settings = settings_file::settings_path();
        Files {
            toml: settings.with_file_name(TOML_FILE),
            lua: settings.with_file_name(LUA_FILE),
        }
    }

    fn broken(&self) -> PathBuf {
        self.toml.with_extension(format!("toml.{BROKEN_SUFFIX}"))
    }

    fn toml_of(&self, mine: &Mine) -> Written {
        Written {
            path: self.toml.clone(),
            text: mine.toml(),
        }
    }

    fn lua_of(&self, mine: &Mine) -> Written {
        Written {
            path: self.lua.clone(),
            text: mine.lua(),
        }
    }

    async fn put_aside(&self) {
        if let Err(error) = fs::rename(&self.toml, self.broken()).await {
            log::warn!("shortcuts: setting {} aside: {error}", self.toml.display());
        }
        match written(vec![self.lua_of(&Mine::default())]).await {
            Ok(_) => applied_or_logged().await,
            Err(error) => log::warn!("shortcuts: {}", error.msg),
        }
    }
}

struct Owner {
    files: Files,
    acting: bool,
    set_aside: bool,
}

async fn owning(mut asks: mpsc::UnboundedReceiver<Asked>, mut owner: Owner) {
    if owner.acting {
        owner.start().await;
    }
    while let Some(asked) = asks.recv().await {
        let answer = owner.answer(asked.ask).await;
        asked.reply.send(answer);
    }
}

#[derive(Debug)]
enum Saved {
    Nothing,
    Mine(Mine),
    Broken(Unreadable),
}

fn saved_of(read: io::Result<String>) -> io::Result<Saved> {
    match read {
        Ok(text) => Ok(Mine::parsed(&text).map_or_else(Saved::Broken, Saved::Mine)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Saved::Nothing),
        Err(error) => Err(error),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Applied {
    Now,
    AtNextReload,
    WithProblem(String),
}

impl Applied {
    fn of(answer: &str) -> Result<Applied, CmdError> {
        if answer == APPLIED {
            return Ok(Applied::Now);
        }
        if answer.contains(NOT_DEFINED_YET) && answer.contains(APPLY) {
            return Ok(Applied::AtNextReload);
        }
        let raised = answer.strip_prefix(LUA_ERROR_PREFIX).unwrap_or(answer);
        if raised.starts_with(PROBLEM_PREFIX) {
            return Ok(Applied::WithProblem(raised.to_string()));
        }
        Err(hyprland_failed(&answer))
    }

    fn problem(self) -> Option<String> {
        match self {
            Applied::WithProblem(problem) => Some(problem),
            Applied::Now | Applied::AtNextReload => None,
        }
    }
}

#[derive(Default)]
struct Done {
    added: Option<String>,
    problem: Option<String>,
}

fn reply(groups: &[Group], set_aside: bool, done: Done) -> Value {
    let mut reply = json!({ "groups": groups, "set_aside": set_aside });
    if let Some(id) = done.added {
        reply["id"] = id.into();
    }
    if let Some(problem) = done.problem {
        reply["problem"] = problem.into();
    }
    reply
}

fn hyprland_failed(error: &dyn Display) -> CmdError {
    CmdError::new("failed", format!("Hyprland: {error}"))
}

fn apply_unanswered(error: &io::Error) -> CmdError {
    if error.kind() == io::ErrorKind::TimedOut {
        let within = APPLY_WITHIN.as_secs();
        return hyprland_failed(&format_args!("no answer within {within} s"));
    }
    hyprland_failed(&format_args!("can't be reached ({error})"))
}

#[must_use]
fn rendered_at_start(saved: Option<Mine>, lua_exists: bool) -> Option<Mine> {
    saved.or_else(|| lua_exists.then(Mine::default))
}

impl Owner {
    async fn answer(&mut self, ask: Ask) -> Result<Value, CmdError> {
        match ask {
            Ask::Bindings => self.bindings().await,
            Ask::Name { id, chord } => {
                let (registry, names) = tokio::try_join!(read_registry(), layout_names())?;
                judged(&registry, &names, |rules| {
                    answers::named(&registry, rules, id.as_deref(), chord)
                })
                .await
            }
            Ask::Edit(edit) => self.edited(edit).await,
        }
    }

    async fn bindings(&mut self) -> Result<Value, CmdError> {
        let mine = self.mine().await?;
        let registry = read_registry().await?;
        let groups = bindings::groups(&registry, &mine);
        Ok(self.replied(&groups, Done::default()))
    }

    async fn edited(&mut self, edit: Edit) -> Result<Value, CmdError> {
        let mut mine = self.mine().await?;
        let (registry, names) = tokio::try_join!(read_registry(), layout_names())?;
        let added = judged(&registry, &names, |rules| {
            let added = answers::edited(edit, &mut mine, &registry, rules)?;
            answers::respell(&mut mine, rules);
            Ok(added)
        })
        .await?;
        if let Some(field) = mine.outside_limits() {
            return Err(CmdError::bad_request(format!(
                "This change can't be saved: {field} would be past what Hyprland reads."
            )));
        }
        written(vec![self.files.toml_of(&mine), self.files.lua_of(&mine)]).await?;
        let problem = applied().await?.problem();
        let registry = read_registry().await?;
        let groups = bindings::groups(&registry, &mine);
        Ok(self.replied(&groups, Done { added, problem }))
    }

    fn replied(&mut self, groups: &[Group], done: Done) -> Value {
        reply(groups, mem::take(&mut self.set_aside), done)
    }

    async fn mine(&mut self) -> Result<Mine, CmdError> {
        let saved = self.saved().await.map_err(|error| {
            CmdError::new("failed", format!("{}: {error}", self.files.toml.display()))
        })?;
        Ok(saved.unwrap_or_default())
    }

    async fn saved(&mut self) -> io::Result<Option<Mine>> {
        match saved_of(fs::read_to_string(&self.files.toml).await)? {
            Saved::Nothing => Ok(None),
            Saved::Mine(mine) => Ok(Some(mine)),
            Saved::Broken(unreadable) => {
                self.found_broken(&unreadable).await;
                Ok(None)
            }
        }
    }

    async fn found_broken(&mut self, unreadable: &Unreadable) {
        log::warn!("shortcuts: {}: {unreadable}", self.files.toml.display());
        self.set_aside = true;
        if self.acting {
            self.files.put_aside().await;
        }
    }

    async fn start(&mut self) {
        let saved = match self.saved().await {
            Ok(saved) => saved,
            Err(error) => {
                log::warn!("shortcuts: {}: {error}", self.files.toml.display());
                return;
            }
        };
        let lua_exists = fs::try_exists(&self.files.lua).await.unwrap_or_default();
        let Some(read) = rendered_at_start(saved, lua_exists) else {
            return;
        };
        let mine = respelled_if_hyprland_answers(read.clone()).await;
        let mut files = vec![self.files.lua_of(&mine)];
        if mine != read {
            files.push(self.files.toml_of(&mine));
        }
        match written(files).await {
            Ok(true) => applied_or_logged().await,
            Ok(false) => {}
            Err(error) => log::warn!("shortcuts: {}", error.msg),
        }
    }
}

struct Written {
    path: PathBuf,
    text: String,
}

async fn written(files: Vec<Written>) -> Result<bool, CmdError> {
    task::spawn_blocking(move || {
        let mut changed = false;
        for file in &files {
            changed |= written_if_changed(&file.path, &file.text).map_err(|error| {
                CmdError::new("failed", format!("{}: {error}", file.path.display()))
            })?;
        }
        Ok(changed)
    })
    .await
    .map_err(|error| CmdError::new("internal", error.to_string()))?
}

async fn applied() -> Result<Applied, CmdError> {
    let answer = socket::eval_within(&format!("{APPLY}()"), APPLY_WITHIN)
        .await
        .map_err(|error| apply_unanswered(&error))?;
    Applied::of(&answer)
}

async fn applied_or_logged() {
    match applied().await {
        Ok(Applied::Now | Applied::AtNextReload) => {}
        Ok(Applied::WithProblem(problem)) => log::warn!("{problem}"),
        Err(error) => log::warn!("shortcuts: {}", error.msg),
    }
}

async fn respelled_if_hyprland_answers(mut mine: Mine) -> Mine {
    let Ok((registry, names)) = tokio::try_join!(read_registry(), layout_names()) else {
        return mine;
    };
    let respelled = judged(&registry, &names, |rules| {
        answers::respell(&mut mine, rules);
        Ok(())
    })
    .await;
    if let Err(error) = respelled {
        log::warn!("shortcuts: {}", error.msg);
    }
    mine
}

async fn read_registry() -> Result<Registry, CmdError> {
    bindings::registry()
        .await
        .map_err(|error| hyprland_failed(&error))
}

async fn option_text(name: &str) -> Result<String, CmdError> {
    let answer = socket::query(&format!("getoption {name}"))
        .await
        .map_err(|error| hyprland_failed(&error))?;
    answer
        .get(OPTION_TEXT)
        .and_then(Value::as_str)
        .map(|text| if text == OPTION_NOT_SET { "" } else { text })
        .map(str::to_string)
        .ok_or_else(|| hyprland_failed(&format!("{name} has no text")))
}

async fn layout_names() -> Result<LayoutNames, CmdError> {
    let (rules, model, layout, variant, options) = tokio::try_join!(
        option_text(KB_RULES),
        option_text(KB_MODEL),
        option_text(KB_LAYOUT),
        option_text(KB_VARIANT),
        option_text(KB_OPTIONS)
    )?;
    Ok(LayoutNames {
        rules,
        model,
        layout,
        variant,
        options,
    })
}

async fn copilot_escape() -> Option<String> {
    socket::lua_returned(COPILOT_ESCAPE)
        .await
        .ok()
        .filter(|escape| Combo::parsed(escape).is_some())
}

async fn judged<T>(
    registry: &Registry,
    names: &LayoutNames,
    judge: impl FnOnce(&Rules<'_>) -> Result<T, CmdError>,
) -> Result<T, CmdError> {
    let escape = copilot_escape().await;
    let keymap = Keymap::of(names).ok_or_else(|| {
        CmdError::new(
            "failed",
            format!("the keyboard layout \"{}\" can't be read", names.layout),
        )
    })?;
    let rules = Rules::new(
        registry,
        &keymap,
        layout_switch_combos(&names.options),
        escape.as_deref(),
    );
    judge(&rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprlands_answer_to_apply_says_whether_it_took() {
        assert_eq!(Applied::of("ok").unwrap(), Applied::Now);
        let old_config = "error: [string \"return mars_apply_shortcuts();\"]:1: attempt to call a \
                          nil value (global 'mars_apply_shortcuts')";
        assert_eq!(Applied::of(old_config).unwrap(), Applied::AtNextReload);
        let problem = "Shortcuts: SUPER+q is held by Close window";
        assert_eq!(
            Applied::of(&format!("error: {problem}")).unwrap(),
            Applied::WithProblem(problem.into())
        );
        let other = Applied::of("error: no such function").unwrap_err();
        assert_eq!(
            (other.code, other.msg.as_str()),
            ("failed", "Hyprland: error: no such function")
        );
    }

    #[test]
    fn a_nil_call_inside_apply_is_a_failure_not_an_old_config() {
        let inside = "shortcuts.lua:120: attempt to call a nil value (field 'remove')";
        assert!(Applied::of(inside).is_err());
    }

    #[test]
    fn a_missing_file_is_nothing_and_a_broken_one_is_set_aside() {
        let missing = io::Error::from(io::ErrorKind::NotFound);
        assert!(matches!(saved_of(Err(missing)), Ok(Saved::Nothing)));
        assert!(matches!(
            saved_of(Ok("[keys".into())),
            Ok(Saved::Broken(Unreadable::Toml(_)))
        ));
        assert!(matches!(
            saved_of(Ok("keys = 3".into())),
            Ok(Saved::Broken(Unreadable::Shape(_)))
        ));
        let Ok(Saved::Mine(mine)) = saved_of(Ok("[modifiers]\n\"workspace.go\" = \"ALT\"".into()))
        else {
            panic!("a good file is read");
        };
        assert_eq!(mine.modifiers["workspace.go"], "ALT");
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(saved_of(Err(denied)).is_err());
    }

    #[test]
    fn start_renders_the_saved_file_or_empties_a_lua_left_without_one() {
        let mut saved = Mine::default();
        saved.set_keys("window.close", vec!["SUPER+q".into()]);
        assert_eq!(
            rendered_at_start(Some(saved.clone()), false),
            Some(saved.clone())
        );
        assert_eq!(rendered_at_start(Some(saved.clone()), true), Some(saved));
        assert_eq!(rendered_at_start(None, true), Some(Mine::default()));
        assert_eq!(rendered_at_start(None, false), None);
    }

    #[test]
    fn set_aside_is_told_once() {
        let mut owner = Owner {
            files: Files {
                toml: PathBuf::new(),
                lua: PathBuf::new(),
            },
            acting: false,
            set_aside: true,
        };
        assert_eq!(owner.replied(&[], Done::default())["set_aside"], true);
        assert_eq!(owner.replied(&[], Done::default())["set_aside"], false);
    }

    #[test]
    fn an_apply_hyprland_doesnt_answer_reads_as_a_sentence() {
        let late = apply_unanswered(&io::Error::new(io::ErrorKind::TimedOut, "eval: no answer"));
        assert_eq!(late.msg, "Hyprland: no answer within 1 s");
        let gone = apply_unanswered(&io::Error::new(io::ErrorKind::NotFound, "not in Hyprland"));
        assert_eq!(gone.msg, "Hyprland: can't be reached (not in Hyprland)");
    }

    #[test]
    fn the_reply_carries_set_aside_and_only_what_happened() {
        assert_eq!(
            reply(&[], true, Done::default()),
            json!({"groups": [], "set_aside": true})
        );
        let done = Done {
            added: Some("mine.2".into()),
            problem: Some("Shortcuts: one".into()),
        };
        assert_eq!(
            reply(&[], false, done),
            json!({"groups": [], "set_aside": false, "id": "mine.2", "problem": "Shortcuts: one"})
        );
    }
}
