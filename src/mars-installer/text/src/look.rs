use ratatui::buffer::Buffer;

const PLAIN_TERMINALS: [&str; 6] = ["vt52", "vt100", "vt102", "vt220", "ansi", "dumb"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Look {
    pub(crate) unicode: bool,
    pub(crate) color: bool,
}

impl Look {
    pub(crate) const FULL: Self = Self {
        unicode: true,
        color: true,
    };
    pub(crate) const PLAIN: Self = Self {
        unicode: false,
        color: false,
    };

    #[must_use]
    pub(crate) fn for_terminal(term: Option<&str>, no_color: bool) -> Self {
        let Some(term) = term.filter(|term| !term.is_empty()) else {
            return Self::PLAIN;
        };
        if PLAIN_TERMINALS.contains(&term) {
            return Self::PLAIN;
        }
        Self {
            color: !no_color,
            ..Self::FULL
        }
    }

    pub(crate) fn settle(self, buffer: &mut Buffer) {
        if self.unicode {
            return;
        }
        let mut folded = [0; 4];
        for cell in &mut buffer.content {
            if cell.symbol().is_ascii() {
                continue;
            }
            let plain = cell.symbol().chars().next().map_or(' ', ascii_of);
            cell.set_symbol(plain.encode_utf8(&mut folded));
        }
    }
}

fn ascii_of(symbol: char) -> char {
    match symbol {
        '…' | '·' => '.',
        '“' | '”' | '„' => '"',
        '‘' | '’' => '\'',
        '—' | '–' | '−' => '-',
        '•' => '*',
        '■' | '█' | '▀' | '▄' => '#',
        '□' => '-',
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        'ß' => 's',
        'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' => 'A',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' => 'O',
        'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
        _ => '?',
    }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::Rect;
    use ratatui::style::Style;

    use super::*;

    #[test]
    fn serial_and_unknown_terminals_get_plain_text_and_no_colour() {
        assert_eq!(Look::for_terminal(Some("vt220"), false), Look::PLAIN);
        assert_eq!(Look::for_terminal(Some("vt100"), false), Look::PLAIN);
        assert_eq!(Look::for_terminal(None, false), Look::PLAIN);
        assert_eq!(Look::for_terminal(Some("linux"), false), Look::FULL);
        assert!(!Look::for_terminal(Some("linux"), true).color);
    }

    #[test]
    fn plain_text_folds_every_cell_to_ascii() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 1));
        buffer.set_string(0, 0, "Português · Mars…", Style::default());
        Look::PLAIN.settle(&mut buffer);
        let row: String = buffer
            .content
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect();
        assert_eq!(row, "Portugues . Mars.   ");
    }
}
