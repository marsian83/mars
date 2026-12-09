//! Signing in by QR code, as Telegram Desktop does: the phone app scans
//! "tg://login?token=…" (Settings, Devices, Link Desktop Device) and accepts it; the account
//! may then ask for its two-step verification password.
//!
//! auth.exportLoginToken gives a token for ~30 s; when the phone accepts it, an
//! updateLoginToken arrives and the next export answers with the authorization (or with
//! the datacenter the account lives in, where the token is imported).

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

use super::{Tg, app};
use crate::bus::State;

/// How long the code is shown before the daemon gives up (exit 4: nobody scanned it).
const PATIENCE: Duration = Duration::from_secs(5 * 60);

pub enum Outcome {
    SignedIn,
    /// Nobody scanned the code in time.
    GaveUp,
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

/// Remembers who signed in, as grammers does after its own sign-in methods: the user as
/// "self" (that's how the session knows it is signed in) and where the updates stand.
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

/// The password step: waits for `Password(text)` on the bus (tries again on a wrong one).
async fn with_password(tg: &Tg, client: &Client) -> Result<()> {
    let tl::enums::account::Password::Password(info) = client
        .invoke(&tl::functions::account::GetPassword {})
        .await?;
    let mut token = PasswordToken::new(info);
    loop {
        let hint = token.hint().unwrap_or_default().to_string();
        tg.set_state(State::Password, &hint).await;
        let (tx, rx) = tokio::sync::oneshot::channel();
        *tg.password.lock().unwrap() = Some(tx);
        let (password, answer) = rx
            .await
            .map_err(|_| anyhow!("stopped while asking for the password"))?;
        match client.check_password(token, password.as_bytes()).await {
            Ok(_) => {
                let _ = answer.send(Ok(()));
                return Ok(());
            }
            Err(SignInError::InvalidPassword(again)) => {
                let _ = answer.send(Err("That password isn't it".to_string()));
                token = again;
            }
            Err(e) => {
                let _ = answer.send(Err(e.to_string()));
                return Err(anyhow!("password: {e}"));
            }
        }
    }
}

fn wants_password(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Rpc(rpc) if rpc.name == "SESSION_PASSWORD_NEEDED")
}

/// Shows codes until one is scanned (and the password given, if the account has one).
pub async fn by_qr(
    tg: &Tg,
    client: &Client,
    updates: &mut mpsc::Receiver<UpdatesLike>,
) -> Result<Outcome> {
    let started = Instant::now();
    loop {
        if started.elapsed() > PATIENCE {
            return Ok(Outcome::GaveUp);
        }
        let (api_id, api_hash) = app()?;
        let export = tl::functions::auth::ExportLoginToken {
            api_id,
            api_hash: api_hash.to_string(),
            except_ids: Vec::new(),
        };
        let token = match client.invoke(&export).await {
            Ok(token) => token,
            Err(e) if wants_password(&e) => {
                with_password(tg, client).await?;
                return Ok(Outcome::SignedIn);
            }
            Err(e) => return Err(e.into()),
        };
        let wait = match token {
            tl::enums::auth::LoginToken::Token(token) => {
                let code = format!("tg://login?token={}", base64url(&token.token));
                tg.set_state(State::Pairing, &code).await;
                if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                    let _ = std::process::Command::new("qrencode")
                        .args(["-t", "ANSIUTF8", &code])
                        .status();
                }
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs() as i64);
                Duration::from_secs((i64::from(token.expires) - now).clamp(5, 60) as u64)
            }
            tl::enums::auth::LoginToken::MigrateTo(to) => {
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
                        return Ok(Outcome::SignedIn);
                    }
                    Ok(_) => continue,
                    Err(e) if wants_password(&e) => {
                        with_password(tg, client).await?;
                        return Ok(Outcome::SignedIn);
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            tl::enums::auth::LoginToken::Success(done) => {
                signed_in_as(tg, client, done.authorization).await?;
                return Ok(Outcome::SignedIn);
            }
        };
        // Until the code runs out, or something comes (updateLoginToken: it was scanned).
        tokio::select! {
            got = updates.recv() => {
                if got.is_none() {
                    warn!("the connection's updates stopped while signing in");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64url() {
        assert_eq!(super::base64url(b""), "");
        assert_eq!(super::base64url(b"f"), "Zg");
        assert_eq!(super::base64url(b"fo"), "Zm8");
        assert_eq!(super::base64url(b"foo"), "Zm9v");
        assert_eq!(super::base64url(&[0xfb, 0xff]), "-_8");
    }
}
