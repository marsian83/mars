use std::time::Duration;

use super::pending_launch::PendingLaunch;
use crate::modules::hypr::socket;

const EVAL_TIMEOUT: Duration = Duration::from_millis(300);
const SHOW_CARD_AFTER: Duration = Duration::from_millis(150);
const EVAL_OK: &str = "ok";
const PLUGIN: &str = "p";
const LUA_NIL: &str = "nil";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Effect {
    Caption { token: String, text: String },
    Release { token: String },
}

impl Effect {
    fn code(&self) -> String {
        match self {
            Effect::Caption { token, text } => format!(
                "local {PLUGIN} = hl.plugin.mars_hyprskeleton; {PLUGIN}.set_caption({}, {})",
                lua_string(token),
                lua_string(text)
            ),
            Effect::Release { token } => format!(
                "local {PLUGIN} = hl.plugin.mars_hyprskeleton; {PLUGIN}.release({})",
                lua_string(token)
            ),
        }
    }
}

pub(super) enum Eval {
    Hyprland,
    #[cfg(test)]
    Recorded(std::sync::Arc<std::sync::Mutex<Vec<String>>>),
}

impl Eval {
    pub(super) async fn reserve(&self, launch: &PendingLaunch) -> bool {
        let Some(why) = self.refusal(&reserve_code(launch)).await else {
            return true;
        };
        log::info!("{}: no launch card ({why})", launch.identity.name);
        false
    }

    pub(super) async fn apply(&self, effects: Vec<Effect>) {
        for effect in effects {
            if let Some(why) = self.refusal(&effect.code()).await {
                log::debug!("{effect:?} not applied: {why}");
            }
        }
    }

    pub(super) async fn bring_back(&self, token: &str) -> bool {
        self.refusal(&bring_back_code(token)).await.is_none()
    }

    async fn refusal(&self, code: &str) -> Option<String> {
        match self {
            Eval::Hyprland => match socket::eval_within(code, EVAL_TIMEOUT).await {
                Ok(answer) if answer == EVAL_OK => None,
                Ok(answer) => Some(answer),
                Err(error) => Some(error.to_string()),
            },
            #[cfg(test)]
            Eval::Recorded(sent) => {
                sent.lock().unwrap().push(code.to_string());
                None
            }
        }
    }
}

fn reserve_code(launch: &PendingLaunch) -> String {
    let token = lua_string(&launch.token);
    let icon = launch
        .identity
        .icon_path
        .as_deref()
        .map_or_else(lua_nil, lua_string);
    let name = lua_string(&launch.identity.name);
    let mars = launch.identity.mars;
    let class = lua_or_nil(&launch.identity.class_hint);
    let scope = launch.unit.as_deref().map_or_else(lua_nil, lua_string);
    let show_after_ms = SHOW_CARD_AFTER.as_millis();
    let from = launch
        .from
        .map_or_else(lua_nil, |icon| lua_string(&icon.to_string()));
    let place = launch.place.as_deref().map_or_else(lua_nil, lua_string);
    let pattern = lua_string(&class_pattern(&launch.identity.classes));
    format!(
        "local {PLUGIN} = hl.plugin and hl.plugin.mars_hyprskeleton; \
         if not {PLUGIN} then error('mars_hyprskeleton is not loaded') end; \
         local ok, why = {PLUGIN}.reserve({token}, nil, {icon}, {name}, {mars}, {class}, \
         {scope}, {show_after_ms}, {from}, {place}); \
         if not ok then error(tostring(why)) end; \
         ok, why = {PLUGIN}.claim_next({token}, {pattern}); \
         if not ok then {PLUGIN}.release({token}); error(tostring(why)) end"
    )
}

fn bring_back_code(token: &str) -> String {
    format!(
        "if not hl.plugin.mars_hyprskeleton.bring_back({}) then error('not minimized') end",
        lua_string(token)
    )
}

fn lua_nil() -> String {
    LUA_NIL.to_string()
}

fn lua_or_nil(text: &str) -> String {
    if text.is_empty() {
        return lua_nil();
    }
    lua_string(text)
}

#[must_use]
pub fn lua_string(text: &str) -> String {
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push('"');
    for character in text.chars() {
        match character {
            '\\' => literal.push_str("\\\\"),
            '"' => literal.push_str("\\\""),
            '\n' => literal.push_str("\\n"),
            '\r' => literal.push_str("\\r"),
            control if control.is_ascii_control() => {
                let code = control as u8;
                literal.push('\\');
                literal
                    .extend([code / 100, code / 10 % 10, code % 10].map(|d| char::from(b'0' + d)));
            }
            other => literal.push(other),
        }
    }
    literal.push('"');
    literal
}

fn class_pattern(classes: &[String]) -> String {
    let alternatives: Vec<String> = classes
        .iter()
        .map(|class| class_alternative(class))
        .collect();
    format!("^(?:{})$", alternatives.join("|"))
}

fn class_alternative(class: &str) -> String {
    class
        .chars()
        .map(|character| match character {
            letter if letter.is_ascii_alphabetic() => format!(
                "[{}{}]",
                letter.to_ascii_lowercase(),
                letter.to_ascii_uppercase()
            ),
            '\\' | '^' | '$' | '.' | '|' | '?' | '*' | '+' | '(' | ')' | '[' | ']' | '{' | '}' => {
                format!("\\{character}")
            }
            other => other.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use tokio::time::Instant;

    use super::super::pending_launch::sample;
    use super::*;
    use crate::util::icon_rect::IconRect;

    #[test]
    fn a_card_grows_from_the_icon_it_was_launched_from_into_the_place_it_was_let_go_over() {
        let (mut started, identity) = sample("t", false, &["zen"]);
        let plain = PendingLaunch::new(started.clone(), identity.clone(), &[], Instant::now());
        assert!(
            reserve_code(&plain).contains("\"app-Hyprland-sample-t.scope\", 150, nil, nil); "),
            "{}",
            reserve_code(&plain)
        );
        started.from = Some(IconRect {
            x: 900,
            y: 1030,
            w: 48,
            h: 48,
        });
        started.place = Some("left 9,9,947,1062 1".into());
        let docked = PendingLaunch::new(started, identity, &[], Instant::now());
        assert!(
            reserve_code(&docked)
                .contains("\"app-Hyprland-sample-t.scope\", 150, \"900,1030,48,48\", \"left 9,9,947,1062 1\"); "),
            "{}",
            reserve_code(&docked)
        );
    }

    #[test]
    fn a_lua_string_escapes_quotes_backslashes_and_control_characters() {
        assert_eq!(lua_string("plain"), "\"plain\"");
        assert_eq!(lua_string("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(lua_string("x\ny\rz"), "\"x\\ny\\rz\"");
        assert_eq!(lua_string("a\0b\u{7}"), "\"a\\000b\\007\"");
        assert_eq!(lua_string("]] ); os.exit() --"), "\"]] ); os.exit() --\"");
        assert_eq!(lua_string("Café"), "\"Café\"");
    }

    #[test]
    fn the_pattern_is_anchored_case_blind_and_escapes_punctuation() {
        let classes = ["zen".to_string(), "a.b+c_d-e".to_string()];
        assert_eq!(
            class_pattern(&classes),
            "^(?:[zZ][eE][nN]|[aA]\\.[bB]\\+[cC]_[dD]-[eE])$"
        );
    }

    #[test]
    fn the_pattern_matches_what_it_says() {
        assert_eq!(class_alternative("(x)"), "\\([xX]\\)");
        assert_eq!(class_alternative("1[2]"), "1\\[2\\]");
    }
}
