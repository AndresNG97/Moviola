<p align="center">
  <b>English</b> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a>
</p>

<p align="center"><img alt="" src="assets/moviola.png" width="96"></p>

<h1 align="center">Moviola</h1>

<p align="center">
  <b>Saves what just happened in your game, and barely uses any resources.</b><br>
  Written in Rust.
</p>

<p align="center">
  <a href="https://github.com/AndresNG97/Moviola/releases/latest/download/Moviola-windows-x64.zip"><b>⬇ Download for Windows</b></a> (x64) · <a href="https://github.com/AndresNG97/Moviola/releases">All versions</a>
</p>

<img alt="The Moviola library, with six game clips" src="docs/clips.png" width="100%">

## What it does

- **Clips of what already happened.** Press a key and the last seconds or minutes become a video, from 1 second to 1 hour.
- **Light.** The graphics card’s video encoder does the work. With no game open, it does nothing.
- **Only the game.** It starts by itself with your games and records just their picture and sound, even if you switch windows. It can also follow a screen or a program.
- **Your choice of quality.** Resolution, FPS up to 144 and bitrate, in H.264, H.265 or AV1.
- **Ready to share.** Trim without losing quality, copy, and paste it into any chat. If it is too big, it is compressed to 10, 25, 50 or 100 MB.
- **Private.** No accounts, no uploads: clips are ordinary MP4 files in your Videos folder.

## Keys

| | |
|---|---|
| **F8** | Save the last 30 seconds |
| **Alt + F8** | Save the last 2 minutes |
| **Alt + F9** | Start or stop a recording |

They work while something is being captured, and you can change them in “Ajustes”.

## Install

1. Unzip the download into a folder you will keep. Both programs must stay together.
2. Open `moviola.exe`. You can close the window: a small engine stays in the tray.
3. Open a game and press **F8** after a good play.
4. To have it at every start, turn on “Empezar con Windows” in “Ajustes”.

> [!NOTE]
> The program is not signed, so Windows may show a warning: **More info › Run anyway**.

Needs Windows 11 and a graphics card with a video encoder. So far it has only been tested with an AMD card. Watching or compressing H.265 and AV1 clips inside Moviola needs the Windows extensions for those formats; H.264 always works. The app itself is only in Spanish for now.

## Build from source

```
cargo build --release
```

Details in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## License

[MIT](LICENSE)
