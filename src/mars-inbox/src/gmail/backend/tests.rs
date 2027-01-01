use std::sync::{Arc, Mutex};

use tokio::sync::oneshot;
use tokio::sync::oneshot::error::TryRecvError;

use crate::bus::Backend;
use crate::gmail::Gm;
use crate::gmail::find::{find_chats, look_wanted};
use crate::gmail::login::Login;
use crate::gmail::stand_in::{Mailbox, Place, StoodInMail, kept, mail, refused, signed_in};
use crate::gmail::sync::{Arrival, Refusals, look};
use crate::lock::lock;

const REFUSED_THREADS: &str = "refused threads";

fn unread(gm: &Gm) -> u32 {
    gm.store.chat("7").unwrap().unwrap().unread
}

async fn asked_while_marking(gm: &Gm, mailbox: &Mutex<Mailbox>) -> Vec<String> {
    lock(mailbox).asked.clear();
    gm.mark_read("7").await.unwrap();
    lock(mailbox).asked.clone()
}

async fn a_read_thread_with_new_mail(new: &[StoodInMail]) -> (Arc<Gm>, Arc<Mutex<Mailbox>>) {
    let seen = StoodInMail {
        seen: true,
        ..mail(7, 1)
    };
    let (gm, mailbox) = signed_in(vec![seen]).await;
    look(&gm, Arrival::Live).await.unwrap();
    for mail in new {
        lock(&mailbox).arrives(*mail);
    }
    look(&gm, Arrival::Live).await.unwrap();
    (gm, mailbox)
}

async fn a_found_thread_outside_the_inbox(refused: bool) -> (Arc<Gm>, Arc<Mutex<Mailbox>>) {
    let archived = |uid| StoodInMail {
        place: Place::Archive,
        ..mail(7, uid)
    };
    let middle = StoodInMail {
        refused,
        ..archived(2)
    };
    let (gm, mailbox) = signed_in(vec![archived(1), middle, archived(3), mail(8, 4)]).await;
    look(&gm, Arrival::Live).await.unwrap();
    lock(&mailbox).mails[3].seen = true;
    find_chats(&gm, "lunch", 10).await.unwrap();
    assert_eq!(kept(&gm, 7), ["Text 3"]);
    (gm, mailbox)
}

#[tokio::test]
async fn opening_a_thread_leaves_a_mail_gmail_refused_unread_until_it_came() {
    let (gm, mailbox) = a_read_thread_with_new_mail(&[refused(7, 2), mail(7, 3)]).await;
    assert_eq!(unread(&gm), 2);

    let asked = asked_while_marking(&gm, &mailbox).await;
    assert!(!asked.iter().any(|command| command.contains("BODY.PEEK[]")));
    assert_eq!(lock(&mailbox).unseen(), [2]);
    assert_eq!(unread(&gm), 1);
    look(&gm, Arrival::Live).await.unwrap();
    assert_eq!(unread(&gm), 1);
    assert_eq!(gm.store.meta(REFUSED_THREADS).unwrap(), "7:1");

    lock(&mailbox).mails[1].refused = false;
    look(&gm, Arrival::Live).await.unwrap();
    assert_eq!(kept(&gm, 7), ["Text 1", "Text 2", "Text 3"]);
    assert_eq!(unread(&gm), 1);
    asked_while_marking(&gm, &mailbox).await;
    assert_eq!(lock(&mailbox).unseen(), [0; 0]);
    assert_eq!(unread(&gm), 0);
}

#[tokio::test]
async fn a_refused_thread_whose_mails_cannot_be_told_apart_is_not_marked() {
    let (gm, mailbox) = a_read_thread_with_new_mail(&[refused(7, 2), mail(7, 3)]).await;
    lock(&mailbox).refused_when_asked = Some("HEADER.FIELDS");
    assert!(gm.mark_read("7").await.is_err());
    assert_eq!(lock(&mailbox).unseen(), [2, 3]);
    assert_eq!(unread(&gm), 2);
}

#[tokio::test]
async fn a_draft_or_a_refused_mail_read_elsewhere_is_not_counted_as_unread() {
    let draft = StoodInMail {
        place: Place::Drafts,
        ..mail(7, 3)
    };
    let (gm, mailbox) = a_read_thread_with_new_mail(&[refused(7, 2), draft]).await;
    asked_while_marking(&gm, &mailbox).await;
    assert_eq!(lock(&mailbox).unseen(), [2]);
    assert_eq!(unread(&gm), 1);

    lock(&mailbox).change(7, |mail| mail.seen = true);
    asked_while_marking(&gm, &mailbox).await;
    assert_eq!(unread(&gm), 0);
}

#[tokio::test]
async fn an_ordinary_thread_is_marked_with_one_search_and_one_change() {
    let (gm, mailbox) = a_read_thread_with_new_mail(&[mail(7, 2), refused(8, 3)]).await;
    assert_eq!(gm.store.meta(REFUSED_THREADS).unwrap(), "8:1");
    assert_eq!(
        asked_while_marking(&gm, &mailbox).await,
        [
            "UID SEARCH X-GM-THRID 7",
            "UID STORE 1:2 +FLAGS.SILENT (\\Seen)"
        ]
    );
    assert_eq!(unread(&gm), 0);
}

#[tokio::test]
async fn a_found_thread_is_marked_whole_without_loading_it() {
    let (gm, mailbox) = a_found_thread_outside_the_inbox(false).await;
    assert_eq!(
        asked_while_marking(&gm, &mailbox).await,
        [
            "UID SEARCH X-GM-THRID 7",
            "UID STORE 1:3 +FLAGS.SILENT (\\Seen)"
        ]
    );
    assert_eq!(lock(&mailbox).unseen(), [0; 0]);
}

#[tokio::test]
async fn a_found_thread_gmail_refused_is_whole_after_a_later_look() {
    let (gm, mailbox) = a_found_thread_outside_the_inbox(true).await;
    gm.viewing("7");
    look_wanted(&gm).await;
    assert_eq!(kept(&gm, 7), ["Text 1", "Text 3"]);

    asked_while_marking(&gm, &mailbox).await;
    assert_eq!(lock(&mailbox).unseen(), [2]);
    assert!(look(&gm, Arrival::Live).await.unwrap().is_some());

    lock(&mailbox).mails[1].refused = false;
    assert!(look(&gm, Arrival::Live).await.unwrap().is_none());
    assert_eq!(kept(&gm, 7), ["Text 1", "Text 2", "Text 3"]);
    assert_eq!(gm.store.meta(REFUSED_THREADS).unwrap(), "");
}

#[tokio::test]
async fn a_found_thread_gmail_refused_is_asked_for_by_the_looks_alone() {
    let (gm, mailbox) = a_found_thread_outside_the_inbox(true).await;
    gm.viewing("7");
    look_wanted(&gm).await;
    assert!(lock(&gm.looked).contains("7"));
    lock(&mailbox).asked.clear();
    for _ in 0..3 {
        gm.viewing("7");
        gm.listed("7");
        look_wanted(&gm).await;
    }
    assert_eq!(lock(&mailbox).asked, [""; 0]);
}

#[tokio::test]
async fn a_refused_found_thread_that_is_gone_is_not_waited_for() {
    let (gm, mailbox) = a_found_thread_outside_the_inbox(true).await;
    gm.viewing("7");
    look_wanted(&gm).await;
    assert_eq!(gm.store.meta(REFUSED_THREADS).unwrap(), "7:4");
    lock(&mailbox).mails.retain(|mail| mail.thread != 7);
    assert!(look(&gm, Arrival::Live).await.unwrap().is_none());
    assert_eq!(gm.store.meta(REFUSED_THREADS).unwrap(), "");
    assert!(gm.store.chat("7").unwrap().is_none());
}

#[tokio::test]
async fn found_threads_leave_room_for_new_mail_that_is_refused() {
    let (gm, _mailbox) = signed_in(vec![mail(8, 1)]).await;
    for thread in 100..110 {
        assert!(Refusals::add_found(&gm, thread).unwrap());
    }
    assert!(!Refusals::add_found(&gm, 110).unwrap());
    assert!(Refusals::add_found(&gm, 100).unwrap());
}

#[tokio::test]
async fn a_login_that_cannot_be_saved_leaves_the_sign_in_open_for_another_try() {
    let (gm, _mailbox) = signed_in(Vec::new()).await;
    let session = gm.work.lock().await.take().unwrap().session;
    let (waiting, mut told) = oneshot::channel();
    let login = Login::typed("bob@example.com", "x");
    let done = gm
        .finish_sign_in(login, Ok((session, gm.folders())), waiting)
        .await;
    assert!(done.is_err());
    assert_eq!(told.try_recv(), Err(TryRecvError::Empty));
    assert!(lock(&gm.signing_in).is_some());
    assert!(lock(&gm.login).is_none());
}
