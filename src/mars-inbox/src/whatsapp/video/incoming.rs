use std::path::PathBuf;
use std::time::{Duration, Instant};

use log::info;
use whatsapp_rust::voip::VideoFrame;

use super::call_video::OnGroup;
use super::pipe::{Pipe, group_pipe_path};

const GROUP_PICTURES: usize = 4;
const QUIET_FOR: Duration = Duration::from_secs(10);
const LOOK_EVERY: Duration = Duration::from_secs(2);

struct Person {
    id: String,
    pipe: Pipe,
    turned: u8,
    path: String,
    last: Instant,
}

struct Group {
    dir: PathBuf,
    people: Vec<Person>,
    pipes: usize,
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

    fn add(&mut self, who: &str, turned: u8, now: Instant) -> usize {
        let path = group_pipe_path(&self.dir, self.pipes);
        self.pipes += 1;
        let shown = path.to_string_lossy().into_owned();
        self.people.push(Person {
            id: who.to_string(),
            pipe: Pipe::open(path, None),
            turned,
            path: shown,
            last: now,
        });
        info!("a picture in the group call: {who}");
        self.report();
        self.people.len() - 1
    }

    fn forget_quiet(&mut self, now: Instant) {
        let before = self.people.len();
        self.people
            .retain(|person| now.saturating_duration_since(person.last) < QUIET_FOR);
        if self.people.len() < before {
            self.report();
        }
    }

    fn show(&mut self, who: &str, frame: &VideoFrame, now: Instant) {
        self.forget_quiet(now);
        let at = match self.people.iter().position(|person| person.id == who) {
            Some(at) => at,
            None if self.people.len() < GROUP_PICTURES => self.add(who, frame.orientation, now),
            None => return,
        };
        self.people[at].last = now;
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
            pipes: 0,
            changed: on_group,
        };
        loop {
            let next = if group.people.is_empty() {
                Ok(frames.recv().await)
            } else {
                tokio::time::timeout(LOOK_EVERY, frames.recv()).await
            };
            let frame = match next {
                Ok(Ok(frame)) => frame,
                Ok(Err(_)) => break,
                Err(_) => {
                    group.forget_quiet(Instant::now());
                    continue;
                }
            };
            if let Some(sender) = frame.sender.as_ref() {
                group.show(&sender.to_non_ad_string(), &frame, Instant::now());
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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::lock::lock;

    type Reports = Arc<Mutex<Vec<(String, String, u8)>>>;

    const NO_FOLDER: &str = "/dev/null";

    fn group() -> (Group, Reports) {
        let reports = Reports::default();
        let told = Arc::clone(&reports);
        let group = Group {
            dir: PathBuf::from(NO_FOLDER),
            people: Vec::new(),
            pipes: 0,
            changed: Box::new(move |pictures| *lock(&told) = pictures),
        };
        (group, reports)
    }

    fn frame() -> VideoFrame {
        VideoFrame::builder()
            .data(vec![0, 0, 0, 1])
            .keyframe(true)
            .orientation(0)
            .timestamp(0)
            .generation(0)
            .build()
    }

    fn shown(reports: &Reports) -> Vec<String> {
        lock(reports)
            .iter()
            .map(|person| person.0.clone())
            .collect()
    }

    #[test]
    fn a_fifth_person_takes_the_place_of_one_whose_picture_stopped() {
        let (mut group, reports) = group();
        let start = Instant::now();
        for who in ["a", "b", "c", "d", "e"] {
            group.show(who, &frame(), start);
        }
        assert_eq!(shown(&reports), ["a", "b", "c", "d"]);
        let later = start + QUIET_FOR;
        for who in ["b", "c", "d", "e"] {
            group.show(who, &frame(), start + QUIET_FOR / 2);
        }
        for who in ["b", "c", "d", "e"] {
            group.show(who, &frame(), later);
        }
        assert_eq!(shown(&reports), ["b", "c", "d", "e"]);
        let mut paths: Vec<String> = lock(&reports).iter().map(|p| p.1.clone()).collect();
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), 4);
    }

    #[test]
    fn the_picture_of_one_who_left_goes_without_another_coming() {
        let (mut group, reports) = group();
        let start = Instant::now();
        group.show("a", &frame(), start);
        group.forget_quiet(start + QUIET_FOR / 2);
        assert_eq!(shown(&reports), ["a"]);
        group.forget_quiet(start + QUIET_FOR);
        assert!(shown(&reports).is_empty());
    }
}
