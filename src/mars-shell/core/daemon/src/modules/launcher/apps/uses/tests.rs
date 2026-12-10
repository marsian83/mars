use std::env;
use std::process;
use std::sync::Barrier;
use std::thread;

use super::*;

const AT_ONCE: usize = 8;

#[test]
fn uses_recorded_at_once_all_count() {
    let dir = env::temp_dir().join(format!("mars-core-launcher-{}-uses", process::id()));
    let file = uses_file(&dir);
    let start = Barrier::new(AT_ONCE);
    thread::scope(|scope| {
        for _ in 0..AT_ONCE {
            scope.spawn(|| {
                start.wait();
                record_use(&file, "firefox.desktop", 1.0).unwrap();
            });
        }
    });
    let stamps = read_stamps(&file).unwrap();
    fs::remove_dir_all(&dir).ok();
    assert_eq!(
        stamps,
        [("firefox.desktop".to_string(), vec![1.0; AT_ONCE])]
    );
}
