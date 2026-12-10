use std::sync::Mutex;
use std::time::Duration;

use tokio::time;

use crate::util::user_manager::UserManager;

const SHELL_UNIT: &str = "mars-ui.service";
const ANSWER_WITHIN: Duration = Duration::from_secs(1);

static LAST_KNOWN: Mutex<Option<u32>> = Mutex::new(None);

pub(crate) async fn shell_pid() -> Option<u32> {
    let asked = async {
        let manager = UserManager::shared().await.ok()?;
        manager.main_pid(SHELL_UNIT).await.ok()
    };
    let answered = time::timeout(ANSWER_WITHIN, asked).await.ok().flatten();
    let mut last_known = LAST_KNOWN.lock().expect("no holder panics");
    if let Some(pid) = answered {
        *last_known = (pid != 0).then_some(pid);
    }
    *last_known
}
