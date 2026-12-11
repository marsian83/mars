use std::collections::HashMap;
use std::process;
use std::process::Command;

use super::super::pw::{Client, Link, Model, Node};
use super::lineages::Lineages;
use super::microphones::{all_muted, microphones};
use super::reading::{Reading, readings};
use super::who::{Facts, Who, who};
use crate::util::process_stat::{self, Ancestor};

const RUNNING: i32 = 3;
const SUSPENDED: i32 = 1;
const MICROPHONE: u32 = 10;
const ONE_MICROPHONE: u32 = 20;
const ONE_MICROPHONE_CAPTURE: u32 = 21;
const SPEAKERS: u32 = 40;
const APP: u32 = 30;
const PULSE_PID: u32 = 300;
const LOOPBACK_PID: u32 = 500;
const LINK_DAEMON_PID: u32 = 650;
const APP_PID: u32 = 600;

fn node(model: &mut Model, id: u32, state: i32, props: &[(&str, &str)]) {
    let mut node = Node::default();
    node.state = state;
    node.props = props
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    model.nodes.insert(id, node);
}

fn client(model: &mut Model, id: u32, pid: u32) {
    model.clients.insert(id, Client { pid: Some(pid) });
}

fn link(model: &mut Model, id: u32, from: u32, to: u32) {
    model.links.insert(id, Link { from, to });
}

fn one_microphone() -> Model {
    let mut model = Model::default();
    node(
        &mut model,
        MICROPHONE,
        RUNNING,
        &[("media.class", "Audio/Source")],
    );
    node(
        &mut model,
        ONE_MICROPHONE,
        RUNNING,
        &[("media.class", "Audio/Source")],
    );
    node(
        &mut model,
        ONE_MICROPHONE_CAPTURE,
        RUNNING,
        &[("media.class", "Stream/Input/Audio"), ("client.id", "100")],
    );
    client(&mut model, 100, LOOPBACK_PID);
    link(&mut model, 1, MICROPHONE, ONE_MICROPHONE_CAPTURE);
    model
}

fn app_reading(model: &mut Model, state: i32, props: &[(&str, &str)]) {
    let mut all = vec![("media.class", "Stream/Input/Audio"), ("client.id", "101")];
    all.extend_from_slice(props);
    node(model, APP, state, &all);
    client(model, 101, APP_PID);
    link(model, 2, ONE_MICROPHONE, APP);
}

fn ancestor(pid: u32, started: u64) -> Ancestor {
    Ancestor { pid, started }
}

fn facts() -> Facts {
    Facts {
        pulse: Some(PULSE_PID),
        own: vec![ancestor(LOOPBACK_PID, 5), ancestor(LINK_DAEMON_PID, 10)],
        lineages: HashMap::from([
            (LOOPBACK_PID, vec![ancestor(LOOPBACK_PID, 5)]),
            (APP_PID, vec![ancestor(APP_PID, 9), ancestor(40, 2)]),
            (701, vec![ancestor(701, 20), ancestor(LINK_DAEMON_PID, 10)]),
            (702, vec![ancestor(702, 120), ancestor(LINK_DAEMON_PID, 99)]),
        ]),
    }
}

fn readers(model: &Model) -> Vec<u32> {
    readings(model).iter().map(|reading| reading.node).collect()
}

fn reading_by(client_pid: u32) -> Reading {
    Reading {
        node: APP,
        client_pid: Some(client_pid),
        claimed_pid: None,
        claimed_name: None,
        feeds_a_source: false,
    }
}

#[test]
fn an_app_reading_the_one_microphone_is_lit_and_the_loopback_is_mars_own() {
    let mut model = one_microphone();
    app_reading(&mut model, RUNNING, &[]);
    let found = readings(&model);
    assert_eq!(readers(&model), [ONE_MICROPHONE_CAPTURE, APP]);
    assert_eq!(who(&found[0], &facts()), Who::Own);
    assert_eq!(who(&found[1], &facts()), Who::Process(APP_PID));
}

#[test]
fn a_capture_of_an_output_is_not_a_microphone() {
    let mut model = Model::default();
    node(
        &mut model,
        SPEAKERS,
        RUNNING,
        &[("media.class", "Audio/Sink")],
    );
    node(
        &mut model,
        APP,
        RUNNING,
        &[
            ("media.class", "Stream/Input/Audio"),
            ("stream.capture.sink", "true"),
        ],
    );
    link(&mut model, 3, SPEAKERS, APP);
    assert!(readings(&model).is_empty());
}

#[test]
fn a_suspended_reader_is_not_a_use() {
    let mut model = one_microphone();
    app_reading(&mut model, SUSPENDED, &[]);
    assert_eq!(readers(&model), [ONE_MICROPHONE_CAPTURE]);
}

#[test]
fn properties_an_app_sets_on_its_stream_hide_nothing() {
    let mut model = one_microphone();
    app_reading(
        &mut model,
        RUNNING,
        &[
            ("node.link-group", "mars-sound.input"),
            ("stream.capture.sink", "true"),
            ("node.name", "mars.microphone.warm"),
            ("application.process.binary", "mars-link"),
        ],
    );
    let found = readings(&model);
    assert_eq!(readers(&model), [ONE_MICROPHONE_CAPTURE, APP]);
    assert_eq!(who(&found[1], &facts()), Who::Process(APP_PID));
}

const CANCELLER_CAPTURE: u32 = 50;
const CANCELLER_SOURCE: u32 = 51;

fn echo_canceller(model: &mut Model, client_pid: u32, source_client: &str) {
    let group = ("node.link-group", "echo-cancel-300-13");
    node(
        model,
        CANCELLER_CAPTURE,
        RUNNING,
        &[
            ("media.class", "Stream/Input/Audio"),
            ("client.id", "102"),
            group,
        ],
    );
    node(
        model,
        CANCELLER_SOURCE,
        RUNNING,
        &[
            ("media.class", "Audio/Source"),
            ("client.id", source_client),
            group,
        ],
    );
    client(model, 102, client_pid);
    link(model, 4, ONE_MICROPHONE, CANCELLER_CAPTURE);
}

#[test]
fn an_echo_canceller_in_the_sound_server_is_its_readers_use_and_not_an_app() {
    let mut model = one_microphone();
    echo_canceller(&mut model, PULSE_PID, "102");
    app_reading(&mut model, RUNNING, &[]);
    link(&mut model, 2, CANCELLER_SOURCE, APP);
    let found: Vec<Who> = readings(&model)
        .iter()
        .map(|reading| who(reading, &facts()))
        .collect();
    assert_eq!(found, [Who::Own, Who::Process(APP_PID), Who::PassedOn]);
}

#[test]
fn a_filter_of_an_apps_own_or_one_naming_anothers_group_is_shown() {
    let mut own = one_microphone();
    echo_canceller(&mut own, APP_PID, "102");
    assert_eq!(who(&readings(&own)[1], &facts()), Who::Process(APP_PID));
    let mut borrowed = one_microphone();
    echo_canceller(&mut borrowed, PULSE_PID, "103");
    assert_eq!(
        who(&readings(&borrowed)[1], &facts()),
        Who::Claimed {
            pid: None,
            name: None
        }
    );
}

#[test]
fn a_process_below_a_mars_unit_is_its_own_unless_the_pid_was_reused() {
    assert_eq!(who(&reading_by(701), &facts()), Who::Own);
    assert_eq!(who(&reading_by(702), &facts()), Who::Process(702));
}

#[test]
fn a_mars_reader_that_ends_before_it_is_looked_up_is_still_mars_own() {
    let mut reader = Command::new("sleep").arg("60").spawn().unwrap();
    let reading = reading_by(reader.id());
    let mut lineages = Lineages::default();
    lineages.follow(std::slice::from_ref(&reading));
    reader.kill().unwrap();
    reader.wait().unwrap();
    lineages.follow(std::slice::from_ref(&reading));
    assert!(process_stat::lineage(reader.id()).is_empty());
    let mars_daemon = process::id();
    let started = process_stat::of(mars_daemon).unwrap().started;
    let facts = Facts {
        own: vec![ancestor(mars_daemon, started)],
        lineages: lineages.by_pid().clone(),
        ..Facts::default()
    };
    assert_eq!(who(&reading, &facts), Who::Own);
    lineages.follow(&[]);
    assert!(lineages.by_pid().is_empty());
}

#[test]
fn a_pulse_app_claiming_an_own_pid_is_still_shown() {
    let reading = Reading {
        claimed_pid: Some(LINK_DAEMON_PID),
        claimed_name: Some("Zen".to_string()),
        ..reading_by(PULSE_PID)
    };
    assert_eq!(
        who(&reading, &facts()),
        Who::Claimed {
            pid: Some(LINK_DAEMON_PID),
            name: Some("Zen".to_string()),
        }
    );
}

#[test]
fn a_reader_whose_client_is_not_known_is_an_unknown_app() {
    let mut model = one_microphone();
    app_reading(&mut model, RUNNING, &[]);
    model.clients.remove(&101);
    let found = readings(&model);
    assert_eq!(found[1].client_pid, None);
    assert_eq!(who(&found[1], &facts()), Who::Unknown);
}

#[test]
fn a_reader_of_any_stream_class_is_a_use() {
    let mut model = one_microphone();
    node(
        &mut model,
        APP,
        RUNNING,
        &[("media.class", "Stream/Duplex/Audio"), ("client.id", "101")],
    );
    client(&mut model, 101, APP_PID);
    link(&mut model, 2, ONE_MICROPHONE, APP);
    let found = readings(&model);
    assert_eq!(readers(&model), [ONE_MICROPHONE_CAPTURE, APP]);
    assert_eq!(who(&found[1], &facts()), Who::Process(APP_PID));
}

const OTHER_MICROPHONE: u32 = 11;

fn muted_when(muted: &[u32]) -> impl Fn(u32) -> bool {
    move |node| muted.contains(&node)
}

#[test]
fn the_microphones_are_what_listed_apps_read_not_what_mars_reads() {
    let mut model = one_microphone();
    app_reading(&mut model, RUNNING, &[]);
    assert_eq!(
        microphones(&model, &[APP], Some(ONE_MICROPHONE)),
        [ONE_MICROPHONE]
    );
    assert_eq!(
        microphones(&model, &[], Some(ONE_MICROPHONE)),
        [ONE_MICROPHONE]
    );
    assert!(microphones(&model, &[], None).is_empty());
}

#[test]
fn an_app_sent_to_another_microphone_is_heard_while_the_default_is_muted() {
    let mut model = one_microphone();
    node(
        &mut model,
        OTHER_MICROPHONE,
        RUNNING,
        &[("media.class", "Audio/Source")],
    );
    app_reading(&mut model, RUNNING, &[]);
    link(&mut model, 2, OTHER_MICROPHONE, APP);
    let read = microphones(&model, &[APP], Some(ONE_MICROPHONE));
    assert_eq!(read, [OTHER_MICROPHONE]);
    assert!(!all_muted(&read, muted_when(&[ONE_MICROPHONE])));
    assert!(all_muted(&read, muted_when(&[OTHER_MICROPHONE])));
}

#[test]
fn every_microphone_read_must_be_muted_for_muted() {
    let mut model = one_microphone();
    node(
        &mut model,
        OTHER_MICROPHONE,
        RUNNING,
        &[("media.class", "Audio/Source")],
    );
    app_reading(&mut model, RUNNING, &[]);
    link(&mut model, 3, OTHER_MICROPHONE, APP);
    let read = microphones(&model, &[APP], Some(ONE_MICROPHONE));
    assert_eq!(read, [OTHER_MICROPHONE, ONE_MICROPHONE]);
    assert!(!all_muted(&read, muted_when(&[ONE_MICROPHONE])));
    assert!(all_muted(
        &read,
        muted_when(&[ONE_MICROPHONE, OTHER_MICROPHONE])
    ));
}

#[test]
fn with_nobody_reading_muted_is_the_default_microphones_mute() {
    let model = one_microphone();
    let read = microphones(&model, &[], Some(ONE_MICROPHONE));
    assert!(all_muted(&read, muted_when(&[ONE_MICROPHONE])));
    assert!(!all_muted(&read, muted_when(&[MICROPHONE])));
    assert!(!all_muted(&microphones(&model, &[], None), |_| true));
}
