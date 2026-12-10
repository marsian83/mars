use futures_util::StreamExt;
use serde_json::json;
use zbus::fdo::{DBusProxy, NameOwnerChangedStream, RequestNameFlags, RequestNameReply};
use zbus::names::UniqueName;

use super::request::Request;
use crate::hub::Hub;
use crate::module::Ctx;
use crate::modules::drives::uri_path::{gvfs_mounts, is_share, local_path};
use crate::modules::theme::settings_file;
use crate::options::Profile;
use crate::util::file_manager::{self, PATH};

pub(super) struct Served {
    connection: zbus::Connection,
    owners: NameOwnerChangedStream,
    pub name: &'static str,
    pub owned: bool,
}

impl Served {
    pub(super) async fn owner_changed(&mut self) {
        let Some(changed) = self.owners.next().await else {
            return std::future::pending().await;
        };
        let Ok(args) = changed.args() else {
            return;
        };
        let owned = args.new_owner().as_ref().map(UniqueName::as_str)
            == self.connection.unique_name().map(|ours| ours.as_str());
        if owned != self.owned {
            log::info!("explorer: {}", taken_or_waiting(self.name, owned));
        }
        self.owned = owned;
    }
}

fn taken_or_waiting(name: &str, owned: bool) -> String {
    if owned {
        format!("{name} is ours")
    } else {
        format!("{name} belongs to another file manager: waiting in line for it")
    }
}

fn wanted_name(ctx: &Ctx) -> Option<&'static str> {
    let profile = ctx.opts.profile;
    let ours = profile != Profile::Live
        || settings_file::settings_or_default(&settings_file::settings_path())
            .files
            .file_manager;
    ours.then(|| file_manager::bus_name(profile))
}

pub(super) async fn served(ctx: &Ctx) -> Option<Served> {
    let name = wanted_name(ctx)?;
    serve(ctx, name)
        .await
        .inspect_err(|error| log::warn!("explorer: no session bus: {error}"))
        .ok()
}

async fn serve(ctx: &Ctx, name: &'static str) -> zbus::Result<Served> {
    let connection = zbus::connection::Builder::session()?
        .serve_at(
            PATH,
            FileManager1 {
                hub: ctx.hub.clone(),
            },
        )?
        .build()
        .await?;
    let owners = DBusProxy::new(&connection)
        .await?
        .receive_name_owner_changed_with_args(&[(0, name)])
        .await?;
    let asked = connection
        .request_name_with_flags(
            name,
            RequestNameFlags::AllowReplacement | RequestNameFlags::ReplaceExisting,
        )
        .await;
    let owned = match asked {
        Ok(reply) => {
            let owned = matches!(
                reply,
                RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner
            );
            log::info!("explorer: {}", taken_or_waiting(name, owned));
            owned
        }
        Err(error) => {
            log::warn!("explorer: asking for {name}: {error}");
            false
        }
    };
    Ok(Served {
        connection,
        owners,
        name,
        owned,
    })
}

#[derive(Clone, Copy)]
enum Asked {
    Folders,
    Items,
    Properties,
}

struct FileManager1 {
    hub: Hub,
}

impl FileManager1 {
    fn asked(&self, asked: Asked, uris: Vec<String>, startup_id: String) {
        let hub = self.hub.clone();
        tokio::spawn(async move {
            let paths = local_paths(uris).await;
            if paths.is_empty() {
                return;
            }
            let mut request = Request {
                token: Some(startup_id).filter(|token| !token.is_empty()),
                ..Request::default()
            };
            match asked {
                Asked::Folders => request.folders = paths,
                Asked::Items => request.items = paths,
                Asked::Properties => request.properties = paths,
            }
            hub.tell("explorer", "explorer.show", json!(request));
        });
    }
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl FileManager1 {
    fn show_folders(&self, uris: Vec<String>, startup_id: String) {
        self.asked(Asked::Folders, uris, startup_id);
    }

    fn show_items(&self, uris: Vec<String>, startup_id: String) {
        self.asked(Asked::Items, uris, startup_id);
    }

    fn show_item_properties(&self, uris: Vec<String>, startup_id: String) {
        self.asked(Asked::Properties, uris, startup_id);
    }
}

async fn local_paths(uris: Vec<String>) -> Vec<String> {
    let mounts = if uris.iter().any(|uri| is_share(uri)) {
        gvfs_mounts().await
    } else {
        Vec::new()
    };
    uris.into_iter()
        .filter_map(|uri| {
            let found = local_path(&uri, &mounts);
            if found.is_none() {
                log::info!("explorer: {uri:?} has no local folder: dropped");
            }
            found
        })
        .collect()
}
