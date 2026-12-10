use std::fs;
use std::path::Path;
use std::time::Duration;

use super::case_run::AGENT_WAIT;
use super::case_run::CaseRun;
use crate::findings::Findings;
use crate::matrix::Graphics;
use crate::matrix::GraphicsCase;
use crate::matrix::MachineOptions;
use crate::qemu::shows_something;
use crate::report::Verdict;

const FRONT_END_TOOL: &str = "/usr/lib/mars-vmtest/front-end";
const FRONT_END_WAIT: Duration = Duration::from_secs(300);
const RENDER_NODES: &str = "/dev/dri";
const RENDER_NODE_PREFIX: &str = "renderD";

pub(crate) fn run(run: &mut CaseRun<'_>, graphics: &GraphicsCase) -> anyhow::Result<Verdict> {
    if graphics.device == Graphics::VirtioGl && !has_render_node() {
        return Ok(Verdict::Skipped(format!(
            "virtio-gl needs a render node in {RENDER_NODES} on this host"
        )));
    }
    let options = MachineOptions {
        graphics: graphics.device,
        kernel_words: graphics.kernel_words.clone(),
        ..MachineOptions::default()
    };
    let mut findings = Findings::default();
    let mut machine = run.boot_live(&options)?;
    let mut agent = machine.agent(AGENT_WAIT)?;
    let word = graphics.front_end.word();
    let ran = agent.run(&format!("{FRONT_END_TOOL} {word}"), &[], FRONT_END_WAIT)?;
    if ran.succeeded() {
        run.timings.mark("boot_to_front_end", machine.started());
    } else {
        findings.note(format!(
            "the {word} front end didn't come up: {}",
            ran.stderr_tail()
        ));
    }
    machine.screenshot("front-end")?;
    let pixels = machine.screen_pixels("front-end")?;
    if !shows_something(&pixels)? {
        findings.note("the screen shows a single colour".to_owned());
    }
    fs::remove_file(&pixels)?;
    machine.cut_power()?;
    Ok(Verdict::Checked(findings))
}

fn has_render_node() -> bool {
    let Ok(entries) = fs::read_dir(Path::new(RENDER_NODES)) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        entry
            .file_name()
            .to_string_lossy()
            .starts_with(RENDER_NODE_PREFIX)
    })
}
