use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

pub fn spawn_in_own_session(mut command: Command) -> io::Result<tokio::process::Child> {
    // SAFETY: setsid is async-signal-safe; nothing else runs between fork and exec.
    unsafe {
        command.pre_exec(|| rustix::process::setsid().map(drop).map_err(Into::into));
    }
    tokio::process::Command::from(command).spawn()
}

pub fn spawn_detached(command: Command) -> io::Result<()> {
    spawn_in_own_session(command).map(reaped_when_done)
}

pub fn reaped_when_done(mut child: tokio::process::Child) {
    tokio::spawn(async move {
        if let Err(error) = child.wait().await {
            log::warn!("reaping a started program: {error}");
        }
    });
}
