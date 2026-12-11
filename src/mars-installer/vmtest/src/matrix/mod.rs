mod case;
mod cut_case;
mod firmware_boot;
mod fixture_spec;
mod graphics_case;
mod machine_options;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::Context;
use serde::Deserialize;
use serde_json::Value;

pub(crate) use case::Case;
pub(crate) use case::ExpectedInstall;
pub(crate) use case::ExpectedRefusal;
pub(crate) use case::ExpectedRequestRefusal;
pub(crate) use case::FirmwareOutcome;
pub(crate) use case::PlanRequest;
pub(crate) use case::PlanShape;
pub(crate) use case::RefusedOption;
pub(crate) use case::ScanOnly;
pub(crate) use cut_case::BootsAfterCut;
pub(crate) use cut_case::CutCase;
pub(crate) use cut_case::CutPoint;
pub(crate) use firmware_boot::FirmwareBoot;
pub(crate) use firmware_boot::FirmwareKeys;
pub(crate) use firmware_boot::MenuStep;
pub(crate) use firmware_boot::ReleaseInstall;
pub(crate) use firmware_boot::Stick;
pub(crate) use firmware_boot::Tamper;
pub(crate) use fixture_spec::Bus;
pub(crate) use fixture_spec::DiskSpec;
pub(crate) use fixture_spec::FirmwareKind;
pub(crate) use fixture_spec::FixtureSpec;
pub(crate) use graphics_case::GraphicsCase;
pub(crate) use machine_options::Graphics;
pub(crate) use machine_options::MachineOptions;
pub(crate) use machine_options::Medium;

const MATRIX_FILE: &str = "matrix.toml";
const FIXTURES_FILE: &str = "fixtures/fixtures.toml";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Matrix {
    pub(crate) defaults: Defaults,
    #[serde(default, rename = "case")]
    pub(crate) cases: Vec<Case>,
    #[serde(default, rename = "cut")]
    pub(crate) cuts: Vec<CutCase>,
    #[serde(default)]
    pub(crate) graphics: Vec<GraphicsCase>,
    #[serde(default, rename = "firmware_boot")]
    pub(crate) firmware_boots: Vec<FirmwareBoot>,
    #[serde(skip)]
    pub(crate) fixtures: BTreeMap<String, FixtureSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Defaults {
    pub(crate) answers: Vec<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureFile {
    #[serde(rename = "fixture")]
    fixtures: BTreeMap<String, FixtureSpec>,
}

impl Matrix {
    pub(crate) fn load(source: &Path) -> anyhow::Result<Self> {
        let mut matrix: Self = read_toml(&source.join(MATRIX_FILE))?;
        let fixtures: FixtureFile = read_toml(&source.join(FIXTURES_FILE))?;
        matrix.fixtures = fixtures.fixtures;
        matrix.validate()?;
        Ok(matrix)
    }

    pub(crate) fn case(&self, name: &str) -> Option<&Case> {
        self.cases.iter().find(|case| case.name == name)
    }

    pub(crate) fn fixture(&self, name: &str) -> anyhow::Result<&FixtureSpec> {
        self.fixtures
            .get(name)
            .with_context(|| format!("no fixture {name} in {FIXTURES_FILE}"))
    }

    pub(crate) fn answers_for(&self, case: &Case) -> Vec<Value> {
        let overridden: Vec<&Value> = case.answers.iter().map(|answer| &answer["kind"]).collect();
        self.defaults
            .answers
            .iter()
            .filter(|answer| !overridden.contains(&&answer["kind"]))
            .chain(&case.answers)
            .cloned()
            .collect()
    }

    fn validate(&self) -> anyhow::Result<()> {
        self.validate_names()?;
        for case in &self.cases {
            self.validate_case(case)?;
        }
        for boot in &self.firmware_boots {
            self.fixture(&boot.fixture)?;
            boot.validate()?;
        }
        for cut in &self.cuts {
            self.validate_cut(cut)?;
        }
        Ok(())
    }

    fn validate_names(&self) -> anyhow::Result<()> {
        let mut names = BTreeSet::new();
        let all_names = self
            .cases
            .iter()
            .map(|case| &case.name)
            .chain(self.cuts.iter().map(|cut| &cut.name))
            .chain(self.graphics.iter().map(|graphics| &graphics.name))
            .chain(self.firmware_boots.iter().map(|boot| &boot.name));
        for name in all_names {
            if !names.insert(name) {
                anyhow::bail!("{MATRIX_FILE} names {name} twice");
            }
        }
        Ok(())
    }

    fn validate_case(&self, case: &Case) -> anyhow::Result<()> {
        let fixture = self.fixture(&case.fixture)?;
        let named_disks = case
            .refused
            .iter()
            .map(|refusal| &refusal.disk)
            .chain(case.plan.iter().map(|plan| &plan.disk));
        for disk in named_disks {
            if fixture.disk(disk).is_none() {
                anyhow::bail!(
                    "case {} names disk {disk}, which {} lacks",
                    case.name,
                    case.fixture
                );
            }
        }
        Ok(())
    }

    fn validate_cut(&self, cut: &CutCase) -> anyhow::Result<()> {
        let case = self
            .case(&cut.case)
            .with_context(|| format!("cut {} names no case {}", cut.name, cut.case))?;
        if case.plan.is_none() {
            anyhow::bail!(
                "cut {} cuts case {}, which installs nothing",
                cut.name,
                cut.case
            );
        }
        Ok(())
    }
}

fn read_toml<T: for<'de> Deserialize<'de>>(path: &Path) -> anyhow::Result<T> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("reading {}", path.display()))
}
