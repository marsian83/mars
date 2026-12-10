use std::collections::HashMap;

use roxmltree::Document;
use roxmltree::Node;
use roxmltree::ParsingOptions;

const PAIRLESS_KEYMAP: &str = "us";
const KEYMAP_COLUMNS: usize = 4;
const NO_VARIANT: &str = "-";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Keyboard {
    pub(crate) id: String,
    pub(crate) layout: String,
    pub(crate) variant: String,
    pub(crate) keymap: String,
    pub(crate) starts_as_us: bool,
    pub(crate) name: String,
    pub(crate) short: String,
}

#[derive(Default)]
struct ConfigItem {
    name: String,
    short: String,
    description: String,
}

#[must_use]
pub(crate) fn keyboards_of(xkb_rules: &str, model_map: &str) -> Vec<Keyboard> {
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let Ok(rules) = Document::parse_with_options(xkb_rules, options) else {
        return Vec::new();
    };
    let keymaps = console_keymaps(model_map);
    let mut keyboards = Vec::new();
    for layout in rules
        .descendants()
        .filter(|node| node.has_tag_name("layout"))
    {
        let Some(item) = child(layout, "configItem").map(config_item) else {
            continue;
        };
        keyboards.push(keyboard(&item, &ConfigItem::default(), &keymaps));
        let variants = child(layout, "variantList")
            .into_iter()
            .flat_map(|list| list.children().filter(|node| node.has_tag_name("variant")));
        for variant in variants {
            if let Some(variant_item) = child(variant, "configItem").map(config_item) {
                keyboards.push(keyboard(&item, &variant_item, &keymaps));
            }
        }
    }
    keyboards
}

fn child<'doc, 'input>(node: Node<'doc, 'input>, tag: &str) -> Option<Node<'doc, 'input>> {
    node.children()
        .find(|candidate| candidate.has_tag_name(tag))
}

fn config_item(node: Node<'_, '_>) -> ConfigItem {
    let text_of = |tag: &str| {
        child(node, tag)
            .and_then(|found| found.text())
            .unwrap_or_default()
            .to_owned()
    };
    ConfigItem {
        name: text_of("name"),
        short: text_of("shortDescription"),
        description: text_of("description"),
    }
}

fn keyboard(
    layout: &ConfigItem,
    variant: &ConfigItem,
    keymaps: &HashMap<String, String>,
) -> Keyboard {
    let id = if variant.name.is_empty() {
        layout.name.clone()
    } else {
        format!("{}+{}", layout.name, variant.name)
    };
    let paired = keymaps.get(&id).or_else(|| keymaps.get(&layout.name));
    let short = if variant.short.is_empty() {
        &layout.short
    } else {
        &variant.short
    };
    let name = if variant.description.is_empty() {
        &layout.description
    } else {
        &variant.description
    };
    Keyboard {
        layout: layout.name.clone(),
        variant: variant.name.clone(),
        keymap: paired.map_or(PAIRLESS_KEYMAP, String::as_str).to_owned(),
        starts_as_us: paired.is_none(),
        name: name.clone(),
        short: short.to_uppercase(),
        id,
    }
}

fn console_keymaps(model_map: &str) -> HashMap<String, String> {
    let mut keymaps = HashMap::new();
    for line in model_map.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let columns: Vec<&str> = line.split_whitespace().collect();
        if columns.len() < KEYMAP_COLUMNS {
            continue;
        }
        let layout = first_of_list(columns[1]);
        let key = if columns[3] == NO_VARIANT {
            layout.to_owned()
        } else {
            format!("{layout}+{}", first_of_list(columns[3]))
        };
        keymaps.entry(key).or_insert_with(|| columns[0].to_owned());
    }
    keymaps
}

fn first_of_list(column: &str) -> &str {
    column.split(',').next().unwrap_or(column)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE xkbConfigRegistry SYSTEM "xkb.dtd">
<xkbConfigRegistry version="1.1">
  <layoutList>
    <layout>
      <configItem>
        <name>de</name>
        <shortDescription>de</shortDescription>
        <description>German</description>
      </configItem>
      <variantList>
        <variant>
          <configItem>
            <name>nodeadkeys</name>
            <description>German (no dead keys)</description>
          </configItem>
        </variant>
      </variantList>
    </layout>
    <layout>
      <configItem>
        <name>ir</name>
        <shortDescription>fa</shortDescription>
        <description>Persian</description>
      </configItem>
    </layout>
  </layoutList>
</xkbConfigRegistry>"#;

    const MODEL_MAP: &str = "# keymap x11 model variant options\n\
        de-latin1 de pc105 - terminate:ctrl_alt_bksp\n\
        de-latin1-nodeadkeys de pc105 nodeadkeys terminate:ctrl_alt_bksp\n";

    #[test]
    fn layouts_and_variants_pair_with_their_console_keymap() {
        let keyboards = keyboards_of(RULES, MODEL_MAP);
        let ids: Vec<&str> = keyboards.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, ["de", "de+nodeadkeys", "ir"]);
        assert_eq!(keyboards[1].keymap, "de-latin1-nodeadkeys");
        assert_eq!(keyboards[1].name, "German (no dead keys)");
        assert_eq!(keyboards[1].short, "DE");
        assert!(!keyboards[0].starts_as_us);
    }

    #[test]
    fn a_layout_with_no_console_keymap_starts_as_us() {
        let keyboards = keyboards_of(RULES, MODEL_MAP);
        assert_eq!(keyboards[2].keymap, "us");
        assert!(keyboards[2].starts_as_us);
    }
}
