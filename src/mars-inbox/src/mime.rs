pub(crate) fn mime_of(name: &str, bytes: &[u8]) -> &'static str {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(b"\xFF\xD8\xFF") {
        return "image/jpeg";
    }
    if starts(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if starts(b"GIF8") {
        return "image/gif";
    }
    if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return "image/webp";
    }
    if starts(b"%PDF") {
        return "application/pdf";
    }
    if bytes.get(4..8) == Some(b"ftyp") {
        return if name.to_ascii_lowercase().ends_with(".m4a") {
            "audio/mp4"
        } else {
            "video/mp4"
        };
    }
    if starts(b"OggS") {
        return "audio/ogg";
    }
    if starts(b"ID3") || starts(b"\xFF\xFB") {
        return "audio/mpeg";
    }
    match name
        .rsplit_once('.')
        .map(|(_, end)| end.to_ascii_lowercase())
        .as_deref()
    {
        Some("txt" | "md" | "log") => "text/plain",
        Some("zip") => "application/zip",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("wav") => "audio/wav",
        Some("flac") => "audio/flac",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("pptx") => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::mime_of;

    #[test]
    fn a_file_is_known_by_how_it_starts_then_by_its_name() {
        assert_eq!(mime_of("a.bin", b"\xFF\xD8\xFF\xE0rest"), "image/jpeg");
        assert_eq!(mime_of("photo.jpg", b"\x89PNG\r\n\x1a\nrest"), "image/png");
        assert_eq!(mime_of("a", b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(mime_of("a.m4a", b"\0\0\0\x20ftypM4A "), "audio/mp4");
        assert_eq!(mime_of("a.mp4", b"\0\0\0\x20ftypisom"), "video/mp4");
        assert_eq!(mime_of("notes.TXT", b"hello"), "text/plain");
        assert_eq!(mime_of("thing", b"hello"), "application/octet-stream");
    }
}
