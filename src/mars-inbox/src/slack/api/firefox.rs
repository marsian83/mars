const FIREFOX: u32 = 144;

pub(in crate::slack) fn user_agent(application_ini: &str) -> String {
    let mut in_gecko = false;
    let mut major = None;
    for line in application_ini.lines().map(str::trim) {
        if line.starts_with('[') {
            in_gecko = line == "[Gecko]";
        } else if in_gecko
            && let Some(version) = line
                .strip_prefix("MinVersion=")
                .or_else(|| line.strip_prefix("MaxVersion="))
        {
            major = major.or_else(|| {
                version
                    .split('.')
                    .next()
                    .and_then(|n| n.parse::<u32>().ok())
            });
        }
    }
    let major = major.unwrap_or(FIREFOX);
    format!("Mozilla/5.0 (X11; Linux x86_64; rv:{major}.0) Gecko/20100101 Firefox/{major}.0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_agent_is_zens_firefox() {
        let ini = "[App]\nVendor=Zen\nVersion=1.17.3b\n\n[Gecko]\nMinVersion=146.0.1\nMaxVersion=146.0.1\n";
        assert_eq!(
            user_agent(ini),
            "Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0"
        );
        assert!(user_agent("").contains(&format!("Firefox/{FIREFOX}.0")));
    }
}
