<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <b>日本語</b> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a>
</p>

<p align="center"><sub>これは翻訳です。正式な内容は英語版の <a href="README.md">README</a> をご覧ください。</sub></p>

<p align="center"><img alt="" src="assets/moviola.png" width="96"></p>

<h1 align="center">Moviola</h1>

<p align="center">
  <b>ゲームでたった今起きたことを保存。リソースはほとんど使いません。</b><br>
  Rust で書かれています。
</p>

<p align="center">
  <a href="https://github.com/AndresNG97/Moviola/releases/latest/download/Moviola-windows-x64.zip"><b>⬇ Windows 版をダウンロード</b></a> (x64) · <a href="https://github.com/AndresNG97/Moviola/releases">すべてのバージョン</a>
</p>

<img alt="6 つのゲームクリップが並ぶ Moviola のライブラリ" src="docs/clips.png" width="100%">

## 特長

- **過ぎた場面をクリップに。** キーを押すと、直前の数秒から数分が動画になります。長さは 1 秒から 1 時間まで。
- **軽い。** 処理はグラフィックカードの動画エンコーダーが担当します。ゲームを開いていないときは何もしません。
- **ゲームだけを録画。** ゲームを開くと自動で始まり、別のウィンドウに切り替えてもゲームの映像と音だけを記録します。画面やプログラムを対象にすることもできます。
- **画質を選べる。** 解像度、最大 144 FPS、ビットレートを設定でき、H.264、H.265、AV1 に対応しています。
- **すぐに共有。** 画質を落とさずに切り取り、コピーしてチャットに貼り付けるだけ。大きすぎる場合は 10、25、50、100 MB に圧縮できます。
- **プライベート。** アカウントもアップロードもありません。クリップは「ビデオ」フォルダーの普通の MP4 ファイルです。

## キー

| | |
|---|---|
| **F8** | 直前の 30 秒を保存 |
| **Alt + F8** | 直前の 2 分を保存 |
| **Alt + F9** | 録画の開始と停止 |

キャプチャ中に使えます。「Ajustes」で変更できます。

## インストール

1. ダウンロードしたファイルを、今後も使うフォルダーに展開します。2 つのプログラムは同じ場所に置いてください。
2. `moviola.exe` を開きます。ウィンドウは閉じてもかまいません。小さなエンジンがトレイに残ります。
3. ゲームを開き、良い場面のあとに **F8** を押します。
4. 起動時に自動で始めるには、「Ajustes」の「Empezar con Windows」をオンにします。

> [!NOTE]
> 署名されていないため、Windows が警告を出すことがあります：**詳細情報 › 実行**。

Windows 11 と、動画エンコーダーを備えたグラフィックカードが必要です。今のところ AMD のカードでのみ動作を確認しています。H.265 と AV1 のクリップを Moviola 内で再生・圧縮するには、各形式の Windows 拡張機能が必要です。H.264 は常に使えます。アプリの表示は今のところスペイン語のみです。

## ビルド

```
cargo build --release
```

詳細（英語）： [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)

## ライセンス

[MIT](LICENSE)
