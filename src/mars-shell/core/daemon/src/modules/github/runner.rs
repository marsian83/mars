use std::future;
use std::mem;

use serde_json::json;
use tokio::sync::watch;
use tokio::task::JoinSet;

use super::account::{self, Account};
use super::gh;
use super::sign_in::{Ending, Failure, Heard, SignIn};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;

const SIGN_IN: &str = "github.sign_in";
const SIGN_IN_STOP: &str = "github.sign_in_stop";
const BUSY: &str = "busy";
const FAILED: &str = "failed";
const SIGNING_IN_ALREADY: &str = "A sign-in to GitHub is running already";
const NOT_INSTALLED: &str = "GitHub CLI (gh) isn't installed";

enum Signing {
    Idle,
    Running(Box<SignIn>),
    Settling,
}

struct Read {
    generation: u64,
    account: Account,
}

pub(super) struct Runner {
    ctx: Ctx,
    followed: watch::Receiver<bool>,
    account: Account,
    signing: Signing,
    failed: Option<Failure>,
    reads: JoinSet<Read>,
    read_again: bool,
    generation: u64,
    settling: JoinSet<Account>,
}

impl Runner {
    pub(super) async fn start(ctx: Ctx) -> Runner {
        let followed = ctx
            .hub
            .subscribed(account::TOPIC)
            .expect("the module declares its topics before it runs");
        let runner = Runner {
            ctx,
            followed,
            account: Account::read().await,
            signing: Signing::Idle,
            failed: None,
            reads: JoinSet::new(),
            read_again: false,
            generation: 0,
            settling: JoinSet::new(),
        };
        runner.publish();
        runner
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        loop {
            tokio::select! {
                changed = self.followed.changed() => {
                    changed?;
                    self.follow_changed();
                }
                Some(read) = self.reads.join_next(), if !self.reads.is_empty() => {
                    self.account_read(read?);
                }
                Some(settled) = self.settling.join_next(), if !self.settling.is_empty() => {
                    self.settled(settled?);
                }
                heard = heard_from(&mut self.signing) => self.sign_in_heard(heard),
                cmd = self.ctx.cmd() => self.answer(cmd),
            }
        }
    }

    fn answer(&mut self, cmd: Cmd) {
        let answer = match cmd.verb.as_str() {
            SIGN_IN => self.start_sign_in(),
            SIGN_IN_STOP => self.ctx.acting().map(|()| self.stop_sign_in()),
            verb => Err(CmdError::unknown(format!("no command {verb}"))),
        };
        cmd.reply.send(answer.map(|()| json!({})));
    }

    fn follow_changed(&mut self) {
        if *self.followed.borrow_and_update() {
            self.read_account();
        } else {
            self.stop_sign_in();
        }
    }

    fn start_sign_in(&mut self) -> Result<(), CmdError> {
        self.ctx.acting()?;
        if !matches!(self.signing, Signing::Idle) {
            return Err(CmdError::new(BUSY, SIGNING_IN_ALREADY.into()));
        }
        if !gh::installed() {
            self.account = Account::default();
            self.publish();
            return Err(CmdError::unavailable(NOT_INSTALLED.into()));
        }
        let sign_in = SignIn::start()
            .map_err(|error| CmdError::new(FAILED, format!("starting gh auth login: {error}")))?;
        self.signing = Signing::Running(Box::new(sign_in));
        self.failed = None;
        self.publish();
        Ok(())
    }

    fn stop_sign_in(&mut self) {
        let mut sign_in = match mem::replace(&mut self.signing, Signing::Settling) {
            Signing::Running(sign_in) => sign_in,
            other => {
                self.signing = other;
                return;
            }
        };
        self.settling.spawn(async move {
            sign_in.stop().await;
            let account = Account::read().await;
            if account.login.is_some() {
                gh::set_up_git().await;
            }
            account
        });
        self.publish();
    }

    fn sign_in_heard(&mut self, heard: Heard) {
        match heard {
            Heard::Said => self.open_the_shown_url(),
            Heard::Ended(Ending::SignedIn) => {
                self.signing = Signing::Settling;
                self.settling.spawn(async {
                    gh::set_up_git().await;
                    Account::read().await
                });
            }
            Heard::Ended(Ending::Failed(failure)) => {
                self.signing = Signing::Idle;
                self.failed = Some(failure);
            }
        }
        self.publish();
    }

    fn open_the_shown_url(&mut self) {
        let Signing::Running(sign_in) = &mut self.signing else {
            return;
        };
        let Some(url) = sign_in.url_to_open() else {
            return;
        };
        if !self
            .ctx
            .hub
            .tell("spawn", "spawn.open", json!({"uri": url}))
        {
            log::info!("github: spawn isn't running to open {url}");
        }
    }

    fn read_account(&mut self) {
        if self.reads.is_empty() {
            let generation = self.generation;
            self.reads.spawn(async move {
                Read {
                    generation,
                    account: Account::read().await,
                }
            });
        } else {
            self.read_again = true;
        }
    }

    fn account_read(&mut self, read: Read) {
        if mem::take(&mut self.read_again) {
            self.read_account();
        }
        if read.generation < self.generation {
            return;
        }
        self.account = read.account;
        self.publish();
    }

    fn settled(&mut self, account: Account) {
        self.account = account;
        self.generation += 1;
        self.signing = Signing::Idle;
        self.publish();
    }

    fn publish(&self) {
        let signing_in = match &self.signing {
            Signing::Idle => None,
            Signing::Running(sign_in) => Some(sign_in.prompt_json()),
            Signing::Settling => Some(json!({"finishing": true})),
        };
        self.ctx.state(
            account::TOPIC,
            json!({
                "installed": self.account.installed,
                "signed_in": self.account.login.is_some(),
                "login": self.account.login,
                "signing_in": signing_in,
                "failed": self.failed.map(Failure::words),
            }),
        );
    }
}

async fn heard_from(signing: &mut Signing) -> Heard {
    match signing {
        Signing::Running(sign_in) => sign_in.heard().await,
        Signing::Idle | Signing::Settling => future::pending().await,
    }
}
