use std::io;

use serde_json::{Map, Value};

use super::socket;

pub(crate) const TOPIC: &str = "hypr.plugins";
pub(crate) const PRESS: &str = "mars-press";
pub(crate) const THROW: &str = "mars-fling2snap";
pub(crate) const SHAKE: &str = "mars-shake";
pub(crate) const GLASS: &str = "mars-glass";
pub(crate) const FLOAT: &str = "mars-float";
pub(crate) const GLASS_DRAWING: &str = "drawing";
pub(super) const STATUS_CHANGED: &str = "marsstatus";
const LINE_START: &str = "plugin ";
const READ: &str = "local lines = {} \
    for _, plugin in pairs(hl.get_loaded_plugins()) do \
    local space = hl.plugin and hl.plugin[(plugin.name:gsub('-', '_'))] \
    local words = { 'plugin', plugin.name } \
    local said, status = pcall(function() return space.status() end) \
    if said and type(status) == 'table' then \
    for key, on in pairs(status) do words[#words + 1] = key .. '=' .. tostring(on) end \
    end \
    lines[#lines + 1] = table.concat(words, ' ') \
    end \
    return table.concat(lines, '\\n')";

pub(crate) fn loaded(plugins: &Value, name: &str) -> bool {
    plugins.get(name).is_some()
}

pub(crate) fn says(plugins: &Value, name: &str, field: &str) -> bool {
    plugins
        .get(name)
        .and_then(|status| status.get(field))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub(super) async fn read() -> io::Result<Value> {
    let answer = socket::lua_returned(READ).await?;
    parsed(&answer).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the plugins' status: {answer}"),
        )
    })
}

fn parsed(answer: &str) -> Option<Value> {
    let plugins: Map<String, Value> = answer.lines().filter_map(plugin).collect();
    (answer.is_empty() || !plugins.is_empty()).then_some(Value::Object(plugins))
}

fn plugin(line: &str) -> Option<(String, Value)> {
    let mut words = line.strip_prefix(LINE_START)?.split_whitespace();
    let name = words.next()?;
    let status: Map<String, Value> = words
        .filter_map(|word| word.split_once('='))
        .map(|(key, value)| (key.to_string(), field(value)))
        .collect();
    Some((name.to_string(), Value::Object(status)))
}

fn field(value: &str) -> Value {
    serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_loaded_plugin_is_listed_with_what_its_status_says() {
        let answer = "plugin mars-glass drawing=true\nplugin mars-press\nplugin someone-elses";
        assert_eq!(
            parsed(answer),
            Some(json!({
                "mars-glass": {"drawing": true},
                "mars-press": {},
                "someone-elses": {},
            }))
        );
    }

    #[test]
    fn a_line_without_a_name_is_skipped_and_the_rest_kept() {
        assert_eq!(
            parsed("plugin\nplugin mars-glass drawing=false"),
            Some(json!({"mars-glass": {"drawing": false}}))
        );
    }

    #[test]
    fn no_plugin_loaded_is_an_empty_list() {
        assert_eq!(parsed(""), Some(json!({})));
    }

    #[test]
    fn an_answer_that_is_not_the_list_is_no_list() {
        for answer in [
            "error: [string \"...\"]:1: attempt to call a nil value",
            "nil",
        ] {
            assert_eq!(parsed(answer), None, "{answer}");
        }
    }

    #[test]
    fn a_plugin_is_loaded_once_listed_and_says_only_what_its_status_holds() {
        let plugins = json!({"mars-glass": {"drawing": false}, "mars-press": {}});
        assert!(loaded(&plugins, PRESS));
        assert!(!loaded(&plugins, SHAKE));
        assert!(!says(&plugins, GLASS, GLASS_DRAWING));
        assert!(says(
            &json!({"mars-glass": {"drawing": true}}),
            GLASS,
            GLASS_DRAWING
        ));
        assert!(!says(&plugins, PRESS, GLASS_DRAWING));
        assert!(!loaded(&Value::Null, GLASS));
    }
}
