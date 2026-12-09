use std::env;
use std::fmt::Write;
use std::path::PathBuf;

use crate::util::xdg;

const DEFAULT_DATA_DIRS: &str = "/usr/local/share:/usr/share";

#[must_use]
pub(crate) fn current_desktops() -> Vec<String> {
    env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|desktop| !desktop.is_empty())
        .map(String::from)
        .collect()
}

#[must_use]
pub(crate) fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![xdg::data()];
    let data = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_DATA_DIRS.into());
    dirs.extend(
        data.split(':')
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from),
    );
    dirs
}

#[must_use]
pub(crate) fn languages() -> Vec<String> {
    let get = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    let value = get("LANGUAGE")
        .or_else(|| get("LC_ALL"))
        .or_else(|| get("LC_MESSAGES"))
        .or_else(|| get("LANG"));
    let mut out = Vec::new();
    for locale in value
        .unwrap_or_default()
        .split(':')
        .filter(|locale| !locale.is_empty())
    {
        for variant in variants(locale) {
            if !out.contains(&variant) {
                out.push(variant);
            }
        }
    }
    if !out.iter().any(|lang| lang == "C") {
        out.push("C".into());
    }
    out
}

pub(super) fn variants(locale: &str) -> Vec<String> {
    let (rest, modifier) = match locale.split_once('@') {
        Some((rest, modifier)) => (rest, Some(modifier)),
        None => (locale, None),
    };
    let (rest, codeset) = match rest.split_once('.') {
        Some((rest, codeset)) => (rest, Some(codeset)),
        None => (rest, None),
    };
    let (lang, territory) = match rest.split_once('_') {
        Some((lang, territory)) => (lang, Some(territory)),
        None => (rest, None),
    };
    let modifiers = if modifier.is_some() {
        vec![modifier, None]
    } else {
        vec![None]
    };
    let mut out = Vec::new();
    for modifier in modifiers {
        for territory in [territory, None] {
            for codeset in [codeset, None] {
                let mut variant = lang.to_string();
                if let Some(territory) = territory {
                    write!(variant, "_{territory}").expect("writing to a String never fails");
                }
                if let Some(codeset) = codeset {
                    write!(variant, ".{codeset}").expect("writing to a String never fails");
                }
                if let Some(modifier) = modifier {
                    write!(variant, "@{modifier}").expect("writing to a String never fails");
                }
                if !out.contains(&variant) {
                    out.push(variant);
                }
            }
        }
    }
    out
}

#[must_use]
pub(crate) fn path_dirs() -> Vec<PathBuf> {
    env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default()
}
