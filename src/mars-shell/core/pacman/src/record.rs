use crate::Relation;
use crate::desc::sections;

const AS_A_DEPENDENCY: &str = "1";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub version: String,
    pub bytes: u64,
    pub is_dependency: bool,
    pub needs: Vec<String>,
    pub provides: Vec<String>,
}

impl Record {
    #[must_use]
    pub fn of(desc: &str) -> Record {
        let mut record = Record::default();
        for section in sections(desc) {
            match section.key {
                "NAME" => record.name = section.value.to_string(),
                "VERSION" => record.version = section.value.to_string(),
                "SIZE" => record.bytes = section.number().unwrap_or_default(),
                "REASON" => record.is_dependency = section.value == AS_A_DEPENDENCY,
                "DEPENDS" => record.needs = names(section.value),
                "PROVIDES" => record.provides = names(section.value),
                _ => {}
            }
        }
        record
    }

    pub fn answers_to(&self) -> impl Iterator<Item = &str> {
        self.provides.iter().chain([&self.name]).map(String::as_str)
    }
}

fn names(list: &str) -> Vec<String> {
    list.lines()
        .map(|line| Relation::of(line).name.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_says_what_a_package_is_needs_and_stands_for() {
        let record = Record::of(
            "%NAME%\nsound\n\n%VERSION%\n1:2-1\n\n%REASON%\n1\n\n%SIZE%\n20\n\n\
             %DEPENDS%\nshell>=2\nbase\n\n%PROVIDES%\nlibsound.so=1-64\n\n",
        );
        assert_eq!(record.version, "1:2-1");
        assert_eq!(record.bytes, 20);
        assert!(record.is_dependency);
        assert_eq!(record.needs, ["shell", "base"]);
        let names: Vec<&str> = record.answers_to().collect();
        assert_eq!(names, ["libsound.so", "sound"]);
        assert!(!Record::of("%NAME%\neditor\n\n").is_dependency);
    }
}
