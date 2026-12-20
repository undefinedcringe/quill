# A tour of Quill

Quill shows Markdown as a page and lets you edit the source beside it. This file uses **bold**, *italic*, ***both***, ~~struck~~ text, `inline code`, and a [link to the tables](#tables). Кириллица тоже **работает**.

## Lists

1. Open a file or a folder
2. Read it, or press `Ctrl+2` to edit beside the page
   - Nested items keep their own bullets
   - Long items wrap under their own text instead of sliding back beneath the bullet, which keeps them easy to scan
3. Save with `Ctrl+S`

### Tasks

Click a box on the page and the source changes with it.

- [x] Read the tour
- [ ] Tick this box
- [ ] Write something

## Quotes and notes

> A plain quote, with *emphasis* inside it.

> [!TIP]
> Press `Ctrl+F` to search the page and the source at once.

> [!WARNING]
> If another program changes a file you are editing, Quill asks before it replaces anything.

## Code

```rust
fn main() {
    let greeting = "Hello from Quill";
    println!("{greeting}"); // Hover the block to copy it
}
```

## Tables

| Shortcut | What it does | Uses |
|:---------|:-------------|-----:|
| `Ctrl+1` | Shows the page on its own | 120 |
| `Ctrl+2` | Puts the editor next to the page, so that you can see each change as you type it, even in a long cell like this one | 64 |
| `Ctrl+3` | Shows the editor on its own | 8 |

## Images

![Waves](images/waves.png)

Images come from your disk. Web images appear as links, so opening a file never contacts a server:

![A picture on a server](https://example.com/picture.png)

---

A footnote.[^1]

[^1]: It sits at the end of the page.
