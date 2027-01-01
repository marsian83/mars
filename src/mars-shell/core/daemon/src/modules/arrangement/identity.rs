use std::collections::BTreeMap;
use std::fmt;

use super::layout::Layout;
use super::output::Output;

const BUILT_IN_NAME: &str = "Built-in display";
const BUILT_IN_LABEL: &str = "Built-in";
const MM_PER_INCH: f64 = 25.4;
const BELIEVABLE_DIAGONAL_MM: f64 = 2500.0;
const SHAPES_GIVEN_AS_SIZES_MM: [(u32, u32); 2] = [(1600, 900), (1600, 1000)];
const DETAIL_SEPARATOR: &str = " · ";
const SET_SEPARATOR: &str = " + ";
const COMPANY_WORDS: [&str; 6] = ["inc", "inc.", "corp", "corp.", "co.", "ltd"];
const PORT_NAMES: [(&str, &str); 4] = [
    ("DP-", "DisplayPort"),
    ("HDMI-", "HDMI"),
    ("DVI-", "DVI"),
    ("VGA-", "VGA"),
];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct ScreenId(pub String);

impl fmt::Display for ScreenId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SetKey(pub String);

#[derive(Clone, Debug, Default)]
pub(super) struct Connected {
    pub screens: Vec<(ScreenId, Output)>,
}

fn reported_id(output: &Output) -> Option<String> {
    let words: Vec<&str> = [&output.make, &output.model, &output.serial]
        .into_iter()
        .map(|word| word.trim())
        .filter(|word| !word.is_empty())
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

impl Connected {
    #[must_use]
    pub(super) fn of(mut outputs: Vec<Output>, known: &Layout) -> Connected {
        outputs.sort_by(|a, b| b.internal().cmp(&a.internal()).then(a.name.cmp(&b.name)));
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for output in &outputs {
            if let Some(id) = reported_id(output) {
                *seen.entry(id).or_default() += 1;
            }
        }
        let screens = outputs
            .into_iter()
            .map(|output| {
                let id = match reported_id(&output) {
                    Some(id) if seen.get(&id) == Some(&1) => ScreenId(id),
                    Some(id) => ScreenId(format!("{id} on {}", output.name)),
                    None if output.disabled => known
                        .screens
                        .iter()
                        .find(|(_, screen)| screen.connector == output.name)
                        .map_or_else(|| ScreenId(output.name.clone()), |(id, _)| id.clone()),
                    None => ScreenId(output.name.clone()),
                };
                (id, output)
            })
            .collect();
        Connected { screens }
    }

    #[must_use]
    pub(super) fn ports(&self) -> Vec<(&ScreenId, &str)> {
        self.screens
            .iter()
            .map(|(id, output)| (id, output.name.as_str()))
            .collect()
    }

    #[must_use]
    pub(super) fn unplugged_since(&self, earlier: &Connected) -> bool {
        earlier
            .screens
            .iter()
            .filter(|(_, output)| !output.internal())
            .any(|(_, gone)| !self.screens.iter().any(|(_, now)| now.name == gone.name))
    }

    #[must_use]
    pub(super) fn set_key(&self) -> SetKey {
        let mut ids: Vec<&str> = self.screens.iter().map(|(id, _)| id.0.as_str()).collect();
        ids.sort_unstable();
        SetKey(ids.join(SET_SEPARATOR))
    }

    #[must_use]
    pub(super) fn output(&self, id: &ScreenId) -> Option<&Output> {
        self.screens
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, output)| output)
    }

    #[must_use]
    pub(super) fn is_empty(&self) -> bool {
        self.screens.is_empty()
    }
}

fn company(make: &str) -> String {
    let words: Vec<&str> = make
        .split_whitespace()
        .filter(|word| !COMPANY_WORDS.contains(&word.to_lowercase().as_str()))
        .collect();
    words.first().copied().unwrap_or_default().to_string()
}

fn model_is_a_code(model: &str) -> bool {
    model.is_empty()
        || model
            .strip_prefix("0x")
            .is_some_and(|digits| digits.chars().all(|digit| digit.is_ascii_hexdigit()))
}

#[must_use]
pub(super) fn name_of(output: &Output) -> String {
    if output.internal() {
        return BUILT_IN_NAME.into();
    }
    label_of(output)
}

#[must_use]
pub(super) fn label_of(output: &Output) -> String {
    if output.internal() {
        return BUILT_IN_LABEL.into();
    }
    let company = company(&output.make);
    let model = output.model.trim();
    if model_is_a_code(model) {
        return match (company.is_empty(), port_of(&output.name)) {
            (false, _) => format!("{company} display"),
            (true, Some(port)) => format!("{port} display"),
            (true, None) => output.name.clone(),
        };
    }
    let named_by_company =
        company.is_empty() || model.to_lowercase().starts_with(&company.to_lowercase());
    if named_by_company {
        model.to_string()
    } else {
        format!("{company} {model}")
    }
}

fn port_of(connector: &str) -> Option<&'static str> {
    PORT_NAMES
        .iter()
        .find(|(start, _)| connector.starts_with(start))
        .map(|(_, port)| *port)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a rounded diagonal under 2.5 m in inches"
)]
fn inches(output: &Output) -> Option<u32> {
    believable_diagonal_mm(output).map(|diagonal_mm| (diagonal_mm / MM_PER_INCH).round() as u32)
}

#[must_use]
pub(super) fn believable_diagonal_mm(output: &Output) -> Option<f64> {
    let diagonal_mm = f64::from(output.physical_width).hypot(f64::from(output.physical_height));
    let believable = output.physical_width > 0
        && output.physical_height > 0
        && diagonal_mm < BELIEVABLE_DIAGONAL_MM
        && !SHAPES_GIVEN_AS_SIZES_MM.contains(&(output.physical_width, output.physical_height));
    believable.then_some(diagonal_mm)
}

#[must_use]
pub(super) fn detail_of(output: &Output) -> String {
    let size = inches(output).map(|inches| format!("{inches}-inch"));
    let port = (!output.internal())
        .then(|| port_of(&output.name))
        .flatten()
        .map(String::from);
    [size, port]
        .into_iter()
        .flatten()
        .collect::<Vec<String>>()
        .join(DETAIL_SEPARATOR)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;

    use super::*;

    fn output(fields: &serde_json::Value) -> Output {
        Output::deserialize(fields).unwrap()
    }

    fn panel() -> Output {
        output(
            &json!({"name": "eDP-1", "make": "Samsung Display Corp.", "model": "0x4189",
                       "serial": "", "physicalWidth": 300, "physicalHeight": 190}),
        )
    }

    fn dell(connector: &str, serial: &str) -> Output {
        output(
            &json!({"name": connector, "make": "Dell Inc.", "model": "DELL U2723QE",
                       "serial": serial, "physicalWidth": 597, "physicalHeight": 336}),
        )
    }

    #[test]
    fn an_id_is_the_make_model_and_serial_whatever_the_port() {
        let at_one = Connected::of(vec![dell("DP-1", "7XQ"), panel()], &Layout::default());
        let at_two = Connected::of(vec![dell("HDMI-A-1", "7XQ"), panel()], &Layout::default());
        assert_eq!(
            at_one.screens[0].0,
            ScreenId("Samsung Display Corp. 0x4189".into())
        );
        assert_eq!(
            at_one.screens[1].0,
            ScreenId("Dell Inc. DELL U2723QE 7XQ".into())
        );
        assert_eq!(at_one.set_key(), at_two.set_key());
    }

    #[test]
    fn two_screens_reporting_the_same_id_are_told_apart_by_their_port() {
        let connected = Connected::of(vec![dell("DP-2", ""), dell("DP-1", "")], &Layout::default());
        assert_eq!(connected.screens[0].0.0, "Dell Inc. DELL U2723QE on DP-1");
        assert_eq!(connected.screens[1].0.0, "Dell Inc. DELL U2723QE on DP-2");
    }

    #[test]
    fn a_screen_that_reports_nothing_is_its_connector() {
        let connected = Connected::of(
            vec![output(&json!({"name": "HDMI-A-1"}))],
            &Layout::default(),
        );
        assert_eq!(connected.screens[0].0.0, "HDMI-A-1");
        assert_eq!(label_of(&connected.screens[0].1), "HDMI display");
        assert_eq!(detail_of(&connected.screens[0].1), "HDMI");
    }

    #[test]
    fn names_are_what_a_person_would_say() {
        assert_eq!(name_of(&panel()), "Built-in display");
        assert_eq!(label_of(&panel()), "Built-in");
        assert_eq!(detail_of(&panel()), "14-inch");
        assert_eq!(name_of(&dell("DP-1", "")), "DELL U2723QE");
        assert_eq!(detail_of(&dell("DP-1", "")), "27-inch · DisplayPort");
        let odyssey = output(
            &json!({"name": "HDMI-A-1", "make": "Samsung Electric Company",
                                     "model": "Odyssey G7", "physicalWidth": 1600,
                                     "physicalHeight": 900}),
        );
        assert_eq!(name_of(&odyssey), "Samsung Odyssey G7");
        assert_eq!(detail_of(&odyssey), "HDMI");
    }

    #[test]
    fn a_size_that_only_gives_the_shape_is_not_shown_but_a_large_tv_keeps_its_own() {
        let sized = |width: u32, height: u32| {
            detail_of(&output(
                &json!({"name": "HDMI-A-1", "physicalWidth": width, "physicalHeight": height}),
            ))
        };
        assert_eq!(sized(1600, 900), "HDMI");
        assert_eq!(sized(1600, 1000), "HDMI");
        assert_eq!(sized(1650, 930), "75-inch · HDMI");
        assert_eq!(sized(1872, 1053), "85-inch · HDMI");
    }
}
