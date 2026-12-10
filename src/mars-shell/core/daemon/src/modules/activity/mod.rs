mod actions;
mod catalog;
mod cgroup;
mod cpu_clock;
mod detail;
mod drm_client;
mod energy;
mod history;
mod layout;
pub mod memory_info;
mod memory_kill;
mod off_list;
mod pending;
mod process;
mod row;
mod sampler;
mod smoothing;
pub mod summary;
mod switching;
mod throughput;
#[cfg(test)]
mod tick_cost;
mod topic;
mod user_units;
mod watching;

use mars_core_proto::Kind;
use serde_json::Value;
use serde_json::json;

use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use crate::modules::theme::settings_file::settings_path;
use catalog::catalog_path;
use catalog::read_catalog;
use off_list::OffList;
use pending::Pending;
use row::Action;
use switching::SwitchRequest;
use switching::Switcher;
use user_units::UserUnits;
use watching::Watching;

pub struct Activity;

enum Woke {
    Subscription,
    Tick,
    Command(Cmd),
}

impl Module for Activity {
    fn id(&self) -> &'static str {
        "activity"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(topic::TOPIC.into(), Kind::State)]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut subscribed = ctx
                .hub
                .subscribed(topic::TOPIC)
                .expect("the module declares its topic before it runs");
            if ctx.acting().is_ok() {
                ctx.spawn(memory_kill::watch(ctx.hub.clone()));
            }
            let mut watching: Option<Watching> = None;
            loop {
                let looked_at = *subscribed.borrow_and_update();
                watching = match watching.take() {
                    Some(open) => open.kept(looked_at),
                    None if looked_at => Some(Watching::open(ctx.hub.clone()).await),
                    None => None,
                };
                let woke = tokio::select! {
                    changed = subscribed.changed() => {
                        changed?;
                        Woke::Subscription
                    }
                    () = watching::next_tick(watching.as_mut()) => Woke::Tick,
                    cmd = ctx.cmd() => Woke::Command(cmd),
                };
                match (woke, watching.as_mut()) {
                    (Woke::Subscription, _) | (Woke::Tick, None) => {}
                    (Woke::Tick, Some(open)) => ctx.state(topic::TOPIC, open.tick().await?),
                    (Woke::Command(cmd), None) => {
                        answer(&ctx, cmd).await;
                    }
                    (Woke::Command(cmd), Some(open)) => {
                        let pending = Pending::of_command(&cmd.verb, &cmd.args)
                            .filter(|_| ctx.acting().is_ok());
                        if let Some((id, pending)) = &pending {
                            open.begin(id.clone(), *pending);
                            ctx.state(topic::TOPIC, open.tick().await?);
                        }
                        let acted = answer(&ctx, cmd).await;
                        if let Some((id, _)) = pending.filter(|_| !acted) {
                            open.end(&id);
                        }
                        open.lay_out_again();
                    }
                }
            }
        })
    }
}

#[must_use]
pub fn module_switched_off(module: &str) -> bool {
    switching::module_off_file(module).exists()
}

pub fn mark_modules_of_off_features() {
    let off = OffList::read(&settings_path());
    let features = read_catalog(&catalog_path()).unwrap_or_else(|error| {
        log::warn!("{error}");
        Vec::new()
    });
    let modules = features
        .iter()
        .filter(|feature| off.is_off(&feature.id))
        .flat_map(|feature| &feature.core_modules);
    for module in modules {
        if let Err(error) = switching::mark_module_off(module) {
            log::warn!("marking {module} off: {error}");
        }
    }
}

async fn answer(ctx: &Ctx, cmd: Cmd) -> bool {
    let answer = match ctx.acting() {
        Err(denied) => Err(denied),
        Ok(()) => act(ctx, &cmd).await,
    };
    let acted = answer.is_ok();
    cmd.reply.send(answer);
    acted
}

async fn act(ctx: &Ctx, cmd: &Cmd) -> Result<Value, CmdError> {
    let units = UserUnits::connect()
        .await
        .map_err(|error| CmdError::unavailable(format!("the user's service manager: {error}")))?;
    match cmd.verb.as_str() {
        "activity.feature" => switch_feature(ctx, &units, &cmd.args).await,
        "activity.close_window" => {
            actions::close_window(actions::address_arg(&cmd.args)?).await?;
            Ok(json!({}))
        }
        "activity.quit" => {
            let rows = watching::current_rows().await?;
            let row = actions::row_with(&rows, actions::id_arg(&cmd.args)?, Action::Quit)?;
            actions::quit(&units, row).await
        }
        "activity.force_quit" => {
            let rows = watching::current_rows().await?;
            let row = actions::row_with(&rows, actions::id_arg(&cmd.args)?, Action::ForceQuit)?;
            actions::force_quit(&units, row).await
        }
        "activity.restart" => {
            let rows = watching::current_rows().await?;
            let row = actions::row_with(&rows, actions::id_arg(&cmd.args)?, Action::Restart)?;
            actions::restart(&units, row).await
        }
        verb => Err(CmdError::unknown(format!("no command {verb}"))),
    }
}

async fn switch_feature(ctx: &Ctx, units: &UserUnits, args: &Value) -> Result<Value, CmdError> {
    let request = SwitchRequest::from_args(args)?;
    let features =
        read_catalog(&catalog_path()).map_err(|error| CmdError::unavailable(error.to_string()))?;
    let settings = settings_path();
    let mut off = OffList::read(&settings);
    let plan = switching::plan(&features, &off, &request)?;
    let switcher = Switcher {
        features: &features,
        units,
        hub: &ctx.hub,
    };
    let switched = switch_all(&switcher, &mut off, &plan).await;
    off.write(&settings)
        .map_err(|error| CmdError::new("failed", error.to_string()))?;
    switched?;
    Ok(json!({"off": plan.turn_off, "on": plan.turn_on}))
}

async fn switch_all(
    switcher: &Switcher<'_>,
    off: &mut OffList,
    plan: &switching::Plan,
) -> Result<(), CmdError> {
    for id in &plan.turn_off {
        let mut after = off.clone();
        switcher.turn_off(&mut after, id).await?;
        *off = after;
    }
    for id in &plan.turn_on {
        let mut after = off.clone();
        switcher.turn_on(&mut after, id).await?;
        *off = after;
    }
    Ok(())
}
