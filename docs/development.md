# Development

## Commands

```sh
cargo run -- examples/tour.md
cargo test
cargo clippy --all-targets
cargo fmt
```

The first test build is slow, because the interface tests compile a software renderer.

To render the interface to PNG files:

```sh
QUILL_SHOTS=/some/folder cargo test shots -- --ignored
```

The folder must exist. The images in `docs/images` come from this test.

## Code

| File | Role |
|:-----|:-----|
| `src/main.rs` | Command line and window |
| `src/app.rs` | Application state, shortcuts, panels, dialogs |
| `src/document.rs` | Loading, saving, noticing outside changes |
| `src/markdown.rs` | Parses Markdown into blocks that remember their place in the source |
| `src/reader.rs` | Draws the blocks as a page |
| `src/highlight.rs` | Colours the source in the editor |
| `src/edit.rs` | Text operations: formatting, list continuation, search |
| `src/files.rs` | The folder tree |
| `src/theme.rs` | Fonts and colours |
| `src/app_tests.rs` | Tests that drive the whole interface |

`markdown.rs`, `edit.rs` and `document.rs` do not depend on the interface and have their own unit tests.

## From text to page

1. `Document::text` is the only copy of the document that can be edited.
2. When it changes, `App::refresh` parses it again and repeats the search.
3. `Reader::show` draws the blocks and returns actions, such as a clicked link or task box.
4. `App` carries out the actions. Ticking a box edits the source, which leads back to step 2.

Positions are byte offsets into the source everywhere, so the outline, search, editor and page all share one coordinate. `egui` counts characters instead; `byte_range` and `char_range` in `app.rs` convert between them.

## Decisions

**A custom page renderer.** Quill draws pages itself on top of `pulldown-cmark`. That gives it real bold and italic fonts, and a link from every block to its source.

**Only visible blocks are drawn.** The reader remembers the height of each block by a hash of its source, so an edit only measures the blocks it touched. Blocks that have not been seen yet get an estimated height and are measured a few milliseconds per frame. During that time the reader holds its position.

**Undo per document.** The editor's ID changes with each opened document, so undo cannot bring back text from another file.

**Safe saving.** `write_atomic` writes a temporary file in the same folder, flushes it and renames it over the target. Before saving, Quill compares the modification time and size on disk with the last known ones.

**File dialogs run on their own thread,** because the system dialog blocks until it is closed.
