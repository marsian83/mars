mod app;
mod args;
mod catalog;
mod draw;
mod engine_view;
mod event;
mod field;
mod format;
mod input;
mod link;
mod look;
mod wifi;
mod words;

#[cfg(test)]
mod tests;

use std::env;
use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use jiff::Timestamp;
use ratatui::DefaultTerminal;
use ratatui::crossterm::cursor::Show;
use ratatui::crossterm::event::DisableBracketedPaste;
use ratatui::crossterm::event::EnableBracketedPaste;
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::EnterAlternateScreen;
use ratatui::crossterm::terminal::LeaveAlternateScreen;
use ratatui::crossterm::terminal::disable_raw_mode;
use ratatui::crossterm::terminal::enable_raw_mode;

use crate::app::Effect;
use crate::app::Flow;
use crate::args::Options;
use crate::catalog::Catalog;
use crate::event::Event;
use crate::input::KeyGate;
use crate::link::Link;
use crate::look::Look;
use crate::wifi::Wifi;

const TICK: Duration = Duration::from_millis(100);
const RECONNECT_AFTER: Duration = Duration::from_secs(1);

struct Session {
    flow: Flow,
    look: Look,
    socket: Box<Path>,
    events: Sender<Event>,
    heard: Receiver<Event>,
    keys: Arc<KeyGate>,
    link: Option<Link>,
    wifi: Option<Wifi>,
    next_try: Instant,
    last_tick: Instant,
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let options = Options::parse(&args)?;
    let look = Look::for_terminal(
        env::var("TERM").ok().as_deref(),
        env::var_os("NO_COLOR").is_some(),
    );
    let (events, heard) = mpsc::channel();
    let wifi = if wifi::available() {
        Some(Wifi::start(events.clone()).context("starting the Wi-Fi reader")?)
    } else {
        None
    };
    let catalog = Catalog::read(&options.data, wifi.is_some());
    let mut session = Session {
        flow: Flow::new(catalog, Timestamp::now()),
        look,
        socket: options.socket.into_boxed_path(),
        events,
        heard,
        keys: Arc::new(KeyGate::default()),
        link: None,
        wifi,
        next_try: Instant::now(),
        last_tick: Instant::now(),
    };
    let mut terminal = ratatui::try_init().context("taking over the terminal")?;
    execute!(io::stdout(), EnableBracketedPaste).context("asking for pastes as one event")?;
    let keys = session.events.clone();
    let gate = Arc::clone(&session.keys);
    thread::Builder::new()
        .name("keys".to_owned())
        .spawn(move || input::read_terminal(&keys, &gate))
        .context("starting the key reader")?;
    let ran = session.run(&mut terminal);
    execute!(io::stdout(), DisableBracketedPaste).ok();
    ratatui::restore();
    ran
}

impl Session {
    fn run(&mut self, terminal: &mut DefaultTerminal) -> anyhow::Result<()> {
        loop {
            self.connect_when_due();
            if self.carry_out_effects(terminal)? {
                return Ok(());
            }
            let look = self.look;
            let page = self.flow.page();
            terminal
                .draw(|frame| {
                    let area = frame.area();
                    if let Some(cursor) = draw::render(&page, area, frame.buffer_mut(), look) {
                        frame.set_cursor_position(cursor);
                    }
                })
                .context("drawing the screen")?;
            match self.heard.recv_timeout(TICK) {
                Ok(event) => self.handle(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            if self.last_tick.elapsed() >= TICK {
                self.last_tick = Instant::now();
                self.flow.tick(Timestamp::now());
            }
        }
    }

    fn connect_when_due(&mut self) {
        if self.link.is_some() || Instant::now() < self.next_try {
            return;
        }
        match Link::connect(&self.socket, self.events.clone()) {
            Ok(link) => {
                self.link = Some(link);
                self.flow.connected();
            }
            Err(_) => self.next_try = Instant::now() + RECONNECT_AFTER,
        }
    }

    fn carry_out_effects(&mut self, terminal: &mut DefaultTerminal) -> anyhow::Result<bool> {
        for effect in self.flow.take_effects() {
            match effect {
                Effect::Send(msg) => {
                    if let Some(link) = &mut self.link {
                        link.send_unless_gone(&msg);
                    }
                }
                Effect::Wifi(command) => {
                    if let Some(wifi) = &self.wifi {
                        wifi.order(command);
                    }
                }
                Effect::Terminal(argv) => self.hand_over(terminal, &argv)?,
                Effect::Quit => return Ok(true),
            }
        }
        Ok(false)
    }

    fn hand_over(&mut self, terminal: &mut DefaultTerminal, argv: &[String]) -> anyhow::Result<()> {
        let Some((program, args)) = argv.split_first() else {
            return Ok(());
        };
        self.keys.pause();
        execute!(
            io::stdout(),
            DisableBracketedPaste,
            LeaveAlternateScreen,
            Show
        )
        .context("giving the terminal to the command")?;
        disable_raw_mode().context("giving the terminal to the command")?;
        let started = Command::new(program).args(args).status().is_ok();
        enable_raw_mode().context("taking the terminal back")?;
        execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste)
            .context("taking the terminal back")?;
        terminal.clear().context("taking the terminal back")?;
        self.keys.resume();
        self.flow.terminal_closed(started);
        Ok(())
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Key(key) => self.flow.press(&key),
            Event::Resized => {}
            Event::Engine(msg) => self.flow.hear(msg),
            Event::EngineLost => {
                self.link = None;
                self.flow.lost();
                self.next_try = Instant::now() + RECONNECT_AFTER;
            }
            Event::Wifi(news) => self.flow.hear_wifi(news),
        }
    }
}
