use crate::clock::unix_now;
use crate::lock::lock;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use grammers_client::Client;
use grammers_client::client::{PasswordToken, SignInError};
use grammers_mtsender::InvocationError;
use grammers_session::Session;
use grammers_session::types::{PeerAuth, PeerInfo, UpdateState, UpdatesState};
use grammers_session::updates::UpdatesLike;
use grammers_tl_types as tl;
use log::{info, warn};
use tokio::sync::mpsc;

use super::Tg;
use super::credentials::app;
use crate::bus::State;

const PATIENCE: Duration = Duration::from_mins(5);
const MIN_WAIT: Duration = Duration::from_secs(5);
const MAX_WAIT: Duration = Duration::from_mins(1);
const UPDATES_GONE_PAUSE: Duration = Duration::from_secs(2);

pub(super) enum Outcome {
    SignedIn,
    GaveUp,
}

enum Step {
    SignedIn,
    Again,
    Wait(Duration),
}

fn base64url(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..=chunk.len() {
            out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

async fn signed_in_as(
    tg: &Tg,
    client: &Client,
    auth: tl::enums::auth::Authorization,
) -> Result<()> {
    let tl::enums::auth::Authorization::Authorization(auth) = auth else {
        bail!("Telegram wants a new account made first, in its own app");
    };
    let tl::enums::User::User(user) = auth.user else {
        bail!("signed in as no one")
    };
    tg.session
        .cache_peer(PeerInfo::User {
            id: user.id,
            auth: user.access_hash.map(PeerAuth::from_hash),
            bot: Some(user.bot),
            is_self: Some(true),
        })
        .await
        .map_err(|e| anyhow!("{e}"))?;
    if let Ok(tl::enums::updates::State::State(state)) =
        client.invoke(&tl::functions::updates::GetState {}).await
    {
        let state = UpdatesState {
            pts: state.pts,
            qts: state.qts,
            date: state.date,
            seq: state.seq,
            channels: Vec::new(),
        };
        tg.session
            .set_update_state(UpdateState::All(state))
            .await
            .map_err(|e| anyhow!("{e}"))?;
    }
    Ok(())
}

async fn with_password(tg: &Tg, client: &Client) -> Result<()> {
    let tl::enums::account::Password::Password(info) = client
        .invoke(&tl::functions::account::GetPassword {})
        .await?;
    let mut token = PasswordToken::new(info);
    loop {
        let hint = token.hint().unwrap_or_default().to_string();
        tg.set_state(State::Password, &hint).await;
        let (tx, rx) = tokio::sync::oneshot::channel();
        *lock(&tg.password) = Some(tx);
        let (password, answer) = rx
            .await
            .map_err(|_| anyhow!("stopped while asking for the password"))?;
        match client.check_password(token, password.as_bytes()).await {
            Ok(_) => {
                answer.send(Ok(())).ok();
                return Ok(());
            }
            Err(SignInError::InvalidPassword(again)) => {
                answer.send(Err("That password isn't it".to_string())).ok();
                token = again;
            }
            Err(e) => {
                answer.send(Err(e.to_string())).ok();
                return Err(anyhow!("password: {e}"));
            }
        }
    }
}

fn wants_password(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Rpc(rpc) if rpc.name == "SESSION_PASSWORD_NEEDED")
}

pub(super) async fn by_qr(
    tg: &Tg,
    client: &Client,
    updates: &mut mpsc::Receiver<UpdatesLike>,
) -> Result<Outcome> {
    let started = Instant::now();
    loop {
        if started.elapsed() > PATIENCE {
            return Ok(Outcome::GaveUp);
        }
        match export_token(tg, client).await? {
            Step::SignedIn => return Ok(Outcome::SignedIn),
            Step::Again => {}
            Step::Wait(wait) => wait_for_scan(updates, wait).await,
        }
    }
}

async fn export_token(tg: &Tg, client: &Client) -> Result<Step> {
    let (api_id, api_hash) = app()?;
    let export = tl::functions::auth::ExportLoginToken {
        api_id,
        api_hash: api_hash.to_string(),
        except_ids: Vec::new(),
    };
    let token = match client.invoke(&export).await {
        Ok(token) => token,
        Err(e) if wants_password(&e) => return password_step(tg, client).await,
        Err(e) => return Err(e.into()),
    };
    match token {
        tl::enums::auth::LoginToken::Token(token) => Ok(Step::Wait(show_code(tg, &token).await)),
        tl::enums::auth::LoginToken::MigrateTo(to) => import_token(tg, client, to).await,
        tl::enums::auth::LoginToken::Success(done) => {
            signed_in_as(tg, client, done.authorization).await?;
            Ok(Step::SignedIn)
        }
    }
}

async fn password_step(tg: &Tg, client: &Client) -> Result<Step> {
    with_password(tg, client).await?;
    Ok(Step::SignedIn)
}

async fn show_code(tg: &Tg, token: &tl::types::auth::LoginToken) -> Duration {
    let code = format!("tg://login?token={}", base64url(&token.token));
    tg.set_state(State::Pairing, &code).await;
    if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
        std::process::Command::new("qrencode")
            .args(["-t", "ANSIUTF8", &code])
            .status()
            .ok();
    }
    let lifetime = i64::from(token.expires) - unix_now();
    Duration::from_secs(u64::try_from(lifetime).unwrap_or(0)).clamp(MIN_WAIT, MAX_WAIT)
}

async fn import_token(
    tg: &Tg,
    client: &Client,
    to: tl::types::auth::LoginTokenMigrateTo,
) -> Result<Step> {
    info!(
        "the account lives in datacenter {}: signing in there",
        to.dc_id
    );
    tg.session
        .set_home_dc_id(to.dc_id)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    match client
        .invoke(&tl::functions::auth::ImportLoginToken { token: to.token })
        .await
    {
        Ok(tl::enums::auth::LoginToken::Success(done)) => {
            signed_in_as(tg, client, done.authorization).await?;
            Ok(Step::SignedIn)
        }
        Ok(_) => Ok(Step::Again),
        Err(e) if wants_password(&e) => password_step(tg, client).await,
        Err(e) => Err(e.into()),
    }
}

async fn wait_for_scan(updates: &mut mpsc::Receiver<UpdatesLike>, wait: Duration) {
    tokio::select! {
        got = updates.recv() => {
            if got.is_none() {
                warn!("the connection's updates stopped while signing in");
                tokio::time::sleep(UPDATES_GONE_PAUSE).await;
            }
        }
        () = tokio::time::sleep(wait) => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64url_encodes_without_padding() {
        assert_eq!(super::base64url(b""), "");
        assert_eq!(super::base64url(b"f"), "Zg");
        assert_eq!(super::base64url(b"fo"), "Zm8");
        assert_eq!(super::base64url(b"foo"), "Zm9v");
        assert_eq!(super::base64url(&[0xfb, 0xff]), "-_8");
    }
}
