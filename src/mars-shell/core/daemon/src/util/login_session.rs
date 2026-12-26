use std::process;

use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;

use super::objmgr;

pub const LOGIND: &str = "org.freedesktop.login1";
pub const LOGIND_PATH: &str = "/org/freedesktop/login1";
pub const MANAGER: &str = "org.freedesktop.login1.Manager";
pub const SESSION: &str = "org.freedesktop.login1.Session";
const USER: &str = "org.freedesktop.login1.User";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginSession {
    pub id: String,
    pub path: OwnedObjectPath,
}

impl LoginSession {
    pub async fn own(connection: &Connection) -> zbus::Result<LoginSession> {
        let manager = objmgr::plain(connection, LOGIND, LOGIND_PATH, MANAGER).await?;
        let of_this_process: zbus::Result<OwnedObjectPath> =
            manager.call("GetSessionByPID", &(process::id(),)).await;
        if let Ok(path) = of_this_process {
            let session = objmgr::plain(connection, LOGIND, path.as_str(), SESSION).await?;
            let id: String = session.get_property("Id").await?;
            return Ok(LoginSession { id, path });
        }
        let uid = rustix::process::getuid().as_raw();
        let user_path: OwnedObjectPath = manager.call("GetUser", &(uid,)).await?;
        let user = objmgr::plain(connection, LOGIND, user_path.as_str(), USER).await?;
        let (id, path): (String, OwnedObjectPath) = user.get_property("Display").await?;
        if id.is_empty() {
            return Err(zbus::Error::Failure("no graphical session".into()));
        }
        Ok(LoginSession { id, path })
    }
}
