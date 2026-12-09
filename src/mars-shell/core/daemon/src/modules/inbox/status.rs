use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::bubble;
use super::look::{int, text};
use super::thread::Msg;
use crate::util::{age, py};

pub(super) const STATUS_CHAT: &str = "status@broadcast";
pub(super) const POSTS_ASKED: u32 = 400;
const POST_LASTS_SECONDS: i64 = 24 * 3600;
const SEEN: i64 = 3;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PostKey {
    service: String,
    id: String,
}

#[derive(Clone, Debug)]
struct Post {
    arrival: u64,
    message: Msg,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct PosterKey {
    pub service: String,
    pub sender: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Face {
    pub name: String,
    pub picture: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Book {
    posts: HashMap<PostKey, Post>,
    arrivals: u64,
    faces: HashMap<PosterKey, Face>,
    muted: HashSet<PosterKey>,
}

#[derive(Clone, Debug)]
pub(super) struct Person {
    pub service: String,
    pub sender: String,
    pub me: bool,
    pub name: String,
    pub picture: String,
    pub muted: bool,
    pub posts: Vec<Msg>,
}

impl Person {
    fn key(&self) -> PosterKey {
        poster_key(&self.service, self.me, &self.sender)
    }

    fn unseen(&self) -> bool {
        !self.me && !self.muted && self.posts.iter().any(is_unseen)
    }

    fn latest(&self) -> i64 {
        self.posts
            .iter()
            .map(|p| int(p.get("ts")))
            .max()
            .unwrap_or(0)
    }

    fn first_unseen(&self) -> usize {
        self.posts.iter().position(is_unseen).unwrap_or(0)
    }

    pub(super) fn row(&self, now: i64) -> Value {
        let when = age::ago_since(self.latest(), now);
        let short = if self.me {
            "You".to_string()
        } else {
            py::split(&self.name)
                .first()
                .map_or(self.name.clone(), ToString::to_string)
        };
        let tooltip = if self.me {
            format!("My status · {when}")
        } else {
            format!(
                "{} · {when}{}",
                self.name,
                if self.muted { " · muted" } else { "" }
            )
        };
        let key = self.key();
        json!({"id": format!("{}/{}", key.service, key.sender), "service": self.service, "sender": self.sender, "me": self.me, "name": self.name,
               "picture": self.picture, "muted": self.muted, "unseen": self.unseen(), "latest": self.latest(),
               "first_unseen": self.first_unseen(), "short": short, "tooltip": tooltip,
               "posts": self.posts.iter().map(post_row).collect::<Vec<_>>()})
    }
}

fn post_row(post: &Msg) -> Value {
    let mut shown = post.clone();
    shown.insert("unseen".into(), is_unseen_of_theirs(post).into());
    shown.insert("caption".into(), post_caption(post).into());
    Value::Object(shown)
}

fn post_caption(post: &Msg) -> &str {
    match text(post, "kind") {
        "text" | "voice" | "audio" => "",
        _ => bubble::after_label(text(post, "text")),
    }
}

fn is_unseen(post: &Msg) -> bool {
    int(post.get("status")) < SEEN
}

fn is_unseen_of_theirs(post: &Msg) -> bool {
    !py::truthy_opt(post.get("me")) && is_unseen(post)
}

fn poster_key(service: &str, me: bool, sender: &str) -> PosterKey {
    PosterKey {
        service: service.to_string(),
        sender: if me {
            String::new()
        } else {
            sender.to_string()
        },
    }
}

fn post_key(service: &str, message: &Msg) -> PostKey {
    PostKey {
        service: service.to_string(),
        id: text(message, "id").to_string(),
    }
}

impl Book {
    pub(super) fn got(&mut self, service: &str, rows: Vec<Msg>) {
        self.drop_service(service);
        for message in rows {
            self.arrivals += 1;
            self.posts.insert(
                post_key(service, &message),
                Post {
                    arrival: self.arrivals,
                    message,
                },
            );
        }
    }

    pub(super) fn got_muted(&mut self, service: &str, ids: Vec<String>) {
        self.muted.retain(|k| k.service != service);
        self.muted.extend(ids.into_iter().map(|sender| PosterKey {
            service: service.to_string(),
            sender,
        }));
    }

    pub(super) fn mute(&mut self, poster: PosterKey, muted: bool) {
        if muted {
            self.muted.insert(poster);
        } else {
            self.muted.remove(&poster);
        }
    }

    pub(super) fn unseen_post_of_theirs(&self, service: &str, id: &str) -> bool {
        let key = PostKey {
            service: service.to_string(),
            id: id.to_string(),
        };
        self.posts
            .get(&key)
            .is_some_and(|post| is_unseen_of_theirs(&post.message))
    }

    pub(super) fn set_face(&mut self, poster: PosterKey, face: Face) {
        self.faces.insert(poster, face);
    }

    pub(super) fn message(&mut self, service: &str, message: Msg) {
        let key = post_key(service, &message);
        let arrival = if let Some(post) = self.posts.get(&key) {
            post.arrival
        } else {
            self.arrivals += 1;
            self.arrivals
        };
        self.posts.insert(key, Post { arrival, message });
    }

    pub(super) fn deleted(&mut self, service: &str, id: &str) -> bool {
        let key = PostKey {
            service: service.to_string(),
            id: id.to_string(),
        };
        self.posts.remove(&key).is_some()
    }

    pub(super) fn drop_service(&mut self, service: &str) {
        self.posts.retain(|k, _| k.service != service);
    }

    fn posts_oldest_first(&self) -> Vec<(&str, &Msg)> {
        let mut posts: Vec<(&PostKey, &Post)> = self.posts.iter().collect();
        posts.sort_by(|(_, a), (_, b)| {
            let order = |p: &Post| {
                (
                    int(p.message.get("ts")),
                    text(&p.message, "id").to_owned(),
                    p.arrival,
                )
            };
            order(a).cmp(&order(b))
        });
        posts
            .into_iter()
            .map(|(key, post)| (key.service.as_str(), &post.message))
            .collect()
    }

    fn new_person(&self, service: &str, post: &Msg) -> Person {
        let me = py::truthy_opt(post.get("me"));
        let sender = text(post, "sender").to_string();
        let mut person = Person {
            service: service.to_string(),
            sender: sender.clone(),
            me,
            name: "My status".into(),
            picture: String::new(),
            muted: false,
            posts: Vec::new(),
        };
        if me {
            return person;
        }
        let name = text(post, "name");
        person.name = if name.is_empty() {
            sender
        } else {
            name.to_string()
        };
        if let Some(face) = self.faces.get(&person.key()) {
            if !face.name.is_empty() {
                person.name.clone_from(&face.name);
            }
            person.picture.clone_from(&face.picture);
        }
        person
    }

    pub(super) fn people(&self, now: i64) -> Vec<Person> {
        let since = now - POST_LASTS_SECONDS;
        let mut found: Vec<Person> = Vec::new();
        for (service, post) in self.posts_oldest_first() {
            if int(post.get("ts")) < since || text(post, "kind") == "deleted" {
                continue;
            }
            let key = poster_key(
                service,
                py::truthy_opt(post.get("me")),
                text(post, "sender"),
            );
            let index = if let Some(index) = found.iter().position(|p| p.key() == key) {
                index
            } else {
                found.push(self.new_person(service, post));
                found.len() - 1
            };
            found[index].posts.push(post.clone());
        }
        for person in &mut found {
            person.muted = !person.me
                && self.muted.contains(&PosterKey {
                    service: person.service.clone(),
                    sender: person.sender.clone(),
                });
        }
        found.sort_by_key(|p| (!p.me, p.muted, !p.unseen(), -p.latest()));
        found
    }

    pub(super) fn faces_to_ask(&mut self, now: i64) -> Vec<PosterKey> {
        let mut out = Vec::new();
        for person in self.people(now) {
            let key = person.key();
            if !person.me && !self.faces.contains_key(&key) {
                self.faces.insert(key.clone(), Face::default());
                out.push(key);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod goldens;
