//! An open file: loading, safe saving and noticing changes made elsewhere.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq)]
struct Stamp {
    modified: SystemTime,
    len: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        Some(Self {
            modified: meta.modified().ok()?,
            len: meta.len(),
        })
    }
}

#[derive(Default)]
pub struct Document {
    pub path: Option<PathBuf>,
    /// Always uses `\n`; the original line endings come back on save.
    pub text: String,
    saved: String,
    stamp: Option<Stamp>,
    crlf: bool,
    bom: bool,
}

impl Document {
    pub fn open(path: &Path) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        let stamp = Stamp::of(&path);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            // `quill new-note.md` starts a file that does not exist yet.
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let raw = String::from_utf8(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not a UTF-8 text file"))?;
        let (bom, body) = match raw.strip_prefix('\u{feff}') {
            Some(body) => (true, body),
            None => (false, raw.as_str()),
        };
        // Files with mixed endings are left exactly as they are.
        let newlines = body.matches('\n').count();
        let crlf = newlines > 0 && body.matches("\r\n").count() == newlines;
        let text = match crlf {
            true => body.replace("\r\n", "\n"),
            false => body.to_owned(),
        };
        Ok(Self {
            path: Some(path),
            saved: text.clone(),
            text,
            stamp,
            crlf,
            bom,
        })
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.saved
    }

    pub fn name(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map_or_else(
            || "Untitled".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    pub fn dir(&self) -> Option<&Path> {
        self.path.as_deref()?.parent()
    }

    /// Whether another program wrote the file since it was loaded or saved.
    pub fn changed_on_disk(&self) -> bool {
        let Some(path) = &self.path else { return false };
        match Stamp::of(path) {
            Some(now) => self.stamp.as_ref() != Some(&now),
            None => false,
        }
    }

    /// Accepts the version on disk as known, so the next save replaces it.
    pub fn keep_mine(&mut self) {
        self.stamp = self.path.as_deref().and_then(Stamp::of);
    }

    pub fn save_as(&mut self, path: &Path) -> io::Result<()> {
        let mut out = String::with_capacity(self.text.len() + 3);
        if self.bom {
            out.push('\u{feff}');
        }
        match self.crlf {
            true => out.push_str(&self.text.replace('\n', "\r\n")),
            false => out.push_str(&self.text),
        }
        let path = std::path::absolute(path)?;
        write_atomic(&path, out.as_bytes())?;
        self.stamp = Stamp::of(&path);
        self.saved = self.text.clone();
        self.path = Some(path);
        Ok(())
    }
}

/// Writes beside the target and renames over it, so that a crash or a full
/// disk never leaves half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Write through symlinks instead of replacing them.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let existing = fs::metadata(&target).ok();
    if existing
        .as_ref()
        .is_some_and(|m| m.permissions().readonly())
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the file is read-only",
        ));
    }
    let dir = target.parent().unwrap_or(Path::new("."));
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        if let Some(meta) = &existing {
            file.set_permissions(meta.permissions())?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, &target)
    })();
    if result.is_err() {
        _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_endings_and_bom_survive_a_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        for original in ["\u{feff}a\r\nb\r\n", "a\nb", "a\r\nb\n", ""] {
            fs::write(&path, original).unwrap();
            let mut doc = Document::open(&path).unwrap();
            assert!(!doc.is_dirty());
            doc.save_as(&path).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
    }

    #[test]
    fn saving_clears_dirty_and_leaves_no_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new.md");
        let mut doc = Document::open(&path).unwrap();
        doc.text.push_str("привет");
        assert!(doc.is_dirty());
        doc.save_as(&path).unwrap();
        assert!(!doc.is_dirty() && !doc.changed_on_disk());
        assert_eq!(fs::read_to_string(&path).unwrap(), "привет");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn outside_changes_are_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "one").unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert!(!doc.changed_on_disk());
        fs::write(&path, "longer").unwrap();
        assert!(doc.changed_on_disk());
        doc.keep_mine();
        assert!(!doc.changed_on_disk());
    }

    #[test]
    fn binary_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(Document::open(&path).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_and_permissions_are_kept() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.md");
        let link = dir.path().join("link.md");
        fs::write(&real, "a").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&real, &link).unwrap();
        let mut doc = Document::open(&link).unwrap();
        doc.text = "b".into();
        doc.save_as(&link).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "b");
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
