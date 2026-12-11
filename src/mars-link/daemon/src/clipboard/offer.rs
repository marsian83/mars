pub(crate) const OUR_MARK: &str = "application/x-mars-link-copy";
pub(crate) const IMAGE_PREFIX: &str = "image/";
pub(crate) const TEXT_TYPES: &[&str] = &[
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
    "TEXT",
];

const PASSWORD_HINT: &str = "x-kde-passwordManagerHint";
const VECTOR_IMAGE: &str = "image/svg+xml";
const PICTURE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/webp", "image/gif"];

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Offer {
    Nothing,
    Ours,
    Secret,
    Text(String),
    Picture(String),
}

pub(crate) fn choose(types: &[String]) -> Offer {
    let offers = |wanted: &str| types.iter().any(|kind| kind == wanted);
    let first_of = |preferred: &[&str]| {
        preferred
            .iter()
            .find(|kind| offers(kind))
            .map(|kind| (*kind).to_owned())
    };
    if offers(OUR_MARK) {
        return Offer::Ours;
    }
    if offers(PASSWORD_HINT) {
        return Offer::Secret;
    }
    if let Some(text) = first_of(TEXT_TYPES) {
        return Offer::Text(text);
    }
    first_of(PICTURE_TYPES)
        .or_else(|| {
            types
                .iter()
                .find(|kind| kind.starts_with(IMAGE_PREFIX) && *kind != VECTOR_IMAGE)
                .cloned()
        })
        .map_or(Offer::Nothing, Offer::Picture)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(types: &[&str]) -> Offer {
        let types: Vec<String> = types.iter().map(|kind| (*kind).to_owned()).collect();
        choose(&types)
    }

    fn picture(mime: &str) -> Offer {
        Offer::Picture(mime.to_owned())
    }

    #[test]
    fn a_password_managers_copy_is_never_read() {
        assert_eq!(
            offered(&["text/plain;charset=utf-8", PASSWORD_HINT]),
            Offer::Secret
        );
    }

    #[test]
    fn a_copy_set_here_is_known_by_its_mark() {
        assert_eq!(offered(&["text/plain", OUR_MARK]), Offer::Ours);
        assert_eq!(offered(&["image/png", OUR_MARK]), Offer::Ours);
    }

    #[test]
    fn text_wins_over_a_picture_of_it() {
        assert_eq!(
            offered(&["image/png", "text/html", "UTF8_STRING"]),
            Offer::Text("UTF8_STRING".to_owned())
        );
        assert_eq!(
            offered(&["text/plain", "text/plain;charset=utf-8", "image/png"]),
            Offer::Text("text/plain;charset=utf-8".to_owned())
        );
    }

    #[test]
    fn a_png_is_preferred_then_any_bitmap() {
        assert_eq!(
            offered(&["text/html", "image/bmp", "image/jpeg", "image/png"]),
            picture("image/png")
        );
        assert_eq!(
            offered(&["image/svg+xml", "image/avif"]),
            picture("image/avif")
        );
        assert_eq!(offered(&["image/svg+xml", "text/html"]), Offer::Nothing);
        assert_eq!(offered(&[]), Offer::Nothing);
    }
}
