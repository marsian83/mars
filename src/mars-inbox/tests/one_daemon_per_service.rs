#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

use std::fs;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use zbus::fdo::{DBusProxy, RequestNameFlags};

const NAME: &str = "org.mars.Inbox.Gmail";
const ROUNDS: usize = 10;
const WITHIN: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(10);

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

impl Running {
    fn start(command: &mut Command) -> Running {
        let quiet = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Running(quiet.spawn().unwrap())
    }

    fn ended(&mut self) -> ExitStatus {
        within("the daemon left", || self.0.try_wait().unwrap())
    }
}

fn within<T>(what: &str, mut happened: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + WITHIN;
    loop {
        if let Some(found) = happened() {
            return found;
        }
        assert!(Instant::now() < deadline, "not within {WITHIN:?}: {what}");
        thread::sleep(POLL);
    }
}

fn until_the_test_ends(program: &str) -> Command {
    let mut command = Command::new("setpriv");
    command.args(["--pdeathsig", "TERM", program]);
    command
}

fn private_bus(dir: &Path) -> (Running, String) {
    let socket = dir.join("bus");
    let conf = dir.join("bus.conf");
    fs::write(
        &conf,
        format!(
            r#"<busconfig><type>session</type><listen>unix:path={}</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>"#,
            socket.display()
        ),
    )
    .unwrap();
    let bus = Running::start(
        until_the_test_ends("dbus-daemon")
            .arg(format!("--config-file={}", conf.display()))
            .args(["--nofork", "--nopidfile"]),
    );
    within("the bus is up", || UnixStream::connect(&socket).ok());
    (bus, format!("unix:path={}", socket.display()))
}

fn gmail_daemon(home: &Path, bus: &str) -> Running {
    Running::start(
        until_the_test_ends(env!("CARGO_BIN_EXE_mars-inbox"))
            .arg("gmail")
            .env_clear()
            .env("HOME", home)
            .env("XDG_RUNTIME_DIR", home)
            .env("DBUS_SESSION_BUS_ADDRESS", bus),
    )
}

async fn take_the_name_again_and_again(bus: String) {
    let connection = zbus::connection::Builder::address(bus.as_str())
        .unwrap()
        .build()
        .await
        .unwrap();
    let dbus = DBusProxy::new(&connection).await.unwrap();
    let flags = RequestNameFlags::AllowReplacement
        | RequestNameFlags::ReplaceExisting
        | RequestNameFlags::DoNotQueue;
    loop {
        dbus.request_name(NAME.try_into().unwrap(), flags)
            .await
            .unwrap();
    }
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_daemon_whose_name_is_taken_the_moment_it_has_it_leaves() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = fresh_dir("one-daemon");
    let (_bus, address) = private_bus(&dir);
    runtime.spawn(take_the_name_again_and_again(address.clone()));
    for _ in 0..ROUNDS {
        assert!(gmail_daemon(&dir, &address).ended().success());
    }
    fs::remove_dir_all(&dir).ok();
}
