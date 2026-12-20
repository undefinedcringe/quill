# User guide

## Open something

```sh
quill notes.md     # a file
quill ~/notes      # a folder, shown in the sidebar
quill new.md       # a file that does not exist yet; saving creates it
quill              # the start screen, with recent files
```

Run `quill --help` for the options. You can also use the **File** menu, or drop a file or folder onto the window.

## Views

![The page in the light theme](images/read.png)

| View | Keys | Use |
|:-----|:-----|:----|
| Read | `Ctrl+1` | The page on its own |
| Split | `Ctrl+2` | The editor beside the page. Scrolling the editor moves the page with it. |
| Edit | `Ctrl+3` | The editor on its own |

Switching views keeps your place in the document. Quill remembers the view, theme, sidebar and recent files between runs.

The sidebar has two tabs. **Files** lists folders and Markdown files, without hidden ones. **Outline** lists the headings; click one to go there.

## Shortcuts

| Keys | Action |
|:-----|:-------|
| `Ctrl+N` | New note |
| `Ctrl+O` | Open a file |
| `Ctrl+Shift+O` | Open a folder |
| `Ctrl+S` | Save |
| `Ctrl+Shift+S` | Save as |
| `Ctrl+F` | Find |
| `Enter`, `Shift+Enter` in the find field | Next match, previous match |
| `Esc` | Close find |
| `Ctrl+\` | Show or hide the sidebar |
| `Ctrl++`, `Ctrl+-`, `Ctrl+0` | Zoom in, zoom out, reset |

In the split and edit views:

| Keys | Action |
|:-----|:-------|
| `Ctrl+B`, `Ctrl+I` | Bold, italic. Press again to remove. |
| `Ctrl+K` | Link |
| `Ctrl+Z` | Undo |
| `Tab`, `Shift+Tab` | Indent or outdent a list item or the selected lines |
| `Enter` in a list or quote | Continue it. On an empty item, end it. |

The bar above the editor also has headings, strikethrough, inline code, lists, tasks and quotes. **Heading** steps the line through levels 1 to 3 and back to plain text.

## Supported Markdown

Quill reads CommonMark, plus:

- Tables, strikethrough, task lists and footnotes
- Alerts: `> [!NOTE]`, `TIP`, `IMPORTANT`, `WARNING` and `CAUTION`
- Wikilinks: `[[Note]]` opens `Note.md` in the same folder, and `[[Note|label]]` shows other text
- YAML front matter, shown as a code block
- Links to headings in the same file, such as `[Views](#views)`

Some things appear as source instead of being drawn:

- Raw HTML and Mermaid diagrams are shown as code blocks
- Dollar-sign math stays as plain text

Code blocks are coloured for common languages. TypeScript uses the JavaScript rules and Kotlin uses the Java rules, so their colours are approximate. Point at a block to get a **Copy** button.

## Your files

- **Saving** writes a new file next to the old one and then swaps them, so a crash cannot leave half a file. Line endings, permissions and symlinks are kept.
- **Changes from other programs** are loaded automatically. If you have unsaved edits, Quill asks whether to load the version on disk or keep yours, and does not save until you choose.
- **Closing or opening something else** with unsaved edits asks first.
- Files must be UTF-8.

## Links and images

Quill treats documents as untrusted:

- Web and email links open in your default apps. Markdown links open in Quill. Every other link is refused, so a document cannot start a program.
- Images load from your disk only. Images on the web are shown as links, so opening a document never contacts a server.

## Limits

- One document is open at a time.
- There is no find and replace.
- A link to a heading in another file opens that file at the top.
