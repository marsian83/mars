use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::hub_handle::Hub;
use crate::mailbox::Mailbox;
use crate::module::{BoxFuture, Ctx, Module};
use crate::options::{Options, Profile};

struct NeverRun(&'static str);

impl Module for NeverRun {
    fn id(&self) -> &'static str {
        self.0
    }

    fn run(&self, _ctx: Ctx) -> BoxFuture {
        Box::pin(std::future::pending())
    }
}

#[must_use]
pub fn hub_declaring(id: &'static str) -> (Hub, Arc<Mailbox>) {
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
    let module: Arc<dyn Module> = Arc::new(NeverRun(id));
    hub.declare_module(&module);
    let mailbox = hub.mailbox(id).expect("a declared module has a mailbox");
    (hub, mailbox)
}
