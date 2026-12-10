use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::Context;

use super::standin_path;
use crate::guest::Agent;
use crate::matrix::FixtureSpec;

const PREPARE_DIR: &str = "prepare";
const LIST_WAIT: Duration = Duration::from_secs(60);
const PREPARE_LIMIT: Duration = Duration::from_secs(900);

pub(crate) fn disk_paths(
    agent: &mut Agent,
    spec: &FixtureSpec,
) -> anyhow::Result<BTreeMap<String, String>> {
    let listing = agent.output("lsblk -dnpo PATH,SERIAL", LIST_WAIT)?;
    let by_serial: BTreeMap<&str, &str> = listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let path = fields.next()?;
            Some((fields.next()?, path))
        })
        .collect();
    spec.disks
        .iter()
        .map(|disk| {
            let serial = disk.serial();
            let path = by_serial
                .get(serial.as_str())
                .with_context(|| format!("the guest shows no disk with serial {serial}"))?;
            Ok((disk.name.clone(), (*path).to_owned()))
        })
        .collect()
}

pub(crate) fn script_with_disks(
    spec: &FixtureSpec,
    paths: &BTreeMap<String, String>,
    body: &str,
) -> String {
    let mut script = String::from("set -euo pipefail\nexport PATH=/usr/bin LC_ALL=C\n");
    for disk in &spec.disks {
        if let Some(path) = paths.get(&disk.name) {
            export(&mut script, &disk.variable(), path);
        }
    }
    for (name, value) in &spec.env {
        export(&mut script, name, value);
    }
    for name in &spec.standins {
        export(
            &mut script,
            &format!("STANDIN_{}", name.to_ascii_uppercase()),
            &standin_path(name),
        );
    }
    script.push_str(body);
    script
}

pub(crate) fn run_prepared(
    agent: &mut Agent,
    source: &Path,
    names: &[String],
    spec: &FixtureSpec,
    paths: &BTreeMap<String, String>,
) -> anyhow::Result<()> {
    for name in names {
        let file = source.join(PREPARE_DIR).join(format!("{name}.sh"));
        let body =
            fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
        let ran = agent.run(&script_with_disks(spec, paths, &body), &[], PREPARE_LIMIT)?;
        if !ran.succeeded() {
            anyhow::bail!(
                "prepare step {name} ended with {:?}:\n{}",
                ran.exit,
                ran.stderr_tail()
            );
        }
    }
    Ok(())
}

fn export(script: &mut String, name: &str, value: &str) {
    let quoted = value.replace('\'', r"'\''");
    writeln!(script, "export {name}='{quoted}'").expect("writing to a String never fails");
}
