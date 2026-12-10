mod actions;
#[cfg(test)]
mod goldens;
mod world;

use mars_core_proto::Kind;
use serde_json::Value;
use serde_json::json;

use crate::args;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use world::Desktop;

pub struct Osd;

impl Module for Osd {
    fn id(&self) -> &'static str {
        "osd"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("osd".into(), Kind::Events)]
    }

    fn latest_key(&self, verb: &str, _args: &Value) -> Option<String> {
        match verb {
            "osd.volume" | "osd.mic" | "osd.brightness" | "osd.kbd" | "osd.player" => None,
            other => Some(other.to_string()),
        }
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            loop {
                let cmd = ctx.cmd().await;
                let reply = answer(&ctx, &cmd).await;
                cmd.reply.send(reply);
            }
        })
    }
}

async fn answer(ctx: &Ctx, cmd: &Cmd) -> Result<Value, CmdError> {
    let args = &cmd.args;
    let text = |name: &str| {
        args::lenient_text(args, name)
            .unwrap_or_default()
            .to_string()
    };
    let words: Vec<String> = match cmd.verb.as_str() {
        "osd.front" => {
            from_front_door(ctx, strings(&args["words"])).await;
            return Ok(Value::Null);
        }
        "osd.show" => match args["off"].as_bool() {
            Some(off) => vec![
                "switch".into(),
                text("icon"),
                if off { "off" } else { "on" }.into(),
                text("text"),
            ],
            None => vec!["show".into(), text("icon"), text("text")],
        },
        "osd.level" => vec![
            "level".into(),
            text("icon"),
            number_text(&args["n"]),
            number_text(&args["max"]),
        ],
        "osd.volume" => vec!["volume".into(), text("step")],
        "osd.brightness" => vec!["brightness".into(), text("step")],
        "osd.kbd" => vec!["kbd".into(), text("step")],
        "osd.mic" => vec!["mic".into()],
        "osd.player" => vec!["player".into(), text("cmd")],
        other => return Err(CmdError::unknown(format!("no command {other}"))),
    };
    if !actions::changes_only_the_screen(&words[0]) {
        ctx.acting()?;
    }
    if act_in_order(ctx, words).await == 0 && cmd.verb == "osd.level" {
        return Err(CmdError::bad_request(
            "level takes {icon, n, max} with whole numbers".into(),
        ));
    }
    Ok(json!({}))
}

fn number_text(value: &Value) -> String {
    match value {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|w| w.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

async fn act_in_order(ctx: &Ctx, words: Vec<String>) -> usize {
    let mut desktop = Desktop::new(ctx.hub.clone());
    let done = tokio::task::spawn_blocking(move || {
        actions::act(&words, &mut desktop);
        desktop.popups_shown()
    })
    .await;
    done.unwrap_or_else(|error| {
        log::warn!("osd: an action stopped: {error}");
        0
    })
}

async fn from_front_door(ctx: &Ctx, words: Vec<String>) {
    let Some(name) = words.first() else { return };
    if !actions::ACTIONS.contains(&name.as_str()) {
        log::info!("osd: no command {:?}", words.join(" "));
        return;
    }
    if !actions::changes_only_the_screen(name) && ctx.acting().is_err() {
        log::info!("osd: {} not done: observing", words.join(" "));
        return;
    }
    act_in_order(ctx, words).await;
}
