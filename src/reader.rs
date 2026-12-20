//! Draws parsed Markdown as a page.

use crate::edit::find_all;
use crate::markdown::{Block, Inline, Item, Kind, Span, percent_decode, plain_text};
use crate::theme::{self, Palette, named};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::text_selection::LabelSelectionState;
use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Layout, Margin, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, TextWrapMode, Ui, UiBuilder, Vec2, WidgetInfo,
    pos2, vec2,
};
use pulldown_cmark::Alignment;
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::time::{Duration, Instant};

const COLUMN: f32 = 720.0;
const MARGIN: f32 = 28.0;
/// Time per frame spent measuring blocks nobody can see yet.
const MEASURE_BUDGET: Duration = Duration::from_millis(8);

pub enum Action {
    OpenLink(String),
    ToggleTask(usize),
}

pub struct Page<'a> {
    pub blocks: &'a [Block],
    pub dir: Option<&'a Path>,
    pub query: &'a str,
    pub size: f32,
}

#[derive(Default)]
pub struct Reader {
    /// Block heights by content hash. Blocks outside the view are skipped and
    /// their height comes from here, so long documents stay fast.
    heights: HashMap<u64, f32>,
    layout_key: (u32, u32),
    tops: Vec<f32>,
    /// Source offset to bring to the top on the next frame.
    pub jump: Option<usize>,
    /// Source offset of the first block in view.
    pub at: usize,
}

impl Reader {
    /// Drops everything known about the previous document.
    pub fn reset(&mut self) {
        *self = Self {
            jump: Some(0),
            ..Default::default()
        };
    }

    pub fn show(&mut self, ui: &mut Ui, page: &Page<'_>) -> Vec<Action> {
        let mut actions = Vec::new();
        let width = (ui.available_width() - 2.0 * MARGIN)
            .clamp(120.0, COLUMN)
            .floor();
        let key = (width.round() as u32, (page.size * 10.0) as u32);
        if self.layout_key != key {
            self.layout_key = key;
            self.heights.clear();
            // Reflowing must not lose the reader's place.
            self.jump = self.jump.or(Some(self.at));
        }
        let target = self.jump.take();
        let jump = target.map(|offset| block_at(page.blocks, offset));
        let mut measured = true;

        let output = ScrollArea::vertical()
            .id_salt("reader")
            .auto_shrink(false)
            .show(ui, |ui| {
                let full = ui.available_rect_before_wrap();
                let left = (full.left() + ((full.width() - width) / 2.0).max(MARGIN)).round();
                let rect = Rect::from_min_size(pos2(left, full.top()), vec2(width, f32::INFINITY));
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let origin = ui.cursor().top();
                    ui.add_space(MARGIN);
                    let mut painter = Painter {
                        p: Palette::of(ui.ctx()),
                        page,
                        actions: &mut actions,
                    };
                    measured = self.blocks(ui, page, &mut painter, jump, origin);
                    ui.add_space(ui.clip_rect().height() * 0.4);
                });
            });

        // Blocks above still change height while being measured, so hold on to
        // the target until that is done or the user takes over.
        let user_moves = ui.input(|i| i.smooth_scroll_delta().y != 0.0 || i.pointer.any_down());
        if !measured && !user_moves {
            self.jump = target;
        }

        // A little slack, so that rounding cannot pick the block above.
        let y = output.state.clamped_offset().y + MARGIN + 4.0;
        let first = self.tops.partition_point(|top| *top <= y).saturating_sub(1);
        self.at = page.blocks.get(first).map_or(0, |b| b.range.start);
        actions
    }

    fn blocks(
        &mut self,
        ui: &mut Ui,
        page: &Page<'_>,
        painter: &mut Painter<'_>,
        jump: Option<usize>,
        origin: f32,
    ) -> bool {
        let mut all_measured = true;
        let view = ui.clip_rect().expand2(vec2(0.0, 200.0));
        let started = Instant::now();
        self.tops.clear();
        for (i, block) in page.blocks.iter().enumerate() {
            if i > 0 {
                ui.add_space(gap(&page.blocks[i - 1], block, page.size));
            }
            let top = ui.cursor().top();
            self.tops.push(top - origin);

            let known = self.heights.get(&block.hash).copied();
            let height = known.unwrap_or(page.size * 3.0);
            let visible = top + height >= view.top() && top <= view.bottom();
            let measure = known.is_none() && started.elapsed() < MEASURE_BUDGET;
            if visible || measure {
                ui.push_id(i, |ui| painter.block(ui, block));
                self.heights.insert(block.hash, ui.cursor().top() - top);
            } else {
                ui.add_space(height);
                if known.is_none() {
                    all_measured = false;
                    ui.ctx().request_repaint();
                }
            }
            if jump == Some(i) {
                let rect =
                    Rect::from_min_size(pos2(ui.min_rect().left(), top - MARGIN), vec2(1.0, 1.0));
                ui.scroll_to_rect(rect, Some(Align::TOP));
            }
        }
        all_measured
    }
}

fn block_at(blocks: &[Block], offset: usize) -> usize {
    blocks
        .partition_point(|b| b.range.start <= offset)
        .saturating_sub(1)
}

fn gap(previous: &Block, next: &Block, size: f32) -> f32 {
    match (&previous.kind, &next.kind) {
        (_, Kind::Heading { level: 1 | 2, .. }) => size * 2.0,
        (_, Kind::Heading { .. }) => size * 1.5,
        (Kind::Heading { .. }, _) => size * 0.6,
        _ => size * 0.95,
    }
    .round()
}

#[derive(Clone, Copy)]
struct Type {
    size: f32,
    color: Color32,
    heading: bool,
    bold: bool,
}

struct Painter<'a> {
    p: &'static Palette,
    page: &'a Page<'a>,
    actions: &'a mut Vec<Action>,
}

impl Painter<'_> {
    fn body(&self) -> Type {
        Type {
            size: self.page.size,
            color: self.p.text,
            heading: false,
            bold: false,
        }
    }

    fn nested(&mut self, ui: &mut Ui, blocks: &[Block], tight: bool) {
        for (i, block) in blocks.iter().enumerate() {
            if i > 0 {
                let space = match tight {
                    true => (self.page.size * 0.3).round(),
                    false => gap(&blocks[i - 1], block, self.page.size),
                };
                ui.add_space(space);
            }
            ui.push_id(i, |ui| self.block(ui, block));
        }
    }

    fn block(&mut self, ui: &mut Ui, block: &Block) {
        let size = self.page.size;
        match &block.kind {
            Kind::Heading { level, content } => {
                let scale = [1.9, 1.45, 1.2, 1.05, 0.95, 0.9][usize::from(*level - 1).min(5)];
                let style = Type {
                    size: (size * scale).round(),
                    color: if *level > 4 {
                        self.p.muted
                    } else {
                        self.p.text
                    },
                    heading: true,
                    bold: true,
                };
                self.inlines(ui, content, style, Align::Min);
            }
            Kind::Paragraph(content) => self.inlines(ui, content, self.body(), Align::Min),
            Kind::Code { lang, text } => self.code(ui, lang, text),
            Kind::Quote { title, blocks } => self.quote(ui, *title, blocks),
            Kind::List { start, items } => self.list(ui, *start, items),
            Kind::Table { aligns, rows } => self.table(ui, aligns, rows),
            Kind::Footnote { label, blocks } => {
                self.with_marker(
                    ui,
                    size * 2.2,
                    |this, ui| {
                        ui.label(RichText::new(format!("[{label}]")).color(this.p.muted));
                    },
                    |this, ui| this.nested(ui, blocks, false),
                );
            }
            Kind::Rule => {
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
                ui.painter().hline(
                    rect.x_range(),
                    rect.center().y,
                    Stroke::new(1.0, self.p.line),
                );
            }
        }
    }

    fn inlines(&mut self, ui: &mut Ui, content: &[Inline], style: Type, align: Align) {
        let mut spans: Vec<&Span> = Vec::new();
        for inline in content {
            match inline {
                Inline::Text(span) => spans.push(span),
                Inline::Image { src, alt } => {
                    self.text(ui, &std::mem::take(&mut spans), style, align);
                    self.image(ui, src, alt);
                }
            }
        }
        self.text(ui, &spans, style, align);
    }

    fn text(&mut self, ui: &mut Ui, spans: &[&Span], style: Type, align: Align) {
        if spans.iter().all(|s| s.text.trim().is_empty()) {
            return;
        }
        let (job, links) = self.job(spans, style);
        let (pos, galley, mut response) = Label::new(job)
            .selectable(true)
            .halign(align)
            .sense(Sense::click())
            .wrap()
            .layout_in_ui(ui);
        response.widget_info(|| {
            WidgetInfo::labeled(egui::accesskit::Role::Label, ui.is_enabled(), galley.text())
        });
        if !ui.is_rect_visible(response.rect) {
            return;
        }
        let link = response.hover_pos().and_then(|pointer| {
            let local = pointer - pos;
            galley
                .rows
                .iter()
                .any(|row| row.rect().contains(local.to_pos2()))
                .then(|| galley.cursor_from_pos(local).index.0)
                .and_then(|at| links.iter().find(|(range, _)| range.contains(&at)))
        });
        LabelSelectionState::label_text_selection(
            ui,
            &response,
            pos,
            galley,
            style.color,
            Stroke::NONE,
        );
        if let Some((_, url)) = link {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if response.clicked() {
                self.actions.push(Action::OpenLink(url.clone()));
            }
            response = response.on_hover_text_at_pointer(url.as_str());
        }
        _ = response;
    }

    /// Lays out spans; also returns the character range of every link.
    fn job(&self, spans: &[&Span], style: Type) -> (LayoutJob, Vec<(Range<usize>, String)>) {
        let text: String = spans.iter().map(|s| s.text.as_str()).collect();
        let hits = find_all(&text, self.page.query);
        let mut job = LayoutJob::default();
        let mut links = Vec::new();
        let (mut byte, mut chars) = (0, 0);
        for span in spans {
            let end = byte + span.text.len();
            if let Some(url) = &span.link {
                links.push((chars..chars + span.text.chars().count(), url.clone()));
            }
            chars += span.text.chars().count();
            let format = self.format(span, style);
            // Split the span wherever a search hit starts or ends.
            let mut cuts = vec![byte, end];
            cuts.extend(
                hits.iter()
                    .flat_map(|h| [h.start, h.end])
                    .filter(|c| (byte..end).contains(c)),
            );
            cuts.sort_unstable();
            cuts.dedup();
            for piece in cuts.windows(2) {
                let mut format = format.clone();
                if hits
                    .iter()
                    .any(|h| h.start <= piece[0] && piece[1] <= h.end)
                {
                    format.background = self.p.hit;
                }
                job.append(&text[piece[0]..piece[1]], 0.0, format);
            }
            byte = end;
        }
        (job, links)
    }

    fn format(&self, span: &Span, style: Type) -> TextFormat {
        let bold = span.bold || style.bold;
        let size = style.size;
        let font_id = if span.code {
            match bold {
                true => named(theme::MONO_BOLD, size * 0.88),
                false => FontId::monospace(size * 0.88),
            }
        } else if style.heading {
            named(theme::SANS_BOLD, size)
        } else {
            named(
                match (bold, span.italic) {
                    (false, false) => theme::SERIF,
                    (true, false) => theme::SERIF_BOLD,
                    (false, true) => theme::SERIF_ITALIC,
                    (true, true) => theme::SERIF_BOLD_ITALIC,
                },
                size,
            )
        };
        let color = if span.link.is_some() {
            self.p.accent
        } else {
            style.color
        };
        let line = |on: bool| match on {
            true => Stroke::new(1.0, color),
            false => Stroke::NONE,
        };
        TextFormat {
            font_id,
            color,
            background: if span.code {
                self.p.inset
            } else {
                Color32::TRANSPARENT
            },
            italics: span.italic && (style.heading || span.code),
            underline: line(span.link.is_some()),
            strikethrough: line(span.strike),
            line_height: Some((size * if style.heading { 1.3 } else { 1.6 }).round()),
            valign: Align::Center,
            ..Default::default()
        }
    }

    fn image(&mut self, ui: &mut Ui, src: &str, alt: &str) {
        let name = if alt.is_empty() { src } else { alt };
        // Opening a document must not contact anyone, so web images stay links.
        if src.contains("://") || src.starts_with("data:") {
            let note = Span {
                text: format!("Image on the web: {name}"),
                link: Some(src.to_owned()),
                ..Default::default()
            };
            return self.text(ui, &[&note], self.body(), Align::Min);
        }
        let relative = percent_decode(src);
        let path = self.page.dir.map_or_else(
            || Path::new(&relative).to_owned(),
            |dir| dir.join(&relative),
        );
        if !path.is_file() {
            let note = Span {
                text: format!("Image not found: {src}"),
                italic: true,
                ..Default::default()
            };
            let style = Type {
                color: self.p.muted,
                ..self.body()
            };
            return self.text(ui, &[&note], style, Align::Min);
        }
        ui.add(
            egui::Image::new(format!("file://{}", path.display()))
                .fit_to_original_size(1.0)
                .max_width(ui.available_width())
                .corner_radius(CornerRadius::same(4))
                .alt_text(name),
        )
        .on_hover_text(name);
    }

    fn code(&mut self, ui: &mut Ui, lang: &str, text: &str) {
        let p = self.p;
        let size = (self.page.size * 0.85).round();
        let code_theme = match ui.visuals().dark_mode {
            true => egui_extras::syntax_highlighting::CodeTheme::dark(size),
            false => egui_extras::syntax_highlighting::CodeTheme::light(size),
        };
        let mut job = egui_extras::syntax_highlighting::highlight(
            ui.ctx(),
            ui.style(),
            &code_theme,
            text,
            syntax(lang),
        );
        for section in &mut job.sections {
            section.format.line_height = Some((size * 1.5).round());
            section.format.background = Color32::TRANSPARENT;
        }
        let frame = Frame::new()
            .fill(p.inset)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(14, 11))
            .show(ui, |ui| {
                ScrollArea::horizontal()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add(
                            Label::new(job)
                                .selectable(true)
                                .wrap_mode(TextWrapMode::Extend),
                        );
                    });
            });
        let rect = frame.response.rect;
        if ui.rect_contains_pointer(rect) {
            let button = Rect::from_min_size(
                pos2(rect.right() - 62.0, rect.top() + 6.0),
                vec2(56.0, 24.0),
            );
            let copy = ui.put(
                button,
                egui::Button::new(RichText::new("Copy").small())
                    .fill(p.page)
                    .stroke(Stroke::new(1.0, p.line)),
            );
            if copy.clicked() {
                ui.ctx().copy_text(text.to_owned());
            }
        }
    }

    fn quote(&mut self, ui: &mut Ui, title: Option<&str>, blocks: &[Block]) {
        let color = match title {
            Some("Warning" | "Caution") => self.p.warn,
            Some(_) => self.p.accent,
            None => self.p.line,
        };
        let inner = Frame::new()
            .inner_margin(Margin {
                left: 18,
                right: 0,
                top: 2,
                bottom: 2,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(title) = title {
                    let font = named(theme::SANS_BOLD, self.page.size * 0.85);
                    ui.label(RichText::new(title).font(font).color(color));
                    ui.add_space(4.0);
                }
                self.nested(ui, blocks, false);
            });
        let rect = inner.response.rect;
        let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
        ui.painter().rect_filled(bar, 1.5, color);
    }

    /// A fixed-width gutter next to flowing content.
    fn with_marker(
        &mut self,
        ui: &mut Ui,
        gutter: f32,
        marker: impl FnOnce(&mut Self, &mut Ui),
        content: impl FnOnce(&mut Self, &mut Ui),
    ) {
        let full = ui.available_rect_before_wrap();
        let row = Rect::from_min_size(
            full.min,
            vec2(gutter.round(), (self.page.size * 1.6).round()),
        );
        let gutter = gutter.round();
        ui.scope_builder(
            UiBuilder::new().max_rect(full.with_min_x(full.left() + gutter)),
            |ui| {
                content(self, ui);
                ui.expand_to_include_y(row.bottom());
            },
        );
        let mut gutter_ui = ui.new_child(
            UiBuilder::new()
                .id_salt("marker")
                .max_rect(row)
                .layout(Layout::left_to_right(Align::Center)),
        );
        marker(self, &mut gutter_ui);
    }

    fn list(&mut self, ui: &mut Ui, start: Option<u64>, items: &[Item]) {
        let size = self.page.size;
        let last = start.unwrap_or(0) + items.len() as u64;
        let gutter = match start {
            Some(_) => size * (1.1 + 0.6 * last.to_string().len() as f32),
            None => size * 1.6,
        };
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                ui.add_space((size * 0.3).round());
            }
            let number = start.map(|s| s + i as u64);
            ui.push_id(i, |ui| {
                self.with_marker(
                    ui,
                    gutter,
                    |this, ui| this.marker(ui, number, item),
                    |this, ui| this.nested(ui, &item.blocks, true),
                );
            });
        }
    }

    fn marker(&mut self, ui: &mut Ui, number: Option<u64>, item: &Item) {
        let size = self.page.size;
        let row = ui.max_rect();
        if let Some((checked, offset)) = item.task {
            let name = match item.blocks.first().map(|b| &b.kind) {
                Some(Kind::Paragraph(content)) => plain_text(content),
                _ => "Task".to_owned(),
            };
            let side = (size * 0.95).round();
            let square = Rect::from_center_size(
                pos2(row.left() + side / 2.0 + 1.0, row.center().y),
                Vec2::splat(side),
            );
            let response = ui
                .allocate_rect(square, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| {
                WidgetInfo::selected(
                    egui::accesskit::Role::CheckBox,
                    true,
                    checked,
                    name.as_str(),
                )
            });
            let edge = match checked || response.hovered() || response.has_focus() {
                true => self.p.accent,
                false => self.p.muted,
            };
            let fill = if checked {
                self.p.accent
            } else {
                Color32::TRANSPARENT
            };
            let painter = ui.painter();
            painter.rect(
                square,
                3.0,
                fill,
                Stroke::new(1.5, edge),
                StrokeKind::Inside,
            );
            if checked {
                let at = |x: f32, y: f32| square.min + vec2(x, y) * side;
                let tick = vec![at(0.24, 0.52), at(0.43, 0.71), at(0.77, 0.31)];
                painter.line(tick, Stroke::new(2.0, self.p.page));
            }
            if response.has_focus() {
                painter.rect_stroke(
                    square.expand(2.5),
                    4.0,
                    Stroke::new(1.5, self.p.accent),
                    StrokeKind::Outside,
                );
            }
            if response.clicked() {
                self.actions.push(Action::ToggleTask(offset));
            }
        } else if let Some(number) = number {
            ui.painter().text(
                pos2(row.right() - size * 0.5, row.center().y),
                egui::Align2::RIGHT_CENTER,
                format!("{number}."),
                named(theme::SERIF, size),
                self.p.muted,
            );
        } else {
            let center = pos2(row.left() + size * 0.6, row.center().y);
            ui.painter()
                .circle_filled(center, size * 0.15, self.p.muted);
        }
    }

    fn table(&mut self, ui: &mut Ui, aligns: &[Alignment], rows: &[Vec<Vec<Inline>>]) {
        let style = Type {
            size: (self.page.size * 0.92).round(),
            ..self.body()
        };
        let pad = 10.0;
        let columns = aligns.len().max(1);
        let mut natural = vec![32.0_f32; columns];
        for (r, row) in rows.iter().enumerate() {
            for (cell, width) in row.iter().zip(&mut natural) {
                let spans: Vec<_> = cell
                    .iter()
                    .filter_map(|inline| match inline {
                        Inline::Text(span) => Some(span),
                        Inline::Image { .. } => None,
                    })
                    .collect();
                let (mut job, _) = self.job(
                    &spans,
                    Type {
                        bold: r == 0,
                        ..style
                    },
                );
                job.wrap.max_width = f32::INFINITY;
                let size = ui.fonts_mut(|f| f.layout_job(job)).size();
                *width = width.max(size.x.ceil() + 1.0);
            }
        }
        let widths = fit_columns(
            &natural,
            ui.available_width() - 2.0 * pad * columns as f32,
            90.0,
        );
        let total = widths.iter().sum::<f32>() + 2.0 * pad * columns as f32;
        let line = Stroke::new(1.0, self.p.line);

        ScrollArea::horizontal()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (r, row) in rows.iter().enumerate() {
                    let top = ui.available_rect_before_wrap().min;
                    let mut bottom = top.y;
                    let mut x = top.x + pad;
                    for (c, width) in widths.iter().enumerate() {
                        if let Some(cell) = row.get(c) {
                            let align = match aligns[c] {
                                Alignment::Right => Align::Max,
                                Alignment::Center => Align::Center,
                                _ => Align::Min,
                            };
                            let rect = Rect::from_min_size(
                                pos2(x, top.y + 6.0),
                                vec2(*width, f32::INFINITY),
                            );
                            let builder = UiBuilder::new()
                                .id_salt((r, c))
                                .max_rect(rect)
                                .layout(Layout::top_down(align));
                            let mut cell_ui = ui.new_child(builder);
                            self.inlines(
                                &mut cell_ui,
                                cell,
                                Type {
                                    bold: r == 0,
                                    ..style
                                },
                                align,
                            );
                            bottom = bottom.max(cell_ui.min_rect().bottom());
                        }
                        x += width + 2.0 * pad;
                    }
                    let rect = Rect::from_min_max(top, pos2(top.x + total, bottom + 6.0));
                    ui.allocate_rect(rect, Sense::hover());
                    let stroke = match r {
                        0 => Stroke::new(1.5, self.p.muted),
                        _ => line,
                    };
                    ui.painter().hline(rect.x_range(), rect.bottom(), stroke);
                }
            });
    }
}

/// The highlighter knows languages by file extension or exact name; people
/// write other names after the fence.
fn syntax(lang: &str) -> &str {
    match lang.to_ascii_lowercase().as_str() {
        "rust" => "rs",
        "python" | "python3" | "py3" => "py",
        // No TypeScript or JSX grammar is bundled; JavaScript comes close.
        "javascript" | "typescript" | "ts" | "tsx" | "jsx" | "node" => "js",
        "shell" | "bash" | "zsh" | "console" | "fish" => "sh",
        "golang" => "go",
        "ruby" => "rb",
        "csharp" | "c#" => "cs",
        "c++" => "cpp",
        "haskell" => "hs",
        "kotlin" | "kt" => "java",
        "markdown" => "md",
        "yml" => "yaml",
        "jsonc" | "json5" => "json",
        "perl" => "pl",
        "objective-c" | "objc" => "m",
        "latex" => "tex",
        _ => lang,
    }
}

/// Shrinks only the columns wider than their fair share, never below `min`.
fn fit_columns(natural: &[f32], available: f32, min: f32) -> Vec<f32> {
    if natural.iter().sum::<f32>() <= available {
        return natural.to_vec();
    }
    let mut order: Vec<usize> = (0..natural.len()).collect();
    order.sort_by(|a, b| natural[*a].total_cmp(&natural[*b]));
    let mut widths = natural.to_vec();
    let mut left = available;
    for (done, i) in order.iter().enumerate() {
        let share = (left / (natural.len() - done) as f32).max(min);
        widths[*i] = natural[*i].min(share);
        left -= widths[*i];
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::{fit_columns, syntax};

    #[test]
    fn common_fence_names_are_highlighted() {
        let ctx = eframe::egui::Context::default();
        let theme = egui_extras::syntax_highlighting::CodeTheme::dark(12.0);
        let code = "# note\n// note\nif (x) { return \"text\"; }";
        for lang in [
            "rust", "Python", "ts", "bash", "c++", "go", "json", "html", "yaml", "kotlin", "c#",
        ] {
            let job = egui_extras::syntax_highlighting::highlight(
                &ctx,
                &ctx.global_style(),
                &theme,
                code,
                syntax(lang),
            );
            assert!(job.sections.len() > 1, "{lang}");
        }
    }

    #[test]
    fn wide_columns_shrink_and_narrow_ones_do_not() {
        assert_eq!(fit_columns(&[50.0, 60.0], 200.0, 40.0), [50.0, 60.0]);
        assert_eq!(fit_columns(&[500.0, 50.0], 200.0, 40.0), [150.0, 50.0]);
        assert_eq!(fit_columns(&[500.0, 500.0], 100.0, 90.0), [90.0, 90.0]);
    }
}
