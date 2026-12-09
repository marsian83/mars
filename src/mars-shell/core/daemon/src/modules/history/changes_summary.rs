const MOST_NAMED: usize = 2;
const NEW_KERNEL: &str = "a new kernel";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change<'entry> {
    Brought(&'entry str),
    Removed(&'entry str),
}

impl<'entry> Change<'entry> {
    #[must_use]
    pub(super) fn parse(entry: &'entry str) -> Option<Change<'entry>> {
        if let Some(name) = entry.strip_prefix('-') {
            return (!name.is_empty()).then_some(Change::Removed(name));
        }
        let (name, _old) = entry.split_once('\t')?;
        (!name.is_empty()).then_some(Change::Brought(name))
    }

    #[must_use]
    pub(super) fn name(self) -> &'entry str {
        match self {
            Change::Brought(name) | Change::Removed(name) => name,
        }
    }
}

pub(super) struct Naming<'a> {
    pub(super) kernels: &'a [String],
    pub(super) app_name: &'a dyn Fn(&str) -> Option<String>,
}

impl Naming<'_> {
    fn is_kernel(&self, package: &str) -> bool {
        self.kernels.iter().any(|kernel| kernel == package)
    }
}

#[must_use]
pub(super) fn changes_summary(entries: &[String], naming: &Naming) -> String {
    let changes: Vec<Change> = entries
        .iter()
        .filter_map(|entry| Change::parse(entry))
        .collect();
    let named = named_changes(&changes, naming);
    let count = match changes.len() {
        0 => return String::new(),
        1 => "1 change".to_string(),
        many => format!("{many} changes"),
    };
    if named.len() == changes.len() {
        format!("{count}: {}", joined(&named))
    } else {
        format!("{count}, including {}", joined(&named))
    }
}

#[must_use]
pub(super) fn named_summary(entries: &[String], naming: &Naming) -> String {
    let changes: Vec<Change> = entries
        .iter()
        .filter_map(|entry| Change::parse(entry))
        .collect();
    joined(&named_changes(&changes, naming))
}

fn named_changes(changes: &[Change], naming: &Naming) -> Vec<String> {
    let mut named: Vec<String> = Vec::new();
    let new_kernel = changes
        .iter()
        .copied()
        .any(|change| matches!(change, Change::Brought(name) if naming.is_kernel(name)));
    if new_kernel {
        named.push(NEW_KERNEL.to_string());
    }
    let apps = changes.iter().copied().filter_map(|change| match change {
        Change::Brought(name) if !naming.is_kernel(name) => (naming.app_name)(name),
        Change::Brought(_) | Change::Removed(_) => None,
    });
    for app in apps {
        if named.len() == MOST_NAMED {
            return named;
        }
        if !named.contains(&app) {
            named.push(app);
        }
    }
    if named.is_empty() {
        let packages = changes.iter().map(|change| change.name().to_string());
        named.extend(packages.take(MOST_NAMED));
    }
    named
}

fn joined(named: &[String]) -> String {
    match named.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}
