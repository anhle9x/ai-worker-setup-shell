# AI Worker setup window

The window of the [AI Worker](https://github.com/anhle9x/ai-worker) installer, one program for macOS, Windows and Ubuntu.
Tiếng Việt: [README.vi.md](README.vi.md).

It is a thin shell made with [Tauri](https://tauri.app): it shows the pages of a `ui` folder that ships next to it, runs the
install program, reads the `@@` lines that program prints and sends the state to the page. The pages, the words (English and
Vietnamese) and the install itself live in the AI Worker repository, so a change of words or pages needs no new shell. The shell
never asks for a password: the install asks through the system (osascript, pkexec, UAC).

| Path | What it is |
| --- | --- |
| `crates/aiw-steps` | Reads the `@@` lines into the state of the Installation and Done screens. Standard library only. |
| `cases/` | The shared `@@` cases, copied from `tests/setup-window/cases` in the AI Worker repository. Keep them equal. |
| `shell/` | The window. |

## Where it looks

| What | Where |
| --- | --- |
| Pages | `AIW_SETUP_UI`, else `ui/` in `Contents/Resources` (macOS) or next to the program |
| Install program | `AIW_SETUP_PROGRAM`, else `setup/install-steps.sh` (macOS, Linux) or `setup\INSTALL-Windows.bat` (Windows) in the same place |
| Language | `AI_WORKER_LANG`, else `LANG` |

The page calls `install(args)` and listens to `run` events: the steps, the log, notes, commands to paste, the outcome.

## Build and test

```bash
cargo test -p aiw-steps
```

```bash
cargo build --release -p ai-worker-setup
```

Linux needs `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev`. CI builds macOS universal, Windows x64, Linux amd64 and Linux arm64;
a `v*` tag makes a release with `SHA256SUMS`, which the AI Worker repository pins.
