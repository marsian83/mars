use std::time::Duration;

use serde_json::Value;
use serde_json::json;

use super::overview;
use super::shortcuts;
use super::shortcuts::Shortcuts;
use super::socket;
use super::socket::LuaVerb;
use super::strip;
use super::strip::Side;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::bar;
use crate::modules::bar::Numbering;

const OUTER_GAPS: &str = "getoption general:gaps_out";
const INNER_GAPS: &str = "getoption general:gaps_in";
const BORDER: &str = "getoption general:border_size";
const CSS_RIGHT: usize = 1;
const CSS_LEFT: usize = 3;
const RUN_BINDING_AFTER: Duration = Duration::from_millis(150);
const DONE: &str = "ok";
pub(super) const SCROLL_STRIP: &str = "hypr.scroll_strip";
const VERBS: [&str; 4] = [
    "hypr.focus_window",
    "hypr.focus_workspace",
    "hypr.move_window",
    "hypr.run_binding",
];

struct Request {
    verb: LuaVerb,
    code: String,
    after: Duration,
}

impl Request {
    fn dispatch(code: String) -> Request {
        Request {
            verb: LuaVerb::Dispatch,
            code,
            after: Duration::ZERO,
        }
    }
}

fn window_address(args: &Value) -> Result<&str, CmdError> {
    let address = args.get("address").and_then(Value::as_str).unwrap_or("");
    let hex = address.strip_prefix("0x").unwrap_or("");
    if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CmdError::bad_request(
            "address: a window's address (0x...)".into(),
        ));
    }
    Ok(address)
}

fn workspace_number(args: &Value) -> Result<i64, CmdError> {
    args.get("num")
        .and_then(Value::as_i64)
        .ok_or_else(|| CmdError::bad_request("num: a workspace's number".into()))
}

fn request_for(verb: &str, args: &Value) -> Result<Request, CmdError> {
    match verb {
        "hypr.focus_window" => {
            let address = window_address(args)?;
            Ok(Request::dispatch(format!(
                "hl.dsp.focus({{ window = 'address:{address}' }})"
            )))
        }
        "hypr.focus_workspace" => {
            let num = workspace_number(args)?;
            Ok(Request::dispatch(format!(
                "hl.dsp.focus({{ workspace = '{num}' }})"
            )))
        }
        "hypr.move_window" => {
            let address = window_address(args)?;
            let num = workspace_number(args)?;
            Ok(Request::dispatch(format!(
                "hl.dsp.window.move({{ window = 'address:{address}', workspace = '{num}', follow = false }})"
            )))
        }
        _ => {
            let keys = args
                .get("keys")
                .and_then(Value::as_str)
                .ok_or_else(|| CmdError::bad_request("keys: a binding's keys".into()))?;
            Ok(Request {
                verb: LuaVerb::Eval,
                code: format!("mars_run_binding({})", Value::from(keys)),
                after: RUN_BINDING_AFTER,
            })
        }
    }
}

async fn send(request: Request) -> Result<Value, CmdError> {
    let answer = socket::lua(request.verb, &request.code)
        .await
        .map_err(|e| CmdError::new("failed", format!("Hyprland: {e}")))?;
    if answer == DONE {
        Ok(json!({}))
    } else {
        Err(CmdError::new("failed", format!("Hyprland: {answer}")))
    }
}

pub(super) fn answer(ctx: &Ctx, cmd: Cmd, shortcuts: &Shortcuts) {
    if cmd.verb == "hypr.overview" {
        answer_overview(ctx, cmd);
        return;
    }
    if cmd.verb == SCROLL_STRIP {
        answer_scroll_strip(ctx, cmd);
        return;
    }
    if shortcuts::VERBS.contains(&cmd.verb.as_str()) {
        shortcuts.answer(ctx, cmd);
        return;
    }
    if !VERBS.contains(&cmd.verb.as_str()) {
        let message = format!("no command {}", cmd.verb);
        cmd.reply.err(CmdError::unknown(message));
        return;
    }
    let request = ctx
        .acting()
        .and_then(|()| request_for(&cmd.verb, &cmd.args));
    let request = match request {
        Ok(request) => request,
        Err(refused) => {
            cmd.reply.err(refused);
            return;
        }
    };
    ctx.spawn(async move {
        tokio::time::sleep(request.after).await;
        cmd.reply.send(send(request).await);
    });
}

fn asked_monitor(args: &Value) -> Option<String> {
    args.get("monitor")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
}

fn answer_overview(ctx: &Ctx, cmd: Cmd) {
    let monitor = asked_monitor(&cmd.args);
    let numbering = Numbering::of_bar(ctx.hub.get(bar::TOPIC).as_ref());
    ctx.spawn(async move {
        cmd.reply
            .send(model_now(monitor.as_deref(), numbering).await);
    });
}

fn answer_scroll_strip(ctx: &Ctx, cmd: Cmd) {
    let side = ctx.acting().and_then(|()| {
        cmd.args
            .get("side")
            .and_then(Value::as_str)
            .and_then(Side::named)
            .ok_or_else(|| CmdError::bad_request("side: before or after".into()))
    });
    let side = match side {
        Ok(side) => side,
        Err(refused) => {
            cmd.reply.err(refused);
            return;
        }
    };
    let numbering = Numbering::of_bar(ctx.hub.get(bar::TOPIC).as_ref());
    let monitor = asked_monitor(&cmd.args);
    ctx.spawn(async move {
        cmd.reply
            .send(scrolled_strip(monitor, side, numbering).await);
    });
}

async fn scrolled_strip(
    monitor: Option<String>,
    side: Side,
    numbering: Numbering,
) -> Result<Value, CmdError> {
    let before = model_now(monitor.as_deref(), numbering).await?;
    if before["focused"] != json!(true) {
        return Err(CmdError::new(
            "failed",
            "only the focused screen's workspace scrolls".into(),
        ));
    }
    let screen_width = before["width"].as_f64().unwrap_or(0.0);
    let active = before["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|space| space["num"] == before["active"]);
    let windows = active
        .and_then(|space| space["windows"].as_array())
        .map_or(&[][..], Vec::as_slice);
    let column = strip::nearest_hidden(windows, screen_width, side)
        .filter(|_| active.is_some_and(|space| strip::hides_any(&space["hidden"], side)))
        .ok_or_else(|| CmdError::new("failed", "no column is hidden on that side".into()))?;
    let room = edge_room(side)
        .await
        .map_err(|e| CmdError::new("failed", format!("Hyprland: {e}")))?;
    let shift = strip::shift_bringing_in(column, screen_width, room, side).round();
    send(Request::dispatch(format!(
        "hl.dsp.layout('move {shift:+}')"
    )))
    .await?;
    let after = model_now(monitor.as_deref(), numbering).await?;
    let moved = moved_by(windows, &after).unwrap_or(shift);
    Ok(json!({ "model": after, "shift": moved }))
}

fn moved_by(windows: &[Value], after: &Value) -> Option<f64> {
    let first = windows.iter().find(|w| strip::in_strip(w))?;
    let now = after["workspaces"]
        .as_array()?
        .iter()
        .filter_map(|space| space["windows"].as_array())
        .flatten()
        .find(|w| w["address"] == first["address"])?;
    Some(now["x"].as_f64()? - first["x"].as_f64()?)
}

async fn model_now(monitor: Option<&str>, numbering: Numbering) -> Result<Value, CmdError> {
    match overview::read(monitor, numbering).await {
        Ok(Some(model)) => Ok(model),
        Ok(None) => Err(CmdError::new(
            "failed",
            "Hyprland has no such monitor".into(),
        )),
        Err(e) => Err(CmdError::new("failed", format!("Hyprland: {e}"))),
    }
}

async fn edge_room(side: Side) -> std::io::Result<f64> {
    let (outer, inner, border) = tokio::join!(
        socket::query(OUTER_GAPS),
        socket::query(INNER_GAPS),
        socket::query(BORDER)
    );
    let edge = match side {
        Side::Before => CSS_LEFT,
        Side::After => CSS_RIGHT,
    };
    let border = border?["int"].as_f64().unwrap_or(0.0);
    Ok(css_gap(&outer?, edge) + css_gap(&inner?, edge) + border)
}

fn css_gap(answer: &Value, side: usize) -> f64 {
    answer["css"]
        .as_str()
        .and_then(|css| css.split_whitespace().nth(side))
        .and_then(|gap| gap.parse().ok())
        .unwrap_or(0.0)
}
