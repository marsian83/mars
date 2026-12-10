use mars_install_proto::Contents;
use mars_install_proto::Request;
use mars_install_proto::Transport;

use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::draw::Row;
use crate::draw::Tone;
use crate::input::Key;
use crate::words::finish;

const LOG_FILESYSTEMS: [&str; 3] = ["vfat", "exfat", "ext4"];

#[derive(Default)]
pub(crate) struct LogPick {
    pub(crate) picking: bool,
    pub(crate) at: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LogTarget {
    path: String,
    name: String,
}

impl Flow {
    fn log_targets(&self) -> Vec<LogTarget> {
        let mut found = Vec::new();
        for disk in self.disks() {
            if !disk.removable && disk.transport != Transport::Usb {
                continue;
            }
            for part in &disk.partitions {
                let Contents::Filesystem { fs, label } = &part.contents else {
                    continue;
                };
                if !LOG_FILESYSTEMS.contains(&fs.as_str()) {
                    continue;
                }
                let name = match label {
                    Some(label) if !label.is_empty() => format!("{label} ({})", disk.model),
                    _ => format!("{} · {}", disk.model, part.path),
                };
                found.push(LogTarget {
                    path: part.path.clone(),
                    name,
                });
            }
        }
        found
    }

    pub(in crate::app) fn start_saving_log(&mut self) {
        if self.log_targets().is_empty() {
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
        let targets = self.log_targets();
        match key {
            Key::Up | Key::BackTab => self.log_pick.at = self.log_pick.at.saturating_sub(1),
            Key::Down | Key::Tab => {
                self.log_pick.at = (self.log_pick.at + 1).min(targets.len().saturating_sub(1));
            }
            Key::Escape => self.log_pick.picking = false,
            Key::Enter => {
                self.log_pick.picking = false;
                if let Some(target) = targets.into_iter().nth(self.log_pick.at) {
                    let request = Request::SaveLog { to: target.path };
                    self.send(request, Pending::SaveLog { name: target.name });
                }
            }
            _ => {}
        }
    }

    #[must_use]
    pub(in crate::app) fn log_target_rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::text(finish::SAVE_TO, Tone::Strong)];
        for (at, target) in self.log_targets().into_iter().enumerate() {
            let chosen = at == self.log_pick.at;
            let mark = if chosen { "(*) " } else { "( ) " };
            rows.push(Row::text(&format!("{mark}{}", target.name), Tone::Plain).focused_if(chosen));
        }
        rows
    }
}
