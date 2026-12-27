use std::env;
use std::fs;
use std::process;
use std::sync::mpsc as blocking;
use std::time::Duration;

use serde_json::json;
use tokio::sync::oneshot;
use tokio::time;

use super::*;

const A_MOMENT: Duration = Duration::from_millis(50);
const FAR_TOO_LONG: Duration = Duration::from_secs(10);

type Answer = Result<Value, CmdError>;

fn scratch(name: &str) -> PathBuf {
    env::temp_dir().join(format!("mars-writer-{name}-{}", process::id()))
}

fn stuck_until_told(text: &'static str) -> (blocking::Sender<()>, Write) {
    let (go_on, waits) = blocking::channel();
    let write = move |file: &Path| {
        waits.recv_timeout(FAR_TOO_LONG).map_err(io::Error::other)?;
        fs::write(file, text)
    };
    (go_on, Box::new(write))
}

fn asked(writer: &mut Writer, file: &Path, answer: &str) -> oneshot::Receiver<Answer> {
    let (reply, heard) = Reply::local();
    writer.answer_once_written(file, reply, json!(answer));
    heard
}

fn heard(answer: &mut oneshot::Receiver<Answer>) -> Option<Answer> {
    answer.try_recv().ok()
}

#[tokio::test]
async fn an_answer_waits_for_its_own_file_and_the_newest_state_wins() {
    let (choices, counts) = (scratch("choices"), scratch("counts"));
    let mut writer = Writer::after_the_last_one(Disk::default()).await;
    let mut unneeded = asked(&mut writer, &choices, "nothing to write");
    assert!(heard(&mut unneeded).is_some_and(|answer| answer.is_ok()));

    let (first_goes_on, first) = stuck_until_told("first");
    writer.write(choices.clone(), first);
    let mut first = asked(&mut writer, &choices, "first");
    writer.write(choices.clone(), |_| {
        panic!("an older state is never written")
    });
    let mut second = asked(&mut writer, &choices, "second");
    writer.write(choices.clone(), |file| fs::write(file, "third"));
    let mut third = asked(&mut writer, &choices, "third");
    let (counts_go_on, slow_counts) = stuck_until_told("counts");
    writer.write(counts.clone(), slow_counts);
    let mut other = asked(&mut writer, &counts, "counts");
    assert_eq!(writer.waiting.len(), 2, "one waits for each file");
    let nothing_yet = time::timeout(A_MOMENT, writer.one_is_written()).await;
    assert!(nothing_yet.is_err());
    assert!(heard(&mut first).is_none(), "it isn't written yet");

    first_goes_on.send(()).expect("the disk waits");
    writer.one_is_written().await;
    assert!(heard(&mut first).is_some_and(|answer| answer.is_ok()));
    assert!(heard(&mut second).is_none());
    writer.one_is_written().await;
    assert_eq!(fs::read_to_string(&choices).expect("written"), "third");
    assert!(heard(&mut second).is_some_and(|answer| answer.is_ok()));
    assert!(heard(&mut third).is_some_and(|answer| answer.is_ok()));
    assert!(heard(&mut other).is_none(), "the counts are still written");
    counts_go_on.send(()).expect("the disk waits");
    writer.one_is_written().await;
    assert!(heard(&mut other).is_some_and(|answer| answer.is_ok()));
    fs::remove_file(&choices).expect("removed");
    fs::remove_file(&counts).expect("removed");
}

#[tokio::test]
async fn a_newer_state_is_written_after_everything_asked_for_before_it() {
    let (choices, counts) = (scratch("choices-later"), scratch("counts-first"));
    let mut writer = Writer::after_the_last_one(Disk::default()).await;
    let (goes_on, slow) = stuck_until_told("older");
    writer.write(choices.clone(), slow);
    writer.write(choices.clone(), |file| fs::write(file, "old"));
    writer.write(counts.clone(), |file| fs::write(file, "counts"));
    writer.write(choices.clone(), |file| fs::write(file, "new"));
    let mut answer = asked(&mut writer, &choices, "saved");
    goes_on.send(()).expect("the disk waits");
    while heard(&mut answer).is_none() {
        writer.one_is_written().await;
    }
    assert_eq!(fs::read_to_string(&counts).expect("written"), "counts");
    assert_eq!(fs::read_to_string(&choices).expect("written"), "new");
    fs::remove_file(&choices).expect("removed");
    fs::remove_file(&counts).expect("removed");
}

#[tokio::test]
async fn a_choice_that_could_not_be_saved_says_so_and_the_next_one_is_tried() {
    let file = scratch("full");
    let mut writer = Writer::after_the_last_one(Disk::default()).await;
    let said = async |writer: &mut Writer| {
        let mut answer = asked(writer, &file, "saved");
        writer.one_is_written().await;
        heard(&mut answer).expect("answered")
    };
    for (kind, why) in [
        (io::ErrorKind::StorageFull, "The disk is full"),
        (
            io::ErrorKind::ReadOnlyFilesystem,
            "The disk can't be written to",
        ),
    ] {
        writer.write(file.clone(), move |_| Err(kind.into()));
        let refused = said(&mut writer).await.expect_err("not saved");
        assert_eq!(refused.code, "failed");
        assert_eq!(
            refused.msg,
            format!("{why}, so this lasts until you restart.")
        );
    }
    writer.write(file.clone(), |_| panic!("a write that panics"));
    assert!(said(&mut writer).await.is_err());
    writer.write(file.clone(), |file| fs::write(file, "kept"));
    assert_eq!(said(&mut writer).await.expect("saved"), "saved");
    assert_eq!(fs::read_to_string(&file).expect("written"), "kept");
    fs::remove_file(&file).expect("removed");
}

#[tokio::test]
async fn a_module_that_starts_again_waits_for_the_write_its_last_run_left() {
    let file = scratch("restart");
    let disk = Disk::default();
    let mut last_run = Writer::after_the_last_one(disk.clone()).await;
    let (goes_on, write) = stuck_until_told("from the last run");
    last_run.write(file.clone(), write);
    let mut unanswered = asked(&mut last_run, &file, "saved");
    drop(last_run);
    let told = time::timeout(FAR_TOO_LONG, &mut unanswered).await;
    let told = told.expect("not left waiting").expect("answered");
    assert!(told.is_err(), "nobody knows yet whether it was saved");

    let too_early = time::timeout(A_MOMENT, Writer::after_the_last_one(disk.clone())).await;
    assert!(too_early.is_err(), "the old write isn't down yet");
    goes_on.send(()).expect("the disk waits");
    let _this_run = Writer::after_the_last_one(disk).await;
    assert_eq!(
        fs::read_to_string(&file).expect("written"),
        "from the last run"
    );
    fs::remove_file(&file).expect("removed");
}
