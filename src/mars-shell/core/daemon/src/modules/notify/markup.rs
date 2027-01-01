use std::collections::HashSet;
use std::fmt::Write;
use std::sync::LazyLock;

use regex::Regex;

use crate::util::py;

const XML_SPACE: [char; 4] = [' ', '\t', '\n', '\r'];

static IMG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<img[^>]*>").expect("the pattern is valid"));
static BR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br[\s\x1c-\x1f]*/?>").expect("the pattern is valid"));

#[must_use]
pub(super) fn sanitize(body: &str) -> String {
    let text = IMG.replace_all(body, "");
    let text = BR.replace_all(&text, "\n");
    let text = join_lines(py::strip(&text));
    well_formed(&text).unwrap_or_else(|| escape(&drop_tags(&text)))
}

fn join_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    for c in text.chars() {
        if py::space(c) {
            run.push(c);
            continue;
        }
        out.push_str(if run.contains('\n') { "\n" } else { &run });
        run.clear();
        out.push(c);
    }
    out.push_str(if run.contains('\n') { "\n" } else { &run });
    out
}

fn drop_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        match after.find('>') {
            Some(end) if end > 0 => rest = &after[end + 1..],
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\'' => out.push_str("&#39;"),
            '"' => out.push_str("&quot;"),
            '\u{1}'..='\u{8}'
            | '\u{b}'
            | '\u{c}'
            | '\u{e}'..='\u{1f}'
            | '\u{7f}'..='\u{84}'
            | '\u{86}'..='\u{9f}' => {
                write!(out, "&#x{:x};", u32::from(c)).expect("writing to a String can't fail");
            }
            c => out.push(c),
        }
    }
    out
}

const TAGS: [&str; 11] = [
    "markup", "span", "b", "big", "i", "s", "sub", "sup", "small", "tt", "u",
];

const LINK: &str = "a";
const LINK_ADDRESS: &str = "href";
const LINK_STARTS: [&str; 3] = ["http://", "https://", "mailto:"];

const ROOT_START: &str = "<markup>";
const ROOT_END: &str = "</markup>";
const CDATA_START: &str = "<![CDATA[";
const CDATA_END: &str = "]]>";

fn well_formed(text: &str) -> Option<String> {
    let has_root = text.trim_start_matches(XML_SPACE).starts_with(ROOT_START);
    let owned;
    let doc = if has_root {
        text
    } else {
        owned = format!("{ROOT_START}{text}{ROOT_END}");
        &owned
    };
    let mut parser = Parser {
        bytes: doc.as_bytes(),
        at: 0,
        text: doc,
        shown: String::with_capacity(doc.len()),
        words: String::new(),
        knows_every_tag: true,
    };
    parser.document()?;
    if !parser.knows_every_tag {
        return Some(parser.words);
    }
    let shown = parser.shown;
    Some(if has_root {
        shown
    } else {
        shown[ROOT_START.len()..shown.len() - ROOT_END.len()].to_string()
    })
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    text: &'a str,
    shown: String,
    words: String,
    knows_every_tag: bool,
}

enum Markup {
    Skipped,
    Closing,
    Opened(OpenTag),
}

struct OpenTag {
    name: String,
    attributes: Vec<(String, String)>,
    self_closing: bool,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn starts(&self, prefix: &str) -> bool {
        self.bytes[self.at..].starts_with(prefix.as_bytes())
    }

    fn at_end(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn skip_past(&mut self, end: &str) -> Option<()> {
        self.at += self.text[self.at..].find(end)? + end.len();
        Some(())
    }

    fn document(&mut self) -> Option<()> {
        self.skip_space();
        let mut open: Vec<String> = Vec::new();
        let mut root_seen = false;
        while !self.at_end() {
            if open.is_empty() && root_seen {
                self.skip_space();
                return self.at_end().then_some(());
            }
            if self.peek() == Some(b'<') {
                match self.markup(&open)? {
                    Markup::Skipped => {}
                    Markup::Closing => self.close(&mut open)?,
                    Markup::Opened(opened) => {
                        root_seen = true;
                        if !opened.self_closing {
                            open.push(opened.name);
                        }
                    }
                }
            } else {
                if open.is_empty() {
                    return None;
                }
                self.text_until_tag()?;
            }
        }
        (root_seen && open.is_empty()).then_some(())
    }

    fn markup(&mut self, open: &[String]) -> Option<Markup> {
        if self.starts("<!--") {
            self.skip_past("-->")?;
        } else if self.starts(CDATA_START) {
            if open.is_empty() {
                return None;
            }
            let from = self.at + CDATA_START.len();
            self.skip_past(CDATA_END)?;
            self.say(&escape(&self.text[from..self.at - CDATA_END.len()]));
        } else if self.starts("<?") {
            self.skip_past("?>")?;
        } else if self.starts("<!") {
            self.skip_past(">")?;
        } else if self.starts("</") {
            return Some(Markup::Closing);
        } else {
            let from = self.at;
            self.at += 1;
            let tag = self.open_tag()?;
            self.show(&tag, &self.text[from..self.at]);
            return Some(Markup::Opened(tag));
        }
        Some(Markup::Skipped)
    }

    fn say(&mut self, words: &str) {
        self.shown.push_str(words);
        self.words.push_str(words);
    }

    fn show(&mut self, tag: &OpenTag, as_sent: &str) {
        if let Some(address) = link_address(tag) {
            if !tag.self_closing {
                write!(self.shown, "<{LINK} {LINK_ADDRESS}=\"{address}\">")
                    .expect("writing to a String can't fail");
            }
        } else if pango_element(&tag.name, &tag.attributes).is_some() {
            self.shown.push_str(as_sent);
        } else {
            self.knows_every_tag = false;
        }
    }

    fn close(&mut self, open: &mut Vec<String>) -> Option<()> {
        self.at += 2;
        let name = self.name()?;
        self.skip_space();
        if self.peek() != Some(b'>') || open.pop().as_deref() != Some(name.as_str()) {
            return None;
        }
        self.at += 1;
        write!(self.shown, "</{name}>").expect("writing to a String can't fail");
        Some(())
    }

    fn text_until_tag(&mut self) -> Option<()> {
        let end = self.text[self.at..]
            .find('<')
            .map_or(self.bytes.len(), |offset| self.at + offset);
        let words = &self.text[self.at..end];
        entities(words)?;
        self.say(words);
        self.at = end;
        Some(())
    }

    fn name(&mut self) -> Option<String> {
        let text = self.text;
        let rest = &text[self.at..];
        let mut chars = rest.char_indices();
        let (_, first) = chars.next()?;
        if !(first.is_alphabetic() || first == '_' || first == ':') {
            return None;
        }
        let end = chars
            .find(|(_, c)| !(c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':')))
            .map_or(rest.len(), |(offset, _)| offset);
        self.at += end;
        Some(rest[..end].to_string())
    }

    fn open_tag(&mut self) -> Option<OpenTag> {
        let name = self.name()?;
        let mut attributes = Vec::new();
        loop {
            let before_space = self.at;
            self.skip_space();
            match self.peek()? {
                b'>' => {
                    self.at += 1;
                    return Some(OpenTag {
                        name,
                        attributes,
                        self_closing: false,
                    });
                }
                b'/' => {
                    self.at += 1;
                    if self.peek()? != b'>' {
                        return None;
                    }
                    self.at += 1;
                    return Some(OpenTag {
                        name,
                        attributes,
                        self_closing: true,
                    });
                }
                _ => {
                    let spaced = self.at != before_space || attributes.is_empty();
                    if !spaced {
                        return None;
                    }
                    attributes.push(self.attribute()?);
                }
            }
        }
    }

    fn attribute(&mut self) -> Option<(String, String)> {
        let key = self.name()?;
        self.skip_space();
        if self.peek()? != b'=' {
            return None;
        }
        self.at += 1;
        self.skip_space();
        let quote = self.peek()?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        self.at += 1;
        let end = self.bytes[self.at..].iter().position(|&b| b == quote)? + self.at;
        let raw = &self.text[self.at..end];
        if raw.contains('<') {
            return None;
        }
        self.at = end + 1;
        Some((key, entities(raw)?))
    }
}

fn entities(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let end = after.find(';')?;
        let ent = &after[..end];
        let c = match ent {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code_point = character_reference(ent)?;
                let permitted = (1..=0xd7ff).contains(&code_point)
                    || (0xe000..=0xfffd).contains(&code_point)
                    || (0x1_0000..=0x10_ffff).contains(&code_point);
                if !permitted {
                    return None;
                }
                char::from_u32(code_point)?
            }
        };
        out.push(c);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn character_reference(entity: &str) -> Option<u32> {
    if let Some(hex) = entity.strip_prefix("#x") {
        return u32::from_str_radix(hex, 16).ok();
    }
    let decimal = entity.strip_prefix('#')?;
    if decimal.is_empty() || !decimal.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    decimal.parse().ok()
}

fn link_address(tag: &OpenTag) -> Option<String> {
    if tag.name != LINK {
        return None;
    }
    let (_, address) = tag
        .attributes
        .iter()
        .find(|(attribute, _)| attribute == LINK_ADDRESS)?;
    let lowered = address.to_ascii_lowercase();
    let opens = LINK_STARTS.iter().any(|start| lowered.starts_with(start));
    let unbroken = !address.contains(|c: char| c.is_whitespace() || c.is_control());
    (opens && unbroken).then(|| address.replace('"', "%22").replace('\'', "%27"))
}

fn pango_element(name: &str, attrs: &[(String, String)]) -> Option<()> {
    if !TAGS.contains(&name) {
        return None;
    }
    if name != "span" {
        return attrs.is_empty().then_some(());
    }
    let mut seen = HashSet::new();
    for (k, v) in attrs {
        let canonical = canonical_attr(k)?;
        if !seen.insert(canonical) {
            return None;
        }
        span_value(canonical, v)?;
    }
    Some(())
}

fn canonical_attr(k: &str) -> Option<&'static str> {
    Some(match k {
        "font" | "font_desc" => "font_desc",
        "face" | "font_family" => "font_family",
        "size" | "font_size" => "size",
        "style" | "font_style" => "style",
        "weight" | "font_weight" => "weight",
        "variant" | "font_variant" => "variant",
        "stretch" | "font_stretch" => "stretch",
        "features" | "font_features" => "features",
        "foreground" | "fgcolor" | "color" => "foreground",
        "background" | "bgcolor" => "background",
        "alpha" | "fgalpha" => "alpha",
        "bgalpha" => "bgalpha",
        "underline" => "underline",
        "underline_color" => "underline_color",
        "overline" => "overline",
        "overline_color" => "overline_color",
        "rise" => "rise",
        "baseline_shift" => "baseline_shift",
        "font_scale" => "font_scale",
        "strikethrough" => "strikethrough",
        "strikethrough_color" => "strikethrough_color",
        "fallback" => "fallback",
        "lang" => "lang",
        "letter_spacing" => "letter_spacing",
        "gravity" => "gravity",
        "gravity_hint" => "gravity_hint",
        "insert_hyphens" => "insert_hyphens",
        "allow_breaks" => "allow_breaks",
        "line_height" => "line_height",
        "text_transform" => "text_transform",
        "segment" => "segment",
        "show" => "show",
        _ => return None,
    })
}

const BOOLEANS: [&str; 10] = ["true", "false", "yes", "no", "t", "f", "y", "n", "1", "0"];
const SIZES: [&str; 9] = [
    "xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "smaller", "larger",
];
const STYLES: [&str; 3] = ["normal", "oblique", "italic"];
const WEIGHTS: [&str; 12] = [
    "thin",
    "ultralight",
    "light",
    "semilight",
    "book",
    "normal",
    "medium",
    "semibold",
    "bold",
    "ultrabold",
    "heavy",
    "ultraheavy",
];
const VARIANTS: [&str; 7] = [
    "normal",
    "small-caps",
    "all-small-caps",
    "petite-caps",
    "all-petite-caps",
    "unicase",
    "title-caps",
];
const STRETCHES: [&str; 9] = [
    "ultracondensed",
    "extracondensed",
    "condensed",
    "semicondensed",
    "normal",
    "semiexpanded",
    "expanded",
    "extraexpanded",
    "ultraexpanded",
];
const UNDERLINES: [&str; 5] = ["none", "single", "double", "low", "error"];
const OVERLINES: [&str; 2] = ["none", "single"];
const BASELINE_SHIFTS: [&str; 3] = ["none", "superscript", "subscript"];
const FONT_SCALES: [&str; 3] = ["superscript", "subscript", "small-caps"];
const GRAVITIES: [&str; 5] = ["south", "east", "north", "west", "auto"];
const GRAVITY_HINTS: [&str; 3] = ["natural", "strong", "line"];
const TEXT_TRANSFORMS: [&str; 4] = ["none", "lowercase", "uppercase", "capitalize"];
const SHOWN_INVISIBLES: [&str; 4] = ["none", "spaces", "line-breaks", "ignorables"];

fn one_of(value: &str, names: &[&str]) -> Option<()> {
    names.contains(&value).then_some(())
}

fn number(value: &str) -> Option<()> {
    let unitless = value
        .strip_suffix("pt")
        .or_else(|| value.strip_suffix('%'))
        .unwrap_or(value);
    let digits = unitless.strip_prefix('-').unwrap_or(unitless);
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')).then_some(())
}

fn span_value(attribute: &str, value: &str) -> Option<()> {
    let number_or = |names: &[&str]| number(value).or_else(|| one_of(value, names));
    match attribute {
        "font_desc" | "font_family" | "features" | "lang" | "segment" => Some(()),
        "size" => number_or(&SIZES),
        "weight" => number(value).or_else(|| one_of(&value.to_ascii_lowercase(), &WEIGHTS)),
        "baseline_shift" => number_or(&BASELINE_SHIFTS),
        "alpha" | "bgalpha" | "rise" | "letter_spacing" | "line_height" => number(value),
        "foreground"
        | "background"
        | "underline_color"
        | "overline_color"
        | "strikethrough_color" => color(value),
        "underline" => one_of(value, &UNDERLINES).or_else(|| one_of(value, &BOOLEANS)),
        "strikethrough" | "fallback" | "insert_hyphens" | "allow_breaks" => {
            one_of(value, &BOOLEANS)
        }
        _ => one_of(value, keyword_values(attribute)?),
    }
}

fn keyword_values(attribute: &str) -> Option<&'static [&'static str]> {
    Some(match attribute {
        "style" => &STYLES,
        "variant" => &VARIANTS,
        "stretch" => &STRETCHES,
        "overline" => &OVERLINES,
        "font_scale" => &FONT_SCALES,
        "gravity" => &GRAVITIES,
        "gravity_hint" => &GRAVITY_HINTS,
        "text_transform" => &TEXT_TRANSFORMS,
        "show" => &SHOWN_INVISIBLES,
        _ => return None,
    })
}

const HEX_COLOR_LENGTHS: [usize; 7] = [3, 4, 6, 8, 9, 12, 16];

fn color(v: &str) -> Option<()> {
    if let Some(hex) = v.strip_prefix('#') {
        return (HEX_COLOR_LENGTHS.contains(&hex.len())
            && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some(());
    }
    let name: String = v
        .chars()
        .filter(|c| *c != ' ')
        .collect::<String>()
        .to_ascii_lowercase();
    COLOR_NAMES.contains(&name.as_str()).then_some(())
}

const COLOR_NAMES: &[&str] = &[
    "aliceblue",
    "antiquewhite",
    "aqua",
    "aquamarine",
    "azure",
    "beige",
    "bisque",
    "black",
    "blanchedalmond",
    "blue",
    "blueviolet",
    "brown",
    "burlywood",
    "cadetblue",
    "chartreuse",
    "chocolate",
    "coral",
    "cornflowerblue",
    "cornsilk",
    "crimson",
    "cyan",
    "darkblue",
    "darkcyan",
    "darkgoldenrod",
    "darkgray",
    "darkgreen",
    "darkgrey",
    "darkkhaki",
    "darkmagenta",
    "darkolivegreen",
    "darkorange",
    "darkorchid",
    "darkred",
    "darksalmon",
    "darkseagreen",
    "darkslateblue",
    "darkslategray",
    "darkslategrey",
    "darkturquoise",
    "darkviolet",
    "deeppink",
    "deepskyblue",
    "dimgray",
    "dimgrey",
    "dodgerblue",
    "firebrick",
    "floralwhite",
    "forestgreen",
    "fuchsia",
    "gainsboro",
    "ghostwhite",
    "gold",
    "goldenrod",
    "gray",
    "green",
    "greenyellow",
    "grey",
    "honeydew",
    "hotpink",
    "indianred",
    "indigo",
    "ivory",
    "khaki",
    "lavender",
    "lavenderblush",
    "lawngreen",
    "lemonchiffon",
    "lightblue",
    "lightcoral",
    "lightcyan",
    "lightgoldenrodyellow",
    "lightgray",
    "lightgreen",
    "lightgrey",
    "lightpink",
    "lightsalmon",
    "lightseagreen",
    "lightskyblue",
    "lightslategray",
    "lightslategrey",
    "lightsteelblue",
    "lightyellow",
    "lime",
    "limegreen",
    "linen",
    "magenta",
    "maroon",
    "mediumaquamarine",
    "mediumblue",
    "mediumorchid",
    "mediumpurple",
    "mediumseagreen",
    "mediumslateblue",
    "mediumspringgreen",
    "mediumturquoise",
    "mediumvioletred",
    "midnightblue",
    "mintcream",
    "mistyrose",
    "moccasin",
    "navajowhite",
    "navy",
    "oldlace",
    "olive",
    "olivedrab",
    "orange",
    "orangered",
    "orchid",
    "palegoldenrod",
    "palegreen",
    "paleturquoise",
    "palevioletred",
    "papayawhip",
    "peachpuff",
    "peru",
    "pink",
    "plum",
    "powderblue",
    "purple",
    "rebeccapurple",
    "red",
    "rosybrown",
    "royalblue",
    "saddlebrown",
    "salmon",
    "sandybrown",
    "seagreen",
    "seashell",
    "sienna",
    "silver",
    "skyblue",
    "slateblue",
    "slategray",
    "slategrey",
    "snow",
    "springgreen",
    "steelblue",
    "tan",
    "teal",
    "thistle",
    "tomato",
    "turquoise",
    "violet",
    "wheat",
    "white",
    "whitesmoke",
    "yellow",
    "yellowgreen",
    "transparent",
];
