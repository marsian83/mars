use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};

use super::note::Note;

const WORKS_FOR: Duration = Duration::from_mins(10);

static FOR_A_SITE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|\s)@([a-z0-9.-]+\.[a-z]{2,}) #([a-z0-9]{4,10})\b")
        .expect("the pattern is valid")
});

#[derive(Clone, Debug, PartialEq)]
struct Code {
    letters: String,
    domain: Option<String>,
    app: String,
    from: String,
    posted_epoch_s: f64,
}

#[derive(Default)]
pub(super) struct LatestCode {
    known: Option<(Code, Instant)>,
}

fn code_in(note: &Note) -> Option<Code> {
    let for_a_site = FOR_A_SITE.captures(&note.body_as_sent);
    let (letters, domain) = match &for_a_site {
        Some(said) => (said[2].to_string(), Some(said[1].to_lowercase())),
        None => (note.code.clone()?, None),
    };
    Some(Code {
        letters,
        domain,
        app: note.app.clone(),
        from: note.summary.clone(),
        posted_epoch_s: note.posted_epoch_s,
    })
}

impl LatestCode {
    pub(super) fn heard(&mut self, note: &Note, now_epoch_s: f64, now: Instant) {
        if note.origin.sender().is_none() {
            return;
        }
        let Some(code) = code_in(note) else {
            return;
        };
        let age =
            Duration::try_from_secs_f64(now_epoch_s - code.posted_epoch_s).unwrap_or_default();
        let told_already = self.known.as_ref().is_some_and(|(known, _)| {
            known.letters == code.letters || known.posted_epoch_s > code.posted_epoch_s
        });
        if let Some(left) = WORKS_FOR.checked_sub(age).filter(|left| !left.is_zero())
            && !told_already
        {
            self.known = Some((code, now + left));
        }
    }

    #[must_use]
    pub(super) fn ends_at(&self) -> Option<Instant> {
        self.known.as_ref().map(|(_, ends_at)| *ends_at)
    }

    pub(super) fn forget_an_old_one(&mut self, now: Instant) {
        if self.ends_at().is_some_and(|at| at <= now) {
            self.known = None;
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "an epoch in ms is far inside an i64"
    )]
    #[must_use]
    pub(super) fn json(&self, others_see_the_screen: bool) -> Value {
        let Some((known, _)) = &self.known else {
            return json!({"code": null});
        };
        json!({
            "code": known.letters,
            "domain": known.domain,
            "app": known.app,
            "from": known.from,
            "ts": (known.posted_epoch_s * 1000.0) as i64,
            "hidden": others_see_the_screen,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::note::NORMAL;
    use super::super::tests::note;
    use super::*;

    const NOW: f64 = 1_800_000_000.0;

    fn saying(body: &str, code: Option<&str>, posted_epoch_s: f64) -> Note {
        let mut said = note(1, NORMAL);
        said.body_as_sent = body.into();
        said.code = code.map(String::from);
        said.posted_epoch_s = posted_epoch_s;
        said
    }

    fn code_of(latest: &LatestCode) -> Value {
        latest.json(false)["code"].clone()
    }

    #[test]
    fn the_newest_code_is_kept_until_it_no_longer_works() {
        let t0 = Instant::now();
        let mut latest = LatestCode::default();
        latest.heard(&saying("", Some("111111"), NOW - 60.0), NOW, t0);
        assert_eq!(code_of(&latest), "111111");
        latest.heard(&saying("", Some("222222"), NOW), NOW, t0);
        latest.heard(&saying("", Some("111111"), NOW - 60.0), NOW, t0);
        latest.heard(&saying("nothing", None, NOW), NOW, t0);
        latest.heard(&saying("", Some("222222"), NOW + 60.0), NOW + 60.0, t0);
        assert_eq!(code_of(&latest), "222222");
        assert_eq!(latest.ends_at(), Some(t0 + WORKS_FOR));
        latest.forget_an_old_one(t0 + WORKS_FOR);
        assert_eq!(code_of(&latest), Value::Null);
    }

    #[test]
    fn one_the_phone_tells_of_again_much_later_is_no_code_any_more() {
        let mut latest = LatestCode::default();
        latest.heard(
            &saying("", Some("111111"), NOW - 3600.0),
            NOW,
            Instant::now(),
        );
        assert_eq!(code_of(&latest), Value::Null);
    }

    #[test]
    fn a_message_can_say_which_site_its_code_is_for() {
        let mut latest = LatestCode::default();
        let body = "747723 is your code.\n\n@Example.com #747723";
        latest.heard(&saying(body, Some("747723"), NOW), NOW, Instant::now());
        assert_eq!(latest.json(false)["domain"], "example.com");
        let address = "write to me@example.com #747724";
        latest.heard(&saying(address, Some("1234"), NOW), NOW, Instant::now());
        assert_eq!(latest.json(false)["domain"], Value::Null);
        assert_eq!(code_of(&latest), "1234");
    }
}
