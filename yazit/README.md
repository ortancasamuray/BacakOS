# Yazıt

BacakOS'un native kelime işlemcisi: Rust + Slint + BacakOsSDK. DesktopEditors'ün
(C++/Qt/CEF + JS editörleri) yerine sıfırdan yazıldı; web motoru içermez.

## Özellikler (0.1)

- DOCX ve ODT aç/kaydet (kendi okuyucu/yazıcısı; LibreOffice/Word gerekmez), TXT aç/kaydet
- Paragraf stilleri: Normal, Başlık 1–3, Alıntı, Madde (DOCX'e gerçek madde listesi olarak yazılır)
- Çizim sekmesi: kalem, fosforlu kalem (6 renk, 3 kalınlık), silgi, tümünü sil.
- Biçim düğmeleri: yazı tipi, punto (büyüt/küçült), üstü çizili, üst/alt simge, yazı
  rengi, vurgu rengi, büyük/küçük harf (Türkçe I/İ), biçimi temizle.
- Bul ve değiştir (Ctrl+F): Türkçe büyük/küçük harf, tam sözcük, tümünü değiştir.
- Kaynakça sekmesi: içindekiler tablosu, dipnot ve son not, köprü, yer imi, resim yazısı,
  çapraz referans, figürler tablosu (DOCX'te Word'ün kendi alanları).
- Koruma sekmesi: parolayla şifreleme (Word/LibreOffice da açar: AES-256, SHA-512; ODT'de
  ODF'nin kendi şifrelemesi),
  kişiye özel kuantum dayanıklı şifreleme (ML-KEM-768 + X25519, AES-256-GCM; yalnız
  Yazıt açar), belgeyi koru (Word'ün düzenleme kısıtlaması), ML-DSA-65 sayısal imza.
- Görüntüle sekmesi: gezinti (başlıklar paneli), yakınlaştırma, %100, sayfaya/genişliğe
  sığdır, arayüz teması (sistem/açık/koyu), koyu belge, cetvel (kenar boşlukları
  sürüklenir), durum çubuğu, şeridi sabitle, şeridin yeri. Seçimler ayarlarda saklanır.
- Yazdır (Ctrl+P): sayfa önizlemesi, yazıcı seçimi, kopya sayısı, sayfa aralığı, çift taraflı,
  siyah-beyaz; PDF olarak kaydet. Yazıcıya CUPS (`lp`) ile gönderilir.
- Tasarım sekmesi: kenar boşlukları, dikey/yatay, sütunlar, kâğıt boyutu, sol/sağ girinti,
  öncesinde/sonrasında boşluk, satır numaraları, filigran, sayfa rengi.
  İzler paragrafa bağlıdır, metin akınca onunla kayar; DOCX'te Word'ün serbest
  çizim şekli olarak saklanır. Kalem seçiliyken sayfa sürükleyince kaymaz, çizer
  (kaydırma çubuğu ve fare tekerleği çalışır); Seç ya da Esc yazmaya döner.
- Kalın, italik, altı çizili (seçime ya da imleçteki kelimeye, harf düzeyinde); sola/orta/sağa/iki yana hizalama
- A4 sayfa görünümü, yakınlaştırma, kelime/karakter sayacı, BacakOS koyu/açık tema
- Kendi dosya penceresi (aç, kaydet, PDF, resim): Ev, Belgeler, Masaüstü, İndirilenler,
  Resimler ve takılı USB bellekler tek dokunuşla; klasörler dokununca açılır, yeni klasör
  oluşturulur. Kaydederken dosya adı yazılır, biçim (.docx, .odt, .txt) seçilir; aynı adda
  dosya varsa üzerine yazmadan önce sorulur.
- Kaydedilmemiş değişiklik sorusu, güvenli kayıt (geçici dosya + taşıma)
- **Korumalı düzenleme**: açılan DOCX'te Yazıt'ın gösteremediği hiçbir şey kayıtta
  kaybolmaz (aşağıya bakın)

## ODT (OpenDocument metni)

- `.odt` açılır ve kaydedilir; biçim dosyanın içeriğinden anlaşılır. Paragraflar, başlıklar,
  madde listeleri, alıntı, yazı biçimleri, hiza, girinti ve aralıklar, sayfa sonu, resimler,
  dipnot/son not, köprü, yer imi, resim yazısı ve çapraz referans, büyük harf, sayfa düzeni
  (kâğıt, kenar boşlukları, sütunlar, sayfa rengi, satır numaraları), üst/alt bilgi, sayfa
  numarası ve filigran Yazıt'ın modeline okunur.
- Yazıt'ın gösteremediği tablo, içindekiler, metin kutusu ve çizimler blok olur ve ODT'ye
  kaydederken stilleri ve gömülü dosyalarıyla olduğu gibi yazılır; DOCX'e kaydederken
  tablolar sade Word tablosuna, içindekiler Word alanına dönüşür. Üst/alt bilgi
  değiştirilmedikçe özgün haliyle (logo, şekil) kalır.
- Yazıt'ın şekilleri ve grafikleri ODT'ye resim olarak, denklem ve form denetimleri yazı
  olarak geçer; kalem izleri ODT çizgisi olarak saklanır ve Yazıt'ta yine izdir.
- Parolayla şifreli ODT: yazarken ODF 1.2 şifrelemesi (AES-256-CBC, PBKDF2-SHA1 100 000
  tur; her LibreOffice sürümü açar); okurken LibreOffice 24.2+'nın AES-256-GCM + Argon2id
  biçimi de açılır. Kişiye özel şifreleme ODT'de de olur; imza yalnız DOCX'te.
- Kayıt biçimine geçmeyen içerik (Word'den gelen kilitli paragraflardaki satır içi resimler,
  yorumlar, belge koruması…) kaydedince bildirilir.

## Ekle sekmesi

- **Resim**: PNG, JPEG, GIF, BMP (en çok 50 MB). İmlecin olduğu yere konur (paragrafın
  ortasındaysa paragraf bölünür), sayfa genişliğine sığdırılır, DOCX'e gerçek satır içi
  resim olarak yazılır (`word/media/`). Açılan belgedeki tek resimli paragraflar da gösterilir.
- **Şekil**: 16 şekil (dikdörtgen, elips, üçgen, yıldız, oklar, kalp, konuşma balonu,
  çizgi…); içine yazı, 8 renk, 3 boy. DOCX'te Word'ün kendi çizim şeklidir.
- **Grafik**: sütun, çubuk, çizgi, alan, pasta, halka. Veri "Ocak: 12" satırlarıyla
  girilir; DOCX'te gerçek grafik parçası (`word/charts/`) olarak yazılır (tek seri).
- **Sayfa sonu**, **Yatay çizgi**: sayfada çizilir, DOCX'te Word'ün kendi öğeleridir.
- **Üst bilgi / Alt bilgi**: her sayfada görünecek yazı ve hizası.
- **Sayfa numarası**: üstte ya da altta sol/orta/sağ; "1", "Sayfa 1", "Sayfa 1 / N",
  "- 1 -" biçimleri (DOCX'te PAGE/NUMPAGES alanı).
- **Metin kutusu** (5 stil) ve **Yazı sanatı** (6 stil: dolgu, gölge, kontur, içi boş).
- **Büyük harf**: paragrafın ilk harfi metne bırakılmış ya da kenar boşluğunda
  (DOCX'te Word'ün "drop cap" çerçevesi).
- **Dosyadan metin**: başka bir DOCX/ODT/TXT'nin paragrafları imlecin olduğu yere
  (biçim, resim ve nesnelerle; tablolar alınmaz).
- **Tarih ve saat**: "02.12.2026", "2 Aralık 2026", gün adıyla, saat, tarih+saat.
- **Denklem**: 8 hazır formül (daire alanı, Pisagor, ikinci derece kökleri…) ya da
  kendiniz: `x=(-b±√(b^2-4ac))/(2a)`; pencerede sembol düğmeleri. DOCX'te Word
  denklemi (OMML); açılan belgelerdeki denklemler de bu yazımla düzenlenebilir.
- **Simge**: Matematik, Yunan, Oklar, Diğer (para, kesir, tırnak…) grupları.
- **Onay kutusu**, **Açılır liste**, **Açılan kutu** (listede olmayan değer de
  yazılabilir): dokununca işaretlenir/seçilir; DOCX'te Word içerik denetimleri.
- Eklenen her şey dokununca mavi çerçeveyle seçilir; "Düzenle" düğmesi (ya da uzun
  basış → "Düzenle") içeriğini değiştirir. Sil (ya da Backspace) veya uzun basış →
  "Sil" ile kaldırılır. Altındaki paragrafın başında Backspace önce bloğu seçer,
  ikinci basış siler.

## Korumalı düzenleme (DOCX)

Açılan belgenin bütün paket parçaları (resimler, üst/alt bilgi, dipnotlar, yorumlar,
stiller, tema…) saklanır ve kayıtta olduğu gibi geri yazılır; yalnız `word/document.xml`
gövdesi yeniden kurulur:

- Değişmeyen paragraf özgün XML'iyle birebir yazılır.
- Değişen paragrafta özgün paragraf özellikleri (girinti, aralık, liste numarası…) ve
  satır özellikleri (yazı tipi, punto, renk) korunur; yalnız metin ve değiştirilen
  biçim yenilenir. Yer imleri (içindekiler bağlantıları) yeniden eklenir.
- Tablo, içindekiler, içerik denetimi gibi bloklar sayfada salt okunur yer tutucu
  olarak görünür ve aynen yazılır.
- Karışık biçimli satırlar (bir kelimesi kalın, renkli, farklı puntolu…) satır satır
  okunur ve düzenlenebilir; değişmeyen satır özellikleri olduğu gibi yazılır.
- Resim, köprü, alan, dipnot, formül, yorum ya da değişiklik izleme
  içeren paragraflar **korumalı**dır: metni görünür, düzenlenemez.
  Uzun basış menüsündeki "Düzenlemeye aç" ile açılır; değiştirilirse kaybolacaklar
  söylenir, değiştirilmezse yine birebir yazılır.
- Yeni başlık/alıntı/madde gerekirse tanımı belgenin kendi `styles.xml` /
  `numbering.xml` dosyasına eklenir; belgedeki stil kimlikleri ("Balk1") kullanılır.

## Hesap Tablosu

Dosyasız açılışta önce **Metin** ya da **Hesap Tablosu** seçilir (ya da "Dosya aç");
`yazit --metin` / `yazit --tablo` seçimi atlar (menüde sağ tık: Yeni metin belgesi / Yeni
hesap tablosu).

**Belge sekmeleri**: şeridin üstündeki satırda açık her metin ve hesap tablosu bir sekmedir
(simgesi türünü, • kaydedilmemiş değişikliği gösterir); dokununca geçilir, × kapatır
(kaydedilmemişse sorar). **Yeni** seçim ekranını açar; açılan her dosya yeni sekmeye gelir
(etkin sekme boş, el değmemiş bir belgeyse onun yerine), zaten açıksa o sekmeye geçilir.
Pencere kapatılırken kaydedilmemiş sekmeler sırayla sorulur. `yazit a.docx b.xlsx` her
dosyayı ayrı sekmede açar.

- **Formüller**: Türkçe (`=TOPLA(A1:A5)`, `=EĞER(B2>=50;"Geçti";"Kaldı")`, `;` ayırıcı, ondalık
  virgül) ve İngilizce adlar (`=SUM(A1:A5)`) yazılabilir; ekranda Türkçe, dosyada Excel'in
  İngilizce biçimi. ~110 işlev: matematik, istatistik, mantık, metin, tarih/saat, arama
  (DÜŞEYARA, ÇAPRAZARA, İNDİS/KAÇINCI, ETOPLA, ÇOKEĞERSAY …). Döngüsel başvuru `#DÖNGÜ!`.
- **Düzenleme**: yazmaya başlamak hücreyi değiştirir; seçili hücreye yeniden dokunmak, çift
  tıklamak ya da F2 içeriği düzenler. Formül yazarken hücreye dokunmak/sürüklemek başvuru
  ekler; kapanmamış parantez tamamlanır. Ctrl+Enter seçimin tamamını doldurur.
- **Seçim**: parmakla sürükleme kaydırır; seçimi köşedeki yuvarlak tutamaçla büyütün (farede
  sürükleme seçer). Başlığa dokunmak satır/sütun seçer, başlık kenarı boyutlar.
- **Ana Sayfa**: kes/kopyala/yapıştır (hücreler formülleri kaydırılarak), yazı biçimi, renk,
  dolgu, hizalama, metni kaydır, birleştir, sayı biçimleri (para ₺, yüzde, tarih …), ondalık,
  kenarlıklar, satır/sütun ekle-sil, otomatik toplam, doldur (aşağı, sağa, seri: 1-2-3,
  Ocak-Şubat, Öğrenci 1-2), sırala, temizle.
- **Formüller** sekmesi: kategorilere göre işlev listesi ve açıklamaları.
- **Görünüm**: yakınlaştırma, kılavuz çizgileri, sütunları sığdır.
- **Sayfalar**: alttaki sekmeler; etkin sekmeye yeniden dokunmak adlandır/taşı/sil menüsünü açar.
- **Dosyalar**: XLSX aç/kaydet (biçimler, birleştirmeler, sütun enleri, formüller ve hesaplanmış
  değerleriyle), CSV aç (UTF-8 ya da Windows-1254, ayırıcı kendiliğinden) / kaydet (`;`).

## Dokunmatik kullanım

- Office'teki gibi sekmeli şerit: **Ana Sayfa** (dosya, pano, stil, K/İ/A, hizalama,
  madde, yakınlaştırma) ve **Ekle** (yukarıdaki bütün öğeler).
  Sekme satırında her zaman Kaydet, Geri al, Yinele ve şeridi taşıma düğmesi durur.
- Şerit düğmelerinde simge ve adı birlikte durur (dokunmatikte ipucu görülemez).
  Bütün düğmeler en az 44 px (`BacakTema.dokunma`); dar ekranda düğmeler parmakla
  yana kaydırılır, sağda kalan düğmeler solmayla belli edilir.
- Şerit altta ya da üstte olabilir: sekme satırının sağındaki düğme; seçim
  `~/.config/yazit/ayarlar` (`arac-cubugu=alt|ust`) dosyasında saklanır.
  BacakOS oturumunda (`WAYLAND_DISPLAY=wayland-bacak-*` ya da `/etc/bacakos-surum`)
  varsayılan alttır, başka masaüstlerinde üsttür.
- Geri al / Yinele / Kes / Kopyala / Yapıştır araç çubuğunda: klavyesiz kullanım için.
- Sayfa dar ekranda (dikey tablet) kendiliğinden genişliğe sığar; yüzde düğmesi
  "genişliğe sığdır ↔ %100" arasında geçer.
- Belgede parmakla hızlı kaydırma sayfayı kaydırır, basılı tutup sürükleme seçer.
- Satırın boşluklarına dokunmak da o paragrafa gider (boş satırlara isabet kolay).
- Paragrafa dokununca BacakOS ekran klavyesi açılır (`zwp_text_input_v3`); klavyenin
  Enter/Backspace tuşları paragraf böler/birleştirir. Klavye açılıp pencere küçülünce
  imleç görünür alanda tutulur.
- Uzun basış (ve fareyle sağ tık) Office tarzı bağlam menüsünü açar: üstte biçim
  şeridi, altta Kes, Kopyala, Yapıştır, Tümünü seç, Stiller, Madde işareti, Geri al,
  Yinele. Uzun basış parmağın altındaki kelimeyi seçer; compositor bu uygulamada
  kendi menüsünü göstermez (`owns_long_press`).
- Araç çubuğuna dokunmak paragraftan odağı (ve ekran klavyesini) almaz.

Kısayollar: Ctrl+N/O/S, Ctrl+Shift+S, Ctrl+B/I/U, Ctrl+0–3 (stil),
Ctrl+L/E/R/J (hiza), Ctrl+ +/- (yakınlaştırma). Shift+Enter paragraf içinde satır sonu.

## Sınırlar

- Renk, vurgu, punto, yazı tipi, üstü çizili, üst/alt simge okunur, ekranda çizilir ve
  korunur; ama bunları değiştirecek düğmeler henüz yok (yalnız kalın/italik/altı çizili).
- Tablolar, dipnotlar, metinle karışık resimler düzenlenemez (korunur, kaybolmaz).
  Üst/alt bilgide yalnız düz metin ve sayfa numarası; ekranda sayfalama yoktur
  (üst/alt bilgi bir kez görünür). Büyük harfin yanındaki metin ekranda harfin
  altına sarmaz (DOCX'te sarar).
- Hesap Tablosu: ODS, parolalı XLSX, grafik, koşullu biçim, dondurulmuş bölmenin ekranda
  gösterimi henüz yok (dondurma dosyada korunur). Sağlanmayan işlevler `#AD?` verir.
- Seçim tek paragrafla sınırlı; altı çizgi düzenleyicide görünmez (dosyaya yazılır);
  iki yana hizalama düzenleyicide sola yaslı görünür.
- Geri al paragraf içindedir;
  paragraf bölme/birleştirme geri alınamaz. İki parmakla yakınlaştırma yok (Slint
  1.19'da kıstırma hareketi yok); yakınlaştırma düğmeleri kullanılır.

## Derleme

```sh
cargo run -- belge.docx
cargo test
cargo deb      # target/debian/yazit_0.1.0-21_amd64.deb
```

Lisans: GPL-3.0-or-later.
