use super::Rig;
use super::at_zone;
use crate::app::Effect;
use crate::input::Key;
use crate::wifi::JoinResult;
use crate::wifi::Network;
use crate::wifi::WifiCommand;
use crate::wifi::WifiNews;

fn at_wifi() -> Rig {
    let mut rig = at_zone();
    rig.flow.find_radio();
    rig.press(&Key::Escape);
    assert!(rig.text().contains("Connect to Wi-Fi"));
    rig
}

fn open(ssid: &str, bars: usize) -> Network {
    Network {
        ssid: ssid.to_owned(),
        secure: false,
        bars,
        connected: false,
    }
}

fn secured(ssid: &str, bars: usize) -> Network {
    Network {
        secure: true,
        ..open(ssid, bars)
    }
}

fn five_strong() -> Vec<Network> {
    ["Attic", "Bakery", "Cafe", "Depot", "Embassy"]
        .map(|ssid| open(ssid, 4))
        .to_vec()
}

fn joined(rig: &mut Rig) -> Option<String> {
    rig.flow
        .take_effects()
        .into_iter()
        .find_map(|effect| match effect {
            Effect::Wifi(WifiCommand::Join { ssid, .. }) => Some(ssid),
            _ => None,
        })
}

#[test]
fn no_answer_before_the_first_list_reads_as_no_wifi() {
    let mut rig = at_wifi();
    assert!(rig.text().contains("Looking for networks"));
    rig.flow.hear_wifi(WifiNews::NoAnswer);
    assert!(rig.text().contains("No Wi-Fi found."));
}

#[test]
fn the_list_outlives_a_look_without_an_answer() {
    let mut rig = at_wifi();
    rig.flow.hear_wifi(WifiNews::Listed(vec![open("Cafe", 3)]));
    rig.flow.hear_wifi(WifiNews::NoAnswer);
    assert!(rig.text().contains("Cafe"));
}

#[test]
fn space_joins_the_network_moved_to_after_the_list_is_sorted_again() {
    let mut rig = at_wifi();
    rig.flow
        .hear_wifi(WifiNews::Listed(vec![open("Cafe", 4), open("Library", 3)]));
    rig.press(&Key::Down);
    rig.flow
        .hear_wifi(WifiNews::Listed(vec![open("Library", 4), open("Cafe", 2)]));
    rig.press(&Key::Char(' '));
    assert_eq!(joined(&mut rig).as_deref(), Some("Library"));
}

#[test]
fn a_highlight_that_moved_by_itself_joins_only_on_the_second_space() {
    let mut rig = at_wifi();
    rig.flow
        .hear_wifi(WifiNews::Listed(vec![open("Library", 3)]));
    rig.flow
        .hear_wifi(WifiNews::Listed(vec![open("Bakery", 2), open("Cafe", 3)]));
    assert!(rig.text().contains("> ( ) Cafe"));
    rig.press(&Key::Char(' '));
    assert_eq!(joined(&mut rig), None);
    rig.press(&Key::Char(' '));
    assert_eq!(joined(&mut rig).as_deref(), Some("Cafe"));
}

#[test]
fn a_highlight_that_moved_while_another_page_was_shown_joins_on_the_first_space() {
    let mut rig = at_wifi();
    rig.flow
        .hear_wifi(WifiNews::Listed(vec![open("Library", 3)]));
    rig.press(&Key::Enter);
    rig.accept();
    assert!(!rig.text().contains("Connect to Wi-Fi"));
    rig.flow.hear_wifi(WifiNews::Listed(vec![open("Cafe", 3)]));
    rig.press(&Key::Escape);
    assert!(rig.text().contains("> ( ) Cafe"));
    rig.press(&Key::Char(' '));
    assert_eq!(joined(&mut rig).as_deref(), Some("Cafe"));
}

#[test]
fn the_highlight_leaves_a_network_that_is_gone_once_its_password_field_closes() {
    let mut rig = at_wifi();
    rig.flow
        .hear_wifi(WifiNews::Listed(vec![secured("Home", 3)]));
    rig.press(&Key::Char(' '));
    rig.flow.hear_wifi(WifiNews::Listed(vec![open("Cafe", 3)]));
    assert!(rig.text().contains("Password for Home"));
    rig.press(&Key::Escape);
    assert!(rig.text().contains("> ( ) Cafe"));
    rig.press(&Key::Char(' '));
    assert_eq!(joined(&mut rig), None);
}

#[test]
fn a_network_kept_after_it_is_gone_is_drawn_as_last_listed() {
    let mut rig = at_wifi();
    let connected = Network {
        connected: true,
        ..secured("Home", 3)
    };
    rig.flow.hear_wifi(WifiNews::Listed(vec![connected]));
    assert!(rig.text().contains("(*) Home"));
    rig.flow
        .hear_wifi(WifiNews::Listed(vec![secured("Home", 3)]));
    rig.press(&Key::Char(' '));
    rig.flow.hear_wifi(WifiNews::Listed(vec![open("Cafe", 3)]));
    assert!(rig.text().contains("( ) Home"));
}

#[test]
fn the_password_field_stays_while_its_network_weakens_and_goes() {
    let mut rig = at_wifi();
    rig.flow
        .hear_wifi(WifiNews::Listed(vec![secured("Home", 3)]));
    rig.press(&Key::Char(' '));
    rig.type_text("secret");
    let mut listed = five_strong();
    listed.push(secured("Home", 1));
    rig.flow.hear_wifi(WifiNews::Listed(listed));
    assert!(rig.text().contains("Password for Home"));
    rig.press(&Key::Enter);
    assert_eq!(joined(&mut rig).as_deref(), Some("Home"));
    rig.flow.hear_wifi(WifiNews::Joined(JoinResult::NotFound));
    rig.flow.hear_wifi(WifiNews::Listed(five_strong()));
    let text = rig.text();
    assert!(text.contains("Password for Home"), "{text}");
    assert!(text.contains("That network is out of range now."), "{text}");
}
