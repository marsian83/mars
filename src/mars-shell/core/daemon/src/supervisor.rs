use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::task::JoinError;

use crate::hub::ModuleStatus;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{Ctx, Host, Module};
use crate::stall;

const FIRST_BACKOFF: Duration = Duration::from_secs(1);
const LONGEST_BACKOFF: Duration = Duration::from_mins(1);
const HEALTHY_AFTER: Duration = Duration::from_mins(1);

pub(super) fn start(module: Arc<dyn Module>, host: Arc<Host>) {
    stall::spawn("supervisor", async move {
        let Host { hub, opts, .. } = &*host;
        let id = module.id();
        let mail = hub.mailbox(id).expect("declared before start");
        let running = if opts.may_act(id) {
            ModuleStatus::Running
        } else {
            ModuleStatus::Observe
        };
        let mut backoff = FIRST_BACKOFF;
        let mut restarts = 0_u32;
        loop {
            let ctx = Ctx::new(id, &host, Arc::clone(&mail));
            mail.open();
            hub.module_status(id, running, restarts, None);
            hub.reopen(id);
            let began = Instant::now();
            let ended = stall::spawn(id, module.run(ctx)).await;
            answer_unavailable(id, mail.close());
            hub.prompts_drop_owned_by(id);
            let error = match ended {
                Ok(Ok(())) => {
                    log::info!("module {id} finished");
                    hub.module_status(id, ModuleStatus::Off, restarts, None);
                    return;
                }
                Ok(Err(error)) => format!("{error:#}"),
                Err(join) => join_error_text(join),
            };
            log::error!(
                "module {id}: {error}; restarting in {} s",
                backoff.as_secs()
            );
            hub.module_status(id, ModuleStatus::Restarting, restarts, Some(&error));
            hub.mark_not_ready(id);
            if began.elapsed() > HEALTHY_AFTER {
                backoff = FIRST_BACKOFF;
            }
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(LONGEST_BACKOFF);
            restarts += 1;
        }
    });
}

fn answer_unavailable(id: &str, waiting: Vec<Cmd>) {
    for cmd in waiting {
        cmd.reply
            .err(CmdError::unavailable(format!("{id} is restarting")));
    }
}

fn join_error_text(join: JoinError) -> String {
    if join.is_panic() {
        format!("panicked: {}", panic_text(&*join.into_panic()))
    } else {
        join.to_string()
    }
}

fn panic_text(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(ToString::to_string)
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".into())
}
