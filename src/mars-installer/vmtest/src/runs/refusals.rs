use std::collections::BTreeMap;

use mars_install_proto::Availability;
use mars_install_proto::Machine as ScannedMachine;
use mars_install_proto::Refusal;

use super::plan_request::scanned_disk;
use crate::findings::Findings;
use crate::matrix::ExpectedRefusal;
use crate::matrix::RefusedOption;

pub(crate) fn check(
    scanned: &ScannedMachine,
    expected: &[ExpectedRefusal],
    paths: &BTreeMap<String, String>,
    findings: &mut Findings,
) {
    for refusal in expected {
        let disk = match scanned_disk(scanned, paths, &refusal.disk) {
            Ok(disk) => disk,
            Err(error) => {
                findings.note(format!("{error:#}"));
                continue;
            }
        };
        let what = format!("disk {} {:?}", refusal.disk, refusal.option);
        match refusal.option {
            RefusedOption::Whole => match &disk.whole {
                Availability::Refused { why } => {
                    findings.expect_equal(
                        &format!("{what} refusal"),
                        refusal.code.as_str(),
                        code(why).as_str(),
                    );
                }
                Availability::Available => findings.note(format!(
                    "{what} is offered, expected refused with {}",
                    refusal.code
                )),
            },
            RefusedOption::Beside => {
                let mut codes = Vec::new();
                for option in &disk.beside {
                    match &option.availability {
                        Availability::Refused { why } => codes.push(code(why)),
                        Availability::Available => {
                            findings.note(format!("{what}: {:?} is offered", option.kind));
                        }
                    }
                }
                if !codes.contains(&refusal.code) {
                    findings.note(format!(
                        "{what} refused with {codes:?}, expected {}",
                        refusal.code
                    ));
                }
            }
        }
    }
}

fn code(why: &Refusal) -> String {
    let wire = serde_json::to_value(why).expect("a refusal serialises");
    wire["code"].as_str().unwrap_or_default().to_owned()
}
