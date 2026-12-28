use super::desk::DeskWindow;
use super::minimized::Minimized;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Activation {
    Launch,
    Focus(String),
    Minimize(String),
}

#[must_use]
pub(super) fn activation(windows: &[DeskWindow], minimized: &Minimized) -> Activation {
    let visible: Vec<&DeskWindow> = windows
        .iter()
        .filter(|window| !window.minimized && minimized.recency(&window.address).is_none())
        .collect();
    if let [only] = visible.as_slice()
        && only.focused
    {
        return Activation::Minimize(only.address.clone());
    }
    let chosen = if visible.is_empty() {
        windows
            .iter()
            .max_by_key(|window| minimized.recency(&window.address))
    } else {
        match visible.iter().position(|window| window.focused) {
            Some(focused) => visible.get((focused + 1) % visible.len()).copied(),
            None => visible
                .iter()
                .min_by_key(|window| window.focus_order)
                .copied(),
        }
    };
    chosen.map_or(Activation::Launch, |window| {
        Activation::Focus(window.address.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(address: &str, minimized: bool, focus_order: i64) -> DeskWindow {
        DeskWindow {
            address: address.into(),
            title: String::new(),
            minimized,
            focused: !minimized && focus_order == 0,
            waiting: false,
            stable_id: String::new(),
            w: 800.0,
            h: 600.0,
            class: "zen".into(),
            focus_order,
        }
    }

    fn focus(address: &str) -> Activation {
        Activation::Focus(address.into())
    }

    #[test]
    fn an_app_with_no_window_here_is_launched() {
        assert_eq!(activation(&[], &Minimized::default()), Activation::Launch);
    }

    #[test]
    fn all_minimized_brings_back_the_one_minimized_last() {
        let windows = [
            window("0xa", true, 1),
            window("0xb", true, 2),
            window("0xc", true, 3),
        ];
        let minimized = Minimized::listed("0xb\n0xc\n0xa");
        assert_eq!(activation(&windows, &minimized), focus("0xa"));
    }

    #[test]
    fn the_focused_app_cycles_to_its_next_visible_window_and_wraps() {
        let windows = [
            window("0xa", false, 0),
            window("0xb", true, 1),
            window("0xc", false, 2),
        ];
        let minimized = Minimized::listed("0xb");
        assert_eq!(activation(&windows, &minimized), focus("0xc"));
        let windows = [
            window("0xa", false, 2),
            window("0xb", true, 1),
            window("0xc", false, 0),
        ];
        assert_eq!(activation(&windows, &minimized), focus("0xa"));
    }

    #[test]
    fn the_focused_apps_only_visible_window_minimizes() {
        let alone = [window("0xa", false, 0)];
        assert_eq!(
            activation(&alone, &Minimized::default()),
            Activation::Minimize("0xa".into())
        );
        let beside_a_minimized_one = [window("0xa", false, 0), window("0xb", true, 1)];
        assert_eq!(
            activation(&beside_a_minimized_one, &Minimized::listed("0xb")),
            Activation::Minimize("0xa".into())
        );
        let not_focused = [window("0xa", false, 3)];
        assert_eq!(
            activation(&not_focused, &Minimized::default()),
            focus("0xa")
        );
    }

    #[test]
    fn a_click_while_the_window_still_shrinks_brings_it_back() {
        let still_shown = [window("0xa", false, 0)];
        let just_minimized = Minimized::listed("0xa");
        assert_eq!(activation(&still_shown, &just_minimized), focus("0xa"));
    }

    #[test]
    fn another_app_in_front_brings_this_apps_last_used_visible_window() {
        let windows = [
            window("0xa", false, 4),
            window("0xb", true, 1),
            window("0xc", false, 2),
        ];
        assert_eq!(
            activation(&windows, &Minimized::listed("0xb")),
            focus("0xc")
        );
    }
}
