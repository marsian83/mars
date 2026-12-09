pub(crate) fn unmarked_emoji(emoji: &str) -> String {
    emoji.chars().filter(|&c| c != '\u{fe0f}').collect()
}

pub(crate) fn reactors_by_emoji(
    pairs: impl IntoIterator<Item = (String, String)>,
) -> Vec<(String, Vec<String>)> {
    let mut by_emoji: Vec<(String, Vec<String>)> = Vec::new();
    for (emoji, name) in pairs {
        match by_emoji.iter_mut().find(|(shown, _)| *shown == emoji) {
            Some((_, names)) => names.push(name),
            None => by_emoji.push((emoji, vec![name])),
        }
    }
    by_emoji
}
