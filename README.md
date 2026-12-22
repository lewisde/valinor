[![Discord Server](https://img.shields.io/discord/1015005816094478347.svg?logo=discord&style=flat-square)](https://discord.gg/SNcFbYmzbq)

# Valin ⚒️

**Valin** ⚒️ is a **Work-In-Progress** cross-platform code editor, made with [Freya 🦀](https://github.com/marc2332/freya) and Rust.

> **Valin** name is derived from [Dvalinn](https://en.wikipedia.org/wiki/Dvalinn) and it was previously known as `freya-editor`.

![Demo](./valin.png)

## Installation

### Flatpak (Linux)

```sh
flatpak remote-add --if-not-exists --no-gpg-verify --user valin https://marc2332.github.io/valin
flatpak install --user valin io.marc.valin
```

### Cargo

```sh
cargo install valin
```

## Notes
- It currently uses Jetbrains Mono for the text editor, you must have it installed.
- The syntax highlighter is still very generic and is targeted to Rust code at the moment.

## Features

- [x] Open folders
- [x] Open files
- [x] Save files
- [x] Generic Syntax highlighting
- [x] Text editing
- [x] Text selection
- [x] Copy
- [x] Paste
- [x] Undo
- [x] Redo
- [x] Files explorer
- [x] Settings
- [x] Resizable panels

# Shortcuts
- `Alt E`: Toggle focus between the files explorer and the code editors
- `Alt .`: Increase font size
- `Alt ,`: Decrease font size
- `Alt +`: Split Panel
- `Alt -`: Close Panel
- `Alt ArrowsLeft/Right`: Focus the previous/next panels
- `Ctrl/Cmd W`: Close Tab
- `Ctrl/Cmd P`: Search Files
- `Ctrl/Cmd Shift P`: Toggle Commander
- `Ctrl/Cmd O`: Open File (native file dialog)
- `Ctrl/Cmd Shift O`: Open Folder (native folder dialog)
- `Ctrl/Cmd F3`: Toggle FPS overlay
- `Ctrl/Cmd \``: Toggle Terminal panel
- `Ctrl/Cmd B`: Build/run (`cargo run`) in the Terminal panel
- The Terminal starts in the open project folder when one is open
- Right-click a root folder in the File Explorer to close/remove it
- `Escape`: Close popup / focus previous view
- `Ctrl/Cmd Tab`: Cycle tab switcher (forward)
- `Ctrl/Cmd Shift Tab`: Cycle tab switcher (backward)
- `Arrows`: Navigate the files explorer when focused
- `Enter`: Open file / toggle folder in the files explorer (when focused)
- `Alt ArrowsUp/Down`: Scroll the editor and the cursor with increased speed
- `Ctrl ArrowsUp/Down`: Scroll the cursor with increased speed
- `Ctrl/Cmd Z`: Undo
- `Ctrl/Cmd Y`: Redo
- `Ctrl/Cmd X`: Cut
- `Ctrl/Cmd C`: Copy
- `Ctrl/Cmd V`: Paste
- `Ctrl/Cmd S`: Save

Notes:
- Find in file / search across files is not implemented yet.

[MIT License](./LICENSE.md)
