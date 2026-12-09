pub(super) const MENTION_WORDS: [&str; 3] = ["here", "channel", "everyone"];

pub(in crate::slack) trait Names {
    fn person(&self, id: &str) -> Option<String>;
    fn channel(&self, id: &str) -> Option<String>;
    fn custom(&self, name: &str) -> bool;
}
