#!/bin/sh
# Builds Quill and installs it for the current user.
set -eu
cd "$(dirname "$0")"
cargo build --release
bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
install -Dm755 target/release/quill "$bin/quill"
mkdir -p "$apps"
sed "s|^Exec=quill|Exec=\"$bin/quill\"|" assets/quill.desktop > "$apps/quill.desktop"
echo "Installed $bin/quill"
