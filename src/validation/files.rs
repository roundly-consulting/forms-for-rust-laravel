//! What an upload is, read from its bytes (PHP: `finfo` and Symfony's MIME map): the MIME type
//! the `mimes`, `mimetypes` and `image` rules check, and the extension it stands for.

use crate::input::Upload;

/// Symfony's `MimeTypes::getExtensions($mime)[0]` for every type the sniffer reports.
const EXTENSIONS: &[(&str, &str)] = &[
    ("application/dicom", "dcm"),
    ("application/epub+zip", "epub"),
    ("application/font-woff", "woff"),
    ("application/gzip", "gz"),
    ("application/java", "class"),
    ("application/json", "json"),
    ("application/msword", "doc"),
    ("application/octet-stream", "bin"),
    ("application/pdf", "pdf"),
    ("application/postscript", "ai"),
    ("application/rtf", "rtf"),
    ("application/vnd.debian.binary-package", "deb"),
    ("application/vnd.microsoft.portable-executable", "exe"),
    ("application/vnd.ms-cab-compressed", "cab"),
    ("application/vnd.ms-excel", "xls"),
    ("application/vnd.ms-powerpoint", "ppt"),
    ("application/vnd.oasis.opendocument.presentation", "odp"),
    ("application/vnd.oasis.opendocument.spreadsheet", "ods"),
    ("application/vnd.oasis.opendocument.text", "odt"),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "pptx",
    ),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xlsx",
    ),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "docx",
    ),
    ("application/vnd.rar", "rar"),
    ("application/vnd.sqlite3", "sqlite3"),
    ("application/wasm", "wasm"),
    ("application/x-7z-compressed", "7z"),
    ("application/x-bzip2", "bz2"),
    ("application/x-compress", "Z"),
    ("application/x-cpio", "cpio"),
    ("application/x-lz4", "lz4"),
    ("application/x-lzip", "lz"),
    ("application/x-mobipocket-ebook", "prc"),
    ("application/x-par2", "PAR2"),
    ("application/x-rpm", "rpm"),
    ("application/x-shockwave-flash", "swf"),
    ("application/x-tar", "tar"),
    ("application/x-x509-ca-cert", "der"),
    ("application/x-xz", "xz"),
    ("application/zip", "zip"),
    ("application/zstd", "zst"),
    ("audio/aac", "adts"),
    ("audio/amr", "amr"),
    ("audio/m4a", "m4a"),
    ("audio/midi", "mid"),
    ("audio/mpeg", "mp3"),
    ("audio/ogg", "ogg"),
    ("audio/x-aiff", "aif"),
    ("audio/x-ape", "ape"),
    ("audio/x-dsf", "dsf"),
    ("audio/x-flac", "flac"),
    ("audio/x-wav", "wav"),
    ("image/avif", "avif"),
    ("image/bmp", "bmp"),
    ("image/gif", "gif"),
    ("image/heif", "heif"),
    ("image/jp2", "jp2"),
    ("image/jpeg", "jpg"),
    ("image/jxl", "jxl"),
    ("image/openraster", "ora"),
    ("image/png", "png"),
    ("image/svg+xml", "svg"),
    ("image/tiff", "tif"),
    ("image/vnd.adobe.photoshop", "psd"),
    ("image/vnd.djvu", "djvu"),
    ("image/vnd.microsoft.icon", "ico"),
    ("image/vnd.ms-photo", "wdp"),
    ("image/webp", "webp"),
    ("image/x-canon-cr2", "cr2"),
    ("text/html", "html"),
    ("text/plain", "txt"),
    ("text/xml", "xml"),
    ("video/mp4", "mp4"),
    ("video/mpeg", "mpeg"),
    ("video/quicktime", "mov"),
    ("video/webm", "webm"),
    ("video/x-flv", "flv"),
    ("video/x-m4v", "m4v"),
    ("video/x-matroska", "mkv"),
    ("video/x-ms-wmv", "wmv"),
    ("video/x-msvideo", "avi"),
];

/// The MIME type of an upload's content: the sniffed binary signature, SVG and PHP sources by
/// their opening tag, other text as `text/plain`, and `application/octet-stream` otherwise.
pub(crate) fn mime_type(upload: &Upload) -> String {
    let bytes = upload.bytes();
    if bytes.is_empty() {
        return "application/x-empty".to_owned();
    }
    let text = std::str::from_utf8(bytes).ok();
    if let Some(text) = text {
        let trimmed = text.trim_start();
        // The first 512 bytes, cut back to a character boundary: an unaligned cut must not
        // fall back to the whole file, where a late `<svg` would make it an SVG.
        let head = trimmed[..trimmed.floor_char_boundary(512)].to_ascii_lowercase();
        if head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")) {
            return "image/svg+xml".to_owned();
        }
        if head.starts_with("<?php") {
            return "text/x-php".to_owned();
        }
    }
    if let Some(kind) = infer::get(bytes) {
        return kind.mime_type().to_owned();
    }
    if text.is_some() {
        "text/plain"
    } else {
        "application/octet-stream"
    }
    .to_owned()
}

/// The extension the content stands for (`guessExtension`), `None` for an unmapped type.
pub(crate) fn guess_extension(upload: &Upload) -> Option<&'static str> {
    let mime = mime_type(upload);
    EXTENSIONS
        .iter()
        .find(|(known, _)| *known == mime)
        .map(|(_, extension)| *extension)
}

/// Laravel's PHP-upload block: a PHP extension the parameters don't name explicitly.
pub(crate) fn blocks_php_upload(upload: &Upload, parameters: &[String]) -> bool {
    if parameters.iter().any(|parameter| parameter == "php") {
        return false;
    }
    let extension = upload.client_extension().to_lowercase();
    let extension = crate::php::trim(&extension);
    ["php", "php3", "php4", "php5", "php7", "php8", "phtml", "phar"].contains(&extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89";

    #[test]
    fn sniffs_content() {
        let check = |bytes: &[u8], mime: &str, extension: Option<&str>| {
            let upload = Upload::from_bytes(bytes.to_vec(), "x.bin");
            assert_eq!(mime_type(&upload), mime);
            assert_eq!(guess_extension(&upload), extension);
        };
        check(PNG, "image/png", Some("png"));
        check(b"%PDF-1.4\n", "application/pdf", Some("pdf"));
        check(b"hello", "text/plain", Some("txt"));
        check(b"  <svg xmlns='x'/>", "image/svg+xml", Some("svg"));
        check(b"<?xml version='1.0'?><svg/>", "image/svg+xml", Some("svg"));
        check(b"<?xml version='1.0'?><a/>", "text/xml", Some("xml"));
        check(b"<?php echo 1;", "text/x-php", None);
        check(b"\xff\xfe\x00", "application/octet-stream", Some("bin"));
        check(b"", "application/x-empty", None);
    }

    #[test]
    fn f6_sniffs_only_the_head_whatever_the_char_boundary() {
        // `<svg` past the first 512 bytes never makes the file an SVG, whether byte 512 falls
        // inside a multi-byte character or on a boundary.
        let document = |pad: usize| {
            let mut text = "<?xml version='1.0'?><doc>".to_owned();
            text.push_str(&"a".repeat(pad - text.len()));
            text.push('\u{10d}');
            text.push_str(&"b".repeat(600));
            text.push_str("<svg/></doc>");
            Upload::from_bytes(text.into_bytes(), "x.svg")
        };
        let inside = mime_type(&document(511));
        let aligned = mime_type(&document(510));
        assert_ne!(inside, "image/svg+xml");
        assert_eq!(inside, aligned);
    }

    #[test]
    fn blocks_php() {
        let upload = Upload::from_bytes(b"x".to_vec(), "shell.PHTML");
        assert!(blocks_php_upload(&upload, &["jpg".to_owned()]));
        assert!(!blocks_php_upload(&upload, &["php".to_owned()]));
        assert!(!blocks_php_upload(&Upload::from_bytes(b"x".to_vec(), "a.txt"), &[]));
    }
}
