use jiff::tz::TimeZone;
use mars_install_proto::FoundMars;
use mars_install_proto::Phase;
use mars_install_proto::RepairAction;
use mars_install_proto::RepairState;
use mars_install_proto::Request;
use mars_install_proto::Secret;
use mars_install_proto::UnlockedMars;

use super::labelled::labelled_field;
use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::app::step::Step;
use crate::draw::Hint;
use crate::draw::Page;
use crate::draw::Para;
use crate::draw::Piece;
use crate::draw::Row;
use crate::draw::Tone;
use crate::field::Edit;
use crate::field::TextField;
use crate::input::Key;
use crate::words::hello;
use crate::words::keys;
use crate::words::repair;

pub(super) const SUB_INDENT: u16 = 4;
pub(super) const CHOSEN: &str = "(*) ";
pub(super) const NOT_CHOSEN: &str = "( ) ";

#[derive(Default)]
pub(crate) struct RepairForm {
    pub(crate) found_at: usize,
    pub(crate) secret: TextField,
    pub(crate) secret_problem: Option<String>,
    pub(crate) action_at: usize,
    pub(crate) undo_at: usize,
    pub(crate) undo_at_next_start: bool,
    pub(crate) restarting: bool,
}

pub(in crate::app) enum RepairBack {
    To(Step),
    Leave,
}

#[must_use]
pub(super) fn choice_row(chosen: bool, title: &str, sub: &str) -> Row {
    let (mark, tone) = if chosen {
        (CHOSEN, Tone::Strong)
    } else {
        (NOT_CHOSEN, Tone::Plain)
    };
    let mut paras = vec![Para::text(&format!("{mark}{title}"), tone).hanging(SUB_INDENT)];
    if !sub.is_empty() {
        paras.push(Para::text(sub, Tone::Quiet).indented(SUB_INDENT));
    }
    Row::of(paras).focused_if(chosen)
}

#[must_use]
pub(super) fn moved_by(key: &Key) -> Option<isize> {
    match key {
        Key::Up | Key::BackTab => Some(-1),
        Key::Down | Key::Tab => Some(1),
        _ => None,
    }
}

impl Flow {
    #[must_use]
    pub(in crate::app) fn repair_state(&self) -> Option<&RepairState> {
        self.engine.state.as_ref()?.repair.as_ref()
    }

    fn found_mars(&self) -> &[FoundMars] {
        self.repair_state()
            .map_or(&[], |repair| repair.found.as_slice())
    }

    fn looking(&self) -> bool {
        self.repair_state().is_some_and(|repair| repair.looking)
    }

    fn picked_mars(&self) -> Option<&FoundMars> {
        let found = self.found_mars();
        found.get(self.repair.found_at.min(found.len().saturating_sub(1)))
    }

    #[must_use]
    pub(in crate::app) fn unlocked_mars(&self) -> Option<&UnlockedMars> {
        self.repair_state()?.unlocked.as_ref()
    }

    #[must_use]
    pub(in crate::app) fn repair_model(&self) -> String {
        let unlocked = self.unlocked_mars().and_then(|mars| {
            self.found_mars()
                .iter()
                .find(|found| found.disk == mars.disk)
        });
        unlocked
            .or_else(|| self.picked_mars())
            .map(|mars| mars.model.clone())
            .unwrap_or_default()
    }

    #[must_use]
    pub(in crate::app) fn repair_zone(&self) -> TimeZone {
        self.catalog
            .live_zone
            .as_deref()
            .and_then(|id| self.catalog.zone(id))
            .map_or(TimeZone::UTC, |zone| zone.tz.clone())
    }

    pub(in crate::app) fn start_repair(&mut self) {
        if !self.engine.connected {
            self.why = Some(hello::WAITING.to_owned());
            return;
        }
        self.repair = RepairForm::default();
        let request = Request::Repair {
            action: RepairAction::Start,
        };
        self.send(request, Pending::StartRepair);
    }

    #[must_use]
    pub(in crate::app) fn repair_place(&self) -> Step {
        match self.repair_state() {
            Some(repair) if repair.task.is_some() => Step::RepairTask,
            Some(repair) if repair.unlocked.is_some() => Step::RepairActions,
            _ => Step::Repair,
        }
    }

    pub(in crate::app) fn leave_repair_steps(&mut self) {
        self.step = if self.engine.phase() == Some(Phase::Unfinished) {
            Step::Unfinished
        } else {
            Step::Hello
        };
        self.problem = None;
        self.log_pick.picking = false;
    }

    #[must_use]
    pub(in crate::app) fn repair_back(&self) -> Option<RepairBack> {
        match self.step {
            Step::Repair => (!self.looking()).then_some(RepairBack::Leave),
            Step::RepairUnlock => Some(RepairBack::To(Step::Repair)),
            Step::RepairUndo | Step::RepairReinstall => Some(RepairBack::To(Step::RepairActions)),
            Step::RepairTask => (!self.repair_task_running() && !self.repair_restarting())
                .then_some(RepairBack::To(Step::RepairActions)),
            _ => None,
        }
    }

    pub(in crate::app) fn repair_go_back(&mut self) {
        match self.repair_back() {
            Some(RepairBack::To(step)) => self.go(step),
            Some(RepairBack::Leave) => self.leave_repair(),
            None => {}
        }
    }

    pub(in crate::app) fn leave_repair(&mut self) {
        let request = Request::Repair {
            action: RepairAction::Leave,
        };
        self.send(request, Pending::LeaveRepair);
    }

    #[must_use]
    pub(in crate::app) fn open_terminal_screen(&self) -> Option<u8> {
        self.repair_state()?
            .terminal
            .as_ref()
            .filter(|terminal| terminal.open)
            .map(|terminal| terminal.vt)
    }

    #[must_use]
    pub(in crate::app) fn terminal_page(screen: u8) -> Page {
        Page {
            title: repair::TERMINAL.to_owned(),
            line: repair::terminal_open(screen),
            next: Some(Hint::new(keys::ENTER, repair::CLOSE_TERMINAL)),
            ..Page::default()
        }
    }

    pub(in crate::app) fn close_terminal(&mut self) {
        let request = Request::Repair {
            action: RepairAction::CloseTerminal,
        };
        self.send(request, Pending::CloseTerminal);
    }

    pub(in crate::app) fn repair_find_key(&mut self, key: &Key) {
        let Some(by) = moved_by(key) else {
            return;
        };
        let last = self.found_mars().len().saturating_sub(1);
        self.repair.found_at = self.repair.found_at.saturating_add_signed(by).min(last);
        self.problem = None;
    }

    pub(in crate::app) fn repair_find_proceed(&mut self) {
        let Some(mars) = self.picked_mars() else {
            return;
        };
        if mars.encrypted {
            self.go(Step::RepairUnlock);
            return;
        }
        let request = Request::Repair {
            action: RepairAction::Unlock {
                disk: mars.disk.clone(),
                secret: None,
            },
        };
        self.send(request, Pending::Unlock);
    }

    #[must_use]
    pub(in crate::app) fn repair_find_page(&self) -> Page {
        let found = self.found_mars();
        let rows = if self.looking() {
            vec![Row::text(
                &format!("{} {}", self.spinner(), repair::LOOKING),
                Tone::Quiet,
            )]
        } else if found.is_empty() {
            vec![Row::text(repair::NONE, Tone::Quiet)]
        } else {
            let at = self.repair.found_at.min(found.len() - 1);
            found
                .iter()
                .enumerate()
                .map(|(index, mars)| {
                    let chosen = index == at;
                    let tone = if chosen { Tone::Strong } else { Tone::Plain };
                    let mark = if chosen { CHOSEN } else { NOT_CHOSEN };
                    let sub = if mars.encrypted {
                        repair::ENCRYPTED
                    } else {
                        repair::NOT_ENCRYPTED
                    };
                    Row::of(vec![
                        Para::of(vec![
                            Piece::new(mark, tone),
                            Piece::new(&repair::found(&mars.model), tone),
                            Piece::new(&format!("  {}", mars.root_path), Tone::Quiet),
                        ])
                        .hanging(SUB_INDENT),
                        Para::text(sub, Tone::Quiet).indented(SUB_INDENT),
                    ])
                    .focused_if(chosen)
                })
                .collect()
        };
        Page {
            title: repair::TITLE.to_owned(),
            line: repair::LINE.to_owned(),
            rows,
            hints: vec![Hint::new(keys::ARROWS, keys::PICK)],
            next: Some(
                Hint::new(keys::ENTER, repair::OPEN).on_if(!self.looking() && !found.is_empty()),
            ),
            ..Page::default()
        }
    }

    pub(in crate::app) fn repair_unlock_entered(&mut self) {
        self.repair.secret.clear();
        self.repair.secret_problem = None;
    }

    pub(in crate::app) fn repair_unlock_key(&mut self, key: &Key) {
        if self.repair.secret.edit(key) == Edit::Changed {
            self.repair.secret_problem = None;
        }
    }

    pub(in crate::app) fn repair_unlock_proceed(&mut self) {
        if self.repair.secret.is_empty() {
            self.repair.secret_problem = Some(repair::TYPE_FIRST.to_owned());
            return;
        }
        let Some(mars) = self.picked_mars() else {
            return;
        };
        let request = Request::Repair {
            action: RepairAction::Unlock {
                disk: mars.disk.clone(),
                secret: Some(Secret::new(self.repair.secret.text().to_owned())),
            },
        };
        self.send(request, Pending::Unlock);
    }

    #[must_use]
    pub(in crate::app) fn repair_unlock_page(&self) -> Page {
        let note = self
            .repair
            .secret_problem
            .clone()
            .map(|problem| (problem, Tone::Danger));
        let mut rows = vec![
            labelled_field(repair::SECRET, &self.repair.secret, true, None, note).focused_if(true),
        ];
        if self.busy() {
            rows.push(Row::text(
                &format!("{} {}", self.spinner(), repair::UNLOCKING),
                Tone::Quiet,
            ));
        }
        Page {
            title: repair::unlock_title(&self.repair_model()),
            line: repair::UNLOCK_LINE.to_owned(),
            rows,
            next: Some(Hint::new(keys::ENTER, repair::UNLOCK)),
            ..Page::default()
        }
    }
}
