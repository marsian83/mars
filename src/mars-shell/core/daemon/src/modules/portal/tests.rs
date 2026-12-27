use std::collections::{BTreeSet, HashMap};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::mpsc;
use zbus::zvariant::{OwnedValue, Value as BusValue};

use super::file_chooser::FileChooser;
use super::settings::{AppearanceSettings, PATH, Reduce};
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::options::{Options, Profile};

const NAME: &str = "org.mars.DevPortal";
const CHOOSER: &str = "org.freedesktop.impl.portal.FileChooser";
const SETTINGS: &str = "org.freedesktop.impl.portal.Settings";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const FIRST: &str = "/org/freedesktop/portal/desktop/request/1_42/first";
const SECOND: &str = "/org/freedesktop/portal/desktop/request/1_42/second";
const PROMPT: Duration = Duration::from_secs(2);

type Answer = (u32, HashMap<String, OwnedValue>);
type BusOptions = HashMap<&'static str, BusValue<'static>>;

struct PrivateBus {
    daemon: Child,
    address: String,
}

impl PrivateBus {
    fn start() -> PrivateBus {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("dbus-daemon starts");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        PrivateBus {
            daemon,
            address: address.trim().to_string(),
        }
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        self.daemon.kill().unwrap();
        self.daemon.wait().unwrap();
    }
}

struct FakeFiles;

impl Module for FakeFiles {
    fn id(&self) -> &'static str {
        "files"
    }

    fn timeout(&self, _verb: &str) -> Option<Duration> {
        None
    }

    fn run(&self, _ctx: Ctx) -> BoxFuture {
        Box::pin(std::future::pending())
    }
}

fn options() -> Options {
    Options {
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
    }
}

struct Served {
    _bus: PrivateBus,
    _portal: zbus::Connection,
    app: zbus::Connection,
    files: mpsc::UnboundedReceiver<Cmd>,
}

async fn served() -> Served {
    let bus = PrivateBus::start();
    let hub = Hub::new(&options());
    let fake: Arc<dyn Module> = Arc::new(FakeFiles);
    hub.declare_module(&fake);
    let mailbox = hub.mailbox("files").unwrap();
    mailbox.set_running(true);
    let (sent, files) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            sent.send(mailbox.recv().await).unwrap();
        }
    });
    let portal = zbus::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .serve_at(
            PATH,
            AppearanceSettings {
                reduce: Reduce::NoPreference,
            },
        )
        .unwrap()
        .serve_at(PATH, FileChooser::new(hub))
        .unwrap()
        .name(NAME)
        .unwrap()
        .build()
        .await
        .unwrap();
    let app = zbus::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .build()
        .await
        .unwrap();
    Served {
        _bus: bus,
        _portal: portal,
        app,
        files,
    }
}

impl Served {
    fn ask(
        &self,
        method: &'static str,
        handle: &'static str,
        options: BusOptions,
    ) -> tokio::task::JoinHandle<Answer> {
        let app = self.app.clone();
        tokio::spawn(async move {
            let chooser = zbus::Proxy::new(&app, NAME, PATH, CHOOSER).await.unwrap();
            let handle = zbus::zvariant::ObjectPath::try_from(handle).unwrap();
            chooser
                .call(method, &(handle, "org.example.App", "", "Open", options))
                .await
                .unwrap()
        })
    }

    async fn next_command(&mut self) -> Cmd {
        tokio::time::timeout(PROMPT, self.files.recv())
            .await
            .expect("the files module gets a command")
            .unwrap()
    }

    async fn close(&self, handle: &str) -> zbus::Result<()> {
        let request = zbus::Proxy::new(&self.app, NAME, handle, REQUEST).await?;
        request.call("Close", &()).await
    }
}

fn uris(answer: &Answer) -> Vec<String> {
    Vec::<String>::try_from(answer.1["uris"].try_clone().unwrap()).unwrap()
}

async fn answer_of(asked: tokio::task::JoinHandle<Answer>) -> Answer {
    tokio::time::timeout(PROMPT, asked).await.unwrap().unwrap()
}

#[tokio::test]
async fn a_settings_read_is_answered_while_an_open_file_waits() {
    let mut served = served().await;
    let asked = served.ask("OpenFile", FIRST, BusOptions::new());
    let pick = served.next_command().await;
    assert_eq!(pick.verb, "files.pick");
    assert_eq!(pick.args["pick"], FIRST);
    let settings = zbus::Proxy::new(&served.app, NAME, PATH, SETTINGS)
        .await
        .unwrap();
    let read = settings
        .call::<_, _, OwnedValue>("Read", &("org.freedesktop.appearance", "reduced-motion"));
    let value = tokio::time::timeout(PROMPT, read)
        .await
        .expect("Read isn't held up")
        .unwrap();
    assert_eq!(u32::try_from(value).unwrap(), 0);
    pick.reply
        .ok(json!({"paths": ["/tmp/a b.txt"], "filter": null, "choices": []}));
    let answer = answer_of(asked).await;
    assert_eq!(answer.0, 0);
    assert_eq!(uris(&answer), ["file:///tmp/a%20b.txt"]);
    assert!(bool::try_from(&answer.1["writable"]).unwrap());
}

#[tokio::test]
async fn closing_the_request_cancels_the_pick_and_unexports_it() {
    let mut served = served().await;
    let asked = served.ask("OpenFile", FIRST, BusOptions::new());
    let pick = served.next_command().await;
    served.close(FIRST).await.unwrap();
    let cancel = served.next_command().await;
    assert_eq!(cancel.verb, "files.pick_cancel");
    assert_eq!(cancel.args, json!({"pick": FIRST}));
    let answer = answer_of(asked).await;
    assert_eq!(answer, (2, HashMap::new()));
    let gone = served.close(FIRST).await.unwrap_err();
    let zbus::Error::MethodError(name, _, _) = gone else {
        panic!("{gone:?}");
    };
    assert_eq!(name.as_str(), "org.freedesktop.DBus.Error.UnknownObject");
    drop(pick);
}

#[tokio::test]
async fn a_cancelled_pick_answers_one_and_a_failed_one_two() {
    let mut served = served().await;
    let asked = served.ask("SaveFile", FIRST, BusOptions::new());
    served
        .next_command()
        .await
        .reply
        .err(CmdError::new("canceled", "Cancelled".into()));
    assert_eq!(answer_of(asked).await, (1, HashMap::new()));
    let asked = served.ask("SaveFile", SECOND, BusOptions::new());
    served
        .next_command()
        .await
        .reply
        .err(CmdError::unavailable("no ui came".into()));
    assert_eq!(answer_of(asked).await, (2, HashMap::new()));
}

#[tokio::test]
async fn two_requests_wait_side_by_side_and_each_gets_its_own_answer() {
    let mut served = served().await;
    let names: Vec<Vec<u8>> = vec![b"one.txt\0".to_vec(), b"two.txt\0".to_vec()];
    let first = served.ask(
        "SaveFiles",
        FIRST,
        HashMap::from([("files", BusValue::from(names))]),
    );
    let first_pick = served.next_command().await;
    let second = served.ask("OpenFile", SECOND, BusOptions::new());
    let second_pick = served.next_command().await;
    assert_eq!(first_pick.args["mode"], "save_many");
    assert_eq!(second_pick.args["pick"], SECOND);
    second_pick.reply.ok(json!({"paths": ["/tmp/b"]}));
    assert_eq!(uris(&answer_of(second).await), ["file:///tmp/b"]);
    first_pick
        .reply
        .ok(json!({"paths": ["/tmp/out/one.txt", "/tmp/out/two.txt"]}));
    let first = answer_of(first).await;
    assert_eq!(
        uris(&first),
        ["file:///tmp/out/one.txt", "file:///tmp/out/two.txt"]
    );
}
