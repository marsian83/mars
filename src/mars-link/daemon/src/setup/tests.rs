use mars_link_core::Node;
use mars_link_core::NodeConfig;
use tokio::task;

use super::*;
use crate::preferences::Preferences;

const USER: &str = "alice";

async fn setup_in(state_dir: &Path) -> Setup {
    let (_node, handle, _notices) = Node::start(NodeConfig {
        state_dir: state_dir.to_owned(),
        name: "laptop".to_owned(),
        direct_group: None,
        longest_between_rounds: Duration::from_secs(30),
    })
    .unwrap();
    let (reach, _woken) = Reach::new(None, USER, Preferences::load(state_dir));
    let (_name, laptop) = watch::channel("laptop".to_owned());
    Setup::new(SetupParts {
        node: handle,
        reach,
        systemd: None,
        user: USER,
        laptop,
        state_dir,
    })
    .await
}

#[tokio::test]
async fn a_stopped_setup_is_torn_down_before_the_next_start_and_not_again_after_it() {
    let dir = env::temp_dir().join(format!("mars-link-setup-turns-{}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    let setup = setup_in(&dir).await;
    let setup_file = dir.join(SETUP_FILE);
    fs::write(&setup_file, "the first").unwrap();
    *setup.run() = Some(Run {
        known_devices: HashSet::new(),
        opened_pairing: true,
        tasks: Vec::new(),
    });
    setup.pairing_opened("the first's code".to_owned());

    setup.stop();
    assert!(setup_file.exists(), "stop answers at once");
    assert!(setup.start().await.is_err(), "there is no Wi-Fi here");
    assert!(!setup_file.exists());
    assert_eq!(*setup.shared.pairing_code.borrow(), None);

    fs::write(&setup_file, "the second").unwrap();
    task::yield_now().await;
    drop(setup.shared.starting_or_ending.lock().await);
    assert!(setup_file.exists());
    fs::remove_dir_all(&dir).ok();
}
