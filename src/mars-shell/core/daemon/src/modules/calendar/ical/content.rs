#[derive(Clone, Debug)]
pub(crate) struct Prop {
    pub name: String,
    pub params: Vec<(String, String)>,
    pub value: String,
}

impl Prop {
    #[must_use]
    pub(crate) fn param(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Component {
    pub name: String,
    pub props: Vec<Prop>,
    pub subs: Vec<Component>,
}

impl Component {
    #[must_use]
    pub(crate) fn get(&self, name: &str) -> Option<&Prop> {
        self.props.iter().find(|prop| prop.name == name)
    }

    pub(crate) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Prop> + 'a {
        self.props.iter().filter(move |prop| prop.name == name)
    }

    #[must_use]
    pub(crate) fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub(crate) fn walk<'a>(&'a self, name: &str, found: &mut Vec<&'a Component>) {
        if self.name == name {
            found.push(self);
        }
        for sub in &self.subs {
            sub.walk(name, found);
        }
    }
}

fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = line.strip_prefix([' ', '\t'])
            && let Some(last) = lines.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        if !line.is_empty() {
            lines.push(line.to_string());
        }
    }
    lines
}

fn is_param_end(byte: u8) -> bool {
    matches!(byte, b':' | b';')
}

fn content_line(line: &str) -> Option<Prop> {
    let name_end = line.find([';', ':'])?;
    let name = line[..name_end].to_ascii_uppercase();
    let bytes = line.as_bytes();
    let mut params = Vec::new();
    let mut at = name_end;
    while bytes.get(at) == Some(&b';') {
        at += 1;
        let key_start = at;
        while at < bytes.len() && bytes[at] != b'=' && !is_param_end(bytes[at]) {
            at += 1;
        }
        let key = line[key_start..at].to_ascii_uppercase();
        let mut values = Vec::new();
        if bytes.get(at) == Some(&b'=') {
            at += 1;
            loop {
                if bytes.get(at) == Some(&b'"') {
                    let value_start = at + 1;
                    let close = value_start + line[value_start..].find('"')?;
                    values.push(line[value_start..close].to_string());
                    at = close + 1;
                } else {
                    let value_start = at;
                    while at < bytes.len() && bytes[at] != b',' && !is_param_end(bytes[at]) {
                        at += 1;
                    }
                    values.push(line[value_start..at].to_string());
                }
                if bytes.get(at) != Some(&b',') {
                    break;
                }
                at += 1;
            }
        }
        params.push((key, values.join(",")));
    }
    if bytes.get(at) != Some(&b':') {
        return None;
    }
    Some(Prop {
        name,
        params,
        value: line[at + 1..].to_string(),
    })
}

#[must_use]
pub(crate) fn parse(text: &str) -> Option<Component> {
    let mut open: Vec<Component> = Vec::new();
    for line in unfold(text) {
        let Some(prop) = content_line(&line) else {
            continue;
        };
        match prop.name.as_str() {
            "BEGIN" => open.push(Component {
                name: prop.value.trim().to_ascii_uppercase(),
                ..Component::default()
            }),
            "END" => {
                let closed = open.pop()?;
                let Some(parent) = open.last_mut() else {
                    return Some(closed);
                };
                parent.subs.push(closed);
            }
            _ => {
                if let Some(component) = open.last_mut() {
                    component.props.push(prop);
                }
            }
        }
    }
    None
}

#[must_use]
pub(crate) fn text(value: &str) -> String {
    let mut unescaped = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '\\' {
            unescaped.push(character);
            continue;
        }
        match chars.peek() {
            Some('n' | 'N') => {
                chars.next();
                unescaped.push('\n');
            }
            Some(&escaped @ (',' | ';' | '\\')) => {
                chars.next();
                unescaped.push(escaped);
            }
            _ => unescaped.push('\\'),
        }
    }
    unescaped
}
