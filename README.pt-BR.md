<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.fr.md">Français</a> ·
  <b>Português (Brasil)</b> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a>
</p>

<p align="center"><sub>Esta é uma tradução; a referência é o <a href="README.md">README</a> em inglês.</sub></p>

<p align="center"><img alt="" src="assets/moviola.png" width="96"></p>

<h1 align="center">Moviola</h1>

<p align="center">
  <b>Salva o que acabou de acontecer no seu jogo e quase não consome recursos.</b><br>
  Escrito em Rust.
</p>

<p align="center">
  <a href="https://github.com/AndresNG97/Moviola/releases/latest/download/Moviola-windows-x64.zip"><b>⬇ Baixar para Windows</b></a> (x64) · <a href="https://github.com/AndresNG97/Moviola/releases">Todas as versões</a>
</p>

<img alt="A biblioteca do Moviola com seis clipes de jogos" src="docs/clips.png" width="100%">

## O que faz

- **Clipes do que já aconteceu.** Aperte uma tecla e os últimos segundos ou minutos viram um vídeo, de 1 segundo a 1 hora.
- **Leve.** Quem trabalha é o codificador de vídeo da placa de vídeo. Sem um jogo aberto, ele não faz nada.
- **Só o jogo.** Começa sozinho com os seus jogos e grava apenas a imagem e o som deles, mesmo que você troque de janela. Também pode seguir uma tela ou um programa.
- **A qualidade que você quiser.** Resolução, até 144 FPS e bitrate, em H.264, H.265 ou AV1.
- **Pronto para compartilhar.** Corte sem perder qualidade, copie e cole em qualquer conversa. Se for grande demais, ele é comprimido para 10, 25, 50 ou 100 MB.
- **Privado.** Sem contas nem envios: os clipes são arquivos MP4 comuns na sua pasta Vídeos.

## Teclas

| | |
|---|---|
| **F8** | Salvar os últimos 30 segundos |
| **Alt + F8** | Salvar os últimos 2 minutos |
| **Alt + F9** | Começar ou parar uma gravação |

Funcionam enquanto algo está sendo capturado e podem ser trocadas em “Ajustes”.

## Instalar

1. Descompacte o download em uma pasta fixa. Os dois programas precisam ficar juntos.
2. Abra `moviola.exe`. Você pode fechar a janela: um pequeno motor fica na bandeja.
3. Abra um jogo e aperte **F8** depois de uma boa jogada.
4. Para tê-lo sempre ao ligar, ative “Empezar con Windows” em “Ajustes”.

> [!NOTE]
> O programa não é assinado e o Windows pode avisar: **Mais informações › Executar assim mesmo**.

Precisa do Windows 11 e de uma placa de vídeo com codificador de vídeo. Por enquanto, só foi testado com uma placa AMD. Para ver ou comprimir clipes em H.265 e AV1 dentro do Moviola, são necessárias as extensões do Windows para esses formatos; H.264 sempre funciona. Por enquanto, o app está só em espanhol.

## Compilar

```
cargo build --release
```

Mais detalhes (em inglês) em [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Licença

[MIT](LICENSE)
