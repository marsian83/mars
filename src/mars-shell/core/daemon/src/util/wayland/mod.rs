pub mod input_use;

use std::env;
use std::io;
use std::io::ErrorKind;
use std::path::PathBuf;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;

const HEADER_BYTES: usize = 8;
const READ_CHUNK_BYTES: usize = 4096;
const WORD_BYTES: usize = 4;

const DISPLAY: u32 = 1;
const REGISTRY: u32 = 2;
const SYNC_CALLBACK: u32 = 3;
pub const FIRST_FREE_OBJECT: u32 = 4;

const DISPLAY_SYNC: u16 = 0;
const DISPLAY_GET_REGISTRY: u16 = 1;
const REGISTRY_BIND: u16 = 0;

const DISPLAY_ERROR: u16 = 0;
const REGISTRY_GLOBAL: u16 = 0;
pub const CALLBACK_DONE: u16 = 0;

#[must_use]
pub fn socket() -> Option<PathBuf> {
    let name = env::var("WAYLAND_DISPLAY").ok().filter(|s| !s.is_empty())?;
    Some(if name.starts_with('/') {
        PathBuf::from(name)
    } else {
        mars_core_proto::paths::runtime_dir().join(name)
    })
}

#[derive(Debug, Clone, Copy)]
pub struct Interface {
    pub name: &'static str,
    pub version: u32,
}

#[derive(Debug, Clone, Copy)]
struct Global {
    name: u32,
    version: u32,
}

pub struct Event {
    pub object: u32,
    pub opcode: u16,
    args: Vec<u8>,
}

impl Event {
    fn global(&self) -> Option<(String, Global)> {
        let name = word(&self.args, 0)?;
        let (interface, next) = read_string(&self.args, WORD_BYTES)?;
        let version = word(&self.args, next)?;
        Some((interface, Global { name, version }))
    }

    fn display_error(&self) -> io::Error {
        let code = word(&self.args, WORD_BYTES).unwrap_or(0);
        let text = read_string(&self.args, 2 * WORD_BYTES)
            .map(|(text, _)| text)
            .unwrap_or_default();
        io::Error::other(format!("Wayland error {code}: {text}"))
    }
}

pub struct Connection {
    stream: UnixStream,
    received: Vec<u8>,
    globals: Vec<(String, Global)>,
}

impl Connection {
    pub async fn open() -> io::Result<Connection> {
        let path =
            socket().ok_or_else(|| io::Error::new(ErrorKind::NotFound, "no WAYLAND_DISPLAY"))?;
        let mut connection = Connection {
            stream: UnixStream::connect(&path).await?,
            received: Vec::new(),
            globals: Vec::new(),
        };
        connection
            .request(DISPLAY, DISPLAY_GET_REGISTRY, &[REGISTRY])
            .await?;
        connection.sync(SYNC_CALLBACK).await?;
        loop {
            let event = connection.next_event().await?;
            match (event.object, event.opcode) {
                (REGISTRY, REGISTRY_GLOBAL) => connection.globals.extend(event.global()),
                (SYNC_CALLBACK, CALLBACK_DONE) => return Ok(connection),
                _ => {}
            }
        }
    }

    pub async fn bind(&mut self, interface: Interface, object: u32) -> io::Result<()> {
        let global = self
            .globals
            .iter()
            .find(|(name, global)| name == interface.name && global.version >= interface.version)
            .map(|(_, global)| *global)
            .ok_or_else(|| {
                io::Error::new(
                    ErrorKind::Unsupported,
                    format!(
                        "the compositor has no {} version {}",
                        interface.name, interface.version
                    ),
                )
            })?;
        let mut args = global.name.to_ne_bytes().to_vec();
        args.extend(string(interface.name));
        args.extend_from_slice(&interface.version.to_ne_bytes());
        args.extend_from_slice(&object.to_ne_bytes());
        self.send(REGISTRY, REGISTRY_BIND, &args).await
    }

    pub async fn request(&mut self, object: u32, opcode: u16, args: &[u32]) -> io::Result<()> {
        let args: Vec<u8> = args.iter().flat_map(|arg| arg.to_ne_bytes()).collect();
        self.send(object, opcode, &args).await
    }

    pub async fn sync(&mut self, callback: u32) -> io::Result<()> {
        self.request(DISPLAY, DISPLAY_SYNC, &[callback]).await
    }

    pub async fn next_event(&mut self) -> io::Result<Event> {
        loop {
            if let Some(event) = take_event(&mut self.received)? {
                if (event.object, event.opcode) == (DISPLAY, DISPLAY_ERROR) {
                    return Err(event.display_error());
                }
                return Ok(event);
            }
            self.read_more().await?;
        }
    }

    async fn send(&mut self, object: u32, opcode: u16, args: &[u8]) -> io::Result<()> {
        self.stream.write_all(&message(object, opcode, args)).await
    }

    async fn read_more(&mut self) -> io::Result<()> {
        let mut chunk = [0u8; READ_CHUNK_BYTES];
        let count = self.stream.read(&mut chunk).await?;
        if count == 0 {
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "the compositor hung up",
            ));
        }
        self.received.extend_from_slice(&chunk[..count]);
        Ok(())
    }
}

fn take_event(received: &mut Vec<u8>) -> io::Result<Option<Event>> {
    let (Some(object), Some(header)) = (word(received, 0), word(received, WORD_BYTES)) else {
        return Ok(None);
    };
    let [size, opcode] = [header >> 16, header & 0xffff]
        .map(|half| u16::try_from(half).expect("half a word fits in 16 bits"));
    let size = usize::from(size);
    if size < HEADER_BYTES {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "a message shorter than its header",
        ));
    }
    if received.len() < size {
        return Ok(None);
    }
    let args = received.drain(..size).skip(HEADER_BYTES).collect();
    Ok(Some(Event {
        object,
        opcode,
        args,
    }))
}

fn message(object: u32, opcode: u16, args: &[u8]) -> Vec<u8> {
    let size = u32::try_from(HEADER_BYTES + args.len()).expect("a request is a few words long");
    let mut bytes = object.to_ne_bytes().to_vec();
    bytes.extend_from_slice(&((size << 16) | u32::from(opcode)).to_ne_bytes());
    bytes.extend_from_slice(args);
    bytes
}

fn string(text: &str) -> Vec<u8> {
    let length_with_nul = u32::try_from(text.len() + 1).expect("an interface name is short");
    let mut bytes = length_with_nul.to_ne_bytes().to_vec();
    bytes.extend_from_slice(text.as_bytes());
    bytes.push(0);
    bytes.resize(bytes.len().next_multiple_of(WORD_BYTES), 0);
    bytes
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(
        bytes.get(at..at + WORD_BYTES)?.try_into().ok()?,
    ))
}

fn read_string(bytes: &[u8], at: usize) -> Option<(String, usize)> {
    let length_with_nul = word(bytes, at)? as usize;
    let start = at + WORD_BYTES;
    let text = bytes.get(start..start + length_with_nul.saturating_sub(1))?;
    let next = start + length_with_nul.next_multiple_of(WORD_BYTES);
    Some((String::from_utf8_lossy(text).into_owned(), next))
}
