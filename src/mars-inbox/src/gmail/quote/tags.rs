#[derive(Debug)]
pub(super) struct Tag<'a> {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) name: String,
    pub(super) closing: bool,
    attributes: &'a str,
}

impl Tag<'_> {
    pub(super) fn attribute(&self, wanted: &str) -> Option<&str> {
        let mut rest = self.attributes;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if rest.is_empty() {
                return None;
            }
            let name_end = rest
                .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
                .unwrap_or(rest.len());
            let name = &rest[..name_end];
            rest = rest[name_end..].trim_start();
            let mut value = "";
            if let Some(after) = rest.strip_prefix('=') {
                let after = after.trim_start();
                let (found, left) = if let Some(quote @ ('"' | '\'')) = after.chars().next() {
                    let inner = &after[1..];
                    let end = inner.find(quote).unwrap_or(inner.len());
                    (&inner[..end], inner.get(end + 1..).unwrap_or(""))
                } else {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    (&after[..end], &after[end..])
                };
                value = found;
                rest = left;
            }
            if name.eq_ignore_ascii_case(wanted) {
                return Some(value);
            }
        }
    }

    pub(super) fn has_class(&self, class: &str) -> bool {
        self.attribute("class")
            .is_some_and(|classes| classes.split_whitespace().any(|one| one == class))
    }
}

pub(super) fn tags(html: &str) -> Vec<Tag<'_>> {
    let mut found = Vec::new();
    let bytes = html.as_bytes();
    let mut at = 0;
    while let Some(offset) = html[at..].find('<') {
        let start = at + offset;
        let rest = &html[start..];
        if rest.starts_with("<!--") {
            at = rest.find("-->").map_or(html.len(), |end| start + end + 3);
            continue;
        }
        let closing = rest.starts_with("</");
        let name_start = start + if closing { 2 } else { 1 };
        let name_len = html[name_start..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == ':'))
            .unwrap_or(0);
        if name_len == 0 || !bytes[name_start].is_ascii_alphabetic() {
            at = rest.find('>').map_or(html.len(), |end| start + end + 1);
            if !closing && !rest.starts_with("<!") && !rest.starts_with("<?") {
                at = start + 1;
            }
            continue;
        }
        let name = html[name_start..name_start + name_len].to_ascii_lowercase();
        let attributes_start = name_start + name_len;
        let end = tag_end(html, attributes_start);
        let attributes = &html[attributes_start..end.saturating_sub(1).max(attributes_start)];
        at = end;
        if !closing
            && matches!(
                name.as_str(),
                "style" | "script" | "title" | "textarea" | "xmp"
            )
        {
            let lower = html[end..].to_ascii_lowercase();
            at = lower
                .find(&format!("</{name}"))
                .map_or(html.len(), |close| end + close);
        }
        found.push(Tag {
            start,
            end,
            name,
            closing,
            attributes,
        });
    }
    found
}

fn tag_end(html: &str, from: usize) -> usize {
    let mut quote = None;
    for (offset, c) in html[from..].char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if c == open => quote = None,
            (None, '>') => return from + offset + 1,
            _ => {}
        }
    }
    html.len()
}
