# Yazıt — geliştirme durumu

Son güncelleme: 2026-12-02

## Nereden geldi

DesktopEditors (~4,2 milyon satır C++/Qt/CEF + JS editörleri) Rust'a çevrilmek
istendi. Kapsam olarak **sıfırdan native editör** seçildi: web motoru yok,
LibreOffice'e de bağımlılık yok (LibreOffice 2026-12-01'de ISO'dan çıkarıldı).
DOCX okuma/yazma kendi kodumuz (`src/docx.rs`).

## Yapılanlar (0.1.0-1)

- `src/belge.rs` — paragraf modeli (stil, hiza, kalın/italik/altı çizili), bölme/birleştirme
- `src/docx.rs` — DOCX okuyucu (styles.xml ile yerelleştirilmiş stil kimlikleri, tablo
  hücreleri, köprüler, silinmiş metin atlanır) ve yazıcı (styles + madde numbering)
- `src/dosya.rs` — biçime göre aç/kaydet, geçici dosya + taşıma ile güvenli kayıt
- `src/portal.rs` — xdg-desktop-portal dosya seçicisi; yoksa uygulama içi yol penceresi
- `src/main.rs` — Slint bağları, kaydedilmemiş değişiklik sorusu, kapatma isteği
- `ui/app.slint` — araç çubuğu, A4 sayfa, paragraf başına TextInput, iletişim pencereleri
- Dokunmatik: 44 px düğmeler, kaydırılabilir araç çubuğu, düzenleme düğmeleri,
  dar ekranda sayfa genişliğe sığar, dış FocusScope `focus-on-click: false`
  (ekran klavyesi kapanmasın), açılışta kaydırma düzeltmesi

## Bağlam menüsü (0.1.0-2)

- Sağ tık (satırın TouchArea'sı; TextInput sağ tuşu işlemez) ve uzun basış aynı
  Office tarzı menüyü açar: üstte biçim şeridi (K, İ, A, sola/orta/sağa), altta
  Kes, Kopyala (seçim yoksa soluk), Yapıştır, Tümünü seç, Stiller ▸ (alt liste),
  Madde işareti, Geri al, Yinele.
- Uzun basış `src/uzun_bas.rs`: Slint masaüstünde uzun basış tanımadığından winit
  `Touch` olayları (`unstable-winit-030`); 500 ms / 12 px; süre dolunca kelime
  seçilir, parmak kalkınca menü açılır, aradaki kıpırtı Slint'e iletilmez.
- Compositor kendi uzun basış menüsünü göstermesin diye `owns_long_press`'e
  `yazit` eklendi (bacak-compositor 0.1.0-51).

## Araç çubuğu (0.1.0-3)

- Düğmelerde simge + ad (`ui/simge/*.svg`, 24 px çizgi, `colorize`; kes/kopyala/
  yapıştır/tamam Altay'dan). Bağlam menüsü satırları ve şeridi de aynı simgeleri kullanır.
- Çubuk altta ya da üstte (`src/ayarlar.rs`, `~/.config/yazit/ayarlar`); BacakOS'ta
  varsayılan alt. Alttayken stil menüsü yukarı açılır.
- Not: ekran klavyesi yalnız büyütülmüş pencereleri küçültür (compositor strut);
  yüzen pencerede alt çubuğun bir kısmı klavyenin altında kalabilir.

## Doğrulananlar

- `cargo test` 9/9, `cargo clippy --all-targets` uyarısız
- LibreOffice ile karşılıklı açma (yalnız test amaçlı; çalışma zamanında yok)
- Yerel X11'de 1100 px ve 700 px pencere görüntüleri; gerçek klavye/fare ile yazma,
  Enter ile bölme, Backspace ile birleştirme, Ctrl+S ile kayıt ve dosyanın geri okunması

## Bekleyenler

1. **Deneme tahtası (dokunmatik)**: 2026-12-02 kuruldu; açılış, ekran klavyesi, yazma, Enter/Backspace ve uzun basış bağlam menüsü doğrulandı. Parmakla kaydırma ve araç çubuğu ayrıca denenmeli.
2. 0.1.0-3 dahil commit edildi; gönderilmedi.
3. `build-debs.sh`'a ve ISO paket listesine eklenmedi (kullanıcıya sorulacak).
4. Ad çakışması: `~/Dev/yazit` (Nextcloud eşitleme istemcisi, crate `yazit-api`)
   ileride `yazit` ikilisi/paketi çıkarırsa çakışır — kullanıcı karar verecek.

## Sınırlar / sıradaki işler

- Biçim paragraf düzeyinde; karışık biçimli satırlar içe aktarılırken indirgenir.
  Kelime düzeyi biçim ve paragraflar arası seçim için metni kendimiz çizmeliyiz.
- Tablo, resim, üst/alt bilgi, dipnot yok; ODT, PDF dışa aktarma, yazdırma, bul/değiştir yok.
- Geri al paragraf içinde; bölme/birleştirme geri alınamaz.
- Altı çizili ve iki yana hizalama düzenleyicide görünmez (dosyaya yazılır).
- İki parmakla yakınlaştırma yok (Slint 1.19'da kıstırma hareketi yok).
