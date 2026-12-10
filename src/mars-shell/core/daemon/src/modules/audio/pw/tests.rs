use super::super::endpoints;
use super::*;

fn global(id: u32, ty: &str, props: &[(&str, &str)]) -> Message {
    let mut entries = vec![Pod::Int(i32::try_from(props.len()).unwrap())];
    for (key, value) in props {
        entries.push(Pod::Str((*key).to_string()));
        entries.push(Pod::Str((*value).to_string()));
    }
    Message {
        target: REGISTRY,
        opcode: REGISTRY_EVENT_GLOBAL,
        fields: vec![
            Pod::Int(i32::try_from(id).unwrap()),
            Pod::Int(0),
            Pod::Str(ty.to_string()),
            Pod::Int(PROTOCOL_VERSION),
            Pod::Struct(entries),
        ],
    }
}

const RUNNING: i32 = 3;

fn removed(id: u32) -> Message {
    Message {
        target: REGISTRY,
        opcode: REGISTRY_EVENT_GLOBAL_REMOVE,
        fields: vec![Pod::Int(i32::try_from(id).unwrap())],
    }
}

fn reader() -> Reader {
    let (ours, _theirs) = UnixStream::pair().unwrap();
    let mut reader = Reader::over(ours);
    reader.bound = true;
    reader
}

#[tokio::test]
async fn links_and_clients_are_kept_without_a_bind_and_dropped_when_removed() {
    let mut reader = reader();
    let link = global(
        30,
        TYPE_LINK,
        &[(LINK_FROM_NODE, "40"), (LINK_TO_NODE, "41")],
    );
    let client = global(50, TYPE_CLIENT, &[(CLIENT_PID, "4242")]);
    assert!(!reader.receive(&link));
    assert!(!reader.receive(&client));
    assert_eq!(reader.model.links[&30], Link { from: 40, to: 41 });
    assert_eq!(reader.model.clients[&50], Client { pid: Some(4242) });
    assert!(reader.proxies.is_empty());
    assert!(!reader.receive(&removed(30)));
    assert!(!reader.receive(&removed(50)));
    assert!(reader.model.links.is_empty());
    assert!(reader.model.clients.is_empty());
}

#[tokio::test]
async fn a_link_without_both_nodes_is_not_kept_and_a_client_without_a_pid_is() {
    let mut reader = reader();
    reader.receive(&global(30, TYPE_LINK, &[(LINK_FROM_NODE, "40")]));
    reader.receive(&global(50, TYPE_CLIENT, &[]));
    assert!(reader.model.links.is_empty());
    assert_eq!(reader.model.clients[&50], Client { pid: None });
}

#[tokio::test]
async fn a_node_is_still_bound_and_its_removal_still_counts() {
    let mut reader = reader();
    let node = global(40, TYPE_NODE, &[("media.class", SOURCE)]);
    assert!(reader.receive(&node));
    assert_eq!(reader.proxies.len(), 1);
    assert!(reader.receive(&removed(40)));
}

#[tokio::test]
async fn a_node_of_any_stream_class_is_bound_but_listed_as_no_app() {
    let mut reader = reader();
    let duplex = global(
        42,
        TYPE_NODE,
        &[("media.class", "Stream/Duplex/Audio"), ("client.id", "50")],
    );
    let internal = global(
        43,
        TYPE_NODE,
        &[("media.class", "Stream/Input/Audio/Internal")],
    );
    assert!(reader.receive(&duplex));
    assert!(reader.receive(&internal));
    for id in [42, 43] {
        reader.model.nodes.get_mut(&id).unwrap().state = RUNNING;
    }
    let read = endpoints::read(&reader.model);
    assert!(read.streams.is_empty());
    assert!(read.recordings.is_empty());
    assert!(read.sources.is_empty());
}
