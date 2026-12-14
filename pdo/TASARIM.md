# Pisagor Köprüsü (pdo): tasarım

Dokunmatik tahtalar (1920×1080 / 4K) için iki kişilik, bölünmüş ekran Pisagor
yarışı. Ekran dikey ikiye bölünür: sol yarı **1. oyuncu** (kobalt mavi
`#0077FF`), sağ yarı **2. oyuncu** (mercan `#FF5722`). Her oyuncu kendi arazi
aracını uçurumdan uçuruma geçirmek için dik üçgenin eksik kenarına uyan çelik
kirişi seçer. İki oyuncu **aynı parkuru** (aynı soruları aynı sırayla) koşar ama
birbirini beklemez.

## Ekran yerleşimi (her yarı, 960 piksel)

| Bölge | Yükseklik | İçerik |
|---|---|---|
| Üst bar | %12 (0–130) | oyuncu adı, uçurum ilerlemesi (noktalar + bayrak), süre, KOMBO ×n / TURBO!, "Uçurum 2/5" |
| Sahne | %58 (130–756) | kanyon, iki yaka, dik üçgen; dik kenarlar ölçülü (`a = 6 m`, `b = 8 m`), dik açı işareti, eksik kenar kesikli sarı (`c = ?`) |
| Panel | %30 (756–1080) | 2×2 çelik kiriş kartı (390×136), büyük yazı (`10 m`, `√13 m`) |

Ortadaki dar şerit (x 878–1042) iki oyuncunun ortak düğmeleridir:
**KARE ALANLARI** (ipucu aç/kapa) ve **MENÜ** (iki kez dokunma: "EMİN MİSİN?").

Arka plan `#1E293B` gökyüzü, uzak kanyon siluetleri ve yıldızlar; zemin bir
kez çizilip önbellekte tutulur (`Canvas::background`), kartlar `Canvas::sprite`
ile önbellekten basılır. Menü yalnız değişince çizilir.

## Durum makinesi

```text
 Menu ──mod seç──► Countdown (3 sn: Üç, İki, Bir) ──Başla!──► Racing ──biri bitişe ulaştı──► RaceFinished
  ▲                                                                                            │
  └────────────── ANA MENÜ ◄──────────────────────── TEKRAR OYNA ─► Countdown ◄───────────────┘
```

Yarışta her oyuncunun kendi alt durumu vardır (`game::Phase`):

```text
 Approach (0,7 sn) ──► Choosing ──kiriş──► BridgeTesting
      ▲                   ▲                  │ doğru: kiriş iner, kilitlenir (oyuncu rengi), araç hızlanarak geçer (2,2 sn; turboda ×0,6)
      │                   └── 1,5 sn ceza ◄──┤ kısa: araç kirişe çıkar, boşta kalan uç eğilir, araç kayıp geri çekilir, kiriş düşer
      │                                      │ uzun: iki yakanın arasına sığmaz, ortası yukarı bükülür, kırılır, parçalar kanyona düşer
      └────── sonraki uçurum ◄───────────────┘ (son uçurumdan sonra Done)
```

* Yanlış kart o uçurum için kapanır (kırmızı ×), aynı hata tekrarlanamaz.
* **Turbo:** üst üste 2 uçurum, hatasız ve hızlı (Kolay 8, Orta 10, Usta 12 sn
  içinde) geçilirse egzozdan alev çıkar, geçiş canlandırması %40 kısalır. İlk
  hata turboyu söndürür.
* İlk bitiren kazanır; parkur 5 ya da 7 uçurum (menüde PARKUR düğmesi).
* Sonuç sözleri Çarpım Dövüşü ile aynı kural: kazanan hatasızsa
  **TEBRİKLER!**, hatalıysa **TEBRİKLER! Daha çok çalışmalısın!**, kaybeden
  **Çok çalışmalısın!**. Hiç kiriş seçmeyen "Hiç kiriş seçmedin!" görür.
  Yanlış yapılan uçurumlar "6, 8 → 10" biçiminde tekrar çalış listesinde.

## Modüller

| Dosya | Görev |
|---|---|
| `pythagoras.rs` | `Len` (uzunluk karesiyle saklanır: `10` → 100, `√13` → 13), soru ve çeldirici üretici, parkur |
| `physics.rs` | `V2`, sahne geometrisi (`Geom`), `Outcome` (Fits/Short/Long), geçiş ve çökme canlandırmaları (saf işlevler: `(geometri, t) → Frame`) |
| `input.rs` | `TouchRouter` (parmak → oyuncu yarısı), `Drags` (kartı dokunarak ya da sahneye sürükleyerek seçme) |
| `game.rs` | durum makinesi, kurallar, turbo, ses işaretleri |
| `render.rs` | bölünmüş ekran, kanyon, üçgen, ölçüler, kare alanları, kiriş, araç, kartlar, menü ve sonuç |
| `canvas.rs` | tiny-skia + fontdue çizim yardımcıları, ekrana sığdırma (letterbox) |
| `sound.rs` | efekt üretimi, hazır anons kayıtları, espeak-ng yedeği |

## Soru üretici

Her uzunluk **karesiyle** tutulur; böylece tam sayılar ve kökler kayan nokta
hatası olmadan karşılaştırılır (`outcome` yalnızca `sq` karşılaştırır), ekranda
tam kare olmayanlar `√n` yazılır.

| Mod | Sorular |
|---|---|
| Kolay | 3-4-5, 6-8-10, 9-12-15, 5-12-13, 12-16-20, 15-20-25 (+ yatay/dikey yer değiştirmiş); hep hipotenüs |
| Orta | 8-15-17, 7-24-25, 20-21-29, 12-35-37, 10-24-26, 9-40-41…; %45 **ters soru**: hipotenüs (çapraz destek) ve dikey kenar verilir, yatay tabliye kirişi sorulur |
| Usta | dik kenarlar 1–7, toplam kare tam kare değil (`2, 3 → √13`); %40 ters soru, cevap köklü (`c = 6, b = 4 → √20`) |

Çeldiriciler öğrencilerin sık yaptığı hatalardan, ağırlıklı rastgele seçilir:

* Hipotenüs sorusu: `a + b` (6), `a + b − 1` (3), kareleri çıkarmak `√(b² − a²)`
  (5), kök almayı unutmak `a² + b²` (2), kare almadan kök `√(a + b)` (2), büyük
  kenar + 1 (2), yakın değerler `c ± 1`, `c + 2` ya da `√(c² ± 1)`.
* Ters soru: kareleri toplamak `√(c² + b²)` (6), kenarları çıkarmak `c − b` (5),
  kök almayı unutmak `c² − b²` (3), `c + b`, `c − 1`, yakın değerler.

Dört kiriş iki oyuncuda **aynı** ama ayrı karıştırılmıştır; yan yana duran
öğrenciler birbirinin dokunduğu yeri kopyalayamaz.

```rust
pub fn question(d: Difficulty, rng: &mut fastrand::Rng) -> Question {
    let (kind, a, b, c) = match d {
        Difficulty::Kolay => { let (a, b, c) = EASY[rng.usize(0..EASY.len())];
                               (Kind::Ramp, Len::int(a), Len::int(b), Len::int(c)) }
        Difficulty::Orta  => { /* büyük üçlü, %45 Kind::Deck */ }
        Difficulty::Usta  => { /* a² + b² tam kare olmayana dek dene */ }
    };
    let base = pick_options(kind, a, b, c, rng);   // doğru + 3 ağırlıklı hata
    Question { kind, a, b, c, options: [shuffled(base, rng), shuffled(base, rng)] }
}
```

## Geometri ve canlandırma

Üçgen gerçek oranıyla yarıya sığacak ölçekte çizilir
(`scale = min(460 / a, 330 / b)`), seçilen kiriş **aynı ölçekle** çizilir: kısa
kiriş gerçekten karşı yakaya yetişmez, uzun kiriş gerçekten sığmaz.

* Rampa: alçak yakadan yüksek yakaya eğik kiriş (hipotenüs).
* Tabliye (ters soru): çapraz destek hazır, iki yaka aynı yükseklikte; eksik
  olan yatay tabliye kirişi.

Uzun kirişin bükülmesi: boyu `L` olan kiriş `c` açıklığına zorlanınca iki yarısı
ortadan `h = √((L/2)² − (c/2)²)` kadar yukarı kalkar (görünüm için `0,2 c` ile
sınırlı); sonra ortadan kırılır.

## Kare Alanları ipucu

Dik kenarların dışında küçük, silik kareler: `a² = 36`, `b² = 64`; ters soruda
`a² = ?`, `b² = 81` ve `c² = 225`. Sahnenin sol üstünde `a² + b² = c²`.

## Ses

* Efektler program içinde üretilir: kilitlenme çınlaması, doğru, kısa (yanlış),
  çarpma/kırılma, turbo, bip, gong, zafer.
* Anonslar videolardaki EMA Lightning sesiyle hazır kayıtlardır
  (`/usr/share/pdo/ses/*.wav`): Üç, İki, Bir, Başla!, Kiriş kısa kaldı!, Kiriş
  çok uzun!, Turbo!, Son uçurum!, kazanan, 6 övgü (Çarpım Dövüşü ile ortak).
  Üretim: `tools/anons_uret.py` (bkz. dosya başı). Kayıt yoksa espeak-ng.
* Menüdeki SES düğmesi `~/.config/pdo/sessiz` ile hatırlanır; `PDO_SESSIZ=1`
  ses aygıtını hiç açmaz.

## Klavye (deneme için)

1. oyuncu `Q W A S`, 2. oyuncu `O P K L` (kartlar sırayla sol üst, sağ üst, sol
alt, sağ alt); `H` kare alanları, `M` ses, menüde `1 2 3`, `Enter` tekrar,
`Esc` menü/çıkış, `F11` tam ekran.

## Geliştirme

```sh
PDO_PENCERE=1 cargo run --release          # pencerede
cargo run --release -- --onizleme /tmp/p  # örnek kareler PNG
PDO_OLCUM=1 cargo run --release -- --onizleme /tmp/p   # kare süresi ölçümü
cargo deb --no-build -o ../dist/amd64
```
