use mars_install_proto::LogTarget;
use mars_install_proto::Request;

use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Row;
use crate::draw::Tone;
use crate::format;
use crate::input::Key;
use crate::words::finish;

#[derive(Default)]
pub(crate) struct LogPick {
    pub(crate) picking: bool,
    pub(crate) at: usize,
}

#[must_use]
fn target_name(target: &LogTarget) -> String {
    let size = format::bytes(target.size_bytes);
    match target.label.as_deref() {
        Some(label) if !label.is_empty() => format!("{label} ({size})"),
        _ => format!("{} ({size})", target.device),
    }
}

impl Flow {
    pub(in crate::app) fn start_saving_log(&mut self) {
        if self.engine.log_targets.is_empty() {
            self.problem = Some(finish::NO_STICK.to_owned());
            self.send(Request::Rescan, Pending::Rescan);
            return;
        }
        self.problem = None;
        self.log_pick = LogPick {
            picking: true,
            at: 0,
        };
    }

    pub(in crate::app) fn pick_log_target(&mut self, key: &Key) {
        let count = self.engine.log_targets.len();
        match key {
            Key::Up | Key::BackTab => self.log_pick.at = self.log_pick.at.saturating_sub(1),
            Key::Down | Key::Tab => {
                self.log_pick.at = (self.log_pick.at + 1).min(count.saturating_sub(1));
            }
            Key::Escape => self.log_pick.picking = false,
            Key::Enter => {
                self.log_pick.picking = false;
                if let Some(target) = self.engine.log_targets.get(self.log_pick.at) {
                    let request = Request::SaveLog {
                        to: target.device.clone(),
                    };
                    let name = target_name(target);
                    self.send(request, Pending::SaveLog { name });
                }
            }
            _ => {}
        }
    }

    #[must_use]
    pub(in crate::app) fn log_target_rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::text(finish::SAVE_TO, Tone::Strong)];
        for (at, target) in self.engine.log_targets.iter().enumerate() {
            let chosen = at == self.log_pick.at;
            let mark = if chosen { "(*) " } else { "( ) " };
            let name = target_name(target);
            rows.push(Row::text(&format!("{mark}{name}"), Tone::Plain).focused_if(chosen));
        }
        rows
    }
}
