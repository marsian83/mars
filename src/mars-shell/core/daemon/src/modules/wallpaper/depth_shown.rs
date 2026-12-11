use std::path::Path;

use serde::Serialize;
use serde_json::{Value, json};

use super::depth_files::{self, DepthFiles, Verdict};
use crate::modules::depth::ModelState;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Coming {
    Working,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
enum ShownVerdict {
    Made(Verdict),
    Coming(Coming),
}

pub(super) struct DepthSeen<'seen> {
    pub model: Option<ModelState>,
    pub acting: bool,
    pub folder: &'seen Path,
    pub model_file: &'seen Path,
    pub original: Option<&'seen Path>,
    pub shipped: Option<&'seen Path>,
    pub failed_for: Option<&'seen Path>,
}

impl DepthSeen<'_> {
    #[must_use]
    pub(super) fn shown(&self) -> Value {
        let Some(original) = self.original else {
            return self.shipped_shown();
        };
        let (Some(coming), Some(files)) =
            (self.coming(original), DepthFiles::of(original, self.folder))
        else {
            return Value::Null;
        };
        if let Ok(Some(facts)) = files.found(self.model_file) {
            return shown(Some(&files.map), ShownVerdict::Made(facts.verdict));
        }
        if !self.acting {
            return Value::Null;
        }
        shown(None, ShownVerdict::Coming(coming))
    }

    fn shipped_shown(&self) -> Value {
        if matches!(self.model, None | Some(ModelState::Off)) {
            return Value::Null;
        }
        match self.shipped.and_then(depth_files::shipped_map) {
            Some(map) => shown(Some(&map), ShownVerdict::Made(Verdict::Ready)),
            None => Value::Null,
        }
    }

    fn coming(&self, original: &Path) -> Option<Coming> {
        match self.model? {
            ModelState::Off => None,
            ModelState::Failed => Some(Coming::Failed),
            ModelState::Ready if self.failed_for == Some(original) => Some(Coming::Failed),
            ModelState::Ready
            | ModelState::Missing
            | ModelState::Downloading
            | ModelState::Offline => Some(Coming::Working),
        }
    }
}

fn shown(file: Option<&Path>, verdict: ShownVerdict) -> Value {
    json!({"file": file, "verdict": verdict})
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::PathBuf;
    use std::process;

    use super::*;

    const MODEL_FILE: &str = "/models/small.onnx";

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    fn scratch(test: &str) -> Scratch {
        let folder = env::temp_dir().join(format!("mars-wallpaper-depth-{}-{test}", process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        Scratch(folder)
    }

    fn seen<'seen>(folder: &'seen Path, original: &'seen Path) -> DepthSeen<'seen> {
        DepthSeen {
            model: Some(ModelState::Ready),
            acting: true,
            folder,
            model_file: Path::new(MODEL_FILE),
            original: Some(original),
            shipped: None,
            failed_for: None,
        }
    }

    fn verdict_of(seen: &DepthSeen<'_>) -> Value {
        seen.shown()["verdict"].clone()
    }

    #[test]
    fn a_picture_without_a_map_shows_what_is_coming() {
        let scratch = scratch("coming");
        let original = scratch.0.join("1700-original.png");
        let ready = seen(&scratch.0, &original);
        assert_eq!(verdict_of(&ready), "working");
        let downloading = DepthSeen {
            model: Some(ModelState::Offline),
            ..seen(&scratch.0, &original)
        };
        assert_eq!(verdict_of(&downloading), "working");
        let failed_run = DepthSeen {
            failed_for: Some(&original),
            ..seen(&scratch.0, &original)
        };
        assert_eq!(verdict_of(&failed_run), "failed");
        let failed_model = DepthSeen {
            model: Some(ModelState::Failed),
            ..seen(&scratch.0, &original)
        };
        assert_eq!(verdict_of(&failed_model), "failed");
    }

    #[test]
    fn nothing_is_shown_off_or_on_an_observing_core() {
        let scratch = scratch("nothing");
        let original = scratch.0.join("1700-original.png");
        let off = DepthSeen {
            model: Some(ModelState::Off),
            ..seen(&scratch.0, &original)
        };
        assert_eq!(off.shown(), Value::Null);
        let observing = DepthSeen {
            acting: false,
            model: Some(ModelState::Missing),
            ..seen(&scratch.0, &original)
        };
        assert_eq!(observing.shown(), Value::Null);
        let elsewhere = Path::new("/elsewhere/1700-original.png");
        assert_eq!(seen(&scratch.0, elsewhere).shown(), Value::Null);
    }

    #[test]
    fn a_shipped_picture_shows_the_map_beside_it_whatever_the_model_is_doing() {
        let scratch = scratch("shipped");
        let picture = scratch.0.join("nord.jpg");
        let shipped = |model| {
            DepthSeen {
                model,
                acting: false,
                original: None,
                shipped: Some(&picture),
                ..seen(&scratch.0, &picture)
            }
            .shown()
        };
        assert_eq!(shipped(Some(ModelState::Ready)), Value::Null);
        let map = scratch.0.join("nord-depth.png");
        fs::write(&map, "").unwrap();
        for model in [ModelState::Ready, ModelState::Offline, ModelState::Failed] {
            assert_eq!(
                shipped(Some(model)),
                json!({"file": map, "verdict": "ready"})
            );
        }
        assert_eq!(shipped(Some(ModelState::Off)), Value::Null);
        assert_eq!(shipped(None), Value::Null);
    }

    #[test]
    fn facts_with_their_map_show_the_verdict_and_facts_alone_count_as_missing() {
        let scratch = scratch("facts");
        let original = scratch.0.join("1700-original.png");
        fs::write(
            scratch.0.join("1700-depth.json"),
            r#"{"model": "small", "verdict": "flat", "seconds": 0.3, "peak_resident_mib": 240}"#,
        )
        .unwrap();
        assert_eq!(verdict_of(&seen(&scratch.0, &original)), "working");
        fs::write(scratch.0.join("1700-depth.png"), "").unwrap();
        let shown = seen(&scratch.0, &original).shown();
        assert_eq!(shown["verdict"], "flat");
        assert_eq!(shown["file"], json!(scratch.0.join("1700-depth.png")));
        let observing = DepthSeen {
            acting: false,
            ..seen(&scratch.0, &original)
        };
        assert_eq!(verdict_of(&observing), "flat");
        let other_model = DepthSeen {
            model_file: Path::new("/models/large.onnx"),
            ..seen(&scratch.0, &original)
        };
        assert_eq!(verdict_of(&other_model), "working");
    }
}
