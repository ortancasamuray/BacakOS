# Terazi Büyücüsü: tasarım

Dokunmatik tahtalar (1920×1080 / 4K) için iki kişilik, bölünmüş ekran
birinci dereceden denklem oyunu. Her oyuncunun kendi iki kefeli terazisi
vardır; her iki kefeye aynı işlemi uygulayan düğmelerle `x` kutusu sol kefede
yalnız bırakılır. Süre (90 ya da 120 sn) bitince en çok denklemi çözen kazanır.

Altyapı Uzay Gemisi / Pizza Ustası ile aynıdır: `winit` + `softbuffer` +
`tiny-skia` + `fontdue` (CPU'da çizim, GPU sürücüsü gerekmez), ses `rodio`.
Harici oyun motoru yoktur.

## Ekran yerleşimi

Ekran dikey olarak ikiye bölünür: sol yarı 1. oyuncu (kobalt `#0077FF`), sağ
yarı 2. oyuncu (mercan `#FF5722`); zemin koyu arduvaz `#1E293B`, terazi
pirinç/altın `#FFD600`. `x` kutuları oyuncunun koyu renginde, `1` taşları
açık renginde; negatif sabitler pembe **balonlardır** (her biri −1 çeker).

| Bölge | y | İçerik |
|---|---|---|
| Üst bar (%15) | 0–162 | puan + çözülen sayısı, denklem kartı (şu anki hâli büyük; üstte "DENKLEM 3 · 2 adım · başta: 2x + 3 = 11"); ortada ortak süre ve MENÜ (iki dokunuş). 2. oyuncuda aynalı |
| Orta alan (%55) | 162–756 | iki kefeli terazi; kefelerin ön yüzünde o kefenin cebirsel yazısı (`2x + 3`, `11`), dayanakta denge ibresi; iletiler alt kenarda |
| Alt alan (%30) | 756–1080 | işlem paneli, 172×136 px düğmeler: `−1 −2 −3 −x ↺BAŞA DÖN` / `+1 +2 +3 ÷2 ÷3` |

Terazi "Roberval" tipidir: kefeler kol uçlarındaki dikmelerin üstünde durur,
kol eğilince yatay kalarak iner/çıkar; ağırlıklar kefenin üstüne yığılır
(`x` kutuları altta 4'lü sıralar, taşlar üstte 8'li sıralar, balonlar en üstte
iple bağlı).

## Durum makinesi

```text
 Menu ──mod seç──► Countdown (3-2-1) ──► Balancing (90/120 sn) ──► MatchOver ── TEKRAR OYNA / ANA MENÜ
  ▲                                        │   ▲
  │                                        ▼   │ 1,3 sn sonra yeni denklem
  │                         (oyuncu başına) SolvedEffect
  └────────────── MENÜ (iki dokunuş) / Esc ┘
```

`Balancing` maçın ortak durumudur; `SolvedEffect` her oyuncunun kendi
evresidir (`game::Phase`): biri kristal patlamasını izlerken öbürü kendi
terazisinde çalışmayı sürdürür. İki oyuncuya aynı denklemler aynı sırayla
gelir, herkes kendi hızında ilerler.

## Modüller (`src/`)

| Dosya | Sorumluluk |
|---|---|
| `algebra.rs` | **Cebirsel durum ve hamle doğrulayıcı.** `Side { x, c }` (katsayı, sabit; `i32`), `Equation { left, right }`, `Op` (`Sub(n)`, `Add(n)`, `SubX`, `Div(n)`), `Equation::apply → Result<Equation, Invalid>`, `solved`, `solution`, `hint`, `min_steps` (en kısa yol, BFS); zorluk modları ve denklem üreteci |
| `scale_physics.rs` | Kol eğimi: ağırlık farkından hedef açı (`tanh`, en çok ≈12,6°), sönümlü yay (k = 70, c = 9; bir kez hafifçe salınıp oturur), geçersiz hamlede sarsıntı, denge sınaması |
| `game.rs` | Durum makinesi, `Player` (denklem, adım, puan, kilit, evre, canlandırma, kuyruk), hamle kuralları, dokunma olayları |
| `input.rs` | `window_to_virtual` (gerçek pencere pikseli → 1920×1080, çözünürlükten bağımsız) ve `TouchRouter` (Wayland `touch_id` → oyuncu, indiği yarıya göre) |
| `render.rs` | Yerleşim (`op_buttons(p)`, `reset_button(p)`), terazi, kefeler, ağırlıkların kayma/sönme/düşme canlandırması, kristal etkisi, menü, geri sayım, maç sonu |
| `canvas.rs` | tiny-skia tuvali, yazı, önbellekli arka plan, parça (`sprite`) ve durağan sahne (`layer`) önbelleği |
| `sound.rs` | Program içinde üretilen efektler (tıkırtı, kristal, boing…) + EMA Lightning anonsları (yoksa espeak-ng) |

## Hamle kuralları

Hamleler hep **iki kefeye birden** uygulanır; eşitlik bu yüzden hiç bozulmaz
(`algebra::tests::hamleler_esitligi_korur`).

| Düğme | Etki | Geçersiz olduğu durum |
|---|---|---|
| `−1 −2 −3` | iki kefeden `n` taş çıkar | bir kefede `n` taş yok (balon varsa da: balon taş değildir) |
| `−x` | iki kefeden birer `x` kutusu çıkar | bir kefede `x` kutusu yok |
| `+1 +2 +3` | iki kefeye `n` taş ekler (balonları dengelemek için: `3x − 2 = 10` → `+2` → `3x = 12`) | kefe 24 birimi aşar |
| `÷2 ÷3` | iki kefeyi `n` eşit parçaya böler, birini bırakır | bir kefedeki `x` kutusu, taş ya da balon sayısı `n`'ye bölünmüyor (ör. `2x + 3 = 11` iken `÷2`) |
| `↺ BAŞA DÖN` | denklemi başlangıç hâline döndürür, ceza yok | — |

**Gözle görülen korunum:** geçerli bir hamlede önce sol kefe değişir,
0,22 sn sonra sağ kefe: arada terazi eğilir, sonra yine dengeye gelir.
Çıkan ağırlıklar yükselip söner, eklenenler yukarıdan düşer, kalanlar yeni
yerlerine kayar. Canlandırma sürerken basılan düğme sıraya girer (bir tane).

**Geçersiz hamle:** terazi sarsılır, yarı ekran kırmızı yanıp söner, neden
ve ipucu yazılır ("Sol kefedeki 3 taş 2'ye eşit bölünmez!" / "İpucu: soldaki
3 taşı iki kefeden de çıkar."), "Geçersiz hamle!" anonsu, 1 sn bekleme.

**Çözüm:** sol kefede tek `x`, sağda yalnız taş kalınca `x` kutusu ikiye
ayrılıp patlar, içinden parlak bir kristal ve `x = 4` yükselir; +100 puan,
"2 adımda, en kısa yoldan!" ya da "4 adımda çözdün (en kısası 2 adım)";
1,3 sn sonra yeni denklem.

Sonuç penceresinde kaybedene "daha hızlı", geçersiz hamle yapana "daha
dikkatli" öğüdü, en kısa yoldan çözülen denklem sayısı ve son 3 geçersiz
hamle ("2x + 3 = 11 iken ÷2").

## Zorluk modları

| Mod | Denklemler | En kısa yol |
|---|---|---|
| **Kolay** | `x + a = b`, `ax = b` (a 2/3), bazen `x − a = b` | 1–2 adım |
| **Orta** | `ax + b = c`, `ax − b = c` (a 2–4) | 2–3 adım |
| **Usta** | `ax + b = cx + d` (a > c ≥ 1, a − c 1–3) | 2–5 adım |

Çözüm her zaman pozitif tam sayıdır; katsayı farkları yalnız 2 ve 3'e
bölmeyle sadeleşebilecek biçimde seçilir (`4x = 20` → `÷2`, `÷2`).

## Başarım

Durağan sahne (zemin, büyü çemberi, terazi ayağı, üst bar, işlem paneli)
`Canvas::layer` ile tek yuvalı tam ekran önbellekte tutulur ve yalnız
denklem/puan değişince yeniden çizilir; işlem paneli ayrıca hiç değişmeyen
bir parça olarak saklanır. `x` kutusu ve taşlar önbellekteki parçalardan
kopyalanır. Her karede kol, kefeler, yük, etkiler, süre ve iletiler çizilir.

## Kullanım

```text
terazibuyucu                        tam ekran
TERAZI_PENCERE=1 terazibuyucu       1600×900 pencere
terazibuyucu --onizleme DİZİN       örnek kareleri PNG olarak yazar (TERAZI_OLCUM=1 ile ms/kare)
TERAZI_SESSIZ=1 terazibuyucu        ses aygıtını açmaz
```

Klavye: menüde `1 2 3` mod, `S` süre; `M` ses, `Enter` tekrar oyna, `Esc`
menü/çıkış, `F11` tam ekran.
