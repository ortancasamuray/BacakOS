# Lazer Yansıtma Düellosu (lyd)

BacakOS dokunmatik tahtaları (1920×1080 / 4K) için iki kişilik geometri
oyunu. Sol yarı 1. oyuncunun (mavi), sağ yarı 2. oyuncunun (turuncu).
Oyuncular kendi aynalarını parmaklarıyla döndürüp lazerlerini karşıdaki
kristale yansıtır. Işını kristalde **yarım saniye** tutan turu alır.
5 isabete ilk ulaşan ya da 2 dakika sonunda önde olan kazanır.

## Teknik seçim

İstemde macroquad / bevy / wgpu önerildi; bunların yerine Çarpım
Dövüşü'nde (cto) tahtada denenmiş yapı kullanıldı:

| Katman | Kütüphane | Neden |
|---|---|---|
| Pencere ve girdi | winit 0.30 | Wayland `wl_touch` olaylarını parmak kimliğiyle (`touch_id`) verir; tahtada denendi. macroquad'ın Wayland çoklu dokunma desteği zayıf |
| Çizim | tiny-skia 0.11 + softbuffer 0.4 | CPU'da kenar yumuşatmalı vektör çizim; GPU sürücüsüne bağımlılık yok. Tahtanın Ryzen 3'ünde bir kare yaklaşık 3 ms |
| Yazı | fontdue + DejaVu Sans Bold | Türkçe karakterler, °, θ |
| Ses | rodio (yalnız çalma) | Efektler programda üretilir, anonslar hazır WAV |

Oyun 1920×1080'lik **sanal düzlemde** geçer. Ekran başka boyuttaysa görüntü
en-boy oranı korunarak ölçeklenir (açılar çarpılmasın diye). 4K'da her piksel
2×2 olur. Dokunuşlar aynı dönüşümle sanal düzleme çevrilir.

## Durum makinesi

```mermaid
stateDiagram-v2
    [*] --> Menu
    Menu --> LevelSetup: mod seçildi
    LevelSetup --> Playing: 1,6 sn
    Playing --> TargetHit: ışın rakip kristalde 0,5 sn
    TargetHit --> LevelSetup: 3,2 sn (kimse 5'e ulaşmadı)
    TargetHit --> MatchOver: 5. isabet
    Playing --> MatchOver: 2 dakika doldu
    MatchOver --> LevelSetup: TEKRAR OYNA
    MatchOver --> Menu: ANA MENÜ
    Playing --> Menu: MENÜ (iki dokunuş)
```

* **LevelSetup**: yeni bölüm; "TUR n – Hazır!" ve önerilen yansıma sayısı.
  Aynalar bu sırada döndürülebilir, lazerler kapalıdır.
* **TargetHit**: kıvılcımlar, "2. OYUNCU VURDU!", her aynada
  "gelme 30° = yansıma 30°" özeti.
* Süre yalnız **Playing**'de akar.

## Modüller

| Dosya | Görev |
|---|---|
| `optics.rs` | `V2` vektörü, ışın–doğru parçası kesişimi, ışın–çember, yansıma `r = d − 2(d·n)n`, lazer yolu izleme (en çok 6 yansıma) |
| `level.rs` | Zorluklar, ayna/engel/kristal/top yapıları, **çözülebilir** bölüm üretici |
| `input.rs` | `TouchRouter` (parmak → oyuncu) ve `Grabs` (parmak → ayna, göreli döndürme, açı adımına kilitlenme) |
| `game.rs` | Durum makinesi, puan, süre, kilit süresi, istatistik, ses istekleri (`Cue`) |
| `ui.rs` | Düğmeler, menü, arena, üst gösterge, iletki, açı yardımcısı, kutlama, maç sonu |
| `render.rs` | tiny-skia tuvali, yazı, neon lazer, kesikli çizgi, yay/dilim, ekrana sığdırma |
| `sound.rs` | Efekt sentezi, anons kayıtları (`assets/ses`) ya da espeak-ng yedeği |

## Işın izleme

Işın `o + t·d`, doğru parçası `a + u·e` (`e = b − a`). İki boyutlu çapraz
çarpımla:

```text
t = ((a − o) × e) / (d × e)     u = ((a − o) × d) / (d × e)
```

`t > ε` ve `0 ≤ u ≤ 1` ise kesişim vardır; `d × e = 0` ise paraleldir.
Her adımda aynalar, engel kenarları, kristaller (çember), lazer topları
(çember) ve arena sınırı arasından **en yakın** çarpma seçilir. Aynaysa
normal gelen ışına çevrilir (`n·d < 0`), yön yansıtılır ve iz sürer.
Gelme açısı `acos(−d·n)` olarak kaydedilir; ekrandaki açı yardımcısı bunu
çizer. Aynalar çift yüzlüdür; her iki lazeri de yansıtır (rakibin ışınını
saptırmak bir savunmadır).

## Çoklu dokunma

1. `TouchRouter`: parmak **indiği anda** ekranın yarısına göre oyuncuya
   bağlanır ve kalkana kadar onun kalır (orta çizgiyi geçse de).
2. `Grabs`: parmak, sahibinin boştaki bir aynasının tutma halkasına
   (yarıçap 100 + 20 piksel) indiyse o aynayı tutar. Kayıt parmak kimliğine
   bağlıdır. Ortak kilit yoktur. İki öğrenci, hatta bir öğrencinin iki
   eli aynı anda farklı aynaları döndürebilir.
3. Döndürme **göreli**dir. Parmağın ayna merkezine göre açısı ne kadar
   değişirse ayna o kadar döner. Sonuç zorluğun adımına (15°, 5°, 1°)
   kilitlenir. Merkeze 26 pikselden yakın parmak, açı kararsız olduğu için
   yok sayılır.
4. Aynalar kendi yarısında durur. Halkalar orta çizgiyi geçmez, alt ortadaki
   düğmelere de taşmaz.

## Bölüm üretici

Her oyuncu için:

1. Lazer topu kenarda rastgele bir yüksekliğe konur, yatay ateş eder.
2. Işın doğrultusunda kendi bölgesinde bir nokta seçilir; oraya ayna konur.
3. Çözüm açısı zorluğun adımında seçilir. Yeni yön `2θ − α` olur. Gelme açısı
   12°–75° aralığında tutulur; son yansıma rakip tarafa yönelir.
4. Son doğrultunun rakip kristal sütununu kestiği yere kristal konur.

Ardından şu kurallar uygulanır:

* Yollar başka aynalara, toplara, kristallere değmeyecek; tutma halkaları
  çakışmayacak.
* Orta ve Usta'da önce "kestirme" (ilk aynadan doğrudan hedefe giden) yol bir
  engelle kapatılmaya çalışılır, sonra rastgele engeller eklenir. Engeller
  çözüm yollarına 28 pikselden fazla yaklaşamaz. Hareketli engeller
  salınımlarının her anında denetlenir.
* **Doğrulama**: aynalar çözüm açısına çevrilip iki lazer birkaç farklı
  anda gerçekten izlenir. İkisi de hedefi vurmazsa bölüm atılır.
* Başlangıç açıları çözümden en az 25° uzak seçilir; başlangıçta kimse hedefte
  olmaz.

| Mod | Açı adımı | Yansıma | Engeller | Normal |
|---|---|---|---|---|
| Kolay | 15° | 1 | 2 sabit | düğmeyle |
| Orta | 5° | 2 | 4 sabit (kestirme kapatılır) | düğmeyle |
| Usta | 1° | 2–3 | 3 sabit + 2 hareketli | her zaman |

## Eğitsel öğeler

* Ayna tutulurken çevresinde **canlı iletki**: 5°'lik çentikler, 0/45/90/135/180
  yazıları, taranan açı dilimi ve büyük açı değeri (ör. `75°`).
* **Açı yardımı** düğmesi (alt orta): her yansıma noktasında kesikli yüzey
  normali, gelme ve yansıma yayları ve iki açının değeri. Usta'da hep açık.
  Açıkken aynanın kendi açısı gizlenir; iki tür açı birbirine karışmaz.
* Kutlama ekranında her aynanın "gelme = yansıma" özeti. Maçın ilk
  isabetinde "Gelme açısı, yansıma açısına eşit!" anonsu.
* Maç sonunda isabet, toplam yansıma, isabet başına yansıma ve en hızlı isabet
  gösterilir. Kazanana "TEBRİKLER!", kaybedene "Çok çalışmalısın!" yazılır.

## Ses

Efektler programda üretilir: düğme, açı tıkı, hedefe kilit, isabet, bip, gong,
fanfar. Anonslar `assets/ses/*.wav` dosyalarındadır; Çarpım Dövüşü'ndeki
gibi videolardaki EMA Lightning sesiyle üretilir:

```sh
~/.cache/bacak-video/ema-venv/bin/python tools/anons_uret.py target/release/lyd assets/ses
```

Kayıt yoksa espeak-ng kullanılır. `LYD_SESSIZ=1` sesi hiç açmaz. Menüdeki
SES düğmesinin durumu `~/.config/lyd/sessiz` dosyasında saklanır.

## Çalıştırma

```sh
cargo build --release
LYD_PENCERE=1 target/release/lyd          # pencerede
target/release/lyd --onizleme /tmp/lyd    # örnek kareler (PNG)
LYD_OLCUM=1 target/release/lyd            # saniyede bir kare süresi
cargo deb --no-build -o ../dist/amd64     # paket
```

Klavye (deneme): 1. oyuncu `A`/`D` döndür, `W` sıradaki ayna; 2. oyuncu `←`/`→`
döndür, `↑` sıradaki ayna; `H` açı yardımı, `M` ses, `Esc` menü/çıkış, `F11`
tam ekran, menüde `1 2 3`, maç sonunda `Enter`.
