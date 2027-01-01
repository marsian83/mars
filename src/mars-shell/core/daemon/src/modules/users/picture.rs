use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mars_picture::{Channels, Orientation, Picture, PictureError, Size};

use crate::util::atomic_file::{Link, write_atomically};
use crate::util::xdg;

const ACCOUNTS_DAEMON_LIMIT: usize = 1_048_576;
const LONGEST_SIDE: usize = 480;
const SCALED_NAME: &str = "mars-account-picture";
const WITH_ALPHA: &str = "png";
const WITHOUT_ALPHA: &str = "jpg";

static SCALED: AtomicU64 = AtomicU64::new(0);

pub(super) fn copy_to_give(chosen: &Path) -> Result<Option<PathBuf>, PictureError> {
    let data = fs::read(chosen)?;
    let orientation = Orientation::of(&data);
    if data.len() <= ACCOUNTS_DAEMON_LIMIT && orientation == Orientation::Upright {
        return Ok(None);
    }
    let picture = Picture::decoded(&data)?;
    let small = picture
        .resized(fitting(picture.width, picture.height))
        .turned(orientation);
    let extension = if small.channels == Channels::Rgba {
        WITH_ALPHA
    } else {
        WITHOUT_ALPHA
    };
    let number = SCALED.fetch_add(1, Ordering::Relaxed);
    let path = xdg::runtime().join(format!("{SCALED_NAME}-{number}.{extension}"));
    small.save(&path)?;
    Ok(Some(path))
}

pub(super) fn placed_as_face(picture: &Path, face: &Path) -> io::Result<()> {
    write_atomically(face, &fs::read(picture)?, Link::Replace)
}

fn fitting(width: usize, height: usize) -> Size {
    let longest = width.max(height).max(1);
    if longest <= LONGEST_SIDE {
        return Size { width, height };
    }
    let scaled = |side: usize| (side * LONGEST_SIDE / longest).max(1);
    Size {
        width: scaled(width),
        height: scaled(height),
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::os::unix::fs::symlink;
    use std::process;

    use super::*;

    #[test]
    fn a_face_that_links_to_a_picture_becomes_a_copy_and_the_picture_stays() {
        let home = env::temp_dir().join(format!("mars-users-face-{}", process::id()));
        fs::remove_dir_all(&home).ok();
        fs::create_dir_all(&home).unwrap();
        let linked = home.join("me.jpg");
        let other = home.join("other.jpg");
        let face = home.join(".face");
        fs::write(&linked, "me").unwrap();
        fs::write(&other, "other").unwrap();
        symlink(&linked, &face).unwrap();

        placed_as_face(&linked, &face).unwrap();
        assert_eq!(fs::read(&linked).unwrap(), b"me");
        assert_eq!(fs::read(&face).unwrap(), b"me");

        fs::remove_file(&face).unwrap();
        symlink(&linked, &face).unwrap();
        placed_as_face(&other, &face).unwrap();
        assert_eq!(fs::read(&linked).unwrap(), b"me");
        assert_eq!(fs::read(&face).unwrap(), b"other");
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_large_picture_fits_the_longest_side_keeping_its_shape() {
        let size = fitting(4000, 3000);
        assert_eq!((size.width, size.height), (480, 360));
        let size = fitting(300, 200);
        assert_eq!((size.width, size.height), (300, 200));
    }
}
