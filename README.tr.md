<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <b>Türkçe</b>
</p>

<p align="center"><sub>Bu bir çeviridir; esas alınan metin İngilizce <a href="README.md">README</a> dosyasıdır.</sub></p>

<p align="center"><img alt="" src="assets/moviola.png" width="96"></p>

<h1 align="center">Moviola</h1>

<p align="center">
  <b>Oyununuzda az önce olanı kaydeder ve neredeyse hiç kaynak harcamaz.</b><br>
  Rust ile yazıldı.
</p>

<p align="center">
  <a href="https://github.com/AndresNG97/Moviola/releases/latest/download/Moviola-windows-x64.zip"><b>⬇ Windows için indir</b></a> (x64) · <a href="https://github.com/AndresNG97/Moviola/releases">Tüm sürümler</a>
</p>

<img alt="Altı oyun klibiyle Moviola kitaplığı" src="docs/clips.png" width="100%">

## Neler yapar

- **Olup bitenin klibi.** Bir tuşa basın; son saniyeler veya dakikalar videoya dönüşür, 1 saniyeden 1 saate kadar.
- **Hafif.** İşi ekran kartının video kodlayıcısı yapar. Açık oyun yokken hiçbir şey yapmaz.
- **Yalnızca oyun.** Oyunlarınızla kendiliğinden başlar ve başka pencereye geçseniz bile yalnızca oyunun görüntüsünü ve sesini kaydeder. Bir ekranı veya programı da izleyebilir.
- **İstediğiniz kalite.** Çözünürlük, 144’e kadar FPS ve bit hızı; H.264, H.265 veya AV1.
- **Paylaşmaya hazır.** Kalite kaybı olmadan kırpın, kopyalayın ve herhangi bir sohbete yapıştırın. Çok büyükse 10, 25, 50 veya 100 MB’a sıkıştırılır.
- **Özel.** Hesap yok, yükleme yok: klipler Videolar klasörünüzdeki sıradan MP4 dosyalarıdır.

## Tuşlar

| | |
|---|---|
| **F8** | Son 30 saniyeyi kaydet |
| **Alt + F8** | Son 2 dakikayı kaydet |
| **Alt + F9** | Kaydı başlat veya durdur |

Yakalama sürerken çalışırlar; “Ajustes” bölümünden değiştirebilirsiniz.

## Kurulum

1. İndirilen dosyayı kalıcı bir klasöre çıkarın. İki program bir arada durmalıdır.
2. `moviola.exe` dosyasını açın. Pencereyi kapatabilirsiniz: sistem tepsisinde küçük bir motor kalır.
3. Bir oyun açın ve güzel bir hamleden sonra **F8** tuşuna basın.
4. Her açılışta gelmesi için “Ajustes” bölümünde “Empezar con Windows” seçeneğini açın.

> [!NOTE]
> Program imzalı olmadığı için Windows uyarı gösterebilir: **Ek bilgi › Yine de çalıştır**.

Windows 11 ve video kodlayıcısı olan bir ekran kartı gerekir. Şimdilik yalnızca bir AMD kartla denendi. H.265 ve AV1 klipleri Moviola içinde izlemek veya sıkıştırmak için bu biçimlerin Windows uzantıları gerekir; H.264 her zaman çalışır. Uygulama şimdilik yalnızca İspanyolca.

## Derleme

```
cargo build --release
```

Ayrıntılar (İngilizce): [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Lisans

[MIT](LICENSE)
