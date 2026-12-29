<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <b>Deutsch</b> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a>
</p>

<p align="center"><sub>Dies ist eine Übersetzung; maßgeblich ist die englische <a href="README.md">README</a>.</sub></p>

<p align="center"><img alt="" src="assets/moviola.png" width="96"></p>

<h1 align="center">Moviola</h1>

<p align="center">
  <b>Speichert, was gerade in deinem Spiel passiert ist, und braucht kaum Ressourcen.</b><br>
  In Rust geschrieben.
</p>

<p align="center">
  <a href="https://github.com/AndresNG97/Moviola/releases/latest/download/Moviola-windows-x64.zip"><b>⬇ Für Windows herunterladen</b></a> (x64) · <a href="https://github.com/AndresNG97/Moviola/releases">Alle Versionen</a>
</p>

<img alt="Die Moviola-Bibliothek mit sechs Spielclips" src="docs/clips.png" width="100%">

## Was es kann

- **Clips von dem, was schon passiert ist.** Ein Tastendruck, und die letzten Sekunden oder Minuten werden zum Video, von 1 Sekunde bis 1 Stunde.
- **Sparsam.** Die Arbeit übernimmt der Videoencoder der Grafikkarte. Ohne offenes Spiel tut es nichts.
- **Nur das Spiel.** Es startet von selbst mit deinen Spielen und nimmt nur deren Bild und Ton auf, auch wenn du das Fenster wechselst. Es kann auch einem Bildschirm oder Programm folgen.
- **Qualität nach Wunsch.** Auflösung, bis zu 144 FPS und Bitrate, in H.264, H.265 oder AV1.
- **Fertig zum Teilen.** Ohne Qualitätsverlust schneiden, kopieren und in jeden Chat einfügen. Ist der Clip zu groß, wird er auf 10, 25, 50 oder 100 MB komprimiert.
- **Privat.** Keine Konten, keine Uploads: Clips sind normale MP4-Dateien in deinem Videoordner.

## Tasten

| | |
|---|---|
| **F8** | Die letzten 30 Sekunden speichern |
| **Alt + F8** | Die letzten 2 Minuten speichern |
| **Alt + F9** | Aufnahme starten oder beenden |

Sie funktionieren, während etwas aufgezeichnet wird, und lassen sich unter „Ajustes“ ändern.

## Installieren

1. Entpacke den Download in einen festen Ordner. Beide Programme müssen zusammenbleiben.
2. Öffne `moviola.exe`. Das Fenster kannst du schließen: Eine kleine Engine bleibt im Infobereich.
3. Öffne ein Spiel und drücke nach einer guten Aktion **F8**.
4. Für jeden Start: „Empezar con Windows“ unter „Ajustes“ einschalten.

> [!NOTE]
> Das Programm ist nicht signiert, daher kann Windows warnen: **Weitere Informationen › Trotzdem ausführen**.

Benötigt Windows 11 und eine Grafikkarte mit Videoencoder. Bisher nur mit einer AMD-Karte getestet. Um Clips in H.265 und AV1 in Moviola anzusehen oder zu komprimieren, sind die Windows-Erweiterungen für diese Formate nötig; H.264 funktioniert immer. Die App gibt es vorerst nur auf Spanisch.

## Selbst kompilieren

```
cargo build --release
```

Mehr dazu (auf Englisch) in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Lizenz

[MIT](LICENSE)
