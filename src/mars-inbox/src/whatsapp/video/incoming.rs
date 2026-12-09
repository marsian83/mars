use std::path::PathBuf;

use log::info;
use whatsapp_rust::voip::VideoFrame;

use super::call_video::OnGroup;
use super::pipe::{Pipe, group_pipe_path};

const GROUP_PICTURES: usize = 4;

struct Person {
    id: String,
    pipe: Pipe,
    turned: u8,
    path: String,
}

struct Group {
    dir: PathBuf,
    people: Vec<Person>,
    changed: OnGroup,
}

impl Group {
    fn report(&self) {
        (self.changed)(
            self.people
                .iter()
                .map(|person| (person.id.clone(), person.path.clone(), person.turned))
                .collect(),
        );
    }

    fn add(&mut self, who: &str, turned: u8) -> usize {
        let path = group_pipe_path(&self.dir, self.people.len());
        let shown = path.to_string_lossy().into_owned();
        self.people.push(Person {
            id: who.to_string(),
            pipe: Pipe::open(path, None),
            turned,
            path: shown,
        });
        info!("a picture in the group call: {who}");
        self.report();
        self.people.len() - 1
    }

    fn show(&mut self, who: &str, frame: &VideoFrame) {
        let at = match self.people.iter().position(|person| person.id == who) {
            Some(at) => at,
            None if self.people.len() < GROUP_PICTURES => self.add(who, frame.orientation),
            None => return,
        };
        if self.people[at].turned != frame.orientation {
            self.people[at].turned = frame.orientation;
            self.report();
        }
        self.people[at].pipe.send(&frame.data, frame.keyframe);
    }
}

pub(super) fn spawn(
    dir: PathBuf,
    frames: async_channel::Receiver<VideoFrame>,
    theirs: Pipe,
    on_theirs: Box<dyn Fn(u8) + Send>,
    on_group: OnGroup,
) {
    tokio::spawn(async move {
        let mut turned = None;
        let mut group = Group {
            dir,
            people: Vec::new(),
            changed: on_group,
        };
        while let Ok(frame) = frames.recv().await {
            if let Some(sender) = frame.sender.as_ref() {
                group.show(&sender.to_non_ad_string(), &frame);
                continue;
            }
            if turned != Some(frame.orientation) {
                turned = Some(frame.orientation);
                info!("their picture: turned {}", frame.orientation);
                on_theirs(frame.orientation);
            }
            theirs.send(&frame.data, frame.keyframe);
        }
    });
}
