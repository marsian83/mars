use serde_json::{Value, json};

use super::geometry::Size;
use super::pointers::{Edges, Fold, Physical, Shape};

pub type EdgesRow = (i32, i32, i32, i32);
pub type FoldRow = (String, i32, i32, i32, i32, String);
pub type ScreenRow = (
    u32,
    u32,
    u32,
    f64,
    f64,
    Vec<u32>,
    Vec<EdgesRow>,
    Vec<FoldRow>,
);

#[derive(Clone, Debug, PartialEq)]
pub(super) struct DeviceScreen {
    pub size: Size,
    pub rotation: u32,
    pub shape: Shape,
}

impl DeviceScreen {
    pub(super) fn from_row(row: ScreenRow) -> Option<DeviceScreen> {
        let (width, height, rotation, width_mm, height_mm, corners, cutouts, folds) = row;
        let physical = (width_mm > 0.0 && height_mm > 0.0).then_some(Physical {
            width_mm,
            height_mm,
        });
        let folds = folds
            .into_iter()
            .map(|(line, left, top, right, bottom, state)| Fold {
                line,
                edges: Edges::from((left, top, right, bottom)),
                state,
            })
            .collect();
        Some(DeviceScreen {
            size: Size {
                width: i32::try_from(width).ok().filter(|width| *width > 0)?,
                height: i32::try_from(height).ok().filter(|height| *height > 0)?,
            },
            rotation,
            shape: Shape {
                physical,
                corners,
                cutouts: cutouts.into_iter().map(Edges::from).collect(),
                folds,
            },
        })
    }

    pub(super) fn json(&self) -> Value {
        json!({
            "width": self.size.width,
            "height": self.size.height,
            "rotation": self.rotation,
            "shape": shape_json(&self.shape, self.size),
        })
    }
}

pub fn screen_json(row: ScreenRow) -> Option<Value> {
    DeviceScreen::from_row(row).as_ref().map(DeviceScreen::json)
}

fn fractions_of(edges: Edges, size: Size) -> Value {
    let across = f64::from(size.width);
    let down = f64::from(size.height);
    json!({
        "x": f64::from(edges.left) / across,
        "y": f64::from(edges.top) / down,
        "w": f64::from(edges.right - edges.left) / across,
        "h": f64::from(edges.bottom - edges.top) / down,
    })
}

fn shape_json(shape: &Shape, size: Size) -> Value {
    let shorter = f64::from(size.width.min(size.height));
    let corners: Option<Vec<f64>> = (shape.corners.len() == 4).then(|| {
        shape
            .corners
            .iter()
            .map(|radius| f64::from(*radius) / shorter)
            .collect()
    });
    let cutouts: Vec<Value> = shape
        .cutouts
        .iter()
        .map(|cutout| fractions_of(*cutout, size))
        .collect();
    let folds: Vec<Value> = shape
        .folds
        .iter()
        .map(|fold| {
            let mut json = fractions_of(fold.edges, size);
            json["line"] = json!(fold.line);
            json["state"] = json!(fold.state);
            json
        })
        .collect();
    json!({
        "width_mm": shape.physical.map(|physical| physical.width_mm),
        "height_mm": shape.physical.map(|physical| physical.height_mm),
        "corners": corners,
        "cutouts": cutouts,
        "folds": folds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_row_becomes_its_size_and_shape_in_fractions_and_a_bare_one_is_nothing() {
        let row: ScreenRow = (
            400,
            800,
            0,
            70.0,
            140.0,
            vec![40, 40, 40, 40],
            vec![(190, 10, 210, 30)],
            vec![("horizontal".into(), 0, 400, 400, 401, "flat".into())],
        );
        let shown = screen_json(row).expect("a screen with a size");
        assert_eq!(shown["width"], 400);
        assert_eq!(shown["shape"]["width_mm"], 70.0);
        assert_eq!(shown["shape"]["corners"], json!([0.1, 0.1, 0.1, 0.1]));
        assert_eq!(shown["shape"]["cutouts"][0]["x"], 0.475);
        assert_eq!(shown["shape"]["folds"][0]["line"], "horizontal");
        assert_eq!(screen_json(ScreenRow::default()), None);
    }
}
