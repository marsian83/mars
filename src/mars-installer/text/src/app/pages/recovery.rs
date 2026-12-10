use mars_install_proto::Need;
use mars_install_proto::Request;

use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Row;
use crate::draw::Tone;
use crate::draw::qr_rows;
use crate::input::Key;
use crate::words::common;
use crate::words::keys;
use crate::words::recovery;

const GROUP_MARK: char = '-';

#[derive(Default)]
pub(crate) struct RecoveryForm {
    pub(crate) saved: bool,
}

#[must_use]
pub(crate) fn key_lines(key: &str) -> Vec<String> {
    let groups: Vec<&str> = key
        .split(GROUP_MARK)
        .filter(|group| !group.is_empty())
        .collect();
    let half = groups.len().div_ceil(2);
    let (first, second) = groups.split_at(half);
    [first, second]
        .into_iter()
        .filter(|part| !part.is_empty())
        .map(|part| part.join("-"))
        .collect()
}

impl Flow {
    pub(in crate::app) fn recovery_key(&mut self, key: &Key) {
        if *key == Key::Char(' ') {
            self.recovery.saved = !self.recovery.saved;
            self.problem = None;
        }
    }

    pub(in crate::app) fn recovery_proceed(&mut self) {
        if !self.needs(Need::RecoveryKeySaved) {
            self.forward();
            return;
        }
        if self.engine.recovery_key.is_none() {
            self.why = Some(recovery::WAITING.to_owned());
            return;
        }
        if !self.recovery.saved {
            self.why = Some(recovery::TICK_FIRST.to_owned());
            return;
        }
        self.send(Request::RecoveryKeySaved, Pending::RecoverySaved);
    }

    #[must_use]
    pub(in crate::app) fn recovery_page(&self) -> Page {
        let key = self
            .engine
            .recovery_key
            .as_ref()
            .map(mars_install_proto::Secret::expose);
        let mut rows = match key {
            Some(key) => key_lines(key)
                .iter()
                .map(|line| Row::text(line, Tone::Strong))
                .collect(),
            None => vec![Row::text(
                &format!("{} {}", self.spinner(), recovery::WAITING),
                Tone::Quiet,
            )],
        };
        let mark = if self.recovery.saved { "[x] " } else { "[ ] " };
        rows.push(Row::blank());
        rows.push(Row::text(&format!("{mark}{}", recovery::SAVED), Tone::Strong).focused_if(true));
        Page {
            title: recovery::TITLE.to_owned(),
            line: recovery::LINE.to_owned(),
            rows,
            picture: key.map(qr_rows).unwrap_or_default(),
            hints: vec![Hint::new(keys::SPACE, keys::TICK)],
            next: Some(
                Hint::new(keys::ENTER, common::NEXT).on_if(
                    !self.needs(Need::RecoveryKeySaved) || (key.is_some() && self.recovery.saved),
                ),
            ),
            ..Page::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_shows_in_two_lines_of_groups() {
        let lines = key_lines("aaaa-bbbb-cccc-dddd-eeee");
        assert_eq!(lines, ["aaaa-bbbb-cccc", "dddd-eeee"]);
    }
}
