# Quill

A Markdown reader and editor for the files on your computer. It is a native Rust app with no browser engine inside, and it makes no network requests.

![Quill with the source on the left and the page on the right](docs/images/split.png)

## Features

- Three views: read, split and edit
- Tables, task lists, footnotes, alerts, wikilinks, local images and coloured code
- Task boxes that you can click on the page to change the source
- File tree, heading outline, search and recent files
- Light and dark themes that can follow the system
- Saves that cannot leave half a file, and a question before unsaved edits are lost

## Install

You need a current stable [Rust toolchain](https://rustup.rs). Quill has been tested on Linux (Debian 13, Wayland) only.

```sh
./install.sh
```

The script builds Quill, copies it to `~/.local/bin/quill`, and adds a launcher entry to `~/.local/share/applications`.

To try it without installing:

```sh
cargo run --release -- examples/tour.md
```

## Documentation

- [User guide](docs/user-guide.md): views, shortcuts, supported Markdown, how files are handled
- [Development](docs/development.md): how the code is organised, tests, design decisions

## License

This project has no license, so no permission to reuse the code is given. The bundled Noto fonts are separate: they are under the SIL Open Font License 1.1, see [assets/fonts/LICENSE.txt](assets/fonts/LICENSE.txt).
