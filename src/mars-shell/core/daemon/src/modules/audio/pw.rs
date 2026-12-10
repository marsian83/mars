use std::collections::{BTreeMap, HashMap};
use std::env;
use std::io;
use std::path::PathBuf;
use std::process;

use tokio::net::UnixStream;

use super::pod::{Arg, Pod, dict};
use super::wire::{Message, Wire};

pub(super) type Dict = BTreeMap<String, String>;

pub(super) const SINK: &str = "Audio/Sink";
pub(super) const SOURCE: &str = "Audio/Source";
pub(super) const STREAM: &str = "Stream/Output/Audio";
pub(super) const RECORDING: &str = "Stream/Input/Audio";
const DEVICE: &str = "Audio/Device";

const TYPE_NODE: &str = "PipeWire:Interface:Node";
const TYPE_DEVICE: &str = "PipeWire:Interface:Device";
const TYPE_METADATA: &str = "PipeWire:Interface:Metadata";
const TYPE_LINK: &str = "PipeWire:Interface:Link";
const TYPE_CLIENT: &str = "PipeWire:Interface:Client";
const LINK_FROM_NODE: &str = "link.output.node";
const LINK_TO_NODE: &str = "link.input.node";
const CLIENT_PID: &str = "pipewire.sec.pid";

const PARAM_PROPS: u32 = 2;
const PARAM_ROUTE: u32 = 13;
const PARAM_INFO_READ: u32 = 1 << 1;

const PROTOCOL_VERSION: i32 = 3;
const TARGET_OBJECT: &str = "target.object";

const CORE: u32 = 0;
const CLIENT: u32 = 1;
const REGISTRY: u32 = 2;
const FIRST_BOUND_ID: u32 = 3;

const CORE_HELLO: u32 = 1;
const CORE_SYNC: u32 = 2;
const CORE_PONG: u32 = 3;
const CORE_GET_REGISTRY: u32 = 5;
const CLIENT_UPDATE_PROPERTIES: u32 = 2;
const REGISTRY_BIND: u32 = 1;
const OBJECT_ENUM_PARAMS: u32 = 2;

const CORE_EVENT_DONE: u32 = 1;
const CORE_EVENT_PING: u32 = 2;
const CORE_EVENT_ERROR: u32 = 3;
const CORE_EVENT_REMOVE_ID: u32 = 4;
const REGISTRY_EVENT_GLOBAL: u32 = 0;
const REGISTRY_EVENT_GLOBAL_REMOVE: u32 = 1;
const OBJECT_EVENT_INFO: u32 = 0;
const OBJECT_EVENT_PARAM: u32 = 1;
const METADATA_EVENT_PROPERTY: u32 = 0;

const NODE_CHANGE_STATE: u64 = 1 << 2;
const NODE_CHANGE_PROPS: u64 = 1 << 3;
const NODE_CHANGE_PARAMS: u64 = 1 << 4;
const DEVICE_CHANGE_PROPS: u64 = 1;
const DEVICE_CHANGE_PARAMS: u64 = 1 << 1;

const SYNC_LISTED: i32 = 1;
const SYNC_BOUND: i32 = 2;
const FIRST_ENUMERATION_SEQ: i32 = 100;
const EMPTY_REGISTRY_RETRIES: u32 = 50;

#[derive(Clone, Debug, Default)]
pub(super) struct Node {
    pub props: Dict,
    pub state: i32,
    pub params: Vec<Pod>,
    param_flags: BTreeMap<u32, u32>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Device {
    pub props: Dict,
    pub routes: Vec<Pod>,
    param_flags: BTreeMap<u32, u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Link {
    pub from: u32,
    pub to: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Client {
    pub pid: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MetadataValue {
    pub ty: Option<String>,
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Model {
    pub nodes: BTreeMap<u32, Node>,
    pub devices: BTreeMap<u32, Device>,
    pub default_metadata: BTreeMap<String, MetadataValue>,
    pub targets: BTreeMap<u32, String>,
    pub links: BTreeMap<u32, Link>,
    pub clients: BTreeMap<u32, Client>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Bound {
    Node,
    Device,
    DefaultMetadata,
}

#[derive(Clone, Copy, Debug)]
struct Proxy {
    bound: Bound,
    global: u32,
}

struct Enumeration {
    global: u32,
    param: u32,
    params: Vec<Pod>,
}

pub(super) fn socket_path() -> PathBuf {
    let remote = env::var("PIPEWIRE_REMOTE")
        .ok()
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| "pipewire-0".into());
    if remote.starts_with('/') {
        return PathBuf::from(remote);
    }
    let dir = ["PIPEWIRE_RUNTIME_DIR", "XDG_RUNTIME_DIR", "USERPROFILE"]
        .iter()
        .find_map(|k| env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    PathBuf::from(dir).join(remote)
}

pub(super) struct Reader {
    wire: Wire,
    next_proxy_id: u32,
    proxies: HashMap<u32, Proxy>,
    default_metadata_global: Option<u32>,
    enumerations: HashMap<i32, Enumeration>,
    next_enumeration_seq: i32,
    globals_seen: usize,
    empty_registry_retries: u32,
    bound: bool,
    pub model: Model,
}

impl Reader {
    pub(super) async fn connect() -> io::Result<Reader> {
        let socket = UnixStream::connect(socket_path()).await?;
        Ok(Reader::over(socket))
    }

    fn over(socket: UnixStream) -> Reader {
        let mut reader = Reader {
            wire: Wire::new(socket),
            next_proxy_id: FIRST_BOUND_ID,
            proxies: HashMap::new(),
            default_metadata_global: None,
            enumerations: HashMap::new(),
            next_enumeration_seq: FIRST_ENUMERATION_SEQ,
            globals_seen: 0,
            empty_registry_retries: 0,
            bound: false,
            model: Model::default(),
        };
        reader
            .wire
            .send(CORE, CORE_HELLO, &[Arg::Int(PROTOCOL_VERSION)]);
        let pid = process::id().to_string();
        reader.wire.send(
            CLIENT,
            CLIENT_UPDATE_PROPERTIES,
            &[Arg::Dict(&[
                ("application.name", "mars-core"),
                ("application.process.id", &pid),
            ])],
        );
        let registry_id = i32::try_from(REGISTRY).expect("the registry's id is small");
        reader.wire.send(
            CORE,
            CORE_GET_REGISTRY,
            &[Arg::Int(PROTOCOL_VERSION), Arg::Int(registry_id)],
        );
        reader.sync(SYNC_LISTED);
        reader
    }

    pub(super) fn ready(&self) -> bool {
        self.bound && self.enumerations.is_empty()
    }

    fn sync(&mut self, seq: i32) {
        self.wire
            .send(CORE, CORE_SYNC, &[Arg::Int(0), Arg::Int(seq)]);
    }

    pub(super) async fn step(&mut self) -> io::Result<bool> {
        self.wire.flush_and_receive().await?;
        let mut changed = false;
        while let Some(message) = self.wire.take_message() {
            changed |= self.receive(&message);
        }
        Ok(changed)
    }

    fn receive(&mut self, message: &Message) -> bool {
        match message.target {
            CORE => self.core_event(message),
            REGISTRY => self.registry_event(message),
            proxy_id => self.proxy_event(proxy_id, message),
        }
    }

    fn core_event(&mut self, message: &Message) -> bool {
        match message.opcode {
            CORE_EVENT_DONE => self.sync_done(message.int(1).unwrap_or(-1)),
            CORE_EVENT_PING => {
                if let (Some(id), Some(seq)) = (message.int(0), message.int(1)) {
                    self.wire
                        .send(CORE, CORE_PONG, &[Arg::Int(id), Arg::Int(seq)]);
                }
                false
            }
            CORE_EVENT_ERROR => {
                log::debug!(
                    "PipeWire: error on {:?}: {:?}",
                    message.int(0),
                    message.fields.get(3)
                );
                false
            }
            CORE_EVENT_REMOVE_ID => {
                if let Some(id) = message.global_id(0) {
                    self.proxies.remove(&id);
                }
                false
            }
            _ => false,
        }
    }

    fn sync_done(&mut self, seq: i32) -> bool {
        match seq {
            SYNC_LISTED => {
                if self.globals_seen == 0 && self.empty_registry_retries < EMPTY_REGISTRY_RETRIES {
                    self.empty_registry_retries += 1;
                    self.sync(SYNC_LISTED);
                } else {
                    self.sync(SYNC_BOUND);
                }
                false
            }
            SYNC_BOUND => {
                self.bound = true;
                true
            }
            _ => self.finish_enumeration(seq),
        }
    }

    fn finish_enumeration(&mut self, seq: i32) -> bool {
        let Some(done) = self.enumerations.remove(&seq) else {
            return false;
        };
        if done.param == PARAM_PROPS {
            if let Some(node) = self.model.nodes.get_mut(&done.global) {
                node.params = done.params;
            }
        } else if let Some(device) = self.model.devices.get_mut(&done.global) {
            device.routes = done.params;
        }
        true
    }

    fn registry_event(&mut self, message: &Message) -> bool {
        match message.opcode {
            REGISTRY_EVENT_GLOBAL => self.global_added(message),
            REGISTRY_EVENT_GLOBAL_REMOVE => message
                .global_id(0)
                .is_some_and(|global| self.global_removed(global)),
            _ => false,
        }
    }

    fn bound_kind(&self, ty: &str, props: &Dict) -> Option<Bound> {
        let class = props.get("media.class").map_or("", String::as_str);
        match ty {
            TYPE_NODE => Some(Bound::Node),
            TYPE_DEVICE if class == DEVICE => Some(Bound::Device),
            TYPE_METADATA
                if props.get("metadata.name").map(String::as_str) == Some("default")
                    && self.default_metadata_global.is_none() =>
            {
                Some(Bound::DefaultMetadata)
            }
            _ => None,
        }
    }

    fn global_added(&mut self, message: &Message) -> bool {
        self.globals_seen += 1;
        let (Some(global_arg), Some(ty)) =
            (message.int(0), message.fields.get(2).and_then(Pod::str))
        else {
            return false;
        };
        let Ok(global) = u32::try_from(global_arg) else {
            return false;
        };
        let props = dict(message.fields.get(4));
        if self.kept_unbound(global, ty, &props) {
            return false;
        }
        let Some(bound) = self.bound_kind(ty, &props) else {
            return false;
        };
        let ty = ty.to_string();
        let proxy_id = self.next_proxy_id;
        self.next_proxy_id += 1;
        let proxy_arg = i32::try_from(proxy_id).expect("proxy ids count up from 3, one per bind");
        self.wire.send(
            REGISTRY,
            REGISTRY_BIND,
            &[
                Arg::Int(global_arg),
                Arg::Str(&ty),
                Arg::Int(PROTOCOL_VERSION),
                Arg::Int(proxy_arg),
            ],
        );
        self.proxies.insert(proxy_id, Proxy { bound, global });
        match bound {
            Bound::Node => {
                let node = Node {
                    props,
                    ..Node::default()
                };
                self.model.nodes.insert(global, node);
            }
            Bound::Device => {
                let device = Device {
                    props,
                    ..Device::default()
                };
                self.model.devices.insert(global, device);
            }
            Bound::DefaultMetadata => self.default_metadata_global = Some(global),
        }
        self.bound
    }

    fn kept_unbound(&mut self, global: u32, ty: &str, props: &Dict) -> bool {
        let number = |key: &str| props.get(key).and_then(|value| value.parse::<u32>().ok());
        match ty {
            TYPE_LINK => {
                if let (Some(from), Some(to)) = (number(LINK_FROM_NODE), number(LINK_TO_NODE)) {
                    self.model.links.insert(global, Link { from, to });
                }
                true
            }
            TYPE_CLIENT => {
                let client = Client {
                    pid: number(CLIENT_PID),
                };
                self.model.clients.insert(global, client);
                true
            }
            _ => false,
        }
    }

    fn global_removed(&mut self, global: u32) -> bool {
        self.model.links.remove(&global);
        self.model.clients.remove(&global);
        let node_gone = self.model.nodes.remove(&global).is_some();
        let device_gone = self.model.devices.remove(&global).is_some();
        let metadata_gone = self.default_metadata_global == Some(global);
        if metadata_gone {
            self.default_metadata_global = None;
            self.model.default_metadata.clear();
            self.model.targets.clear();
        }
        let target_gone = self.model.targets.remove(&global).is_some();
        node_gone || device_gone || metadata_gone || target_gone
    }

    fn proxy_event(&mut self, proxy_id: u32, message: &Message) -> bool {
        let Some(&Proxy { bound, global }) = self.proxies.get(&proxy_id) else {
            return false;
        };
        match (bound, message.opcode) {
            (Bound::Node, OBJECT_EVENT_INFO) => self.node_info(proxy_id, global, message),
            (Bound::Device, OBJECT_EVENT_INFO) => self.device_info(proxy_id, global, message),
            (Bound::Node | Bound::Device, OBJECT_EVENT_PARAM) => {
                self.param_received(message);
                false
            }
            (Bound::DefaultMetadata, METADATA_EVENT_PROPERTY) => {
                self.metadata_property(global, message)
            }
            _ => false,
        }
    }

    fn param_received(&mut self, message: &Message) {
        let (Some(seq), Some(Pod::Id(param)), Some(value)) =
            (message.int(0), message.fields.get(1), message.fields.get(4))
        else {
            return;
        };
        if let Some(enumeration) = self
            .enumerations
            .get_mut(&seq)
            .filter(|e| e.param == *param)
        {
            enumeration.params.push(value.clone());
        }
    }

    fn metadata_property(&mut self, global: u32, message: &Message) -> bool {
        let Some(subject) = message.global_id(0) else {
            return false;
        };
        if subject != 0 {
            return self.target_property(subject, message) && self.bound;
        }
        let key = message.fields.get(1).and_then(Pod::str);
        let value = message.fields.get(3).and_then(Pod::str);
        let metadata = &mut self.model.default_metadata;
        match (key, value) {
            (None, _) => metadata.clear(),
            (Some(key), None) => {
                metadata.remove(key);
            }
            (Some(key), Some(value)) => {
                let ty = message.fields.get(2).and_then(Pod::str).map(String::from);
                let value = MetadataValue {
                    ty,
                    value: value.to_string(),
                };
                metadata.insert(key.to_string(), value);
            }
        }
        self.default_metadata_global == Some(global)
    }

    fn target_property(&mut self, subject: u32, message: &Message) -> bool {
        let key = message.fields.get(1).and_then(Pod::str);
        let value = message.fields.get(3).and_then(Pod::str);
        match (key, value) {
            (None, _) | (Some(TARGET_OBJECT), None) => {
                self.model.targets.remove(&subject).is_some()
            }
            (Some(TARGET_OBJECT), Some(value)) => {
                let target = value.trim_matches('"').to_string();
                self.model.targets.insert(subject, target.clone()) != Some(target)
            }
            _ => false,
        }
    }

    fn params_to_read(
        old_flags: &BTreeMap<u32, u32>,
        first_info: bool,
        params: Option<&Pod>,
    ) -> (BTreeMap<u32, u32>, Vec<u32>) {
        let mut flags_now = BTreeMap::new();
        let mut changed = Vec::new();
        let Some(Pod::Struct(fields)) = params else {
            return (flags_now, changed);
        };
        let pairs = fields.get(1..).unwrap_or_default();
        for pair in pairs.chunks_exact(2) {
            let (Pod::Id(id), Some(flags)) = (&pair[0], pair[1].int()) else {
                continue;
            };
            let flags = flags.cast_unsigned();
            if flags & PARAM_INFO_READ != 0 && (first_info || old_flags.get(id) != Some(&flags)) {
                changed.push(*id);
            }
            flags_now.insert(*id, flags);
        }
        (flags_now, changed)
    }

    fn enumerate(&mut self, proxy_id: u32, global: u32, param: u32) {
        let seq = self.next_enumeration_seq;
        self.next_enumeration_seq = if seq == i32::MAX {
            FIRST_ENUMERATION_SEQ
        } else {
            seq + 1
        };
        self.wire.send(
            proxy_id,
            OBJECT_ENUM_PARAMS,
            &[
                Arg::Int(seq),
                Arg::Id(param),
                Arg::Int(0),
                Arg::Int(0),
                Arg::None,
            ],
        );
        self.sync(seq);
        self.enumerations.insert(
            seq,
            Enumeration {
                global,
                param,
                params: Vec::new(),
            },
        );
    }

    fn node_info(&mut self, proxy_id: u32, global: u32, message: &Message) -> bool {
        let mask = message.change_mask(3);
        let Some(node) = self.model.nodes.get_mut(&global) else {
            return false;
        };
        let first_info = node.param_flags.is_empty();
        let mut changed = false;
        if mask & NODE_CHANGE_STATE != 0
            && let Some(Pod::Id(state)) = message.fields.get(6)
        {
            let state = state.cast_signed();
            changed |= node.state != state;
            node.state = state;
        }
        if mask & NODE_CHANGE_PROPS != 0 {
            let props = dict(message.fields.get(8));
            changed |= node.props != props;
            node.props = props;
        }
        let mut to_read = Vec::new();
        if mask & NODE_CHANGE_PARAMS != 0 {
            let (flags_now, ids) =
                Self::params_to_read(&node.param_flags, first_info, message.fields.get(9));
            node.param_flags = flags_now;
            to_read = ids.into_iter().filter(|id| *id == PARAM_PROPS).collect();
        }
        for param in to_read {
            self.enumerate(proxy_id, global, param);
        }
        changed
    }

    fn device_info(&mut self, proxy_id: u32, global: u32, message: &Message) -> bool {
        let mask = message.change_mask(1);
        let Some(device) = self.model.devices.get_mut(&global) else {
            return false;
        };
        let first_info = device.param_flags.is_empty();
        let mut changed = false;
        if mask & DEVICE_CHANGE_PROPS != 0 {
            let props = dict(message.fields.get(2));
            changed |= device.props != props;
            device.props = props;
        }
        let mut to_read = Vec::new();
        if mask & DEVICE_CHANGE_PARAMS != 0 {
            let (flags_now, ids) =
                Self::params_to_read(&device.param_flags, first_info, message.fields.get(3));
            device.param_flags = flags_now;
            to_read = ids.into_iter().filter(|id| *id == PARAM_ROUTE).collect();
        }
        for param in to_read {
            self.enumerate(proxy_id, global, param);
        }
        changed
    }
}

#[cfg(test)]
mod tests;
