use super::look;
use crate::gmail::Gm;
use crate::gmail::imap::Declined;
use crate::gmail::stand_in::{Place, StoodInMail, kept, mail, refused, signed_in};
use crate::gmail::sync::{Arrival, Tail};
use crate::lock::lock;

async fn looked(gm: &Gm) {
    assert!(look(gm, Arrival::Live).await.unwrap().is_none());
}

async fn looked_but_for_a_refusal(gm: &Gm) {
    let refusal = look(gm, Arrival::Live).await.unwrap().unwrap();
    assert!(refusal.is::<Declined>());
}

fn unread_and_archived(gm: &Gm, thread: u64) -> (u32, bool) {
    let chat = gm.store.chat(&thread.to_string()).unwrap().unwrap();
    (chat.unread, chat.archived)
}

#[tokio::test]
async fn a_thread_with_a_refused_mail_still_follows_what_happens_to_it() {
    let (gm, mailbox) = signed_in(vec![mail(7, 1), mail(7, 2)]).await;
    looked(&gm).await;
    lock(&mailbox).arrives(refused(7, 3));
    lock(&mailbox).arrives(mail(7, 4));
    looked_but_for_a_refusal(&gm).await;
    assert_eq!(kept(&gm, 7), ["Text 1", "Text 2", "Text 4"]);
    assert_eq!(unread_and_archived(&gm, 7), (4, false));

    lock(&mailbox).mails.retain(|mail| mail.uid != 1);
    lock(&mailbox).change(7, |mail| {
        mail.seen = true;
        mail.place = Place::Archive;
    });
    looked_but_for_a_refusal(&gm).await;
    assert_eq!(kept(&gm, 7), ["Text 2", "Text 4"]);
    assert_eq!(unread_and_archived(&gm, 7), (0, true));

    lock(&mailbox).mails[1].refused = false;
    looked(&gm).await;
    assert_eq!(kept(&gm, 7), ["Text 2", "Text 3", "Text 4"]);
}

#[tokio::test]
async fn a_new_thread_with_a_refused_mail_is_listed_unread_and_of_its_kind() {
    let (gm, mailbox) = signed_in(vec![mail(7, 1)]).await;
    looked(&gm).await;
    lock(&mailbox).arrives(mail(8, 2));
    lock(&mailbox).arrives(refused(8, 3));
    looked_but_for_a_refusal(&gm).await;
    assert_eq!(unread_and_archived(&gm, 8), (2, false));
    assert_eq!(gm.store.kind("8"), "mail");
}

#[tokio::test]
async fn a_new_thread_with_nothing_but_refused_mail_is_not_listed_empty() {
    let (gm, mailbox) = signed_in(vec![mail(7, 1)]).await;
    looked(&gm).await;
    lock(&mailbox).arrives(refused(8, 2));
    looked_but_for_a_refusal(&gm).await;
    assert!(gm.store.chat("8").unwrap().is_none());
}

#[tokio::test]
async fn a_thread_with_a_refused_draft_still_follows_what_happens_to_it() {
    let (gm, mailbox) = signed_in(vec![mail(7, 1)]).await;
    looked(&gm).await;
    lock(&mailbox).change(7, |mail| mail.place = Place::Archive);
    lock(&mailbox).arrives(StoodInMail {
        place: Place::Drafts,
        ..refused(7, 2)
    });
    looked_but_for_a_refusal(&gm).await;
    assert_eq!(unread_and_archived(&gm, 7), (1, true));

    lock(&mailbox).mails[1].refused = false;
    looked(&gm).await;
    assert_eq!(gm.store.chat("7").unwrap().unwrap().draft, "Text 2");
}

#[tokio::test]
async fn a_mail_refused_in_a_thread_looked_at_for_its_draft_is_asked_for_again() {
    let (gm, mailbox) = signed_in(vec![mail(7, 1)]).await;
    looked(&gm).await;
    for (place, sent) in [
        (Place::Archive, refused(8, 2)),
        (Place::Archive, mail(8, 3)),
        (Place::Drafts, mail(8, 4)),
    ] {
        lock(&mailbox).arrives(StoodInMail { place, ..sent });
    }
    looked_but_for_a_refusal(&gm).await;
    assert_eq!(kept(&gm, 8), ["Text 3"]);
    assert_eq!(gm.store.chat("8").unwrap().unwrap().draft, "Text 4");

    looked_but_for_a_refusal(&gm).await;
    lock(&mailbox).mails[1].refused = false;
    looked(&gm).await;
    assert_eq!(kept(&gm, 8), ["Text 2", "Text 3"]);
}

#[tokio::test]
async fn a_thread_refused_whole_is_not_asked_for_mail_by_mail_to_the_end() {
    let (gm, mailbox) = signed_in(vec![mail(7, 1)]).await;
    looked(&gm).await;
    for uid in 2..12 {
        lock(&mailbox).arrives(refused(7, uid));
    }
    looked_but_for_a_refusal(&gm).await;
    assert_eq!(lock(&mailbox).refusals, 4);

    lock(&mailbox).arrives(mail(7, 12));
    looked_but_for_a_refusal(&gm).await;
    assert_eq!(kept(&gm, 7), ["Text 1", "Text 12"]);
}

#[tokio::test]
async fn a_gmail_that_holds_back_is_asked_once_for_each_further_thread() {
    let (gm, mailbox) = signed_in(vec![mail(7, 1)]).await;
    looked(&gm).await;
    for uid in 2..42 {
        lock(&mailbox).arrives(refused(100 + u64::from(uid) / 5, uid));
    }
    looked_but_for_a_refusal(&gm).await;
    assert_eq!(lock(&mailbox).refusals, 4 + 8);

    lock(&mailbox).arrives(mail(200, 42));
    lock(&mailbox).arrives(refused(201, 43));
    lock(&mailbox).arrives(mail(201, 44));
    looked_but_for_a_refusal(&gm).await;
    assert_eq!(kept(&gm, 201), ["Text 44"]);
}

#[tokio::test]
async fn a_refused_thread_is_looked_at_again_though_nothing_changed() {
    let (gm, mailbox) = signed_in(vec![mail(7, 1), mail(8, 2)]).await;
    lock(&mailbox).refused_when_asked = Some("X-GM-THRID 7");
    looked_but_for_a_refusal(&gm).await;
    assert_eq!((kept(&gm, 7).len(), kept(&gm, 8).len()), (0, 1));

    lock(&mailbox).arrives(mail(9, 3));
    looked_but_for_a_refusal(&gm).await;
    assert_eq!((kept(&gm, 7).len(), kept(&gm, 9).len()), (0, 1));

    lock(&mailbox).refused_when_asked = None;
    looked(&gm).await;
    assert_eq!(kept(&gm, 7), ["Text 1"]);
}

#[tokio::test]
async fn a_refused_thread_out_of_the_inbox_is_part_of_a_first_look() {
    let archived = StoodInMail {
        place: Place::Archive,
        ..mail(7, 1)
    };
    let (gm, _mailbox) = signed_in(vec![archived, mail(8, 2)]).await;
    gm.store.set_meta("refused threads", "7:1").unwrap();
    looked(&gm).await;
    assert_eq!(kept(&gm, 7), ["Text 1"]);
}

#[tokio::test]
async fn a_thread_trashed_before_a_failed_look_goes_with_the_next_one() {
    for restarted in [false, true] {
        let (gm, mailbox) = signed_in(vec![mail(7, 1), mail(8, 2)]).await;
        looked(&gm).await;
        lock(&mailbox).mails.remove(0);
        lock(&mailbox).refused_when_asked = Some("CHANGEDSINCE");
        if restarted {
            *lock(&gm.inbox) = Tail::default();
        }
        assert!(look(&gm, Arrival::Live).await.is_err());
        assert_eq!(kept(&gm, 7), ["Text 1"]);

        lock(&mailbox).refused_when_asked = None;
        looked(&gm).await;
        assert!(gm.store.chat("7").unwrap().is_none());
    }
}

#[tokio::test]
async fn an_old_mail_that_changed_is_listed_though_new_mail_pushed_it_past_the_window() {
    let old = (1..=1000).map(|uid| mail(u64::from(uid), uid)).collect();
    let (gm, mailbox) = signed_in(old).await;
    looked(&gm).await;
    assert!(gm.store.chat("1").unwrap().is_none());
    lock(&mailbox).change(1, |mail| mail.seen = true);
    lock(&mailbox).arrives(mail(1001, 1001));
    lock(&mailbox).arrives(mail(1002, 1002));
    looked(&gm).await;
    assert_eq!(unread_and_archived(&gm, 1), (0, false));
    assert!(gm.store.chat("2").unwrap().is_none());
}
