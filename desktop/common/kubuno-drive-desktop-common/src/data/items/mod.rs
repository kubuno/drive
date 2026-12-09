//! The portable part of `Files.App/Data/Items/`: the listed item (`DirEntryItem` ≈ `ListedItem`) and the
//! size format. Quick access, drives, recent files and the other Home items read the Windows shell: they
//! stay in desktop/windows (`kubuno-drive-desktop-windows`, `data/items`).

pub mod listed_item;

pub use listed_item::{load_directory, DirEntryItem};

/// Formats a byte count the way Files does in French Windows:
/// "137,95 Gio", "1,13 Tio", "35,11 Mio".
pub fn format_bytes_fr(bytes: u64) -> String {
    const UNITS: [(&str, f64); 5] = [
        ("Tio", 1024f64 * 1024.0 * 1024.0 * 1024.0),
        ("Gio", 1024f64 * 1024.0 * 1024.0),
        ("Mio", 1024f64 * 1024.0),
        ("Kio", 1024f64),
        ("octet", 1.0),
    ];
    for (unit, factor) in UNITS {
        if bytes as f64 >= factor {
            if factor == 1.0 {
                // Exact byte count: singular for 1, plural otherwise.
                return format!("{bytes} {}", if bytes == 1 { "octet" } else { "octets" });
            }
            let value = bytes as f64 / factor;
            return format!("{} {unit}", format!("{value:.2}").replace('.', ","));
        }
    }
    "0 octet".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_formatting_matches_screenshot_style() {
        assert_eq!(format_bytes_fr(148_143_000_000), "137,97 Gio");
        assert_eq!(format_bytes_fr(0), "0 octet");
        assert_eq!(format_bytes_fr(1), "1 octet");
        assert_eq!(format_bytes_fr(2), "2 octets");
        assert!(format_bytes_fr(1_242_000_000_000).starts_with("1,1"));
    }
}
