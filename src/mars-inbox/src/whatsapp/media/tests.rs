use anyhow::{Result, anyhow};
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;

use super::deliver::{Ask, Courier, Missed, Wanted, deliver};
use super::downloadable::set_direct_path;
use crate::store::{Message, Shown, Store, status};

const CHAT: &str = "1@s.whatsapp.net";
const NEW: &str = "/v/t62/new";

struct Fake<'a> {
    store: &'a Store,
    id: &'a str,
    gone: bool,
    answers: bool,
    tried: std::cell::RefCell<Vec<String>>,
    resent: std::cell::Cell<u32>,
    told: std::cell::RefCell<Vec<Shown>>,
}

impl<'a> Fake<'a> {
    fn new(store: &'a Store, id: &'a str, gone: bool, answers: bool) -> Self {
        let (tried, resent, told) = Default::default();
        Self {
            store,
            id,
            gone,
            answers,
            tried,
            resent,
            told,
        }
    }
}

impl Courier for Fake<'_> {
    async fn transfer(&self, message: &wa::Message) -> Result<(), Missed> {
        let base = message.get_base_message();
        let at = base
            .image_message
            .as_option()
            .map(|m| m.direct_path.clone());
        let at = at.or_else(|| {
            base.video_message
                .as_option()
                .map(|m| m.direct_path.clone())
        });
        let at = at.flatten().unwrap_or_default();
        self.tried.borrow_mut().push(at.clone());
        if at == NEW {
            Ok(())
        } else {
            Err(Missed {
                gone: self.gone,
                why: anyhow!("refused"),
            })
        }
    }

    async fn resend(&self, message: &wa::Message) -> Option<wa::Message> {
        self.resent.set(self.resent.get() + 1);
        let mut moved = message.clone();
        set_direct_path(&mut moved, NEW);
        self.answers.then_some(moved)
    }

    async fn finish(&self) -> Result<String> {
        let path = format!("/media/{}.jpg", self.id);
        self.store.set_media(CHAT, self.id, &path)?;
        Ok(path)
    }

    fn discard(&self) {}

    async fn tell(&self, landed: &Result<String>) {
        if landed.is_ok()
            && let Ok(Some(shown)) = self.store.message(CHAT, self.id)
        {
            self.told.borrow_mut().push(shown);
        }
    }
}

fn photo(video: bool) -> wa::Message {
    let mut message = wa::Message::default();
    if video {
        let video = message.video_message.get_or_insert_default();
        (video.direct_path, video.url) = (Some("/v/t62/old".into()), Some("https://old".into()));
        video.media_key = Some(vec![7; 32]);
    } else {
        let image = message.image_message.get_or_insert_default();
        (image.direct_path, image.url) = (Some("/v/t62/old".into()), Some("https://old".into()));
        image.media_key = Some(vec![7; 32]);
    }
    message
}

fn keep(store: &Store, id: &str, message: &wa::Message) {
    let raw = codec::message_to_vec(message);
    let kind = if message.video_message.as_option().is_some() {
        "video"
    } else {
        "image"
    };
    let stored = Message {
        chat: CHAT,
        id,
        sender: CHAT,
        sender_name: "",
        from_me: false,
        ts: 1,
        kind,
        text: "",
        quoted: "",
        quoted_id: "",
        status: status::DELIVERED,
        raw: Some(&raw),
    };
    store.add_message(stored, false, false).unwrap();
}

async fn shown(store: &Store, id: &str, ask: Ask, fake: &Fake<'_>) -> Result<String> {
    let (raw, _) = store.raw(CHAT, id).unwrap().unwrap();
    let message = codec::message_decode(&raw.unwrap()).unwrap();
    deliver(
        store,
        &Wanted {
            chat: CHAT,
            id,
            ask,
        },
        message,
        fake,
    )
    .await
}

#[tokio::test]
async fn expired_photos_are_asked_again_once() {
    let file = std::env::temp_dir().join(format!("mars-inbox-reask-{}.db", std::process::id()));
    let store = Store::open(&file).unwrap();
    for id in ["album-1", "album-2", "arrived", "clip", "offline"] {
        keep(&store, id, &photo(id == "clip"));
    }
    let fake = Fake::new(&store, "album-1", true, true);
    assert_eq!(
        shown(&store, "album-1", Ask::Shown, &fake).await.unwrap(),
        "/media/album-1.jpg"
    );
    assert_eq!(*fake.tried.borrow(), ["/v/t62/old", NEW]);
    assert_eq!(fake.resent.get(), 1);
    let (raw, _) = store.raw(CHAT, "album-1").unwrap().unwrap();
    let kept = codec::message_decode(&raw.unwrap()).unwrap();
    let image = kept.image_message.as_option().unwrap();
    assert_eq!(
        (image.direct_path.as_deref(), image.url.as_deref()),
        (Some(NEW), None)
    );
    let told = fake.told.take();
    assert_eq!(told.len(), 1);
    assert_eq!(
        (told[0].id.as_str(), told[0].media.as_str()),
        ("album-1", "/media/album-1.jpg")
    );
    let fake = Fake::new(&store, "album-2", true, false);
    assert!(shown(&store, "album-2", Ask::Shown, &fake).await.is_err());
    drop(store);
    let store = Store::open(&file).unwrap();
    let fake = Fake::new(&store, "album-2", true, true);
    assert!(shown(&store, "album-2", Ask::Shown, &fake).await.is_err());
    assert_eq!((fake.resent.get(), fake.told.borrow().len()), (0, 0));
    assert!(shown(&store, "album-2", Ask::Opened, &fake).await.is_ok());
    assert_eq!(fake.resent.get(), 1);
    let fake = Fake::new(&store, "arrived", true, true);
    assert!(shown(&store, "arrived", Ask::Unasked, &fake).await.is_err());
    let clip = Fake::new(&store, "clip", true, true);
    assert!(shown(&store, "clip", Ask::Shown, &clip).await.is_err());
    assert_eq!((fake.resent.get(), clip.resent.get()), (0, 0));
    let fake = Fake::new(&store, "offline", false, true);
    assert!(shown(&store, "offline", Ask::Shown, &fake).await.is_err());
    assert_eq!(fake.resent.get(), 0);
    let fake = Fake::new(&store, "offline", true, true);
    assert!(shown(&store, "offline", Ask::Shown, &fake).await.is_ok());
    assert_eq!(fake.resent.get(), 1);

    drop(store);
    for end in ["", "-wal", "-shm"] {
        std::fs::remove_file(format!("{}{end}", file.display())).ok();
    }
}
