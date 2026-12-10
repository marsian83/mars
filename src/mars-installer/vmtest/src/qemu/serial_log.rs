use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;
use std::time::Instant;

const POLL: Duration = Duration::from_millis(250);
pub(crate) const FACT_PREFIX: &str = "mars-vmtest fact ";

pub(crate) struct SerialLog {
    path: PathBuf,
    read_upto: usize,
}

impl SerialLog {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path, read_upto: 0 }
    }

    pub(crate) fn wait_for(
        &mut self,
        markers: &[&str],
        limit: Duration,
    ) -> anyhow::Result<Option<usize>> {
        let deadline = Instant::now() + limit;
        loop {
            let log = self.contents()?;
            let unread = log.get(self.read_upto..).unwrap_or_default();
            let first = markers
                .iter()
                .enumerate()
                .filter_map(|(index, marker)| {
                    find(unread, marker.as_bytes()).map(|at| (at, index, marker.len()))
                })
                .min();
            if let Some((at, index, length)) = first {
                self.read_upto += at + length;
                return Ok(Some(index));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            thread::sleep(POLL);
        }
    }

    pub(crate) fn facts(&self) -> anyhow::Result<BTreeMap<String, String>> {
        let log = self.contents()?;
        let text = String::from_utf8_lossy(&log);
        let facts = text
            .lines()
            .filter_map(|line| line.trim_end_matches('\r').split_once(FACT_PREFIX))
            .filter_map(|(_, fact)| fact.split_once('='))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        Ok(facts)
    }

    pub(crate) fn tail(&self, lines: usize) -> String {
        let Ok(log) = self.contents() else {
            return String::new();
        };
        let text = String::from_utf8_lossy(&log);
        let kept: Vec<&str> = text.lines().rev().take(lines).collect();
        kept.into_iter().rev().collect::<Vec<_>>().join("\n")
    }

    fn contents(&self) -> anyhow::Result<Vec<u8>> {
        match fs::read(&self.path) {
            Ok(log) => Ok(log),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error.into()),
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_are_found_once_each_and_facts_read_from_any_line() {
        let dir = std::env::temp_dir().join(format!("mars-vmtest-serial-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("serial.log");
        fs::write(
            &path,
            "boot\r\nmars-vmtest: passphrase prompt\r\n\x1b[0mmars-vmtest fact keyslots=0,1\r\n",
        )
        .unwrap();
        let mut log = SerialLog::new(path);
        let prompt = "mars-vmtest: passphrase prompt";
        assert_eq!(log.wait_for(&[prompt], Duration::ZERO).unwrap(), Some(0));
        assert_eq!(log.wait_for(&[prompt], Duration::ZERO).unwrap(), None);
        assert_eq!(log.facts().unwrap()["keyslots"], "0,1");
        fs::remove_dir_all(dir).unwrap();
    }
}
