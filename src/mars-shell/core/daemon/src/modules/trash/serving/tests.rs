use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use super::super::items::{Depth, Kept, Reader, TrashListing};
use super::super::roots::Root;
use super::{Dirty, Following, Read, Shelf};
use crate::modules::files::watching::Watches;

struct Scratch(PathBuf);

impl Scratch {
    fn trash(name: &str) -> Scratch {
        let path =
            std::env::temp_dir().join(format!("mars-trash-serving-{}-{name}", std::process::id()));
        fs::remove_dir_all(&path).ok();
        fs::create_dir_all(path.join("files")).unwrap();
        fs::create_dir_all(path.join("info")).unwrap();
        fs::write(path.join("files/a.txt"), "a").unwrap();
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

fn following(depth: Depth, shelves: impl IntoIterator<Item = (Root, Shelf)>) -> Following {
    Following {
        epoch: 1,
        depth,
        reader: Arc::new(Reader::load()),
        shelves: shelves.into_iter().collect(),
        watches: Watches::default(),
        mounts: None,
        flush_at: None,
    }
}

fn reading(ticket: u64) -> Shelf {
    Shelf {
        reading: Some(ticket),
        ..Shelf::default()
    }
}

fn at(depth: Depth) -> Shelf {
    Shelf {
        listing: TrashListing {
            depth,
            ..TrashListing::default()
        },
        ..Shelf::default()
    }
}

fn rows_of(following: &Following, scratch: &Scratch) -> Vec<(OsString, Option<Kept>)> {
    following.reader.at(Depth::Rows).named(
        &scratch.0,
        &Root::Drive(scratch.0.clone()),
        &[OsString::from("a.txt")],
        || {},
    )
}

#[test]
fn a_rows_read_that_lands_after_the_last_list_closed_keeps_only_names() {
    let scratch = Scratch::trash("close-then-land");
    let mut following = following(Depth::Rows, [(Root::Home, reading(1))]);
    let rows = rows_of(&following, &scratch);
    assert!(matches!(rows[0].1, Some(Kept::Row(_))));
    let listing = TrashListing {
        trash: Some(scratch.0.clone()),
        items: rows
            .into_iter()
            .filter_map(|(name, kept)| Some((name, kept?)))
            .collect(),
        depth: Depth::Rows,
        ..TrashListing::default()
    };

    following.forget_rows();
    assert!(following.landed(&Root::Home, 1, Some(Read::Whole(listing))));

    let shelf = &following.shelves[&Root::Home];
    assert_eq!(shelf.listing.depth, Depth::Count);
    assert_eq!(shelf.listing.items.len(), 1);
    assert_eq!(shelf.listing.rows().count(), 0);
    following.deepen();
    assert!(!following.rows_ready());
}

#[test]
fn a_named_rows_read_that_lands_after_the_last_list_closed_keeps_only_names() {
    let scratch = Scratch::trash("close-then-land-named");
    let mut following = following(Depth::Rows, [(Root::Home, reading(1))]);
    let items = rows_of(&following, &scratch);

    following.forget_rows();
    let read = Read::Named {
        depth: Depth::Rows,
        items,
    };
    assert!(following.landed(&Root::Home, 1, Some(read)));

    let shelf = &following.shelves[&Root::Home];
    assert!(matches!(
        shelf.listing.items.values().next(),
        Some(Kept::Counted)
    ));
    assert_eq!(shelf.listing.rows().count(), 0);
}

#[test]
fn a_count_read_that_lands_after_a_list_opened_is_read_again_at_rows() {
    let mut following = following(Depth::Count, [(Root::Home, reading(1))]);
    following.deepen();
    let read = Read::Named {
        depth: Depth::Count,
        items: vec![(OsString::from("a.txt"), Some(Kept::Counted))],
    };

    assert!(following.landed(&Root::Home, 1, Some(read)));

    let shelf = &following.shelves[&Root::Home];
    assert!(shelf.listing.items.is_empty());
    assert!(matches!(shelf.dirty, Dirty::Whole));
    assert!(!following.rows_ready());
}

#[test]
fn rows_wait_for_every_shelf_that_answers() {
    let drive = Root::Drive(PathBuf::from("/run/media/usb"));
    let mut following = following(
        Depth::Rows,
        [
            (Root::Home, at(Depth::Rows)),
            (drive.clone(), at(Depth::Count)),
        ],
    );
    assert!(!following.rows_ready());

    following.shelves.get_mut(&drive).unwrap().unavailable = true;

    assert!(following.rows_ready());
}

#[test]
fn rows_wait_on_a_stalled_home_only_until_it_is_unavailable() {
    let mut following = following(Depth::Rows, [(Root::Home, at(Depth::Count))]);
    assert!(!following.rows_ready());

    following.shelves.get_mut(&Root::Home).unwrap().unavailable = true;

    assert!(following.rows_ready());
}

#[test]
fn a_home_trash_that_never_answered_holds_up_the_rest_only_until_it_is_unavailable() {
    let mut following = following(Depth::Count, [(Root::Home, reading(1))]);
    assert!(!following.home_read_or_unavailable());

    following.shelves.get_mut(&Root::Home).unwrap().unavailable = true;

    assert!(following.home_read_or_unavailable());
}
