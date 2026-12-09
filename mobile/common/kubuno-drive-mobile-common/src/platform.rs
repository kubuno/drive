//! The bridge between the app's shell hooks (picker, save, clipboard) and the shared platform services
//! (`kubuno-mobile-platform`). The shells install the real implementations before [`crate::setup`]; `setup` then calls
//! [`install_hooks`] so the screens' "send a file", "save" and "copy the link" use them.

use kubuno_mobile_platform::export::{self, SavedTo};
use kubuno_mobile_platform::picker::{self, PickRequest};
use kubuno_mobile_platform::{clipboard, PlatformError};

use crate::PickedFile;

/// Install the hooks. The picker hook is only installed when the device can show a picker, so the transfers screen
/// keeps saying "not available" otherwise.
pub fn install_hooks() {
    if picker::picker_available() {
        crate::set_picker(open_picker);
    }
    crate::set_save_hook(save_file);
    crate::set_clipboard_hook(copy_text);
}

/// The app's view of a file the platform picked (same reader shape, so nothing is copied).
pub fn to_app_file(f: &picker::PickedFile) -> PickedFile {
    PickedFile { name: f.name.clone(), mime: f.mime.clone(), size: f.size, read: f.reader() }
}

/// What to do with the picker's answer: queue the files, ignore a cancel, log anything else.
fn on_picked(result: Result<Vec<picker::PickedFile>, PlatformError>) {
    match result {
        Ok(files) => crate::upload_files(files.iter().map(to_app_file).collect()),
        Err(PlatformError::Cancelled) => {}
        Err(e) => log::warn!("KUBUNO: file picker: {e}"),
    }
}

/// "Envoyer un fichier": show the system picker (several files, any type).
fn open_picker() {
    picker::pick_files(PickRequest { multiple: true, ..PickRequest::default() }, on_picked);
}

/// The viewer's "save": the system storage, and where it went as a line for the user.
fn save_file(name: &str, mime: &str, bytes: &[u8]) -> Result<String, String> {
    match export::save_file(name, mime, bytes) {
        Ok(SavedTo::ChosenByUser) => Ok("l'emplacement choisi".to_string()),
        Ok(saved) => Ok(export::describe(&saved)),
        Err(e) => Err(e.to_string()),
    }
}

fn copy_text(text: &str) -> bool {
    match clipboard::set_clipboard_text(text) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("KUBUNO: clipboard: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kubuno_mobile_platform::clipboard::MemoryClipboard;
    use kubuno_mobile_platform::export::RecordingExport;
    use std::sync::Arc;

    #[test]
    fn a_picked_file_keeps_its_bytes_through_the_app_reader() {
        let f = picker::PickedFile::from_bytes("a/b.txt", "text/plain", b"hello".to_vec());
        let app = to_app_file(&f);
        assert_eq!((app.name.as_str(), app.mime.as_str(), app.size), ("b.txt", "text/plain", 5));
        assert_eq!((app.read)(1, 3).expect("read"), b"ell");
    }

    #[test]
    fn the_hooks_reach_the_platform_services() {
        let export = Arc::new(RecordingExport::default());
        export::install(export.clone());
        let place = save_file("a.txt", "text/plain", b"x").expect("saved");
        assert!(!place.is_empty());
        assert!(save_file("a/b.txt", "", b"x").is_err(), "a bad name is refused before the OS");

        let board = Arc::new(MemoryClipboard::default());
        clipboard::install(board.clone());
        assert!(copy_text("https://example.test/s/1"));
        assert_eq!(clipboard::clipboard_text().expect("read"), Some("https://example.test/s/1".to_string()));
    }

    #[test]
    fn cancelling_the_picker_queues_nothing() {
        on_picked(Err(PlatformError::Cancelled));
        on_picked(Err(PlatformError::Unsupported("none")));
    }
}
