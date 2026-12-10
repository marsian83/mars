mod file_chooser;
mod pick_options;
mod request;
mod settings;
#[cfg(test)]
mod tests;

use futures_util::StreamExt;
use mars_core_proto::Kind;
use serde_json::json;
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};
use zbus::object_server::SignalEmitter;

use crate::mailbox::CmdError;
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::theme::rendering::theme_dir;
use crate::options::Profile;
use file_chooser::FileChooser;
use settings::{AppearanceSettings, PATH, Reduce};

const LIVE_NAME: &str = "org.freedesktop.impl.portal.desktop.mars";
const DEV_NAME: &str = "org.mars.DevPortal";
const GTK4_COLORS: &str = "gtk4.css";

pub(super) struct Portal;

impl Module for Portal {
    fn id(&self) -> &'static str {
        "portal"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("portal".into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let conn = zbus::connection::Builder::session()?
                .serve_at(PATH, AppearanceSettings)?
                .serve_at(PATH, FileChooser::new(ctx.hub.clone()))?
                .build()
                .await?;
            let (name, flags) =
                if ctx.opts.profile == Profile::Live || ctx.opts.allow.contains(ctx.id) {
                    (LIVE_NAME, RequestNameFlags::AllowReplacement.into())
                } else {
                    (DEV_NAME, RequestNameFlags::DoNotQueue.into())
                };
            let owned = matches!(
                conn.request_name_with_flags(name, flags).await,
                Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)
            );
            if !owned {
                log::warn!("portal: {name} is someone else's: waiting for it");
            }
            ctx.state("portal", json!({"name": name, "owned": owned}));
            let emitter = SignalEmitter::new(&conn, PATH)?;
            let bus = DBusProxy::new(&conn).await?;
            let mut acquired = bus.receive_name_acquired_with_args(&[(0, name)]).await?;
            loop {
                let cmd = tokio::select! {
                    Some(_) = acquired.next() => {
                        ctx.state("portal", json!({"name": name, "owned": true}));
                        continue;
                    }
                    cmd = ctx.cmd() => cmd,
                };
                if cmd.verb != "portal.pulse" {
                    let error = CmdError::unknown(format!("no command {}", cmd.verb));
                    cmd.reply.err(error);
                    continue;
                }
                if theme_dir().join(GTK4_COLORS).is_file() {
                    for reduce in [Reduce::Reduce, Reduce::NoPreference] {
                        if let Err(error) =
                            AppearanceSettings::reduced_motion_changed(&emitter, reduce).await
                        {
                            log::warn!("portal: SettingChanged: {error}");
                        }
                    }
                }
                cmd.reply.ok(json!({}));
            }
        })
    }
}
