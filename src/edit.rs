//! Text operations behind the formatting shortcuts. All positions are byte
//! offsets; each operation returns the selection to show afterwards.

use std::ops::Range;

/// Wraps the selection in `marker`, or removes the markers if already there.
pub fn toggle_wrap(text: &mut String, sel: Range<usize>, marker: &str) -> Range<usize> {
    // Leave surrounding whitespace outside: `** word **` is not bold.
    let selected = &text[sel.clone()];
    let trimmed = selected.trim();
    let sel = if trimmed.is_empty() {
        sel.start..sel.start
    } else {
        let start = sel.start + (selected.len() - selected.trim_start().len());
        start..start + trimmed.len()
    };
    let len = marker.len();
    let inner = &text[sel.clone()];
    if inner.len() >= 2 * len && is_wrapped(inner, marker) {
        text.replace_range(sel.end - len..sel.end, "");
        text.replace_range(sel.start..sel.start + len, "");
        return sel.start..sel.end - 2 * len;
    }
    // Count the whole run of markers: `*` next to `**word**` is not italic.
    let c = marker.chars().next().unwrap_or_default();
    let lead = text[..sel.start]
        .chars()
        .rev()
        .take_while(|x| *x == c)
        .count();
    let trail = text[sel.end..].chars().take_while(|x| *x == c).count();
    if has_marker(lead.min(trail), marker) {
        text.replace_range(sel.end..sel.end + len, "");
        text.replace_range(sel.start - len..sel.start, "");
        return sel.start - len..sel.end - len;
    }
    text.insert_str(sel.end, marker);
    text.insert_str(sel.start, marker);
    sel.start + len..sel.end + len
}

/// Whether `text` is delimited by exactly this kind of marker. The run length
/// separates `*italic*` from `**bold**`; `***both***` counts as either.
fn is_wrapped(text: &str, marker: &str) -> bool {
    let Some(c) = marker.chars().next() else {
        return false;
    };
    let lead = text.chars().take_while(|x| *x == c).count();
    let trail = text.chars().rev().take_while(|x| *x == c).count();
    has_marker(lead.min(trail), marker)
}

fn has_marker(run: usize, marker: &str) -> bool {
    match marker {
        "*" => run % 2 == 1,
        _ => run >= marker.len(),
    }
}

pub fn insert_link(text: &mut String, sel: Range<usize>) -> Range<usize> {
    let label = text[sel.clone()].to_owned();
    if label.starts_with("http://") || label.starts_with("https://") {
        text.replace_range(sel.clone(), &format!("[]({label})"));
        return sel.start + 1..sel.start + 1;
    }
    text.replace_range(sel.clone(), &format!("[{label}](url)"));
    let url = sel.start + label.len() + 3;
    url..url + 3
}

/// Adds `prefix` to every selected line, or removes it if all lines have it.
pub fn toggle_prefix(text: &mut String, sel: Range<usize>, prefix: &str) -> Range<usize> {
    let lines = line_span(text, &sel);
    let old = &text[lines.clone()];
    let remove = old.split('\n').all(|line| line.starts_with(prefix));
    let new = old
        .split('\n')
        .map(|line| match line.strip_prefix(prefix) {
            Some(rest) if remove => rest.to_owned(),
            Some(_) => line.to_owned(),
            None => format!("{prefix}{line}"),
        })
        .collect::<Vec<_>>()
        .join("\n");
    replace_lines(text, lines, &new, &sel)
}

/// Steps the current line through plain text, `#`, `##`, `###`.
pub fn cycle_heading(text: &mut String, sel: Range<usize>) -> Range<usize> {
    let line = line_span(text, &(sel.start..sel.start));
    let old = text[line.clone()].to_owned();
    let hashes = old.chars().take_while(|c| *c == '#').count();
    let (level, body) = match old[hashes..].strip_prefix(' ') {
        Some(body) if (1..=6).contains(&hashes) => (hashes, body),
        _ => (0, old.as_str()),
    };
    let new = match level {
        0..=2 => format!("{} {body}", "#".repeat(level + 1)),
        _ => body.to_owned(),
    };
    text.replace_range(line.clone(), &new);
    let end = line.start + new.len();
    end..end
}

/// After Enter at `cursor` (already past the new `\n`): continues a list or
/// quote, or ends it when the previous item was empty.
pub fn continue_line(text: &mut String, cursor: usize) -> Option<usize> {
    let before = text.get(..cursor)?.strip_suffix('\n')?;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    let line = &before[start..];
    let indent = line.len() - line.trim_start().len();
    let (marker_len, next) = list_marker(&line[indent..])?;
    if line[indent + marker_len..].trim().is_empty() {
        text.replace_range(start..cursor, "");
        return Some(start);
    }
    let insert = format!("{}{next}", &line[..indent]);
    text.insert_str(cursor, &insert);
    Some(cursor + insert.len())
}

/// Length of the marker at the start of `line` and the marker that follows it.
fn list_marker(line: &str) -> Option<(usize, String)> {
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(bullet) {
            let task = ["[ ] ", "[x] ", "[X] "].iter().any(|t| rest.starts_with(t));
            return Some(if task {
                (6, format!("{bullet}[ ] "))
            } else {
                (2, bullet.to_owned())
            });
        }
    }
    if line.starts_with("> ") {
        return Some((2, "> ".to_owned()));
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &line[digits..];
    let delimiter = rest.chars().next().filter(|c| matches!(c, '.' | ')'))?;
    if !rest[1..].starts_with(' ') {
        return None;
    }
    let number: u64 = line[..digits].parse().ok()?;
    Some((
        digits + 2,
        format!("{}{delimiter} ", number.checked_add(1)?),
    ))
}

/// Indents (or outdents) the selected lines by two spaces.
pub fn indent(text: &mut String, sel: Range<usize>, outdent: bool) -> Range<usize> {
    let lines = line_span(text, &sel);
    let new = text[lines.clone()]
        .split('\n')
        .map(|line| match outdent {
            true => line
                .strip_prefix("  ")
                .or_else(|| line.strip_prefix(['\t', ' ']))
                .unwrap_or(line)
                .to_owned(),
            false => format!("  {line}"),
        })
        .collect::<Vec<_>>()
        .join("\n");
    replace_lines(text, lines, &new, &sel)
}

/// Whether Tab should indent: the line is a list item or several lines are selected.
pub fn tab_indents(text: &str, sel: &Range<usize>) -> bool {
    let lines = &text[line_span(text, sel)];
    lines.contains('\n') || list_marker(lines.trim_start()).is_some()
}

/// Flips the task marker whose `[` is at `offset`.
pub fn toggle_task(text: &mut String, offset: usize) {
    let new = match text.get(offset..offset + 3) {
        Some("[ ]") => "[x]",
        Some("[x]" | "[X]") => "[ ]",
        _ => return,
    };
    text.replace_range(offset..offset + 3, new);
}

/// Case-insensitive search; ranges are bytes in `text` and never overlap.
pub fn find_all(text: &str, query: &str) -> Vec<Range<usize>> {
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    // Lowercasing can change byte lengths, so keep each char's source range.
    let hay: Vec<(char, usize, usize)> = text
        .char_indices()
        .flat_map(|(i, c)| c.to_lowercase().map(move |l| (l, i, i + c.len_utf8())))
        .collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if needle.iter().zip(&hay[i..]).all(|(n, (c, ..))| n == c) {
            let last = i + needle.len() - 1;
            found.push(hay[i].1..hay[last].2);
            i += needle.len();
        } else {
            i += 1;
        }
    }
    found
}

fn line_span(text: &str, sel: &Range<usize>) -> Range<usize> {
    let start = text[..sel.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[sel.end..]
        .find('\n')
        .map_or(text.len(), |i| sel.end + i);
    start..end
}

fn replace_lines(
    text: &mut String,
    lines: Range<usize>,
    new: &str,
    sel: &Range<usize>,
) -> Range<usize> {
    let grown = new.len() as isize - lines.len() as isize;
    text.replace_range(lines.clone(), new);
    let end = lines.start + new.len();
    if sel.is_empty() {
        let cursor = sel
            .start
            .saturating_add_signed(grown)
            .clamp(lines.start, end);
        cursor..cursor
    } else {
        lines.start..end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, f: impl FnOnce(&mut String) -> Range<usize>) -> (String, String) {
        let mut text = text.to_owned();
        let sel = f(&mut text);
        let selected = text[sel].to_owned();
        (text, selected)
    }

    #[test]
    fn wrap_toggles_both_ways() {
        let (text, selected) = run("a слово b", |t| toggle_wrap(t, 2..12, "**"));
        assert_eq!(
            (text.as_str(), selected.as_str()),
            ("a **слово** b", "слово")
        );
        let (text, _) = run("a **word** b", |t| toggle_wrap(t, 4..8, "**"));
        assert_eq!(text, "a word b");
        let (text, _) = run("a **word** b", |t| toggle_wrap(t, 2..10, "**"));
        assert_eq!(text, "a word b");
    }

    #[test]
    fn italic_does_not_eat_bold_markers() {
        let (text, _) = run("**word**", |t| toggle_wrap(t, 2..6, "*"));
        assert_eq!(text, "***word***");
        let (text, _) = run("***word***", |t| toggle_wrap(t, 3..7, "*"));
        assert_eq!(text, "**word**");
    }

    #[test]
    fn wrap_keeps_whitespace_outside_and_works_at_edges() {
        assert_eq!(run("word ", |t| toggle_wrap(t, 0..5, "*")).0, "*word* ");
        assert_eq!(run("", |t| toggle_wrap(t, 0..0, "`")).0, "``");
        assert_eq!(run("я", |t| toggle_wrap(t, 0..2, "**")).0, "**я**");
    }

    #[test]
    fn links() {
        assert_eq!(
            run("see docs", |t| insert_link(t, 4..8)),
            ("see [docs](url)".into(), "url".into())
        );
        assert_eq!(
            run("https://a.b", |t| insert_link(t, 0..11)).0,
            "[](https://a.b)"
        );
    }

    #[test]
    fn prefixes_and_headings() {
        assert_eq!(
            run("a\nb\nc", |t| toggle_prefix(t, 0..3, "- ")).0,
            "- a\n- b\nc"
        );
        assert_eq!(
            run("- a\n- b\nc", |t| toggle_prefix(t, 0..6, "- ")).0,
            "a\nb\nc"
        );
        assert_eq!(run("x\nt", |t| cycle_heading(t, 2..2)).0, "x\n# t");
        assert_eq!(run("### t", |t| cycle_heading(t, 0..0)).0, "t");
        assert_eq!(run("#tag", |t| cycle_heading(t, 0..0)).0, "# #tag");
    }

    #[test]
    fn enter_continues_and_ends_lists() {
        let enter = |line: &str| {
            let mut text = format!("{line}\n");
            let at = text.len();
            continue_line(&mut text, at).map(|_| text)
        };
        assert_eq!(enter("  - a").as_deref(), Some("  - a\n  - "));
        assert_eq!(enter("9. a").as_deref(), Some("9. a\n10. "));
        assert_eq!(enter("- [x] a").as_deref(), Some("- [x] a\n- [ ] "));
        assert_eq!(enter("- ").as_deref(), Some(""));
        assert_eq!(enter("- [ ] ").as_deref(), Some(""));
        assert_eq!(enter("plain"), None);
        assert_eq!(enter("2024.5"), None);
    }

    #[test]
    fn indentation() {
        assert_eq!(
            run("- a", |t| indent(t, 3..3, false)),
            ("  - a".into(), "".into())
        );
        assert_eq!(run("  - a\nb", |t| indent(t, 0..7, true)).0, "- a\nb");
        assert!(tab_indents("- a", &(3..3)));
        assert!(!tab_indents("a", &(1..1)));
    }

    #[test]
    fn tasks_flip_only_real_markers() {
        let mut text = "- [ ] a".to_owned();
        toggle_task(&mut text, 2);
        assert_eq!(text, "- [x] a");
        toggle_task(&mut text, 2);
        assert_eq!(text, "- [ ] a");
        toggle_task(&mut text, 5);
        toggle_task(&mut text, 99);
        assert_eq!(text, "- [ ] a");
    }

    #[test]
    fn search_ignores_case_and_maps_to_source_bytes() {
        let text = "İx Привет привет";
        let hits: Vec<_> = find_all(text, "ПРИВЕТ")
            .into_iter()
            .map(|r| &text[r])
            .collect();
        assert_eq!(hits, ["Привет", "привет"]);
        assert_eq!(find_all("aaaa", "aa").len(), 2);
        assert!(find_all("abc", "").is_empty());
    }
}
