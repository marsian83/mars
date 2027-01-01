use std::future;
use std::mem;

use serde_json::Value;

use crate::hub::{Follower, Hub};
use crate::util::shown_text::visible_words;

const AUDIO_STREAMS: &str = "audio.streams";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stream {
    pub serial: i64,
    pub pid: u32,
    pub name: String,
}

fn stream_of(row: &Value) -> Option<Stream> {
    let pid = row["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
        .filter(|pid| *pid != 0)?;
    Some(Stream {
        serial: row["serial"].as_i64().unwrap_or_default(),
        pid,
        name: visible_words(row["detail"].as_str().unwrap_or_default()),
    })
}

#[must_use]
pub(super) fn playing(rows: Option<&Value>) -> Vec<Stream> {
    rows.and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(stream_of).collect())
        .unwrap_or_default()
}

pub(super) struct Streams {
    hub: Hub,
    follower: Option<Follower>,
    pub items: Vec<Stream>,
}

impl Streams {
    pub(super) fn new(hub: Hub) -> Streams {
        Streams {
            hub,
            follower: None,
            items: Vec::new(),
        }
    }

    pub(super) fn follow(&mut self, wanted: bool) {
        match (&self.follower, wanted) {
            (None, true) => {
                self.follower = Some(self.hub.follow(&[AUDIO_STREAMS]));
                self.items = playing(self.hub.get(AUDIO_STREAMS).as_ref());
            }
            (Some(_), false) => {
                self.follower = None;
                mem::take(&mut self.items);
            }
            _ => {}
        }
    }

    pub(super) async fn changed(&mut self) {
        let Some(follower) = &mut self.follower else {
            return future::pending().await;
        };
        loop {
            follower.changed_topics().await;
            let items = playing(self.hub.get(AUDIO_STREAMS).as_ref());
            if items != self.items {
                self.items = items;
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    use mars_core_proto::Kind;
    use serde_json::json;
    use tokio::time::timeout;

    use super::super::hidden::{self, Endpoint};
    use super::*;
    use crate::module::{BoxFuture, Ctx, Module};
    use crate::options::{Options, Profile};

    struct FakeAudio;

    impl Module for FakeAudio {
        fn id(&self) -> &'static str {
            "audio"
        }

        fn topics(&self) -> Vec<(String, Kind)> {
            vec![(AUDIO_STREAMS.into(), Kind::List)]
        }

        fn run(&self, _ctx: Ctx) -> BoxFuture {
            Box::pin(future::pending())
        }
    }

    fn hub() -> Hub {
        let hub = Hub::new(&Options {
            profile: Profile::Test,
            dir: PathBuf::new(),
            socket: PathBuf::new(),
            front: PathBuf::new(),
            pidfile: PathBuf::new(),
            observe: false,
            allow: BTreeSet::new(),
            modules: None,
            die_with_parent: false,
            stall_check: Duration::from_secs(1),
        });
        let audio: Arc<dyn Module> = Arc::new(FakeAudio);
        hub.declare_module(&audio);
        hub
    }

    fn firefox() -> Endpoint {
        Endpoint {
            instance: "firefox.instance_1_2".into(),
            identity: "Firefox".into(),
            pid: Some(41),
            showable: true,
            title: "Despacito".into(),
            playing: true,
        }
    }

    fn tab(serial: i64, name: &str) -> Value {
        json!({"id": serial.to_string(), "serial": serial, "pid": 42, "detail": name})
    }

    fn hidden_titles(streams: &Streams) -> Vec<(String, String)> {
        let parents = HashMap::from([(42_u32, 41_u32)]);
        hidden::hidden(&[firefox()], &streams.items, |pid| {
            parents.get(&pid).copied()
        })
        .into_iter()
        .map(|source| (source.key, source.title))
        .collect()
    }

    #[tokio::test]
    async fn a_browsers_other_tabs_are_hidden_sources_to_peek_at() {
        let hub = hub();
        hub.set_list(
            AUDIO_STREAMS,
            vec![
                tab(5, "Despacito - YouTube"),
                tab(9, "(3) Lo-fi beats - YouTube"),
            ],
        );
        let mut streams = Streams::new(hub.clone());
        streams.follow(true);
        assert_eq!(
            hidden_titles(&streams),
            [("stream:9".to_string(), "Lo-fi beats".to_string())],
            "the tab the player shows is not a hidden source"
        );

        hub.set_list(
            AUDIO_STREAMS,
            vec![
                tab(5, "Despacito - YouTube"),
                tab(9, "(3) Lo-fi beats - YouTube"),
                tab(12, "Podcast - YouTube"),
            ],
        );
        timeout(Duration::from_secs(2), streams.changed())
            .await
            .expect("a new stream row wakes the module");
        assert_eq!(hidden_titles(&streams).len(), 2);

        hub.set_list(AUDIO_STREAMS, vec![tab(5, "Despacito - YouTube")]);
        timeout(Duration::from_secs(2), streams.changed())
            .await
            .expect("a gone stream wakes the module");
        assert!(hidden_titles(&streams).is_empty());

        streams.follow(false);
        assert!(streams.items.is_empty(), "nothing is kept while hidden");
    }

    #[test]
    fn a_stream_named_over_several_lines_gets_a_one_line_name() {
        let rows = json!([tab(5, "First line\n\nSecond line — Zen")]);
        assert_eq!(playing(Some(&rows))[0].name, "First line Second line — Zen");
    }

    #[test]
    fn only_streams_with_a_process_are_kept() {
        let rows = json!([
            {"pid": 41, "serial": 9, "detail": "Lo-fi beats - YouTube"},
            {"pid": null, "serial": 10, "detail": "System sound"},
            {"pid": 0, "serial": 11, "detail": "Nobody's"},
        ]);
        assert_eq!(
            playing(Some(&rows)),
            [Stream {
                serial: 9,
                pid: 41,
                name: "Lo-fi beats - YouTube".into()
            }]
        );
        assert!(playing(None).is_empty());
    }
}
