use mars_install_proto::CatalogKeyboard;
use mars_install_proto::CatalogTheme;
use mars_install_proto::CatalogZone;

const UTF8_CHARSET: &str = "UTF-8";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerRules {
    pub keyboards: Vec<CatalogKeyboard>,
    pub zones: Vec<CatalogZone>,
    pub locales: Vec<String>,
    pub themes: Vec<CatalogTheme>,
}

#[must_use]
pub fn utf8_locales(supported: &str) -> Vec<String> {
    supported
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let locale = fields.next()?;
            (fields.next() == Some(UTF8_CHARSET)).then(|| locale.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_utf8_locales_are_offered() {
        let supported =
            "en_US.UTF-8 UTF-8\nen_US ISO-8859-1\nde_DE.UTF-8 UTF-8\n\nsr_RS@latin UTF-8\n";
        assert_eq!(
            utf8_locales(supported),
            ["en_US.UTF-8", "de_DE.UTF-8", "sr_RS@latin"]
        );
    }
}
