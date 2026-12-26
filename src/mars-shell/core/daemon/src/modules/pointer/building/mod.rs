mod build_error;
mod build_request;
mod card_picture;
mod drawings;
mod hyprcursor_theme;
mod likeness;
mod marker;
mod ready_made;
mod recolour;
mod render;
mod shape;
mod spot;
#[cfg(test)]
mod tests;
mod workbench;
mod xcursor;
mod xcursor_theme;

use std::path::Path;

use drawings::Drawings;
use hyprcursor_theme::write_hyprcursor_theme;
use shape::Shape;
use workbench::Workbench;
use xcursor_theme::{write_cursors, write_index_theme};

pub(super) use build_error::BuildError;
pub(super) use build_request::BuildRequest;
pub(super) use card_picture::largest_png;
pub(super) use marker::without_hotspot_marker;
pub(super) use ready_made::{MAX_ENTRIES, MAX_THEME_BYTES, ReadyMade, is_shape_name};
pub(super) use recolour::{Recolour, Rgb, holds_stand_ins, recoloured};
pub(super) use xcursor::{MAX_SHAPE_BYTES, valid_xcursor};
pub(super) use xcursor_theme::drawn_size;

pub(super) fn build(request: &BuildRequest, into: &Path) -> Result<(), BuildError> {
    let drawings = match &request.drawings {
        Some(folder) => Drawings::index(folder)?,
        None => Drawings::default(),
    };
    let shapes: Vec<Shape> = request
        .ready
        .shapes()?
        .into_iter()
        .map(|ready| Shape::chosen(ready, &drawings, request.recolour.as_ref()))
        .collect::<Result<_, _>>()?;
    let workbench = Workbench::beside(into)?;
    let theme = workbench.theme();
    write_index_theme(&request.name, &theme)?;
    write_cursors(&shapes, request.size, &theme)?;
    write_hyprcursor_theme(&request.name, &shapes, workbench.folder(), &theme)?;
    workbench.swap_into(into)
}
