use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

use mars_install_proto::CatalogTheme;

use super::keyboards;
use super::zones;
use crate::answers::AnswerRules;
use crate::answers::utf8_locales;

const XKB_RULES: &str = "/usr/share/X11/xkb/rules/base.lst";
const KBD_MODEL_MAP: &str = "/usr/share/systemd/kbd-model-map";
const KEYMAPS_DIR: &str = "/usr/share/kbd/keymaps";
const ZONEINFO_DIR: &str = "/usr/share/zoneinfo";
const ZONE_TABLE: &str = "zone.tab";
const SUPPORTED_LOCALES: &str = "/usr/share/i18n/SUPPORTED";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogSources {
    pub xkb_rules: PathBuf,
    pub kbd_model_map: PathBuf,
    pub keymaps_dir: PathBuf,
    pub zoneinfo_dir: PathBuf,
    pub supported_locales: PathBuf,
}

#[derive(Debug, thiserror::Error)]
#[error("reading {}: {source}", path.display())]
pub struct CatalogError {
    path: PathBuf,
    source: io::Error,
}

impl Default for CatalogSources {
    fn default() -> Self {
        Self {
            xkb_rules: XKB_RULES.into(),
            kbd_model_map: KBD_MODEL_MAP.into(),
            keymaps_dir: KEYMAPS_DIR.into(),
            zoneinfo_dir: ZONEINFO_DIR.into(),
            supported_locales: SUPPORTED_LOCALES.into(),
        }
    }
}

impl CatalogSources {
    pub fn answer_rules(&self, themes: Vec<CatalogTheme>) -> Result<AnswerRules, CatalogError> {
        let xkb_rules = read(&self.xkb_rules)?;
        let model_map = read(&self.kbd_model_map)?;
        let zone_table = read(&self.zoneinfo_dir.join(ZONE_TABLE))?;
        let supported = read(&self.supported_locales)?;
        Ok(AnswerRules {
            keyboards: keyboards::keyboards(&xkb_rules, &model_map, &self.keymaps_dir),
            zones: zones::zones(&zone_table, &self.zoneinfo_dir),
            locales: utf8_locales(&supported),
            themes,
        })
    }
}

fn read(path: &Path) -> Result<String, CatalogError> {
    fs::read_to_string(path).map_err(|source| CatalogError {
        path: path.to_owned(),
        source,
    })
}
