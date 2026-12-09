use std::collections::HashMap;

pub(super) fn absolute(page: &str, picture: &str) -> String {
    if picture.starts_with("http://") || picture.starts_with("https://") {
        return picture.to_string();
    }
    let scheme = page.split("://").next().unwrap_or("https");
    if let Some(rest) = picture.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    let after = page.split_once("://").map_or(page, |(_, rest)| rest);
    let host = after.split('/').next().unwrap_or(after);
    if picture.starts_with('/') {
        format!("{scheme}://{host}{picture}")
    } else {
        format!("{scheme}://{host}/{picture}")
    }
}

pub(super) fn tidy(text: &str, most: usize) -> String {
    let text = text
        .replace('\0', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match text.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text,
    }
}
pub(super) fn metas(html: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let lower = html.to_ascii_lowercase();
    let head = &lower[..lower.find("</head").unwrap_or(lower.len())];
    let mut from = 0;
    while let Some(i) = head[from..].find("<meta") {
        let start = from + i;
        let Some(end) = head[start..].find('>') else {
            break;
        };
        let attrs = attributes(&html[start + 5..start + end]);
        let key = attrs
            .get("property")
            .or_else(|| attrs.get("name"))
            .map(|k| k.to_ascii_lowercase());
        if let (Some(key), Some(content)) = (key, attrs.get("content")) {
            out.entry(key).or_insert_with(|| content.clone());
        }
        from = start + end;
    }
    out
}
fn attributes(tag: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let b = tag.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let name_start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' {
            i += 1;
        }
        let name = tag[name_start..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            if name.is_empty() {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let value = if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
            let quote = b[i];
            let start = i + 1;
            let end = tag[start..]
                .find(quote as char)
                .map_or(tag.len(), |e| start + e);
            i = end + 1;
            &tag[start..end.min(tag.len())]
        } else {
            let start = i;
            while i < b.len() && !b[i].is_ascii_whitespace() {
                i += 1;
            }
            &tag[start..i]
        };
        if !name.is_empty() {
            out.insert(name, unescape(value));
        }
    }
    out
}

pub(super) fn title_tag(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = start + lower[start..].find('>')? + 1;
    let end = open_end + lower[open_end..].find("</title")?;
    Some(unescape(html[open_end..end].trim())).filter(|t| !t.is_empty())
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let ch = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => entity[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        if let Some(c) = ch {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}
