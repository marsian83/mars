mod tree;
mod versions;

use std::collections::HashSet;
use std::time::Duration;
use std::time::Instant;

use serde_json::Value;
use thiserror::Error;

use super::AurPlan;
use super::pinned;
use super::rpc;
pub(crate) use versions::matching;

const INFO_URL: &str = "https://vaur.butterfly.so/rpc/v5/info";
const CHECK_WITHIN: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    Vaur,
}

#[derive(Debug, Error)]
pub(crate) enum VerificationError {
    #[error("VAUR has no matching review for {0}.")]
    Missing(String),
    #[error("The AUR build files for {0} differ from VAUR's copy.")]
    Different(String),
    #[error("Couldn't check VAUR. Try again later.")]
    Unavailable,
}

impl Filter {
    pub(crate) fn asked(args: &Value) -> Self {
        if args["vaur"] == true {
            Self::Vaur
        } else {
            Self::All
        }
    }

    pub(crate) fn check(self, plan: &AurPlan) -> Result<(), VerificationError> {
        if self == Self::All || plan.builds.is_empty() {
            return Ok(());
        }
        let deadline = Instant::now() + CHECK_WITHIN;
        let names = plan
            .builds
            .iter()
            .map(|build| build.package.as_str())
            .collect::<Vec<_>>();
        let url = rpc::info_url(INFO_URL, &names);
        let body = rpc::request(&url).get().map_err(|error| {
            log::warn!("reading the VAUR reviews: {error}");
            VerificationError::Unavailable
        })?;
        let reviews = versions::reviewed(&body)?;
        let mut checked = HashSet::new();
        for build in &plan.builds {
            if !pinned::is_package_name(&build.base)
                || !reviews.matches(&build.package, &build.base, &build.version)
            {
                return Err(VerificationError::Missing(build.package.clone()));
            }
            if !checked.insert((&build.base, &build.commit)) {
                continue;
            }
            match tree::matches(&build.base, &build.commit, deadline) {
                Ok(true) => {}
                Ok(false) => return Err(VerificationError::Different(build.base.clone())),
                Err(error) => {
                    log::warn!("checking {} against VAUR: {error}", build.base);
                    return Err(VerificationError::Unavailable);
                }
            }
        }
        Ok(())
    }
}
