use std::io;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use super::package_counters::PackageCounters;

const PUBLISHED_SOCKET: &str = "run/mars/energy.sock";
const PUBLISHED_ANSWER_WITHIN: Duration = Duration::from_millis(2500);

pub struct PackageReading {
    pub counters: PackageCounters,
    pub at: Instant,
}

impl PackageReading {
    #[must_use]
    pub fn watts_since(&self, earlier: &PackageReading) -> Option<f64> {
        let seconds = self.at.checked_duration_since(earlier.at)?.as_secs_f64();
        (seconds > 0.0).then(|| self.counters.joules_since(&earlier.counters) / seconds)
    }
}

#[must_use]
pub fn published_socket(root: &Path) -> PathBuf {
    root.join(PUBLISHED_SOCKET)
}

#[must_use]
pub fn read_once(root: &Path) -> Option<PackageReading> {
    let reading = read_published(&published_socket(root)).ok()?;
    (!reading.counters.is_empty()).then_some(reading)
}

fn read_published(socket: &Path) -> io::Result<PackageReading> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(PUBLISHED_ANSWER_WITHIN))?;
    let mut text = String::new();
    stream.read_to_string(&mut text)?;
    Ok(PackageReading {
        counters: PackageCounters::from_published(&text),
        at: Instant::now(),
    })
}
