# Yazıt — geliştirme durumu

Son güncelleme: 2026-12-06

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
- `src/dosya_penceresi.rs` — kendi dosya penceresi (bkz. aşağıda "Dosya penceresi")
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

## Tasarım sekmesi (0.1.0-9, -10)

Euro-Office'teki Tasarım sekmesi örnek alındı.
- `src/tasarim.rs` + `belge::Sayfa { en, boy, ust, alt, sol, sag (twip), satir_no, renk }`:
  kenar boşlukları (Normal/Dar/Orta/Geniş), dikey/yatay, boyut (A4, A5, A3, B5, Letter,
  Legal), sürekli satır numaraları, sayfa rengi (8 açık renk), filigran (5 hazır yazı +
  kendi yazınız, çapraz/yatay). Hepsi geri alınabilir.
- DOCX: son `w:sectPr` içinde `pgSz`/`pgMar`/`lnNumType` (değişmezse bölüm birebir kalır;
  değişince öğeler şema sırasıyla, üst/alt bilgi başvuruları korunur). Sayfa rengi
  `w:background` + settings.xml `w:displayBackgroundShape`. Filigran üst bilgide VML
  `PowerPlusWaterMarkObject` (`v:textpath`), çapraz = `rotation:315`.
- Ekranda: sayfa ölçüleri ve kenarlar Rust'tan; yazı alanı değişince paragraflar yeniden
  dizilir. Satır numaraları paragraf başına parley satır geometrisinden (bloklar sayılmaz).
  Filigran, yazılım çizicisi yazı döndüremediği için glif dış hatlarından (swash
  `scale_outline`) SVG yolu olarak çizilir.
- 0.1.0-10: Sol/sağ girinti (0,25 cm adım), öncesinde/sonrasında boşluk (6 pt adım) seçimdeki
  paragraflara; `Paragraf.aralik` (twip, `None` = stilden), DOCX'te `w:ind left/right` ve
  `w:spacing before/after` — öbür özellikler (asılı girinti, satır aralığı) korunur,
  `beforeAutospacing` değer ezmesin diye kaldırılır. Değer yoksa şeritte ekrandaki öntanım.
- Sütunlar (Bir/İki/Üç/Sol/Sağ): `Sayfa.sutun`, DOCX'te `w:cols` (eşit değilse `w:col` enleri;
  kâğıt/kenar değişince oranlar korunur; değişmediyse özgün öğe, örn. `w:sep`, kalır).
  Ekranda sayfalama olmadığından yazı ilk sütun eninde akar, öbür sütunların yeri kılavuz
  kutularla gösterilir (kullanıcı bu yolu seçti); Word'de metin sütunlara akar.
- Alınmayanlar: Tireleme (Türkçe tireleme sözlüğü yok), Renk şemaları (başlık renkleri temaya
  bağlı değil).
- Xephyr'de denendi: tüm menüler, geri al, kaydet+aç (Letter belgede). Word'de açılış
  denenmedi.

## Bul ve değiştir (0.1.0-11)

- `src/bul.rs`: Ana Sayfa'da "Bul ve değiştir" ya da Ctrl+F/Ctrl+H; belgenin üstünde sağda
  kart (Bul, sayaç "3 / 12", önceki/sonraki, Aa = büyük/küçük harf duyarlı, Söz = tam sözcük,
  kapat; Değiştir, Tümünü değiştir). Esc kapatır, odak yazıya döner.
- Büyük/küçük harf ayırmadan aramada Türkçe I/ı, İ/i doğru eşleşir. Eşleşmeler sarı
  (`ParagrafVeri.bulunanlar`), geçerli eşleşme seçilir ve görünür alana kaydırılır. Yazarken
  arama imlecin yerinden sürer; belge değişince (yazma, geri al) eşleşmeler yenilenir.
- Değiştir: seçim bir eşleşmeyse değiştirip sonrakine geçer; yeni metin eşleşmenin ilk
  harfinin biçimini alır. Tümünü değiştir tek geri alma adımıdır.
- Yalnız Yazıt'ın düzenleyebildiği paragraflarda arar (tablo, korumalı paragraf, üst/alt bilgi
  aranmaz); paragraflar arası eşleşme yok.

## Kaynakça sekmesi (0.1.0-12)

- `src/kaynakca.rs`: Euro-Office'teki Kaynakça sekmesi. Ortak pencere (`kd-*`: başlık, metin
  alanları, seçenek çipleri, seçilebilir liste, ek düğmeler).
- Model (`belge.rs`): köprü `Bicim.kopru` (adres ya da yer imi); dipnot/son not, SEQ ve REF
  `Bicim.alan` atomu: metnini Yazıt hesaplar (`alanlari_guncelle`: dipnot 1, 2…; son not i,
  ii…; etiket başına SEQ; REF yer iminin metni, resim yazısında "Şekil 2"), bütün olarak
  silinir, ardından yazılan metne geçmez. Paragraf içindeki yer imleri `Paragraf.yer_imleri`;
  paragraflar arası olanlar ham kalır, `_GoBack` atılır.
- İçindekiler / Figürler tablosu: `w:sdt` (docPartGallery) içinde TOC alanı, girdiler
  `_TocYztN` yer imlerine köprü; sayfa numaralarını Word açılışta günceller (`w:dirty`).
  Yazıt'ta blok olarak görünür, Kaynakça'dan yenilenir/kaldırılır.
- Notlar sayfanın sonunda listelenir, dokununca düzenlenir; Notlar menüsünde son not, notlara
  git, tüm notları sil. Bağlam menüsünde imleç köprüdeyken "Bağlantıyı aç" (xdg-open; yalnız
  http/https/mailto/ftp) ve "Köprüyü düzenle".
- DOCX: köprü ilişkileri (TargetMode External), `footnotes.xml`/`endnotes.xml` yeniden yazılır
  (ayırıcılar ve başvurulan özgün notlar kalır, sahipsizler atılır, yoksa parça + ilişki +
  içerik türü eklenir); SEQ/REF `w:fldSimple`; karmaşık alanlardan yalnız SEQ/REF tanınır,
  öbürleri paragrafı kilitler.

## Biçim düğmeleri (0.1.0-13)

- `src/bicim.rs`: Ana Sayfa'da K/İ/A'nın yanında üstü çizili, üst simge (Ctrl+.), alt simge
  (Ctrl+,); yazı tipi menüsü (her ad kendi yazı tipinde; Noto Sans/Serif, Calibri→Carlito,
  Cambria→Caladea, Arial, Times New Roman, Courier New, DejaVu, Liberation Sans Narrow),
  punto menüsü (8–72), Büyüt/Küçült (Ctrl+] / Ctrl+[), yazı rengi (12 renk + otomatik),
  vurgu rengi (Word'ün 8 vurgu rengi), büyük/küçük harf (cümle düzeni, küçük, BÜYÜK, Her
  Sözcük; Türkçe I/ı İ/i, biçimli parçalar korunur), biçimi temizle (Ctrl+Boşluk; köprü ve
  alanlar kalır).
- K/İ/A gibi: seçime, seçim yoksa imlecin içindeki kelimeye, kelime dışında sonra yazılacak
  metne. Göstergeler imleçteki biçimi gösterir (stilden gelen punto Yazıt'ın DOCX stilleri:
  11/18/15/13 pt; stilden gelen yazı tipi "Varsayılan").
- Şerit fare tekerleğiyle yatay kayar (Ana Sayfa artık pencereden geniş).

## Koruma sekmesi (0.1.0-14)

- `src/ofis_sifre.rs`: Word uyumlu parolayla şifreleme (MS-OFFCRYPTO Agile: AES-256-CBC,
  SHA-512, 100 000 tur, HMAC bütünlük). Kap OLE bileşik dosyası (`cfb`): `EncryptionInfo`,
  `EncryptedPackage`, `\x06DataSpaces`. msoffcrypto-tool ve LibreOffice ile iki yönde
  denendi. Açarken parola sorulur; parola oturumda tutulur, sonraki kayıtlar da şifreli.
  Yalnız Agile açılır (Office 2007'nin Standard şifrelemesi açılmaz).
- Aynı dosyada `w:documentProtection` (Belgeyi koru): Word'ün karması (eski 16 bitlik anahtar
  → onaltılık → SHA-512, 100 000 tur; ECMA-376 örneği "Example" → 0x64CEED7E testte).
  Salt okunur / yalnız açıklama / yalnız form; Yazıt hepsini salt okunur uygular:
  `degisik_yap` korumalı belgede değişikliği son anlığa geri çevirir. LibreOffice korumayı
  tanıyor (salt okunur açıyor).
- `src/kuantum.rs`: kişiye özel şifreleme. Her alıcıya ML-KEM-768 (FIPS 203) + X25519 karma
  kapsülleme, KEK = HKDF-SHA512, dosya anahtarı AES-256-GCM ile sarılır; belge AES-256-GCM,
  başlık (alıcı listesi) ek doğrulanmış veri. Dosya `YAZITPQ1` ile başlar, uzantı .docx
  kalır; Word açamaz. Başlıkta alıcıların açık anahtarları da var: açan kişi yeniden
  kaydedince aynı alıcılara şifrelenir. Kendi anahtarı her zaman alıcı.
- Anahtarlar `~/.local/share/yazit/anahtar` (tohumlar, 0600) ve `kisiler/*.yazit-anahtar`.
  Parmak izi: açık anahtarların SHA-256'sının ilk 10 baytı.
- Sayısal imza: ML-DSA-65 (FIPS 204), paket parçalarının (ada göre sıralı, ad + SHA-512)
  özeti, imzalayanın adı ve tarih. İmza `yazit/imza.txt` parçasında (içerik türü
  text/plain); ZIP açıklaması büyüyünce (~500 bayt) LibreOffice belgeyi açmıyor. Açarken
  doğrulanır; Yazıt'ın kaynak paketinden eski imza ayıklanır. Şifreleme imzadan sonra.

## Hesap Tablosu, XLSX uyumluluğu (0.1.0-26)

Örnek: `Bilisimle-Kisisel-Gelir-Gider-Borc-Takip-Programi-v2026-1.xlsx` (47 sayfa, şekiller,
simgeler, grafik, koşullu biçim, açılır listeler); ölçüt Euro-Office görünüşü.

- Okuma: sütun eni Excel gibi (`w*7` piksel, `baseColWidth`), desenli (18 desen) ve degrade
  (doğrusal/yol) dolgular, `dxf` farkları, girinti, sığdır, metin açısı (okunur, çizilmez),
  satır/sütun biçemi, sekme rengi, gizli sayfa, kılavuz çizgisi kapalı, sol üst hücre,
  etkin bölmenin seçimi, köprüler, çizimler (`xl/drawings`: şekil, resim, grafik; DrawingML
  `sunum::pptx::XlsxPaket` ile, çizim `sunum::ciz` ile). Grafik çerçevesinin boyu 0'sa
  çapa kutusuna ölçeklenir.
- `kosul.rs`: koşullu biçim (değer, formül, metin, boş/hata, ortalama, ilk n, yinelenen,
  renk ölçeği). `katman.rs`: desen/degrade/çizim resimleri, önbellekli.
- Doğrulama listeleri: seçili hücrede açılır düğme + liste. Şekil/hücre köprüsü
  (`#Sayfa!A1` → sayfaya git, URL → `xdg-open`).
- Dondurulmuş bölmeler: `IzgaraKatmani` bileşeni ana alan + üst/sol/köşe bölmesinde;
  başlıklar `sabit`, dokunuş ve görünür yapma bölmeyi hesaba katar.
- Kaydetme özgün paketi korur (`yaz_korumali`): yalnız hücreler, `cols`, birleşikler,
  görünüm, `styles.xml`'e eklenen yeni biçemler (değişmemiş biçem kendi `xf`'iyle; kilit
  korunur), paylaşılan metinler (zengin metin özgün XML'iyle), sayfa listesi ve tanımlı
  adların sayfa sırası yeniden yazılır; `calcChain` silinir, `fullCalcOnLoad`. Çizim,
  grafik, koşullu biçim, doğrulama, koruma… olduğu gibi kalır. Yeni dosyada eski yazıcı.
- Doğrulandı: değiştirmeden kaydetmede `styles.xml` bayt bayt aynı, hücre biçem eşlemesi
  birebir, 24 321 formül yeniden okununca aynı sonuç (`formul_karsilastir`); düzenleyip
  kaydetme (biçem, yeni/silinen/adı değişen sayfa, `duzenleyip_kaydet`) Euro-Office'te açıldı.
- Birleşik grafik: `Seri.tur` (grafikten farklıysa); sütun seriler önce, çizgiler üstte.
  Seri rengi degradeden (orta renk) ya da temanın accentN'inden.
- Metin açısı: 1–180 açılar `katman::egik_yazi` (yazı resmi döndürülür, önbellekli),
  255 harfler alt alta. Veri çubuğu: `Kosullar::cubuk`, en kısa %10 en uzun %90, eksi
  değerde sıfır ekseni ve kırmızı; renkten açığa degrade.
- Şekil degradesi: `Nesne.degrade` (`sunum::model::Degrade`), doğrusal/merkezden; şeklin
  kendi `gradFill`'i ya da temanın `fillRef` dolgu stili (`phClr` = stil rengi). Sunum
  bölümünde de çizilir; kaydederken `dolgu` (ortalama/stil rengi) yazılır.
- Sekme çubuğu etkin sekmeye kayar (yerleşimden sonra, zamanlayıcıyla).
- Eksikler: otomatik süzgeç (`autoFilter`) düğmeleri ve süzme yok; ikincil değer ekseni
  yok (birleşik grafik tek eksende).

## Yapay Zekâ (0.1.0-25)

- `src/zeka/`: `saglayici.rs` (Ollama `/api/chat` NDJSON + `think:false`; OpenAI uyumlu SSE;
  yzsunucu `/v1/chat/completions` akışsız; Claude `/v1/messages` SSE, `anthropic-version
  2026-10-21`, Opus 5.5/Sonnet 5.5/Fable 5 için sunucu tarafı yedek model `fallbacks:"default"`;
  ureq 3 + rustls + platform doğrulayıcı; `<think>` süzgeci), `ses.rs` (pw-record/parecord/
  arecord ile 16 kHz s16le, düzey, 10 dk sınır, sessizlik kırpma), `dikte.rs` (whisper-rs
  0.16, model indirme + SHA-256, bağlam önbelleği, Türkçe, uydurma kalıp temizliği),
  `istem.rs` (Türkçe istemler, formül/sunu JSON ayıklama), `mod.rs` (arayüz, iş kimliği +
  iptal, sonuç/giriş/sohbet/onay/ayar pencereleri).
- `ui/zeka.slint`: `Zeka` global, `ZekaAraclari` (bölüme göre şerit), `ZekaKatmani`
  (dikte hapı, Sor paneli, giriş/sonuç/onay/ayar pencereleri). Üç şeride "Yapay Zekâ" sekmesi.
- Bölüm bağları: `yazim::zeka_*` (kaynak, değiştir, altına ekle, imlece yaz),
  `tablo::zeka_*` (bağlam TSV, formül doğrula, hücreye koy, dikte), `sunum::zeka_*`
  (bağlam, dikte, not, taslaktan sunu kur/aç).
- Derleme: `.cargo/config.toml` `GGML_NATIVE=OFF` (taşınabilir; AVX2/FMA/F16C tabanı,
  çalışırken denetlenir). whisper.cpp için cmake + libclang gerekir.
- whisper-rs 0.16'nın `set_abort_callback_safe`'i kapanışı yanlış türle okuyor (kodlama
  rastgele "durduruldu" dönüyordu): kendi trampolinimiz. Başlangıç istemi küçük modelde
  konuşmanın başını yutturduğu için verilmiyor.
- Doğrulama: birim testleri (süzgeç, yerel adres, formül/sunu ayıklama, sessizlik, çıktı
  temizliği, formül doğrulama); elle testler (`--ignored`): Ollama (düzelt/formül/sunu),
  whisper (Dengeli: 26 sn Türkçe ses 2,9 sn), yzsunucu. Xephyr'de: Düzelt → Değiştir, Sor,
  dikte (sanal ses kaynağıyla), formül → hücre, konudan sunu, not yaz, bulut onayı.

## Sunum, 3. adım (0.1.0-24)

- Model: `Nesne.animler: Vec<Anim>` (sınıf Giriş/Vurgu/Çıkış, `Efekt`, slayt geneli `sira`,
  `Tetik` Tik/Birlikte/Sonra, gecikme, süre ms); `Slayt::adimlar()` tıklama adımlarına böler ve
  her öğenin başlangıcını hesaplar (Birlikte: öncekinin tabanı, Sonra: adımda o ana dek en geç
  biten; ilk öğe tıklamasızsa adım `oto`), `Slayt::gorunurluk(n)` n adım sonrası görünürlük.
  `Slayt.otomatik` (ms). `Hucre.birlesik`/`ortulu`; `Tablo::birlestir/coz/koken/kapsam/komsu`,
  satır/sütun ekle-sil birleşimleri kaydırır/büyütür/küçültür (kök silinirse alta geçer).
- PPTX: animasyon `p:timing` tıklama par'ı → öğe başına alt par (taban gecikme) → efekt cTn
  (presetClass entr/emph/exit, presetID 1/10/2/53, 26/8/32/35; nodeType click/with/afterEffect);
  oto adım `onBegin`. Okurken süre davranışların gecikme + dur × autoRev × repeatCount en uzunu.
  `p:transition advTm`; hücrede `gridSpan`/`rowSpan`, örtülü `hMerge`/`vMerge`.
- ODP: `anim:par` adım → alt par (`smil:begin` taban) → efekt (`presentation:node-type`,
  `preset-class` entrance/emphasis/exit, ooo-*-*); sayfa stilinde `transition-type="automatic"`
  + `presentation:duration` (PT…S); hücrede `number-rows/columns-spanned`, `covered-table-cell`.
- Sunum kipi: adım oynarken her nesne ayrı katman: tek nesne çizimi alfa kutusuna kırpılır,
  yazılım çizici dönüşüm desteklemediğinden ölçek x/y/en/boy ile, döndürme Rust'ta
  (`Tuval::donmus`, 2°'lik kovalarda önbellek). Katmanın hali o ana dek başlamış son
  animasyondan (`anim_hali`: saydamlık, kayma, ölçek, açı). Otomatik ilerleme `Sunus.bekle`,
  aynı 15 ms zamanlayıcıda.
- Doğrulama: model testleri (adım zamanları, görünürlük, birleştirme + satır/sütun ekle-sil);
  PPTX/ODP gidiş-dönüşü üç sınıf, üç tetik, gecikme/süre, otomatik süre ve birleşik hücrelerle;
  Xephyr'de vurgu/çıkış ekleme, rozetler, otomatik ilerlemeyle sunum (Dön döndürmesi görüldü),
  hücre birleştirme, PPTX ve uygulamadan ODP kaydedip yeniden açma denendi.

## Sunum, 2. adım (0.1.0-23)

- Model: `Slayt.notlar`, `Slayt.gecis` (5 tür + ms), `Nesne.giris` (4 tür + sıra; aynı sıra =
  aynı tık), `Tur::Grafik(Rc<Grafik>)` (tür, başlık, kategoriler, seriler, dilim renkleri,
  gösterge, yazı rengi), `Tablo.kenar` ve satır/sütun ekle-sil, `Tablo::yeni` (tema renkleriyle).
- PPTX: grafik `ppt/charts/chartN.xml` (değer önbellekleri + gömülü XLSX, `tablo::xlsx::yaz`),
  notlar `notesSlideN` + tek `notesMaster` (+ theme2), geçiş `mc:AlternateContent` içinde
  `p14:dur`, animasyon `p:timing` mainSeq (presetID 1/10/2/53) + `bldP`. Okurken Medium Style 2
  tablo stilleri, lnL/lnR/lnT/lnB kenarları, `cNvPr` kimlikleri (gruplarda grup kimliği).
- ODP: grafik `Object N/content.xml` (local-table), notlar `presentation:notes`, geçiş
  `smil:type/subtype` + `presentation:transition-speed`/`smil:dur`, animasyon `anim:par`
  (`presentation:preset-id` ooo-entrance-*), hedef `draw:id`/`xml:id`; kenarlık `fo:border` pt.
- Çizim: `Secenek.saklanan` (henüz gelmemiş nesneler), `Secenek.yalniz` (tek nesne saydam
  zeminde: animasyon katmanı), `Secenek.hucre` (düzenlenen hücrenin yazısı gizli), grafik çizimi
  (eksen adımı 1/2/5, ondalık virgül, pasta yüzdeleri).
- Arayüz: Geçişler/Animasyonlar sekmeleri, bağlama göre Tablo/Grafik sekmesi, tablo ızgara
  seçici, grafik türü kartları, grafik veri penceresi (taslak `Hal.veri`, Tamam'da tek geri alma
  adımı), not alanı (ilk tuşta bir geri alma kaydı), sunumda adım sayacı (`Sunus.adim`),
  `slint::Timer` ile 15 ms kareler; geçişte eski/yeni resim kırpma-kaydırma-saydamlık, animasyonda
  ayrı katman resmi (saydamlık, alttan kayma, merkezden büyüme).
- Doğrulama: PPTX/ODP gidiş-dönüş testleri notları, geçişi, animasyon sırasını, grafikleri ve
  tablo kenarlarını karşılaştırır; Xephyr'de tablo ekleme/hücre yazma/satır-sütun/renk, grafik
  ekleme ve veri düzenleme, tür değiştirme, geçiş ve animasyon seçimi, sunumda solma/uçma/itme,
  sunumda notlar, PPTX kaydedip yeniden açma denendi. PowerPoint/Impress'te açılış denenmedi.

## Sunum, 1. adım (0.1.0-22)

- `src/sunum/`: `model.rs` (EMU ölçülü Sunum/Slayt/Nesne/Yazi/Paragraf/Dilim/Biçim, hazır
  yerleşimler, 6 tema, HSL), `sekil.rs` (M/L/C/Z yolu, 18+ hazır şekil `prst` adlarıyla, döndürme/
  çevirme dönüşümü, birim kare SVG okuma/yazma), `ciz.rs` (kendi RGBA tuvali; şekil maskeleri
  `duzen::yol_maskesi`, resim çift doğrusal + kırpma + döndürme, yazı `duzen::zengin_diz` ile
  paragraf paragraf, madde/numara, dikey hiza, sığdırma ölçeği, dikey yazı, tablo, ipucu),
  `pptx.rs` (oku: ana slayt/yerleşim/yer tutucu kalıtımı, txStyles, clrMap, tema renk
  değiştiricileri, p:style, grpSp, custGeom, a:tbl, mc:Fallback; yaz: tek ana slayt + tek yerleşim,
  her değer açık), `odp.rs` (oku: stil kalıtımı, ana sayfa, draw:transform, listeler, tablolar,
  enhanced-path; yaz: otomatik stiller, enhanced-path ile şekiller), `mod.rs` (arayüz).
- Düzenleme: etkin slayt `alan` ölçüsünde çizilir; seçim çerçevesi Rust'tan döndürülmüş yol,
  tutamaçlar nokta modeli (yerinde güncellenir: yeniden kurulsa sürükleme kopar). Yazı düzenlerken
  slayttaki yazı gizlenir, üstüne TextInput konur; bitince değişmeyen paragraflar biçimini korur.
- Geri al: her değişiklikten önce sunu anlığı (resimler Rc, ucuz), 100 adım.
- Sunum kipi: `set_fullscreen`, slayt pencereye sığdırılır, mürekkep 1000 genişlikli görünüm
  kutusunda Path'ler (slayt başına, oturumluk).
- PDF: gizli olmayan slaytlar 1920 px çizilip `yazdir::pdf` ile.
- Sekmeler: `sekme::Tur::Sunum`, `BelgeSekmesi.tur` (0/1/2), `Yazit.bolum == 2`; açılışta üçüncü
  kart, `--sunum`, .desktop eylemi ve MIME türleri. Dosya penceresi: `SunumKaydet` (pptx, odp),
  `SunumPdf`, `SunumResim`, `SunumArka`.
- Doğrulama: sekiz birim testi (PPTX/ODP gidiş-dönüş, renk değiştirici, çizim, boyutlama,
  PDF); OnlyOffice örnek sunusu ve LibreOffice ODP şablonları okunup çizildi; Xephyr'de
  ekleme, yazma, döndürme, boyutlama, geri alma, tema, sekme geçişi, sunum ve kalem denendi.
  PowerPoint/Impress'te açılış denenmedi (Impress kurulu değil).

## Belge sekmeleri (0.1.0-21)

- `src/sekme.rs`: sekme listesi; etkin sekmenin belgesi bölümün canlı durumunda (`Durum` /
  `tablo::Hal`), öbürleri `MetinKayit` / `tablo::Kayit` olarak saklı (paragraflar, geri/ileri,
  imleç, yol, şifre/koruma/imza; kitap, seçim, kaydırma). Geçişte etkin olan saklanır, seçilenin
  kaydı geri konur. "Metin | Hesap Tablosu" seçicisi kaldırıldı (sekme simgesi türü gösterir).
- `Eylem` yalnız `Kapat` ve `SekmeKapat`; Yeni/Aç artık soru sormaz (yeni sekme). Kapatırken
  `kapatilabilir` değişik sekmeye geçip sorar, yanıttan sonra sıradakine geçer.
- Şeritte `belge-boy` (46 px) satırı: şerit üstteyse en üstte, alttaysa menünün hemen üstünde.

## Açılış seçimi (0.1.0-20)

- Dosyasız açılışta tam ekran seçim: Metin / Hesap Tablosu kartları + Dosya aç (`Yazit.baslangic`).
  Seçim ekranındayken ve Hesap Tablosu'nda açılış odağı verilmez (ekran klavyesi açılmasın).
- `--metin`, `--tablo` bağımsız değişkenleri; .desktop'ta aynı adlı eylemler.

## Hesap Tablosu, 1. adım (0.1.0-19)

- `src/tablo/`: `model.rs` (Adres/Aralık/Stil/Sayfa/Kitap, stil tablosu paylaşımlı),
  `formul.rs` (ayrıştırıcı, yerel ⇄ dosya sözdizimi, ~110 işlev tablosu en/tr/_xlfn,
  başvuru kaydırma, satır/sütun ekleme-silmede yeniden yazım), `hesap.rs` (değerlendirme,
  her değişiklikte satır sırasıyla tam yeniden hesap, önbellek `Kitap.onbellek`, döngü
  `#DÖNGÜ!` → dosyada `#REF!`), `gorunus.rs` (Excel sayı biçim kodları, Türkçe tarih/ay,
  girdi tanıma: `12,5`, `%15`, `04.12.2026`, `14:30`, `₺`), `xlsx.rs`, `csv.rs`, `mod.rs`
  (arayüz bağı). `ui/tablo.slint` (`Tablo` global), ortak bileşenler `ui/ortak.slint`'e taşındı.
- Izgara Flickable içinde çizilir; Rust yalnız görünür pencereyi (yarım ekran paylı) modele
  koyar. İçerik koordinatı = taban piksel × yakınlık (varsayılan %125).
- Doğrulandı (Xephyr): CSV açma, formül yazma/dokunarak başvuru, otomatik parantez, seçim
  özeti, kalın/dolgu, sütun boyutlama, işlev listesi, aşağı doldur, xlsx kaydet/aç gidiş-dönüş,
  sayfa ekleme/menü, Metin ⇄ Hesap Tablosu geçişi, geri al. Excel/LibreOffice Calc ile açma
  denenmedi (yerelde Calc yok); XML geçerliliği denetlendi.
- Sıradaki: ODS, parolalı XLSX.

## Dosya penceresi (0.1.0-18)

- BacakOS'ta `xdg-desktop-portal-gtk` başlamıyor (zaman aşımı); Yazıt portalı bekleyip yalnız
  yol yazılan pencereye düşüyordu. Portal (`ashpd`, `tokio`) kaldırıldı; bütün dosya seçimleri
  `src/dosya_penceresi.rs` ile. Yerler `user-dirs.dirs`'ten (Belgeler, Masaüstü, İndirilenler,
  Resimler), belgenin klasörü, `/media/$USER` ve `/run/media/$USER` altındaki USB bellekler.
- Kaydetme kipinde (Farklı kaydet, PDF, anahtar ver) ad uzantısız gösterilir, biçim çiplerle
  seçilir; adda bilinen uzantı yazılırsa o biçim seçilir; adda klasör de yazılabilir
  (`~/…`, `alt/ad`). Var olan dosyaya dokununca adı alınır; üzerine yazmak ikinci dokunuşla.
  Liste yalnız seçili biçimin dosyalarını gösterir. Son kullanılan klasör oturum boyunca hatırlanır.

## ODT (0.1.0-17)

- `src/odt.rs` (oku/yaz), `src/odt_sifre.rs` (parola). `dosya::ac` biçimi içerikten anlar
  (`mimetype`); `Bicim::Odt` uzantıdan. `kaydet` artık kayıt biçimine geçmeyen içerik
  türlerini döndürür, `main` bildirir.
- Okuma: stil zinciri (`style:parent-style-name`) çözülür; temel stillerin (Standard,
  Heading…) yazı özellikleri alınmaz, Yazıt kendi görünüşünü verir. Girinti/aralık yalnız
  otomatik stilden. Yazıt'ın gösteremediği öğeler `Paragraf::odf` (`OdfHam`: XML, başvurduğu
  otomatik stiller, gömülü dosyalar) olarak saklanır; yalnız standart öneklerle yazılmışsa
  (`tasinir`). Yüzen çizim paragrafta metin varsa ayrı blok olur, metin düzenlenebilir kalır.
- Üst bilgi alanı: ODF'de gövde `margin-top + header min-height`'tan başlar; okurken
  eklenir, yazarken kenar boşluğu yarı yarıya üst bilgiye verilir (Word'ün üst bilgi
  uzaklığı gibi). Üst/alt bilginin özgünü `Bilgi::odf`, `degisti` olmadıkça yazılır.
- Filigran LibreOffice'in yapısıyla (`PowerPlusWaterMarkObject`, fontwork, içerik alanına
  göre öteleme), boyutlar DOCX'tekiyle aynı.
- Kalem izi: `draw:polyline`, paragrafa bağlı, `svg:desc` = `yazit-murekkep`; okurken
  LibreOffice'in DOCX'ten çevirdiği `custom-shape` yolları da (alt görünüm boyutuyla).
- Şifre: LibreOffice 24.2+ bütün paketi (`encrypted-package`) AES-256-GCM + Argon2id ile
  şifreliyor; veri IV ile başlıyor (W3C xmlenc11). Yazarken ODF 1.2 (Pardus 23'teki
  LibreOffice 7.x da açsın). Manifest sürümü belgeninkiyle aynı olmalı, yoksa LibreOffice
  açmıyor. Özet dolgusuz sıkıştırılmış verinin ilk 1024 baytı (SHA-256).
- Sınırlar: bölüm (`text:section`) sütunları düzleşir; sayfaya bağlı çizimlerin yeri
  kayabilir; Word'den gelen kilitli paragrafların içindeki resimler/yorumlar ODT'ye geçmez.

## Yazdır (0.1.0-16)

- `src/yazdir.rs`. Yazıt ekranda sayfalamadığından sayfa bölme burada: her paragraf sayfa
  eninde bir bloğa çizilir (ekranla aynı dizim, 200 dpi), satır aralarından bölünür;
  resim, şekil, grafik bölünmez; sayfa sonu yeni sayfa açar. Üst/alt bilgi ve sayfa
  numarası ("Sayfa 1 / N" için iki geçiş), filigran, satır numaraları, kalem/fosforlu izleri,
  dipnot ve son notlar (ekrandaki gibi belgenin sonunda) basılır. Koyu belge açıkken de
  çıktı açık renklidir; sayfa rengi basılmaz (Word'ün varsayılanı).
- Sayfalar resim olarak PDF'e girer (FlateDecode RGB, kendi PDF yazıcımız; metin seçilemez).
  Önizleme yalnız gösterilen sayfa için sıkıştırılmış veriden açılır (bellek).
- Yazıcılar `lpstat -e`/`-d` (LC_ALL=C) arka planda; gönderme `lp -d … -n … -t …`,
  `-o sides=two-sided-long-edge`, `-o print-color-mode=monochrome`. CUPS yoksa yalnız
  "PDF olarak kaydet" (dosya penceresi). Paket `cups-client`'ı önerir.
- Tablolar Yazıt'ta düzenlenemediği için düz metin önizlemesiyle basılır.

## Görüntüle sekmesi (0.1.0-15)

- `src/gorunum.rs`, Euro-Office'in Görünüm sekmesi örnek alındı. Gezinti: solda başlıklar
  paneli (Başlık 1–3), dokununca oraya gider, imlecin bulunduğu başlık vurgulu; liste
  değişmedikçe model yenilenmez. Yakınlaştırma Slint'te: `sigdirma` 1 genişliğe, 2 sayfaya
  sığdırır (pencere boyutlanınca korunur), %100.
- Arayüz teması: sistem (masaüstünü izler; `tema_bagla!` yerine kendi izleyicimiz), açık,
  koyu. Koyu belge: `Kagit.koyu` + `duzen::koyu_ayarla` (yazı renginin HSL açıklığı ters,
  vurgular koyulaşır; dosya değişmez).
- Cetvel: sayfa ile birlikte kayar, santimler sol kenardan; kenar tutamaçları sürüklenince
  `tasarim::uygula("kenar-sol"/"kenar-sag")` (yazı alanı en az 2 cm). Yalnız yatay cetvel
  (Yazıt sayfalamadığından dikey cetvel yok).
- Durum çubuğu gizlenebilir; şerit sabit değilse sekmeye dokununca açılır, imleç güncellenince
  (komut ya da belgeye dokunma) kapanır. Seçimler `~/.config/yazit/ayarlar`'da.

## UYAP evrakı (0.1.0-54)

- `src/udf.rs`: `content.xml` tek metin havuzu + konum/uzunluk (UTF-16). Biçimin resmî belgesi
  yok; örnek evrak, UDF-Toolkit'in Docs.md'si ve Swing davranışı esas alındı. Sekme hizası
  Swing'in `TabStop` değerleridir (1 sağ, 2 orta; Docs.md tersini yazar).
- Modele eklenenler (DOCX ve ODT'de de okunup yazılır): `Aralik.ilk` (ilk satır/asılı girinti),
  `Paragraf.duraklar` (sekme durakları). `AlanTuru::Resim` (satır içi resim) yazılır ama DOCX'ten
  okununca paragraf eskisi gibi korumalı olur. `Bilgi.ilk_sayfa` (Word `w:titlePg`) ODT'ye geçmez.
- Tahmin olanlar: sayfa numarasının yeri (`pageNumber-spec` belgelenmemiş, ortada gösterilir),
  tablo sütunları (oran sayılır, yazı alanını doldurur). Gerçek tablolu evrakla denenmedi.
- `paket/yazit-udf.xml` `.udf` için `application/x-uyap-udf` türünü tanımlar.

## E-imza denetimi (0.1.0-55)

- `src/eimza/`: CMS/CAdES-BES (paralel, seri, ayrık ya da içerikli), `ring` ile RSA PKCS#1 ve
  ECDSA P-256/P-384. `der.rs` küçük ASN.1 okuyucudur.
- Güven: yalnız gömülü üç NESHS alt kökünün doğrudan verdiği sertifikalar (`neshs-v*.der`,
  sertifikalar.kamusm.gov.tr; kökleriyle OpenSSL'de doğrulandı). Yeni sürüm çıkınca eklenmeli.
- İmza tarihi beyandır; zaman damgası (CAdES-T ve üstü), RSA-PSS, SHA-1 ve OCSP desteklenmez.
  İptal yalnız imzalayanın sertifikası için, istenince, CRL ile denetlenir.
- Sertifikadaki T.C. kimlik numarası gösterilmez.
- Test verisi sahtedir: `test-veri/eimza/uret.sh`.

## Ajanda

- `src/ajanda/defter.rs` kayıt modeli, yineleme ve iCalendar okuyucu/yazıcı; `mod.rs` arayüz
  ve hatırlatma; `ui/ajanda.slint` pencere, kayıt formu, silme sorusu, hatırlatma kartı.
- Her işlem dosyayı yeniden okuyup yazar (iki pencere birbirini ezmesin). Bozuk ya da yarım
  dosya hatadır, üzerine yazılmaz.
- Hatırlatma 20 sn'de bir denetlenir; son an `ayarlar` içinde `ajanda-son`. Arka plan servisi yok.
- Yok: .ics içe aktarma penceresi, takvim eşitleme (CalDAV), çok günlük kayıt.

## Sınırlar / sıradaki işler

- Sıradaki: dokunmatik seçim tutamaçları.
- Tablo düzenleme yok (tablolar blok olarak korunur).
- İki parmakla yakınlaştırma yok (Slint 1.19'da kıstırma hareketi yok).
