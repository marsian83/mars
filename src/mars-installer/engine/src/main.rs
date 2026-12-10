use std::env;
use std::fs;
use std::io;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use mars_installd::calibration;
use mars_installd::cli::Invocation;
use mars_installd::devices::RealDevices;
use mars_installd::fixture::Fixture;
use mars_installd::hardware;
use mars_installd::live;
use mars_installd::medium;
use mars_installd::runner::RealRunner;
use mars_installd::scan::SystemView;
use mars_installd::scan::scan;
use mars_installd::server;
use mars_installd::server::AllowedPeers;
use mars_installd::server::SocketAccess;
use mars_installd::state::Install;
use tokio::runtime::Runtime;

const FIXTURE_SOCKET_MODE: u32 = 0o600;
const CLIENT_GROUP: &str = "mars-live";
const GROUP_FILE: &str = "/etc/group";
const PASSWD_FILE: &str = "/etc/passwd";

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match Invocation::parse(&args)? {
        Invocation::Serve => serve_activated(),
        Invocation::Scan => print_scan(),
        Invocation::Fixture { fixture, socket } => serve_fixture(&fixture, &socket),
        Invocation::VerifyMedium { medium, out } => medium::verify(&medium, &out),
        Invocation::CalibrateLuks { out } => calibration::calibrate_luks(&out),
        Invocation::ProbeHardware { store, out } => hardware::probe(&store, &out),
    }
}

fn runtime() -> anyhow::Result<Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("starting the runtime")
}

fn print_scan() -> anyhow::Result<()> {
    let machine = runtime()?
        .block_on(scan(&RealRunner, &RealDevices, &SystemView::live()))?
        .machine();
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, &machine).context("printing the scan")?;
    writeln!(stdout).context("printing the scan")
}

fn client_peers() -> anyhow::Result<AllowedPeers> {
    let groups = fs::read_to_string(GROUP_FILE).context("reading the groups")?;
    let users = fs::read_to_string(PASSWD_FILE).context("reading the users")?;
    AllowedPeers::root_and_group(CLIENT_GROUP, &groups, &users)
        .with_context(|| format!("group {CLIENT_GROUP} is missing"))
}

fn serve_activated() -> anyhow::Result<()> {
    let peers = client_peers()?;
    let started = live::start()?;
    runtime()?.block_on(async {
        let listener = server::activated_listener()?;
        let install = Install::new(started.rules, started.unfinished);
        server::serve(Arc::new(started.steps), install, listener, peers)
            .await
            .context("serving the installer")
    })
}

fn serve_fixture(fixture: &Path, socket: &Path) -> anyhow::Result<()> {
    let fixture = Fixture::load(fixture)?;
    let uid = fs::metadata("/proc/self")
        .context("reading who runs the fixture")?
        .uid();
    runtime()?.block_on(async {
        let access = SocketAccess {
            mode: FIXTURE_SOCKET_MODE,
            group: None,
        };
        let listener = server::listen(socket, access)
            .with_context(|| format!("listening on {}", socket.display()))?;
        let install = Install::new(fixture.rules, fixture.unfinished);
        server::serve(
            Arc::new(fixture.steps),
            install,
            listener,
            AllowedPeers::only(uid),
        )
        .await
        .context("serving the fixture")
    })
}
