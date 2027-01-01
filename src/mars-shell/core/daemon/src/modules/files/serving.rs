mod archives;
mod picking;
mod recents;
mod renamings;
mod tables;

use std::collections::HashMap;
use std::fmt::Display;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::archive::unlocked::Unlocked;
use super::archive::{self, Archives};
use super::commands;
use super::details;
use super::filter::FilterName;
use super::folders::{FolderPart, FolderView, Folders, Publishing};
use super::memory::{CHOICES_TOPIC, Memory, SortedIn};
use super::mime::MimeDb;
use super::pages;
use super::picks::Picks;
use super::places::Mode;
use super::renaming::ShownPlans;
use super::search::{OpenSearches, Search, Searched};
use super::special::SpecialDirsCache;
use super::templates;
use super::{Done, answered, failed};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::fileops::mounts::FILE_SYSTEM_LIMIT;
use crate::options::Profile;
use crate::util::arrivals::ArrivalBoard;
use crate::util::sleep_until;
use crate::util::wire_path::path_from_text;
use recents::Recents;
use renamings::{Renaming, is_renaming};
use tables::MemoryWrites;

const NO_UI_FOR: Duration = Duration::from_secs(10);
const NO_UI_FOR_IN_TESTS: Duration = Duration::from_secs(1);
const DROP_TABLES_AFTER: Duration = Duration::from_secs(30);

pub(super) struct Serving {
    ctx: Ctx,
    folders: Folders,
    archives: Archives,
    recents: HashMap<String, Recents>,
    searches: OpenSearches,
    renamings: HashMap<String, Renaming>,
    shown_plans: ShownPlans,
    picks: Picks,
    jobs: JoinSet<Done>,
    mime: Option<Arc<MimeDb>>,
    memory: Option<Memory>,
    memory_writes: MemoryWrites,
    renders: pages::Renders,
    drop_tables_at: Option<Instant>,
    arrivals: ArrivalBoard,
    arrivals_changed: watch::Receiver<()>,
    special_dirs: SpecialDirsCache,
}

fn topic_args(topic: &str) -> Vec<String> {
    mars_core_proto::topic::split(topic)
        .map(|(_, args)| args)
        .unwrap_or_default()
}

impl Serving {
    pub(super) fn new(
        ctx: Ctx,
        arrivals: ArrivalBoard,
        unlocked: Unlocked,
        shown_plans: ShownPlans,
    ) -> Serving {
        let no_ui_for = if ctx.opts.profile == Profile::Test {
            NO_UI_FOR_IN_TESTS
        } else {
            NO_UI_FOR
        };
        let picks = Picks::new(ctx.hub.clone(), ctx.id, no_ui_for);
        Serving {
            folders: Folders::default(),
            archives: Archives::new(
                archive::password::Prompter {
                    hub: ctx.hub.clone(),
                    owner: ctx.id,
                },
                archive::unpack::CopyRoots::of(&ctx.opts),
                unlocked,
            ),
            recents: HashMap::new(),
            searches: OpenSearches::default(),
            renamings: HashMap::new(),
            shown_plans,
            picks,
            jobs: JoinSet::new(),
            mime: None,
            memory: None,
            memory_writes: MemoryWrites::default(),
            renders: pages::Renders::default(),
            drop_tables_at: None,
            arrivals_changed: arrivals.subscribe(),
            special_dirs: SpecialDirsCache::default(),
            arrivals,
            ctx,
        }
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        loop {
            let give_up_at = self.picks.give_up_at();
            tokio::select! {
                cmd = self.ctx.cmd() => self.answer(cmd).await,
                events = self.folders.events() => self.folders.note_events(events?),
                () = sleep_until(self.folders.flush_at()) => {
                    let mime = self.mime().await;
                    self.folders.flush(&mut self.jobs, &mime);
                    for (archive, happened) in self.folders.take_touched_archives() {
                        self.archives.reread(&archive, happened, &mut self.jobs);
                    }
                    self.forget_stale_copies();
                }
                Some(done) = self.jobs.join_next(), if !self.jobs.is_empty() => match done {
                    Ok(done) => self.finished(done).await,
                    Err(lost) if !lost.is_cancelled() => log::warn!("files: a job failed: {lost}"),
                    Err(_) => {}
                },
                Ok(()) = self.arrivals_changed.changed() => self.publish_arrivals(),
                () = self.picks.ui_changed() => self.picks.note_ui(),
                () = sleep_until(give_up_at) => self.picks.give_up(),
                () = sleep_until(self.drop_tables_at) => self.drop_tables(),
                () = sleep_until(self.searches.forget_names_at()) => self.searches.forget_names(),
                () = sleep_until(self.folders.forget_left_at()) => {
                    self.folders.forget_left_before(Instant::now());
                }
            }
            self.settle_idle();
        }
    }

    fn in_use(&self) -> bool {
        !(self.folders.is_empty()
            && self.recents.is_empty()
            && self.searches.is_empty()
            && !self.renamings.values().any(Renaming::followed)
            && self.picks.is_empty()
            && !self.memory_writes.writing)
    }

    fn settle_idle(&mut self) {
        let droppable_memory = self.memory.is_some() && !self.memory_writes.only_in_memory();
        let holds_tables = self.mime.is_some() || droppable_memory;
        if self.in_use() || !holds_tables {
            self.drop_tables_at = None;
        } else {
            self.drop_tables_at
                .get_or_insert_with(|| Instant::now() + DROP_TABLES_AFTER);
        }
    }

    fn publish_folder(&mut self, path: &Path) {
        self.publishing(|folders, with| folders.publish_folder(path, with));
    }

    fn publish_arrivals(&mut self) {
        self.publishing(Folders::publish_arrivals);
    }

    fn publish_places(&mut self) {
        self.publishing(|folders, with| folders.publish_places(with));
    }

    fn publishing(&mut self, publish: impl FnOnce(&mut Folders, &Publishing)) {
        let (Some(mime), Some(memory)) = (&self.mime, &self.memory) else {
            return;
        };
        let picks = &self.picks;
        let filter = |name: &FilterName| picks.row_filter(name);
        publish(
            &mut self.folders,
            &Publishing {
                ctx: &self.ctx,
                mime,
                memory,
                filter: &filter,
                arrivals: &self.arrivals,
                special: self.special_dirs.current(),
            },
        );
    }

    async fn part_landed(&mut self, landed: FolderPart) {
        let mime = self.mime().await;
        if let Some(path) = self.folders.part_landed(landed, &mut self.jobs, &mime) {
            self.publish_folder(&path);
        }
    }

    async fn finished(&mut self, done: Done) {
        match done {
            Done::Listed {
                path,
                generation,
                listing,
                facts,
            } => {
                if self.folders.listed(&path, generation, listing, facts) {
                    self.publish_folder(&path);
                }
            }
            Done::Part(landed) => self.part_landed(landed).await,
            Done::Changed {
                path,
                generation,
                entries,
                facts,
            } => {
                if self.folders.changed(&path, generation, entries, facts) {
                    self.publish_folder(&path);
                }
            }
            Done::NamesLost { path, generation } => self.folders.names_lost(&path, generation),
            Done::InArchive {
                path,
                generation,
                inside,
            } => self.follow_into_archive(path, generation, inside).await,
            Done::ArchiveStep {
                archive,
                generation,
                step,
            } => self.archive_stepped(archive, generation, step).await,
            Done::Unpacked {
                path,
                reply,
                result,
            } => self.unpack_finished(path, reply, result),
            Done::Sidebar { topic, value } => {
                if self.folders.is_sidebar(&topic) {
                    self.ctx.state(&topic, value);
                }
            }
            Done::Templates { read, listed } => self.publish_templates(read, listed),
            Done::LocalRecents { topic, found } => self.local_recents_found(&topic, found).await,
            Done::DeviceRecents { topic, found } => self.device_recents_found(&topic, found).await,
            Done::Pick(done) => self.pick_finished(*done).await,
            Done::Paged {
                client,
                asked,
                result,
            } => self.renders.finished(client, asked, result),
            Done::MemorySaved(written) => self.memory_saved(written),
            Done::Finished => {}
        }
    }

    async fn answer(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "topic.open" => self.open_topic(&cmd.args).await,
            "topic.close" => self.close_topic(&cmd.args),
            "files.pick" => self.start_pick(cmd).await,
            "files.pick_cancel" => self.cancel_pick(cmd),
            "prompt.answer" if self.asks_for_password(&cmd) => self.answer_password(cmd).await,
            "prompt.cancel" if self.asks_for_password(&cmd) => self.cancel_password(cmd),
            "prompt.answer" => self.answer_pick(cmd).await,
            "prompt.cancel" => self.end_pick_unanswered(cmd).await,
            "files.view" | "files.order" | "files.hidden" | "files.preview" => {
                self.remember_choice(cmd).await;
            }
            "files.check_name" => self.answer_blocking(cmd, commands::check_name),
            "files.resolve" => self.answer_blocking(cmd, commands::resolve),
            "files.details" => self.answer_about(cmd, details::details).await,
            "files.peek" => self.answer_peek(cmd).await,
            "files.page" => self.answer_page(cmd).await,
            "files.unpack" => self.answer_unpack(cmd).await,
            "files.renaming_set" => self.set_renaming(cmd).await,
            "files.rename" | "files.pin" | "files.unpin" => self.act(cmd),
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    fn answer_blocking(&mut self, cmd: Cmd, answer: fn(&Value) -> Result<Value, CmdError>) {
        let Cmd { args, reply, .. } = cmd;
        self.jobs
            .spawn_blocking(move || answered(reply, answer(&args)));
    }

    async fn answer_about<E: Display + 'static>(
        &mut self,
        cmd: Cmd,
        about: fn(&Path, &MimeDb) -> Result<Value, E>,
    ) {
        let mime = self.mime().await;
        let Cmd { args, reply, .. } = cmd;
        self.jobs.spawn_blocking(move || {
            let answer = commands::absolute(&args, "path")
                .and_then(|path| about(&path, &mime).map_err(|error| failed(&error)));
            answered(reply, answer)
        });
    }

    async fn answer_peek(&mut self, cmd: Cmd) {
        let mime = self.mime().await;
        let Cmd { args, reply, .. } = cmd;
        self.jobs.spawn_blocking(move || {
            let answer = commands::absolute(&args, "path").and_then(|path| {
                let whole = match args.get("whole") {
                    None | Some(Value::Null) => false,
                    Some(asked) => asked
                        .as_bool()
                        .ok_or_else(|| CmdError::bad_request("whole: a bool".into()))?,
                };
                details::peek(&path, whole, &mime).map_err(|error| failed(&error))
            });
            answered(reply, answer)
        });
    }

    async fn answer_page(&mut self, cmd: Cmd) {
        let mime = self.mime().await;
        let Cmd {
            args, reply, from, ..
        } = cmd;
        match commands::absolute(&args, "path") {
            Ok(pdf) => {
                let ask = pages::PageAsk {
                    client: from.client,
                    pdf,
                    reply,
                };
                self.renders.start(ask, mime, &mut self.jobs);
            }
            Err(error) => reply.err(error),
        }
    }

    fn act(&mut self, cmd: Cmd) {
        if let Err(refusal) = self.ctx.acting() {
            return cmd.reply.err(refusal);
        }
        let answer: fn(&Value) -> Result<Value, CmdError> = match cmd.short() {
            "rename" => commands::rename,
            "pin" => commands::pin,
            "unpin" => commands::unpin,
            _ => {
                let unknown = CmdError::unknown(format!("no command {}", cmd.verb));
                return cmd.reply.err(unknown);
            }
        };
        self.answer_blocking(cmd, answer);
    }

    async fn remember_choice(&mut self, cmd: Cmd) {
        let args = &cmd.args;
        let short = cmd.short().to_string();
        let memory = self.memory().await;
        let chosen = match short.as_str() {
            "view" => match (args["path"].as_str(), args["view"].as_str()) {
                (Some(path), Some(view @ ("list" | "grid" | "columns"))) => {
                    memory.set_view(path, view);
                    Ok(())
                }
                _ => Err("path and view: list, grid or columns"),
            },
            "order" => chosen_order(args).map(|(by, order)| memory.set_order(by, order)),
            "preview" => chosen_shown(args).map(|shown| memory.set_preview_shown(shown)),
            _ => chosen_shown(args).map(|shown| memory.set_hidden_shown(shown)),
        };
        let hidden_shown = memory.hidden_shown();
        if let Err(why) = chosen {
            return cmd.reply.err(CmdError::bad_request(why.into()));
        }
        self.searches.show_hidden(hidden_shown, &mut self.jobs);
        self.save_memory();
        self.publish_places();
        self.publish_choices().await;
        cmd.reply.ok(json!({}));
    }

    async fn open_topic(&mut self, args: &Value) {
        let topic = args["topic"].as_str().unwrap_or_default().to_string();
        if topic == CHOICES_TOPIC {
            return self.publish_choices().await;
        }
        let family = topic
            .split_once('/')
            .map_or(topic.as_str(), |(family, _)| family)
            .to_string();
        let parts = topic_args(&topic);
        let mime = self.mime().await;
        let recent = self.memory().await.recent_folders();
        self.folders.set_recent_folders(recent, &mut self.jobs);
        let opened = match (family.as_str(), parts.as_slice()) {
            ("files.places", [mode]) => mode
                .parse::<Mode>()
                .map(|mode| self.folders.open_sidebar(&topic, mode, &mut self.jobs)),
            ("files.place", [path]) if path_from_text(path).is_absolute() => {
                self.folders
                    .open_place(&topic, path_from_text(path), &mut self.jobs, &mime);
                Ok(())
            }
            ("files.folder", [order, hidden, filter, path])
                if path_from_text(path).is_absolute() =>
            {
                folder_view(order, hidden, filter, path)
                    .map(|view| self.folders.open_view(&topic, view, &mut self.jobs, &mime))
            }
            (family, [id]) if is_renaming(family) => {
                self.follow_renaming(family, id).await;
                Ok(())
            }
            (templates::FAMILY, _) if topic == templates::TOPIC => {
                self.folders
                    .follow_templates(templates::folder(), &mut self.jobs);
                Ok(())
            }
            ("files.recent", [filter]) => filter
                .parse()
                .map(|filter| self.open_recents(&topic, filter, &mime)),
            ("files.search", [filter, path, query]) if path_from_text(path).is_absolute() => {
                self.open_search(&topic, [filter, path, query], &mime)
            }
            ("files.search", [filter, path]) if path_from_text(path).is_absolute() => {
                self.open_search(&topic, [filter, path, ""], &mime)
            }
            _ => Err(()),
        };
        let shows_a_folder = family == "files.folder" || family == "files.place";
        if let (Ok(()), true, Some(path)) = (&opened, shows_a_folder, parts.last()) {
            self.publish_folder(&path_from_text(path));
        }
        if opened.is_err() {
            self.publish_nothing_to_show(&topic, &family);
        }
    }

    fn publish_nothing_to_show(&self, topic: &str, family: &str) {
        log::info!("files: {topic} names nothing to show");
        if matches!(
            family,
            "files.places" | "files.place" | "files.choices" | templates::FAMILY
        ) {
            self.ctx.state(topic, json!({"error": "failed"}));
        } else {
            self.ctx.list(topic, Vec::new());
        }
    }

    fn open_search(
        &mut self,
        topic: &str,
        [filter, path, query]: [&str; 3],
        mime: &Arc<MimeDb>,
    ) -> Result<(), ()> {
        let hidden_shown = self.memory.as_ref().is_some_and(Memory::hidden_shown);
        filter.parse().map(|filter: FilterName| {
            let root = path_from_text(path);
            let search = Search {
                topic: topic.to_string(),
                root: root.clone(),
                query: query.trim().to_string(),
                filter: self.picks.row_filter(&filter),
                mime: Arc::clone(mime),
                hub: self.ctx.hub.clone(),
            };
            let searched = Searched { root, hidden_shown };
            self.searches
                .open(searched, Arc::new(search), &mut self.jobs);
        })
    }

    fn publish_templates(&self, read: u64, listed: Value) {
        if self.folders.templates_read_is_latest(read) {
            self.ctx.state(templates::TOPIC, listed);
        }
    }

    fn close_topic(&mut self, args: &Value) {
        let topic = args["topic"].as_str().unwrap_or_default();
        self.recents.remove(topic);
        self.searches.close(topic);
        let family = topic.split_once('/').map_or(topic, |(family, _)| family);
        if let (true, [id]) = (is_renaming(family), topic_args(topic).as_slice()) {
            self.leave_renaming(family, id);
        }
        if topic == templates::TOPIC {
            self.folders.leave_templates();
        }
        self.folders.close(topic);
        self.drop_closed_archives();
    }
}

fn chosen_order(args: &Value) -> Result<(SortedIn, &str), &'static str> {
    let by = args["by"]
        .as_str()
        .and_then(|by| by.parse::<SortedIn>().ok())
        .ok_or("by: picker or explorer")?;
    let order = args["order"]
        .as_str()
        .filter(|order| order.parse::<super::order::Order>().is_ok())
        .ok_or("order: name, modified, size or kind, -desc for descending")?;
    Ok((by, order))
}

fn chosen_shown(args: &Value) -> Result<bool, &'static str> {
    args["shown"].as_bool().ok_or("shown: a bool")
}

fn folder_view(order: &str, hidden: &str, filter: &str, path: &str) -> Result<FolderView, ()> {
    let hidden_shown = match hidden {
        "shown" => true,
        "hidden" => false,
        _ => return Err(()),
    };
    Ok(FolderView {
        order: order.parse()?,
        hidden_shown,
        filter: filter.parse()?,
        path: path_from_text(path),
    })
}

async fn within_limit<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::time::timeout(FILE_SYSTEM_LIMIT, tokio::task::spawn_blocking(work))
        .await
        .ok()
        .and_then(Result::ok)
}
