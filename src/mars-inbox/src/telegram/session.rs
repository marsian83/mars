//! The signed-in session: which datacenter is home, the keys to each, the peers we may
//! address (id and access hash), and how far we have read the update sequence. grammers
//! asks for these through its `Session` trait; we keep them in SQLite with the rusqlite the
//! store already uses (grammers' own SQLite session would bring a second SQLite, libsql).
//!
//! Everything is held in memory too: grammers asks for the home DC and DC options on every
//! request, synchronously. Every change is written through at once.

use std::net::{SocketAddrV4, SocketAddrV6};
use std::path::Path;
use std::sync::Mutex;

use anyhow::Result;
use grammers_session::types::{
    ChannelKind, ChannelState, DcOption, PeerAuth, PeerId, PeerInfo, PeerKind, UpdateState,
    UpdatesState,
};
use grammers_session::{BoxFuture, Session, SessionData};
use log::error;
use rusqlite::{Connection, OptionalExtension, params};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS home (one INTEGER PRIMARY KEY CHECK (one = 1), dc INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS dcs (
    id       INTEGER PRIMARY KEY,
    ipv4     TEXT NOT NULL,
    ipv6     TEXT NOT NULL,
    auth_key BLOB
);
CREATE TABLE IF NOT EXISTS peers (
    id      INTEGER PRIMARY KEY,  -- as the Bot API writes it: users > 0, groups < 0, channels -100...
    hash    INTEGER,              -- access hash; NULL where none is needed or known
    bot     INTEGER,
    is_self INTEGER,
    kind    INTEGER               -- a channel's: 1 broadcast, 2 megagroup, 3 gigagroup, 4 community
);
CREATE TABLE IF NOT EXISTS state (
    one  INTEGER PRIMARY KEY CHECK (one = 1),
    pts  INTEGER NOT NULL, qts INTEGER NOT NULL, date INTEGER NOT NULL, seq INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS channels (id INTEGER PRIMARY KEY, pts INTEGER NOT NULL);
";

pub struct SqlSession {
    db: Mutex<Connection>,
    data: Mutex<SessionData>,
}

#[derive(Debug)]
pub struct SessionError(String);

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "session: {}", self.0)
    }
}

impl std::error::Error for SessionError {}

impl From<rusqlite::Error> for SessionError {
    fn from(e: rusqlite::Error) -> Self {
        SessionError(e.to_string())
    }
}

fn kind_number(kind: Option<ChannelKind>) -> Option<i64> {
    kind.map(|kind| match kind {
        ChannelKind::Broadcast => 1,
        ChannelKind::Megagroup => 2,
        ChannelKind::Gigagroup => 3,
        ChannelKind::Community => 4,
    })
}

fn kind_of(number: Option<i64>) -> Option<ChannelKind> {
    match number? {
        1 => Some(ChannelKind::Broadcast),
        2 => Some(ChannelKind::Megagroup),
        3 => Some(ChannelKind::Gigagroup),
        4 => Some(ChannelKind::Community),
        _ => None,
    }
}

/// A row of `peers` back into what grammers knows of a peer.
fn peer_of(
    id: i64,
    hash: Option<i64>,
    bot: Option<bool>,
    is_self: Option<bool>,
    kind: Option<i64>,
) -> Option<PeerInfo> {
    let peer = PeerId::from_bot_api_dialog_id(id)?;
    let auth = hash.map(PeerAuth::from_hash);
    Some(match peer.kind() {
        PeerKind::User => PeerInfo::User {
            id: peer.bare_id_unchecked(),
            auth,
            bot,
            is_self,
        },
        PeerKind::Chat => PeerInfo::Chat {
            id: peer.bare_id_unchecked(),
        },
        PeerKind::Channel => PeerInfo::Channel {
            id: peer.bare_id_unchecked(),
            auth,
            kind: kind_of(kind),
        },
    })
}

impl SqlSession {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        Self::prepare(db)
    }

    fn prepare(db: Connection) -> Result<Self> {
        db.execute_batch(SCHEMA)?;
        let mut data = SessionData::default();
        if let Some(dc) = db
            .query_row("SELECT dc FROM home", [], |row| row.get::<_, i32>(0))
            .optional()?
        {
            data.home_dc = dc;
        }
        {
            let mut query = db.prepare("SELECT id, ipv4, ipv6, auth_key FROM dcs")?;
            let rows = query.query_map([], |row| {
                Ok((
                    row.get::<_, i32>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<Vec<u8>>>(3)?,
                ))
            })?;
            for row in rows {
                let (id, ipv4, ipv6, key) = row?;
                let (Ok(ipv4), Ok(ipv6)) =
                    (ipv4.parse::<SocketAddrV4>(), ipv6.parse::<SocketAddrV6>())
                else {
                    continue;
                };
                let auth_key = key.and_then(|key| <[u8; 256]>::try_from(key.as_slice()).ok());
                data.dc_options.insert(
                    id,
                    DcOption {
                        id,
                        ipv4,
                        ipv6,
                        auth_key,
                    },
                );
            }
        }
        {
            let mut query = db.prepare("SELECT id, hash, bot, is_self, kind FROM peers")?;
            let rows = query.query_map([], |row| {
                Ok(peer_of(
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })?;
            for peer in rows.flatten().flatten() {
                data.peer_infos.insert(peer.id(), peer);
            }
        }
        if let Some((pts, qts, date, seq)) = db
            .query_row("SELECT pts, qts, date, seq FROM state", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .optional()?
        {
            data.updates_state = UpdatesState {
                pts,
                qts,
                date,
                seq,
                channels: Vec::new(),
            };
        }
        {
            let mut query = db.prepare("SELECT id, pts FROM channels")?;
            let rows = query.query_map([], |row| {
                Ok(ChannelState {
                    id: row.get(0)?,
                    pts: row.get(1)?,
                })
            })?;
            data.updates_state.channels = rows.collect::<rusqlite::Result<_>>()?;
        }
        Ok(Self {
            db: Mutex::new(db),
            data: Mutex::new(data),
        })
    }

    /// Whether a user is signed in here (the self user is only cached once one is).
    pub fn signed_in(&self) -> bool {
        self.data.lock().unwrap().peer_infos.values().any(|peer| {
            matches!(
                peer,
                PeerInfo::User {
                    is_self: Some(true),
                    ..
                }
            )
        })
    }

    /// Forgets the account (signed out): keys, peers, state. Static DC addresses come back.
    pub fn wipe(&self) -> Result<()> {
        self.db.lock().unwrap().execute_batch("DELETE FROM home; DELETE FROM dcs; DELETE FROM peers; DELETE FROM state; DELETE FROM channels;")?;
        *self.data.lock().unwrap() = SessionData::default();
        Ok(())
    }

    fn write_peer(&self, peer: &PeerInfo) -> Result<(), SessionError> {
        let id = peer.id().bot_api_dialog_id_unchecked();
        let hash = peer.auth().map(|auth| auth.hash());
        let (bot, is_self, kind) = match peer {
            PeerInfo::User { bot, is_self, .. } => (*bot, *is_self, None),
            PeerInfo::Chat { .. } => (None, None, None),
            PeerInfo::Channel { kind, .. } => (None, None, kind_number(*kind)),
        };
        self.db.lock().unwrap().execute(
            "INSERT INTO peers (id, hash, bot, is_self, kind) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET hash = excluded.hash, bot = excluded.bot,
                is_self = excluded.is_self, kind = excluded.kind",
            params![id, hash, bot, is_self, kind],
        )?;
        Ok(())
    }
}

fn logged<T>(what: &str, result: Result<T, SessionError>) -> Result<T, SessionError> {
    if let Err(e) = &result {
        error!("{what}: {e}");
    }
    result
}

impl Session for SqlSession {
    type Error = SessionError;

    fn home_dc_id(&self) -> Result<i32, SessionError> {
        Ok(self.data.lock().unwrap().home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(async move {
            self.data.lock().unwrap().home_dc = dc_id;
            let written = self.db.lock().unwrap().execute(
                "INSERT INTO home (one, dc) VALUES (1, ?1) ON CONFLICT (one) DO UPDATE SET dc = excluded.dc",
                params![dc_id],
            );
            logged(
                "saving the home DC",
                written.map(|_| ()).map_err(SessionError::from),
            )
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, SessionError> {
        Ok(self.data.lock().unwrap().dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), SessionError>> {
        let dc = dc_option.clone();
        Box::pin(async move {
            self.data
                .lock()
                .unwrap()
                .dc_options
                .insert(dc.id, dc.clone());
            let written = self.db.lock().unwrap().execute(
                "INSERT INTO dcs (id, ipv4, ipv6, auth_key) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET ipv4 = excluded.ipv4, ipv6 = excluded.ipv6, auth_key = excluded.auth_key",
                params![dc.id, dc.ipv4.to_string(), dc.ipv6.to_string(), dc.auth_key.as_ref().map(|key| key.as_slice())],
            );
            logged(
                "saving a DC",
                written.map(|_| ()).map_err(SessionError::from),
            )
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, SessionError>> {
        Box::pin(async move {
            let data = self.data.lock().unwrap();
            // (the signed-in user, asked for before its id is known)
            if peer == PeerId::self_user() {
                return Ok(data
                    .peer_infos
                    .values()
                    .find(|p| {
                        matches!(
                            p,
                            PeerInfo::User {
                                is_self: Some(true),
                                ..
                            }
                        )
                    })
                    .cloned());
            }
            Ok(data.peer_infos.get(&peer).cloned())
        })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(async move {
            if peer.id().bot_api_dialog_id().is_none() {
                return Ok(());
            }
            let changed = {
                let mut data = self.data.lock().unwrap();
                match data.peer_infos.get_mut(&peer.id()) {
                    Some(known) => known.extend_info(&peer).then(|| known.clone()),
                    None => {
                        data.peer_infos.insert(peer.id(), peer.clone());
                        Some(peer)
                    }
                }
            };
            match changed {
                Some(peer) => logged("saving a peer", self.write_peer(&peer)),
                None => Ok(()),
            }
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, SessionError>> {
        Box::pin(async move { Ok(self.data.lock().unwrap().updates_state.clone()) })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(async move {
            let state = {
                let mut data = self.data.lock().unwrap();
                let state = &mut data.updates_state;
                match &update {
                    UpdateState::All(all) => *state = all.clone(),
                    UpdateState::Primary { pts, date, seq } => {
                        (state.pts, state.date, state.seq) = (*pts, *date, *seq);
                    }
                    UpdateState::Secondary { qts } => state.qts = *qts,
                    UpdateState::Channel { id, pts } => {
                        state.channels.retain(|c| c.id != *id);
                        state.channels.push(ChannelState { id: *id, pts: *pts });
                    }
                }
                state.clone()
            };
            let written = (|| -> Result<(), SessionError> {
                let mut db = self.db.lock().unwrap();
                let tx = db.transaction()?;
                tx.execute(
                    "INSERT INTO state (one, pts, qts, date, seq) VALUES (1, ?1, ?2, ?3, ?4)
                     ON CONFLICT (one) DO UPDATE SET pts = excluded.pts, qts = excluded.qts,
                        date = excluded.date, seq = excluded.seq",
                    params![state.pts, state.qts, state.date, state.seq],
                )?;
                match update {
                    UpdateState::All(_) => {
                        tx.execute("DELETE FROM channels", [])?;
                        for channel in &state.channels {
                            tx.execute(
                                "INSERT INTO channels (id, pts) VALUES (?1, ?2)",
                                params![channel.id, channel.pts],
                            )?;
                        }
                    }
                    UpdateState::Channel { id, pts } => {
                        tx.execute(
                            "INSERT INTO channels (id, pts) VALUES (?1, ?2) ON CONFLICT (id) DO UPDATE SET pts = excluded.pts",
                            params![id, pts],
                        )?;
                    }
                    _ => {}
                }
                tx.commit()?;
                Ok(())
            })();
            logged("saving the update state", written)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_it_is_told() {
        let dir = std::env::temp_dir().join(format!("mars-tg-session-{}", std::process::id()));
        let _ = std::fs::remove_file(&dir);
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        {
            let session = SqlSession::open(&dir).unwrap();
            assert!(!session.signed_in());
            rt.block_on(async {
                session.set_home_dc_id(4).await.unwrap();
                let mut dc = session.dc_option(4).unwrap().unwrap();
                dc.auth_key = Some([7; 256]);
                session.set_dc_option(&dc).await.unwrap();
                let me = PeerInfo::User {
                    id: 42,
                    auth: Some(PeerAuth::from_hash(99)),
                    bot: Some(false),
                    is_self: Some(true),
                };
                session.cache_peer(me).await.unwrap();
                let channel = PeerInfo::Channel {
                    id: 5,
                    auth: Some(PeerAuth::from_hash(-3)),
                    kind: Some(ChannelKind::Megagroup),
                };
                session.cache_peer(channel).await.unwrap();
                session.cache_peer(PeerInfo::Chat { id: 6 }).await.unwrap();
                session
                    .set_update_state(UpdateState::All(UpdatesState {
                        pts: 1,
                        qts: 2,
                        date: 3,
                        seq: 4,
                        channels: vec![],
                    }))
                    .await
                    .unwrap();
                session
                    .set_update_state(UpdateState::Channel { id: 5, pts: 77 })
                    .await
                    .unwrap();
                session
                    .set_update_state(UpdateState::Primary {
                        pts: 10,
                        date: 11,
                        seq: 12,
                    })
                    .await
                    .unwrap();
            });
        }
        let session = SqlSession::open(&dir).unwrap();
        assert!(session.signed_in());
        assert_eq!(session.home_dc_id().unwrap(), 4);
        assert_eq!(
            session.dc_option(4).unwrap().unwrap().auth_key,
            Some([7; 256])
        );
        rt.block_on(async {
            let state = session.updates_state().await.unwrap();
            assert_eq!(
                (state.pts, state.qts, state.date, state.seq),
                (10, 2, 11, 12)
            );
            assert_eq!(state.channels, vec![ChannelState { id: 5, pts: 77 }]);
            let channel = session
                .peer(PeerId::channel_unchecked(5))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(channel.auth().map(|a| a.hash()), Some(-3));
            assert!(
                session
                    .peer(PeerId::chat_unchecked(6))
                    .await
                    .unwrap()
                    .is_some()
            );
            assert!(
                session
                    .peer(PeerId::user_unchecked(42))
                    .await
                    .unwrap()
                    .is_some()
            );
            assert_eq!(
                session
                    .peer(PeerId::self_user())
                    .await
                    .unwrap()
                    .map(|p| p.id()),
                Some(PeerId::user_unchecked(42))
            );
        });
        session.wipe().unwrap();
        assert!(!SqlSession::open(&dir).unwrap().signed_in());
        let _ = std::fs::remove_file(&dir);
    }
}
