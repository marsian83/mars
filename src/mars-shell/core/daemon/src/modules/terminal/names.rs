use std::fs;

use serde_json::Value;

use crate::util::system_root;

const HOSTNAME_FILE: &str = "proc/sys/kernel/hostname";
const RECORDED_USER: &str = "alice";
const RECORDED_HOST: &str = "laptop";
const NAME_CELLS: usize = 16;
const CUT_MARK: char = '\u{2026}';

pub(super) struct Names {
    user: String,
    host: String,
}

impl Names {
    pub(super) fn of_this_machine() -> Names {
        let user = std::env::var("USER").unwrap_or_default();
        let host = fs::read_to_string(system_root().join(HOSTNAME_FILE)).unwrap_or_default();
        let short_host = host.trim().split('.').next().unwrap_or_default();
        Names::from_raw(&user, short_host)
    }

    pub(super) fn from_raw(user: &str, host: &str) -> Names {
        Names {
            user: fitted(user, RECORDED_USER),
            host: fitted(host, RECORDED_HOST),
        }
    }

    pub(super) fn swapped_into(&self, mut whole: Value) -> Value {
        let lines = whole
            .get_mut("prompts")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
            .filter_map(|prompt| prompt.get_mut("lines").and_then(Value::as_array_mut))
            .flatten()
            .filter_map(Value::as_array_mut);
        for runs in lines {
            self.swap_in_line(runs);
        }
        whole
    }

    fn swap_in_line(&self, runs: &mut [Value]) {
        let last_inked = runs.iter().rposition(|run| !is_blank(run_text(run)));
        let mut growth = 0isize;
        for (index, run) in runs.iter_mut().enumerate() {
            let Some(text) = run.get_mut(0) else {
                continue;
            };
            let recorded = text.as_str().unwrap_or_default().to_owned();
            let cells = cells_of(&recorded);
            let before_right_part = last_inked.is_some_and(|last| index < last);
            if is_blank(&recorded) && growth != 0 && before_right_part {
                let kept = (cells - growth).max(1);
                growth -= cells - kept;
                *text = Value::String(" ".repeat(kept.unsigned_abs()));
                continue;
            }
            let around_the_user: Vec<String> = recorded
                .split(RECORDED_USER)
                .map(|part| part.replace(RECORDED_HOST, &self.host))
                .collect();
            let swapped = around_the_user.join(&self.user);
            growth += cells_of(&swapped) - cells;
            *text = Value::String(swapped);
        }
    }
}

fn fitted(name: &str, recorded: &str) -> String {
    if name.is_empty() {
        return recorded.to_owned();
    }
    if name.chars().count() <= NAME_CELLS {
        return name.to_owned();
    }
    name.chars()
        .take(NAME_CELLS - 1)
        .chain(std::iter::once(CUT_MARK))
        .collect()
}

fn cells_of(text: &str) -> isize {
    isize::try_from(text.chars().count()).unwrap_or(isize::MAX)
}

fn run_text(run: &Value) -> &str {
    run.get(0).and_then(Value::as_str).unwrap_or_default()
}

fn is_blank(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|cell| cell == ' ')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn texts(runs: &[Value]) -> Vec<&str> {
        runs.iter().map(run_text).collect()
    }

    #[test]
    fn the_recorded_names_become_this_machines() {
        let names = Names::from_raw("bob", "desk");
        let whole = names.swapped_into(json!({
            "prompts": [{"id": "ys", "lines": [[["alice", 1], ["@"], ["laptop", 2], [" ~/please-work"]]]}],
        }));
        assert_eq!(
            texts(whole["prompts"][0]["lines"][0].as_array().unwrap()),
            ["bob", "@", "desk", " ~/please-work"]
        );
    }

    #[test]
    fn a_name_holding_the_other_recorded_name_stays_whole() {
        let mut runs = vec![json!(["alice@laptop"])];
        Names::from_raw("laptopuser", "desk").swap_in_line(&mut runs);
        assert_eq!(texts(&runs), ["laptopuser@desk"]);
        let mut runs = vec![json!(["alice@laptop"])];
        Names::from_raw("bob", "alice-pc").swap_in_line(&mut runs);
        assert_eq!(texts(&runs), ["bob@alice-pc"]);
    }

    #[test]
    fn the_gap_before_a_right_hand_part_keeps_it_in_place() {
        let names = Names::from_raw("bartholomew", "laptop");
        let mut longer = vec![json!(["alice"]), json!(["          "]), json!(["12:00"])];
        names.swap_in_line(&mut longer);
        assert_eq!(texts(&longer), ["bartholomew", "    ", "12:00"]);
        let mut trailing = vec![json!(["alice"]), json!(["   "])];
        names.swap_in_line(&mut trailing);
        assert_eq!(texts(&trailing), ["bartholomew", "   "]);
    }

    #[test]
    fn a_long_name_is_cut_and_a_missing_one_keeps_the_recorded() {
        let names = Names::from_raw("a-very-long-user-name", "");
        assert_eq!(names.user, "a-very-long-use\u{2026}");
        assert_eq!(names.host, "laptop");
    }
}
