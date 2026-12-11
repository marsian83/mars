use std::mem;
use std::time::{Duration, Instant};

use super::note::{
    self, CRITICAL, DEFAULT_ACTION, IconWearer, Note, Reply, Sound, default_timeout,
};
use super::note_ids::NoteIds;
use super::quiet::Verdict;
use super::toasts::Toasts;

pub(super) const HISTORY_MAX: usize = 50;
const TOASTS_MAX: usize = 3;
const MAYBE_ASKED_AGAIN_AFTER: Duration = Duration::from_millis(300);
const SENT_SHOWN_FOR: Duration = Duration::from_millis(1500);
const POST_SYNC_HINT: &str = "x-canonical-private-synchronous";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CloseReason {
    Expired = 1,
    Dismissed = 2,
    ClosedByApp = 3,
}

impl CloseReason {
    #[must_use]
    pub(super) fn code(self) -> u32 {
        self as u32
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Out {
    Closed { id: u32, reason: CloseReason },
    Invoked { id: u32, key: String },
    Answered { verb: String, id: u32, key: String },
    Replied { id: u32, text: String },
    Token { id: u32, token: String },
    OsdWords(Vec<String>),
    CopyToClipboard(String),
    SaveDnd(bool),
    Sound(Sound),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asking {
    First,
    Again,
}

pub(super) struct Post<'a> {
    pub app: &'a str,
    pub summary: &'a str,
    pub body: &'a str,
    pub icon: &'a str,
    pub icon_wearer: IconWearer,
    pub urgency: i64,
    pub key: Option<&'a str>,
    pub transient: bool,
    pub silent: bool,
    pub actions: &'a [(String, String)],
    pub answer_to: Option<&'a str>,
}

struct Waiting {
    ask_again_at: Instant,
    note: Note,
}

struct SentShown {
    id: u32,
    until: Instant,
}

pub(super) struct Center {
    pub history_newest_first: Vec<Note>,
    toasts: Toasts,
    pub dnd: bool,
    holding_new_notes: bool,
    panel_open: bool,
    pub ids: NoteIds,
    waiting: Vec<Waiting>,
    sent_shown: Vec<SentShown>,
}

impl Center {
    #[must_use]
    pub(super) fn new(dnd: bool) -> Center {
        Center {
            history_newest_first: Vec::new(),
            toasts: Toasts::default(),
            dnd,
            holding_new_notes: false,
            panel_open: false,
            ids: NoteIds::default(),
            waiting: Vec::new(),
            sent_shown: Vec::new(),
        }
    }

    pub(super) fn notify(
        &mut self,
        note: Note,
        asking: Asking,
        verdict: Verdict,
        now: Instant,
    ) -> Vec<Out> {
        let mut out = Vec::new();
        if asking == Asking::Again && !self.ids.is_live(note.id) {
            return out;
        }
        match (verdict, asking) {
            (Verdict::Maybe, Asking::First) => {
                self.waiting.push(Waiting {
                    ask_again_at: now + MAYBE_ASKED_AGAIN_AFTER,
                    note,
                });
            }
            (Verdict::ShownElsewhere, _) => {
                self.forget(note.id);
                self.closed(note.id, CloseReason::Expired, &mut out);
            }
            (Verdict::NotShown | Verdict::Maybe, _) => self.show(note, now, &mut out),
        }
        out
    }

    fn show(&mut self, mut note: Note, now: Instant, out: &mut Vec<Out>) {
        let replacing = self.find(note.id).is_some();
        let before = self.find(note.id).and_then(|shown| shown.reply.clone());
        note.reply = reply_after_replacement(before, note.reply_error.take());
        self.history_newest_first.retain(|kept| kept.id != note.id);
        if !note.transient {
            self.history_newest_first.insert(0, note.clone());
            let kept = HISTORY_MAX.min(self.history_newest_first.len());
            for gone in self.history_newest_first.split_off(kept) {
                self.closed(gone.id, CloseReason::Dismissed, out);
            }
        }
        let quiet = self.dnd || self.holding_new_notes;
        let toasted = !self.panel_open && (!quiet || note.urgency == CRITICAL);
        if toasted {
            if !replacing && note.sound != Sound::Silent {
                out.push(Out::Sound(note.sound.clone()));
            }
            self.show_toast(note, now, out);
        } else if note.transient {
            self.closed(note.id, CloseReason::Dismissed, out);
        }
    }

    pub(super) fn due_waiting(&mut self, now: Instant) -> Vec<Note> {
        let (due, still_waiting): (Vec<_>, Vec<_>) = mem::take(&mut self.waiting)
            .into_iter()
            .partition(|waiting| waiting.ask_again_at <= now);
        self.waiting = still_waiting;
        due.into_iter().map(|waiting| waiting.note).collect()
    }

    pub(super) fn post(&mut self, post: &Post, arrived_epoch_s: f64) -> Note {
        let sync_key = post.key.map(|key| format!("{POST_SYNC_HINT}:{key}"));
        let id = self.ids.assign_live(sync_key);
        let actions = note::split_default(post.actions.to_vec());
        Note {
            id,
            app: post.app.into(),
            app_id: post.app.into(),
            theme_icon: post.icon.into(),
            icon_wearer: post.icon_wearer,
            summary: post.summary.into(),
            body_as_sent: post.body.into(),
            actions_but_default: actions.but_default,
            default: actions.default,
            urgency: post.urgency,
            timeout: default_timeout(post.urgency),
            transient: post.transient,
            resident: false,
            picture_file: None,
            code: None,
            arrived_epoch_s,
            reply: None,
            reply_error: None,
            sound: if post.silent {
                Sound::Silent
            } else {
                note::sound_by_urgency(post.urgency)
            },
            answer_to: post.answer_to.map(String::from),
        }
    }

    fn show_toast(&mut self, note: Note, now: Instant, out: &mut Vec<Out>) {
        self.toasts.show(note, now);
        while self.toasts.len() > TOASTS_MAX {
            let Some(oldest) = self.toasts.oldest() else {
                break;
            };
            self.expire(oldest, out);
        }
    }

    fn expire(&mut self, id: u32, out: &mut Vec<Out>) {
        if self.toasts.remove(id).is_some_and(|note| note.transient) {
            self.closed(id, CloseReason::Dismissed, out);
        }
    }

    pub(super) fn expire_due_toasts(&mut self, now: Instant) -> Vec<Out> {
        let mut out = Vec::new();
        for id in self.toasts.due(now) {
            self.expire(id, &mut out);
        }
        out
    }

    pub(super) fn take_down_sent_replies(&mut self, now: Instant) {
        let (due, still_shown): (Vec<_>, Vec<_>) = mem::take(&mut self.sent_shown)
            .into_iter()
            .partition(|sent| sent.until <= now);
        self.sent_shown = still_shown;
        for sent in due {
            self.forget(sent.id);
        }
    }

    #[must_use]
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        let waiting = self.waiting.iter().map(|waiting| waiting.ask_again_at);
        let sent = self.sent_shown.iter().map(|sent| sent.until);
        self.toasts
            .next_deadline()
            .into_iter()
            .chain(waiting)
            .chain(sent)
            .min()
    }

    pub(super) fn set_hovered(&mut self, hovered: bool, now: Instant) {
        self.toasts.set_hovered(hovered, now);
    }

    pub(super) fn set_panel_open(&mut self, shown: bool) {
        if shown && !self.panel_open {
            self.toasts.clear();
        }
        self.panel_open = shown;
    }

    fn closed(&mut self, id: u32, reason: CloseReason, out: &mut Vec<Out>) {
        if self.ids.end(id) {
            out.push(Out::Closed { id, reason });
        }
    }

    fn forget(&mut self, id: u32) {
        self.history_newest_first.retain(|note| note.id != id);
        self.toasts.remove(id);
        self.sent_shown.retain(|sent| sent.id != id);
    }

    pub(super) fn close_by_app(&mut self, id: u32, now: Instant) -> Vec<Out> {
        let mut out = Vec::new();
        if !self.ids.is_live(id) {
            return out;
        }
        let sending = self
            .find(id)
            .is_some_and(|note| matches!(note.reply, Some(Reply::Sending { .. })));
        if sending {
            self.set_reply(id, &Reply::Sent);
            self.sent_shown.push(SentShown {
                id,
                until: now + SENT_SHOWN_FOR,
            });
        } else {
            self.forget(id);
        }
        self.closed(id, CloseReason::ClosedByApp, &mut out);
        out
    }

    pub(super) fn withdraw(&mut self, key: &str, now: Instant) -> Vec<Out> {
        let sync_key = format!("{POST_SYNC_HINT}:{key}");
        match self.ids.live_with_key(&sync_key) {
            Some(id) => self.close_by_app(id, now),
            None => Vec::new(),
        }
    }

    pub(super) fn dismiss(&mut self, id: u32) -> Vec<Out> {
        let mut out = Vec::new();
        self.forget(id);
        self.closed(id, CloseReason::Dismissed, &mut out);
        out
    }

    pub(super) fn dismiss_latest(&mut self) -> Vec<Out> {
        let mut out = Vec::new();
        if let Some(newest) = self.toasts.newest() {
            self.expire(newest, &mut out);
        }
        out
    }

    pub(super) fn dismiss_all(&mut self) -> Vec<Out> {
        let mut out = Vec::new();
        let shown: Vec<u32> = self.toasts.oldest_first().map(|note| note.id).collect();
        for id in shown {
            self.expire(id, &mut out);
        }
        out
    }

    pub(super) fn clear(&mut self, group: Option<&str>) -> Vec<Out> {
        let mut out = Vec::new();
        let gone: Vec<u32> = self
            .history_newest_first
            .iter()
            .filter(|note| group.is_none_or(|group| group_of(note) == group))
            .map(|note| note.id)
            .collect();
        self.history_newest_first
            .retain(|note| !gone.contains(&note.id));
        for id in gone {
            self.toasts.remove(id);
            self.closed(id, CloseReason::Dismissed, &mut out);
        }
        out
    }

    pub(super) fn set_holding_new_notes(&mut self, held: bool) {
        self.holding_new_notes = held;
    }

    pub(super) fn set_dnd(&mut self, on: bool) -> Vec<Out> {
        let mut out = vec![Out::SaveDnd(on)];
        self.dnd = on;
        if on {
            for id in self.toasts.not_critical() {
                self.expire(id, &mut out);
            }
        }
        if !self.panel_open {
            let (icon, text) = if on {
                ("notifications-disabled-symbolic", "Do Not Disturb On")
            } else {
                (
                    "preferences-system-notifications-symbolic",
                    "Do Not Disturb Off",
                )
            };
            out.push(Out::OsdWords(vec!["show".into(), icon.into(), text.into()]));
        }
        out
    }

    pub(super) fn invoke(&mut self, id: u32, key: &str, token: Option<&str>) -> Option<Vec<Out>> {
        let note = self.find_live(id)?;
        let (has_default, resident) = (note.default, note.resident);
        let answer_to = note.answer_to.clone();
        let mut out = Vec::new();
        if key == DEFAULT_ACTION && !has_default {
            self.toasts.remove(id);
            return Some(out);
        }
        if let Some(token) = token.filter(|token| !token.is_empty()) {
            out.push(Out::Token {
                id,
                token: token.into(),
            });
        }
        out.push(Out::Invoked {
            id,
            key: key.into(),
        });
        if let Some(verb) = answer_to {
            out.push(Out::Answered {
                verb,
                id,
                key: key.into(),
            });
        }
        if !resident {
            out.extend(self.dismiss(id));
        }
        Some(out)
    }

    pub(super) fn reply(&mut self, id: u32, text: &str) -> Option<Vec<Out>> {
        let note = self.find_live(id)?;
        if note.reply_label().is_none() || matches!(note.reply, Some(Reply::Sending { .. })) {
            return None;
        }
        self.set_reply(id, &Reply::Sending { text: text.into() });
        Some(vec![Out::Replied {
            id,
            text: text.into(),
        }])
    }

    fn set_reply(&mut self, id: u32, reply: &Reply) {
        let toast = self.toasts.note_mut(id);
        let kept = self
            .history_newest_first
            .iter_mut()
            .find(|note| note.id == id);
        for note in toast.into_iter().chain(kept) {
            note.reply = Some(reply.clone());
        }
    }

    pub(super) fn copy_code(&mut self, id: u32) -> Option<Vec<Out>> {
        let code = self.find(id)?.code.clone()?;
        self.toasts.remove(id);
        let copied = format!("Copied {code}");
        Some(vec![
            Out::CopyToClipboard(code),
            Out::OsdWords(vec!["show".into(), "edit-copy-symbolic".into(), copied]),
        ])
    }

    fn find(&self, id: u32) -> Option<&Note> {
        self.history_newest_first
            .iter()
            .find(|note| note.id == id)
            .or_else(|| self.toasts().find(|note| note.id == id))
    }

    fn find_live(&self, id: u32) -> Option<&Note> {
        self.find(id).filter(|_| self.ids.is_live(id))
    }

    pub(super) fn toasts(&self) -> impl Iterator<Item = &Note> {
        self.toasts.newest_first()
    }

    pub(super) fn notes(&self) -> impl Iterator<Item = &Note> {
        self.history_newest_first
            .iter()
            .chain(self.toasts.oldest_first())
    }
}

#[must_use]
pub(super) fn group_of(note: &Note) -> &str {
    if note.app_id.is_empty() {
        &note.app
    } else {
        &note.app_id
    }
}

fn reply_after_replacement(before: Option<Reply>, error: Option<String>) -> Option<Reply> {
    match (before, error) {
        (Some(Reply::Sending { text } | Reply::Failed { text, .. }), Some(error)) => {
            Some(Reply::Failed { text, error })
        }
        (before, _) => before,
    }
}
