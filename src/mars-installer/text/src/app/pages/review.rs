use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerStatus;
use mars_install_proto::Request;

use super::confirm::Planned;
use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::app::step::Step;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Piece;
use crate::draw::Row;
use crate::draw::Tone;
use crate::format;
use crate::input::Key;
use crate::words;
use crate::words::keys;
use crate::words::review;

const LABEL_WIDTH: usize = 17;

#[derive(Default)]
pub(crate) struct ReviewForm {
    pub(crate) at: usize,
}

struct ReviewLine {
    step: Step,
    label: &'static str,
    value: String,
}

impl Flow {
    fn review_lines(&self) -> Vec<ReviewLine> {
        let values = self.engine.answer_values();
        let keyboard = values
            .and_then(|values| values.keyboard.as_ref())
            .map(|held| {
                self.catalog
                    .keyboard_of(&held.layout, &held.variant)
                    .map_or_else(|| held.layout.clone(), |entry| entry.name.clone())
            });
        let user = values
            .and_then(|values| values.user.as_ref())
            .map(|user| review::account(&user.full_name, &user.name));
        let mut lines = vec![
            ReviewLine {
                step: Step::Disk,
                label: review::DISK,
                value: self.disk_words(),
            },
            ReviewLine {
                step: Step::Keyboard,
                label: review::KEYBOARD,
                value: self.answer_shown(AnswerKind::Keyboard, keyboard),
            },
            ReviewLine {
                step: Step::Account,
                label: review::ACCOUNT,
                value: self.answer_shown(AnswerKind::User, user),
            },
        ];
        if self.encrypt() {
            lines.push(self.passphrase_line());
        }
        if self.catalog.wifi {
            let network = values
                .and_then(|values| values.wifi_ssid.clone())
                .unwrap_or_else(|| review::OFFLINE.to_owned());
            lines.push(ReviewLine {
                step: Step::Wifi,
                label: review::WIFI,
                value: network,
            });
        }
        let zone = values.and_then(|values| values.zone.as_deref()).map(|id| {
            self.catalog.zone(id).map_or_else(
                || id.to_owned(),
                |zone| format!("{} ({})", zone.place.city, zone.offset_at(self.wall)),
            )
        });
        lines.push(ReviewLine {
            step: Step::Zone,
            label: review::ZONE,
            value: self.answer_shown(AnswerKind::Timezone, zone),
        });
        if !self.catalog.themes.is_empty() {
            lines.push(self.look_line());
        }
        lines
    }

    fn passphrase_line(&self) -> ReviewLine {
        let same = self
            .engine
            .state
            .as_ref()
            .is_some_and(|state| state.passphrase_same_as_login);
        let value = if same {
            review::SAME_PASS
        } else {
            review::OWN_PASS
        };
        ReviewLine {
            step: Step::Passphrase,
            label: review::PASSPHRASE,
            value: self.answer_shown(AnswerKind::DiskPassphrase, Some(value.to_owned())),
        }
    }

    fn look_line(&self) -> ReviewLine {
        let theme = self
            .engine
            .answer_values()
            .and_then(|values| values.theme.as_deref())
            .map(|id| {
                self.catalog
                    .theme(id)
                    .map_or_else(|| id.to_owned(), |theme| theme.name.clone())
            });
        ReviewLine {
            step: Step::Look,
            label: review::LOOK,
            value: self.answer_shown(AnswerKind::Theme, theme),
        }
    }

    fn answer_shown(&self, kind: AnswerKind, value: Option<String>) -> String {
        let status = self
            .engine
            .state
            .as_ref()
            .and_then(|state| state.answers.get(&kind));
        match (status, value) {
            (Some(AnswerStatus::Invalid { problems }), _) => words::problem_words(problems),
            (Some(AnswerStatus::Checking), _) => review::CHECKING.to_owned(),
            (Some(AnswerStatus::Valid), Some(value)) => value,
            (Some(AnswerStatus::Valid), None) | (None, _) => review::MISSING.to_owned(),
        }
    }

    fn disk_words(&self) -> String {
        let mars = format::bytes(self.planned_mars_bytes());
        let words = match self.planned() {
            Some(Planned::Shrink { name, .. }) => review::beside(&name, &mars),
            Some(Planned::Free) => review::free(&mars),
            Some(Planned::Erase) | None => review::WHOLE.to_owned(),
        };
        if self.planned_encrypt() {
            words
        } else {
            format!("{words}, {}", review::UNENCRYPTED)
        }
    }

    pub(in crate::app) fn review_key(&mut self, key: &Key) {
        let last = self.review_lines().len().saturating_sub(1);
        match key {
            Key::Up | Key::BackTab => self.review.at = self.review.at.saturating_sub(1),
            Key::Down | Key::Tab => self.review.at = (self.review.at + 1).min(last),
            Key::Char(' ') => {
                let step = self
                    .review_lines()
                    .get(self.review.at)
                    .map(|line| line.step);
                if let Some(step) = step.filter(|step| *step != Step::Disk) {
                    self.go(step);
                }
            }
            _ => {}
        }
    }

    pub(in crate::app) fn review_proceed(&mut self) {
        self.problem = None;
        self.send(Request::Finish, Pending::Finish);
    }

    #[must_use]
    pub(in crate::app) fn review_page(&self) -> Page {
        let mut rows: Vec<Row> = self
            .review_lines()
            .into_iter()
            .enumerate()
            .map(|(at, line)| {
                let mut paras = vec![
                    Para::of(vec![
                        Piece::new(&format!("{:LABEL_WIDTH$}", line.label), Tone::Strong),
                        Piece::new(&line.value, Tone::Plain),
                    ])
                    .hanging(u16::try_from(LABEL_WIDTH).unwrap_or(0)),
                ];
                if line.step == Step::Disk {
                    paras.push(
                        Para::text(review::DISK_LOCKED, Tone::Quiet)
                            .indented(u16::try_from(LABEL_WIDTH).unwrap_or(0)),
                    );
                }
                Row::of(paras).focused_if(at == self.review.at)
            })
            .collect();
        if self.secure_boot_on() {
            rows.push(Row::blank());
            rows.push(Row::text(review::SECURE_BOOT, Tone::Strong));
        }
        Page {
            title: review::TITLE.to_owned(),
            line: review::LINE.to_owned(),
            rows,
            hints: vec![Hint::new(keys::SPACE, keys::CHANGE)],
            next: Some(Hint::new(keys::ENTER, review::INSTALL)),
            ..Page::default()
        }
    }
}
