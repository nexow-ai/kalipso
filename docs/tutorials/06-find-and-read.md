# Find and read

Find any file in a few letters, search the whole project's text, jump to definitions, and read
Markdown, SVGs and pictures the way they're meant to look. About ten minutes.

## Find a file

```keys
Ctrl+P  Open file: every file in the project
"wavrs"  Type a few letters of its name, in order
↓  Move to the one you want
Enter  Open it
```

A few letters in order are enough: `wavrs` finds `src/wave.rs`. Ctrl+P works from every pane but
the Terminal pane, where the tab's program gets it.

## Search the project

```keys
Alt+F  Search project: type the text to find, like "height("
Enter  Search, and list every match as path:line: text
↓  Pick one. Typing filters the list
Enter  Open the match you picked, at its line, selected
```

With a single line selected, Alt+F starts with it typed, and otherwise with your last search. The
search skips gitignored files, and files that may hold secrets, such as `.env` and private keys.

Inside the open file, Ctrl+F finds text, F3 and Shift+F3 go to the next and previous match, and
Ctrl+G goes to a line.

## Jump to definitions

```keys
←  Put the cursor on the name, at the start of the selected match
F12  Go to the definition of what's under the cursor
Shift+F12  Come back
F8  Go to the next problem
```

The first F12 or F8 in a project asks before it starts the language server, because language servers
run the project's code. Press it again once the server is up. A yes is saved for that project. Rust,
Python, TypeScript and JavaScript, Go and C/C++ are covered: see
[Language servers](../language-servers.md).

## Read Markdown and SVG

Open a `README.md` and it shows as GitHub renders it: headings, lists, task lists, tables, quotes,
alerts and highlighted code. An SVG shows as a picture.

```keys
Alt+V  Switch between the preview and the code
PgDn  Scroll the preview: ↑/↓, PgUp/PgDn, Home/End and the wheel all work
```

The **Preview** and **Code** buttons at the top right of the editor do the same. The preview follows
your unsaved edits, so you can write on one side of Alt+V and read on the other.

## Look at pictures

PNG, JPEG, GIF, WebP, BMP and ICO files open as pictures, fitted to the pane, with their size
underneath. WezTerm, which is the Kalipso window, kitty, iTerm2 and terminals with sixel show real
pixels, and others draw them in half-height blocks.

PDFs open a page at a time, and videos play, sound and all. Other text files open as code,
highlighted in over 180 languages and file formats. More in
[Languages, previews and images](../editor.md#languages-previews-and-images).

Next: [Several projects in one window](07-projects-in-tabs.md).
