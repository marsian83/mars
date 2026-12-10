use mars_install_proto::Disk;
use mars_install_proto::DiskId;
use mars_install_proto::Request;
use mars_install_proto::ShrinkCheckStatus;

use super::disk_option::DiskOption;
use super::disk_option::OptionId;
use super::disk_option::OptionKind;
use super::disk_option::SIZE_LEAP;
use super::disk_option::SIZE_STEP;
use super::disk_option::has_room;
use super::disk_option::options_of;
use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Piece;
use crate::draw::Row;
use crate::draw::Tone;
use crate::format;
use crate::input::Key;
use crate::words;
use crate::words::common;
use crate::words::disk;
use crate::words::keys;

const MARK_WIDTH: u16 = 4;
const SUB_INDENT: u16 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiskControl {
    Disk,
    Option(OptionId),
    Size,
    Check,
    Encrypt,
}

pub(crate) struct DiskForm {
    pub(crate) disk: Option<DiskId>,
    pub(crate) option: Option<OptionId>,
    pub(crate) mars_bytes: u64,
    pub(crate) encrypt: bool,
    pub(crate) focus: Option<DiskControl>,
}

impl Default for DiskForm {
    fn default() -> Self {
        Self {
            disk: None,
            option: None,
            mars_bytes: 0,
            encrypt: true,
            focus: None,
        }
    }
}

impl Flow {
    #[must_use]
    pub(in crate::app) fn disks(&self) -> &[Disk] {
        self.engine
            .machine
            .as_ref()
            .map_or(&[], |machine| machine.disks.as_slice())
    }

    #[must_use]
    pub(in crate::app) fn chosen_disk(&self) -> Option<&Disk> {
        let id = self.disk.disk.as_ref()?;
        self.disks().iter().find(|entry| entry.id == *id)
    }

    #[must_use]
    pub(in crate::app) fn disk_options(&self) -> Vec<DiskOption> {
        self.chosen_disk()
            .map(|entry| options_of(entry, self.engine.shrink_check.as_ref()))
            .unwrap_or_default()
    }

    #[must_use]
    pub(in crate::app) fn chosen_option(&self) -> Option<DiskOption> {
        let id = self.disk.option?;
        self.disk_options()
            .into_iter()
            .find(|option| option.id() == id)
    }

    fn disk_controls(&self) -> Vec<DiskControl> {
        let options = self.disk_options();
        let mut controls = Vec::new();
        if self.disks().len() > 1 {
            controls.push(DiskControl::Disk);
        }
        controls.extend(
            options
                .iter()
                .map(|option| DiskControl::Option(option.id())),
        );
        if let Some(offer) = self.chosen_option().as_ref().and_then(DiskOption::shrink) {
            if offer.needs_check {
                controls.push(DiskControl::Check);
            } else if offer.mars_most() > offer.mars_least() {
                controls.push(DiskControl::Size);
            }
        }
        if !options.is_empty() {
            controls.push(DiskControl::Encrypt);
        }
        controls
    }

    pub(in crate::app) fn disk_settle(&mut self) {
        if self.chosen_disk().is_none() {
            let disks = self.disks();
            let best = disks
                .iter()
                .find(|entry| !entry.removable && has_room(entry))
                .or_else(|| disks.iter().find(|entry| has_room(entry)))
                .or_else(|| disks.first());
            let Some(best) = best.map(|entry| entry.id.clone()) else {
                return;
            };
            self.disk.disk = Some(best);
        }
        if !self.chosen_option().is_some_and(|option| option.usable) {
            let open = self
                .disk_options()
                .iter()
                .find(|option| option.usable)
                .map(DiskOption::id);
            self.pick_option(open);
        }
        if let Some(offer) = self.chosen_option().as_ref().and_then(DiskOption::shrink) {
            self.disk.mars_bytes = offer.settled(self.disk.mars_bytes);
        }
        let controls = self.disk_controls();
        if !self
            .disk
            .focus
            .is_some_and(|focus| controls.contains(&focus))
        {
            self.disk.focus = self
                .disk
                .option
                .map(DiskControl::Option)
                .filter(|focus| controls.contains(focus))
                .or_else(|| controls.first().copied());
        }
    }

    fn pick_option(&mut self, id: Option<OptionId>) {
        self.disk.option = id;
        self.problem = None;
        let Some(chosen) = self.chosen_option() else {
            self.disk.mars_bytes = 0;
            return;
        };
        self.disk.mars_bytes = match &chosen.kind {
            OptionKind::Shrink(offer) => {
                offer.settled(offer.mars_least() / 2 + offer.mars_most() / 2)
            }
            OptionKind::Free(region) => region.size_bytes,
            OptionKind::Whole => self.chosen_disk().map_or(0, |entry| entry.size_bytes),
        };
    }

    fn pick_disk(&mut self, by: isize) {
        let disks = self.disks();
        let at = disks
            .iter()
            .position(|entry| Some(&entry.id) == self.disk.disk.as_ref())
            .unwrap_or(0);
        let Some(next) = at
            .checked_add_signed(by)
            .and_then(|at| disks.get(at))
            .map(|entry| entry.id.clone())
        else {
            return;
        };
        self.disk.disk = Some(next);
        self.disk.option = None;
        self.disk_settle();
        self.disk.focus = Some(DiskControl::Disk);
    }

    pub(in crate::app) fn disk_key(&mut self, key: &Key) {
        let controls = self.disk_controls();
        let at = controls
            .iter()
            .position(|control| Some(*control) == self.disk.focus);
        let moved = match key {
            Key::Up | Key::BackTab => at.and_then(|at| at.checked_sub(1)),
            Key::Down | Key::Tab => at.map(|at| at + 1).filter(|at| *at < controls.len()),
            _ => None,
        };
        if let Some(moved) = moved {
            let focus = controls[moved];
            self.disk.focus = Some(focus);
            if let DiskControl::Option(id) = focus {
                self.pick_usable(id);
            }
            return;
        }
        match (self.disk.focus, key) {
            (Some(DiskControl::Disk), Key::Left) => self.pick_disk(-1),
            (Some(DiskControl::Disk), Key::Right) => self.pick_disk(1),
            (Some(DiskControl::Size), _) => self.resize(key),
            (Some(DiskControl::Check), Key::Char(' ')) => self.check_shrink(),
            (Some(DiskControl::Encrypt), Key::Char(' ')) => self.disk.encrypt = !self.disk.encrypt,
            (Some(DiskControl::Option(id)), Key::Char(' ')) => self.pick_usable(id),
            _ => {}
        }
    }

    fn pick_usable(&mut self, id: OptionId) {
        let usable = self
            .disk_options()
            .iter()
            .any(|option| option.id() == id && option.usable);
        if usable && self.disk.option != Some(id) {
            self.pick_option(Some(id));
            self.disk_settle();
        }
    }

    fn resize(&mut self, key: &Key) {
        let Some(offer) = self
            .chosen_option()
            .and_then(|option| option.shrink().cloned())
        else {
            return;
        };
        let now = self.disk.mars_bytes;
        let wanted = match key {
            Key::Right => now.saturating_add(SIZE_STEP),
            Key::Left => now.saturating_sub(SIZE_STEP),
            Key::PageUp => now.saturating_add(SIZE_LEAP),
            Key::PageDown => now.saturating_sub(SIZE_LEAP),
            Key::Home => offer.mars_least(),
            Key::End => offer.mars_most(),
            _ => return,
        };
        self.disk.mars_bytes = offer.settled(wanted);
    }

    fn check_shrink(&mut self) {
        let (Some(entry), Some(offer)) = (
            self.chosen_disk(),
            self.chosen_option()
                .and_then(|option| option.shrink().cloned()),
        ) else {
            return;
        };
        let request = Request::CheckShrink {
            disk: entry.id.clone(),
            sequence: entry.sequence.unwrap_or(0),
            partition: offer.partition,
        };
        self.send(request, Pending::CheckShrink);
    }

    #[must_use]
    fn disk_blocker(&self) -> Option<String> {
        let chosen = self.chosen_option()?;
        if let Some(offer) = chosen.shrink().filter(|offer| offer.needs_check) {
            return Some(disk::check(&offer.name));
        }
        (!chosen.usable).then_some(chosen.sub)
    }

    pub(in crate::app) fn disk_proceed(&mut self) {
        if let Some(why) = self.disk_blocker() {
            self.why = Some(why);
            return;
        }
        let (Some(entry), Some(chosen)) = (self.chosen_disk(), self.chosen_option()) else {
            return;
        };
        let request = Request::Plan {
            disk: entry.id.clone(),
            sequence: entry.sequence.unwrap_or(0),
            kind: chosen.plan_kind(self.disk.mars_bytes),
            encrypt: self.disk.encrypt,
        };
        self.problem = None;
        self.send(request, Pending::Plan);
    }

    #[must_use]
    pub(in crate::app) fn disk_page(&self) -> Page {
        let disks = self.disks();
        let line = match (disks, self.chosen_disk()) {
            ([_], Some(entry)) => disk::one_disk(&entry.model, &format::bytes(entry.size_bytes)),
            ([], _) if self.engine.machine.is_some() => disk::NO_DISKS.to_owned(),
            ([], _) => disk::SCANNING.to_owned(),
            _ => disk::many_disks(disks.len()),
        };
        let usable = self.chosen_option().is_some_and(|option| option.usable)
            && self.disk_blocker().is_none()
            && self.engine.connected;
        let mut hints = vec![Hint::new(keys::ARROWS, keys::PICK)];
        if matches!(
            self.disk.focus,
            Some(DiskControl::Encrypt | DiskControl::Check)
        ) {
            hints.push(Hint::new(keys::SPACE, keys::SWITCH));
        }
        Page {
            title: disk::TITLE.to_owned(),
            line,
            rows: self.disk_rows(),
            hints,
            next: Some(Hint::new(keys::ENTER, common::NEXT).on_if(usable)),
            ..Page::default()
        }
    }

    fn disk_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for control in self.disk_controls() {
            let focused = self.disk.focus == Some(control);
            let row = match control {
                DiskControl::Disk => self.disk_picker_row(),
                DiskControl::Option(id) => self.option_row(id),
                DiskControl::Size => self.size_row(),
                DiskControl::Check => self.check_row(),
                DiskControl::Encrypt => self.encrypt_row(),
            };
            rows.push(row.focused_if(focused));
        }
        rows
    }

    fn disk_picker_row(&self) -> Row {
        let shown = self.chosen_disk().map_or_else(
            || disk::PICK.to_owned(),
            |entry| format!("{} · {}", entry.model, format::bytes(entry.size_bytes)),
        );
        Row::of(vec![Para::of(vec![
            Piece::new(&format!("{}: ", disk::PICK), Tone::Strong),
            Piece::new(&format!("< {shown} >"), Tone::Plain),
        ])])
    }

    fn option_row(&self, id: OptionId) -> Row {
        let Some(option) = self
            .disk_options()
            .into_iter()
            .find(|option| option.id() == id)
        else {
            return Row::default();
        };
        let chosen = self.disk.option == Some(id);
        let (mark, title_tone) = match (chosen, option.usable) {
            (true, _) => ("(*) ", Tone::Strong),
            (false, true) => ("( ) ", Tone::Plain),
            (false, false) => ("( ) ", Tone::Quiet),
        };
        Row::of(vec![
            Para::of(vec![
                Piece::new(mark, title_tone),
                Piece::new(&option.title, title_tone),
            ])
            .hanging(MARK_WIDTH),
            Para::text(&option.sub, Tone::Quiet).indented(SUB_INDENT),
        ])
    }

    fn size_row(&self) -> Row {
        let Some(offer) = self
            .chosen_option()
            .and_then(|option| option.shrink().cloned())
        else {
            return Row::default();
        };
        let mars = format::bytes(self.disk.mars_bytes);
        let left = format::bytes(offer.size_bytes.saturating_sub(self.disk.mars_bytes));
        Row::of(vec![
            Para::of(vec![
                Piece::new(&format!("{}: ", disk::SIZE), Tone::Strong),
                Piece::new(&format!("< {mars} >"), Tone::Plain),
            ]),
            Para::text(&disk::size_of(&mars, &offer.name, &left), Tone::Quiet).indented(SUB_INDENT),
        ])
    }

    fn check_row(&self) -> Row {
        let Some(offer) = self
            .chosen_option()
            .and_then(|option| option.shrink().cloned())
        else {
            return Row::default();
        };
        let status = self
            .engine
            .shrink_check
            .as_ref()
            .filter(|check| check.partition == offer.partition)
            .map(|check| &check.status);
        let (button, note, tone) = match status {
            Some(ShrinkCheckStatus::Running { .. }) => (
                disk::CHECKING.to_owned(),
                disk::check_sub(&offer.name),
                Tone::Quiet,
            ),
            Some(ShrinkCheckStatus::Refused { why }) => {
                (disk::check(&offer.name), words::refusal(why), Tone::Danger)
            }
            Some(ShrinkCheckStatus::Clean { .. }) | None => (
                disk::check(&offer.name),
                disk::check_sub(&offer.name),
                Tone::Quiet,
            ),
        };
        Row::of(vec![
            Para::text(&format!("[ {button} ]"), Tone::Strong),
            Para::text(&note, tone).indented(SUB_INDENT),
        ])
    }

    fn encrypt_row(&self) -> Row {
        let (mark, sub) = if self.disk.encrypt {
            ("[x] ", disk::ENCRYPT_ON)
        } else {
            ("[ ] ", disk::ENCRYPT_OFF)
        };
        Row::of(vec![
            Para::text(&format!("{mark}{}", disk::ENCRYPT), Tone::Strong),
            Para::text(sub, Tone::Quiet).indented(SUB_INDENT),
        ])
    }
}
