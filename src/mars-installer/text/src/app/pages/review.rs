use mars_install_proto::Request;

use super::disk_option::OptionKind;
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
        let mut lines = vec![
            ReviewLine {
                step: Step::Disk,
                label: review::DISK,
                value: self.disk_words(),
            },
            ReviewLine {
                step: Step::Keyboard,
                label: review::KEYBOARD,
                value: self
                    .chosen_keyboard()
                    .map(|entry| entry.name.clone())
                    .unwrap_or_default(),
            },
            ReviewLine {
                step: Step::Account,
                label: review::ACCOUNT,
                value: review::account(
                    self.account.full_name.text().trim(),
                    self.account.user_name.text(),
                ),
            },
        ];
        if self.encrypt() {
            let value = if self.passphrase.same {
                review::SAME_PASS
            } else {
                review::OWN_PASS
            };
            lines.push(ReviewLine {
                step: Step::Passphrase,
                label: review::PASSPHRASE,
                value: value.to_owned(),
            });
        }
        if self.catalog.wifi {
            lines.push(ReviewLine {
                step: Step::Wifi,
                label: review::WIFI,
                value: self.wifi.connected().unwrap_or(review::OFFLINE).to_owned(),
            });
        }
        let zone = self
            .catalog
            .zone(&self.zone.chosen)
            .map(|zone| format!("{} ({})", zone.place.city, zone.offset_at(self.wall)));
        lines.push(ReviewLine {
            step: Step::Zone,
            label: review::ZONE,
            value: zone.unwrap_or_default(),
        });
        if let Some(theme) = self.catalog.themes.get(self.look.at) {
            lines.push(ReviewLine {
                step: Step::Look,
                label: review::LOOK,
                value: theme.name.clone(),
            });
        }
        lines
    }

    fn disk_words(&self) -> String {
        let mars = format::bytes(self.disk.mars_bytes);
        let words = match self.chosen_option().map(|option| option.kind) {
            Some(OptionKind::Shrink(offer)) => review::beside(&offer.name, &mars),
            Some(OptionKind::Free(_)) => review::free(&mars),
            Some(OptionKind::Whole) | None => review::WHOLE.to_owned(),
        };
        if self.encrypt() {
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
        let rows = self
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
