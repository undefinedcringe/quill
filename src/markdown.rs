//! Parses Markdown into a tree of blocks that remember where they came from
//! in the source, so the reader can jump to, and edit, the original text.

use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag,
    TagEnd,
};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::iter::Peekable;
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(Span),
    Image { src: String, alt: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// For task items: checked state and byte offset of the `[` in the source.
    pub task: Option<(bool, usize)>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Heading {
        level: u8,
        content: Vec<Inline>,
    },
    Paragraph(Vec<Inline>),
    Code {
        lang: String,
        text: String,
    },
    Quote {
        title: Option<&'static str>,
        blocks: Vec<Block>,
    },
    List {
        start: Option<u64>,
        items: Vec<Item>,
    },
    Table {
        aligns: Vec<Alignment>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Footnote {
        label: String,
        blocks: Vec<Block>,
    },
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: Kind,
    pub range: Range<usize>,
    /// Hash of the source text, used to remember measured heights across edits.
    pub hash: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub level: u8,
    pub title: String,
    pub slug: String,
    pub offset: usize,
}

#[derive(Default)]
pub struct Parsed {
    pub blocks: Vec<Block>,
    pub headings: Vec<Heading>,
}

pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}

pub fn parse(source: &str) -> Parsed {
    let mut builder = Builder {
        source,
        events: Parser::new_ext(source, options())
            .into_offset_iter()
            .peekable(),
        headings: Vec::new(),
        slugs: HashMap::new(),
    };
    let blocks = builder.blocks();
    Parsed {
        blocks,
        headings: builder.headings,
    }
}

/// Byte offset a link fragment such as `#some-heading` points to.
pub fn find_anchor(headings: &[Heading], fragment: &str) -> Option<usize> {
    let wanted = slugify(&percent_decode(fragment));
    headings.iter().find(|h| h.slug == wanted).map(|h| h.offset)
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let decoded = (bytes[i] == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        match decoded {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// GitHub-style heading anchor.
fn slugify(title: &str) -> String {
    title
        .trim()
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

pub fn plain_text(content: &[Inline]) -> String {
    content
        .iter()
        .map(|inline| match inline {
            Inline::Text(span) => span.text.as_str(),
            Inline::Image { alt, .. } => alt.as_str(),
        })
        .collect()
}

struct Builder<'a, I: Iterator<Item = (Event<'a>, Range<usize>)>> {
    source: &'a str,
    events: Peekable<I>,
    headings: Vec<Heading>,
    slugs: HashMap<String, usize>,
}

impl<'a, I: Iterator<Item = (Event<'a>, Range<usize>)>> Builder<'a, I> {
    fn block(&self, kind: Kind, range: Range<usize>) -> Block {
        let mut hasher = DefaultHasher::new();
        self.source[range.clone()].hash(&mut hasher);
        std::mem::discriminant(&kind).hash(&mut hasher);
        Block {
            kind,
            range,
            hash: hasher.finish(),
        }
    }

    /// Reads blocks up to and including the end tag of the enclosing container.
    fn blocks(&mut self) -> Vec<Block> {
        let mut out = Vec::new();
        while let Some((event, range)) = self.events.peek().cloned() {
            let kind = match event {
                Event::End(_) => {
                    self.events.next();
                    break;
                }
                Event::Rule => {
                    self.events.next();
                    Kind::Rule
                }
                Event::Start(tag) if !is_inline(&tag) => {
                    self.events.next();
                    self.container(tag, &range)
                }
                Event::Html(_) => {
                    self.events.next();
                    continue;
                }
                // Tight list items hold text without a paragraph around it.
                _ => {
                    let content = self.inlines();
                    let end = self
                        .events
                        .peek()
                        .map_or(self.source.len(), |(event, next)| match event {
                            Event::End(_) => next.end,
                            _ => next.start,
                        });
                    let block =
                        self.block(Kind::Paragraph(content), range.start..end.max(range.end));
                    out.push(block);
                    continue;
                }
            };
            let block = self.block(kind, range);
            out.push(block);
        }
        out
    }

    fn container(&mut self, tag: Tag<'a>, range: &Range<usize>) -> Kind {
        match tag {
            Tag::Heading { level, .. } => {
                let content = self.inlines();
                self.events.next();
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                let title = plain_text(&content);
                let base = slugify(&title);
                let seen = self.slugs.entry(base.clone()).or_default();
                let slug = match *seen {
                    0 => base,
                    n => format!("{base}-{n}"),
                };
                *seen += 1;
                self.headings.push(Heading {
                    level,
                    title,
                    slug,
                    offset: range.start,
                });
                Kind::Heading { level, content }
            }
            Tag::CodeBlock(kind) => Kind::Code {
                lang: match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split([' ', ',', '{'])
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                    CodeBlockKind::Indented => String::new(),
                },
                text: self.raw_text(),
            },
            Tag::MetadataBlock(_) => Kind::Code {
                lang: "yaml".to_owned(),
                text: self.raw_text(),
            },
            // Raw HTML is shown as source: it is never interpreted.
            Tag::HtmlBlock => Kind::Code {
                lang: "html".to_owned(),
                text: self.raw_text(),
            },
            Tag::BlockQuote(kind) => Kind::Quote {
                title: kind.map(|kind| match kind {
                    BlockQuoteKind::Note => "Note",
                    BlockQuoteKind::Tip => "Tip",
                    BlockQuoteKind::Important => "Important",
                    BlockQuoteKind::Warning => "Warning",
                    BlockQuoteKind::Caution => "Caution",
                }),
                blocks: self.blocks(),
            },
            Tag::List(start) => {
                let mut items = Vec::new();
                while let Some((event, _)) = self.events.next() {
                    match event {
                        Event::Start(Tag::Item) => items.push(self.item()),
                        Event::End(_) => break,
                        _ => {}
                    }
                }
                Kind::List { start, items }
            }
            Tag::Table(aligns) => Kind::Table {
                aligns,
                rows: self.table_rows(),
            },
            Tag::FootnoteDefinition(label) => Kind::Footnote {
                label: label.to_string(),
                blocks: self.blocks(),
            },
            _ => {
                let content = self.inlines();
                self.events.next();
                Kind::Paragraph(content)
            }
        }
    }

    fn item(&mut self) -> Item {
        // In loose lists the marker sits inside the item's first paragraph.
        let mut task = self.task_marker();
        let mut blocks = Vec::new();
        if task.is_none()
            && matches!(self.events.peek(), Some((Event::Start(Tag::Paragraph), _)))
            && let Some((_, range)) = self.events.next()
        {
            task = self.task_marker();
            let content = self.inlines();
            self.events.next();
            blocks.push(self.block(Kind::Paragraph(content), range));
        }
        blocks.extend(self.blocks());
        Item { task, blocks }
    }

    fn task_marker(&mut self) -> Option<(bool, usize)> {
        let (event, range) = self.events.peek()?;
        let Event::TaskListMarker(checked) = event else {
            return None;
        };
        let marker = (*checked, range.start);
        self.events.next();
        Some(marker)
    }

    fn table_rows(&mut self) -> Vec<Vec<Vec<Inline>>> {
        let mut rows = Vec::new();
        while let Some((event, _)) = self.events.next() {
            match event {
                Event::Start(Tag::TableHead | Tag::TableRow) => rows.push(Vec::new()),
                Event::Start(Tag::TableCell) => {
                    let cell = self.inlines();
                    self.events.next();
                    if let Some(row) = rows.last_mut() {
                        row.push(cell);
                    }
                }
                Event::End(TagEnd::Table) => break,
                _ => {}
            }
        }
        rows
    }

    /// Text of a leaf block, consuming its end tag.
    fn raw_text(&mut self) -> String {
        let mut text = String::new();
        for (event, _) in self.events.by_ref() {
            match event {
                Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => text.push_str(&t),
                Event::End(_) => break,
                _ => {}
            }
        }
        text.truncate(text.trim_end_matches('\n').len());
        text
    }

    /// Reads inline content, leaving the event that ends it in the stream.
    fn inlines(&mut self) -> Vec<Inline> {
        let mut out: Vec<Inline> = Vec::new();
        let mut style = Span::default();
        let (mut bold, mut italic, mut strike) = (0u32, 0u32, 0u32);
        while let Some((event, _)) = self.events.peek() {
            match event {
                Event::Start(tag) if !is_inline(tag) => break,
                Event::End(tag) if !is_inline_end(tag) => break,
                Event::Rule => break,
                _ => {}
            }
            let Some((event, _)) = self.events.next() else {
                break;
            };
            let mut push = |text: &str, code: bool| {
                let span = Span {
                    text: text.to_owned(),
                    bold: bold > 0,
                    italic: italic > 0,
                    strike: strike > 0,
                    code,
                    link: style.link.clone(),
                };
                match out.last_mut() {
                    Some(Inline::Text(last))
                        if (last.bold, last.italic, last.strike, last.code, &last.link)
                            == (span.bold, span.italic, span.strike, span.code, &span.link) =>
                    {
                        last.text.push_str(&span.text);
                    }
                    _ => out.push(Inline::Text(span)),
                }
            };
            match event {
                Event::Text(t) => push(&t, false),
                Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t) => push(&t, true),
                Event::SoftBreak => push(" ", false),
                Event::HardBreak => push("\n", false),
                Event::InlineHtml(t) => {
                    if t.to_ascii_lowercase().starts_with("<br") {
                        push("\n", false);
                    }
                }
                Event::FootnoteReference(label) => push(&format!("[{label}]"), false),
                Event::Start(Tag::Strong) => bold += 1,
                Event::End(TagEnd::Strong) => bold -= 1,
                Event::Start(Tag::Emphasis) => italic += 1,
                Event::End(TagEnd::Emphasis) => italic -= 1,
                Event::Start(Tag::Strikethrough) => strike += 1,
                Event::End(TagEnd::Strikethrough) => strike -= 1,
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    ..
                }) => {
                    style.link = Some(match link_type {
                        LinkType::WikiLink { .. } => wiki_target(&dest_url),
                        LinkType::Email => format!("mailto:{dest_url}"),
                        _ => dest_url.to_string(),
                    });
                }
                Event::End(TagEnd::Link) => style.link = None,
                Event::Start(Tag::Image { dest_url, .. }) => {
                    let mut alt = String::new();
                    let mut depth = 1;
                    for (event, _) in self.events.by_ref() {
                        match event {
                            Event::Start(_) => depth += 1,
                            Event::End(_) => depth -= 1,
                            Event::Text(t) | Event::Code(t) => alt.push_str(&t),
                            _ => {}
                        }
                        if depth == 0 {
                            break;
                        }
                    }
                    out.push(Inline::Image {
                        src: dest_url.to_string(),
                        alt,
                    });
                }
                _ => {}
            }
        }
        out
    }
}

/// `[[Note#Part]]` points to `Note.md#Part`.
fn wiki_target(dest: &str) -> String {
    let (page, fragment) = match dest.split_once('#') {
        Some((page, fragment)) => (page, Some(fragment)),
        None => (dest, None),
    };
    let mut target = page.to_owned();
    if !page.is_empty() && !is_markdown_name(page) {
        target.push_str(".md");
    }
    if let Some(fragment) = fragment {
        target.push('#');
        target.push_str(fragment);
    }
    target
}

pub fn is_markdown_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".md", ".markdown", ".mdown", ".mkd"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn is_inline(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. }
    )
}

fn is_inline_end(tag: &TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<Kind> {
        parse(source).blocks.into_iter().map(|b| b.kind).collect()
    }

    #[test]
    fn headings_get_unique_slugs_and_offsets() {
        let parsed = parse("# Hello, World!\n\ntext\n\n## Привет мир\n\n## Привет мир\n");
        let slugs: Vec<_> = parsed.headings.iter().map(|h| h.slug.as_str()).collect();
        assert_eq!(slugs, ["hello-world", "привет-мир", "привет-мир-1"]);
        assert_eq!(parsed.headings[1].offset, 23);
        assert_eq!(
            find_anchor(&parsed.headings, "%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82-мир"),
            Some(23)
        );
        assert_eq!(find_anchor(&parsed.headings, "nope"), None);
    }

    #[test]
    fn inline_styles_nest() {
        let Kind::Paragraph(content) = &kinds("a **b *c*** `d` [e](f)")[0] else {
            panic!()
        };
        let Inline::Text(c) = &content[2] else {
            panic!()
        };
        assert!(c.bold && c.italic && c.text == "c");
        let Inline::Text(link) = content.last().unwrap() else {
            panic!()
        };
        assert_eq!(link.link.as_deref(), Some("f"));
    }

    #[test]
    fn task_markers_point_at_source_in_tight_and_loose_lists() {
        for source in ["- [ ] a\n- [x] b\n", "- [ ] a\n\n- [x] b\n"] {
            let Kind::List { items, .. } = &kinds(source)[0] else {
                panic!()
            };
            assert_eq!(items.len(), 2);
            for item in items {
                let (checked, at) = item.task.expect("task");
                let expected = if checked { "[x]" } else { "[ ]" };
                assert_eq!(&source[at..at + 3], expected);
                assert_eq!(item.blocks.len(), 1);
            }
        }
    }

    #[test]
    fn nested_lists_stay_nested() {
        let Kind::List { items, start } = &kinds("1. a\n   - b\n   - c\n2. d\n")[0] else {
            panic!()
        };
        assert_eq!((*start, items.len()), (Some(1), 2));
        assert_eq!(items[0].blocks.len(), 2);
        assert!(matches!(&items[0].blocks[1].kind, Kind::List { items, .. } if items.len() == 2));
    }

    #[test]
    fn tables_keep_header_and_body_rows() {
        let Kind::Table { rows, aligns } = &kinds("| a | b |\n|---|--:|\n| 1 | 2 |\n")[0] else {
            panic!()
        };
        assert_eq!((rows.len(), aligns.len()), (2, 2));
        assert_eq!(plain_text(&rows[1][1]), "2");
    }

    #[test]
    fn code_quotes_frontmatter_html_and_images() {
        let all = kinds(
            "---\ntitle: x\n---\n\n```rust,ignore\nfn a() {}\n```\n\n> [!WARNING]\n> hot\n\n<div>\nhi\n</div>\n\n![alt](p.png)\n\n---\n",
        );
        assert!(
            matches!(&all[0], Kind::Code { lang, text } if lang == "yaml" && text == "title: x")
        );
        assert!(
            matches!(&all[1], Kind::Code { lang, text } if lang == "rust" && text == "fn a() {}")
        );
        assert!(
            matches!(&all[2], Kind::Quote { title: Some("Warning"), blocks } if blocks.len() == 1)
        );
        assert!(
            matches!(&all[3], Kind::Code { lang, text } if lang == "html" && text.contains("hi"))
        );
        assert!(
            matches!(&all[4], Kind::Paragraph(c) if matches!(&c[0], Inline::Image { alt, .. } if alt == "alt"))
        );
        assert_eq!(all[5], Kind::Rule);
    }

    #[test]
    fn wikilinks_resolve_to_markdown_files() {
        let Kind::Paragraph(content) = &kinds("see [[Note#Part|label]]")[0] else {
            panic!()
        };
        let Inline::Text(link) = &content[1] else {
            panic!()
        };
        assert_eq!(link.link.as_deref(), Some("Note.md#Part"));
        assert_eq!(link.text, "label");
    }

    #[test]
    fn unfinished_markup_never_panics() {
        let source =
            "# t\n\n- [ ] **a\n  > ```x\n| a |\n|--|\n[^1]: п [![i](u)](l)\n<div>\n* * *\n";
        for end in (0..=source.len()).filter(|i| source.is_char_boundary(*i)) {
            parse(&source[..end]);
        }
    }
}
