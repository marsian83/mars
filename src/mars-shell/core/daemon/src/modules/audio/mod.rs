#[cfg(test)]
mod app_tests;
mod cbrt;
mod effects;
mod endpoints;
#[cfg(test)]
mod goldens;
mod in_use;
mod mixer;
mod pod;
mod pw;
mod tool;
mod view;
mod wire;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::task::{self, JoinError};
use tokio::time::{self, Instant};

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::theme::trial::SettingsFiles;
use crate::util;
use crate::util::desktop::{self, AppIndex};
use effects::{Defaults, Tuner};
use endpoints::Endpoint;
use in_use::InUseWatch;
use mixer::Mixer;
use view::Status;

const LINKED_DEVICES_SOUND: &str = "link.sound";
const SAME_SOUND_CHOSEN: &str = "audio.same_sound";
const RETRY_AFTER_FAILED_CONNECT: Duration = Duration::from_secs(5);
const RECONNECT_AFTER_LOST: Duration = Duration::from_secs(1);
const LIST_TOPICS: [&str; 4] = [
    "audio.sinks",
    "audio.sources",
    "audio.streams",
    "audio.recording",
];

pub struct Audio;

impl Module for Audio {
    fn id(&self) -> &'static str {
        "audio"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("audio".into(), Kind::State),
            ("audio.sinks".into(), Kind::List),
            ("audio.sources".into(), Kind::List),
            ("audio.streams".into(), Kind::List),
            ("audio.recording".into(), Kind::List),
            ("audio.effects".into(), Kind::State),
            (in_use::TOPIC.into(), Kind::State),
        ]
    }

    fn latest_key(&self, verb: &str, args: &Value) -> Option<String> {
        if effects::is_effects_verb(verb) {
            return Some(format!("{verb} {} {}", args["device"], args["path"]));
        }
        Some(verb.to_string())
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { run(ctx).await })
    }
}

fn publish_not_ready(ctx: &Ctx, status: Status) {
    ctx.state("audio", view::state(&endpoints::Read::default(), status));
    for topic in LIST_TOPICS {
        ctx.list(topic, Vec::new());
    }
    ctx.state(in_use::TOPIC, in_use::nothing_in_use());
}

fn stream_icons(apps: &AppIndex, stream: &Endpoint) -> Vec<String> {
    let label = stream.label.to_lowercase();
    let names: Vec<&str> = [stream.icon_name.as_str(), stream.app_id.as_str(), &label]
        .into_iter()
        .filter(|n| !n.is_empty())
        .collect();
    let mut icons: Vec<String> = names.iter().map(ToString::to_string).collect();
    let desktop_icon = names
        .iter()
        .find_map(|name| apps.app_for(name).and_then(|app| app.icon));
    if let Some(icon) = desktop_icon
        && !icons.contains(&icon)
    {
        icons.push(icon);
    }
    icons
}

fn named_as_linked_devices(ctx: &Ctx, devices: &mut [Endpoint]) {
    let Some(linked) = ctx.hub.get(LINKED_DEVICES_SOUND) else {
        return;
    };
    for device in devices {
        if let Some(name) = linked["nodes"][&device.name]["name"]
            .as_str()
            .filter(|name| !name.is_empty())
        {
            device.label = name.to_string();
        }
    }
}

fn publish(ctx: &Ctx, read: &mut endpoints::Read, in_use: &InUseWatch) {
    named_as_linked_devices(ctx, &mut read.sinks);
    named_as_linked_devices(ctx, &mut read.sources);
    ctx.list("audio.sinks", view::devices(&read.sinks, read.default_sink));
    ctx.list(
        "audio.sources",
        view::devices(&read.sources, read.default_source),
    );
    let apps = desktop::installed_apps();
    let icons = |e: &Endpoint| stream_icons(&apps, e);
    ctx.list("audio.streams", view::streams(&read.streams, &icons));
    let mut recordings = view::streams(&read.recordings, &icons);
    for row in &mut recordings {
        let node = row["node"]
            .as_u64()
            .and_then(|node| u32::try_from(node).ok());
        if let Some(site) = node.and_then(|node| in_use.site_reading(node)) {
            row["site"] = json!(site);
            row["title"] = json!(site);
        }
    }
    ctx.list("audio.recording", recordings);
    ctx.state("audio", view::state(read, Status::Ready));
}

fn reply_while_missing(ctx: &Ctx, cmd: Cmd) {
    let result = match cmd.verb.as_str() {
        SAME_SOUND_CHOSEN => Ok(json!({})),
        verb if mixer::is_mixer_verb(verb) || effects::is_effects_verb(verb) => ctx
            .acting()
            .and_then(|()| Err(CmdError::unavailable("PipeWire isn't there".into()))),
        other => Err(CmdError::unknown(format!("no command {other}"))),
    };
    cmd.reply.send(result);
}

async fn same_sound_follows(tuner: &mut Tuner, files: &SettingsFiles) -> Result<(), JoinError> {
    let files = files.clone();
    match task::spawn_blocking(move || files.read_in_effect()).await? {
        Ok(settings) => tuner.play_same_sound(settings.accessibility.same_sound),
        Err(error) => log::warn!("audio: the same sound in both ears stays as it is: {error}"),
    }
    Ok(())
}

struct Connected<'a> {
    reader: &'a mut pw::Reader,
    mixer: Mixer,
    tuner: &'a mut Tuner,
    in_use: InUseWatch,
    default_source: Option<u32>,
    choices: &'a SettingsFiles,
}

impl Connected<'_> {
    fn publish(&mut self, ctx: &Ctx) -> endpoints::Read {
        let mut read = self.mixer.read(&self.reader.model);
        publish(ctx, &mut read, &self.in_use);
        self.default_source = read.default_source;
        self.publish_in_use(ctx);
        read
    }

    fn microphones_muted(&self) -> bool {
        let model = &self.reader.model;
        let microphones = self.in_use.microphones(model, self.default_source);
        in_use::all_muted(&microphones, |node| self.mixer.muted(model, node))
    }

    fn publish_in_use(&self, ctx: &Ctx) {
        let view = self.in_use.view(self.microphones_muted());
        ctx.state(in_use::TOPIC, view);
    }

    async fn mute_microphones(&mut self, args: &Value) -> Result<Value, CmdError> {
        let model = &self.reader.model;
        let mut microphones = self.in_use.microphones(model, self.default_source);
        microphones.extend(self.default_source);
        microphones.sort_unstable();
        microphones.dedup();
        self.mixer.mute_all(&microphones, args).await
    }

    fn in_use_expired(&mut self, ctx: &Ctx) {
        self.in_use.expire();
        self.publish_in_use(ctx);
    }

    async fn follow_defaults(&mut self, ctx: &Ctx, read: &endpoints::Read) {
        if ctx.acting().is_ok() {
            let defaults = Defaults {
                output: name_of(&read.sinks, read.default_sink),
                input: name_of(&read.sources, read.default_source),
            };
            self.tuner.follow(defaults, &self.reader.model).await;
        }
        let devices: Vec<&Endpoint> = read.sinks.iter().chain(&read.sources).collect();
        let effects = self.tuner.state(&devices, &self.reader.model);
        ctx.state("audio.effects", effects);
    }

    async fn publish_and_follow(&mut self, ctx: &Ctx) {
        let read = self.publish(ctx);
        self.follow_defaults(ctx, &read).await;
    }

    async fn follow_same_sound(&mut self, ctx: &Ctx) -> Result<Value, CmdError> {
        same_sound_follows(self.tuner, self.choices)
            .await
            .map_err(|error| CmdError::new("internal", error.to_string()))?;
        self.publish_and_follow(ctx).await;
        Ok(json!({}))
    }

    async fn lower_to_loudest(&mut self, verb: &str, args: &Value) {
        let loud_turned_off = args.get("loud").and_then(Value::as_bool) == Some(false);
        if verb != "audio.effects.output" || !loud_turned_off {
            return;
        }
        let Some(device) = args.get("device").and_then(Value::as_str) else {
            return;
        };
        let loudest = self.tuner.loudest(device);
        if let Err(e) = self.mixer.cap(&self.reader.model, device, loudest).await {
            log::warn!("audio: lowering {device} to {loudest}: {}", e.msg);
        }
    }

    async fn reply(&mut self, ctx: &Ctx, cmd: Cmd) {
        if cmd.verb == SAME_SOUND_CHOSEN {
            let answer = self.follow_same_sound(ctx).await;
            return cmd.reply.send(answer);
        }
        let effects = effects::is_effects_verb(&cmd.verb);
        if !(mixer::is_mixer_verb(&cmd.verb) || effects) {
            return reply_while_missing(ctx, cmd);
        }
        if let Err(denied) = ctx.acting() {
            return cmd.reply.err(denied);
        }
        if effects {
            let answer = self
                .tuner
                .command(&cmd.verb, &cmd.args, &self.reader.model)
                .await
                .map(|()| json!({}));
            if answer.is_ok() {
                self.lower_to_loudest(&cmd.verb, &cmd.args).await;
                self.publish_and_follow(ctx).await;
            }
            return cmd.reply.send(answer);
        }
        let answer = if cmd.verb == mixer::MUTE_MICROPHONES {
            self.mute_microphones(&cmd.args).await
        } else {
            let tuner = &*self.tuner;
            self.mixer
                .command(&cmd.verb, &cmd.args, &self.reader.model, |device| {
                    tuner.loudest(device)
                })
                .await
        };
        if answer.is_ok() {
            self.publish(ctx);
        }
        cmd.reply.send(answer);
    }
}

fn name_of(items: &[Endpoint], default: Option<u32>) -> Option<&str> {
    items
        .iter()
        .find(|e| Some(e.id) == default)
        .map(|e| e.name.as_str())
}

async fn run(ctx: Ctx) -> anyhow::Result<()> {
    let mut tuner = Tuner::load();
    let choices = SettingsFiles::of(&ctx.opts.dir);
    loop {
        publish_not_ready(&ctx, Status::Connecting);
        let mut reader = match pw::Reader::connect().await {
            Ok(reader) => reader,
            Err(e) => {
                log::info!(
                    "no PipeWire ({}): {e}; trying again in {} s",
                    pw::socket_path().display(),
                    RETRY_AFTER_FAILED_CONNECT.as_secs()
                );
                publish_not_ready(&ctx, Status::Missing);
                wait(&ctx, RETRY_AFTER_FAILED_CONNECT).await;
                continue;
            }
        };
        same_sound_follows(&mut tuner, &choices).await?;
        let mut connected = Connected {
            reader: &mut reader,
            mixer: Mixer::default(),
            tuner: &mut tuner,
            in_use: InUseWatch::default(),
            default_source: None,
            choices: &choices,
        };
        let lost_because = read_until_lost(&ctx, &mut connected).await;
        log::info!(
            "PipeWire went away ({lost_because}); connecting again in {} s",
            RECONNECT_AFTER_LOST.as_secs()
        );
        publish_not_ready(&ctx, Status::Missing);
        wait(&ctx, RECONNECT_AFTER_LOST).await;
    }
}

async fn read_until_lost(ctx: &Ctx, connected: &mut Connected<'_>) -> std::io::Error {
    let mut was_ready = false;
    let mut linked_devices = ctx.hub.follow(&[LINKED_DEVICES_SOUND]);
    loop {
        let in_use_expires_at = connected.in_use.next_deadline();
        tokio::select! {
            _ = linked_devices.changed_topics(), if was_ready => {
                connected.publish(ctx);
            }
            step = connected.reader.step() => match step {
                Ok(changed) => {
                    let ready = connected.reader.ready();
                    if ready {
                        connected.in_use.follow(&connected.reader.model);
                    }
                    if ready && (changed || !was_ready) {
                        connected.publish_and_follow(ctx).await;
                    } else if ready {
                        connected.publish_in_use(ctx);
                    }
                    was_ready = ready;
                }
                Err(e) => return e,
            },
            cmd = ctx.cmd(), if connected.reader.ready() => connected.reply(ctx, cmd).await,
            () = util::sleep_until(connected.mixer.settles_at()) => {
                connected.publish(ctx);
            }
            () = util::sleep_until(connected.tuner.retires_at()) => {
                connected.publish_and_follow(ctx).await;
            }
            () = connected.in_use.found() => {
                connected.publish(ctx);
            }
            () = util::sleep_until(in_use_expires_at) => connected.in_use_expired(ctx),
        }
    }
}

async fn wait(ctx: &Ctx, duration: Duration) {
    let end = Instant::now() + duration;
    loop {
        tokio::select! {
            () = time::sleep_until(end) => return,
            cmd = ctx.cmd() => reply_while_missing(ctx, cmd),
        }
    }
}
