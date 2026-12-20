//! The folder tree in the sidebar.

use crate::markdown::is_markdown_name;
use eframe::egui::{Button, CollapsingHeader, Ui};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(2);

struct Entry {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

#[derive(Default)]
pub struct FileTree {
    pub root: Option<PathBuf>,
    listings: HashMap<PathBuf, (Instant, Vec<Entry>)>,
}

impl FileTree {
    pub fn set_root(&mut self, root: PathBuf) {
        self.root = Some(root);
        self.listings.clear();
    }

    /// Returns the file the user picked.
    pub fn show(&mut self, ui: &mut Ui, current: Option<&Path>) -> Option<PathBuf> {
        let root = self.root.clone()?;
        let mut picked = None;
        self.folder(ui, &root, current, &mut picked);
        picked
    }

    fn folder(
        &mut self,
        ui: &mut Ui,
        dir: &Path,
        current: Option<&Path>,
        picked: &mut Option<PathBuf>,
    ) {
        // Taken out while drawing, because drawing subfolders needs `self`.
        let (read, entries) = match self.listings.remove(dir) {
            Some(listing) if listing.0.elapsed() < REFRESH => listing,
            _ => (Instant::now(), list(dir)),
        };
        if entries.is_empty() {
            ui.weak("No Markdown files here");
        }
        for entry in &entries {
            if entry.is_dir {
                CollapsingHeader::new(&entry.name)
                    .id_salt(&entry.path)
                    .show(ui, |ui| self.folder(ui, &entry.path, current, picked));
            } else {
                let selected = current == Some(&entry.path);
                let label = ui
                    .add(Button::selectable(selected, entry.name.as_str()).truncate())
                    .on_hover_text(entry.path.display().to_string());
                if label.clicked() {
                    *picked = Some(entry.path.clone());
                }
            }
        }
        self.listings.insert(dir.to_owned(), (read, entries));
    }
}

/// Folders first, then Markdown files; hidden entries are left out.
fn list(dir: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = read
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = path.is_dir();
            (!name.starts_with('.') && (is_dir || is_markdown_name(&name))).then_some(Entry {
                path,
                name,
                is_dir,
            })
        })
        .collect();
    entries.sort_by_key(|e| (!e.is_dir, e.name.to_lowercase()));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_folders_then_markdown_only() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.md", "A.markdown", "c.txt", ".hidden.md"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        std::fs::create_dir(dir.path().join("z")).unwrap();
        let names: Vec<_> = list(dir.path()).into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["z", "A.markdown", "b.md"]);
    }
}
