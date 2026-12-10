use std::path::Path;

use thiserror::Error;

use super::file_uri;
use super::shell_words::shell_argv;

const FIELD_MARK: char = '%';
const ICON_OPTION: &str = "--icon";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ExecError {
    #[error("its Exec line is empty or has an open quote")]
    Unreadable,
    #[error("its Exec line has %{0} inside an argument")]
    FieldInsideArgument(char),
    #[error("it doesn't open files")]
    TakesNoFiles,
}

#[derive(Clone, Copy, Debug)]
pub struct EntryFields<'entry> {
    pub name: &'entry str,
    pub icon: Option<&'entry str>,
    pub file: &'entry Path,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileField {
    One,
    Many,
}

pub fn command_lines(
    exec: &str,
    fields: EntryFields<'_>,
    files: &[String],
) -> Result<Vec<Vec<String>>, ExecError> {
    let words = shell_argv(exec).ok_or(ExecError::Unreadable)?;
    match file_field(&words) {
        None if !files.is_empty() => Err(ExecError::TakesNoFiles),
        Some(FileField::One) if files.len() > 1 => files
            .iter()
            .map(|file| expanded(&words, fields, std::slice::from_ref(file)))
            .collect(),
        _ => Ok(vec![expanded(&words, fields, files)?]),
    }
}

fn file_field(words: &[String]) -> Option<FileField> {
    words
        .iter()
        .flat_map(|word| field_codes(word))
        .find_map(|code| match code {
            'f' | 'u' => Some(FileField::One),
            'F' | 'U' => Some(FileField::Many),
            _ => None,
        })
}

fn field_codes(word: &str) -> Vec<char> {
    let mut codes = Vec::new();
    let mut chars = word.chars();
    while let Some(character) = chars.next() {
        if character == FIELD_MARK
            && let Some(code) = chars.next()
        {
            codes.push(code);
        }
    }
    codes
}

fn expanded(
    words: &[String],
    fields: EntryFields<'_>,
    files: &[String],
) -> Result<Vec<String>, ExecError> {
    let mut argv = Vec::new();
    for word in words {
        match word.as_str() {
            "%F" => argv.extend(files.iter().cloned()),
            "%U" => argv.extend(files.iter().map(|file| uri_of(file))),
            "%i" => {
                if let Some(icon) = fields.icon {
                    argv.extend([ICON_OPTION.to_string(), icon.to_string()]);
                }
            }
            _ => {
                let argument = expanded_word(word, fields, files.first())?;
                if !argument.is_empty() || word.is_empty() {
                    argv.push(argument);
                }
            }
        }
    }
    Ok(argv)
}

fn expanded_word(
    word: &str,
    fields: EntryFields<'_>,
    file: Option<&String>,
) -> Result<String, ExecError> {
    let mut argument = String::new();
    let mut chars = word.chars();
    while let Some(character) = chars.next() {
        if character != FIELD_MARK {
            argument.push(character);
            continue;
        }
        match chars.next() {
            Some(FIELD_MARK) => argument.push(FIELD_MARK),
            Some('f') => argument.push_str(file.map_or("", String::as_str)),
            Some('u') => argument.push_str(&file.map(|file| uri_of(file)).unwrap_or_default()),
            Some('c') => argument.push_str(fields.name),
            Some('k') => argument.push_str(&fields.file.to_string_lossy()),
            Some(code @ ('F' | 'U' | 'i')) => return Err(ExecError::FieldInsideArgument(code)),
            Some(_) | None => {}
        }
    }
    Ok(argument)
}

#[must_use]
pub fn uri_of(file: &str) -> String {
    if file.starts_with('/') {
        file_uri::uri_of_path(Path::new(file))
    } else {
        file.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> EntryFields<'static> {
        EntryFields {
            name: "Text Editor",
            icon: Some("org.gnome.TextEditor"),
            file: Path::new("/usr/share/applications/org.gnome.TextEditor.desktop"),
        }
    }

    fn lines(exec: &str, files: &[&str]) -> Result<Vec<Vec<String>>, ExecError> {
        let files: Vec<String> = files.iter().map(ToString::to_string).collect();
        command_lines(exec, fields(), &files)
    }

    fn one(exec: &str, files: &[&str]) -> Vec<String> {
        let mut lines = lines(exec, files).unwrap();
        assert_eq!(lines.len(), 1, "{exec}");
        lines.remove(0)
    }

    #[test]
    fn many_file_fields_take_every_file_in_one_start() {
        assert_eq!(one("edit %F", &["/a b", "/c"]), ["edit", "/a b", "/c"]);
        assert_eq!(
            one("open --new %U", &["/a b", "https://x.org/?q"]),
            ["open", "--new", "file:///a%20b", "https://x.org/?q"]
        );
        assert_eq!(one("edit %F", &[]), ["edit"]);
    }

    #[test]
    fn one_file_fields_start_once_per_file() {
        assert_eq!(
            lines("view %f", &["/a", "/b"]).unwrap(),
            [["view", "/a"], ["view", "/b"]]
        );
        assert_eq!(one("view --file=%f", &["/a"]), ["view", "--file=/a"]);
        assert_eq!(one("play %u", &["/a b"]), ["play", "file:///a%20b"]);
        assert_eq!(one("view %f --then", &[]), ["view", "--then"]);
    }

    #[test]
    fn entry_fields_name_the_entry() {
        assert_eq!(
            one("edit %i --title %c %k", &[]),
            [
                "edit",
                "--icon",
                "org.gnome.TextEditor",
                "--title",
                "Text Editor",
                "/usr/share/applications/org.gnome.TextEditor.desktop"
            ]
        );
        let no_icon = EntryFields {
            icon: None,
            ..fields()
        };
        assert_eq!(command_lines("edit %i", no_icon, &[]).unwrap(), [["edit"]]);
    }

    #[test]
    fn percent_signs_quotes_and_old_fields() {
        assert_eq!(one("printf 100%%", &[]), ["printf", "100%"]);
        assert_eq!(one("run %d %D %n %N %v %m x", &[]), ["run", "x"]);
        assert_eq!(
            one(r#"sh -c "echo \"a b\" \$HOME" ''"#, &[]),
            ["sh", "-c", r#"echo "a b" $HOME"#, ""]
        );
        assert_eq!(one("a\\ b c", &[]), ["a b", "c"]);
    }

    #[test]
    fn exec_lines_that_cant_start_are_refused() {
        assert_eq!(lines("", &[]), Err(ExecError::Unreadable));
        assert_eq!(lines("edit \"open", &[]), Err(ExecError::Unreadable));
        assert_eq!(
            lines("edit --files=%F", &["/a"]),
            Err(ExecError::FieldInsideArgument('F'))
        );
        assert_eq!(lines("calculator", &["/a"]), Err(ExecError::TakesNoFiles));
    }
}
