const ADDRESS_PREFIX: &str = "0x";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Minimized {
    oldest_first: Vec<String>,
}

impl Minimized {
    #[must_use]
    pub(super) fn listed(answer: &str) -> Minimized {
        Minimized {
            oldest_first: answer
                .lines()
                .map(str::trim)
                .filter(|line| line.strip_prefix(ADDRESS_PREFIX).is_some_and(is_hex))
                .map(str::to_string)
                .collect(),
        }
    }

    pub(super) fn set(&mut self, address: &str, minimized: bool) {
        self.oldest_first.retain(|known| known != address);
        if minimized {
            self.oldest_first.push(address.to_string());
        }
    }

    #[must_use]
    pub(super) fn contains(&self, address: &str) -> bool {
        self.oldest_first.iter().any(|known| known == address)
    }

    #[must_use]
    pub(super) fn recency(&self, address: &str) -> Option<usize> {
        self.oldest_first.iter().position(|known| known == address)
    }
}

#[must_use]
pub(super) fn address_of_hex(hex: &str) -> Option<String> {
    is_hex(hex).then(|| format!("{ADDRESS_PREFIX}{hex}"))
}

fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plugins_list_is_read_oldest_first_and_anything_else_is_nothing_minimized() {
        let listed = Minimized::listed("0x55aa\n0x55bb\n");
        assert_eq!(listed.recency("0x55aa"), Some(0));
        assert_eq!(listed.recency("0x55bb"), Some(1));
        assert_eq!(
            Minimized::listed("error: attempt to index a nil value"),
            Minimized::default()
        );
        assert_eq!(Minimized::listed(""), Minimized::default());
    }

    #[test]
    fn minimizing_again_makes_a_window_the_newest_and_bringing_it_back_forgets_it() {
        let mut minimized = Minimized::listed("0xa\n0xb");
        minimized.set("0xa", true);
        assert_eq!(minimized.recency("0xa"), Some(1));
        minimized.set("0xb", false);
        assert!(!minimized.contains("0xb"));
        assert_eq!(minimized.recency("0xa"), Some(0));
    }
}
