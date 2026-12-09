use anyhow::{Result, anyhow};
use async_imap::types::NameAttribute;
use futures_util::TryStreamExt;

use super::session::{Session, bounded};
use super::utf7::from_utf7;

#[derive(Clone, Default)]
pub(crate) struct Folders {
    pub all: String,
    pub trash: String,
    pub drafts: String,
    pub labels: Vec<String>,
    pub validity: u32,
    pub modseq: u64,
}

impl Folders {
    pub(crate) async fn find(session: &mut Session) -> Result<Self> {
        let names: Vec<_> =
            bounded(async { Ok(session.list(None, Some("*")).await?.try_collect().await?) })
                .await?;
        let named = |what: NameAttribute<'static>| {
            names
                .iter()
                .find(|name| name.attributes().contains(&what))
                .map(|name| name.name().to_string())
        };
        let all = named(NameAttribute::All)
            .ok_or_else(|| anyhow!("this account has no All Mail folder"))?;
        let system = all
            .rsplit_once('/')
            .map_or(String::new(), |(parent, _)| format!("{parent}/"));
        let mut labels: Vec<String> = names
            .iter()
            .filter(|name| {
                let own = name.attributes().iter().all(|attribute| matches!(attribute, NameAttribute::Extension(e) if e.contains("Children")));
                own && name.name() != "INBOX" && (system.is_empty() || !name.name().starts_with(&system))
            })
            .map(|name| from_utf7(name.name()))
            .collect();
        labels.sort_by_key(|label| label.to_lowercase());
        Ok(Self {
            all,
            trash: named(NameAttribute::Trash).unwrap_or_default(),
            drafts: named(NameAttribute::Drafts).unwrap_or_default(),
            labels,
            ..Self::default()
        })
    }
}
