use std::env;
use std::process::Command;

use crate::options;

pub fn child_env(command: &mut Command, token: Option<&str>) {
    for var in [
        "LD_PRELOAD",
        "PYTHONPATH",
        "XDG_ACTIVATION_TOKEN",
        "DESKTOP_STARTUP_ID",
    ] {
        command.env_remove(var);
    }
    for var in ["XDG_STATE_HOME", "XDG_CACHE_HOME"] {
        let marker = format!("MARS_CORE_USER_{var}");
        if env::var_os(&marker).is_some() {
            match options::user_dir(var) {
                Some(value) => command.env(var, value),
                None => command.env_remove(var),
            };
            command.env_remove(marker);
        }
    }
    if let Some(token) = token {
        command.env("XDG_ACTIVATION_TOKEN", token);
    }
}
