const PROJECT_FORGES: [&str; 6] = [
    "github.com",
    "gitlab.com",
    "codeberg.org",
    "bitbucket.org",
    "sr.ht",
    "invent.kde.org",
];
const SHARED_HOSTS: [&str; 5] = [
    "github.com",
    "gitlab.com",
    "codeberg.org",
    "sourceforge.net",
    "invent.kde.org",
];
const PROJECT_PAGES_HOST: &str = ".github.io";
const INDEX_PAGES: [&str; 3] = ["/index.html", "/index.htm", "/index.php"];
const SCHEME_END: &str = "://";

#[must_use]
pub fn normalized_homepage(url: &str) -> String {
    let lowered = url.to_lowercase();
    let address = short_homepage(&lowered);
    let address = address.strip_suffix(".git").unwrap_or(address);
    let address = INDEX_PAGES
        .iter()
        .find_map(|page| address.strip_suffix(page))
        .unwrap_or(address);
    if let Some(project) = forge_project(address) {
        return project;
    }
    address.trim_end_matches('/').to_owned()
}

#[must_use]
pub fn short_homepage(url: &str) -> &str {
    let address = without_scheme(url.trim());
    let without_www = address.strip_prefix("www.").unwrap_or(address);
    before(before(without_www, '#'), '?').trim_end_matches('/')
}

#[must_use]
pub fn is_generic_homepage(normalized: &str) -> bool {
    let (host, path) = match normalized.split_once('/') {
        Some((host, path)) => (host, Some(path)),
        None => (normalized, None),
    };
    let one_segment_at_most = path.is_none_or(|path| !path.is_empty() && !path.contains('/'));
    normalized.is_empty() || (is_shared_host(host) && one_segment_at_most)
}

fn is_shared_host(host: &str) -> bool {
    let project_pages = host.strip_suffix(PROJECT_PAGES_HOST).is_some_and(|user| {
        !user.is_empty()
            && user
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    });
    SHARED_HOSTS.contains(&host) || project_pages
}

fn without_scheme(url: &str) -> &str {
    match url.split_once(SCHEME_END) {
        Some((scheme, rest))
            if !scheme.is_empty() && scheme.bytes().all(|byte| byte.is_ascii_alphabetic()) =>
        {
            rest
        }
        _ => url,
    }
}

fn before(text: &str, mark: char) -> &str {
    text.split_once(mark).map_or(text, |(head, _)| head)
}

fn forge_project(address: &str) -> Option<String> {
    let mut segments = address.split('/');
    let host = segments.next()?;
    let owner = segments.next().filter(|owner| !owner.is_empty())?;
    let project = segments.next().filter(|project| !project.is_empty())?;
    PROJECT_FORGES
        .contains(&host)
        .then(|| format!("{host}/{owner}/{project}"))
}
