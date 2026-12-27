use thiserror::Error;

#[derive(Debug, Error)]
#[error("its %{field}% is missing or not valid")]
pub struct DamagedDesc {
    field: String,
}

#[must_use]
pub fn missing(field: &str) -> DamagedDesc {
    DamagedDesc {
        field: field.to_owned(),
    }
}

pub struct Section<'desc> {
    pub key: &'desc str,
    pub value: &'desc str,
}

impl Section<'_> {
    pub fn number(&self) -> Result<u64, DamagedDesc> {
        self.value.parse().map_err(|_| missing(self.key))
    }
}

#[must_use]
pub fn sections(desc: &str) -> Sections<'_> {
    Sections { rest: desc }
}

pub struct Sections<'desc> {
    rest: &'desc str,
}

impl<'desc> Iterator for Sections<'desc> {
    type Item = Section<'desc>;

    fn next(&mut self) -> Option<Section<'desc>> {
        while !self.rest.is_empty() {
            let (line, after) = self.rest.split_once('\n').unwrap_or((self.rest, ""));
            self.rest = after;
            let Some(key) = line
                .strip_prefix('%')
                .and_then(|line| line.strip_suffix('%'))
            else {
                continue;
            };
            let (value, after) = self.rest.split_at(value_length(self.rest));
            self.rest = after;
            return Some(Section {
                key,
                value: value.trim_end_matches('\n'),
            });
        }
        None
    }
}

fn value_length(text: &str) -> usize {
    text.split_inclusive('\n')
        .take_while(|line| !line.trim_end().is_empty())
        .map(str::len)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACL_DESC: &str = "%FILENAME%\nacl-2.4.0-1-x86_64.pkg.tar.zst\n\n%NAME%\nacl\n\n\
        %VERSION%\n2.4.0-1\n\n%CSIZE%\n150821\n\n%PROVIDES%\nlibacl.so=1-64\n\n\
        %DEPENDS%\nglibc\nattr\n\n%EMPTY%\n\n%BUILDDATE%\n1782738989\n";

    fn section<'desc>(desc: &'desc str, key: &str) -> Option<Section<'desc>> {
        sections(desc).find(|section| section.key == key)
    }

    #[test]
    fn reads_single_and_list_values() {
        assert_eq!(section(ACL_DESC, "NAME").map(|s| s.value), Some("acl"));
        assert_eq!(
            section(ACL_DESC, "VERSION").map(|s| s.value),
            Some("2.4.0-1")
        );
        let depends: Vec<&str> = section(ACL_DESC, "DEPENDS")
            .unwrap()
            .value
            .lines()
            .collect();
        assert_eq!(depends, ["glibc", "attr"]);
    }

    #[test]
    fn an_empty_section_does_not_swallow_the_next() {
        assert_eq!(section(ACL_DESC, "EMPTY").map(|s| s.value), Some(""));
        assert_eq!(
            section(ACL_DESC, "BUILDDATE").map(|s| s.value),
            Some("1782738989")
        );
    }

    #[test]
    fn numbers_and_bad_numbers() {
        assert_eq!(
            section(ACL_DESC, "CSIZE").unwrap().number().unwrap(),
            150_821
        );
        assert!(section(ACL_DESC, "NAME").unwrap().number().is_err());
    }
}
