use mars_install_proto::Answer;
use mars_install_proto::Request;
use zeroize::Zeroizing;

use super::labelled::labelled_field;
use crate::app::flow::Effect;
use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Piece;
use crate::draw::Row;
use crate::draw::Tone;
use crate::field::TextField;
use crate::input::Key;
use crate::wifi::JoinResult;
use crate::wifi::Network;
use crate::wifi::WifiCommand;
use crate::wifi::WifiNews;
use crate::words::common;
use crate::words::keys;
use crate::words::wifi;

const ROWS_SHOWN: usize = 5;
const SUB_INDENT: u16 = 4;

#[derive(Default)]
pub(crate) struct WifiForm {
    pub(crate) networks: Vec<Network>,
    pub(crate) listed: bool,
    pub(crate) joining: Option<String>,
    pub(crate) failed: Option<JoinResult>,
    pub(crate) asking: Option<String>,
    pub(crate) password: TextField,
    pub(crate) at: usize,
}

impl WifiForm {
    pub(crate) fn hear(&mut self, news: WifiNews) {
        match news {
            WifiNews::Listed(networks) => {
                self.networks = networks;
                self.listed = true;
            }
            WifiNews::Joined(result) => {
                self.joining = None;
                self.failed = (result != JoinResult::Joined).then_some(result);
                if result == JoinResult::Joined {
                    self.asking = None;
                    self.password.clear();
                }
            }
        }
    }

    #[must_use]
    pub(crate) fn connected(&self) -> Option<&str> {
        self.networks
            .iter()
            .find(|network| network.connected)
            .map(|network| network.ssid.as_str())
    }

    #[must_use]
    fn shown(&self) -> Vec<&Network> {
        let mut shown: Vec<&Network> = self.networks.iter().collect();
        shown.sort_by(|left, right| {
            right
                .connected
                .cmp(&left.connected)
                .then(right.bars.cmp(&left.bars))
        });
        shown.truncate(ROWS_SHOWN);
        shown
    }

    #[must_use]
    pub(crate) fn takes_keys(&self) -> bool {
        self.asking.is_some()
    }
}

impl Flow {
    pub(in crate::app) fn wifi_key(&mut self, key: &Key) {
        if self.wifi.asking.is_some() {
            match key {
                Key::Enter => self.join_asked(),
                Key::Escape => {
                    self.wifi.asking = None;
                    self.wifi.password.clear();
                }
                _ => {
                    self.wifi.password.edit(key);
                }
            }
            return;
        }
        let count = self.wifi.shown().len();
        match key {
            Key::Up | Key::BackTab => self.wifi.at = self.wifi.at.saturating_sub(1),
            Key::Down | Key::Tab => self.wifi.at = (self.wifi.at + 1).min(count.saturating_sub(1)),
            Key::Char(' ') => self.pick_network(),
            _ => {}
        }
    }

    fn pick_network(&mut self) {
        let Some(network) = self
            .wifi
            .shown()
            .get(self.wifi.at)
            .map(|network| (*network).clone())
        else {
            return;
        };
        self.problem = None;
        if network.connected || self.wifi.joining.is_some() {
            return;
        }
        if network.secure {
            self.wifi.asking = Some(network.ssid);
            self.wifi.password.clear();
            self.wifi.failed = None;
            return;
        }
        self.join(network.ssid, Zeroizing::default());
    }

    fn join_asked(&mut self) {
        let Some(ssid) = self.wifi.asking.clone() else {
            return;
        };
        if self.wifi.password.is_empty() || self.wifi.joining.is_some() {
            return;
        }
        let password = Zeroizing::new(self.wifi.password.text().to_owned());
        self.join(ssid, password);
    }

    fn join(&mut self, ssid: String, password: Zeroizing<String>) {
        self.wifi.joining = Some(ssid.clone());
        self.wifi.failed = None;
        self.effects
            .push(Effect::Wifi(WifiCommand::Join { ssid, password }));
    }

    pub(in crate::app) fn wifi_proceed(&mut self) {
        let ssid = self.wifi.connected().map(str::to_owned);
        let answer = Answer::Wifi {
            copy_profile: ssid.is_some(),
            ssid,
        };
        self.send(Request::Answer { answer }, Pending::Wifi);
    }

    #[must_use]
    pub(in crate::app) fn wifi_page(&self) -> Page {
        let online = self.wifi.connected().is_some();
        let hints = if self.wifi.asking.is_some() {
            vec![
                Hint::new(keys::ENTER, wifi::JOIN),
                Hint::new(keys::ESCAPE, common::BACK),
            ]
        } else {
            vec![Hint::new(keys::SPACE, wifi::JOIN)]
        };
        let next = if online { common::NEXT } else { common::SKIP };
        Page {
            title: wifi::TITLE.to_owned(),
            line: wifi::LINE.to_owned(),
            rows: self.wifi_rows(),
            hints,
            next: Some(Hint::new(keys::ENTER, next).on_if(self.wifi.asking.is_none())),
            ..Page::default()
        }
    }

    fn wifi_rows(&self) -> Vec<Row> {
        let shown = self.wifi.shown();
        let mut rows = vec![Row::text(wifi::NETWORKS, Tone::Strong)];
        if shown.is_empty() {
            let line = if self.wifi.listed {
                wifi::NONE.to_owned()
            } else {
                format!("{} {}", self.spinner(), wifi::LOOKING)
            };
            rows.push(Row::text(&line, Tone::Quiet));
            return rows;
        }
        for (at, network) in shown.into_iter().enumerate() {
            let asked = self.wifi.asking.as_deref() == Some(network.ssid.as_str());
            let mark = if network.connected { "(*) " } else { "( ) " };
            rows.push(
                Row::of(vec![
                    Para::of(vec![
                        Piece::new(mark, Tone::Strong),
                        Piece::new(&network.ssid, Tone::Strong),
                    ]),
                    Para::text(self.network_sub(network), Tone::Quiet).indented(SUB_INDENT),
                ])
                .focused_if(at == self.wifi.at && !asked),
            );
            if asked {
                let note = self.wifi.failed.map(|failed| {
                    let words = match failed {
                        JoinResult::NotFound => wifi::NOT_FOUND,
                        JoinResult::Failed | JoinResult::Joined => wifi::JOIN_FAILED,
                    };
                    (words.to_owned(), Tone::Danger)
                });
                rows.push(
                    labelled_field(
                        &wifi::password_for(&network.ssid),
                        &self.wifi.password,
                        true,
                        None,
                        note,
                    )
                    .focused_if(true),
                );
            }
        }
        rows
    }

    fn network_sub(&self, network: &Network) -> &'static str {
        if network.connected {
            wifi::CONNECTED
        } else if self.wifi.joining.as_deref() == Some(network.ssid.as_str()) {
            wifi::JOINING
        } else if network.secure {
            wifi::SECURED
        } else {
            wifi::OPEN
        }
    }
}
