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

## Korumalı düzenleme (0.1.0-4)

- `belge.rs`: `Tur` (Duz/Kilitli/Blok), `Ozgun` (özgün XML, imza, pPr/rPr çocukları,
  yer imleri, önceki görünmez öğeler), `Kaynak` (paket parçaları, gövde başı/sonu).
- `docx.rs`: okuma her gövde öğesini sınıflar; `yaz_korumali` paketi kopyalar, gövdeyi
  iki geçişte kurar (önce birebir yazılacaklar, sonra yeniden üretilenler; bir özgünün
  yer imi/görünmez öğesi bir kez), pPr/rPr şema sırası, eksik stil/numara ekleme.
- `main.rs`: özgünler Rust'ta (`Durum::ozgunler`), Slint'e yalnız `kimlik`; korumalı
  paragrafta bölme = ardına boş paragraf, birleştirme yok, "Düzenlemeye aç".
- Slint notu: popup menü satırının işleyicisinden `close()` sonrası kod çalışmıyordu
  (satır yok ediliyor); işler kök işlevde, kapatma 1 ms Timer ile, kilit açma Rust'ta
  bir sonraki olay döngüsünde.
- Doğrulama: 20 test; `YAZIT_DOCX=… cargo test gercek -- --ignored` ile gerçek belgeler
  (duyuru, Euro-Office sample.docx): değiştirmeden kayıt gövde+parçalar birebir.

## Şerit ve Ekle sekmesi (0.1.0-5)

- `app.slint`: `SekmeDugme`, `KucukDugme`; `sekme` (0 Ana Sayfa, 1 Ekle), iki
  HorizontalLayout `visible` ile (stil-dugme konumu popup'ta kullanıldığı için `if` değil).
  Simge ızgarası ve tarih menüsü PopupWindow; çubuk alttaysa yukarı açılır (`acilir-y`).
- Blok türleri (`BlokTuru`: Genel/SayfaSonu/Cizgi/Resim): Slint `blok`, `resim`,
  `resim-en/boy`; çizilen blokta TextInput 1 px (odak ve Sil/Backspace için).
- Ekleme Rust'ta (`blok_koy`, `metin_ekle`): imleç `imlec-bayt`/`capa-bayt` özelliklerinden.
- DOCX: yeni resim `rIdYzt<zaman>` ilişkisi, `word/media/yazit-<zaman>.ext` (Stored),
  eksik uzantı için `Default` içerik türü; okuma tek `a:blip`li, metinsiz paragrafı
  resim bloğu yapar (`resimleri_bagla` ilişkiden veriyi bulur). Yan yana birden çok resim,
  metinle birlikte resim, VML resim korumalı kalır.
- Portal yoksa resim yolu da yol penceresinden (başlangıç `~/Resimler/`).

## Ekle sekmesinin tamamı (0.1.0-6)

- Yeni modüller: `src/nesne.rs` (şekil/metin kutusu/yazı sanatı = DrawingML `wps:wsp`,
  grafik = `word/charts/*.xml` `c:chartSpace` sabit önbellekli, çalışma kitabı yok;
  form = `w:sdt` onay kutusu/`dropDownList`/`comboBox`), `src/denklem.rs` (doğrusal
  yazım ↔ OMML: kesir, üs, alt simge, kök, parantez; Unicode önizleme), `src/ekle.rs`
  (ekleme, düzenleme penceresi, üst/alt bilgi, sayfa numarası, büyük harf, dosyadan metin).
- `BlokTuru::Nesne`: Slint'e `parcalar` (SVG yolları, nesnenin piksel ölçüsünde) ve
  `yazilar` (konumlu yazı, gölge/kontur) gider; çizim tek bileşen (`Path` + `Text`).
  Yazıt'ın eklediği çizimler `docPr name="Yazit:sekil:…"` ile tanınır; başka
  programın şekli `prstGeom` + metniyle okunabiliyorsa gösterilir, yoksa korumalı.
- Büyük harf: `w:framePr w:dropCap` çerçeve paragrafı sonraki paragrafla birleşir
  (`harf`, `buyuk`); özgün çerçeve `Ozgun::on_ham` ile birebir geri yazılır.
- Üst/alt bilgi: son bölümün varsayılan başvurusu okunur (yalnız düz metin + PAGE
  alanı). Değiştirilirse yeni `header-yazit-<zaman>.xml` yazılır ve `sectPr`
  başvurusu değiştirilir; değiştirilmezse özgün parça olduğu gibi kalır.
  Yazıt sayfalamadığı için ekranda sayfanın en üstünde/altında tek kez görünür.
- Düzenleme penceresi (`dz-*`): nesneye dokununca "Düzenle" düğmesi ya da uzun basış
  menüsü. Alan odağı 60 ms gecikmeyle (ekleme paragrafa da odak istiyor).
- Dosyadan metin: DOCX/TXT; paragraflar biçimiyle, resim/nesne yeni kimlikle
  alınır, tablo ve metinsiz korumalı paragraflar sayılıp atlanır.
- Doğrulama: 28 test (nesne/büyük harf/üst-alt bilgi için yeni ve korumalı belgede
  gidiş-dönüş; korumalı belge ikinci kayıtta birebir). Xephyr'de her öğe eklenip
  düzenlendi, kaydedilip yeniden açıldı. Word'de açılış denenemedi (Word yok).

## Doğrulananlar

- `cargo test` 9/9, `cargo clippy --all-targets` uyarısız
- LibreOffice ile karşılıklı açma (yalnız test amaçlı; çalışma zamanında yok)
- Yerel X11'de 1100 px ve 700 px pencere görüntüleri; gerçek klavye/fare ile yazma,
  Enter ile bölme, Backspace ile birleştirme, Ctrl+S ile kayıt ve dosyanın geri okunması

## Bekleyenler

1. **Deneme tahtası (dokunmatik)**: 2026-12-02 kuruldu; açılış, ekran klavyesi, yazma, Enter/Backspace ve uzun basış bağlam menüsü doğrulandı. Parmakla kaydırma ve araç çubuğu ayrıca denenmeli.
2. 0.1.0-3 dahil commit edildi; korumalı düzenleme (0.1.0-4) ve şerit/Ekle (0.1.0-5) commit bekliyor; gönderilmedi.
3. `build-debs.sh`'a ve ISO paket listesine eklenmedi (kullanıcıya sorulacak).
4. Ad çakışması: `~/Dev/yazit` (Nextcloud eşitleme istemcisi, crate `yazit-api`)
   ileride `yazit` ikilisi/paketi çıkarırsa çakışır — kullanıcı karar verecek.

## Run tabanlı model + kendi metin çizimi (0.1.0-7)

- `belge.rs`: `Paragraf.dilimler: Vec<Dilim{uzunluk, bicim}>`; `Bicim` alanları `None` =
  stilden (başlık kalın, Alıntı italik). `araya`, `aralik_sil`, `bicim_uygula`, `kes`,
  `sona_ekle`; bölme/birleştirme dilimleri taşır.
- `docx.rs`: her `w:r` bir dilim (b, i, u, strike, color, highlight, sz, rFonts, vertAlign);
  özgün rPr saklanır, yazarken yalnız değişen öğeler değiştirilir. "Karışık biçim" artık
  kilit nedeni değil.
- `duzen.rs`: parley ile dizim, swash ile glif çizimi → paragraf başına `slint::Image`;
  imleç/seçim/satır geometrisi Rust'tan.
- `yazim.rs`: belge Rust'ta (`Durum.paragraflar`), Slint modeli görünüm. Tuşlar, fare,
  paragraflar arası seçim, biçimli kopyala/yapıştır, anlık görüntülü geri al/yinele.
  Ekran klavyesi ve IME için gizli tek bir TextInput.
- Xephyr'de ve .105'te denendi (yazma, Türkçe karakter, seçim, K/İ/A, geri al, kaydet).

## Çizim sekmesi (0.1.0-8)

- `src/cizim.rs`: `Cizgi { noktalar (EMU, sütun soluna ve paragraf üstüne göre), renk,
  kalinlik, fosforlu }`, `Paragraf.murekkep`. DOCX'te `wp:anchor` (sütun/paragrafa göre,
  `wrapNone`) + `wps:wsp` `a:custGeom`; `docPr descr="yazit-murekkep"` ile tanınır, kilit
  nedeni sayılmaz. Fosforlu = `a:alpha 45000`.
- İz, üst ucunun paragrafına (o korumalı/bloksa en yakın düz paragrafa) bağlanır. Bölmede
  üst parçada kalır; birleştirmede alttakinin izleri aradaki y farkı kadar kaydırılır.
- Ekranda sayfa üstünde `Path` katmanı (`fit: preserve` — yoksa Slint kalınlığı düşüp
  yolu küçültüyor). ScrollView yerine doğrudan Flickable: kalem kipinde `interactive: false`;
  kendi kaydırma çubukları, tekerlek TouchArea `scroll-event` ile.
- Xephyr'de denendi: kalem/fosforlu/silgi, geri al, metin akışı, yakınlaştırma, kaydet+aç.
  Word'de açılış ve tahtada parmakla çizim denenmedi.

## Sınırlar / sıradaki işler

- Sıradaki: renk/vurgu/punto/yazı tipi/üstü çizili/üst-alt simge düğmeleri, dokunmatik
  seçim tutamaçları, sonra ODT.
- Tablo, resim, üst/alt bilgi, dipnot yok; ODT, PDF dışa aktarma, yazdırma, bul/değiştir yok.
- İki parmakla yakınlaştırma yok (Slint 1.19'da kıstırma hareketi yok).
