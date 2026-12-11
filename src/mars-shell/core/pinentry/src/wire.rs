use std::io::{self, BufRead, Read};
use std::slice;

const LONGEST_LINE_READ: u64 = 4096;
const LONGEST_LINE_SENT: usize = 1000;
const FROM_PINENTRY: u32 = 5 << 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Canceled,
    NotConfirmed,
    TimedOut,
    UnknownCommand,
    BadSyntax,
    BadParameter,
}

impl Refusal {
    fn code(self) -> u32 {
        match self {
            Refusal::TimedOut => 62,
            Refusal::Canceled => 99,
            Refusal::NotConfirmed => 114,
            Refusal::UnknownCommand => 275,
            Refusal::BadSyntax => 276,
            Refusal::BadParameter => 280,
        }
    }

    fn text(self) -> &'static str {
        match self {
            Refusal::TimedOut => "Timeout",
            Refusal::Canceled => "Operation cancelled",
            Refusal::NotConfirmed => "Not confirmed",
            Refusal::UnknownCommand => "Unknown IPC command",
            Refusal::BadSyntax => "IPC syntax error",
            Refusal::BadParameter => "IPC parameter error",
        }
    }
}

pub(crate) struct CommandLine<'a> {
    pub(crate) name: String,
    pub(crate) argument: &'a [u8],
}

pub(crate) fn read_line(input: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<bool> {
    line.clear();
    input
        .by_ref()
        .take(LONGEST_LINE_READ)
        .read_until(b'\n', line)?;
    if line.pop() != Some(b'\n') {
        return Ok(false);
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(true)
}

pub(crate) fn command_line(line: &[u8]) -> CommandLine<'_> {
    let name_end = line
        .iter()
        .position(|byte| matches!(byte, b' ' | b'\t'))
        .unwrap_or(line.len());
    let (name, argument) = line.split_at(name_end);
    CommandLine {
        name: String::from_utf8_lossy(name).to_ascii_uppercase(),
        argument: argument.trim_ascii_start(),
    }
}

pub(crate) fn decoded(escaped: &[u8]) -> String {
    let mut bytes = Vec::with_capacity(escaped.len());
    let mut rest = escaped;
    while let Some((&first, after)) = rest.split_first() {
        let escaped_byte = after.get(..2).filter(|_| first == b'%').and_then(hex_byte);
        if let Some(byte) = escaped_byte {
            bytes.push(byte);
            rest = &after[2..];
        } else {
            bytes.push(first);
            rest = after;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn hex_byte(digits: &[u8]) -> Option<u8> {
    if !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u8::from_str_radix(str::from_utf8(digits).ok()?, 16).ok()
}

pub(crate) fn ok() -> Vec<u8> {
    b"OK\n".to_vec()
}

pub(crate) fn ok_saying(text: &str) -> Vec<u8> {
    format!("OK {text}\n").into_bytes()
}

pub(crate) fn refused(why: Refusal) -> Vec<u8> {
    let number = FROM_PINENTRY + why.code();
    format!("ERR {number} {} <Pinentry>\n", why.text()).into_bytes()
}

pub(crate) fn passphrase(passphrase: &str, repeated: bool) -> Vec<u8> {
    let mut reply = Vec::new();
    if repeated && !passphrase.is_empty() {
        reply.extend_from_slice(b"S PIN_REPEATED\n");
    }
    reply.extend_from_slice(&data(passphrase));
    reply
}

pub(crate) fn data(data: &str) -> Vec<u8> {
    let mut lines = Vec::new();
    let mut line_start = 0;
    for byte in data.as_bytes() {
        let piece: &[u8] = match byte {
            b'%' => b"%25",
            b'\r' => b"%0D",
            b'\n' => b"%0A",
            _ => slice::from_ref(byte),
        };
        let line_is_full = lines.len() - line_start + piece.len() > LONGEST_LINE_SENT;
        if line_is_full {
            lines.push(b'\n');
        }
        if line_is_full || lines.is_empty() {
            line_start = lines.len();
            lines.extend_from_slice(b"D ");
        }
        lines.extend_from_slice(piece);
    }
    if !lines.is_empty() {
        lines.push(b'\n');
    }
    lines.extend_from_slice(&ok());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_escapes_decode_and_bad_ones_stay() {
        assert_eq!(decoded(b"one%0Atwo%25 %C3%A9"), "one\ntwo% \u{e9}");
        assert_eq!(decoded(b"100% %zz %+5 %4"), "100% %zz %+5 %4");
        assert_eq!(decoded(b"%FF"), "\u{fffd}");
    }

    #[test]
    fn data_escapes_what_would_end_a_line() {
        assert_eq!(data("a%b\r\nc"), b"D a%25b%0D%0Ac\nOK\n");
        assert_eq!(data(""), b"OK\n");
    }

    #[test]
    fn long_data_is_split_without_cutting_an_escape() {
        let long: String = "x%".repeat(900);
        let reply = String::from_utf8(data(&long)).unwrap();
        let mut back = String::new();
        for line in reply.lines().filter(|line| *line != "OK") {
            assert!(line.len() <= LONGEST_LINE_SENT);
            back.push_str(&decoded(line.strip_prefix("D ").unwrap().as_bytes()));
        }
        assert_eq!(back, long);
    }

    #[test]
    fn lines_are_read_one_by_one_until_one_is_cut_or_too_long() {
        let overlong = "x".repeat(5000);
        let sent = format!("NOP\r\nBYE\n{overlong}\nNOP\n");
        let mut input = sent.as_bytes();
        let mut line = Vec::new();
        assert!(read_line(&mut input, &mut line).unwrap());
        assert_eq!(line, b"NOP");
        assert!(read_line(&mut input, &mut line).unwrap());
        assert_eq!(line, b"BYE");
        assert!(!read_line(&mut input, &mut line).unwrap());
        assert!(!read_line(&mut &b"NOP"[..], &mut line).unwrap());
    }
}
