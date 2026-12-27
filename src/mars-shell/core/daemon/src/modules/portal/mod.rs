mod file_chooser;
mod pick_options;
mod request;
mod settings;
#[cfg(test)]
mod tests;

use futures_util::StreamExt;
use mars_core_proto::Kind;
use serde_json::json;
use tokio::task::{self, JoinError};
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};
use zbus::object_server::InterfaceRef;

use crate::mailbox::CmdError;
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::theme::rendering::theme_dir;
use crate::modules::theme::trial::SettingsFiles;
use crate::options::Profile;
use file_chooser::FileChooser;
use settings::{AppearanceSettings, PATH, Reduce};

const LIVE_NAME: &str = "org.freedesktop.impl.portal.desktop.mars";
const DEV_NAME: &str = "org.mars.DevPortal";
const GTK4_COLORS: &str = "gtk4.css";

pub struct Portal;

impl Module for Portal {
    fn id(&self) -> &'static str {
        "portal"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("portal".into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let files = SettingsFiles::of(&ctx.opts.dir);
            let reduce = reduce_chosen(&files).await?;
            let conn = zbus::connection::Builder::session()?
                .serve_at(PATH, AppearanceSettings { reduce })?
                .serve_at(PATH, FileChooser::new(ctx.hub.clone()))?
                .build()
                .await?;
            let settings = conn.object_server().interface(PATH).await?;
            let (name, flags) =
                if ctx.opts.profile == Profile::Live || ctx.opts.allow.contains(ctx.id) {
                    (LIVE_NAME, RequestNameFlags::AllowReplacement.into())
                } else {
                    (DEV_NAME, RequestNameFlags::DoNotQueue.into())
                };
            let mut acquired = DBusProxy::new(&conn)
                .await?
                .receive_name_acquired_with_args(&[(0, name)])
                .await?;
            let owned = matches!(
                conn.request_name_with_flags(name, flags).await,
                Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)
            );
            if !owned {
                log::warn!("portal: {name} is someone else's: waiting for it");
            }
            ctx.state("portal", json!({"name": name, "owned": owned}));
            loop {
                let cmd = tokio::select! {
                    Some(_) = acquired.next() => {
                        ctx.state("portal", json!({"name": name, "owned": true}));
                        continue;
                    }
                    cmd = ctx.cmd() => cmd,
                };
                match cmd.verb.as_str() {
                    "portal.pulse" => pulsed(&settings).await,
                    "portal.reduce_motion" => {
                        follow(&settings, reduce_chosen(&files).await?).await;
                    }
                    verb => {
                        let error = CmdError::unknown(format!("no command {verb}"));
                        cmd.reply.err(error);
                        continue;
                    }
                }
                cmd.reply.ok(json!({}));
            }
        })
    }
}

async fn reduce_chosen(files: &SettingsFiles) -> Result<Reduce, JoinError> {
    let files = files.clone();
    let settings = task::spawn_blocking(move || files.in_effect_or_default()).await?;
    Ok(Reduce::chosen(settings.accessibility))
}

async fn pulsed(settings: &InterfaceRef<AppearanceSettings>) {
    if theme_dir().join(GTK4_COLORS).is_file() {
        let reduce = settings.get().await.reduce;
        apps_told(settings, reduce.other()).await;
        apps_told(settings, reduce).await;
    }
}

async fn follow(settings: &InterfaceRef<AppearanceSettings>, reduce: Reduce) {
    if settings.get().await.reduce != reduce {
        settings.get_mut().await.reduce = reduce;
        apps_told(settings, reduce).await;
    }
}

async fn apps_told(settings: &InterfaceRef<AppearanceSettings>, reduce: Reduce) {
    let emitter = settings.signal_emitter();
    if let Err(error) = AppearanceSettings::reduced_motion_changed(emitter, reduce).await {
        log::warn!("portal: SettingChanged: {error}");
    }
}
