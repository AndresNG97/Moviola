<p align="center">
  <a href="README.md">English</a> ·
  <b>简体中文</b> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a>
</p>

<p align="center"><sub>本文为翻译，请以英文版 <a href="README.md">README</a> 为准。</sub></p>

<p align="center"><img alt="" src="assets/moviola.png" width="96"></p>

<h1 align="center">Moviola</h1>

<p align="center">
  <b>保存游戏中刚刚发生的一切，几乎不占用资源。</b><br>
  使用 Rust 编写。
</p>

<p align="center">
  <a href="https://github.com/AndresNG97/Moviola/releases/latest/download/Moviola-windows-x64.zip"><b>⬇ 下载 Windows 版</b></a> (x64) · <a href="https://github.com/AndresNG97/Moviola/releases">所有版本</a>
</p>

<img alt="Moviola 的片段库，包含六个游戏片段" src="docs/clips.png" width="100%">

## 功能

- **留住刚刚发生的画面。** 按下按键，最近几秒或几分钟就会变成视频，长度从 1 秒到 1 小时。
- **轻量。** 由显卡的视频编码器完成工作。没有打开游戏时，它什么也不做。
- **只录游戏。** 打开游戏后自动开始，即使切换窗口，也只录制游戏的画面和声音。也可以改为录制某个屏幕或程序。
- **自选画质。** 可设置分辨率、最高 144 的 FPS 和码率，支持 H.264、H.265 和 AV1。
- **方便分享。** 无损剪切、复制，然后粘贴到任何聊天中。如果文件太大，可压缩到 10、25、50 或 100 MB。
- **私密。** 无需账号，也不会上传：片段就是“视频”文件夹中的普通 MP4 文件。

## 按键

| | |
|---|---|
| **F8** | 保存最近 30 秒 |
| **Alt + F8** | 保存最近 2 分钟 |
| **Alt + F9** | 开始或停止录制 |

在捕获过程中有效，可在“Ajustes”中更改。

## 安装

1. 将下载的文件解压到一个固定的文件夹。两个程序必须放在一起。
2. 打开 `moviola.exe`。窗口可以关闭，托盘中会保留一个小引擎。
3. 打开游戏，在精彩操作之后按 **F8**。
4. 如需开机自动启动，请在“Ajustes”中打开“Empezar con Windows”。

> [!NOTE]
> 程序没有签名，Windows 可能会发出警告：**更多信息 › 仍要运行**。

需要 Windows 11 和带有视频编码器的显卡，目前仅在 AMD 显卡上测试过。要在 Moviola 中观看或压缩 H.265 和 AV1 片段，需要安装相应格式的 Windows 扩展；H.264 始终可用。应用界面目前只有西班牙语。

## 编译

```
cargo build --release
```

详细信息（英文）： [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)

## 许可证

[MIT](LICENSE)
