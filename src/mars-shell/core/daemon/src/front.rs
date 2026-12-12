use std::os::fd::OwnedFd;
use std::os::unix::net::UnixDatagram as StdUnixDatagram;

use anyhow::{Context, bail};
use serde_json::json;
use tokio::net::UnixDatagram;

use crate::hub::Hub;
use crate::listen;
use crate::options::{Options, Profile};

const MAX_DATAGRAM: usize = 4096;

pub(super) fn bind(opts: &Options, activated: Option<OwnedFd>) -> anyhow::Result<UnixDatagram> {
    if let Some(fd) = activated {
        let socket = StdUnixDatagram::from(fd);
        socket.set_nonblocking(true)?;
        return Ok(UnixDatagram::from_std(socket)?);
    }
    let path = &opts.front;
    let probe = StdUnixDatagram::unbound()?;
    if probe.send_to(b"ping", path).is_ok() {
        bail!(
            "the front door {} belongs to a running shell",
            path.display()
        );
    }
    if opts.profile == Profile::Live && path.exists() {
        log::info!("replacing a stale front door at {}", path.display());
    }
    listen::remove_if_present(path);
    let socket = UnixDatagram::bind(path).with_context(|| format!("binding {}", path.display()))?;
    crate::util::file_mode::set_mode(path, listen::PRIVATE_SOCKET_MODE)?;
    Ok(socket)
}

pub(super) async fn serve(socket: UnixDatagram, hub: Hub) {
    let mut datagram = vec![0_u8; MAX_DATAGRAM + 1];
    loop {
        let length = match socket.recv(&mut datagram).await {
            Ok(length) => length,
            Err(error) => {
                log::warn!("front door: {error}");
                tokio::time::sleep(listen::RETRY_AFTER).await;
                continue;
            }
        };
        if length > MAX_DATAGRAM {
            log::warn!("front door: a message over {MAX_DATAGRAM} bytes, dropped");
            continue;
        }
        let words: Vec<String> = String::from_utf8_lossy(&datagram[..length])
            .split('\0')
            .map(String::from)
            .collect();
        let to = route(&hub, &words);
        hub.emit(
            "core.front",
            "core.front",
            json!({"words": words, "to": to}),
        );
    }
}

fn route(hub: &Hub, words: &[String]) -> String {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["" | "ping" | "--daemon"] => "nothing".into(),
        [
            verb @ ("toggle" | "open" | "close"),
            app @ ("settings" | "store" | "welcome"),
            rest @ ..,
        ] => {
            let args = match rest {
                [page, ..] => json!({ "page": page }),
                [] => json!({}),
            };
            if hub.tell(app, &format!("{app}.{verb}"), args) {
                (*app).into()
            } else {
                log::info!("front door: no {app} module here");
                "dropped".into()
            }
        }
        [verb @ ("toggle" | "open" | "close"), "explorer", rest @ ..] => {
            let words: Vec<&str> = std::iter::once(*verb).chain(rest.iter().copied()).collect();
            to_module(hub, "explorer", &words)
        }
        [verb @ ("open" | "close"), "viewer", rest @ ..] => {
            let words: Vec<&str> = std::iter::once(*verb).chain(rest.iter().copied()).collect();
            to_module(hub, "viewer", &words)
        }
        [verb @ ("toggle" | "open" | "close"), panel, rest @ ..] => {
            if *verb == "open" && *panel == "setup" {
                hub.tell("setup", "setup.open", json!({}));
            }
            hub.emit(
                "ui",
                &format!("ui.{verb}"),
                json!({"panel": panel, "args": rest}),
            );
            "ui".into()
        }
        ["screenshot" | "record" | "pick-color", ..] => to_module(hub, "capture", &words),
        ["send", "bar", "recording", ..] => to_module(hub, "record", &words[2..]),
        ["send", "bar", rest @ ..] => ui_send(hub, "bar", rest),
        ["send", "polkit", "preview"] => ui_send(hub, "polkit", &["preview"]),
        ["send", "tripwire", "preview"] => ui_send(hub, "tripwire", &["preview"]),
        ["send", panel, rest @ ..] => match *panel {
            "capture" => to_module(hub, "capture", rest),
            "osd" => to_module(hub, "osd", rest),
            "notifications" => to_module(hub, "notify", rest),
            "bluetooth" => to_module(hub, "bluetooth", rest),
            "dictate" => to_module(hub, "dictate", rest),
            "setup" => to_module(hub, "setup", rest),
            "sounds" => to_module(hub, "sounds", rest),
            _ => unknown(&words),
        },
        _ => unknown(&words),
    }
}

fn ui_send(hub: &Hub, panel: &str, rest: &[&str]) -> String {
    hub.emit("ui", "ui.send", json!({"panel": panel, "args": rest}));
    "ui".into()
}

fn to_module(hub: &Hub, module: &str, words: &[&str]) -> String {
    if hub.tell(module, &format!("{module}.front"), json!({"words": words})) {
        module.into()
    } else {
        log::info!("front door: no module {module} here: {}", words.join(" "));
        "dropped".into()
    }
}

fn unknown(words: &[&str]) -> String {
    log::info!(
        "front door: unknown message {:?}",
        words.first().copied().unwrap_or("")
    );
    "unknown".into()
}

pub(super) fn cleanup(opts: &Options, activated: bool) {
    if !activated {
        listen::remove_if_present(&opts.front);
    }
}
