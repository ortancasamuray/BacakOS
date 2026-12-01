# Yazıt

BacakOS'un native kelime işlemcisi: Rust + Slint + BacakOsSDK. DesktopEditors'ün
(C++/Qt/CEF + JS editörleri) yerine sıfırdan yazıldı; web motoru içermez.

## Özellikler (0.1)

- DOCX aç/kaydet (kendi okuyucu/yazıcısı; LibreOffice/Word gerekmez), TXT aç/kaydet
- Paragraf stilleri: Normal, Başlık 1–3, Alıntı, Madde (DOCX'e gerçek madde listesi olarak yazılır)
- Kalın, italik, altı çizili; sola/orta/sağa/iki yana hizalama
- A4 sayfa görünümü, yakınlaştırma, kelime/karakter sayacı, BacakOS koyu/açık tema
- xdg-desktop-portal dosya seçicisi; portal yoksa yol giriş penceresi
- Kaydedilmemiş değişiklik sorusu, güvenli kayıt (geçici dosya + taşıma)

## Dokunmatik kullanım

- Bütün düğmeler en az 44 px (`BacakTema.dokunma`); dar ekranda araç çubuğu parmakla
  yana kaydırılır, sağda kalan düğmeler solmayla belli edilir.
- Geri al / Yinele / Kes / Kopyala / Yapıştır araç çubuğunda: klavyesiz kullanım için.
- Sayfa dar ekranda (dikey tablet) kendiliğinden genişliğe sığar; yüzde düğmesi
  "genişliğe sığdır ↔ %100" arasında geçer.
- Belgede parmakla hızlı kaydırma sayfayı kaydırır, basılı tutup sürükleme seçer.
- Satırın boşluklarına dokunmak da o paragrafa gider (boş satırlara isabet kolay).
- Paragrafa dokununca BacakOS ekran klavyesi açılır (`zwp_text_input_v3`); klavyenin
  Enter/Backspace tuşları paragraf böler/birleştirir. Klavye açılıp pencere küçülünce
  imleç görünür alanda tutulur. Uzun basmada sözcük seçimi ve Kopyala/Yapıştır menüsünü
  compositor sağlar.
- Araç çubuğuna dokunmak paragraftan odağı (ve ekran klavyesini) almaz.

Kısayollar: Ctrl+N/O/S, Ctrl+Shift+S, Ctrl+B/I/U, Ctrl+0–3 (stil),
Ctrl+L/E/R/J (hiza), Ctrl+ +/- (yakınlaştırma). Shift+Enter paragraf içinde satır sonu.

## Sınırlar

- Biçim paragraf düzeyindedir: DOCX'teki karışık biçimli satırlar içe aktarılırken
  paragrafın tamamına indirgenir (bütün satırlar kalınsa paragraf kalındır).
- Tablolar, resimler, üst/alt bilgi, dipnotlar okunmaz; tablo hücrelerinin metni sırayla paragraf olur.
- Seçim tek paragrafla sınırlı; altı çizgi düzenleyicide görünmez (dosyaya yazılır);
  iki yana hizalama düzenleyicide sola yaslı görünür.
- Henüz ODT, PDF dışa aktarma, yazdırma, bul/değiştir yok. Geri al paragraf içindedir;
  paragraf bölme/birleştirme geri alınamaz. İki parmakla yakınlaştırma yok (Slint
  1.19'da kıstırma hareketi yok); yakınlaştırma düğmeleri kullanılır.

## Derleme

```sh
cargo run -- belge.docx
cargo test
cargo deb      # target/debian/yazit_0.1.0-1_amd64.deb
```

Lisans: GPL-3.0-or-later.
