# Uzay Gemisi Koordinat Savaşı: tasarım

Dokunmatik tahtalar (1920×1080 / 4K) için iki kişilik, bölünmüş ekran analitik
geometri oyunu. Her oyuncunun kendi radarı (kartezyen koordinat düzlemi)
vardır. Hedef kartındaki noktaya (`HEDEF: (-3, 4)`) dokunulur, nişangah en
yakın tam sayı kesişimine kilitlenir ve gemiden lazer ateşlenir. Süre (90 ya da
120 sn) bitince en çok hedefi imha eden kazanır.

Altyapı Pizza Ustası / Alan Savunması ile aynıdır: `winit` + `softbuffer` +
`tiny-skia` + `fontdue` (CPU'da çizim, GPU sürücüsü gerekmez), ses `rodio`.
Harici oyun motoru yoktur.

## Ekran yerleşimi

Ekran dikey olarak ikiye bölünür: sol yarı 1. oyuncu radarı (kobalt
`#0077FF`), sağ yarı 2. oyuncu radarı (mercan `#FF5722`); zemin derin uzay
laciverti `#0F172A`, ızgara `#334155`, eksenler açık gri `#E2E8F0`.

| Bölge | y | İçerik |
|---|---|---|
| Üst radar paneli (%18) | 0–194 | gemi + puan + isabet sayısı, büyük **Hedef Koordinat Kartı**; ortada iki yarıya ortak süre. 2. oyuncuda aynalı |
| Koordinat düzlemi (%82) | 194–1080 | düzlemler dış kenarlara yaslıdır; altta ortada MENÜ (iki dokunuş). Her düzlemde: tam sayı ızgarası, her kesişimde nokta, okları ve `X`/`Y` etiketleriyle eksenler, eksen sayıları, sarı `0` orijin; Orta/Usta'da soluk bölge numaraları I–IV |

Izgara aralığı Kolay'da 122 px (0…6), Orta/Usta'da 78 px (−5…5); 65"
tahtada parmak ucundan geniştir.

## Durum makinesi

```text
 Menu ──mod seç──► Countdown (3-2-1, 3 sn) ──► Combat (90/120 sn) ──► MatchOver ── TEKRAR OYNA / ANA MENÜ
  ▲                                              │ MENÜ (iki dokunuş) / Esc
  └──────────────────────────────────────────────┘
```

`Combat` sırasında iki oyuncu birbirinden bağımsızdır: kendi radarı, hedef
sırası (iki oyuncuya aynı hedefler, herkes kendi hızında), puanı ve kilidi.

## Modüller (`src/`)

| Dosya | Sorumluluk |
|---|---|
| `cartesian.rs` | **Ekran ↔ koordinat dönüşümü** ve hedef üreteci. `window_to_virtual` (gerçek pencere pikseli → 1920×1080 sanal düzlem, siyah kenar boşlukları dahil), `Plane` (`to_screen`, `to_logical`, `snap`: en yakın tam sayı kesişimi, düzlemin yarım birim dışı `None`). `Task`: nokta, X/Y eksenine ve orijine göre simetri, öteleme; `answer`, kart satırları, ıskalama ipucu |
| `game.rs` | Durum makinesi, `Player` (puan, isabet, ıska, seri, kilit, nişan, atışlar), atış kuralları, dokunma olayları |
| `input.rs` | `TouchRouter`: Wayland `touch_id` → oyuncu (indiği yarıya göre, kalkana kadar) |
| `render.rs` | Yerleşim (`plane(p, mod)`), radar/eksen çizimi, gemi, uçan daire, nişangah, lazer, patlama, menü, geri sayım, maç sonu |
| `canvas.rs` | tiny-skia tuvali, yazı, önbellekli arka plan, tek yuvalı durağan sahne (`layer`) |
| `sound.rs` | Program içinde üretilen efektler + EMA Lightning anonsları (yoksa espeak-ng) |

Dönüşüm zinciri çözünürlükten bağımsızdır: aynı fiziksel dokunuş 1080p, 4K,
1280×1024 ve 1440p'de aynı kesişime düşer (`cartesian::tests::cozunurlukten_bagimsiz`).

## Nişan ve ateş

* Parmak radara inince nişangah en yakın kesişime kilitlenir; o kesişimden
  geçen dikey ve yatay çizgi oyuncu renginde parlar (x'i ve y'yi okumaya
  yardım), sayı yazılmaz.
* Parmak sürüklendikçe nişangah kesişimden kesişime atlar (her atlamada
  tık sesi); **parmak kalkınca lazer ateşlenir**. Kısa dokunuş = anında atış.
  Parmak radarın dışında kalkarsa atış yapılmaz.
* Bir oyuncunun aynı anda tek nişanı olur; ikinci parmağı yok sayılır, rakibi
  hiç etkilenmez.

## Puanlama

* **İsabet:** gizli düşman uçan dairesi görünüp patlar, `+100`, yeşil
  `(x, y)` yazısı, övgü (her üç isabette bir sesli), anında yeni hedef.
* **Iska:** atış noktasında kırmızı ✕ ve `(4, -3)`; altta
  `Atış: (4, -3) — Hatalı!` ve öğretici ipucu (x ile y yer değiştirmiş /
  x doğru, y yanlış / işaretlere dikkat…); radar kırmızı yanıp söner,
  **1 sn kilitli**.
* **Kazanma:** süre sonunda en çok hedef imha eden. Sonuç penceresinde
  kaybedene "daha hızlı", ıskalayana "daha dikkatli" öğüdü ve son 3 hatalı
  atış ("(-3, 4) istendi → (4, -3) vuruldu").

## Zorluk modları

| Mod | Düzlem | Hedefler |
|---|---|---|
| **Kolay** | 0…6 (1. bölge) | `(x, y)`, çoğunlukla iki bileşen de sıfırdan farklı |
| **Orta** | −5…5 (4 bölge) | `(x, y)` dört bölgeye dağılır, %15 eksen üstünde |
| **Usta** | −5…5 | dönüşüm: X eksenine göre simetri, Y eksenine göre simetri, orijine göre simetri, öteleme (`3 birim sola, 4 birim yukarı ötele`). Kaynak nokta radarda soluk işaretle gösterilir, simetri ekseni (ya da orijin) sarı parlar; sonuç her zaman düzlemde ve kaynaktan farklı |

## Başarım

Durağan sahne (zemin, ızgara, panel, kart, kaynak işareti) `Canvas::layer`
ile tek yuvalı tam ekran önbellekte tutulur; yalnız puan/hedef değişince
yeniden çizilir. Her karede yalnız nişangah, lazer, patlama, süre ve iletiler
çizilir.

## Kullanım

```text
uzaygemisi                        tam ekran
UZAY_PENCERE=1 uzaygemisi         1600×900 pencere
uzaygemisi --onizleme DİZİN       örnek kareleri PNG olarak yazar (UZAY_OLCUM=1 ile ms/kare)
UZAY_SESSIZ=1 uzaygemisi          ses aygıtını açmaz
```

Klavye: menüde `1 2 3` mod, `S` süre; `M` ses, `Enter` tekrar oyna, `Esc`
menü/çıkış, `F11` tam ekran.
