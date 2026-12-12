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

    pub(crate) fn read_so_far(&self) -> usize {
        self.read_upto
    }

    pub(crate) fn read_again_from(&mut self, read_so_far: usize) {
        self.read_upto = self.read_upto.min(read_so_far);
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

    pub(crate) fn wait_for_line<T>(
        &mut self,
        mut judge: impl FnMut(&str) -> Option<T>,
        limit: Duration,
    ) -> anyhow::Result<Option<T>> {
        let deadline = Instant::now() + limit;
        loop {
            let log = self.contents()?;
            let unread = log.get(self.read_upto..).unwrap_or_default();
            let mut consumed = 0;
            for line in unread.split_inclusive(|byte| *byte == b'\n') {
                if !line.ends_with(b"\n") {
                    break;
                }
                consumed += line.len();
                let text = String::from_utf8_lossy(line);
                if let Some(verdict) = judge(text.trim_end_matches(['\r', '\n'])) {
                    self.read_upto += consumed;
                    return Ok(Some(verdict));
                }
            }
            self.read_upto += consumed;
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

    fn pick(word: &'static str) -> impl FnMut(&str) -> Option<&'static str> {
        move |line| (line == word).then_some(word)
    }

    #[test]
    fn lines_are_judged_only_once_whole() {
        let dir = std::env::temp_dir().join(format!("mars-vmtest-lines-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("serial.log");
        fs::write(&path, "one\r\ntwo\r\nthr").unwrap();
        let mut log = SerialLog::new(path.clone());
        assert_eq!(
            log.wait_for_line(pick("two"), Duration::ZERO).unwrap(),
            Some("two")
        );
        assert_eq!(
            log.wait_for_line(pick("thr"), Duration::ZERO).unwrap(),
            None
        );
        fs::write(&path, "one\r\ntwo\r\nthree\r\n").unwrap();
        assert_eq!(
            log.wait_for_line(pick("one"), Duration::ZERO).unwrap(),
            None
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_was_passed_over_can_be_read_again() {
        let dir = std::env::temp_dir().join(format!("mars-vmtest-again-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("serial.log");
        fs::write(&path, "start\r\nready page\r\nfinalize done\r\n").unwrap();
        let mut log = SerialLog::new(path);
        assert_eq!(log.wait_for(&["start"], Duration::ZERO).unwrap(), Some(0));
        let before = log.read_so_far();
        assert_eq!(
            log.wait_for_line(pick("finalize done"), Duration::ZERO)
                .unwrap(),
            Some("finalize done")
        );
        assert_eq!(log.wait_for(&["ready page"], Duration::ZERO).unwrap(), None);
        log.read_again_from(before);
        assert_eq!(
            log.wait_for(&["ready page"], Duration::ZERO).unwrap(),
            Some(0)
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
