fn introduces_quote(line: &str) -> bool {
    let line = line.trim();
    let says = |start: &str, ends: &[&str]| {
        line.starts_with(start) && ends.iter().any(|end| line.ends_with(end))
    };
    says("On ", &["wrote:"])
        || says("Am ", &["schrieb:"])
        || (line.starts_with("Am ") && line.contains(" schrieb ") && line.ends_with(':'))
        || says("Le ", &["a écrit :", "a écrit:"])
        || says("El ", &["escribió:"])
        || says("Il ", &["ha scritto:"])
        || (line.starts_with("Op ") && line.contains(" schreef ") && line.ends_with(':'))
        || says("Em ", &["escreveu:"])
}

fn quoted(line: &str) -> bool {
    line.trim_start().starts_with('>')
}

fn forwards(line: &str) -> bool {
    let line = line.trim();
    (line.starts_with("-----") && line.contains("Forwarded message"))
        || line == "Begin forwarded message:"
}

pub(super) fn text_cut(text: &str) -> Option<usize> {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        lines.push((at, line.trim_end_matches(['\r', '\n'])));
        at += line.len();
    }
    let blank = |line: &str| line.trim().is_empty();
    for (index, (start, line)) in lines.iter().enumerate() {
        let next = lines.get(index + 1).map_or("", |(_, next)| next);
        let joined = format!("{} {}", line.trim(), next.trim());
        let attribution = if introduces_quote(line) {
            Some(index + 1)
        } else if line.trim_start().starts_with("On ") && introduces_quote(&joined) {
            Some(index + 2)
        } else {
            None
        };
        if let Some(after) = attribution {
            let first_quoted = lines[after.min(lines.len())..]
                .iter()
                .position(|(_, line)| !blank(line));
            let Some(first) = first_quoted.map(|skip| after + skip) else {
                continue;
            };
            if !quoted(lines[first].1) {
                continue;
            }
            let run_end = lines[first..]
                .iter()
                .position(|(_, line)| !quoted(line) && !blank(line))
                .map_or(lines.len(), |n| first + n);
            let after_run = &lines[run_end..];
            let signature = after_run
                .first()
                .is_some_and(|(_, line)| line.trim_end() == "--" || *line == "-- ");
            if !after_run.is_empty() && !signature {
                return None;
            }
            return above_has_words(&lines, index).then_some(*start);
        }
        if line.trim_start().starts_with("-----") && line.contains("Original Message")
            || forwards(line)
        {
            return above_has_words(&lines, index).then_some(*start);
        }
        if line.starts_with("From:") && outlook_header(&lines[index..]) {
            let ruled = index.checked_sub(1).filter(|before| {
                let ruler = lines[*before].1.trim();
                ruler.len() >= 10 && ruler.chars().all(|c| c == '_' || c == '-')
            });
            let cut = ruled.unwrap_or(index);
            return above_has_words(&lines, cut).then_some(lines[cut].0);
        }
    }
    None
}

fn outlook_header(lines: &[(usize, &str)]) -> bool {
    let near: Vec<&str> = lines
        .iter()
        .take(6)
        .map(|(_, line)| line.trim_start())
        .collect();
    near.iter()
        .any(|line| line.starts_with("Sent:") || line.starts_with("Date:"))
        && near
            .iter()
            .any(|line| line.starts_with("To:") || line.starts_with("Subject:"))
}

fn above_has_words(lines: &[(usize, &str)], before: usize) -> bool {
    lines[..before]
        .iter()
        .any(|(_, line)| !line.trim().is_empty())
}
