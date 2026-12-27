use std::path::Path;

use serde_json::{Value, json};
use tokio::sync::watch;

use super::applying::{applied, letters_of, written};
use super::catalog::{self, NamedLayout, RULES_LIST};
use super::copilot_key::{CopilotKey, CopilotWatch};
use super::devices::Attached;
use super::hotplug::Hotplug;
use super::hyprland::{
    Part, devices, run_again, settings_asks_for_copilot_key, stop_watching_keys, watch_keys,
};
use super::shared_layout::{SharedLayout, Since};
use super::shown_key::ShownKey;
use super::state::publish;
use super::{COPILOT_PRESS, HYPRLAND_RELOADED, KEY_SHOWN, LAYOUT_SWITCHED, TOPIC};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::modules::hypr::socket;
use crate::modules::theme::settings_file::{Entry, INPUT_NUMBER_PAD, InputSetting};
use crate::modules::theme::trial::SettingsFiles;

pub(super) struct Runner {
    ctx: Ctx,
    files: SettingsFiles,
    followed: watch::Receiver<bool>,
    copilot_press_asked: watch::Receiver<bool>,
    hotplug: Hotplug,
    attached: Option<Attached>,
    shared_layout: SharedLayout,
    watching_keys: bool,
    copilot_watch: Option<CopilotWatch>,
}

impl Runner {
    pub(super) async fn start(ctx: Ctx) -> Runner {
        let followed = |topic| {
            ctx.hub
                .subscribed(topic)
                .expect("the module declares its topics before it runs")
        };
        let mut runner = Runner {
            files: SettingsFiles::of(&ctx.opts.dir),
            followed: followed(TOPIC),
            copilot_press_asked: followed(COPILOT_PRESS),
            hotplug: Hotplug::watching(),
            attached: Attached::read().await,
            shared_layout: SharedLayout::default(),
            watching_keys: true,
            copilot_watch: None,
            ctx,
        };
        runner.catch_up().await;
        runner.layouts_together(Since::ByHand).await;
        runner
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        loop {
            tokio::select! {
                changed = self.followed.changed() => {
                    changed?;
                    self.catch_up().await;
                }
                changed = self.copilot_press_asked.changed() => {
                    changed?;
                    self.tell_whether_settings_asks().await;
                }
                () = self.hotplug.changed() => self.devices_changed().await,
                cmd = self.ctx.cmd() => self.command(cmd).await,
            }
        }
    }

    async fn command(&mut self, cmd: Cmd) {
        let from_core = cmd.from.role.is_none();
        let done = match cmd.verb.as_str() {
            "input.set" => self.set(&cmd.args).await,
            "input.layouts" => read_catalog()
                .await
                .map(|layouts| json!({ "layouts": layouts })),
            "input.letters" => letters_of(&cmd.args).await,
            HYPRLAND_RELOADED if from_core => {
                self.catch_up().await;
                Ok(json!({}))
            }
            LAYOUT_SWITCHED if from_core => {
                self.layouts_together(Since::ByHand).await;
                Ok(json!({}))
            }
            KEY_SHOWN if from_core => {
                self.key_shown(cmd.args["key"].as_str().unwrap_or_default())
                    .await;
                Ok(json!({}))
            }
            verb => Err(CmdError::unknown(format!("no command {verb}"))),
        };
        cmd.reply.send(done);
    }

    async fn set(&mut self, args: &Value) -> Result<Value, CmdError> {
        self.ctx.acting()?;
        let stored = self.stored().await;
        let done = applied(&self.files, self.attached.as_ref(), &stored, args).await;
        self.layouts_together(Since::KeymapSetAgain).await;
        self.publish_if_followed().await;
        done.map(|()| json!({}))
    }

    async fn stored(&self) -> InputSetting {
        let files = self.files.clone();
        tokio::task::spawn_blocking(move || files.in_effect_or_default().input)
            .await
            .unwrap_or_default()
    }

    async fn publish_if_followed(&self) {
        if *self.followed.borrow() {
            publish(
                &self.ctx,
                self.attached.as_ref(),
                &self.stored().await,
                self.copilot_watch,
            )
            .await;
        }
    }

    async fn catch_up(&mut self) {
        let followed = *self.followed.borrow_and_update();
        self.watch_keys_while(followed).await;
        if *self.copilot_press_asked.borrow() {
            self.tell_whether_settings_asks().await;
        }
        self.publish_if_followed().await;
    }

    async fn watch_keys_while(&mut self, followed: bool) {
        let nothing_to_stop = !followed && !self.watching_keys;
        if nothing_to_stop || self.ctx.acting().is_err() {
            return;
        }
        let told = if followed {
            watch_keys().await
        } else {
            stop_watching_keys().await
        };
        if let Err(error) = &told {
            log::debug!("input: the key watch: {error}");
        }
        self.watching_keys = followed || told.is_err();
        self.copilot_watch = (followed && told.is_ok()).then_some(CopilotWatch::Listening);
    }

    async fn tell_whether_settings_asks(&mut self) {
        let asks = *self.copilot_press_asked.borrow_and_update();
        if !self.watching_keys || self.ctx.acting().is_err() {
            return;
        }
        if let Err(error) = settings_asks_for_copilot_key(asks).await {
            log::debug!("input: whether Settings asks for the Copilot key: {error}");
        }
    }

    async fn devices_changed(&mut self) {
        let before = std::mem::replace(&mut self.attached, Attached::read().await);
        self.layouts_together(Since::ByHand).await;
        if self.attached == before {
            return;
        }
        let touchpads = |attached: &Option<Attached>| {
            attached
                .as_ref()
                .map(|attached| attached.touchpads.clone())
                .unwrap_or_default()
        };
        if self.ctx.acting().is_ok()
            && touchpads(&self.attached) != touchpads(&before)
            && let Err(error) = run_again(&[Part::Touchpads]).await
        {
            log::warn!("input: the touchpad's own speed: {}", error.msg);
        }
        self.publish_if_followed().await;
    }

    async fn layouts_together(&mut self, since: Since) {
        if self.ctx.acting().is_err() {
            return;
        }
        let Ok(devices) = devices().await else {
            return;
        };
        let attached = self.attached.as_ref();
        let is_typed_on = |name: &str| {
            attached.is_some_and(|attached| attached.keyboards.iter().any(|one| one.is(name)))
        };
        let switches = self
            .shared_layout
            .switches_after(since, &devices, is_typed_on);
        for switch in switches {
            match socket::switch_keyboard_layout(&switch.keyboard, switch.index).await {
                Ok(()) => self.shared_layout.switched(&switch),
                Err(error) => log::warn!("input: the layout of {}: {error}", switch.keyboard),
            }
        }
    }

    async fn key_shown(&mut self, said: &str) {
        if self.ctx.acting().is_err() {
            return;
        }
        let kept = match ShownKey::heard(said) {
            Some(ShownKey::NumberPad { keyboard }) => self.number_pad_shown(&keyboard).await,
            Some(ShownKey::Copilot { record }) => copilot_shown(record).await,
            Some(ShownKey::SlowCopilot) => Ok(self.slow_copilot_shown()),
            None => return,
        };
        match kept {
            Ok(true) => self.publish_if_followed().await,
            Ok(false) => {}
            Err(error) => log::warn!("input: a key that showed itself: {}", error.msg),
        }
    }

    fn slow_copilot_shown(&mut self) -> bool {
        let listening = self.copilot_watch == Some(CopilotWatch::Listening);
        if listening {
            self.copilot_watch = Some(CopilotWatch::TooSlow);
        }
        listening
    }

    async fn number_pad_shown(&self, keyboard: &str) -> Result<bool, CmdError> {
        let built_in = self
            .attached
            .as_ref()
            .is_some_and(|attached| attached.is_built_in(keyboard));
        if !built_in || self.stored().await.number_pad {
            return Ok(false);
        }
        written(&self.files, vec![(INPUT_NUMBER_PAD, Entry::Flag(true))]).await?;
        Ok(true)
    }
}

async fn copilot_shown(record: String) -> Result<bool, CmdError> {
    if CopilotKey::recorded().await.is_some() {
        return Ok(false);
    }
    tokio::task::spawn_blocking(move || CopilotKey::record(&record))
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    run_again(&[Part::CopilotKey]).await?;
    Ok(true)
}

async fn read_catalog() -> Result<Vec<NamedLayout>, CmdError> {
    tokio::task::spawn_blocking(|| catalog::catalog(Path::new(RULES_LIST)))
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| CmdError::new("failed", format!("{RULES_LIST}: {error}")))
}
