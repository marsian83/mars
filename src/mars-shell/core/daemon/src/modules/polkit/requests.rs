use std::collections::VecDeque;
use std::mem;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

use super::agent::{AgentError, Begin};
use super::helper::{Abandoned, HelperPlace, HelperSaid};
use super::request::{self, Request};
use super::serving::UiView;
use super::talk::{Heard, Talk};
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::modules::fingerprint::{self, TouchOffer};
use crate::util::send_if_listening;

const NO_UI_FOR: Duration = Duration::from_secs(10);
const UI_GONE_MID_TALK_FOR: Duration = Duration::from_secs(30);
const MISSES_BEFORE_PASSWORD_ONLY: u32 = 10;
const AN_UNUSED_OFFER_MAY_BE_TAKEN_FOR: Duration = Duration::from_secs(12);
const WRONG_PASSWORD: &str = "Incorrect password, try again";

pub(super) struct Offered {
    prompt: String,
    offer: TouchOffer,
}

pub(super) struct Requests {
    hub: Hub,
    owner: &'static str,
    helper: HelperPlace,
    queue: VecDeque<Request>,
    talk: Option<Talk>,
    abandoned: Option<(String, Abandoned)>,
    offering: Option<String>,
    unused_offer_until: Option<Instant>,
    offered: UnboundedSender<Offered>,
    ui: UiView,
    misses_in_a_row: u32,
    give_up_at: Option<Instant>,
}

impl Requests {
    pub(super) fn new(
        hub: Hub,
        owner: &'static str,
        helper: HelperPlace,
        ui: UiView,
        offered: UnboundedSender<Offered>,
    ) -> Requests {
        Requests {
            hub,
            owner,
            helper,
            queue: VecDeque::new(),
            talk: None,
            abandoned: None,
            offering: None,
            unused_offer_until: None,
            offered,
            ui,
            misses_in_a_row: 0,
            give_up_at: None,
        }
    }

    #[must_use]
    pub(super) fn give_up_at(&self) -> Option<Instant> {
        self.give_up_at
    }

    #[must_use]
    pub(super) fn wake_at(&self) -> Option<Instant> {
        let waiting = self.talk.is_none() && self.offering.is_none() && !self.queue.is_empty();
        self.unused_offer_until.filter(|_| waiting && self.ui.here)
    }

    pub(super) async fn next_said(&mut self) -> Option<HelperSaid> {
        let Requests {
            talk, abandoned, ..
        } = self;
        let said = {
            let talking = async {
                match talk.as_mut() {
                    Some(talk) => talk.next_said().await,
                    None => std::future::pending().await,
                }
            };
            let abandoned_ended = async {
                match abandoned.as_mut() {
                    Some((_, step)) => step.ended().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                said = talking => Some(said),
                () = abandoned_ended => None,
            }
        };
        if said.is_none() {
            log::info!("polkit: the helper of an abandoned fingerprint step ended");
            *abandoned = None;
        }
        said
    }

    pub(super) async fn begin(&mut self, begin: Begin) {
        let Some(request) = Request::shown(begin, &self.hub, self.owner).await else {
            return;
        };
        self.queue.push_back(request);
        self.go_on().await;
    }

    pub(super) async fn go_on(&mut self) {
        if self.talk.is_some() || self.offering.is_some() || self.queue.is_empty() {
            return;
        }
        if !self.ui.here {
            self.give_up_at
                .get_or_insert_with(|| Instant::now() + NO_UI_FOR);
            return;
        }
        while self.talk.is_none() && self.offering.is_none() {
            let Some(front) = self.queue.front() else {
                return;
            };
            let mine = front.mine;
            if self.may_offer_a_touch(front) {
                self.offer_touch();
            } else if mine && self.an_unused_offer_may_be_taken() {
                return;
            } else {
                self.open_front().await;
            }
        }
    }

    fn may_offer_a_touch(&self, front: &Request) -> bool {
        front.may_touch && !self.ui.locked && self.misses_in_a_row < MISSES_BEFORE_PASSWORD_ONLY
    }

    fn an_unused_offer_may_be_taken(&mut self) -> bool {
        let fresh = self
            .unused_offer_until
            .is_some_and(|until| Instant::now() < until);
        if !fresh {
            self.unused_offer_until = None;
        }
        fresh
    }

    fn offer_touch(&mut self) {
        let Some(front) = self.queue.front() else {
            return;
        };
        let prompt = front.prompt.clone();
        let offered = self.offered.clone();
        self.offering = Some(prompt.clone());
        crate::stall::spawn(self.owner, async move {
            let offer = fingerprint::offer_touch().await;
            send_if_listening(&offered, Offered { prompt, offer });
        });
    }

    pub(super) async fn offered(&mut self, offered: Offered) {
        let made = matches!(offered.offer, TouchOffer::Made);
        if made {
            self.unused_offer_until = Some(Instant::now() + AN_UNUSED_OFFER_MAY_BE_TAKEN_FOR);
        }
        if self.offering.as_deref() != Some(offered.prompt.as_str()) {
            return;
        }
        self.offering = None;
        if let TouchOffer::Refused(failure) = offered.offer {
            log::info!("polkit: the reader isn't offered, so the password is asked: {failure}");
        }
        let front = self
            .queue
            .front_mut()
            .filter(|front| front.prompt == offered.prompt);
        if let Some(front) = front {
            if made && !self.ui.locked {
                if self.ui.here {
                    self.open_front().await;
                }
            } else {
                if made {
                    log::info!(
                        "polkit: the screen locked while the reader was offered; the password is asked once the offer is stale"
                    );
                }
                front.may_touch = false;
            }
        }
        self.go_on().await;
    }

    async fn open_front(&mut self) {
        let Some(front) = self.queue.front_mut() else {
            return;
        };
        front.answered = false;
        match Talk::open(&self.helper, &front.user, &front.cookie).await {
            Ok(talk) => {
                self.talk = Some(talk);
                self.update_front(&Talk::starting_row());
            }
            Err(error) => {
                log::warn!("polkit: the helper didn't start: {error}");
                self.finish_front(Err(AgentError::dismissed()));
            }
        }
    }

    fn update_front(&self, change: &Value) {
        if let Some(front) = self.queue.front() {
            self.hub.prompt_update(&front.prompt, change);
        }
    }

    pub(super) async fn said(&mut self, said: HelperSaid) {
        let Some(talk) = self.talk.as_mut() else {
            return;
        };
        let heard = talk.heard(said);
        if talk.in_fingerprint_step() {
            self.unused_offer_until = None;
        }
        if self.ui.locked && talk.in_fingerprint_step() {
            log::info!(
                "polkit: a fingerprint step while the screen is locked; the request is dismissed"
            );
            self.dismiss(0).await;
            return;
        }
        match heard {
            Heard::Hidden => {}
            Heard::Shows(change) => self.update_front(&change),
            Heard::Missed(change) => {
                self.misses_in_a_row = self.misses_in_a_row.saturating_add(1);
                self.update_front(&change);
            }
            Heard::Gained => {
                self.misses_in_a_row = 0;
                self.talk = None;
                self.finish_front(Ok(()));
                self.go_on().await;
            }
            Heard::NotGained => self.not_gained().await,
        }
    }

    async fn not_gained(&mut self) {
        self.talk = None;
        let Some(front) = self.queue.front_mut() else {
            return;
        };
        if !front.answered {
            self.finish_front(Err(AgentError::dismissed()));
            self.go_on().await;
            return;
        }
        front.failed += 1;
        let failed = front.failed;
        self.update_front(&json!({"error": WRONG_PASSWORD, "info": null, "failed": failed}));
        self.go_on().await;
    }

    pub(super) async fn answer(&mut self, cmd: Cmd) {
        let id = cmd.args["id"].as_str().unwrap_or_default();
        let text = cmd.args["text"].as_str().unwrap_or_default();
        if text.is_empty() {
            return cmd.reply.err(CmdError::bad_request(
                "an empty password is never sent: PAM counts it as a failed login".into(),
            ));
        }
        if text.contains('\n') {
            return cmd
                .reply
                .err(CmdError::bad_request("a password is one line".into()));
        }
        let Some(front) = self.queue.front_mut().filter(|front| front.prompt == id) else {
            return cmd
                .reply
                .err(CmdError::not_found(format!("{id} isn't asking")));
        };
        let not_asking_yet = || CmdError::bad_request(format!("{id} isn't asking yet"));
        let Some(talk) = self.talk.as_mut() else {
            return cmd.reply.err(not_asking_yet());
        };
        let Ok(change) = talk.answer(text).await else {
            return cmd.reply.err(not_asking_yet());
        };
        front.answered = true;
        self.update_front(&change);
        cmd.reply.ok(json!({}));
    }

    pub(super) async fn use_password(&mut self, cmd: Cmd) {
        let id = cmd.args["id"].as_str().unwrap_or_default();
        let Some(at) = self.queue.iter().position(|request| request.prompt == id) else {
            return cmd
                .reply
                .err(CmdError::not_found(format!("no prompt {id}")));
        };
        let touching = at == 0 && self.talk.as_ref().is_some_and(Talk::is_touching);
        let Some(front) = self.queue.front_mut().filter(|_| touching) else {
            return cmd.reply.err(CmdError::bad_request(format!(
                "{id} isn't waiting for a touch"
            )));
        };
        front.may_touch = false;
        let prompt = front.prompt.clone();
        if let Some(talk) = self.talk.take() {
            self.abandoned = Some((prompt, talk.abandon()));
        }
        self.update_front(&json!({"info": null, "error": null}));
        self.open_front().await;
        self.go_on().await;
        cmd.reply.ok(json!({}));
    }

    pub(super) async fn cancel_prompt(&mut self, cmd: Cmd) {
        let id = cmd.args["id"].as_str().unwrap_or_default();
        let Some(at) = self.queue.iter().position(|request| request.prompt == id) else {
            return cmd
                .reply
                .err(CmdError::not_found(format!("no prompt {id}")));
        };
        self.dismiss(at).await;
        cmd.reply.ok(json!({}));
    }

    pub(super) async fn cancel_cookie(&mut self, cookie: &str) {
        while let Some(at) = self
            .queue
            .iter()
            .position(|request| request.cookie == cookie)
        {
            self.dismiss(at).await;
        }
    }

    async fn dismiss(&mut self, at: usize) {
        if at == 0 {
            self.talk = None;
        }
        let Some(request) = self.queue.remove(at) else {
            return;
        };
        self.hub.prompt_remove(&request.prompt);
        request::refuse(request.verdict);
        self.go_on().await;
    }

    pub(super) async fn ui_changed(&mut self, now: UiView) {
        let was = mem::replace(&mut self.ui, now);
        if now.locked && !was.locked && self.front_may_take_a_touch() {
            log::info!(
                "polkit: the screen locked while the reader could approve; the request is dismissed"
            );
            self.dismiss(0).await;
        }
        if was.here && !now.here {
            self.ui_went();
        }
        if now.here {
            self.give_up_at = None;
        }
        self.go_on().await;
    }

    fn front_may_take_a_touch(&self) -> bool {
        let abandoned_step_lives = self.queue.front().is_some_and(|front| {
            self.abandoned
                .as_ref()
                .is_some_and(|(prompt, _)| *prompt == front.prompt)
        });
        abandoned_step_lives || self.talk.as_ref().is_some_and(Talk::in_fingerprint_step)
    }

    fn ui_went(&mut self) {
        if self.talk.is_some() {
            log::warn!(
                "polkit: the ui went mid-conversation; it is cancelled in {} s unless the ui comes back",
                UI_GONE_MID_TALK_FOR.as_secs()
            );
            self.give_up_at = Some(Instant::now() + UI_GONE_MID_TALK_FOR);
        } else if !self.queue.is_empty() {
            self.give_up_at = Some(Instant::now() + NO_UI_FOR);
        }
    }

    pub(super) fn give_up(&mut self) {
        self.give_up_at = None;
        if self.talk.take().is_some() {
            log::error!(
                "polkit: no ui came back; the conversation is cancelled, which PAM counts as a failed login"
            );
        } else {
            log::warn!("polkit: no ui to ask the password; dismissed before PAM started");
        }
        while let Some(request) = self.queue.pop_front() {
            self.hub.prompt_remove(&request.prompt);
            request::refuse(request.verdict);
        }
    }

    fn finish_front(&mut self, verdict: Result<(), AgentError>) {
        let Some(request) = self.queue.pop_front() else {
            return;
        };
        self.hub.prompt_remove(&request.prompt);
        if request.verdict.send(verdict).is_err() {
            log::debug!("polkit: polkitd stopped waiting for {}", request.prompt);
        }
    }
}
