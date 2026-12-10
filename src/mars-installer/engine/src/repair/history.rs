use mars_install_proto::UndoPoint;
use mars_install_proto::UndoPointKind;
use serde::Deserialize;

#[derive(Deserialize)]
struct History {
    #[serde(default)]
    points: Vec<Point>,
}

#[derive(Deserialize)]
struct Point {
    n: u32,
    when: u64,
    kind: UndoPointKind,
    #[serde(default)]
    kernel: Option<String>,
}

pub fn undo_points(history_json: &str) -> Result<Vec<UndoPoint>, serde_json::Error> {
    let history: History = serde_json::from_str(history_json)?;
    Ok(history
        .points
        .into_iter()
        .map(|point| UndoPoint {
            number: point.n,
            when: point.when,
            kind: point.kind,
            kernel: point.kernel,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_read_newest_first_as_written() {
        let json = r#"{"updated": 1765000300, "undoing": null, "points": [
            {"n": 12, "when": 1765000200, "kind": "undid", "changes": [], "kernel": null, "to": 9},
            {"n": 9, "when": 1765000100, "kind": "update", "changes": ["linux"], "kernel": "6.18.1-arch1-1"}
        ]}"#;
        let points = undo_points(json).unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].number, 12);
        assert_eq!(points[0].kind, UndoPointKind::Undid);
        assert_eq!(points[0].kernel, None);
        assert_eq!(points[1].kernel.as_deref(), Some("6.18.1-arch1-1"));
    }

    #[test]
    fn a_history_without_points_offers_none() {
        assert!(
            undo_points(r#"{"updated": 0, "undoing": null}"#)
                .unwrap()
                .is_empty()
        );
        assert!(undo_points("not json").is_err());
    }
}
