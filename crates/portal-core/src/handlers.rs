use std::path::Path;

const RISKY_EXTENSIONS: &[&str] = &[
    "exe", "msi", "bat", "cmd", "ps1", "vbs", "js", "jar", "apk", "lnk", "scr", "com", "reg",
    "docm", "xlsm", "pptm", "dotm", "xlam", "ppam", "hta", "pif", "cpl", "msc", "wsf", "wsh",
];

const SAFE_EXTENSIONS: &[&str] = &[
    "txt", "md", "csv", "tsv", "json", "xml", "yaml", "yml", "log", "pdf", "doc", "docx", "xls",
    "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "png", "jpg", "jpeg", "gif", "webp", "bmp",
    "svg", "heic", "avif", "mp3", "m4a", "ogg", "wav", "flac", "mp4", "mkv", "webm", "mov", "zip",
    "7z", "tar", "gz",
];

const RESERVED_WINDOWS_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PathError {
    #[error("empty path")]
    Empty,
    #[error("absolute path")]
    Absolute,
    #[error("path traversal")]
    Traversal,
    #[error("reserved Windows name")]
    ReservedName,
    #[error("invalid path character")]
    InvalidCharacter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    File,
    Folder,
    Text,
    Url,
    Image,
    Clip,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "folder",
            Self::Text => "text",
            Self::Url => "url",
            Self::Image => "image",
            Self::Clip => "clip",
        }
    }

    pub fn is_content(self) -> bool {
        matches!(self, Self::Text | Self::Url | Self::Clip)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestZone {
    Open,
    Save,
    Ocr,
    Convert,
    Summarize,
    Translate,
    Print,
}

impl DestZone {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Save => "save",
            Self::Ocr => "ocr",
            Self::Convert => "convert",
            Self::Summarize => "summarize",
            Self::Translate => "translate",
            Self::Print => "print",
        }
    }
}

pub fn extension(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
}

pub fn is_risky_name(name: &str) -> bool {
    extension(name)
        .map(|ext| RISKY_EXTENSIONS.contains(&ext.as_str()))
        .unwrap_or(false)
}

pub fn is_known_safe_name(name: &str) -> bool {
    extension(name)
        .map(|ext| SAFE_EXTENSIONS.contains(&ext.as_str()))
        .unwrap_or(false)
}

pub fn has_double_extension(name: &str) -> bool {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let trimmed = base.trim_start_matches('.');
    trimmed.matches('.').count() > 1
}

pub fn auto_open_allowed(name: &str, kind: ItemKind) -> bool {
    if kind.is_content() || kind == ItemKind::Image {
        return true;
    }
    is_known_safe_name(name) && !is_risky_name(name) && !has_double_extension(name)
}

pub fn sanitize_rel_path(raw: &str) -> Result<String, PathError> {
    if raw.trim().is_empty() {
        return Err(PathError::Empty);
    }
    if raw.starts_with('/') || raw.starts_with('\\') || raw.contains('\0') {
        return Err(PathError::Absolute);
    }
    if raw.len() >= 2 && raw.as_bytes()[1] == b':' && raw.as_bytes()[0].is_ascii_alphabetic() {
        return Err(PathError::Absolute);
    }

    let mut components = Vec::new();
    for component in raw.split(['/', '\\']) {
        if component.is_empty() || component == "." {
            continue;
        }
        if component == ".." {
            return Err(PathError::Traversal);
        }
        if component.chars().any(|c| c.is_control()) {
            return Err(PathError::InvalidCharacter);
        }
        if component.ends_with('.') || component.ends_with(' ') {
            return Err(PathError::InvalidCharacter);
        }
        let stem = component
            .split('.')
            .next()
            .unwrap_or(component)
            .to_ascii_lowercase();
        if RESERVED_WINDOWS_NAMES.contains(&stem.as_str()) {
            return Err(PathError::ReservedName);
        }
        components.push(component);
    }

    if components.is_empty() {
        return Err(PathError::Empty);
    }
    Ok(components.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risky_types_are_flagged_case_insensitively() {
        for name in ["setup.EXE", "script.ps1", "macro.docm", "android.apk"] {
            assert!(is_risky_name(name), "{name}");
        }
    }

    #[test]
    fn ordinary_documents_are_known_safe() {
        for name in ["notes.txt", "photo.JPG", "report.pdf", "sheet.xlsx"] {
            assert!(is_known_safe_name(name), "{name}");
            assert!(!is_risky_name(name), "{name}");
        }
    }

    #[test]
    fn unknown_and_double_extension_never_auto_open() {
        assert!(!auto_open_allowed("data.bin", ItemKind::File));
        assert!(!auto_open_allowed("invoice.pdf.exe", ItemKind::File));
        assert!(!auto_open_allowed("archive.tar.gz", ItemKind::File));
        assert!(auto_open_allowed("notes.txt", ItemKind::File));
        assert!(auto_open_allowed("https://example.com", ItemKind::Url));
    }

    #[test]
    fn path_traversal_is_rejected() {
        for path in [
            "../secret",
            "a/../../b",
            "/etc/passwd",
            "C:\\Windows\\system32",
        ] {
            assert!(sanitize_rel_path(path).is_err(), "{path}");
        }
    }

    #[test]
    fn reserved_names_are_rejected() {
        assert_eq!(
            sanitize_rel_path("folder/CON.txt"),
            Err(PathError::ReservedName)
        );
        assert_eq!(sanitize_rel_path("NUL"), Err(PathError::ReservedName));
    }

    #[test]
    fn valid_relative_paths_are_normalized() {
        assert_eq!(
            sanitize_rel_path("folder\\sub/file.txt").unwrap(),
            "folder/sub/file.txt"
        );
        assert_eq!(sanitize_rel_path("./a//b.txt").unwrap(), "a/b.txt");
    }

    #[test]
    fn trailing_dot_or_space_is_rejected() {
        assert!(sanitize_rel_path("folder/name.").is_err());
        assert!(sanitize_rel_path("folder/name ").is_err());
    }
}
