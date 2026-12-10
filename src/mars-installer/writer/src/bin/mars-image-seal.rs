use std::env;
use std::path::Path;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::bail;

const USAGE: &str = "usage: mars-image-seal image RAW_IMAGE SEALED_IMAGE
       mars-image-seal manifest --secret-key KEY --public-key KEY.pub MEDIUM_ROOT PATH...";

fn main() -> anyhow::Result<()> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        ["image", raw, sealed] => {
            mars_image_writer::seal_raw_image(Path::new(raw), Path::new(sealed))
                .with_context(|| format!("sealing {raw} into {sealed}"))?;
        }
        [
            "manifest",
            "--secret-key",
            secret_key,
            "--public-key",
            public_key,
            medium_root,
            listed @ ..,
        ] if !listed.is_empty() => {
            let listed: Vec<PathBuf> = listed.iter().map(PathBuf::from).collect();
            mars_image_writer::write_manifest(
                Path::new(medium_root),
                &listed,
                Path::new(secret_key),
                Path::new(public_key),
            )
            .with_context(|| format!("writing the signed manifest of {medium_root}"))?;
        }
        _ => bail!(USAGE),
    }
    Ok(())
}
