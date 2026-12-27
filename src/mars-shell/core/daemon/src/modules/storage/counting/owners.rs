use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Spot(usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Owner {
    TheFolderAbove,
    Itself,
    Nobody,
}

struct Node {
    owner: Owner,
    inside: HashMap<CString, Spot>,
}

impl Node {
    #[must_use]
    fn new() -> Node {
        Node {
            owner: Owner::TheFolderAbove,
            inside: HashMap::new(),
        }
    }
}

pub(super) struct Owners {
    nodes: Vec<Node>,
}

fn names(path: &Path) -> impl Iterator<Item = CString> + '_ {
    path.components().filter_map(|part| match part {
        Component::Normal(name) => CString::new(name.as_bytes()).ok(),
        _ => None,
    })
}

impl Owners {
    #[must_use]
    pub(super) fn new() -> Owners {
        Owners {
            nodes: vec![Node::new()],
        }
    }

    #[must_use]
    pub(super) fn takes(&mut self, path: &Path, owner: Owner) -> bool {
        let mut at = Spot(0);
        for name in names(path) {
            at = if let Some(next) = self.nodes[at.0].inside.get(&name) {
                *next
            } else {
                let next = Spot(self.nodes.len());
                self.nodes.push(Node::new());
                self.nodes[at.0].inside.insert(name, next);
                next
            };
        }
        let node = &mut self.nodes[at.0];
        let is_free = node.owner == Owner::TheFolderAbove;
        if is_free {
            node.owner = owner;
        }
        is_free
    }

    #[must_use]
    pub(super) fn at(&self, path: &Path) -> Option<Spot> {
        names(path).try_fold(Spot(0), |at, name| self.inside(at, &name))
    }

    #[must_use]
    pub(super) fn inside(&self, at: Spot, name: &CStr) -> Option<Spot> {
        self.nodes[at.0].inside.get(name).copied()
    }

    #[must_use]
    pub(super) fn owner(&self, at: Spot) -> Owner {
        self.nodes[at.0].owner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_to_take_a_folder_keeps_it() {
        let mut owners = Owners::new();
        assert!(owners.takes(Path::new("/home/alice/.cache/zen"), Owner::Itself));
        assert!(owners.takes(Path::new("/home/alice"), Owner::Itself));
        assert!(!owners.takes(Path::new("/home/alice/.cache/zen"), Owner::Nobody));
        let cache = owners.at(Path::new("/home/alice/.cache")).unwrap();
        assert_eq!(owners.owner(cache), Owner::TheFolderAbove);
        let zen = owners.inside(cache, c"zen").unwrap();
        assert_eq!(owners.owner(zen), Owner::Itself);
        assert_eq!(owners.inside(cache, c"other"), None);
    }
}
