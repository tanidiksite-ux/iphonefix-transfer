# IphoneFix Transfer

**Send photos and videos from your iPhone to your Windows PC over Wi-Fi. Scan a QR code, pick your files, done.**
No cable, no iTunes, no app on the phone, no account, no cloud.

> **Built with Claude Fable 5.2.** The code of this program was written with Anthropic's Claude Fable 5.2 model.

[**⬇ Download IphoneFixTransfer.exe**](../../releases/latest/download/IphoneFixTransfer.exe) · [All releases](../../releases) · [Türkçe](#türkçe)

## How it works

1. Run `IphoneFixTransfer.exe` on your PC. It installs itself and shows a QR code.
2. Scan the QR code with the iPhone camera and tap the link.
3. Choose photos and videos. They are saved to `Desktop\iPhone\YYYY-MM-DD` on the PC.

Once the phone connects, the QR code disappears and the window shows the transfer: a progress bar for
every file, the list of received files and a button to open the folder.

## Features

- **Nothing to install on the phone.** The page opens in Safari. Android browsers work too.
- **Stays on your network.** Files go directly from the phone to the PC. Nothing is uploaded to a server.
- **Large videos.** Files are written to disk as they arrive, not held in memory.
- **No duplicates.** A file sent twice is skipped the second time.
- **Notes, both ways.** Paste a link or text on the phone and it shows on the PC. Paste on the PC and it shows on the phone, as long as the phone page stays open. Notes are kept only while the program is open.
- **Files both ways.** Send any file, photo or video from the phone to the PC, or pick files on the PC and download them on the phone.
- **30 languages**, chosen automatically from the Windows language (the phone page follows the phone's
  language): العربية, বাংলা, Čeština, Deutsch, Ελληνικά, English, Español, فارسی, Français, עברית, हिन्दी,
  Magyar, Bahasa Indonesia, Italiano, 日本語, 한국어, Bahasa Melayu, Nederlands, Polski, Português, Română,
  Русский, Svenska, ไทย, Türkçe, Українська, اردو, Tiếng Việt, 简体中文, 繁體中文.
- **Light and dark theme.**
- **Automatic updates.** New releases are downloaded in the background, checked against an Ed25519
  signature and installed on their own.
- **One small file** (about 1 MB), no installer, no dependencies.

## Requirements

- Windows 10 or 11, with Microsoft Edge, Google Chrome or Brave (the window is shown with one of them).
- The iPhone and the PC on the same Wi-Fi network.
- On first start Windows Firewall may ask for permission: choose **Allow**. If your Wi-Fi is set as a
  public network, tick that box too.
- Guest, hotel and some office networks stop devices from seeing each other; the program cannot work there.

The program is not code-signed yet, so Windows SmartScreen may show "Windows protected your PC" on the
first start: choose **More info → Run anyway**.

## Good to know

- Safari may convert HEIC photos to JPEG and compress videos when you pick them from the photo library.
- Notes are not written to disk. Closing the program, or Clear, removes them.
- The address contains a random access key, so other people on the same network cannot send files to
  your PC without it.
- **Uninstall:** Windows Settings → Apps → Installed apps → IphoneFix Transfer → Uninstall. Your
  transferred photos are not touched.
- **Portable use:** start with `--tasinabilir` to run from the current folder without installing or updating.

## Build

```sh
rustup toolchain install stable-x86_64-pc-windows-gnu
cargo +stable-x86_64-pc-windows-gnu build --release
```

A new release is published by raising `version` in `Cargo.toml` and pushing to `main`: the GitHub Actions
workflow builds, signs and publishes it, and installed copies update themselves.

**About the translations.** Turkish and English were written by hand; the other languages were produced
with AI and have not been reviewed by native speakers. Corrections are welcome: edit `diller/<code>.json`
or [open an issue](../../issues).

## Licence

[GNU GPL v3.0 or later](LICENSE). © 2026 Saffet Çelik / HukukFix Yazılım ve Teknoloji A.Ş.

Made by the team behind [**HukukFix**](https://hukukfix.com) — an AI legal assistant with cited sources
for lawyers and law firms in Türkiye.

---

## Türkçe

**iPhone'unuzdaki fotoğraf ve videoları Wi-Fi üzerinden Windows bilgisayarınıza gönderin. QR kodu okutun,
dosyaları seçin, bitti.** Kablo, iTunes, telefona uygulama, hesap ya da bulut gerekmez.

> **Claude Fable 5.2 ile geliştirildi.** Bu programın kodu Anthropic'in Claude Fable 5.2 modeliyle yazıldı.

[**⬇ IphoneFixTransfer.exe dosyasını indir**](../../releases/latest/download/IphoneFixTransfer.exe)

### Nasıl çalışır

1. Bilgisayarda `IphoneFixTransfer.exe` dosyasını çalıştırın. Program kendini kurar, masaüstüne kısayol
   koyar ve bir QR kod gösterir.
2. QR kodu iPhone kamerasıyla okutup çıkan bağlantıya dokunun.
3. Fotoğraf ve videoları seçin. Bilgisayarda `Masaüstü\iPhone\YYYY-AA-GG` klasörüne kaydedilir.

Telefon bağlanınca QR kod ekrandan gider; pencere aktarımı gösterir: her dosya için ilerleme çubuğu,
gelen dosyaların listesi ve klasörü açma düğmesi.

### Özellikler

- **Telefona kurulum yok.** Sayfa Safari'de açılır. Android tarayıcıları da çalışır.
- **Ağınızdan çıkmaz.** Dosyalar telefondan doğrudan bilgisayara gider; hiçbir sunucuya yüklenmez.
- **Büyük videolar.** Dosyalar geldikçe diske yazılır, bellekte tutulmaz.
- **Tekrar yok.** İki kez gönderilen dosya ikinci seferde atlanır.
- **İki yönlü not.** Telefona yapıştırdığınız link veya yazı bilgisayarda görünür; bilgisayardan yazılan da telefonda görünür (telefon sayfası açıkken). Notlar yalnızca program açıkken durur.
- **İki yönlü dosya.** Telefondan dosya, fotoğraf veya video bilgisayara gider. Bilgisayardan seçilen dosyalar da telefonda indirilebilir.
- **30 dil**, Windows diline göre otomatik (telefon sayfası telefonun dilini izler).
- **Açık ve koyu tema.**
- **Otomatik güncelleme.** Yeni sürümler arka planda iner, Ed25519 imzasıyla doğrulanır ve kendiliğinden kurulur.
- **Tek küçük dosya** (yaklaşık 1 MB); kurulum programı ve bağımlılık yok.

### Gerekenler

- Windows 10 veya 11; Microsoft Edge, Google Chrome ya da Brave (pencere bunlardan biriyle gösterilir).
- iPhone ve bilgisayar aynı Wi-Fi ağında olmalı.
- İlk açılışta Windows Güvenlik Duvarı izin sorarsa **İzin ver**'i seçin. Wi-Fi ağınız ortak ağ olarak
  tanımlıysa o kutuyu da işaretleyin.
- Misafir, otel ve bazı iş yeri ağları cihazların birbirini görmesini engeller; program oralarda çalışmaz.

Program henüz kod imzalı olmadığı için Windows SmartScreen ilk açılışta "Windows kişisel bilgisayarınızı
korudu" diyebilir: **Ek bilgi → Yine de çalıştır**.

### Bilmeniz gerekenler

- Safari, fotoğraf arşivinden seçilen HEIC fotoğrafları JPEG'e çevirebilir ve videoları sıkıştırabilir.
- Notlar diske yazılmaz. Program kapanınca ya da Temizle deyince silinir.
- Adreste rastgele bir erişim anahtarı vardır; aynı ağdaki başkaları bu anahtar olmadan dosya gönderemez.
- **Kaldırma:** Windows Ayarları → Uygulamalar → Yüklü uygulamalar → IphoneFix Transfer → Kaldır.
  Aktardığınız fotoğraflara dokunulmaz.

### Lisans

[GNU GPL v3.0 veya sonrası](LICENSE). © 2026 Saffet Çelik / HukukFix Yazılım ve Teknoloji A.Ş.

[**HukukFix**](https://hukukfix.com) ekibi tarafından geliştirildi: avukatlar ve hukuk büroları için
kaynaklı yapay zekâ hukuk asistanı.
