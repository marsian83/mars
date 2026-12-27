mod app_downloads;
mod counting;
mod disks;
mod drive;
mod last_counts;
mod page;
mod private_file;
mod removing;
mod row_order;
mod taking;
mod telling;
mod warnings;

use mars_core_proto::Kind;
use serde_json::{Value, json};

use crate::args;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::beat::Beat;
use crate::util::helper_child::Request;
use crate::util::trash_news::TrashNews;
use page::Page;
use warnings::Warnings;

const TOPIC_OPEN: &str = "topic.open";
const TOPIC_CLOSE: &str = "topic.close";
const COUNT: &str = "storage.count";
const LOOK: &str = "storage.look";
const REMOVE: &str = "storage.remove";
const NOTE_CLOSED: &str = "storage.note_closed";

pub struct Storage {
    beat: Beat,
    trash_news: TrashNews,
}

impl Storage {
    #[must_use]
    pub fn new(beat: Beat, trash_news: TrashNews) -> Storage {
        Storage { beat, trash_news }
    }
}

impl Module for Storage {
    fn id(&self) -> &'static str {
        "storage"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (page::DISK.to_string(), Kind::State),
            (drive::DRIVE.to_string(), Kind::State),
            (page::ROW_LIST.to_string(), Kind::List),
            (removing::REMOVING.to_string(), Kind::List),
            (format!("{}/*", page::INSIDE), Kind::List),
        ]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        let mut beats = self.beat.follow();
        let mut trash_news = self.trash_news.follow();
        Box::pin(async move {
            let mut warnings = Warnings::remembered(ctx.clone()).await?;
            let mut page = Page::new(ctx.clone());
            let watched = |topic| {
                let followed = ctx.hub.subscribed(topic);
                followed.expect("the module declares its topics before it runs")
            };
            let mut followed = watched(page::DISK);
            let mut drive_followed = watched(drive::DRIVE);
            drive_followed.mark_changed();
            loop {
                page.is_followed(*followed.borrow_and_update());
                tokio::select! {
                    changed = followed.changed() => changed?,
                    changed = drive_followed.changed() => {
                        changed?;
                        if *drive_followed.borrow_and_update() {
                            let told = drive::told(&warnings);
                            let told = page.keeps_up_during(&mut followed, told).await?;
                            ctx.state(drive::DRIVE, told);
                        }
                    }
                    () = page.next() => {}
                    Ok(()) = trash_news.changed() => page.count_quietly(),
                    () = beats.next() => {
                        page.keeps_up_during(&mut followed, warnings.look_if_due()).await?;
                    }
                    cmd = ctx.cmd() => match cmd.verb.as_str() {
                        TOPIC_OPEN | TOPIC_CLOSE => {
                            let topic = args::lenient_text(&cmd.args, "topic").unwrap_or_default();
                            page.row_is_open(topic, cmd.verb == TOPIC_OPEN);
                        }
                        COUNT => {
                            page.count_again();
                            cmd.reply.ok(json!({}));
                        }
                        REMOVE => cmd.reply.send(page.removes(&cmd.args)),
                        _ => {
                            let answered = answer(&ctx, &mut warnings, cmd);
                            page.keeps_up_during(&mut followed, answered).await?;
                        }
                    },
                }
            }
        })
    }
}

#[must_use]
pub fn helps_with(op: &str) -> bool {
    [page::COUNT_OP, removing::REMOVE_OP].contains(&op)
}

pub fn help(request: Request) {
    if request.op == removing::REMOVE_OP {
        taking::take(request);
    } else {
        telling::count(request);
    }
}

async fn answer(ctx: &Ctx, warnings: &mut Warnings, cmd: Cmd) -> anyhow::Result<()> {
    let key = args::lenient_text(&cmd.args, "key").unwrap_or_default();
    match cmd.verb.as_str() {
        LOOK => warnings.look_now().await?,
        NOTE_CLOSED if cmd.from.role.is_some() => {
            let error = CmdError::denied(format!("{NOTE_CLOSED} is core's own"));
            cmd.reply.err(error);
            return Ok(());
        }
        NOTE_CLOSED => {
            if args::lenient_text(&cmd.args, "answer").is_some() {
                let (module, verb, args) = warnings.where_a_click_goes(key);
                ctx.hub.tell(module, verb, args);
            }
            warnings.note_closed(key).await?;
        }
        verb => {
            let error = CmdError::unknown(format!("no command {verb}"));
            cmd.reply.err(error);
            return Ok(());
        }
    }
    cmd.reply.ok(json!({}));
    Ok(())
}
