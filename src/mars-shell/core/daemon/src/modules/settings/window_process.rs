use serde::Serialize;
use serde_json::{Map, Value, json};

use super::watched::{self, Watched};
use crate::mailbox::CmdError;
use crate::module::Ctx;

const HELD_LIMIT: usize = 16;

pub struct Window {
    pub label: &'static str,
    pub app: &'static str,
    pub desktop_id: &'static str,
    pub lock_file: &'static str,
    pub events: &'static str,
    pub show: &'static str,
    pub close_all: &'static str,
}

pub trait Requested: Serialize {
    fn token(&self) -> Option<&str>;
}

pub struct WindowProcess<R> {
    window: &'static Window,
    watched: Option<Watched>,
    starting: bool,
    ready: bool,
    held: Vec<R>,
}

impl<R: Requested> WindowProcess<R> {
    #[must_use]
    pub fn new(window: &'static Window) -> Self {
        Self {
            window,
            watched: None,
            starting: false,
            ready: false,
            held: Vec::new(),
        }
    }

    pub fn state(&self) -> Map<String, Value> {
        let mut state = Map::new();
        state.insert("running".into(), json!(self.watched.is_some()));
        state.insert("ready".into(), json!(self.ready));
        state.insert("held".into(), json!(self.held.len()));
        state
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    pub fn dead(&mut self) -> bool {
        self.watched
            .as_mut()
            .is_some_and(|watched| !watched.alive())
    }

    fn lost(&mut self) {
        self.watched = None;
        self.starting = false;
        self.ready = false;
    }

    pub fn running(&mut self, ctx: &Ctx) -> bool {
        if self.dead() {
            self.lost();
        }
        if self.watched.is_none() {
            self.watched = Watched::adopted(&watched::lock_path(ctx, self.window.lock_file));
        }
        self.watched.is_some()
    }

    pub fn left(&mut self) {
        self.ready = false;
    }

    pub fn announced(&mut self, ctx: &Ctx) {
        self.running(ctx);
        self.starting = false;
        self.ready = true;
        self.flush(ctx);
    }

    pub fn show(&mut self, ctx: &Ctx, request: R) -> Result<(), CmdError> {
        if self.running(ctx) && self.ready {
            ctx.event(self.window.events, self.window.show, json!(request));
            return Ok(());
        }
        let token = request.token().map(ToString::to_string);
        self.hold(request);
        if self.watched.is_none() {
            self.start(ctx, token.as_deref())?;
        }
        Ok(())
    }

    pub fn start(&mut self, ctx: &Ctx, token: Option<&str>) -> Result<(), CmdError> {
        let window = self.window;
        self.starts(Watched::started(ctx, window.app, window.desktop_id, token))
    }

    pub fn start_hidden(&mut self, ctx: &Ctx) -> Result<(), CmdError> {
        let window = self.window;
        self.starts(Watched::started_hidden(ctx, window.app, window.desktop_id))
    }

    fn starts(&mut self, started: Result<Watched, CmdError>) -> Result<(), CmdError> {
        self.ready = false;
        match started {
            Ok(started) => {
                self.watched = Some(started);
                self.starting = true;
                Ok(())
            }
            Err(error) => {
                self.held.clear();
                Err(error)
            }
        }
    }

    pub fn close_all(&mut self, ctx: &Ctx) {
        self.held.clear();
        if self.running(ctx) {
            ctx.event(self.window.events, self.window.close_all, json!({}));
        }
    }

    pub async fn ended(&mut self) -> String {
        match &mut self.watched {
            Some(watched) => watched.ended().await,
            None => std::future::pending().await,
        }
    }

    pub fn is_watching(&self) -> bool {
        self.watched.is_some()
    }

    pub fn gone(&mut self, ctx: &Ctx) {
        let label = self.window.label;
        let never_ready = std::mem::take(&mut self.starting);
        self.lost();
        if never_ready && !self.held.is_empty() {
            log::warn!(
                "{label}: the window process ended before it was ready: {} requests dropped",
                self.held.len()
            );
            self.held.clear();
        }
        if let Some(last) = self.held.last() {
            let token = last.token().map(ToString::to_string);
            if let Err(error) = self.start(ctx, token.as_deref()) {
                log::warn!("{label}: starting again: {}", error.msg);
            }
        }
    }

    fn hold(&mut self, request: R) {
        if self.held.len() == HELD_LIMIT {
            log::warn!(
                "{}: {HELD_LIMIT} requests wait already: the oldest is dropped",
                self.window.label
            );
            self.held.remove(0);
        }
        self.held.push(request);
    }

    fn flush(&mut self, ctx: &Ctx) {
        for request in self.held.drain(..) {
            ctx.event(self.window.events, self.window.show, json!(request));
        }
    }
}
