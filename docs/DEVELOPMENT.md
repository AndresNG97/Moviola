# Development

Moviola is two programs:

- **`moviola-engine.exe`** waits for a game, remembers its last moments and saves them when asked. It lives in the tray and is the only one that stays open.
- **`moviola.exe`** is the window: clips, editor, capture and settings. It closes completely.

They talk through window messages and two small files in `Documents\Moviola`: `settings.json` (written by the window, and by the tray menu when pausing) and `status.json` (written by the engine).

## Why it uses so little

- The picture comes from Windows.Graphics.Capture. It is scaled by the video processor and compressed by the encoder of the graphics card, and it only leaves video memory once compressed.
- Nothing is injected into the game.
- The buffer holds compressed video. The newest part stays in memory; what does not fit moves to disk (`replay.rs`).
- Saving a clip only copies bytes into an MP4. Nothing is compressed again.
- Without a game there is no capture, no Direct3D device and no timer.

Measured with `testgame` at 1440p60 on a Core i5-13600KF and a Radeon RX 9070 XT: 0.45 % CPU, 0.75 % of the 3D engine, 18 % of the video engine and 50 MB of memory plus the buffer. A still screen: no video engine and no extra watts. Waiting for a game: 0 % and under 3 MB.

## Worth knowing

- There is a key picture every half second. Cuts start on one of them, because Media Foundation plays picture and sound out of step when a file starts anywhere else.
- A still picture is compressed twice and then repeated from the buffer, without the graphics card.
- Do not trust the task manager alone: when the video engine of an AMD card wakes up, its driver counts the time asleep as work. Compare watts too (`PULSE` and `LIVELY` in `session.rs`).
- Sound is captured per process, so music and calls stay out. The engine's own sounds never appear in a clip.
- A recording is a fragmented MP4 while it grows, so it survives a crash. When it ends well it becomes an ordinary one without copying anything.
- If a full-screen game cannot be captured as a window, the engine falls back to its monitor, only while the game is in front.
- F8 also works while other modifiers are held: running with Shift must not stop it (`keys.rs`).

## Code

| Folder | What it does |
|---|---|
| `crates/moviola_core` | Rules without Windows: buffer, MP4, sound mixing, cutting, settings, what counts as a game. |
| `crates/moviola_windows` | Capture, encoder, sound (WASAPI), player, transcoding, clipboard, autostart. |
| `apps/moviola_engine` | The engine. |
| `apps/moviola` | The window (egui). |

Known games, and programs that are never games, are in `crates/moviola_core/src/known_programs.json`.

```
cargo build --release              # final build (slow)
cargo build --profile quick        # for trying things
cargo test                         # quick tests
tools/package.ps1                  # zip for a release; fails if it carries personal data
```

`crates/moviola_windows/examples` has what is needed to try the engine without a real game: `testgame` flashes and beeps once per second, `record` captures a window, `ctl` sends orders to the engine and `edit` cuts, compresses and plays a clip.

The tests of the window (`apps/moviola/src/tests.rs`) use the graphics card. Run them with `--ignored`, `MOVIOLA_HOME` pointing at a disposable folder with a few clips, and the engine already running with that same variable.

Quit the engine from the tray before a release build: Windows locks a running `.exe`.

Clips go to `Videos\Moviola`; settings, thumbnails and the log to `Documents\Moviola`. `MOVIOLA_HOME` replaces both.

## Publishing a version

1. Raise `version` in `Cargo.toml` and run `tools/package.ps1`.
2. Create a GitHub release and attach `dist/Moviola-windows-x64.zip`. The name matters: every README links to it.
