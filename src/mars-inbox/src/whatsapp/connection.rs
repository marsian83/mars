use crate::lock::lock;
use std::sync::Arc;

use log::{error, info, warn};
use whatsapp_rust::Client;
use whatsapp_rust::types::events::{ConnectFailureReason, LoggedOut};

use super::{APP, EXIT_LOGGED_OUT, Wa, incoming, presence};
use crate::bus::State;
use crate::notify::{self, Notification};

pub(super) async fn on_connected(wa: &Arc<Wa>, client: Arc<Client>) {
    info!("connected");
    presence::reset(wa);
    if let Some(pn) = client.pn() {
        let account = format!("+{}", pn.user_base());
        keep_account(wa, &account);
        if let Some(lid) = client.lid() {
            wa.store.set_meta("lid", lid.user_base()).ok();
        }
        if let Some(bus) = wa.bus() {
            bus.set_account(&account).await;
        }
    }
    wa.set_state(State::Connected, "").await;
    learn_numbers(wa, &client);
    let wa = Arc::clone(wa);
    tokio::spawn(async move { wa.first_sync(&client).await });
}

fn keep_account(wa: &Wa, account: &str) {
    match wa.store.meta("account") {
        Some(was) if was != account => {
            warn!("a different account ({account}) than this store was for: starting it over");
            wa.store.wipe().ok();
            wa.store.set_meta("account", account).ok();
        }
        Some(_) => {}
        None => {
            wa.store.set_meta("account", account).ok();
        }
    }
}

fn learn_numbers(wa: &Arc<Wa>, client: &Arc<Client>) {
    let (named, by) = (Arc::clone(wa), Arc::clone(client));
    tokio::spawn(async move {
        let mut learned = 0;
        for chat in named.store.chats_ending("@lid").unwrap_or_default() {
            if !named.store.has_number(&chat) {
                incoming::know_number(&named, &by, &chat).await;
                learned += usize::from(named.store.has_number(&chat));
            }
        }
        if learned > 0 {
            info!("numbers: {learned} learned");
            if let Some(bus) = named.bus() {
                bus.history("").await;
            }
        }
    });
}

pub(super) async fn on_logged_out(wa: &Wa, event: LoggedOut) {
    if *lock(&wa.leaving) {
        return;
    }
    wa.set_state(State::LoggedOut, "").await;
    let unlinked = matches!(
        event.reason,
        ConnectFailureReason::LoggedOut | ConnectFailureReason::UnknownLogout
    );
    let (title, body) = if unlinked {
        error!("signed out by WhatsApp: this device was unlinked");
        (
            "WhatsApp signed out",
            "This computer was unlinked. Open Inbox to link it again.".to_string(),
        )
    } else {
        error!("WhatsApp refused the connection: {:?}", event.reason);
        (
            "WhatsApp isn't connecting",
            format!(
                "WhatsApp refused the connection ({:?}). It will be tried again at the next login.",
                event.reason
            ),
        )
    };
    notify::send(Notification {
        app: APP,
        icon: "dialog-warning",
        title,
        body: &body,
        critical: true,
        ..Default::default()
    })
    .await
    .ok();
    if unlinked {
        wa.forget_session();
    }
    std::process::exit(EXIT_LOGGED_OUT);
}
