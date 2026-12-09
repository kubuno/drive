//! Pure presentation helpers: sizes, dates, file kinds and the sort orders of a folder listing.

use crate::net::{File, Folder};

/// What a file is, for the icon of its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Video,
    Audio,
    Pdf,
    Sheet,
    Archive,
    Text,
    Other,
}

impl Kind {
    /// The kind of a file from its MIME type, then its extension.
    pub fn of(mime: &str, name: &str) -> Kind {
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        if mime.starts_with("image/") {
            Kind::Image
        } else if mime.starts_with("video/") {
            Kind::Video
        } else if mime.starts_with("audio/") {
            Kind::Audio
        } else if mime == "application/pdf" || ext == "pdf" {
            Kind::Pdf
        } else if mime.contains("spreadsheet") || mime.contains("excel") || matches!(ext.as_str(), "xls" | "xlsx" | "ods" | "csv") {
            Kind::Sheet
        } else if mime.contains("zip") || mime.contains("tar") || matches!(ext.as_str(), "zip" | "7z" | "rar" | "tar" | "gz") {
            Kind::Archive
        } else if mime.starts_with("text/") || mime == "application/json" || mime.contains("word") || matches!(ext.as_str(), "txt" | "md" | "doc" | "docx" | "odt" | "json" | "log") {
            Kind::Text
        } else {
            Kind::Other
        }
    }
}

/// A byte count in French units: `0 o`, `812 o`, `2,4 Ko`, `5,1 Mo`, `1,2 Go`.
pub fn size_text(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    let (value, unit) = if b < 1024.0 {
        return format!("{} o", bytes.max(0));
    } else if b < 1024.0 * 1024.0 {
        (b / 1024.0, "Ko")
    } else if b < 1024.0 * 1024.0 * 1024.0 {
        (b / (1024.0 * 1024.0), "Mo")
    } else {
        (b / (1024.0 * 1024.0 * 1024.0), "Go")
    };
    let text = if value >= 100.0 { format!("{value:.0}") } else { format!("{value:.1}") };
    format!("{} {unit}", text.replace('.', ","))
}

const MONTHS: [&str; 12] =
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];

/// The day of an RFC 3339 stamp as `30 juin 2026` (UTC date; an unreadable stamp gives an empty string).
pub fn date_text(stamp: &str) -> String {
    let date = stamp.get(..10).unwrap_or("");
    let mut parts = date.split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else { return String::new() };
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<u32>(), m.parse::<usize>(), d.parse::<u32>()) else { return String::new() };
    match MONTHS.get(m.wrapping_sub(1)) {
        Some(month) => format!("{d} {month} {y}"),
        None => String::new(),
    }
}

/// How a folder listing is ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortField {
    Name,
    Date,
    Size,
    Type,
}

impl SortField {
    pub fn label(self) -> &'static str {
        match self {
            SortField::Name => "Nom",
            SortField::Date => "Date de modification",
            SortField::Size => "Taille",
            SortField::Type => "Type",
        }
    }
}

/// Sort the folders (they carry neither size nor type: those fall back to the name, like the former app).
pub fn sort_folders(folders: &mut [Folder], field: SortField, descending: bool) {
    match field {
        SortField::Date => folders.sort_by(|a, b| a.updated_at.cmp(&b.updated_at)),
        _ => folders.sort_by_key(|f| f.name.to_lowercase()),
    }
    if descending {
        folders.reverse();
    }
}

/// Sort the files.
pub fn sort_files(files: &mut [File], field: SortField, descending: bool) {
    match field {
        SortField::Name => files.sort_by_key(|f| f.name.to_lowercase()),
        SortField::Date => files.sort_by(|a, b| a.updated_at.cmp(&b.updated_at)),
        SortField::Size => files.sort_by_key(|f| f.size_bytes),
        SortField::Type => files.sort_by(|a, b| (&a.mime_type, a.name.to_lowercase()).cmp(&(&b.mime_type, b.name.to_lowercase()))),
    }
    if descending {
        files.reverse();
    }
}

/// Check a name typed for a file or a folder: trimmed, not empty, at most 255 characters, no path separator. Returns
/// the cleaned name, or what to tell the user.
pub fn clean_name(typed: &str) -> Result<String, &'static str> {
    let name = typed.trim();
    if name.is_empty() {
        Err("Saisissez un nom.")
    } else if name.chars().count() > 255 {
        Err("Ce nom est trop long.")
    } else if name.contains(['/', '\\']) || name == "." || name == ".." {
        Err("Ce nom n'est pas valide.")
    } else {
        Ok(name.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked() {
        assert_eq!(clean_name("  Docs ").as_deref(), Ok("Docs"));
        assert!(clean_name("   ").is_err());
        assert!(clean_name("a/b").is_err());
        assert!(clean_name("..").is_err());
        assert!(clean_name(&"x".repeat(256)).is_err());
    }

    #[test]
    fn sizes_use_french_units() {
        assert_eq!(size_text(0), "0 o");
        assert_eq!(size_text(812), "812 o");
        assert_eq!(size_text(2_516_582), "2,4 Mo");
        assert_eq!(size_text(1536), "1,5 Ko");
        assert_eq!(size_text(5 * 1024 * 1024 * 1024), "5,0 Go");
    }

    #[test]
    fn dates_read_in_french() {
        assert_eq!(date_text("2026-06-30T08:00:00Z"), "30 juin 2026");
        assert_eq!(date_text("garbage"), "");
        assert_eq!(date_text(""), "");
    }

    #[test]
    fn kinds_follow_mime_then_extension() {
        assert_eq!(Kind::of("image/png", "a.png"), Kind::Image);
        assert_eq!(Kind::of("application/octet-stream", "Budget.XLSX"), Kind::Sheet);
        assert_eq!(Kind::of("application/pdf", "x"), Kind::Pdf);
        assert_eq!(Kind::of("", "notes.md"), Kind::Text);
        assert_eq!(Kind::of("", "blob"), Kind::Other);
    }

    #[test]
    fn sorting_orders_and_reverses() {
        let f = |n: &str, s: i64, d: &str| File { name: n.into(), size_bytes: s, updated_at: d.into(), ..File::default() };
        let mut files = vec![f("b", 5, "2026-01-02"), f("A", 9, "2026-01-01"), f("c", 1, "2026-01-03")];
        sort_files(&mut files, SortField::Name, false);
        assert_eq!(files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["A", "b", "c"]);
        sort_files(&mut files, SortField::Size, true);
        assert_eq!(files[0].name, "A");
        sort_files(&mut files, SortField::Date, true);
        assert_eq!(files[0].name, "c");
    }
}
