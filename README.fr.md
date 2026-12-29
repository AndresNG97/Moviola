<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <b>Français</b> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a>
</p>

<p align="center"><sub>Ceci est une traduction ; la référence est le <a href="README.md">README</a> en anglais.</sub></p>

<p align="center"><img alt="" src="assets/moviola.png" width="96"></p>

<h1 align="center">Moviola</h1>

<p align="center">
  <b>Enregistre ce qui vient de se passer dans votre jeu, sans presque rien consommer.</b><br>
  Écrit en Rust.
</p>

<p align="center">
  <a href="https://github.com/AndresNG97/Moviola/releases/latest/download/Moviola-windows-x64.zip"><b>⬇ Télécharger pour Windows</b></a> (x64) · <a href="https://github.com/AndresNG97/Moviola/releases">Toutes les versions</a>
</p>

<img alt="La bibliothèque de Moviola avec six clips de jeux" src="docs/clips.png" width="100%">

## Ce qu’il fait

- **Des clips de ce qui vient d’arriver.** Une touche, et les dernières secondes ou minutes deviennent une vidéo, de 1 seconde à 1 heure.
- **Léger.** L’encodeur vidéo de la carte graphique fait le travail. Sans jeu ouvert, il ne fait rien.
- **Seulement le jeu.** Il démarre tout seul avec vos jeux et n’enregistre que leur image et leur son, même si vous changez de fenêtre. Il peut aussi suivre un écran ou un programme.
- **La qualité de votre choix.** Résolution, jusqu’à 144 FPS et débit, en H.264, H.265 ou AV1.
- **Prêt à partager.** Coupez sans perte de qualité, copiez et collez dans n’importe quelle discussion. Si c’est trop lourd, le clip est compressé à 10, 25, 50 ou 100 Mo.
- **Privé.** Ni compte ni envoi : les clips sont des fichiers MP4 ordinaires dans votre dossier Vidéos.

## Touches

| | |
|---|---|
| **F8** | Enregistrer les 30 dernières secondes |
| **Alt + F8** | Enregistrer les 2 dernières minutes |
| **Alt + F9** | Démarrer ou arrêter un enregistrement |

Elles fonctionnent pendant une capture et se changent dans « Ajustes ».

## Installer

1. Décompressez le téléchargement dans un dossier permanent. Les deux programmes doivent rester ensemble.
2. Ouvrez `moviola.exe`. Vous pouvez fermer la fenêtre : un petit moteur reste dans la zone de notification.
3. Ouvrez un jeu et appuyez sur **F8** après une belle action.
4. Pour l’avoir à chaque démarrage, activez « Empezar con Windows » dans « Ajustes ».

> [!NOTE]
> Le programme n’est pas signé et Windows peut afficher un avertissement : **Informations complémentaires › Exécuter quand même**.

Nécessite Windows 11 et une carte graphique avec encodeur vidéo. Testé seulement avec une carte AMD pour l’instant. Pour lire ou compresser des clips H.265 et AV1 dans Moviola, il faut les extensions Windows de ces formats ; H.264 fonctionne toujours. L’application n’existe qu’en espagnol pour l’instant.

## Compiler

```
cargo build --release
```

Plus de détails (en anglais) dans [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Licence

[MIT](LICENSE)
