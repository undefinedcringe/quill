use super::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use tempfile::TempDir;

struct Fixture {
    ui: Harness<'static, App>,
    dir: TempDir,
}

impl Fixture {
    fn new(text: &str, mode: Mode) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        fs::write(&path, text).unwrap();
        let mut ui = Harness::builder()
            .with_size([1100.0, 700.0])
            .with_max_steps(200)
            .build_eframe(move |cc| {
                let mut app = App::new(cc, Some(path));
                app.set_mode(mode);
                app
            });
        ui.run();
        Self { ui, dir }
    }

    fn text(&self) -> &str {
        &self.ui.state().doc.text
    }

    fn on_disk(&self) -> String {
        fs::read_to_string(self.dir.path().join("note.md")).unwrap()
    }

    fn ctrl(&mut self, key: Key) {
        self.ui.key_press_modifiers(Modifiers::COMMAND, key);
        self.ui.run();
    }

    fn key(&mut self, key: Key) {
        self.ui.key_press(key);
        self.ui.run();
    }

    fn type_text(&mut self, text: &str) {
        self.ui.event(Event::Text(text.to_owned()));
        self.ui.run();
    }

    fn click(&mut self, label: &str) {
        self.ui.get_by_label(label).click();
        self.ui.run();
    }

    fn select(&mut self, range: Range<usize>) {
        let app = self.ui.state();
        let (id, range) = (app.editor_id(), char_range(&app.doc.text, &range));
        let mut state = egui::text_edit::TextEditState::load(&self.ui.ctx, id).unwrap();
        state.cursor.set_char_range(Some(range));
        state.store(&self.ui.ctx, id);
        self.ui.run();
    }

    fn link(&mut self, url: &str) {
        let ctx = self.ui.ctx.clone();
        self.ui.state_mut().open_link(&ctx, url);
        self.ui.run();
    }

    fn message(&self) -> &str {
        self.ui.state().message.as_ref().map_or("", |m| &m.0)
    }
}

#[test]
fn ticking_a_box_on_the_page_edits_the_source() {
    let mut f = Fixture::new("- [ ] milk\n- [x] bread\n", Mode::Read);
    f.ui.get_by_role_and_label(egui::accesskit::Role::CheckBox, "milk")
        .click();
    f.ui.run();
    assert_eq!(f.text(), "- [x] milk\n- [x] bread\n");
    f.ctrl(Key::S);
    assert_eq!(f.on_disk(), f.text());
    assert!(!f.ui.state().doc.is_dirty());
}

#[test]
fn typing_continues_lists_and_undo_restores() {
    let mut f = Fixture::new("- один", Mode::Edit);
    let end = f.text().len();
    f.select(end..end);
    f.key(Key::Enter);
    assert_eq!(f.text(), "- один\n- ");
    f.type_text("два");
    assert_eq!(f.text(), "- один\n- два");
    f.key(Key::Enter);
    f.key(Key::Enter);
    assert_eq!(f.text(), "- один\n- два\n");
}

#[test]
fn bold_is_one_undo_step() {
    let mut f = Fixture::new("a слово b", Mode::Split);
    f.select(2..12);
    f.ctrl(Key::B);
    assert_eq!(f.text(), "a **слово** b");
    f.ctrl(Key::Z);
    assert_eq!(f.text(), "a слово b");
}

#[test]
fn tab_indents_a_list_item() {
    let mut f = Fixture::new("- a", Mode::Edit);
    f.select(3..3);
    f.key(Key::Tab);
    assert_eq!(f.text(), "  - a");
}

#[test]
fn unsaved_edits_are_never_dropped_silently() {
    let mut f = Fixture::new("one", Mode::Edit);
    fs::write(f.dir.path().join("other.md"), "two").unwrap();
    f.type_text("X");
    assert_eq!(f.text(), "Xone");
    f.link("other.md");
    f.click("Cancel");
    assert_eq!(f.text(), "Xone");
    f.link("other.md");
    f.click("Save");
    assert_eq!(f.text(), "two");
    assert_eq!(f.on_disk(), "Xone");
}

#[test]
fn outside_changes_reload_clean_files_and_protect_dirty_ones() {
    let mut f = Fixture::new("one", Mode::Edit);
    let path = f.dir.path().join("note.md");
    let check = |f: &mut Fixture| {
        f.ui.state_mut().disk_checked = Instant::now().checked_sub(DISK_CHECK * 2).unwrap();
        f.ui.run();
    };
    fs::write(&path, "changed").unwrap();
    check(&mut f);
    assert_eq!(f.text(), "changed");

    f.ui.state_mut().editor_focus = true;
    f.ui.run();
    f.type_text("X");
    fs::write(&path, "changed again").unwrap();
    check(&mut f);
    f.ctrl(Key::S);
    assert_eq!(f.on_disk(), "changed again");
    f.click("Keep my version");
    f.ctrl(Key::S);
    assert_eq!(f.on_disk(), "Xchanged");
}

#[test]
fn links_open_notes_but_never_programs() {
    let mut f = Fixture::new("# A\n\ntext", Mode::Read);
    fs::write(f.dir.path().join("my note.md"), "two").unwrap();
    fs::write(f.dir.path().join("run.sh"), "").unwrap();
    for url in ["run.sh", "file:///bin/sh", "javascript:alert(1)"] {
        f.link(url);
        assert!(f.message().starts_with("Quill only opens"), "{url}");
    }
    f.link("missing.md");
    assert!(f.message().starts_with("File not found"));
    f.link("my%20note.md#part");
    assert_eq!(f.text(), "two");
}

#[test]
fn outline_and_search_move_the_page() {
    let filler = "word\n\n".repeat(150);
    let text = format!("# Top\n\n{filler}# Middle\n\n{filler}needle\n\n{filler}");
    let middle = text.find("# Middle").unwrap();
    let needle = text.find("needle").unwrap();
    let mut f = Fixture::new(&text, Mode::Read);
    f.click("Outline");
    f.ui.get_by_role_and_label(egui::accesskit::Role::Button, "Middle")
        .click();
    f.ui.run();
    assert_eq!(f.ui.state().reader.at, middle);
    f.ctrl(Key::F);
    f.type_text("NEEDLE");
    assert_eq!(f.ui.state().reader.at, needle);
    f.key(Key::Escape);
    assert!(f.ui.state().find.is_none());
}

#[test]
fn resizing_keeps_the_place_in_a_long_document() {
    let long = "Some words that wrap differently when the window is narrow. ".repeat(6);
    let text = (0..400)
        .map(|i| format!("## Part {i}\n\n{long}\n\n"))
        .collect::<String>();
    let target = text.find("## Part 300\n").unwrap();
    let mut f = Fixture::new(&text, Mode::Read);
    f.ui.state_mut().go_to(target);
    f.ui.run();
    assert_eq!(f.ui.state().reader.at, target);
    f.ui.set_size(egui::vec2(620.0, 700.0));
    f.ui.run();
    assert_eq!(f.ui.state().reader.at, target);
}

/// Every prefix of a document must lay out: that is what typing looks like.
#[test]
fn half_typed_documents_never_panic() {
    let text = include_str!("../examples/tour.md");
    let mut f = Fixture::new("", Mode::Split);
    let ends: Vec<_> = text.char_indices().map(|(i, _)| i).step_by(37).collect();
    for end in ends {
        f.ui.state_mut().doc.text = text[..end].to_owned();
        f.ui.step();
    }
}

/// `QUILL_SHOTS=dir cargo test shots -- --ignored` renders the interface.
#[test]
#[ignore = "writes screenshots"]
fn shots() {
    let out = PathBuf::from(std::env::var("QUILL_SHOTS").unwrap());
    // The status bar shows the path, so render from a folder that names nobody.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let examples = std::env::temp_dir().join("quill/examples");
    fs::create_dir_all(examples.join("images")).unwrap();
    for file in ["tour.md", "images/waves.png"] {
        fs::copy(source.join(file), examples.join(file)).unwrap();
    }
    let tour = examples.join("tour.md");
    for (name, theme, mode, jump, size) in [
        (
            "read-light",
            egui::Theme::Light,
            Mode::Read,
            "# A",
            [1180.0, 900.0],
        ),
        (
            "read-dark",
            egui::Theme::Dark,
            Mode::Read,
            "## Quotes",
            [1180.0, 900.0],
        ),
        (
            "split-dark",
            egui::Theme::Dark,
            Mode::Split,
            "# A",
            [1180.0, 780.0],
        ),
        (
            "tables-light",
            egui::Theme::Light,
            Mode::Read,
            "## Code",
            [1180.0, 900.0],
        ),
        (
            "narrow-light",
            egui::Theme::Light,
            Mode::Split,
            "## Tables",
            [640.0, 700.0],
        ),
        (
            "welcome-light",
            egui::Theme::Light,
            Mode::Read,
            "",
            [900.0, 600.0],
        ),
    ] {
        let path = (!jump.is_empty()).then(|| tour.clone());
        let mut ui = Harness::builder()
            .with_size(size)
            .with_max_steps(200)
            .with_pixels_per_point(1.25)
            .with_theme(theme)
            .wgpu()
            .build_eframe(move |cc| {
                let mut app = App::new(cc, path);
                app.mode = mode;
                if mode == Mode::Split {
                    app.side = Side::Outline;
                }
                app
            });
        ui.run();
        if let Some(offset) = ui.state().doc.text.find(jump) {
            ui.state_mut().go_to(offset);
        }
        ui.run();
        ui.render()
            .unwrap()
            .save(out.join(format!("{name}.png")))
            .unwrap();
    }
}
