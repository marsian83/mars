//! Mail laid out with tables (nearly every newsletter) read as blocks instead. Qt's rich
//! text gives nested tables only the width their words need, so a cell nine tables deep
//! ends up one letter wide. A table stays a table only when it holds data: a row with two
//! or more cells and no table inside it. What's left with nothing to read (the links
//! around images, spacer cells) and what the sender hid goes.
//!
//! Works on ammonia's output, which is well formed: every element closed, text escaped,
//! attribute values in double quotes.

enum Node {
    Element {
        name: String,
        attrs: Vec<(String, String)>,
        kids: Vec<Node>,
    },
    Text(String),
}

const VOID: [&str; 2] = ["br", "hr"];
/// What's dropped when it holds nothing to read; inline spacing (a span of spaces) stays.
const BLOCKS: [&str; 14] = [
    "div",
    "p",
    "a",
    "blockquote",
    "pre",
    "ul",
    "ol",
    "li",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
];
const INVISIBLE: [&str; 5] = ["&nbsp;", "\u{200b}", "\u{034f}", "\u{00ad}", "\u{200c}"];

pub fn untable(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    for node in blocks(parse(html), false) {
        write(&node, &mut out);
    }
    out
}

fn parse(html: &str) -> Vec<Node> {
    let mut open: Vec<Node> = vec![Node::Element {
        name: String::new(),
        attrs: Vec::new(),
        kids: Vec::new(),
    }];
    let mut rest = html;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            push(&mut open, Node::Text(rest.to_string()));
            break;
        };
        if at > 0 {
            push(&mut open, Node::Text(rest[..at].to_string()));
        }
        rest = &rest[at + 1..];
        if let Some(closing) = rest.strip_prefix('/') {
            let end = closing.find('>').unwrap_or(closing.len());
            close(&mut open, &closing[..end]);
            rest = closing.get(end + 1..).unwrap_or("");
            continue;
        }
        let (name, attrs, after) = tag(rest);
        rest = after;
        let node = Node::Element {
            name,
            attrs,
            kids: Vec::new(),
        };
        if is_void(&node) {
            push(&mut open, node);
        } else {
            open.push(node);
        }
    }
    while open.len() > 1 {
        let node = open.pop().unwrap();
        push(&mut open, node);
    }
    match open.pop() {
        Some(Node::Element { kids, .. }) => kids,
        _ => Vec::new(),
    }
}

/// A start tag's name, its attributes, and what follows it.
fn tag(rest: &str) -> (String, Vec<(String, String)>, &str) {
    let name_end = rest
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    let name = rest[..name_end].to_ascii_lowercase();
    let mut rest = &rest[name_end..];
    let mut attrs = Vec::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return (name, attrs, rest);
        }
        if let Some(after) = rest.strip_prefix('>') {
            return (name, attrs, after);
        }
        let key_end = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '>')
            .unwrap_or(rest.len());
        let key = rest[..key_end].to_ascii_lowercase();
        rest = &rest[key_end..];
        let mut value = String::new();
        if let Some(quoted) = rest.strip_prefix("=\"") {
            let end = quoted.find('"').unwrap_or(quoted.len());
            value = quoted[..end].to_string();
            rest = quoted.get(end + 1..).unwrap_or("");
        }
        attrs.push((key, value));
    }
}

fn push(open: &mut [Node], node: Node) {
    if let Some(Node::Element { kids, .. }) = open.last_mut() {
        kids.push(node);
    }
}

fn close(open: &mut Vec<Node>, name: &str) {
    let Some(depth) = open
        .iter()
        .rposition(|node| matches!(node, Node::Element { name: open, .. } if open == name))
    else {
        return;
    };
    while open.len() > depth.max(1) {
        let node = open.pop().unwrap();
        push(open, node);
    }
}

fn is_block(node: &Node) -> bool {
    matches!(node, Node::Element { name, .. } if BLOCKS.contains(&name.as_str()))
}

fn is_void(node: &Node) -> bool {
    matches!(node, Node::Element { name, .. } if VOID.contains(&name.as_str()))
}

/// The nodes as they'll be drawn: layout tables turned into blocks, empty and hidden ones
/// left out. `in_data` is set inside a table that stays, whose empty cells keep columns.
fn blocks(nodes: Vec<Node>, in_data: bool) -> Vec<Node> {
    let mut out = Vec::new();
    for node in nodes {
        let Node::Element { name, attrs, kids } = node else {
            out.push(node);
            continue;
        };
        if hidden(&attrs) {
            continue;
        }
        let attrs: Vec<_> = attrs
            .into_iter()
            .filter(|(key, _)| key != "style")
            .collect();
        if name == "table" && !holds_data(&kids) {
            out.extend(as_blocks(kids));
            continue;
        }
        let in_data = in_data || name == "table";
        let kids = blocks(kids, in_data);
        let keeps_place = in_data
            && matches!(
                name.as_str(),
                "table" | "thead" | "tbody" | "tfoot" | "tr" | "td" | "th"
            );
        let node = Node::Element { name, attrs, kids };
        if keeps_place || !is_block(&node) || shows_something(&node) {
            out.push(node);
        }
    }
    out
}

/// A layout table's rows and cells as plain blocks, a cell keeping its alignment.
fn as_blocks(kids: Vec<Node>) -> Vec<Node> {
    let mut out = Vec::new();
    for node in kids {
        let Node::Element { name, attrs, kids } = node else {
            out.push(node);
            continue;
        };
        match name.as_str() {
            "thead" | "tbody" | "tfoot" | "tr" => out.extend(as_blocks(kids)),
            "td" | "th" => {
                let attrs = attrs
                    .into_iter()
                    .filter(|(key, _)| key == "align" || key == "style")
                    .collect();
                out.extend(blocks(
                    vec![Node::Element {
                        name: "div".into(),
                        attrs,
                        kids,
                    }],
                    false,
                ));
            }
            _ => out.extend(blocks(vec![Node::Element { name, attrs, kids }], false)),
        }
    }
    out
}

fn holds_data(kids: &[Node]) -> bool {
    !has_table(kids) && rows(kids).iter().any(|row| cells(row) > 1)
}

fn has_table(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Element { name, kids, .. } => name == "table" || has_table(kids),
        Node::Text(_) => false,
    })
}

fn rows(kids: &[Node]) -> Vec<&Node> {
    let mut rows = Vec::new();
    for node in kids {
        if let Node::Element { name, kids, .. } = node {
            match name.as_str() {
                "tr" => rows.push(node),
                "thead" | "tbody" | "tfoot" => rows.extend(self::rows(kids)),
                _ => {}
            }
        }
    }
    rows
}

fn cells(row: &Node) -> usize {
    let Node::Element { kids, .. } = row else {
        return 0;
    };
    kids.iter()
        .filter(|kid| matches!(kid, Node::Element { name, .. } if name == "td" || name == "th"))
        .count()
}

fn hidden(attrs: &[(String, String)]) -> bool {
    attrs.iter().any(|(key, value)| {
        key == "style"
            && value.split(';').any(|rule| {
                rule.replace(char::is_whitespace, "")
                    .to_ascii_lowercase()
                    .starts_with("display:none")
            })
    })
}

fn shows_something(node: &Node) -> bool {
    match node {
        Node::Text(text) => {
            let mut text = text.clone();
            for invisible in INVISIBLE {
                text = text.replace(invisible, "");
            }
            !text.trim().is_empty()
        }
        Node::Element { kids, .. } => is_void(node) || kids.iter().any(shows_something),
    }
}

fn write(node: &Node, out: &mut String) {
    match node {
        Node::Text(text) => out.push_str(text),
        Node::Element { name, attrs, kids } => {
            out.push('<');
            out.push_str(name);
            for (key, value) in attrs {
                out.push_str(&format!(" {key}=\"{value}\""));
            }
            out.push('>');
            if is_void(node) {
                return;
            }
            for kid in kids {
                write(kid, out);
            }
            out.push_str(&format!("</{name}>"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::untable;

    #[test]
    fn layout_tables_read_as_blocks() {
        let nested = "<table align=\"center\"><tbody><tr><td><table><tbody><tr><td align=\"center\"><a href=\"https://x.com\">Shop now</a></td></tr></tbody></table></td></tr></tbody></table>";
        assert_eq!(
            untable(nested),
            "<div><div align=\"center\"><a href=\"https://x.com\">Shop now</a></div></div>"
        );
    }

    #[test]
    fn a_table_of_data_stays() {
        let data = "<table><tbody><tr><td>Tea</td><td>&nbsp;</td></tr></tbody></table>";
        assert_eq!(untable(data), data);
    }

    #[test]
    fn a_table_holding_tables_is_layout_whatever_its_columns() {
        let side_by_side = "<table><tbody><tr><td><table><tbody><tr><td>a</td><td>b</td></tr></tbody></table></td><td>c</td></tr></tbody></table>";
        assert_eq!(
            untable(side_by_side),
            "<div><table><tbody><tr><td>a</td><td>b</td></tr></tbody></table></div><div>c</div>"
        );
    }

    #[test]
    fn empty_and_hidden_things_go() {
        let html = "<div style=\"display: none\">preview text</div><p><a href=\"https://x.com\">\n</a></p><p>&nbsp;\u{200b}</p><p>hi<br></p><br><p><a>a</a><span>&nbsp; </span><a>b</a></p>";
        assert_eq!(
            untable(html),
            "<p>hi<br></p><br><p><a>a</a><span>&nbsp; </span><a>b</a></p>"
        );
    }
}
