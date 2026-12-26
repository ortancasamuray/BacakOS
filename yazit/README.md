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

## UDF (UYAP evrakı)

- `.udf` açılır ve görüntülenir: yazı biçimleri, hizalar, girintiler, sekme durakları, listeler,
  tablolar, resimler (satır içi e-imza simgesi dahil), sayfa sonu, üst/alt bilgi ve sayfa numarası.
- Yalnız okunur: Kaydet, özgün evraka dokunmadan Word, ODT ya da düz metin olarak kaydettirir.
- E-imza (`sign.sgn`) denetlenir: evrak imzadan sonra değişmiş mi, imza ve Kamu SM nitelikli
  sertifikası (sürüm 5–7) tutuyor mu, sertifika imza tarihinde geçerli mi. Koruma sekmesindeki
  **E-imzalar** imzalayanları gösterir; **İptal durumunu denetle** makamın iptal listesini indirir.
  Diğer makamların sertifikaları "kesinleşmedi" görünür. Bilgi amaçlıdır; evrak imzalanamaz.
- Arka plan resmi ve üst/alt bilgideki resimler gösterilmez.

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
- **Takvim** (sonsuz takvim; Hesap Tablosu ve Sunum'un Ekle sekmesinde de var): 1–9999
  yılları arasında ay/yıl düğmeleriyle, kaydırarak ya da yıl yazarak gezilir. Seçilen gün üç
  yazılıştan biriyle imlecin yerine, hücreye (gerçek tarih değeri) ya da slayta yazılır;
  görünen ay Metin ve Sunum'da tablo olarak eklenir ("Not yeri" günlere yazı payı bırakır).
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
- **Sonsuz takvim sayfası** (Ekle → Takvim → Aylık/Yıllık takvim): sarı hücredeki yıl (1901–9998)
  ya da ay değişince günler formüllerle yenilenir; XLSX ve ODS'te de formüllü kalır, tek sayfaya
  sığacak biçimde yazdırılır.
- **Formüller** sekmesi: kategorilere göre işlev listesi ve açıklamaları.
- **Görünüm**: yakınlaştırma, kılavuz çizgileri, sütunları sığdır.
- **Sayfalar**: alttaki sekmeler; etkin sekmeye yeniden dokunmak adlandır/taşı/sil menüsünü açar.
- **Dosyalar**: XLSX aç/kaydet (biçimler, birleştirmeler, sütun enleri, formüller ve hesaplanmış
  değerleriyle), CSV aç (UTF-8 ya da Windows-1254, ayırıcı kendiliğinden) / kaydet (`;`).

## Sunum

Açılış ekranındaki **Sunum** kartı, `yazit --sunum` ya da .pptx/.odp dosyası açmak Sunum
bölümünü açar. Solda slayt listesi (dokununca geçilir; etkin slayta yeniden dokunmak ya da
sağ tık çoğalt/taşı/gizle/sil menüsünü açar), ortada slayt.

- **Düzenleme**: nesneye dokunmak seçer, sürüklemek taşır; köşe ve kenar tutamaçları boyutlar
  (resimde köşeler oranı korur), üstteki mavi tutamaç döndürür (15°'ye yapışır), çizginin iki
  ucu ayrı tutamaçtır. Seçili yazı kutusuna yeniden dokunmak, çift tıklamak, Enter/F2 ya da
  doğrudan yazmaya başlamak yazıyı düzenler; ✓ ya da dışarı dokunmak bitirir. Oklar taşır
  (Shift ile büyük adım), Delete siler, Tab sıradaki nesneyi seçer, PageUp/PageDown slayt değiştirir.
- **Ana Sayfa**: yeni/aç/farklı kaydet/PDF, kes/kopyala/yapıştır (nesne), yeni slayt
  (başlık slaytı, başlık ve içerik, yalnız başlık, iki içerik, boş), kalın/italik/altı/üstü
  çizili, yazı boyu, büyüt/küçült, yazı rengi, hizalama, madde/numara, dolgu, çizgi rengi ve
  kalınlığı, öne getir/arkaya gönder, 90° döndür, yatay/dikey çevir, çoğalt, sil. Biçim
  seçili nesnenin bütün yazısına uygulanır.
- **Ekle**: yeni slayt, slaytı çoğalt, metin kutusu, 18 hazır şekil (dikdörtgen, elips, üçgen,
  yıldız, oklar, konuşma balonu, kalp …), çizgi, resim (PNG, JPEG, GIF, BMP), tablo (8×6
  ızgaradan boyut seçilir, temanın renkleriyle başlık satırı ve bantlar), grafik (sütun, çubuk,
  çizgi, pasta).
- **Tablo** (tablo seçiliyken çıkan sekme): hücreye dokunmak hücreyi seçer (turuncu çerçeve),
  yeniden dokunmak, çift tıklamak ya da yazmaya başlamak yazar; oklar ve Tab hücreler arasında
  gezer. Üste/alta satır, sola/sağa sütun ekle, satır/sütun sil, sağdakiyle/alttakiyle
  birleştir (yazılar birleşen hücrede toplanır), birleşimi çöz, hücre rengi, kenarlık rengi,
  tema stili. Biçim düğmeleri seçili hücreye uygulanır; yazı sığmazsa satır büyür; tablo
  boyutlanınca sütunlar ve satırlar orantılı büyür.
- **Grafik** (grafik seçiliyken çıkan sekme): verileri düzenle (ilk satır seri adları, ilk sütun
  kategoriler; kategori ve seri ekle/çıkar, başlık), tür değiştir, gösterge aç/kapat.
- **Geçişler**: Yok, Solma, İtme, Örtme, Silme, Bölme; hızlı/orta/yavaş (0,5/1/2 sn);
  ilerleme: tıklayınca ya da otomatik (bekleme süresi − / +, 1 sn adımla); tümüne uygula
  (geçiş ve zamanlama). Geçişi, zamanlaması ya da animasyonu olan slaytın küçük resminde ★ durur.
- **Animasyonlar**: seçili nesneye her sınıftan bir animasyon: **Giriş** (Belir, Solarak gir,
  Uçarak gir, Yakınlaş), **Vurgu** (Nabız, Dön, Salla, Yanıp sön), **Çıkış** (Kaybol, Solarak
  çık, Uçarak çık, Uzaklaş). Düzenlenen animasyon için başlama: Tıklayınca / Öncekiyle /
  Öncekinden sonra; gecikme ve süre (− / +, 0,25 sn adımla); önce/sonra ile sıra; Kaldır,
  Hiçbiri. Bu sekmede nesnelerin yanında adım numaraları görünür (yeşil giriş, sarı vurgu,
  kırmızı çıkış; ▸ slayt açılınca kendiliğinden oynar).
- **Konuşmacı notları**: durum çubuğundaki **Notlar** düğmesi slaytın altında not alanını açar
  (geri alınabilir); sunumda çubuktaki not düğmesi notu ekranın üstünde gösterir.
- **Tasarım**: 6 tema (Beyaz, Gece, Deniz, Kâğıt, Orman, Gül: arka plan, başlık ve yazı
  renkleri bütün slaytlara), slayt arka plan rengi ya da resmi, tümüne uygula, 16:9 / 4:3
  (içerik orantılı küçülüp ortalanır).
- **Slayt Gösterisi** (F5 baştan, Shift+F5 bu slayttan): tam ekran; dokunmak ya da sola
  kaydırmak ileri, sağa kaydırmak ya da sol kenara dokunmak geri; oklar, boşluk, PageUp/Down,
  Home/End, Esc. Alttaki çubukta önceki/sonraki, kalem (6 renk; çizimler sunum boyunca slaytta
  kalır, dosyaya yazılmaz), silgi, notlar, sayaç, çıkış. Gizli slaytlar atlanır. İleri önce
  slaytın animasyon adımlarını sırayla oynatır, sonra geçişle sonraki slayta geçer; geri bir
  adım geri alır, önceki slayta bütün adımları oynamış olarak döner. Oynarken dokunmak bitirir.
  Otomatik zamanlamalı slayt her adımdan sonra bekleme süresi dolunca kendiliğinden ilerler.
- **Dosyalar**: PPTX ve ODP aç/kaydet, PDF olarak kaydet (gizli slaytlar hariç). Açarken ana
  slayt ve yerleşim kalıtımı (yer tutucu konumları, metin stilleri, arka plan), tema renkleri
  (lumMod/lumOff/tint/shade) ve yazı tipleri, şekil stilleri, gruplar, kırpılmış resimler,
  tablolar (tablo stili, kenarlıklar, birleştirilmiş hücreler), dikey yazı, grafikler (sütun/çubuk/çizgi/pasta;
  PPTX'te c:chart + gömülü XLSX, ODP'de nesne alt belgesi), konuşmacı notları, slayt geçişleri,
  otomatik ilerleme süresi ve giriş/vurgu/çıkış animasyonları (başlama, gecikme, süre)
  çözülür; ana slaytın süsleri (logo, çizgi) slayta katılır. Öbür geçiş/animasyon türleri en
  yakınına (Solma/Nabız), alan/dağılım gibi grafikler sütuna çevrilir; yol animasyonları düşer. SmartArt, EMF/WMF/SVG resim gri kutu olarak görünür,
  açarken ve kaydederken bildirilir (kaydedince düşer). Şekiller ODP'ye kendi yollarıyla yazılır.

## Ajanda

Açılış ekranındaki **Ajanda** kartından, sekme satırındaki ajanda düğmesinden ya da
`yazit --ajanda` ile açılır.

- Ay görünümü (kayıtlı günlerde nokta), günün kayıtları ve **Yaklaşan** 30 gün.
- Kayıt: başlık, gün, isteğe bağlı başlangıç/bitiş saati (`9`, `930`, `09:30`), not,
  yineleme (her gün, hafta içi, her hafta, her ay, her yıl), hatırlatma. Ayın 31'i gibi her
  ayda olmayan güne düşen yineleme o ay atlanır.
- Yinelenen kayıtta "yapıldı" işareti yalnız o güne aittir; silerken yalnız bu gün, bu gün
  ve sonrası ya da hepsi seçilir. Düzenleme bütün yinelemeleri değiştirir.
- **Hatırlatma yalnız Yazıt açıkken** çıkar; kapalıyken geçenler (en çok 24 saatlik) açılışta
  gösterilir. Sunum oynarken bekler. Yazıt önde değilse masaüstü bildirimi de gönderilir.
- **Belge yap**: görünen ayı (ya da yaklaşanları) tablo olarak yeni metin belgesine döker;
  oradan yazdırılır ya da kaydedilir.
- Kayıtlar `~/.local/share/yazit/ajanda.ics` dosyasındadır (standart iCalendar, yalnız
  kullanıcı okur; şifreli değildir). Dışarıdan eklenen ve gösterilemeyen kayıtlar (UTC/saat
  dilimli, birden çok gün süren, karmaşık yinelemeli) silinmez, dosyada olduğu gibi kalır.

## Yapay Zekâ

Her bölümün şeridinde **Yapay Zekâ** sekmesi vardır.

- **Dikte:** konuşma bu bilgisayarda yazıya çevrilir (whisper.cpp; ses hiçbir yere
  gönderilmez). Yazı imlece, düzenlenen hücreye, seçili yazı kutusuna (yoksa
  konuşmacı notlarına), açık giriş penceresine ya da soru kutusuna gider. Ses modeli
  Ayarlar'dan bir kez indirilir (Hızlı 59 MB, **Dengeli 190 MB**, En iyi 574 MB;
  SHA-256 ile doğrulanır) ve `~/.local/share/yazit/whisper/` altında durur;
  `/usr/share/yazit/whisper/` altındaki modeller de kullanılır. Kayıt için
  `pw-record`, `parecord` ya da `arecord`; işlemcide AVX2 gerekir.
- **Metin:** Özetle, Düzelt, Sadeleştir, Genişlet, Resmî dil, Çevir, Devam et, İstek yaz
  (seçime; seçim yoksa imlecin paragrafına, Özetle'de bütün belgeye). Sonuç
  pencerede düzeltilebilir; Değiştir / Altına ekle / Kopyala. **Sunuya dönüştür**
  belgeden sunu taslağı çıkarır.
- **Hesap Tablosu:** Formül yaz: "B, C ve D'nin ortalaması 50 ve üstüyse Geçti" gibi
  bir cümleden etkin hücreye formül (Yazıt'ın formül çözümleyicisiyle doğrulanır).
- **Sunum:** Konudan sunu (konu + slayt sayısı → maddeli, konuşmacı notlu, geçişli sunu;
  etkin sekme boşsa onda, değilse yeni sekmede açılır), Not yaz (etkin slayta konuşmacı notu).
- **Sor:** sağda açılan panelde açık belge, tablo ya da sunu hakkında sohbet; yanıt
  "Belgeye ekle" ile eklenir.

Sağlayıcılar (Ayarlar): **Ollama** (yerel, ör. `ollama pull qwen3:8b`), **Okul
sunucusu** (yzsunucu; adres `TAHTA_YZSUNUCU`, `/etc/tahta/yzsunucu` ya da
`http://yzsunucu.local:8790`), **OpenAI uyumlu** (OpenAI, Gemini, Groq, DeepSeek,
OpenRouter, Mistral, LM Studio hazır adresleri) ve **Claude**. Ayarlar
`~/.config/yazit/ayarlar` (`yz-*`), API anahtarları `~/.config/yazit/yz-anahtar-*`
(0600) dosyalarındadır. Bulut sağlayıcıya ilk gönderimde KVKK uyarısı ve onay
istenir; şeritte yerel/bulut durumu her zaman görünür. Qwen3 gibi düşünen
modellerin `<think>` bölümü süzülür. Sistem sertifika deposu kullanılır (MEB ağı).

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
- Sunum: yol animasyonları, ses/görüntü, WordArt (yazıyı yola dizme), degrade dolgu (iki ucun
  ortalaması), parolalı PPTX henüz yok; tek yazı kutusunda harf harf biçim verilemez (biçim
  bütün kutuya); canlanan nesne animasyon süresince öbür nesnelerin üstünde çizilir.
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
cargo deb      # target/debian/yazit_0.1.0-26_amd64.deb
```

Lisans: GPL-3.0-or-later.
