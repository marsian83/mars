use super::crash_tests::{
    ITEMS, assert_in_place_or_trashed, child_root, filled, going, holds, killed_again_and_again,
    name, place,
};
use super::job::JobKind;
use super::undo::UndoPlan;
use super::undo_tests::{noted_trashing_into, request, undoable};
use super::worker;

#[test]
#[ignore = "kills its own child processes: cargo test -- --ignored killed_while"]
fn killed_while_undoing_a_copy_loses_nothing() {
    let test = concat!(
        module_path!(),
        "::killed_while_undoing_a_copy_loses_nothing"
    );
    if let Some(root) = child_root() {
        let into = root.join("top/into");
        let sources = (0..ITEMS).map(|item| root.join("from").join(name(item)));
        let copy = request(JobKind::Copy, sources.collect(), Some(&into));
        let items = undoable(noted_trashing_into(None, copy, None, worker::run));
        let plan = UndoPlan {
            undoes: Some(JobKind::Copy),
            items,
        };
        let undo = request(JobKind::Undo, Vec::new(), None);
        noted_trashing_into(Some(place(&root.join("top"))), undo, Some(plan), |work| {
            going();
            worker::run(work);
        });
        return;
    }
    killed_again_and_again(
        test,
        |root| {
            filled(&root.join("from"), "copied");
            std::fs::create_dir_all(root.join("top/into")).unwrap();
        },
        |root| {
            assert!((0..ITEMS).all(|item| holds(
                &root.join("from").join(name(item)),
                "copied",
                item
            )));
            assert_in_place_or_trashed(&root.join("top"), "into", "copied");
        },
    );
}
