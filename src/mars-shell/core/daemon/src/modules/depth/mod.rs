mod model_store;
mod online;

use std::path::PathBuf;
use std::time::Duration;

use mars_core_proto::Kind;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::select;
use tokio::time;

use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use crate::modules::activity;
use model_store::{ModelStore, OnDisk};

pub const MODULE: &str = "depth";
pub const TOPIC: &str = "depth";
const SWITCHED: &str = "depth.switched";
const FIRST_RETRY: Duration = Duration::from_mins(1);
const LAST_RETRY: Duration = Duration::from_hours(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelState {
    Off,
    Missing,
    Downloading,
    Offline,
    Failed,
    Ready,
}

#[must_use]
pub fn published_model_state(hub: &Hub) -> Option<ModelState> {
    let topic = hub.get(TOPIC)?;
    ModelState::deserialize(topic.get("model")?).ok()
}

#[must_use]
pub fn model_file() -> PathBuf {
    ModelStore::in_state_folder().model_file()
}

pub struct Depth;

impl Module for Depth {
    fn id(&self) -> &'static str {
        MODULE
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let store = ModelStore::in_state_folder();
            if ctx.acting().is_err() {
                let seen = seen_state(&ctx, &store);
                return ctx.observe_only(TOPIC, state_value(seen)).await;
            }
            keep_model(&ctx, &store).await;
            Ok(())
        })
    }
}

fn seen_state(ctx: &Ctx, store: &ModelStore) -> ModelState {
    if activity::module_switched_off(ctx.id) {
        ModelState::Off
    } else if store.has_model() {
        ModelState::Ready
    } else {
        ModelState::Missing
    }
}

async fn keep_model(ctx: &Ctx, store: &ModelStore) {
    let mut retry_in = FIRST_RETRY;
    loop {
        if activity::module_switched_off(ctx.id) {
            if let Err(error) = store.noted_unused().await {
                log::warn!("noting the depth model unused: {error}");
            }
            retry_in = FIRST_RETRY;
            publish(ctx, ModelState::Off);
            next_switch(ctx).await;
            continue;
        }
        match store.noted_used().await {
            Ok(OnDisk::Present) => {
                publish(ctx, ModelState::Ready);
                next_switch(ctx).await;
                continue;
            }
            Ok(OnDisk::Missing) => {}
            Err(error) => {
                log::warn!("noting the depth model used: {error}");
                publish(ctx, ModelState::Failed);
                next_switch(ctx).await;
                continue;
            }
        }
        publish(ctx, ModelState::Downloading);
        let fetched = select! {
            fetched = store.fetched() => fetched,
            () = next_switch(ctx) => continue,
        };
        let Err(error) = fetched else {
            continue;
        };
        if error.is_offline() {
            publish(ctx, ModelState::Offline);
        } else {
            log::warn!("the depth model: {error}");
            publish(ctx, ModelState::Failed);
        }
        if !error.may_pass() {
            next_switch(ctx).await;
            continue;
        }
        select! {
            () = online::came_online() => {}
            () = time::sleep(retry_in) => retry_in = (retry_in * 2).min(LAST_RETRY),
            () = next_switch(ctx) => {}
        }
    }
}

async fn next_switch(ctx: &Ctx) {
    loop {
        let cmd = ctx.cmd().await;
        if cmd.verb == SWITCHED {
            cmd.reply.send(Ok(json!({})));
            return;
        }
        let error = CmdError::unknown(format!("no command {}", cmd.verb));
        cmd.reply.err(error);
    }
}

fn publish(ctx: &Ctx, state: ModelState) {
    ctx.state(TOPIC, state_value(state));
}

fn state_value(state: ModelState) -> serde_json::Value {
    json!({"model": state})
}
