# Dövüşçü görselleri: üretim istemleri ve dosya düzeni

Oyun her oyuncu için **10 poz** kullanır. Görseller yoksa geometrik çizim kullanılır.
Yalnız bir kısmı varsa eksik pozların yerine `bekleme` gösterilir.

```
karakter/
  oyuncu1/  bekleme.png hazirlik.png tekme.png yumruk.png blok.png
            darbe.png sersem.png ozel.png zafer.png yorgun.png
  oyuncu2/  (aynı adlar; yoksa oyuncu1 mavisi turuncuya çevrilerek kullanılır)
```

Oyunun aradığı yerler, sırayla:
1. `$CTO_KARAKTER`
2. `~/.local/share/cto/karakter` (tahtada paketsiz denemek için en kolayı)
3. `/usr/share/cto/karakter` (paket)
4. `./assets/karakter`

## Her görsel için kurallar

Oyun görseli otomatik işler ama şu kurallara uyulmalı:

| Kural | Neden |
|---|---|
| Kare görsel (1024×1024), **bütün pozlarda aynı kamera uzaklığı** | Ölçek `bekleme` pozundan bulunur ve hepsine aynı uygulanır |
| Karakter **sağa bakar**, yan profil | 2. oyuncu için oyun aynalar |
| Zemin **düz #00FF00**, desen ve gölge yok | Yeşil zemin otomatik silinir |
| Karakterde **hiç yeşil yok** (kıyafet, göz, aksesuar) | Yeşil pikseller saydamlaşır |
| Ayaklar görselin içinde, altta küçük bir boşluk | Alt kenar = ayak tabanı = zemin çizgisi |
| Efekt **yok**: enerji topu, hız çizgisi, yıldız, kalkan, yazı | Bunları oyun kendisi çizer, canlandırır |
| Yere düşen gölge yok | Gölgeyi oyun çizer |

Aynı karakterin 10 pozda tutarlı kalması için:
- Önce `bekleme` pozunu üretin, sonra onu **referans görsel** olarak verin.
- Varsa aynı tohum (seed) değerini kullanın.
- İstemin "ortak kısım" bölümünü hiç değiştirmeyin, yalnız poz cümlesini değiştirin.

---

## 1. oyuncu: kobalt mavi

**Ortak kısım** (her pozun başına):

```
2D fighting game character sprite, side profile view facing right, semi-realistic athletic anime/arcade art style. A young martial artist wearing a crisp white and cobalt blue (#0077FF) sleeveless karate gi with a black belt and white hand wraps, short dark hair, bare feet. Clean cel-shading, bold dark ink outlines (#0F172A) for high contrast on a large classroom screen, expressive face, kid-friendly Olympic martial arts aesthetic, no blood, no violence. Isolated on a solid flat chroma-key green (#00FF00) background, no green anywhere on the character, no ground shadow, no visual effects, no text. Full body visible from head to bare feet, feet near the bottom edge, same camera distance and scale in every image, consistent lighting. POSE:
```

**Poz cümleleri** (ortak kısmın sonuna ekleyin):

| Dosya | Poz cümlesi |
|---|---|
| `bekleme.png` | `relaxed but ready karate fighting stance, fists up guarding the chin, knees slightly bent, focused confident expression.` |
| `hazirlik.png` | `winding up for a strike, weight shifted onto the back leg, front fist pulled back to the hip, determined expression.` |
| `tekme.png` | `powerful high side kick toward the right, kicking leg fully extended horizontally at chest height, standing on the other leg, arms balanced, energetic expression.` |
| `yumruk.png` | `fast straight punch toward the right, punching arm fully extended at shoulder height, other fist at the hip, lunging forward slightly.` |
| `blok.png` | `defensive block, both forearms raised crossed in front of the face, body leaning back slightly, braced stance.` |
| `darbe.png` | `reacting to being bumped, leaning backward off balance, arms flung out, eyes squeezed shut, comic surprised expression, not hurt.` |
| `sersem.png` | `dizzy and wobbly, swaying, arms hanging loosely, swirly confused eyes, funny cartoon expression.` |
| `ozel.png` | `special move pose, both palms pushed forward together at chest height toward the right, wide strong stance, shouting with determination (no energy ball, the game draws it).` |
| `zafer.png` | `victory celebration, both fists raised high above the head, big happy smile, jumping slightly.` |
| `yorgun.png` | `tired and out of breath, sitting on the floor with legs stretched toward the right, leaning back on one hand, dizzy smile, not injured.` |

## 2. oyuncu: kırmızı turuncu

Ayrı bir karakter, renk ve görünüş olarak 1. oyuncudan kolayca ayırt edilsin.

**Ortak kısım:**

```
2D fighting game character sprite, side profile view facing right, semi-realistic athletic anime/arcade art style. A young martial artist girl with a high ponytail, wearing a crisp white and red-orange (#FF4D1A) sleeveless karate gi with a black belt and white hand wraps, bare feet. Clean cel-shading, bold dark ink outlines (#0F172A) for high contrast on a large classroom screen, expressive face, kid-friendly Olympic martial arts aesthetic, no blood, no violence. Isolated on a solid flat chroma-key green (#00FF00) background, no green anywhere on the character, no ground shadow, no visual effects, no text. Full body visible from head to bare feet, feet near the bottom edge, same camera distance and scale in every image, consistent lighting. POSE:
```

Poz cümleleri 1. oyuncunun tablosundakilerle aynı.

> 2. oyuncu da **sağa bakacak** şekilde üretilmeli; oyun onu aynalayıp sola çevirir.

---

## Tahtada denemek

```sh
mkdir -p ~/.local/share/cto/karakter/oyuncu1
cp *.png ~/.local/share/cto/karakter/oyuncu1/
cto            # günlükte "cto: karakter görselleri ..." satırı çıkar
```

Pencere açmadan sonucu görmek için:
`CTO_KARAKTER=<dizin> cto --onizleme /tmp/kare` komutu 9 örnek kareyi PNG olarak yazar.
