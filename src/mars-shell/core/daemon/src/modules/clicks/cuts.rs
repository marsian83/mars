use std::convert::Infallible;
use std::fmt;
use std::str::FromStr;

use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Press,
    Release,
    Space,
    Enter,
    Backspace,
    Right,
}

const ROLES: [Role; 6] = [
    Role::Press,
    Role::Release,
    Role::Space,
    Role::Enter,
    Role::Backspace,
    Role::Right,
];

impl Role {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Press => "press",
            Role::Release => "release",
            Role::Space => "space",
            Role::Enter => "enter",
            Role::Backspace => "backspace",
            Role::Right => "right",
        }
    }

    #[must_use]
    pub fn named(name: &str) -> Option<Role> {
        ROLES.into_iter().find(|role| role.as_str() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CutId {
    pub role: Role,
    pub index: usize,
}

impl fmt::Display for CutId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}-{}", self.role.as_str(), self.index)
    }
}

impl FromStr for CutId {
    type Err = ();

    fn from_str(text: &str) -> Result<CutId, ()> {
        let (role, index) = text.rsplit_once('-').ok_or(())?;
        Ok(CutId {
            role: Role::named(role).ok_or(())?,
            index: index.parse().map_err(|_| ())?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cuts<T> {
    pub press: Vec<T>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub release: Vec<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enter: Option<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backspace: Option<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<T>,
}

fn mapped_pool<'cuts, T, U, E>(
    role: Role,
    pool: &'cuts [T],
    change: &mut impl FnMut(CutId, &'cuts T) -> Result<U, E>,
) -> Result<Vec<U>, E> {
    pool.iter()
        .enumerate()
        .map(|(index, item)| change(CutId { role, index }, item))
        .collect()
}

fn mapped_one<'cuts, T, U, E>(
    role: Role,
    item: Option<&'cuts T>,
    change: &mut impl FnMut(CutId, &'cuts T) -> Result<U, E>,
) -> Result<Option<U>, E> {
    item.map(|item| change(CutId { role, index: 0 }, item))
        .transpose()
}

impl<T> Cuts<T> {
    #[must_use]
    pub fn single(press: T) -> Cuts<T> {
        Cuts {
            press: vec![press],
            release: Vec::new(),
            space: None,
            enter: None,
            backspace: None,
            right: None,
        }
    }

    #[must_use]
    pub fn entries(&self) -> Vec<(CutId, &T)> {
        let mut entries = Vec::new();
        let listed = self.try_map(|id, item| {
            entries.push((id, item));
            Ok::<(), Infallible>(())
        });
        let Ok(_) = listed;
        entries
    }

    pub fn try_map<'cuts, U, E>(
        &'cuts self,
        mut change: impl FnMut(CutId, &'cuts T) -> Result<U, E>,
    ) -> Result<Cuts<U>, E> {
        Ok(Cuts {
            press: mapped_pool(Role::Press, &self.press, &mut change)?,
            release: mapped_pool(Role::Release, &self.release, &mut change)?,
            space: mapped_one(Role::Space, self.space.as_ref(), &mut change)?,
            enter: mapped_one(Role::Enter, self.enter.as_ref(), &mut change)?,
            backspace: mapped_one(Role::Backspace, self.backspace.as_ref(), &mut change)?,
            right: mapped_one(Role::Right, self.right.as_ref(), &mut change)?,
        })
    }

    #[must_use]
    pub fn map<U>(&self, mut change: impl FnMut(&T) -> U) -> Cuts<U> {
        let Ok(mapped) = self.try_map(|_, item| Ok::<U, Infallible>(change(item)));
        mapped
    }
}
