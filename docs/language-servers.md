# Language servers

Language servers give kalipso-cli's editor go to definition (F12) and the problems in a file (F8).
Kalipso ships none: it uses whichever of these is installed, and asks before it starts one.

| Language | Files | Server |
|---|---|---|
| Rust | `.rs` | `rust-analyzer` (`rustup component add rust-analyzer`) |
| Python | `.py` | `pyright-langserver` (`npm install -g pyright`), or else `pylsp` (`pip install python-lsp-server`) |
| TypeScript / JavaScript | `.ts`, `.tsx`, `.js`, `.jsx` | `typescript-language-server` (`npm install -g typescript-language-server typescript`) |
| Go | `.go` | `gopls` (`go install golang.org/x/tools/gopls@latest`) |
| C / C++ | `.c`, `.h`, `.cpp`, `.cc`, `.cxx`, `.hpp` | `clangd` (from your system's LLVM or clang packages) |

kalipso-cli looks for the server on the `PATH` it started with. A server installed through nvm or a
similar tool needs to be on that `PATH` too, so start kalipso-cli from a shell that has it.

## Consent

**Language servers run code from the project they open**, such as build scripts and macros, so
opening a file never starts one. The first F12 or F8 that needs a server asks you, naming it: "Start
rust-analyzer? It can run code from this project." A yes is saved in
`~/.config/kalipso/config.json`, under `trusted_servers`, as the server's name in that project's
list, and the server then starts by itself there. A project in two languages asks once for each. To
take it back, remove the name, or the whole project, from that list.

Each server runs in the project's folder, without `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`,
`OPENAI_API_KEY`, `XAI_API_KEY` or `OPENROUTER_API_KEY` in its environment, and it stops when
kalipso-cli does.

## Supported features

| Key | Feature |
|---|---|
| F12 | Go to definition (the first location if there are several) |
| Shift+F12 | Come back |
| F8 | Move between problems, which are also shown next to their lines |
| Ctrl+K on a problem's line | Have Claude fix it: see [Ask Claude in the editor](editor.md#ask-claude-in-the-editor) |

Completion, hover and rename are not built yet.

## When nothing happens

- **"No language server found"** means none for that file is on kalipso-cli's `PATH`. Install one from
  the table, then press F12 again.
- **"No language server is known for this kind of file"** means its extension isn't in the table
  above.
- **No prompt, no result:** the file may be new and unsaved, which no server can take until it's
  saved, or the server may still be indexing the project. rust-analyzer and clangd can take a while
  on a large one.
