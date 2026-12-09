use std::io::{self, Read};

const PROGRESS_CHUNK: usize = 4096;

pub(super) fn followed_percents(
    mut stdout: impl Read,
    noted: &mut dyn FnMut(f64),
) -> io::Result<()> {
    let mut percents = Percents::default();
    let mut chunk = [0_u8; PROGRESS_CHUNK];
    loop {
        let read = stdout.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        if let Some(percent) = percents.last_in(&chunk[..read]) {
            noted(f64::from(percent) / 100.0);
        }
    }
}

#[derive(Default)]
pub(super) struct Percents {
    unfinished: Vec<u8>,
}

impl Percents {
    pub(super) fn last_in(&mut self, chunk: &[u8]) -> Option<u8> {
        self.unfinished.extend_from_slice(chunk);
        let finished = self
            .unfinished
            .iter()
            .rposition(|byte| ends_an_update(*byte))
            .map_or(0, |at| at + 1);
        let updates: Vec<u8> = self.unfinished.drain(..finished).collect();
        updates
            .split(|byte| ends_an_update(*byte))
            .filter_map(percent_of)
            .next_back()
    }
}

fn ends_an_update(byte: u8) -> bool {
    matches!(byte, b'\x08' | b'\r' | b'\n')
}

fn percent_of(update: &[u8]) -> Option<u8> {
    let first = update
        .split(u8::is_ascii_whitespace)
        .find(|word| !word.is_empty())?;
    let digits = std::str::from_utf8(first.strip_suffix(b"%")?).ok()?;
    digits.parse().ok().filter(|percent| *percent <= 100)
}
