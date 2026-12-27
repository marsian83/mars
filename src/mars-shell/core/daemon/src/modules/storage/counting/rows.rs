#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(in super::super) enum Row {
    Trash,
    AppDownloads,
    OldBuilds,
    ProjectDownloads,
    Shaders,
    BrowserCaches,
    CompilerCache,
    UnusedSwap,
    Installers,
    PartialDownloads,
    Games,
    MarsBuilds,
    Projects,
    CodingTools,
    AiModels,
    Downloads,
    Videos,
    Music,
    Pictures,
    Documents,
    Files,
    Apps,
    AppData,
    Mars,
    Swap,
    Logs,
    KeptBack,
    Rest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Kind {
    Safe,
    Look,
    Big,
    Rest,
}

impl Kind {
    #[must_use]
    pub(in super::super) fn as_str(self) -> &'static str {
        match self {
            Kind::Safe => "safe",
            Kind::Look => "look",
            Kind::Big => "big",
            Kind::Rest => "rest",
        }
    }
}

pub(in super::super) const ROWS: [(Row, &str, Kind); 28] = [
    (Row::Trash, "trash", Kind::Safe),
    (Row::AppDownloads, "app_downloads", Kind::Safe),
    (Row::OldBuilds, "old_builds", Kind::Safe),
    (Row::ProjectDownloads, "project_downloads", Kind::Safe),
    (Row::Shaders, "shaders", Kind::Safe),
    (Row::BrowserCaches, "browser_caches", Kind::Safe),
    (Row::CompilerCache, "compiler_cache", Kind::Safe),
    (Row::UnusedSwap, "unused_swap", Kind::Look),
    (Row::Installers, "installers", Kind::Look),
    (Row::PartialDownloads, "partial_downloads", Kind::Look),
    (Row::Games, "games", Kind::Big),
    (Row::MarsBuilds, "mars_builds", Kind::Big),
    (Row::Projects, "projects", Kind::Big),
    (Row::CodingTools, "coding_tools", Kind::Big),
    (Row::AiModels, "ai_models", Kind::Big),
    (Row::Downloads, "downloads", Kind::Big),
    (Row::Videos, "videos", Kind::Big),
    (Row::Music, "music", Kind::Big),
    (Row::Pictures, "pictures", Kind::Big),
    (Row::Documents, "documents", Kind::Big),
    (Row::Files, "files", Kind::Big),
    (Row::Apps, "apps", Kind::Big),
    (Row::AppData, "app_data", Kind::Rest),
    (Row::Mars, "mars", Kind::Rest),
    (Row::Swap, "swap", Kind::Rest),
    (Row::Logs, "logs", Kind::Rest),
    (Row::KeptBack, "kept_back", Kind::Rest),
    (Row::Rest, "rest", Kind::Rest),
];

impl Row {
    #[must_use]
    pub(in super::super) fn id(self) -> &'static str {
        ROWS[self as usize].1
    }

    #[must_use]
    pub(in super::super) fn kind(self) -> Kind {
        ROWS[self as usize].2
    }

    #[must_use]
    pub(super) fn is_safe(self) -> bool {
        self.kind() == Kind::Safe
    }

    #[must_use]
    pub(in super::super) fn is_removed_by_storage(self) -> bool {
        self.is_safe() && !matches!(self, Row::Trash | Row::AppDownloads)
    }

    #[must_use]
    pub(in super::super) fn is_removed_by_root(self) -> bool {
        self == Row::AppDownloads
    }

    #[must_use]
    pub(in super::super) fn named(id: &str) -> Option<Row> {
        let row = ROWS.iter().find(|(_, known, _)| *known == id);
        row.map(|(row, _, _)| *row)
    }

    #[must_use]
    pub(super) fn compresses(self) -> bool {
        matches!(
            self,
            Row::OldBuilds
                | Row::ProjectDownloads
                | Row::BrowserCaches
                | Row::CompilerCache
                | Row::MarsBuilds
                | Row::Projects
                | Row::CodingTools
                | Row::Apps
                | Row::AppData
                | Row::Mars
                | Row::Logs
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_found_at_its_own_place_in_the_table() {
        for (at, (row, _, _)) in ROWS.iter().enumerate() {
            assert_eq!(*row as usize, at);
        }
    }
}
