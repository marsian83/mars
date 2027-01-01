mod acting;
mod address;
mod connections;
mod free_space;
mod holders;
mod mount_helper;
mod row;
mod servers;
mod shares;
mod udisks;
pub mod uri_path;

pub(crate) use address::is_share_address;

use std::collections::BTreeSet;
use std::future;
use std::time::Duration;

use futures_util::StreamExt;
use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::watch;
use tokio::time::Instant;
use zbus::{Connection, MatchRule, MessageStream};

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use crate::options::Profile;
use crate::util::news::News;
use crate::util::objmgr::{self, Update};
use crate::util::{send_if_listening, sleep_until};
use acting::{Asking, Verb};
use address::Address;
use connections::{Ask, Connections};
use free_space::FreeSpace;
use row::Row;
use servers::{Change, RecentServers};

pub struct Drives(pub News);

const FAMILY: &str = "drives.list/*";
const SERVERS: &str = "drives.servers";
const TIMEOUT: &str = "timeout";
const FAILED: &str = "failed";
const MOUNT_TRACKER: &str = "org.gtk.vfs.MountTracker";
const SHARE_SIGNAL_QUEUE: usize = 16;

impl Module for Drives {
    fn id(&self) -> &'static str {
        "drives"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (FAMILY.to_string(), Kind::List),
            (connections::TOPIC.to_string(), Kind::List),
            (SERVERS.to_string(), Kind::List),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (verb != "drives.connect").then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        let file_job_ended = self.0.follow();
        Box::pin(async move { Serving::new(ctx, file_job_ended).run().await })
    }
}

enum Done {
    Free {
        path: String,
        free: Option<u64>,
    },
    Shares(Vec<Row>),
    SharesMoved,
    Asked {
        id: String,
        ask: Ask,
    },
    Ended {
        id: String,
        connected: Option<Address>,
    },
    Servers(Vec<String>),
}

struct Watch {
    system: Connection,
    udisks: UnboundedReceiver<Update>,
    share_changes: Option<MessageStream>,
}

async fn share_changes() -> zbus::Result<MessageStream> {
    let session = Connection::session().await?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(MOUNT_TRACKER)?
        .build();
    MessageStream::for_match_rule(rule, &session, Some(SHARE_SIGNAL_QUEUE)).await
}

async fn started_watch() -> zbus::Result<Watch> {
    let system = objmgr::system_bus().await?;
    let udisks = objmgr::mirror_at(system.clone(), udisks::UDISKS, udisks::UDISKS_ROOT).await?;
    let share_changes = share_changes()
        .await
        .inspect_err(|error| log::info!("drives: no share changes from gvfs: {error}"))
        .ok();
    Ok(Watch {
        system,
        udisks,
        share_changes,
    })
}

enum LocalDrives {
    Waiting,
    Answered(Update),
}

enum Heard {
    Udisks(Option<Update>),
    SharesMoved,
}

async fn next_share_change(changes: Option<&mut MessageStream>) {
    let Some(changes) = changes else {
        return future::pending().await;
    };
    if changes.next().await.is_none() {
        future::pending::<()>().await;
    }
}

async fn heard(watch: Option<&mut Watch>) -> Heard {
    let Some(watch) = watch else {
        return future::pending().await;
    };
    tokio::select! {
        update = watch.udisks.recv() => Heard::Udisks(update),
        () = next_share_change(watch.share_changes.as_mut()) => Heard::SharesMoved,
    }
}

struct Serving {
    ctx: Ctx,
    topics: BTreeSet<String>,
    watch: Option<Watch>,
    local: LocalDrives,
    shares: Vec<Row>,
    free: FreeSpace,
    file_job_ended: watch::Receiver<()>,
    connections: Connections,
    servers: RecentServers,
    done: UnboundedSender<Done>,
    finished: UnboundedReceiver<Done>,
}

impl Serving {
    fn new(ctx: Ctx, file_job_ended: watch::Receiver<()>) -> Serving {
        let (done, finished) = mpsc::unbounded_channel();
        let servers_followed = ctx
            .hub
            .subscribed(SERVERS)
            .expect("the module declares its topics before it runs");
        Serving {
            ctx,
            topics: BTreeSet::new(),
            watch: None,
            local: LocalDrives::Waiting,
            shares: Vec::new(),
            free: FreeSpace::default(),
            file_job_ended,
            connections: Connections::default(),
            servers: RecentServers::new(servers_followed),
            done,
            finished,
        }
    }

    async fn run(mut self) -> anyhow::Result<()> {
        self.publish_connections();
        self.servers_followed();
        loop {
            tokio::select! {
                cmd = self.ctx.cmd() => self.answer(cmd).await,
                heard = heard(self.watch.as_mut()) => match heard {
                    Heard::Udisks(update) => self.udisks_changed(update),
                    Heard::SharesMoved => self.read_shares(),
                },
                Some(done) = self.finished.recv() => self.finished(done),
                changed = self.servers.followed.changed() => {
                    changed?;
                    self.servers_followed();
                }
                Ok(()) = self.file_job_ended.changed() => self.probe_free_space(),
                () = sleep_until(self.free.next_stuck(Instant::now())) => self.publish(),
            }
        }
    }

    async fn answer(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "topic.open" => self.open(&cmd.args).await,
            "topic.close" => self.close(&cmd.args).await,
            "drives.mount" => self.act(cmd, Verb::Mount),
            "drives.unmount" => self.act(cmd, Verb::Unmount),
            "drives.eject" => self.act(cmd, Verb::Eject),
            "drives.connect" => self.connect(cmd),
            "drives.answer" => self.answer_connection(cmd),
            "drives.cancel" => self.cancel_connection(cmd),
            "drives.forget_server" => self.forget_server(cmd),
            "drives.disconnect" => self.disconnect(cmd),
            verb => {
                let refusal = CmdError::unknown(format!("no command {verb}"));
                cmd.reply.err(refusal);
            }
        }
    }

    async fn open(&mut self, args: &Value) {
        let Some(topic) = args["topic"].as_str() else {
            return;
        };
        if self.topics.is_empty() {
            self.watch = started_watch()
                .await
                .inspect_err(|error| log::warn!("drives: no UDisks2 on the system bus: {error}"))
                .ok();
            if self.watch.is_none() {
                self.local = LocalDrives::Answered(None);
            }
            self.read_shares();
        }
        self.topics.insert(topic.to_string());
        self.publish();
    }

    async fn close(&mut self, args: &Value) {
        let Some(topic) = args["topic"].as_str() else {
            return;
        };
        self.topics.remove(topic);
        if !self.topics.is_empty() {
            return;
        }
        self.local = LocalDrives::Waiting;
        self.shares.clear();
        self.free = FreeSpace::default();
        if let Some(watch) = self.watch.take()
            && let Err(error) = watch.system.close().await
        {
            log::debug!("drives: the system bus was closed already: {error}");
        }
    }

    fn udisks_changed(&mut self, update: Option<Update>) {
        let Some(objects) = update else {
            log::warn!("drives: the UDisks2 mirror ended");
            self.watch = None;
            return;
        };
        self.local = LocalDrives::Answered(objects);
        self.probe_free_space();
        self.publish();
    }

    fn probe_free_space(&mut self) {
        let mounted = self
            .local_rows()
            .into_iter()
            .filter_map(|row| row.path)
            .collect();
        self.free.probe(mounted, &self.done);
    }

    fn read_shares(&self) {
        let done = self.done.clone();
        self.ctx.spawn(async move {
            match shares::rows().await {
                Ok(rows) => send_if_listening(&done, Done::Shares(rows)),
                Err(refused) => log::info!("drives: shares not listed: {}", refused.msg),
            }
        });
    }

    fn finished(&mut self, done: Done) {
        match done {
            Done::Free { path, free } => self.free.finished(path, free),
            Done::Shares(rows) => self.shares = rows,
            Done::SharesMoved => {
                if !self.topics.is_empty() {
                    self.read_shares();
                }
                return;
            }
            Done::Asked { id, ask } => {
                self.connections.asked(&id, ask);
                return self.publish_connections();
            }
            Done::Ended { id, connected } => {
                self.connections.ended(&id);
                if let Some(address) = connected {
                    self.change_servers(Change::Remember(address.as_str().to_string()), None);
                }
                return self.publish_connections();
            }
            Done::Servers(servers) => {
                self.servers.learned(servers);
                return self.publish_servers();
            }
        }
        self.publish();
    }

    fn local_rows(&self) -> Vec<Row> {
        match &self.local {
            LocalDrives::Answered(Some(objects)) => udisks::rows(objects),
            LocalDrives::Answered(None) | LocalDrives::Waiting => Vec::new(),
        }
    }

    fn publish(&self) {
        if self.topics.is_empty() || matches!(self.local, LocalDrives::Waiting) {
            return;
        }
        let now = Instant::now();
        let mut rows = self.local_rows();
        for row in &mut rows {
            self.free.fill(row, now);
        }
        rows.extend(self.shares.iter().cloned());
        let rows: Vec<Value> = rows.iter().map(Row::json).collect();
        for topic in &self.topics {
            self.ctx.list(topic, rows.clone());
        }
    }

    fn asking(&self) -> Asking {
        if self.ctx.opts.profile == Profile::Live {
            Asking::Allowed
        } else {
            Asking::Never
        }
    }

    fn act(&self, cmd: Cmd, verb: Verb) {
        if let Err(refused) = self.ctx.acting() {
            return cmd.reply.err(refused);
        }
        let Some(id) = cmd.args["id"].as_str().map(String::from) else {
            return cmd.reply.err(CmdError::bad_request("id is missing".into()));
        };
        let asking = self.asking();
        self.ctx.spawn(async move {
            cmd.reply.send(acting::act(verb, &id, asking).await);
        });
    }

    fn connect(&mut self, cmd: Cmd) {
        if let Err(refused) = self.ctx.acting() {
            return cmd.reply.err(refused);
        }
        let Some(typed) = cmd.args["uri"].as_str() else {
            return cmd
                .reply
                .err(CmdError::bad_request("uri: the server's address".into()));
        };
        let address = match Address::parse(typed) {
            Ok(address) => address,
            Err(refused) => return cmd.reply.err(refused),
        };
        let window = cmd.args["window"].as_str().map(String::from);
        let (id, answers) = self.connections.add(&address, window);
        self.publish_connections();
        let done = self.done.clone();
        self.ctx.spawn(async move {
            let connected =
                connections::connected(id.clone(), address.clone(), done.clone(), answers).await;
            let ended = Done::Ended {
                id,
                connected: connected.is_ok().then_some(address),
            };
            send_if_listening(&done, ended);
            cmd.reply.send(connected.map(|path| json!({"path": path})));
            send_if_listening(&done, Done::SharesMoved);
        });
    }

    fn answer_connection(&mut self, cmd: Cmd) {
        let answered = self.connections.answer(&cmd.args);
        if answered.is_ok() {
            self.publish_connections();
        }
        cmd.reply.send(answered.map(|()| json!({})));
    }

    fn cancel_connection(&mut self, cmd: Cmd) {
        cmd.reply
            .send(self.connections.cancel(&cmd.args).map(|()| json!({})));
    }

    fn publish_connections(&self) {
        self.ctx.list(connections::TOPIC, self.connections.rows());
    }

    fn servers_followed(&mut self) {
        if *self.servers.followed.borrow_and_update() {
            self.change_servers(Change::Read, None);
        } else {
            self.servers.unfollowed();
        }
    }

    fn change_servers(&self, change: Change, reply: Option<Cmd>) {
        let changing = self.servers.change(change, self.done.clone());
        self.ctx.spawn(async move {
            let changed = changing.await;
            if let Err(error) = &changed {
                log::warn!("drives: keeping the recent servers: {error}");
            }
            if let Some(cmd) = reply {
                cmd.reply.send(
                    changed
                        .map(|()| json!({}))
                        .map_err(|error| CmdError::new(FAILED, error.to_string())),
                );
            }
        });
    }

    fn forget_server(&self, cmd: Cmd) {
        let Some(address) = cmd.args["uri"].as_str().map(String::from) else {
            return cmd
                .reply
                .err(CmdError::bad_request("uri: the server's address".into()));
        };
        self.change_servers(Change::Forget(address), Some(cmd));
    }

    fn publish_servers(&self) {
        if let Some(rows) = self.servers.rows() {
            self.ctx.list(SERVERS, rows);
        }
    }

    fn disconnect(&self, cmd: Cmd) {
        if let Err(refused) = self.ctx.acting() {
            return cmd.reply.err(refused);
        }
        let Some(path) = cmd.args["path"].as_str().map(String::from) else {
            return cmd
                .reply
                .err(CmdError::bad_request("path is missing".into()));
        };
        let done = self.done.clone();
        self.ctx.spawn(async move {
            cmd.reply.send(shares::disconnect(&path).await);
            send_if_listening(&done, Done::SharesMoved);
        });
    }
}
