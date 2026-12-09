use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::child::{self, Refusal, refusal};
use super::sevenzip;
use crate::util::fingerprint::Fingerprint;
use crate::util::helper_child::Request;
use crate::util::wire_path::{path_from_wire, wire_path};

mod changes;
mod sed_rules;
mod tool;
mod watch;

use sed_rules::rules;
use watch::{Input, Share, Watch};

pub(crate) use changes::Changes;
pub(crate) use tool::{Compression, Tool};

const SEVEN_ZIP: &str = "7z";
const TAR: &str = "bsdtar";
const NO_FOLLOW: i32 = 0o400_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Plan {
    pub tool: Tool,
    pub print: Fingerprint,
    pub output: String,
    pub staged: String,
    pub changes: Changes,
    pub password: Option<String>,
    pub header_encrypted: bool,
    pub expected: u64,
}

pub(crate) fn rebuild(request: Request) {
    let outcome = rebuilt(&request);
    match outcome {
        Ok(()) => request.done(json!({})),
        Err(refused) => request.fail(refused.code, &refused.msg),
    }
}

fn rebuilt(request: &Request) -> Result<(), Refusal> {
    let archive = path_from_wire(&request.args["archive"])
        .ok_or_else(|| refusal("bad_request", "archive: a path"))?;
    let work = path_from_wire(&request.args["work"])
        .ok_or_else(|| refusal("bad_request", "work: a folder"))?;
    let plan: Plan = serde_json::from_value(request.args["plan"].clone())
        .map_err(|error| refusal("bad_request", format!("plan: {error}")))?;
    let mut source = File::options()
        .read(true)
        .custom_flags(NO_FOLLOW)
        .open(&archive)?;
    if !Fingerprint::of_open(&source)
        .map_err(io::Error::from)?
        .unchanged(&plan.print)
    {
        return Err(refusal(
            "changed",
            "The archive changed before it could be read",
        ));
    }
    let watch = Watch {
        request,
        work: &work,
        expected: plan.expected.max(1),
    };
    let output = work.join(&plan.output);
    let checking = match plan.tool {
        Tool::SevenZip => with_seven_zip(&watch, &mut source, &output, &plan)?,
        Tool::Tar(compression) => with_tar(&watch, source, compression, &plan)?,
    };
    checked(&watch, &output, &plan, checking)
}

fn with_seven_zip(
    watch: &Watch<'_>,
    source: &mut File,
    copy: &Path,
    plan: &Plan,
) -> Result<Share, Refusal> {
    let changes = &plan.changes;
    let renames: Vec<OsString> = changes
        .renames
        .iter()
        .flat_map(|(from, to)| [OsString::from(from), OsString::from(to)])
        .collect();
    let removes: Vec<OsString> = changes.removes.iter().map(OsString::from).collect();
    let adds: Vec<OsString> = changes.adds.iter().map(OsString::from).collect();
    let passes: Vec<(&str, Vec<OsString>)> = [("d", removes), ("rn", renames), ("a", adds)]
        .into_iter()
        .filter(|(_, names)| !names.is_empty())
        .collect();
    let count = passes.len() + 2;
    watch.copied(source, copy, Share { done: 0, count })?;
    let zip = !sevenzip::is_seven_zip(copy);
    for (done, (verb, names)) in passes.into_iter().enumerate() {
        let mut command = Command::new(SEVEN_ZIP);
        command.args([verb, "-bd", "-y", "-spd", "-bso0", "-bsp0", "-sccUTF-8"]);
        if verb == "a" {
            command
                .arg("-snl")
                .current_dir(watch.work.join(&plan.staged));
            if zip && plan.password.is_some() {
                command.arg("-mem=AES256");
            }
        }
        if plan.password.is_some() {
            command.arg("-p");
        }
        if plan.header_encrypted {
            command.arg("-mhe=on");
        }
        command.arg("--").arg(copy).args(names);
        let share = Share {
            done: done + 1,
            count,
        };
        watch.ran(command, Input::Password(plan.password.as_deref()), share)?;
    }
    Ok(Share {
        done: count - 1,
        count,
    })
}

fn with_tar(
    watch: &Watch<'_>,
    source: File,
    compression: Compression,
    plan: &Plan,
) -> Result<Share, Refusal> {
    let mut command = Command::new(TAR);
    command
        .arg("-c")
        .arg("-P")
        .arg("-f")
        .arg(watch.work.join(&plan.output));
    command.args(compression.switches());
    for rule in rules(&plan.changes, &plan.staged) {
        command.arg("-s").arg(rule);
    }
    command.arg("@-");
    if !plan.changes.adds.is_empty() {
        command.arg("-C").arg(watch.work);
        for add in &plan.changes.adds {
            command.arg(format!("{}/{add}", plan.staged));
        }
    }
    watch.ran(command, Input::Archive(source), Share { done: 0, count: 2 })?;
    Ok(Share { done: 1, count: 2 })
}

fn checked(watch: &Watch<'_>, output: &Path, plan: &Plan, share: Share) -> Result<(), Refusal> {
    let present = child::shown_names(output, plan.password.as_deref(), &mut |within| {
        watch.noted(share.fraction_within(within));
    })?;
    match plan.changes.missed(&present) {
        Some(name) => Err(refusal(
            "failed",
            format!("{name} couldn't be changed in the archive, so the archive was left as it was"),
        )),
        None => Ok(()),
    }
}

#[must_use]
pub(crate) fn wire_args(archive: &Path, work: &Path, plan: &Plan) -> Value {
    json!({
        "archive": wire_path(archive),
        "work": wire_path(work),
        "plan": plan,
    })
}
