use std::io;
use std::io::IsTerminal;
use std::io::Write;
use std::path::PathBuf;
use std::process;

use anyhow::Context;
use futures_lite::StreamExt;
use zbus::Connection;
use zbus::Proxy;

use crate::bus::BUS_NAME;
use crate::bus::OBJECT_PATH;
use crate::files::DONE;
use crate::files::SENDING;
use crate::files::TransferRow;
use crate::files::words::bytes;

pub(crate) const COMMAND: &str = "send";
const INTERFACE: &str = "org.mars.Link1";
const USAGE: &str = "usage: mars-link send [--to NAME] FILE...";
const STOPPED: &str = "mars-link stopped";
const EXIT_FAILED: i32 = 1;
const EXIT_USAGE: i32 = 2;
const EXIT_INTERRUPTED: i32 = 130;
const PERCENT: u64 = 100;

pub(crate) type DeviceRow = (String, String, String, String, bool, bool, u64);

struct Request {
    to: Option<String>,
    files: Vec<PathBuf>,
}

pub(crate) fn run(arguments: Vec<String>) -> ! {
    let code = match parse(arguments) {
        Ok(Some(request)) => sent(request),
        Ok(None) => {
            say(&mut io::stdout(), USAGE);
            0
        }
        Err(problem) => {
            say(&mut io::stderr(), &format!("mars-link: {problem}\n{USAGE}"));
            EXIT_USAGE
        }
    };
    process::exit(code)
}

fn sent(request: Request) -> i32 {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            say(&mut io::stderr(), &format!("mars-link: {error}"));
            return EXIT_FAILED;
        }
    };
    runtime.block_on(send(request)).unwrap_or_else(|error| {
        say(&mut io::stderr(), &format!("mars-link: {error:#}"));
        EXIT_FAILED
    })
}

fn parse(arguments: Vec<String>) -> Result<Option<Request>, String> {
    let mut to = None;
    let mut files = Vec::new();
    let mut options_end = false;
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if options_end {
            files.push(argument);
            continue;
        }
        match argument.as_str() {
            "-h" | "--help" => return Ok(None),
            "--" => options_end = true,
            "--to" => to = Some(arguments.next().ok_or("--to needs a device name")?),
            other => match other.strip_prefix("--to=") {
                Some(name) => to = Some(name.to_owned()),
                None if other.starts_with('-') && other.len() > 1 => {
                    return Err(format!("unknown option {other}"));
                }
                None => files.push(argument),
            },
        }
    }
    if files.is_empty() {
        return Err("no files given".to_owned());
    }
    let files = files
        .into_iter()
        .map(|file| std::path::absolute(&file).map_err(|error| format!("{file}: {error}")))
        .collect::<Result<_, _>>()?;
    Ok(Some(Request { to, files }))
}

async fn send(request: Request) -> anyhow::Result<i32> {
    let bus = Connection::session().await.context("no session bus")?;
    let link = Proxy::new(&bus, BUS_NAME, OBJECT_PATH, INTERFACE).await?;
    let devices: Vec<DeviceRow> = link
        .call("Devices", &())
        .await
        .context("mars-link isn't running")?;
    let (key, name) = pick(&devices, request.to.as_deref())?;
    let mut changes = link.receive_signal("TransferChanged").await?;
    let mut owners = link.receive_owner_changed().await?;
    let paths: Vec<String> = request
        .files
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    let transfer: u64 = link
        .call("SendFiles", &(key.as_str(), paths))
        .await
        .map_err(|error| anyhow::anyhow!(reason(&error)))?;
    let shows_progress = io::stderr().is_terminal();
    loop {
        let message = tokio::select! {
            biased;
            interrupted = tokio::signal::ctrl_c() => {
                interrupted?;
                let _: bool = link.call("CancelTransfer", &(transfer,)).await?;
                clear_line(shows_progress);
                say(&mut io::stderr(), "Canceled");
                return Ok(EXIT_INTERRUPTED);
            }
            message = changes.next() => message.context(STOPPED)?,
            _ = owners.next() => {
                clear_line(shows_progress);
                anyhow::bail!(STOPPED);
            }
        };
        let Ok((row,)) = message.body().deserialize::<(TransferRow,)>() else {
            continue;
        };
        if row.0 == transfer
            && let Some(exit_code) = tell(&name, &row, shows_progress)
        {
            return Ok(exit_code);
        }
    }
}

fn tell(name: &str, row: &TransferRow, shows_progress: bool) -> Option<i32> {
    let (_, _, _, state, done, total, detail, _, _) = row;
    if state == SENDING {
        if shows_progress {
            show_progress(name, *done, *total);
        }
        return None;
    }
    clear_line(shows_progress);
    if state == DONE {
        say(&mut io::stdout(), detail);
        return Some(0);
    }
    say(&mut io::stderr(), &format!("mars-link: {detail}"));
    Some(EXIT_FAILED)
}

fn names<'a>(devices: impl IntoIterator<Item = &'a DeviceRow>) -> String {
    devices
        .into_iter()
        .map(|(_, name, ..)| name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn pick(devices: &[DeviceRow], to: Option<&str>) -> anyhow::Result<(String, String)> {
    let linked = |(_, _, link, ..): &&DeviceRow| !link.is_empty();
    let Some(to) = to else {
        let linked: Vec<&DeviceRow> = devices.iter().filter(linked).collect();
        return match linked.as_slice() {
            [(key, name, ..)] => Ok((key.clone(), name.clone())),
            [] if devices.is_empty() => anyhow::bail!("no phone or tablet is paired"),
            [] => anyhow::bail!("no phone or tablet is linked right now"),
            several => anyhow::bail!(
                "several devices are linked ({}): pick one with --to NAME",
                names(several.iter().copied())
            ),
        };
    };
    let matching: Vec<&DeviceRow> = devices
        .iter()
        .filter(|(key, name, ..)| name.eq_ignore_ascii_case(to) || key.starts_with(to))
        .collect();
    match matching.as_slice() {
        [device] if linked(device) => Ok((device.0.clone(), device.1.clone())),
        [device] => anyhow::bail!("{} isn't linked right now", device.1),
        [] => anyhow::bail!(
            "no paired device is called {to} (paired: {})",
            names(devices)
        ),
        _ => anyhow::bail!("several paired devices are called {to}"),
    }
}

fn reason(error: &zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(_, Some(words), _) => words.clone(),
        other => other.to_string(),
    }
}

fn show_progress(device: &str, done: u64, total: u64) {
    let percent = done.saturating_mul(PERCENT) / total.max(1);
    let line = format!(
        "\r\x1b[2KSending to {device}: {percent}% ({} of {})",
        bytes(done),
        bytes(total)
    );
    let mut stderr = io::stderr();
    stderr.write_all(line.as_bytes()).ok();
    stderr.flush().ok();
}

fn clear_line(shows_progress: bool) {
    if shows_progress {
        io::stderr().write_all(b"\r\x1b[2K").ok();
    }
}

fn say(to: &mut impl Write, text: &str) {
    writeln!(to, "{text}").ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, name: &str, link: &str) -> DeviceRow {
        (
            key.to_owned(),
            name.to_owned(),
            link.to_owned(),
            String::new(),
            true,
            true,
            0,
        )
    }

    #[test]
    fn the_only_linked_device_is_picked() {
        let devices = [row("k1", "Tab", "wifi"), row("k2", "Phone", "")];
        assert_eq!(pick(&devices, None).unwrap().1, "Tab");
        assert_eq!(pick(&devices, Some("tab")).unwrap().0, "k1");
        assert!(pick(&devices, Some("Phone")).is_err());
        assert!(pick(&devices, Some("Watch")).is_err());
    }

    #[test]
    fn only_the_linked_devices_are_offered_when_several_are() {
        let devices = [
            row("k1", "Tab", "wifi"),
            row("k2", "Phone", "cable"),
            row("k3", "Watch", ""),
        ];
        let problem = pick(&devices, None).unwrap_err().to_string();
        assert!(problem.contains("(Tab, Phone)"), "{problem}");
        let problem = pick(&devices, Some("Desk")).unwrap_err().to_string();
        assert!(problem.contains("(paired: Tab, Phone, Watch)"), "{problem}");
    }

    #[test]
    fn options_and_files_are_told_apart() {
        let request = parse(vec!["--to".into(), "Tab".into(), "a.pdf".into()])
            .unwrap()
            .unwrap();
        assert_eq!(request.to.as_deref(), Some("Tab"));
        assert!(request.files[0].is_absolute());
        assert!(parse(vec!["--bogus".into(), "a".into()]).is_err());
        assert!(parse(Vec::new()).is_err());
        assert!(parse(vec!["--help".into()]).unwrap().is_none());
    }
}
