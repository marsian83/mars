use std::fmt;

use crate::util::process_stat::{self, Ancestor};

const FIELD_SEPARATOR: char = ',';

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct SessionId(pub u64);

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Screen,
    Window,
    Area,
    Workspace,
}

impl Kind {
    fn of_hyprland(word: &str) -> Option<Kind> {
        match word {
            "monitor" => Some(Kind::Screen),
            "window" => Some(Kind::Window),
            "region" => Some(Kind::Area),
            "workspace" => Some(Kind::Workspace),
            _ => None,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Kind::Screen => "screen",
            Kind::Window => "window",
            Kind::Area => "area",
            Kind::Workspace => "workspace",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Share {
    pub kind: Kind,
    pub target: String,
}

impl Share {
    pub(super) fn parsed(fields: &str) -> Option<Share> {
        let (kind, target) = fields.split_once(FIELD_SEPARATOR)?;
        Some(Share {
            kind: Kind::of_hyprland(kind)?,
            target: target.to_string(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Session {
    pub id: SessionId,
    pub pid: u32,
    pub started: u64,
    pub parent: u32,
    pub share: Share,
    pub lineage: Vec<Ancestor>,
}

impl Session {
    pub(super) fn traced(mut self) -> Session {
        if self.pid != 0 && self.started != 0 {
            let client = Ancestor {
                pid: self.pid,
                started: self.started,
            };
            self.lineage = process_stat::lineage_above(client, self.parent);
        }
        self
    }

    pub(super) fn parsed(fields: &str) -> Option<Session> {
        Session::verified(fields).or_else(|| Session::unverified(fields))
    }

    fn unverified(fields: &str) -> Option<Session> {
        let (id, rest) = fields.split_once(FIELD_SEPARATOR)?;
        let share = rest
            .match_indices(FIELD_SEPARATOR)
            .find_map(|(at, _)| Share::parsed(&rest[at + 1..]))
            .unwrap_or(Share {
                kind: Kind::Screen,
                target: String::new(),
            });
        Some(Session {
            id: SessionId(id.parse().ok()?),
            pid: 0,
            started: 0,
            parent: 0,
            share,
            lineage: Vec::new(),
        })
    }

    fn verified(fields: &str) -> Option<Session> {
        let mut fields = fields.splitn(5, FIELD_SEPARATOR);
        let mut number = || fields.next()?.parse::<u64>().ok();
        let id = number()?;
        let pid = u32::try_from(number()?).ok()?;
        let started = number()?;
        let parent = u32::try_from(number()?).ok()?;
        Some(Session {
            id: SessionId(id),
            pid,
            started,
            parent,
            share: Share::parsed(fields.next()?)?,
            lineage: Vec::new(),
        })
    }
}
