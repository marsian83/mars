use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use tokio::time::Instant;

use super::act::Activity;
use super::model;
use super::model::Profile;
use super::model::Status;
use super::view::SubPages;
use super::view::View;
use crate::hub::Hub;
use crate::module::Ctx;

pub(super) fn connected_ssid(hub: &Hub) -> Option<String> {
    let wifi = hub.get("wifi.bar")?;
    if wifi.get("kind").and_then(Value::as_str) != Some("connected") {
        return None;
    }
    let name = wifi.get("name").and_then(Value::as_str)?;
    (!name.is_empty()).then(|| name.to_string())
}

pub(super) fn exit_json(exit: Option<&Map<String, Value>>, now: f64) -> Value {
    let Some(exit) = exit else {
        return Value::Null;
    };
    json!({
        "ip": exit.get("ip"), "city": exit.get("city"), "country": exit.get("country"),
        "cc": exit.get("cc"), "org": exit.get("org"), "at": exit.get("at"),
        "fresh": model::exit_is_fresh(exit, now),
    })
}

pub(super) fn main_page(
    ctx: &Ctx,
    view: &View,
    profiles: &[Profile],
    status: &Status,
    activity: &Activity,
) -> Value {
    let files = &view.files;
    let bar = model::bar(files, profiles, status);
    let exit = model::cached_exit(files, status.tunnel_up());
    let mut page = model::panel(files, profiles, status, view.now, exit);
    let ssid = connected_ssid(&ctx.hub);
    let trusted = model::trusted(files);
    let target = files.target(profiles);
    let fields = page.as_object_mut().expect("model::panel builds an object");
    fields.insert("ready".into(), true.into());
    fields.insert("kind".into(), status.kind.as_str().into());
    fields.insert("name".into(), status.name.clone().into());
    fields.insert("cli".into(), model::cli(profiles, status).into());
    fields.insert(
        "bar".into(),
        json!({"glyph": bar["text"], "class": bar["class"], "alt": bar["alt"], "tooltip": bar["tooltip"]}),
    );
    fields.insert("exit".into(), exit_json(exit, view.now));
    fields.insert(
        "trust_offer".into(),
        ssid.clone().filter(|s| !trusted.contains(s)).into(),
    );
    fields.insert("trusted".into(), trusted.into());
    fields.insert("ssid".into(), ssid.into());
    fields.insert("servers".into(), profiles.len().into());
    fields.insert(
        "target_title".into(),
        target
            .as_deref()
            .and_then(|t| model::key_title(profiles, Some(t)))
            .into(),
    );
    fields.insert("target".into(), target.into());
    fields.insert("helper_missing".into(), (!files.helper).into());
    fields.extend(model::auto_connect(files, profiles));
    fields.insert("lan".into(), files.lan_in_effect.into());
    fields.insert("warp".into(), model::warp(profiles, status));
    if let Value::Object(acting) = activity.fields(Instant::now()) {
        fields.extend(acting);
    }
    page
}

pub(super) fn publish(ctx: &Ctx, view: &View, sub_pages: SubPages, activity: &Activity) {
    let profiles = view.files.profiles();
    let status = view.files.status(view.now);
    let page = main_page(ctx, view, &profiles, &status, activity);
    let here = page.get("here").and_then(Value::as_str).map(String::from);
    ctx.state("vpn", page);
    match sub_pages {
        SubPages::Listed => {
            let groups = model::locations(&profiles);
            ctx.list(
                "vpn.places",
                model::place_rows(&profiles, &groups, here.as_deref()),
            );
            ctx.list("vpn.servers", model::server_rows(&groups));
        }
        SubPages::Empty => {
            ctx.list("vpn.places", Vec::new());
            ctx.list("vpn.servers", Vec::new());
        }
    }
}
