# Pizza / İksir Ustası: tasarım

Dokunmatik tahtalar (1920×1080 / 4K) için iki kişilik, bölünmüş ekran kesirler
oyunu. Her oyuncunun kendi tezgahı vardır: müşteri siparişindeki kesri
(`3/4 pizza`, `1/3 + 1/6 iksir`) tepsisinde paydayı seçip dilimleri doldurarak
hazırlar ve **SERVİS ET!** der. Süre (90 ya da 120 sn) bitince en çok puanı
olan kazanır.

Altyapı Çarpım Dövüşü / Alan Savunması ile aynıdır: `winit` + `softbuffer`
+ `tiny-skia` + `fontdue` (CPU'da çizim, GPU sürücüsü gerekmez), ses `rodio`.
Harici oyun motoru yoktur; yayın derlemesi ~15 sn sürer.

## Ekran yerleşimi

Ekran dikey olarak ikiye bölünür: sol yarı 1. oyuncu (kobalt `#0077FF`),
sağ yarı 2. oyuncu (mercan `#FF5722`); zemin koyu tezgah `#1E293B`.

| Bölge | y | İçerik |
|---|---|---|
| Üst bar (%15) | 0–162 | puan + seri noktaları / **USTA ŞEF ×1,5**, müşteri sipariş balonu (üst üste kesir); ortada iki yarıya ortak süre. 2. oyuncuda aynalı |
| Tezgah (%60) | 162–810 | solda **TEZGAH** kutusu (hazırlanan kesir, sadesi `= 1/2`, bileşikse `1 tam 1/4`, Orta'da kilitli payda), sağda pizza (daire) ya da iksir (dereceli kap); Usta'da iki tepsi yan yana |
| Araçlar (%25) | 810–1080 | `2'ye` `3'e` `4'e` `6'ya` `8'e` **BÖL**, **TEMİZLE**, **SERVİS ET!** (dış kenarlara yaslı); ortada **MENÜ** (iki dokunuş) |

Kesir rakamları en az 44 px (tezgah kutusu 70 px, süre 76 px), kenarlı yazı:
arka sıralardan okunur.

## Durum makinesi

```text
 Menu ──mod seç──► Countdown (3-2-1, 3 sn) ──► Playing (90/120 sn) ──► TimeUp ── TEKRAR OYNA / ANA MENÜ
  ▲                                              │ MENÜ (iki dokunuş) / Esc
  └──────────────────────────────────────────────┘
```

`Playing` sırasında iki oyuncu tamamen bağımsızdır: her oyuncunun kendi
tepsisi, sipariş sırası, puanı, serisi ve ceza süresi vardır. Sipariş sırası
iki oyuncuda aynıdır (adil yarış) ama herkes kendi hızında ilerler.

## Modüller (`src/`)

| Dosya | Sorumluluk |
|---|---|
| `fractions.rs` | **Kesir denklik motoru.** `Frac { n: u32, d: u32 }`; EBOB/EKOK, sadeleştirme, çapraz çarpımla (`u64`) denklik ve sıralama, toplama, `with_denominator` (genişletme/sadeleştirme, tam bölünmezse `None`), bileşik/tam sayılı gösterim, yanlış serviste gösterilen karşılaştırma (`3/8 < 1/2 (= 4/8)`). Kayan nokta yok |
| `orders.rs` | Zorluk modları, sipariş üretici (`Order { expr, start_d, locked_d }`), örnek çözüm |
| `game.rs` | Durum makinesi, `Tray` (dilimler), `Player` (puan/seri/ceza/vuruşlar), servis kuralları, dokunma olayları |
| `input.rs` | `TouchRouter`: Wayland `touch_id` → oyuncu (indiği yarıya göre, kalkana kadar) |
| `render.rs` | Yerleşim, pizza/iksir çizimi, dokunulan dilimi bulma (`tray_hit`), menü, geri sayım, süre sonu |
| `canvas.rs` | tiny-skia tuvali, yazı, önbellekli arka plan, pencereye ölçekleme |
| `sound.rs` | Program içinde üretilen efektler + EMA Lightning anonsları (yoksa espeak-ng) |

## Çoklu dokunma

Her parmak indiği yarının oyuncusuna bağlanır (`input::TouchRouter`); boyama
vuruşu (`game::Stroke`) parmak kimliğine bağlıdır, oyuncular arasında ortak
kilit yoktur. Bir oyuncu birden çok parmakla da boyayabilir. Fare tek parmak
gibi çalışır (dokunmadan 0,8 sn sonra).

## Oynanış

* **Bölme:** `2'ye`…`8'e BÖL` tepsiyi yeniden böler; dolu miktar korunur
  (`3/6` → 8'e böl → `4/8`). Yeni dilimlere tam sığmıyorsa (`1/2` → 3'e)
  tepsi boşaltılır ve nedeni yazılır.
* **Doldurma:** pizzada boş dilimden başlayan vuruş doldurur, dolu dilimden
  başlayan boşaltır; parmak sürüklendikçe geçtiği dilimler aynı olur. İksirde
  sıvı seviyesi parmağın olduğu dereceye gelir; en üst dolu dereceye dokunmak
  onu boşaltır.
* **SERVİS ET!:** hazırlanan değer (tepsilerin toplamı) siparişe denkse
  (`2/4` istendiğinde `4/8` de geçerli) **+100**; tepsi sipariş balonuna uçar,
  yeni sipariş gelir. Değer farklı yazılmışsa (`4/8 = 2/4`) altına yazılır.
* **Usta Şef:** üst üste 3 doğru servis → "USTA ŞEF!" anonsu, puan kutusu
  sarı; sonraki her doğru **×1,5 (150)**. Yanlış servis seriyi sıfırlar.
* **Yanlış servis:** tabak kırmızı yanıp söner ve sallanır, karşılaştırma
  yazılır (`3/8 < 1/2 (= 4/8)`), o oyuncu **1,5 sn** kilitlenir. Tepsi
  korunur, düzeltip yeniden servis edebilir. Rakip etkilenmez.
* Boş tepsi servisi cezasızdır ("Tepsi boş!").
* Süre sonunda: kazanan (ya da berabere), puan, doğru/yanlış, en uzun seri ve
  son 3 hatalı servis ("1/3 istendi → 1/8 yapıldı").

## Zorluk modları (`orders.rs`)

| Mod | Siparişler | Tepsi |
|---|---|---|
| **Kolay** | paydası 2, 3, 4 olan sade kesirler: `1/2 1/3 2/3 1/4 3/4` | bütün (1 dilim) gelir; paydayı öğrenci seçer |
| **Orta** | denk kesirler: çoğunlukla sade kesir + daha çok dilimli tepsi (`1/2` → 4, 6 ya da 8 dilim; genişletme), %30 sade olmayan kesir + az dilimli tepsi (`6/8` → 4 dilim; sadeleştirme) | siparişin paydasından farklı dilimli gelir; **siparişin paydası kilitli** (düğmede asma kilit), denk kesir bulmak zorunlu |
| **Usta** | yarısı toplama (`1/3 + 1/6`, ortak payda 2/3/4/6/8 düğmelerinden biri, toplam ≤ 2; %80 farklı paydalı), yarısı 1–2 arası bileşik kesir (`5/4 3/2 7/6`) | **iki tepsi**; payda ikisinde ortak, değer toplamdır |

Her sipariş için örnek çözümün düğmelerle yapılabildiği ve tepsilere sığdığı
testlerle doğrulanır.

## Tema

Menüden **PİZZA** ya da **İKSİR**: aynı kurallar, farklı görünüm. Pizza:
tabak, hamur kenarı, sos, peynir, pepperoni, koyu dilim çizgileri; boş dilimler
soluk hamur. İksir: mantarlı cam kap, mor sıvı, kabarcıklar, beyaz dereceler.
Müşteri aşçı şapkalı ya da büyücü şapkalıdır.

## Ses

Efektler program içinde üretilir: dilim (tıkırtı), iksir (bloop), bölme
(bıçak), doğru, yanlış, Usta Şef (arpej), geri sayım bip'i, son 5 saniye
bip'i, gong, fanfar. Anonslar EMA Lightning kayıtları (`assets/ses`,
`tools/anons_uret.py`; yoksa espeak-ng): Üç, İki, Bir, Başla!, Usta şef!,
Yanlış kesir!, Süre bitti!, kazanan / Berabere!, övgüler (Çarpım Dövüşü ile
ortak kayıtlar). Övgü her üç doğru serviste bir söylenir; anons kuyruğu dolmaz.

## Kullanım

```text
pizza                       tam ekran
PIZZA_PENCERE=1 pizza       1600×900 pencere
pizza --onizleme DİZİN      örnek kareleri PNG olarak yazar (PIZZA_OLCUM=1 ile ms/kare)
PIZZA_SESSIZ=1 pizza        ses aygıtını açmaz
```

Klavye: menüde `1 2 3` mod, `T` tema, `S` süre; `M` ses, `Enter` tekrar oyna,
`Esc` menü/çıkış, `F11` tam ekran.
