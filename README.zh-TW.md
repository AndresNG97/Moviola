<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <b>繁體中文</b> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a>
</p>

<p align="center"><sub>本文為翻譯，請以英文版 <a href="README.md">README</a> 為準。</sub></p>

<p align="center"><img alt="" src="assets/moviola.png" width="96"></p>

<h1 align="center">Moviola</h1>

<p align="center">
  <b>儲存遊戲中剛剛發生的一切，幾乎不佔用資源。</b><br>
  以 Rust 撰寫。
</p>

<p align="center">
  <a href="https://github.com/AndresNG97/Moviola/releases/latest/download/Moviola-windows-x64.zip"><b>⬇ 下載 Windows 版</b></a> (x64) · <a href="https://github.com/AndresNG97/Moviola/releases">所有版本</a>
</p>

<img alt="Moviola 的片段庫，包含六個遊戲片段" src="docs/clips.png" width="100%">

## 功能

- **留住剛剛發生的畫面。** 按下按鍵，最近幾秒或幾分鐘就會變成影片，長度從 1 秒到 1 小時。
- **輕量。** 由顯示卡的影片編碼器負責運算。沒有開啟遊戲時，它什麼也不做。
- **只錄遊戲。** 開啟遊戲後自動開始，即使切換視窗，也只錄製遊戲的畫面與聲音。也可以改為錄製某個螢幕或程式。
- **自選畫質。** 可設定解析度、最高 144 的 FPS 與位元率，支援 H.264、H.265 與 AV1。
- **方便分享。** 無損剪輯、複製，然後貼到任何聊天中。如果檔案太大，可壓縮到 10、25、50 或 100 MB。
- **私密。** 不需帳號，也不會上傳：片段就是「影片」資料夾中的一般 MP4 檔案。

## 按鍵

| | |
|---|---|
| **F8** | 儲存最近 30 秒 |
| **Alt + F8** | 儲存最近 2 分鐘 |
| **Alt + F9** | 開始或停止錄製 |

在擷取過程中有效，可在「Ajustes」中變更。

## 安裝

1. 將下載的檔案解壓縮到固定的資料夾。兩個程式必須放在一起。
2. 開啟 `moviola.exe`。視窗可以關閉，系統匣中會保留一個小引擎。
3. 開啟遊戲，在精彩操作之後按 **F8**。
4. 若要開機自動啟動，請在「Ajustes」中開啟「Empezar con Windows」。

> [!NOTE]
> 程式沒有簽章，Windows 可能會顯示警告：**其他資訊 › 仍要執行**。

需要 Windows 11 與具備影片編碼器的顯示卡，目前僅在 AMD 顯示卡上測試過。要在 Moviola 中觀看或壓縮 H.265 與 AV1 片段，需要安裝相應格式的 Windows 擴充功能；H.264 一律可用。應用程式介面目前只有西班牙文。

## 編譯

```
cargo build --release
```

詳細資訊（英文）： [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)

## 授權條款

[MIT](LICENSE)
