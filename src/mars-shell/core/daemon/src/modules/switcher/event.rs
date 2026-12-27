const EVENT: &str = "custom>>mars-switch ";
const RELOADED: &str = "configreloaded>>";
const SHOW: &str = "show";
const AT: &str = "at";
const END: &str = "end";
const PICKED: &str = "picked";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SwitcherEvent {
    Show { at: usize, addresses: Vec<String> },
    At(usize),
    End(Ending),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ending {
    Picked,
    Cancelled,
}

pub(super) const NOTHING_OPEN: SwitcherEvent = SwitcherEvent::End(Ending::Cancelled);

#[must_use]
pub(super) fn event_of(line: &str) -> Option<SwitcherEvent> {
    if line.starts_with(RELOADED) {
        return Some(NOTHING_OPEN);
    }
    let mut words = line.strip_prefix(EVENT)?.split_whitespace();
    match words.next()? {
        SHOW => Some(SwitcherEvent::Show {
            at: words.next()?.parse().ok()?,
            addresses: words.map(String::from).collect(),
        }),
        AT => Some(SwitcherEvent::At(words.next()?.parse().ok()?)),
        END => Some(SwitcherEvent::End(if words.next()? == PICKED {
            Ending::Picked
        } else {
            Ending::Cancelled
        })),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_luas_lines_read_as_what_it_did() {
        assert_eq!(
            event_of("custom>>mars-switch show 1 0xa 0xb"),
            Some(SwitcherEvent::Show {
                at: 1,
                addresses: vec!["0xa".into(), "0xb".into()]
            })
        );
        assert_eq!(
            event_of("custom>>mars-switch at 2"),
            Some(SwitcherEvent::At(2))
        );
        assert_eq!(
            event_of("custom>>mars-switch end picked"),
            Some(SwitcherEvent::End(Ending::Picked))
        );
        assert_eq!(
            event_of("custom>>mars-switch end cancelled"),
            Some(NOTHING_OPEN)
        );
    }

    #[test]
    fn a_reload_closes_it_and_every_other_line_is_not_its() {
        assert_eq!(event_of("configreloaded>>"), Some(NOTHING_OPEN));
        for other in [
            "custom>>mars-key number-pad kbd",
            "custom>>mars-switch",
            "custom>>mars-switch at two",
            "activewindowv2>>55d0",
        ] {
            assert_eq!(event_of(other), None, "{other}");
        }
    }
}
