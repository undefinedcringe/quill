use crate::document::Document;
use crate::files::FileTree;
use crate::markdown::{self, Parsed, is_markdown_name, percent_decode};
use crate::reader::{Action, Page, Reader};
use crate::theme::{self, Palette, named};
use crate::{edit, highlight};
use eframe::egui::text::{CCursor, CCursorRange, LayoutJob};
use eframe::egui::{
    self, Align, Button, CentralPanel, Context, Event, Frame, Id, Key, KeyboardShortcut, Layout,
    Margin, Modal, Modifiers, OpenUrl, Panel, RichText, ScrollArea, TextBuffer, TextEdit,
    ThemePreference, Ui, ViewportCommand,
};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

const BODY_SIZE: f32 = 17.0;
const EDITOR_SIZE: f32 = 14.5;
const DISK_CHECK: Duration = Duration::from_secs(1);
const MAX_RECENT: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Read,
    Split,
    Edit,
}

impl Mode {
    const ALL: [(Self, &'static str, Key); 3] = [
        (Self::Read, "Read", Key::Num1),
        (Self::Split, "Split", Key::Num2),
        (Self::Edit, "Edit", Key::Num3),
    ];
}

const THEMES: [(ThemePreference, &str); 3] = [
    (ThemePreference::System, "Match system"),
    (ThemePreference::Light, "Light"),
    (ThemePreference::Dark, "Dark"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Files,
    Outline,
}

/// What to do once unsaved changes are dealt with.
#[derive(Clone)]
enum Next {
    New,
    Open(PathBuf),
    Reload,
    Quit,
}

#[derive(Clone, Copy)]
enum Dialog {
    Open,
    Folder,
    Save,
}

#[derive(Clone, Copy)]
enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    Heading,
    Bullets,
    Tasks,
    Quote,
}

struct Find {
    query: String,
    hits: Vec<Range<usize>>,
    current: usize,
    focus: bool,
}

pub struct App {
    doc: Document,
    /// Changes with every opened document, so undo history never crosses files.
    doc_id: u64,
    parsed: Parsed,
    parsed_text: String,
    words: usize,
    reader: Reader,
    mode: Mode,
    theme: ThemePreference,
    sidebar: bool,
    side: Side,
    files: FileTree,
    recent: Vec<PathBuf>,
    find: Option<Find>,
    /// Source offset the editor should scroll to on the next frame.
    editor_jump: Option<usize>,
    editor_focus: bool,
    editor_scroll: f32,
    editor_job: Option<(bool, LayoutJob)>,
    cursor: Range<usize>,
    dialog: Option<(Dialog, Receiver<Option<PathBuf>>)>,
    confirm: Option<Next>,
    after_save: Option<Next>,
    quitting: bool,
    disk_changed: bool,
    disk_checked: Instant,
    message: Option<(String, bool, Instant)>,
    title: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Self {
        theme::install(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let stored = |key: &str| cc.storage.and_then(|s| s.get_string(key));
        let mode = stored("mode");
        let theme = stored("theme");
        let mut app = Self {
            doc: Document::default(),
            doc_id: 0,
            parsed: Parsed::default(),
            parsed_text: String::new(),
            words: 0,
            reader: Reader::default(),
            mode: Mode::ALL
                .iter()
                .find(|(_, name, _)| mode.as_deref() == Some(name))
                .map_or(Mode::Read, |(mode, ..)| *mode),
            theme: THEMES
                .iter()
                .find(|(_, name)| theme.as_deref() == Some(name))
                .map_or(ThemePreference::System, |(theme, _)| *theme),
            sidebar: stored("sidebar").as_deref() != Some("false"),
            side: Side::Files,
            files: FileTree::default(),
            recent: stored("recent")
                .unwrap_or_default()
                .lines()
                .map(PathBuf::from)
                .collect(),
            find: None,
            editor_jump: None,
            editor_focus: false,
            editor_scroll: 0.0,
            editor_job: None,
            cursor: 0..0,
            dialog: None,
            confirm: None,
            after_save: None,
            quitting: false,
            disk_changed: false,
            disk_checked: Instant::now(),
            message: None,
            title: String::new(),
        };
        cc.egui_ctx.set_theme(app.theme);
        match path {
            Some(path) if path.is_dir() => app.open_folder(&path),
            Some(path) => app.open(&path),
            None => {}
        }
        app
    }

    // ---- documents -------------------------------------------------------

    fn say(&mut self, text: impl Into<String>, error: bool) {
        self.message = Some((text.into(), error, Instant::now()));
    }

    fn show_document(&mut self, doc: Document) {
        self.doc = doc;
        self.doc_id += 1;
        self.reader.reset();
        self.cursor = 0..0;
        self.editor_jump = Some(0);
        self.disk_changed = false;
        self.message = None;
        if let Some(find) = &mut self.find {
            find.current = 0;
        }
        self.refresh();
    }

    fn open(&mut self, path: &Path) {
        match Document::open(path) {
            Ok(doc) => {
                let exists = path.exists();
                self.show_document(doc);
                if !exists {
                    self.mode = Mode::Edit;
                    self.editor_focus = true;
                }
                if let Some(path) = self.doc.path.clone() {
                    self.remember(&path);
                }
            }
            Err(e) => self.say(format!("Could not open {}: {e}", path.display()), true),
        }
    }

    fn open_folder(&mut self, path: &Path) {
        if let Ok(path) = std::path::absolute(path) {
            self.files.set_root(path);
            self.side = Side::Files;
            self.sidebar = true;
        }
    }

    /// Adds to the recent list and makes sure the sidebar shows the file.
    fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(MAX_RECENT);
        let shown = self
            .files
            .root
            .as_ref()
            .is_some_and(|r| path.starts_with(r));
        if !shown && let Some(dir) = path.parent() {
            self.files.set_root(dir.to_owned());
        }
    }

    fn request(&mut self, ctx: &Context, next: Next) {
        if self.doc.is_dirty() {
            self.confirm = Some(next);
        } else {
            self.proceed(ctx, next);
        }
    }

    fn proceed(&mut self, ctx: &Context, next: Next) {
        match next {
            Next::New => {
                self.show_document(Document::default());
                if self.mode == Mode::Read {
                    self.mode = Mode::Split;
                }
                self.editor_focus = true;
            }
            Next::Open(path) => self.open(&path),
            Next::Reload => self.reload(),
            Next::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    /// Loads the version on disk but keeps the reading position.
    fn reload(&mut self) {
        let Some(path) = self.doc.path.clone() else {
            return;
        };
        let at = self.reader.at;
        match Document::open(&path) {
            Ok(doc) => {
                self.show_document(doc);
                self.go_to(at);
                self.say("Reloaded from disk", false);
            }
            Err(e) => {
                // Do not try again every second.
                self.doc.keep_mine();
                self.say(format!("Could not reload: {e}"), true);
            }
        }
    }

    fn save(&mut self, ctx: &Context) {
        match self.doc.path.clone() {
            None => self.start_dialog(ctx, Dialog::Save),
            Some(_) if self.doc.changed_on_disk() => {
                self.disk_changed = true;
                self.after_save = None;
                self.say("Not saved: the file changed on disk", true);
            }
            Some(path) => self.save_to(ctx, &path),
        }
    }

    fn save_to(&mut self, ctx: &Context, path: &Path) {
        match self.doc.save_as(path) {
            Ok(()) => {
                self.disk_changed = false;
                self.say("Saved", false);
                self.remember(path);
                if let Some(next) = self.after_save.take() {
                    self.proceed(ctx, next);
                }
            }
            Err(e) => {
                self.after_save = None;
                self.say(format!("Could not save {}: {e}", path.display()), true);
            }
        }
    }

    fn start_dialog(&mut self, ctx: &Context, kind: Dialog) {
        if self.dialog.is_some() {
            return;
        }
        let dir = self
            .doc
            .dir()
            .map(Path::to_owned)
            .or(self.files.root.clone());
        let name = match &self.doc.path {
            Some(_) => self.doc.name(),
            None => "Untitled.md".to_owned(),
        };
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        // The system dialog blocks, so it waits on its own thread.
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new();
            if let Some(dir) = dir {
                dialog = dialog.set_directory(dir);
            }
            let markdown = ["md", "markdown", "mdown", "mkd"];
            let picked = match kind {
                Dialog::Open => dialog
                    .add_filter("Markdown", &markdown)
                    .add_filter("All files", &["*"])
                    .pick_file(),
                Dialog::Folder => dialog.pick_folder(),
                Dialog::Save => dialog
                    .add_filter("Markdown", &markdown)
                    .set_file_name(name)
                    .save_file(),
            };
            _ = sender.send(picked);
            ctx.request_repaint();
        });
        self.dialog = Some((kind, receiver));
    }

    fn poll_dialog(&mut self, ctx: &Context) {
        let Some((kind, receiver)) = &self.dialog else {
            return;
        };
        let kind = *kind;
        let picked = match receiver.try_recv() {
            Ok(picked) => picked,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        self.dialog = None;
        match (kind, picked) {
            (Dialog::Open, Some(path)) => self.request(ctx, Next::Open(path)),
            (Dialog::Folder, Some(path)) => self.open_folder(&path),
            (Dialog::Save, Some(mut path)) => {
                if path.extension().is_none() && !path.with_extension("md").exists() {
                    path.set_extension("md");
                }
                self.save_to(ctx, &path);
            }
            (Dialog::Save, None) => self.after_save = None,
            _ => {}
        }
    }

    fn check_disk(&mut self) {
        if self.disk_checked.elapsed() < DISK_CHECK {
            return;
        }
        self.disk_checked = Instant::now();
        if !self.disk_changed && self.doc.changed_on_disk() {
            if self.doc.is_dirty() {
                self.disk_changed = true;
            } else {
                self.reload();
            }
        }
    }

    /// Brings everything derived from the text up to date.
    fn refresh(&mut self) {
        if self.parsed_text == self.doc.text {
            return;
        }
        self.parsed = markdown::parse(&self.doc.text);
        self.words = self
            .doc
            .text
            .split_whitespace()
            .filter(|w| w.chars().any(char::is_alphanumeric))
            .count();
        self.parsed_text.clone_from(&self.doc.text);
        self.search();
    }

    // ---- navigation ------------------------------------------------------

    fn go_to(&mut self, offset: usize) {
        self.reader.jump = Some(offset);
        self.editor_jump = Some(offset);
    }

    fn set_mode(&mut self, mode: Mode) {
        if mode == self.mode {
            return;
        }
        // Newly shown panes open at the place that was being read.
        match self.mode {
            Mode::Read => self.editor_jump = Some(self.reader.at),
            Mode::Edit => self.reader.jump = Some(self.cursor.start),
            Mode::Split => {}
        }
        self.editor_focus = mode != Mode::Read;
        self.mode = mode;
    }

    fn open_link(&mut self, ctx: &Context, url: &str) {
        if let Some(fragment) = url.strip_prefix('#') {
            return match markdown::find_anchor(&self.parsed.headings, fragment) {
                Some(offset) => self.go_to(offset),
                None => self.say(format!("No heading matches #{fragment}"), true),
            };
        }
        let scheme = url.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
        if matches!(scheme.as_deref(), Some("http" | "https" | "mailto")) {
            return ctx.open_url(OpenUrl::new_tab(url));
        }
        // Documents are untrusted: a link may open another note, but never
        // launch a program or an arbitrary file.
        let file = percent_decode(url.split('#').next().unwrap_or_default());
        if !is_markdown_name(&file) {
            return self.say(
                format!("Quill only opens Markdown and web links: {url}"),
                true,
            );
        }
        let path = self
            .doc
            .dir()
            .map_or_else(|| PathBuf::from(&file), |dir| dir.join(&file));
        match path.is_file() {
            true => self.request(ctx, Next::Open(path)),
            false => self.say(format!("File not found: {}", path.display()), true),
        }
    }

    fn search(&mut self) {
        if let Some(find) = &mut self.find {
            find.hits = edit::find_all(&self.doc.text, &find.query);
            find.current = find.current.min(find.hits.len().saturating_sub(1));
        }
        self.editor_job = None;
    }

    fn step_hit(&mut self, backwards: bool) {
        let Some(find) = &mut self.find else { return };
        let count = find.hits.len();
        if count == 0 {
            return;
        }
        find.current = (find.current + if backwards { count - 1 } else { 1 }) % count;
        let at = find.hits[find.current].start;
        self.editor_job = None;
        self.go_to(at);
    }

    fn open_find(&mut self) {
        self.find
            .get_or_insert(Find {
                query: String::new(),
                hits: Vec::new(),
                current: 0,
                focus: true,
            })
            .focus = true;
    }

    fn close_find(&mut self) {
        self.find = None;
        self.editor_job = None;
        self.editor_focus = self.mode != Mode::Read;
    }

    // ---- editing ---------------------------------------------------------

    fn editor_id(&self) -> Id {
        Id::unique(("editor", self.doc_id))
    }

    /// Runs an edit on the selection as one undo step.
    fn apply(
        &mut self,
        ctx: &Context,
        operation: impl FnOnce(&mut String, Range<usize>) -> Range<usize>,
    ) {
        let id = self.editor_id();
        let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        let range = state.cursor.char_range().unwrap_or_default();
        let mut undoer = state.undoer();
        undoer.add_undo(&(range, self.doc.text.clone()));
        let after = operation(&mut self.doc.text, byte_range(&self.parsed_text, &range));
        let after = char_range(&self.doc.text, &after);
        undoer.add_undo(&(after, self.doc.text.clone()));
        state.set_undoer(undoer);
        state.cursor.set_char_range(Some(after));
        state.store(ctx, id);
        self.editor_focus = true;
        self.refresh();
    }

    fn format(&mut self, ctx: &Context, format: Format) {
        self.apply(ctx, |text, sel| match format {
            Format::Bold => edit::toggle_wrap(text, sel, "**"),
            Format::Italic => edit::toggle_wrap(text, sel, "*"),
            Format::Strike => edit::toggle_wrap(text, sel, "~~"),
            Format::Code => edit::toggle_wrap(text, sel, "`"),
            Format::Link => edit::insert_link(text, sel),
            Format::Heading => edit::cycle_heading(text, sel),
            Format::Bullets => edit::toggle_prefix(text, sel, "- "),
            Format::Tasks => edit::toggle_prefix(text, sel, "- [ ] "),
            Format::Quote => edit::toggle_prefix(text, sel, "> "),
        });
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.confirm.is_some() {
            return;
        }
        let pressed = |modifiers: Modifiers, key: Key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
        };
        let ctrl = Modifiers::COMMAND;
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        // Longer combinations first: matching ignores extra Shift.
        if pressed(ctrl_shift, Key::O) {
            self.start_dialog(ctx, Dialog::Folder);
        }
        if pressed(ctrl_shift, Key::S) {
            self.start_dialog(ctx, Dialog::Save);
        }
        if pressed(ctrl, Key::O) {
            self.start_dialog(ctx, Dialog::Open);
        }
        if pressed(ctrl, Key::S) {
            self.save(ctx);
        }
        if pressed(ctrl, Key::N) {
            self.request(ctx, Next::New);
        }
        if pressed(ctrl, Key::F) {
            self.open_find();
        }
        if pressed(ctrl, Key::Backslash) {
            self.sidebar = !self.sidebar;
        }
        for (mode, _, key) in Mode::ALL {
            if pressed(ctrl, key) {
                self.set_mode(mode);
            }
        }
        if self.find.is_some() && pressed(Modifiers::NONE, Key::Escape) {
            self.close_find();
        }
        if self.mode != Mode::Read {
            for (format, key) in [
                (Format::Bold, Key::B),
                (Format::Italic, Key::I),
                (Format::Link, Key::K),
            ] {
                if pressed(ctrl, key) {
                    self.format(ctx, format);
                }
            }
        }
    }

    // ---- interface -------------------------------------------------------

    fn top_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if ui
                .selectable_label(self.sidebar, "Sidebar")
                .on_hover_text("Ctrl+\\")
                .clicked()
            {
                self.sidebar = !self.sidebar;
            }
            ui.menu_button("File", |ui| self.file_menu(ui));
            ui.menu_button("Theme", |ui| {
                for (theme, name) in THEMES {
                    if ui.selectable_value(&mut self.theme, theme, name).clicked() {
                        ctx.set_theme(theme);
                    }
                }
            });
            if ui.button("Find").on_hover_text("Ctrl+F").clicked() {
                self.open_find();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (mode, name, key) in Mode::ALL.into_iter().rev() {
                    if ui
                        .selectable_label(self.mode == mode, name)
                        .on_hover_text(format!("Ctrl+{}", key.name()))
                        .clicked()
                    {
                        self.set_mode(mode);
                    }
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add_space(8.0);
                    let name = RichText::new(self.doc.name()).font(named(theme::SANS_BOLD, 14.0));
                    ui.add(egui::Label::new(name).truncate());
                    if self.doc.is_dirty() {
                        ui.weak("Unsaved");
                    }
                });
            });
        });
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.set_min_width(210.0);
        let item = |ui: &mut Ui, name: &str, keys: &str| {
            ui.add(Button::new(name).shortcut_text(keys)).clicked()
        };
        if item(ui, "New", "Ctrl+N") {
            self.request(&ctx, Next::New);
        }
        if item(ui, "Open…", "Ctrl+O") {
            self.start_dialog(&ctx, Dialog::Open);
        }
        if item(ui, "Open folder…", "Ctrl+Shift+O") {
            self.start_dialog(&ctx, Dialog::Folder);
        }
        ui.separator();
        if item(ui, "Save", "Ctrl+S") {
            self.save(&ctx);
        }
        if item(ui, "Save as…", "Ctrl+Shift+S") {
            self.start_dialog(&ctx, Dialog::Save);
        }
        if !self.recent.is_empty() {
            ui.separator();
            if let Some(path) = recent_list(ui, &self.recent) {
                self.request(&ctx, Next::Open(path));
            }
        }
    }

    fn find_bar(&mut self, ui: &mut Ui) {
        let Some(find) = &mut self.find else { return };
        let (mut step, mut changed, mut close) = (None, false, false);
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut find.query)
                    .id(Id::unique("find"))
                    .hint_text("Find in document")
                    .desired_width(260.0),
            );
            if std::mem::take(&mut find.focus) {
                field.request_focus();
            }
            changed = field.changed();
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                step = Some(ui.input(|i| i.modifiers.shift));
                field.request_focus();
            }
            if ui.button("Previous").on_hover_text("Shift+Enter").clicked() {
                step = Some(true);
            }
            if ui.button("Next").on_hover_text("Enter").clicked() {
                step = Some(false);
            }
            if !find.query.is_empty() {
                ui.weak(match find.hits.len() {
                    0 => "No matches".to_owned(),
                    n => format!("{} of {n}", find.current + 1),
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button("Close").on_hover_text("Esc").clicked();
            });
        });
        if changed {
            find.current = 0;
            self.search();
            let first = self
                .find
                .as_ref()
                .and_then(|f| f.hits.first())
                .map(|h| h.start);
            if let Some(at) = first {
                self.go_to(at);
            }
        }
        if let Some(backwards) = step {
            self.step_hit(backwards);
        }
        if close {
            self.close_find();
        }
    }

    fn conflict_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                Palette::of(&ctx).warn,
                "Another program changed this file, and you have unsaved edits.",
            );
            if ui.button("Load the version on disk").clicked() {
                self.request(&ctx, Next::Reload);
            }
            if ui.button("Keep my version").clicked() {
                self.doc.keep_mine();
                self.disk_changed = false;
                self.say("Your version will replace the file when you save", false);
            }
        });
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.side, Side::Files, "Files");
            ui.selectable_value(&mut self.side, Side::Outline, "Outline");
        });
        ui.add_space(4.0);
        ScrollArea::vertical()
            .id_salt(self.side == Side::Files)
            .auto_shrink(false)
            .show(ui, |ui| match self.side {
                Side::Files => self.file_list(ui),
                Side::Outline => self.outline(ui),
            });
    }

    fn file_list(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let Some(root) = self.files.root.clone() else {
            if ui.button("Open folder…").clicked() {
                self.start_dialog(&ctx, Dialog::Folder);
            }
            return;
        };
        let name = root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy();
        ui.weak(name).on_hover_text(root.display().to_string());
        let picked = self.files.show(ui, self.doc.path.as_deref());
        if let Some(path) = picked
            && Some(&path) != self.doc.path.as_ref()
        {
            self.request(&ctx, Next::Open(path));
        }
    }

    fn outline(&mut self, ui: &mut Ui) {
        if self.parsed.headings.is_empty() {
            ui.weak("Headings appear here");
        }
        let at = match self.mode {
            Mode::Edit => self.cursor.start,
            _ => self.reader.at,
        };
        let here = self.parsed.headings.partition_point(|h| h.offset <= at);
        let mut target = None;
        for (i, heading) in self.parsed.headings.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(f32::from(heading.level - 1) * 12.0);
                    let button =
                        Button::selectable(i + 1 == here, heading.title.as_str()).truncate();
                    if ui.add(button).clicked() {
                        target = Some(heading.offset);
                    }
                });
            });
        }
        if let Some(offset) = target {
            self.go_to(offset);
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        self.message.take_if(|(_, error, at)| {
            at.elapsed() > Duration::from_secs(if *error { 12 } else { 3 })
        });
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.words > 0 {
                    let minutes = self.words.div_ceil(220);
                    ui.weak(format!("{} words, {minutes} min read", self.words));
                }
                if self.mode != Mode::Read {
                    let before = &self.doc.text[..self.clamped_cursor().end];
                    let line = before.matches('\n').count() + 1;
                    let last = before.rsplit('\n').next().unwrap_or_default();
                    ui.add_space(10.0);
                    ui.weak(format!("Line {line}, column {}", last.chars().count() + 1));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let text = match &self.message {
                        Some((text, true, _)) => {
                            RichText::new(text).color(Palette::of(ui.ctx()).warn)
                        }
                        Some((text, false, _)) => RichText::new(text),
                        None => match &self.doc.path {
                            Some(path) => RichText::new(path.display().to_string()).weak(),
                            None => return,
                        },
                    };
                    ui.add(egui::Label::new(text).truncate());
                });
            });
        });
    }

    fn format_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            for (format, name, hint) in [
                (Format::Heading, "Heading", "Cycle heading level"),
                (Format::Bold, "Bold", "Ctrl+B"),
                (Format::Italic, "Italic", "Ctrl+I"),
                (Format::Strike, "Strike", "Strikethrough"),
                (Format::Code, "Code", "Inline code"),
                (Format::Link, "Link", "Ctrl+K"),
                (Format::Bullets, "List", "Bulleted list"),
                (Format::Tasks, "Tasks", "Task list"),
                (Format::Quote, "Quote", "Block quote"),
            ] {
                if ui.button(name).on_hover_text(hint).clicked() {
                    self.format(&ctx, format);
                }
            }
        });
    }

    fn editor(&mut self, ui: &mut Ui) {
        let id = self.editor_id();
        let ctx = ui.ctx().clone();
        if std::mem::take(&mut self.editor_focus) {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        // Tab indents lists and selections; elsewhere it types a tab.
        if ctx.memory(|m| m.has_focus(id))
            && edit::tab_indents(&self.doc.text, &self.clamped_cursor())
        {
            let outdent = ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab));
            if outdent || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
                self.apply(&ctx, |text, sel| edit::indent(text, sel, outdent));
            }
        }

        let p = Palette::of(&ctx);
        let jump = self.editor_jump.take();
        if let Some(offset) = jump {
            let mut state = egui::text_edit::TextEditState::load(&ctx, id).unwrap_or_default();
            let at = char_range(&self.doc.text, &(offset..offset));
            state.cursor.set_char_range(Some(at));
            state.store(&ctx, id);
            self.cursor = offset..offset;
        }
        let before = self.doc.text.len();
        let dark = ui.visuals().dark_mode;
        let (hits, current) = match &self.find {
            Some(find) => (find.hits.as_slice(), find.current),
            None => (&[][..], 0),
        };
        let searched = &self.parsed_text;
        let cached = &mut self.editor_job;
        let mut layouter = |ui: &Ui, text: &dyn TextBuffer, width: f32| {
            let text = text.as_str();
            let mut job = match cached {
                Some((d, job)) if *d == dark && job.text == text => job.clone(),
                _ => {
                    // Hits do not fit the text right after typing; the next
                    // frame searches again.
                    let hits = if searched == text { hits } else { &[] };
                    let job = highlight::job(text, EDITOR_SIZE, p, hits, current);
                    *cached = Some((dark, job.clone()));
                    job
                }
            };
            job.wrap.max_width = width;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let text = &mut self.doc.text;
        let scroll = ScrollArea::vertical()
            .id_salt(("editor-scroll", self.doc_id))
            .auto_shrink(false)
            .show(ui, |ui| {
                let output = TextEdit::multiline(text)
                    .id(id)
                    .frame(Frame::NONE.inner_margin(Margin::symmetric(22, 18)))
                    .desired_width(f32::INFINITY)
                    .min_size(ui.available_size())
                    .lock_focus(true)
                    .hint_text("Write Markdown here")
                    .layouter(&mut layouter)
                    .show(ui);
                if let Some(offset) = jump {
                    let at = char_range(text, &(offset..offset)).primary;
                    let rect = output
                        .galley
                        .pos_from_cursor(at)
                        .translate(output.galley_pos.to_vec2());
                    ui.scroll_to_rect(rect, Some(Align::Center));
                }
                output
            });
        let output = scroll.inner;
        if let Some(range) = output.cursor_range {
            self.cursor = byte_range(&self.doc.text, &range);
        }

        let enter = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                    if modifiers.is_none())
            })
        });
        if output.response.response.changed() && enter && self.doc.text.len() > before {
            let mut text = self.doc.text.clone();
            if let Some(at) = edit::continue_line(&mut text, self.cursor.end) {
                self.apply(&ctx, |current, _| {
                    *current = text;
                    at..at
                });
            }
        }

        // Scrolling the editor brings the preview along.
        let y = scroll.state.clamped_offset().y;
        let moved = (y - self.editor_scroll).abs() > 0.5;
        self.editor_scroll = y;
        let hovered = ui.rect_contains_pointer(scroll.inner_rect);
        if self.mode == Mode::Split && moved && hovered && jump.is_none() {
            let top = output.galley.cursor_from_pos(egui::vec2(0.0, y));
            self.reader.jump = Some(byte_at(&self.doc.text, top.index.0));
        }
    }

    fn clamped_cursor(&self) -> Range<usize> {
        let text = &self.doc.text;
        match text.get(self.cursor.clone()) {
            Some(_) => self.cursor.clone(),
            None => text.len()..text.len(),
        }
    }

    fn page(&mut self, ui: &mut Ui) {
        let page = Page {
            blocks: &self.parsed.blocks,
            dir: self.doc.dir(),
            query: self.find.as_ref().map_or("", |f| f.query.as_str()),
            size: BODY_SIZE,
        };
        let ctx = ui.ctx().clone();
        for action in self.reader.show(ui, &page) {
            match action {
                Action::OpenLink(url) => self.open_link(&ctx, &url),
                Action::ToggleTask(offset) => edit::toggle_task(&mut self.doc.text, offset),
            }
        }
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.22);
            ui.label(RichText::new("Quill").font(named(theme::SERIF_BOLD, 40.0)));
            ui.add_space(4.0);
            ui.label("Read and write Markdown files on this computer.");
            ui.add_space(20.0);
            let line = Palette::of(&ctx).line;
            let button = |text| {
                Button::new(text)
                    .min_size(egui::vec2(240.0, 34.0))
                    .stroke(egui::Stroke::new(1.0, line))
            };
            if ui.add(button("Open a file")).clicked() {
                self.start_dialog(&ctx, Dialog::Open);
            }
            if ui.add(button("Open a folder")).clicked() {
                self.start_dialog(&ctx, Dialog::Folder);
            }
            if ui.add(button("Start a new note")).clicked() {
                self.request(&ctx, Next::New);
            }
            if !self.recent.is_empty() {
                ui.add_space(24.0);
                ui.weak("Recent");
                if let Some(path) = recent_list(ui, &self.recent) {
                    self.request(&ctx, Next::Open(path));
                }
            }
        });
    }

    fn confirm_dialog(&mut self, ctx: &Context) {
        let Some(next) = self.confirm.clone() else {
            return;
        };
        let reload = matches!(next, Next::Reload);
        let modal = Modal::new(Id::unique("confirm")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(match reload {
                true => "Discard your edits?".to_owned(),
                false => format!("Save changes to {}?", self.doc.name()),
            });
            ui.add_space(6.0);
            ui.label(match reload {
                true => "Loading the version on disk replaces the edits you have not saved.",
                false => "Your edits are lost if you do not save them.",
            });
            ui.add_space(14.0);
            let discard = if reload {
                "Discard my edits"
            } else {
                "Don't save"
            };
            ui.horizontal(|ui| {
                (
                    !reload && ui.button("Save").clicked(),
                    ui.button(discard).clicked(),
                    ui.button("Cancel").clicked(),
                )
            })
            .inner
        });
        let (save, discard, cancel) = modal.inner;
        if save {
            self.confirm = None;
            self.after_save = Some(next);
            self.save(ctx);
        } else if discard {
            self.confirm = None;
            self.proceed(ctx, next);
        } else if cancel || modal.should_close() {
            self.confirm = None;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_dialog(&ctx);
        self.check_disk();
        ctx.request_repaint_after(DISK_CHECK);
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.doc.is_dirty() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm = Some(Next::Quit);
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        match dropped {
            Some(path) if path.is_dir() => self.open_folder(&path),
            Some(path) => self.request(&ctx, Next::Open(path)),
            None => {}
        }
        self.shortcuts(&ctx);
        self.refresh();

        let title = format!(
            "{}{} - Quill",
            if self.doc.is_dirty() { "* " } else { "" },
            self.doc.name()
        );
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        let p = Palette::of(&ctx);
        let bar = Frame::new()
            .fill(p.chrome)
            .inner_margin(Margin::symmetric(10, 6));
        let paper = Frame::new().fill(p.page);
        // Shows through the hairline gaps that display scaling leaves between panels.
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.line);
        Panel::top("top").frame(bar).show(ui, |ui| self.top_bar(ui));
        if self.disk_changed {
            Panel::top("conflict")
                .frame(bar)
                .show(ui, |ui| self.conflict_bar(ui));
        }
        if self.find.is_some() {
            Panel::top("find-bar")
                .frame(bar)
                .show(ui, |ui| self.find_bar(ui));
        }
        Panel::bottom("status")
            .frame(bar.inner_margin(Margin::symmetric(12, 4)))
            .show(ui, |ui| self.status_bar(ui));
        if self.sidebar {
            Panel::left("sidebar")
                .frame(bar.inner_margin(Margin::symmetric(10, 0)))
                .default_size(230.0)
                .size_range(150.0..=420.0)
                .show(ui, |ui| self.sidebar(ui));
        }
        if self.mode != Mode::Read {
            Panel::top("format")
                .frame(bar)
                .show(ui, |ui| self.format_bar(ui));
        }
        if self.mode == Mode::Split {
            let width = ui.available_width();
            Panel::left("split")
                .frame(paper)
                .default_size(width / 2.0)
                .size_range(200.0..=(width - 200.0).max(200.0))
                .show(ui, |ui| self.editor(ui));
            self.refresh();
        }
        let blank = self.doc.path.is_none() && self.doc.text.is_empty();
        CentralPanel::no_frame()
            .frame(paper)
            .show(ui, |ui| match self.mode {
                Mode::Edit => self.editor(ui),
                Mode::Read if blank => self.welcome(ui),
                Mode::Read | Mode::Split => self.page(ui),
            });
        self.confirm_dialog(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let mode = Mode::ALL.iter().find(|(mode, ..)| *mode == self.mode);
        let theme = THEMES.iter().find(|(theme, _)| *theme == self.theme);
        let recent: Vec<_> = self.recent.iter().map(|p| p.to_string_lossy()).collect();
        storage.set_string("mode", mode.map_or("", |(_, name, _)| name).to_owned());
        storage.set_string("theme", theme.map_or("", |(_, name)| name).to_owned());
        storage.set_string("sidebar", self.sidebar.to_string());
        storage.set_string("recent", recent.join("\n"));
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn recent_list(ui: &mut Ui, recent: &[PathBuf]) -> Option<PathBuf> {
    let mut picked = None;
    for path in recent {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let button = ui
            .button(name.as_ref())
            .on_hover_text(path.display().to_string());
        if button.clicked() {
            picked = Some(path.clone());
        }
    }
    picked
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

fn byte_range(text: &str, range: &CCursorRange) -> Range<usize> {
    let chars = range.as_sorted_char_range();
    byte_at(text, chars.start.0)..byte_at(text, chars.end.0)
}

fn char_range(text: &str, bytes: &Range<usize>) -> CCursorRange {
    let count = |end: usize| CCursor::new(text.get(..end).unwrap_or(text).chars().count());
    CCursorRange::two(count(bytes.start), count(bytes.end))
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
