use std::collections::HashSet;

use crate::scan::Survey;

const OURS: [&str; 7] = [
    "mars-efi",
    "mars-boot",
    "mars-installing",
    "mars-root",
    "MARS-EFI",
    "MARS-BOOT",
    "MARS-ROOT",
];

pub(super) fn survey_specs(survey: &Survey) -> Vec<&str> {
    survey
        .disks
        .iter()
        .flat_map(|disk| &disk.parts)
        .filter_map(|part| part.root.as_ref())
        .flat_map(|root| root.specs.iter().map(String::as_str))
        .collect()
}

pub(super) fn collides(spec: &str) -> bool {
    let value = spec.rsplit_once('=').map_or_else(
        || spec.rsplit('/').next().unwrap_or(spec),
        |(_, value)| value,
    );
    OURS.iter().any(|name| name.eq_ignore_ascii_case(value))
}

pub(super) fn name_collision(survey: &Survey) -> bool {
    survey_specs(survey).into_iter().any(collides)
}

pub(super) fn numbers_named(survey: &Survey, disk_path: &str) -> HashSet<u32> {
    let base = disk_path.trim_start_matches("/dev/");
    let separator = if base.ends_with(|c: char| c.is_ascii_digit()) {
        "p"
    } else {
        ""
    };
    let prefix = format!("/dev/{base}{separator}");
    survey_specs(survey)
        .into_iter()
        .filter_map(|spec| spec.strip_prefix(&prefix)?.parse().ok())
        .collect()
}
