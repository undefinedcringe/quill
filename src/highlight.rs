//! Colours Markdown source in the editor.

use crate::markdown;
use crate::theme::{MONO_BOLD, Palette, named};
use eframe::egui::text::{LayoutJob, LayoutSection, TextFormat};
use eframe::egui::{Color32, FontId};
use pulldown_cmark::{Event, Parser, Tag};
use std::ops::Range;

const BOLD: u8 = 1;
const ITALIC: u8 = 2;
const HEADING: u8 = 4;
const CODE: u8 = 8;
const LINK: u8 = 16;
const MUTED: u8 = 32;
const HIT: u8 = 64;
const CURRENT: u8 = 128;

pub fn job(text: &str, size: f32, p: &Palette, hits: &[Range<usize>], current: usize) -> LayoutJob {
    let flags = flags(text, hits, current);
    let mut job = LayoutJob {
        text: text.to_owned(),
        keep_trailing_whitespace: true,
        ..Default::default()
    };
    let mut start = 0;
    for end in 1..=flags.len() {
        if end < flags.len() && flags[end] == flags[start] {
            continue;
        }
        job.sections.push(LayoutSection::new(
            start.into()..end.into(),
            format(flags[start], size, p),
        ));
        start = end;
    }
    if job.sections.is_empty() {
        job.sections
            .push(LayoutSection::new(0.into()..0.into(), format(0, size, p)));
    }
    job
}

fn format(flags: u8, size: f32, p: &Palette) -> TextFormat {
    let has = |flag| flags & flag != 0;
    let font_id = match has(BOLD | HEADING) {
        true => named(MONO_BOLD, size),
        false => FontId::monospace(size),
    };
    let color = if has(MUTED) {
        p.muted
    } else if has(HEADING | LINK) {
        p.accent
    } else {
        p.text
    };
    let background = if has(CURRENT) {
        p.hit_current
    } else if has(HIT) {
        p.hit
    } else if has(CODE) {
        p.inset
    } else {
        Color32::TRANSPARENT
    };
    TextFormat {
        font_id,
        color,
        background,
        italics: has(ITALIC),
        line_height: Some(size * 1.6),
        ..Default::default()
    }
}

/// One set of style flags per byte. Flags only change at markup boundaries,
/// which are always character boundaries.
fn flags(text: &str, hits: &[Range<usize>], current: usize) -> Vec<u8> {
    let mut flags = vec![0u8; text.len()];
    let mut mark = |range: Range<usize>, flag: u8| {
        for byte in &mut flags[range] {
            *byte |= flag;
        }
    };
    for (event, range) in Parser::new_ext(text, markdown::options()).into_offset_iter() {
        let edges = |n: usize| {
            [
                range.start..range.start + n,
                range.end.saturating_sub(n).max(range.start + n)..range.end,
            ]
        };
        match event {
            Event::Start(Tag::Heading { .. }) => mark(range, HEADING),
            Event::Start(Tag::Strong) => {
                mark(range.clone(), BOLD);
                edges(2).into_iter().for_each(|r| mark(r, MUTED));
            }
            Event::Start(Tag::Emphasis) => {
                mark(range.clone(), ITALIC);
                edges(1).into_iter().for_each(|r| mark(r, MUTED));
            }
            Event::Start(Tag::Strikethrough | Tag::HtmlBlock) | Event::InlineHtml(_) => {
                mark(range, MUTED);
            }
            Event::Start(Tag::CodeBlock(_) | Tag::MetadataBlock(_)) | Event::Code(_) => {
                mark(range, CODE);
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => mark(range, LINK),
            Event::Start(Tag::Item) => {
                let line = text[range.clone()].lines().next().unwrap_or_default();
                let marker = line.find(' ').unwrap_or(line.len());
                mark(range.start..range.start + marker, LINK);
            }
            Event::TaskListMarker(_) => mark(range, LINK),
            Event::Rule => mark(range, MUTED),
            _ => {}
        }
    }
    for (i, hit) in hits.iter().enumerate() {
        mark(hit.clone(), if i == current { CURRENT } else { HIT });
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_cover_text_on_character_boundaries() {
        let source = "# Привет **мир** 🎉\n\n- [x] *a* `б`\n\n```\nкод\n```\n~~ж~~ [л](u)\n****\n";
        for end in (0..=source.len()).filter(|i| source.is_char_boundary(*i)) {
            let text = &source[..end];
            let flags = flags(text, &[], 0);
            assert_eq!(flags.len(), text.len());
            for i in 1..flags.len() {
                assert!(
                    flags[i] == flags[i - 1] || text.is_char_boundary(i),
                    "{text:?} at {i}"
                );
            }
        }
    }
}
