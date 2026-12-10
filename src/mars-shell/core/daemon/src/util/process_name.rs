use std::fs;
use std::path::Path;

const KERNEL_NAME_BYTES: usize = 15;
const ARGUMENT_END: char = '\0';
const LINE_END: char = '\n';
const CUT_MARK: char = '…';

#[must_use]
pub fn process_name(proc_root: &Path, pid: u32) -> String {
    let process = proc_root.join(pid.to_string());
    let kernel_name = fs::read_to_string(process.join("comm"))
        .map(|name| name.trim_end_matches(LINE_END).to_string())
        .unwrap_or_default();
    if kernel_name.len() < KERNEL_NAME_BYTES {
        return kernel_name;
    }
    fs::read_to_string(process.join("cmdline"))
        .ok()
        .and_then(|command_line| uncut_name(&kernel_name, &command_line))
        .unwrap_or_else(|| format!("{}{CUT_MARK}", kernel_name.trim_end()))
}

fn uncut_name(kernel_name: &str, command_line: &str) -> Option<String> {
    let program = command_line.split(ARGUMENT_END).next()?;
    let program_name = Path::new(program).file_name()?.to_str()?;
    program_name
        .starts_with(kernel_name)
        .then(|| program_name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(test: &str, kernel_name: &str, command_line: &str) -> String {
        let proc_root =
            std::env::temp_dir().join(format!("process-name-{test}-{}", std::process::id()));
        let process = proc_root.join("42");
        fs::create_dir_all(&process).unwrap();
        fs::write(process.join("comm"), format!("{kernel_name}\n")).unwrap();
        fs::write(process.join("cmdline"), command_line).unwrap();
        let name = process_name(&proc_root, 42);
        fs::remove_dir_all(proc_root).unwrap();
        name
    }

    #[test]
    fn a_name_the_kernel_cut_shows_whole_from_the_command_line() {
        assert_eq!(
            named(
                "cut",
                "WebKitWebProces",
                "/usr/lib/webkitgtk-6.0/WebKitWebProcess\x007\x00"
            ),
            "WebKitWebProcess"
        );
    }

    #[test]
    fn a_cut_name_the_command_line_cannot_complete_is_marked_as_cut() {
        let content_process = "/opt/zen/zen\x00-contentproc\x00";
        assert_eq!(
            named("renamed", "Isolated Web Co", content_process),
            "Isolated Web Co…"
        );
        assert_eq!(
            named("cut-at-a-space", "Socket Process ", content_process),
            "Socket Process…"
        );
    }

    #[test]
    fn a_name_shorter_than_the_kernel_keeps_shows_as_it_is() {
        assert_eq!(named("short", "sh", "/usr/bin/bash\x00"), "sh");
        assert_eq!(
            named("fits", "exactly15bytes!", "/usr/bin/exactly15bytes!\x00"),
            "exactly15bytes!"
        );
    }
}
