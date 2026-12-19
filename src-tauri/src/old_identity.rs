//! Up to 0.1.4 Parrot Tempo ran under Parrot's identifier and name. This
//! takes over what those versions left: the data folder and the startup
//! entry.
//!
//! The data (the settings with the shortcuts and languages, the history
//! database and its audio files, the downloaded voice model) is moved, not
//! copied, on the first start under the new identifier. It happens once: data
//! is moved only while the new folder holds nothing, and after the first
//! start it always holds something. So nothing in the new folder is ever
//! overwritten. What can't be moved stays where it was, and the app starts
//! without it.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// This app's identifier, as in tauri.conf.json.
const IDENTIFIER: &str = "com.hypnagogia.parrottempo";
/// The identifier it had up to 0.1.4, which is Parrot's.
const OLD_IDENTIFIER: &str = "com.rishiskhare.parrot";
/// The name its startup entry had up to 0.1.4.
#[cfg(windows)]
const OLD_STARTUP_NAME: &str = "Parrot";

/// What stays in the old folder: its logs tell about the old runs. (On Linux
/// the logs are inside the data folder.)
const LEFT_BEHIND: &[&str] = &["logs"];

/// What a move did.
#[derive(Debug, PartialEq)]
pub struct Report {
    pub from: PathBuf,
    pub to: PathBuf,
    /// The names of the files and folders that were moved.
    pub moved: Vec<String>,
    /// The ones that stay in the old folder, each with the reason.
    pub failed: Vec<(String, String)>,
}

impl Report {
    pub fn log(&self) {
        let (from, to) = (self.from.display(), self.to.display());
        if !self.moved.is_empty() {
            log::info!(
                "Moved the data of earlier versions from {from} to {to}: {}",
                self.moved.join(", ")
            );
        }
        for (name, reason) in &self.failed {
            log::error!("Couldn't move {name} from {from} to {to}, it stays there: {reason}");
        }
    }
}

/// Moves the data of 0.1.4 and earlier into the data folder of `identifier`,
/// if that folder holds nothing yet. Returns what it did, or `None` when
/// there was nothing to do.
///
/// Call it before Tauri starts, while nothing has written to the new folder,
/// and log the report once the log file is open.
pub fn move_data(identifier: &str) -> Option<Report> {
    let old_identifier = old_identifier(identifier)?;
    // Where Tauri puts `app_data_dir`.
    let data_dir = dirs::data_dir()?;
    move_entries(
        &data_dir.join(old_identifier),
        &data_dir.join(identifier),
        |from, to| fs::rename(from, to),
    )
}

/// The identifier whose data `identifier` takes over. A test build named
/// `com.hypnagogia.parrottempo.test` takes over `com.rishiskhare.parrot.test`,
/// so the move can be tried on copies; any other identifier takes over
/// nothing and can't touch the real data.
fn old_identifier(identifier: &str) -> Option<String> {
    let suffix = identifier.strip_prefix(IDENTIFIER)?;
    Some(format!("{OLD_IDENTIFIER}{suffix}"))
}

/// Moves what is in `old` into `new` with `rename`, one file or folder at a
/// time, unless `new` already holds something.
fn move_entries(
    old: &Path,
    new: &Path,
    rename: impl Fn(&Path, &Path) -> io::Result<()>,
) -> Option<Report> {
    if !is_empty_or_missing(new) {
        return None;
    }
    let mut names: Vec<OsString> = fs::read_dir(old)
        .ok()?
        .flatten()
        .map(|entry| entry.file_name())
        .filter(|name| !LEFT_BEHIND.iter().any(|left| name == left))
        .collect();
    if names.is_empty() {
        return None;
    }
    names.sort();

    let mut report = Report {
        from: old.to_path_buf(),
        to: new.to_path_buf(),
        moved: Vec::new(),
        failed: Vec::new(),
    };
    let created = fs::create_dir_all(new);
    for name in names {
        let shown = name.to_string_lossy().into_owned();
        let result = match &created {
            Ok(()) => rename(&old.join(&name), &new.join(&name)),
            Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
        };
        match result {
            Ok(()) => report.moved.push(shown),
            Err(e) => report.failed.push((shown, e.to_string())),
        }
    }
    Some(report)
}

/// A folder that can't be read counts as holding something, so it is left
/// alone.
fn is_empty_or_missing(dir: &Path) -> bool {
    match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

/// Removes the startup entry of 0.1.4 and earlier, which starts the old
/// program. The app registers itself under its new name afterwards if
/// "Launch on Startup" is on. Call it when the old data was taken over, so
/// it happens once and leaves a Parrot installed later alone.
#[cfg(windows)]
pub fn remove_startup_entry() {
    const KEYS: [&str; 2] = [
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        // Whether Task Manager has the entry switched on.
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    ];
    // HRESULT of ERROR_FILE_NOT_FOUND: no such key or value.
    const NOT_FOUND: i32 = 0x8007_0002_u32 as i32;

    for path in KEYS {
        let removed = windows_registry::CURRENT_USER
            .options()
            .write()
            .open(path)
            .and_then(|key| key.remove_value(OLD_STARTUP_NAME));
        match removed {
            Ok(()) => log::info!("Removed the old startup entry \"{OLD_STARTUP_NAME}\" ({path})"),
            Err(e) if e.code().0 == NOT_FOUND => {}
            Err(e) => log::warn!(
                "Couldn't remove the old startup entry \"{OLD_STARTUP_NAME}\" ({path}): {e}"
            ),
        }
    }
}

/// Only Windows is covered: the old entries of macOS and Linux stay.
#[cfg(not(windows))]
pub fn remove_startup_entry() {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder for one test, with `old` and `new` data folders to be made
    /// in it. Removed when dropped.
    struct Folders {
        root: PathBuf,
        old: PathBuf,
        new: PathBuf,
    }

    impl Folders {
        fn new(test: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "parrot-tempo-old-identity-{test}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Self {
                old: root.join("com.rishiskhare.parrot"),
                new: root.join("com.hypnagogia.parrottempo"),
                root,
            }
        }

        /// Fills the old folder with what 0.1.4 keeps there.
        fn with_old_data(self) -> Self {
            write(&self.old.join("settings_store.json"), "old settings");
            write(&self.old.join("history.db"), "old history");
            write(&self.old.join("audio/parrot-100.wav"), "old audio");
            write(&self.old.join("models/kokoro/model.onnx"), "old model");
            write(&self.old.join("logs/parrot.log"), "old log");
            self
        }

        fn run(&self) -> Option<Report> {
            move_entries(&self.old, &self.new, |from, to| fs::rename(from, to))
        }
    }

    impl Drop for Folders {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    const DATA: [&str; 4] = ["audio", "history.db", "models", "settings_store.json"];
    const DATA_AND_LOGS: [&str; 5] = [
        "audio",
        "history.db",
        "logs",
        "models",
        "settings_store.json",
    ];

    #[test]
    fn a_fresh_install_has_nothing_to_move() {
        let folders = Folders::new("fresh");

        assert_eq!(folders.run(), None);
        assert!(!folders.new.exists());
        assert!(!folders.old.exists());
    }

    #[test]
    fn old_data_moves_into_a_missing_new_folder() {
        let folders = Folders::new("moves").with_old_data();

        let report = folders.run().expect("the data is moved");

        assert_eq!(report.moved, DATA);
        assert!(report.failed.is_empty());
        assert_eq!(report.from, folders.old);
        assert_eq!(report.to, folders.new);
        assert_eq!(names(&folders.new), DATA);
        assert_eq!(
            read(&folders.new.join("settings_store.json")),
            "old settings"
        );
        assert_eq!(read(&folders.new.join("history.db")), "old history");
        assert_eq!(read(&folders.new.join("audio/parrot-100.wav")), "old audio");
        assert_eq!(
            read(&folders.new.join("models/kokoro/model.onnx")),
            "old model"
        );
        // Moved, not copied: only the logs are left.
        assert_eq!(names(&folders.old), ["logs"]);
    }

    #[test]
    fn old_data_moves_into_an_empty_new_folder() {
        let folders = Folders::new("empty-new").with_old_data();
        fs::create_dir_all(&folders.new).unwrap();

        let report = folders.run().expect("the data is moved");

        assert_eq!(report.moved, DATA);
        assert_eq!(names(&folders.new), DATA);
    }

    #[test]
    fn what_fails_to_move_stays_and_the_rest_is_kept() {
        let folders = Folders::new("partial").with_old_data();

        // The model is in use, say.
        let report = move_entries(&folders.old, &folders.new, |from, to| {
            if from.ends_with("models") {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "in use"))
            } else {
                fs::rename(from, to)
            }
        })
        .expect("the rest is moved");

        assert_eq!(report.moved, ["audio", "history.db", "settings_store.json"]);
        assert_eq!(
            report.failed,
            [("models".to_string(), "in use".to_string())]
        );
        assert_eq!(
            names(&folders.new),
            ["audio", "history.db", "settings_store.json"]
        );
        assert_eq!(names(&folders.old), ["logs", "models"]);
        assert_eq!(
            read(&folders.old.join("models/kokoro/model.onnx")),
            "old model"
        );

        // The next start doesn't try again: the new folder holds data now.
        assert_eq!(folders.run(), None);
        assert_eq!(names(&folders.old), ["logs", "models"]);
    }

    #[test]
    fn a_new_folder_that_cant_be_made_leaves_everything_in_place() {
        let folders = Folders::new("no-new-folder").with_old_data();
        // A file where the new folder's parent should be.
        let blocked = folders.root.join("file").join("new");
        write(&folders.root.join("file"), "");

        let report = move_entries(&folders.old, &blocked, |from, to| fs::rename(from, to))
            .expect("the failure is reported");

        assert!(report.moved.is_empty());
        let failed: Vec<&str> = report.failed.iter().map(|(name, _)| &**name).collect();
        assert_eq!(failed, DATA);
        assert_eq!(names(&folders.old), DATA_AND_LOGS);
    }

    #[test]
    fn data_already_in_the_new_folder_is_never_touched() {
        let folders = Folders::new("migrated").with_old_data();
        write(&folders.new.join("settings_store.json"), "new settings");

        assert_eq!(folders.run(), None);

        assert_eq!(names(&folders.new), ["settings_store.json"]);
        assert_eq!(
            read(&folders.new.join("settings_store.json")),
            "new settings"
        );
        assert_eq!(names(&folders.old), DATA_AND_LOGS);
    }

    #[test]
    fn a_second_start_moves_nothing() {
        let folders = Folders::new("second-start").with_old_data();
        assert!(folders.run().is_some());
        // The old program ran once more and wrote settings again.
        write(&folders.old.join("settings_store.json"), "newer old");

        assert_eq!(folders.run(), None);

        assert_eq!(
            read(&folders.new.join("settings_store.json")),
            "old settings"
        );
        assert_eq!(read(&folders.old.join("settings_store.json")), "newer old");
    }

    #[test]
    fn an_old_folder_with_only_logs_has_nothing_to_move() {
        let folders = Folders::new("only-logs");
        write(&folders.old.join("logs/parrot.log"), "old log");

        assert_eq!(folders.run(), None);
        assert!(!folders.new.exists());
    }

    #[test]
    fn only_this_apps_identifier_takes_over_parrots() {
        assert_eq!(
            old_identifier("com.hypnagogia.parrottempo").as_deref(),
            Some("com.rishiskhare.parrot")
        );
        assert_eq!(
            old_identifier("com.hypnagogia.parrottempo.test").as_deref(),
            Some("com.rishiskhare.parrot.test")
        );
        assert_eq!(old_identifier("com.rishiskhare.parrot"), None);
        assert_eq!(old_identifier("com.example.other"), None);
    }

    #[test]
    fn the_identifier_is_the_one_in_the_tauri_config() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], IDENTIFIER);
    }
}
