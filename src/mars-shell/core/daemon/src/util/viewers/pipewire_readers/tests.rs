use serde_json::json;

use super::*;

#[test]
fn the_portals_readers_are_the_apps_linked_to_its_nodes() {
    let dump = json!([
        {"id": 30, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 500}}},
        {"id": 31, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 777}}},
        {"id": 32, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": "888"}}},
        {"id": 33, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 600, "pipewire.access.portal.app_id": "", "application.process.id": 901}}},
        {"id": 34, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 600, "pipewire.access.portal.app_id": "org.example.Cast", "application.process.id": 2}}},
        {"id": 40, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 30}}},
        {"id": 41, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 31}}},
        {"id": 42, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": "32"}}},
        {"id": 43, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 33}}},
        {"id": 44, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 34}}},
        {"id": 50, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 41}},
        {"id": 51, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 41}},
        {"id": 52, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 42}},
        {"id": 53, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 41, "input-node-id": 40}},
        {"id": 54, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 43}},
        {"id": 55, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 44}},
    ]);
    assert_eq!(
        readers(&dump, &Source::Client(500)),
        [
            Reader::Process(777),
            Reader::Process(888),
            Reader::Process(901),
            Reader::Sandboxed("org.example.Cast".to_string()),
        ]
    );
    assert!(readers(&dump, &Source::Client(999)).is_empty());
    assert!(readers(&json!({"not": "a list"}), &Source::Client(500)).is_empty());
}

#[test]
fn a_cameras_readers_are_the_apps_linked_to_its_own_node() {
    let dump = json!([
        {"id": 30, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 500}}},
        {"id": 31, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 777}}},
        {"id": 32, "type": "PipeWire:Interface:Client", "info": {"props": {"pipewire.sec.pid": 888}}},
        {"id": 40, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 30, "api.v4l2.path": "/dev/video3"}}},
        {"id": 41, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 30, "api.v4l2.path": "/dev/video4"}}},
        {"id": 42, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 31}}},
        {"id": 43, "type": "PipeWire:Interface:Node", "info": {"props": {"client.id": 32}}},
        {"id": 50, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 40, "input-node-id": 42}},
        {"id": 51, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 41, "input-node-id": 43}},
    ]);
    assert_eq!(
        readers(&dump, &Source::Camera(PathBuf::from("/dev/video3"))),
        [Reader::Process(777)]
    );
    assert!(readers(&dump, &Source::Camera(PathBuf::from("/dev/video5"))).is_empty());
}
