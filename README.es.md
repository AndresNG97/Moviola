<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <b>Español</b> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a>
</p>

<p align="center"><sub>Esta es una traducción; la referencia es el <a href="README.md">README</a> en inglés.</sub></p>

<p align="center"><img alt="" src="assets/moviola.png" width="96"></p>

<h1 align="center">Moviola</h1>

<p align="center">
  <b>Guarda lo que acaba de pasar en tu juego y apenas consume.</b><br>
  Escrito en Rust.
</p>

<p align="center">
  <a href="https://github.com/AndresNG97/Moviola/releases/latest/download/Moviola-windows-x64.zip"><b>⬇ Descargar para Windows</b></a> (x64) · <a href="https://github.com/AndresNG97/Moviola/releases">Todas las versiones</a>
</p>

<img alt="La biblioteca de Moviola, con seis clips de juegos" src="docs/clips.png" width="100%">

## Qué hace

- **Clips de lo que ya ha pasado.** Pulsa una tecla y los últimos segundos o minutos se convierten en un vídeo, de 1 segundo a 1 hora.
- **Ligero.** El trabajo lo hace el codificador de vídeo de la gráfica. Sin un juego abierto no hace nada.
- **Solo el juego.** Empieza solo con tus juegos y graba únicamente su imagen y su sonido, aunque cambies de ventana. También puede seguir una pantalla o un programa.
- **La calidad que quieras.** Resolución, hasta 144 FPS y bitrate, en H.264, H.265 o AV1.
- **Listo para compartir.** Recorta sin perder calidad, copia y pégalo en cualquier chat. Si ocupa demasiado, se comprime a 10, 25, 50 o 100 MB.
- **Privado.** Sin cuentas ni subidas: los clips son archivos MP4 normales en tu carpeta de Vídeos.

## Teclas

| | |
|---|---|
| **F8** | Guarda los últimos 30 segundos |
| **Alt + F8** | Guarda los últimos 2 minutos |
| **Alt + F9** | Empieza o para una grabación |

Funcionan mientras se está capturando algo y se cambian en «Ajustes».

## Instalar

1. Descomprime la descarga en una carpeta fija. Los dos programas tienen que estar juntos.
2. Abre `moviola.exe`. Puedes cerrar la ventana: queda un pequeño motor en la bandeja.
3. Abre un juego y pulsa **F8** después de una buena jugada.
4. Para tenerlo siempre al encender, activa «Empezar con Windows» en «Ajustes».

> [!NOTE]
> El programa no está firmado y Windows puede avisar: **Más información › Ejecutar de todas formas**.

Necesita Windows 11 y una gráfica con codificador de vídeo. Por ahora solo se ha probado con una gráfica AMD. Para ver o comprimir clips en H.265 y AV1 dentro de Moviola hacen falta las extensiones de Windows para esos formatos; H.264 funciona siempre. La aplicación está solo en español por ahora.

## Compilar

```
cargo build --release
```

Más detalles (en inglés) en [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Licencia

[MIT](LICENSE)
