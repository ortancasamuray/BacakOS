# Alan Savunması / Kale İnşası: tasarım

Dokunmatik tahtalar (1920×1080 / 4K) için iki kişilik, bölünmüş ekran alan ve
çevre oyunu. Üstte iki kale ve ortak görev kartı vardır. Altta her oyuncunun
kendi 12 × 8 birim kareli inşa ızgarası bulunur. Görevdeki şekli doğru çizip ilk
ateşleyen, rakip kaleye taş fırlatır. Canı (100) ilk sıfırlanan kale kaybeder.

## Ekran yerleşimi

| Bölge | Konum | İçerik |
|---|---|---|
| Savaş şeridi | üst %25 (0–270) | solda mavi kale + can barı, sağda turuncu kale + can barı, ortada **ortak görev kartı** (görev no, mod, kalan süre, KRİTİK +10 etiketi) |
| İnşa alanı | alt %75 (270–1080) | her yarıda canlı sayaç satırı, 12 × 8 ızgara (hücre 72 px), **TEMİZLE**, **ARAÇ**, **İNŞA ET / ATEŞLE!** (dış kenarlara yaslı); altta ortada **MENÜ** (iki dokunuş) |

Görünüm: koyu arduvaz zemin `#1E293B`, ızgara çizgileri `#475569` (her 4
hücrede kalın), 1. oyuncu kobalt `#0077FF`, 2. oyuncu mercan `#FF5722`; dolu
hücreler kabartma blok, kaleler taş, bayraklı, hasar aldıkça kısalır, çatlar,
duman çıkar. Zemin ve ızgara bir kez çizilip önbellekte tutulur.

## Durum makinesi

```text
 Menu ──mod seç──► TaskIntro (1,8 sn; süre dolduysa +2,4 sn örnek çözüm) ──► Building
                       ▲                                                       │ doğru şekil + ATEŞLE (ilk bitiren)
                       │                                                       ▼
                       ├──── yeni görev ◄──── AttackAnimation (2,6 sn: kule yükselir, taş uçar, kale hasar alır)
                       │                                                       │ rakip kalenin canı 0
                       └── görev süresi doldu (Kolay 60, Orta 75, Usta 90 sn)  ▼
                                                                          MatchOver ── TEKRAR OYNA / ANA MENÜ
```

`Building` sırasında iki oyuncu birbirinden bağımsızdır: her parmak indiği
yarının oyuncusuna bağlanır (`input::TouchRouter`), çizim vuruşu parmak
kimliğine bağlıdır (`game::Stroke`), ortak kilit yoktur.

## Oynanış

* **Araçlar:**
  * *Dikdörtgen:* parmak bir hücreden diğerine sürüklenince dikdörtgen anında
    taranır; kenar uzunlukları kenarların üstünde canlı yazılır (`6`, `4`).
  * *Serbest:* boş hücreden başlayan vuruş boyar, dolu hücreden başlayan siler;
    hızlı sürüklemede atlanan hücreler de doldurulur.
  * *Dik üçgen:* parmak bir ızgara köşesine iner (dik açı orada), karşı köşeye
    sürüklenir; dik kenarlar ızgara çizgileri üzerindedir.
* **İNŞA ET / ATEŞLE!:** şekil denetlenir.
  * Doğru ve ilk: şekil 3B kuleye dönüşür, taş kavis çizerek rakip kaleye
    uçar: **25 hasar**. Eniyileme görevi (en kısa çevre / en büyük alan) ya da
    ilk dokunuştan **3 sn** altında ateşleme **+10 kritik**. Sonra yeni görev.
  * Yanlış: neden yazılır ("Çevre 18 br, istenen 14 br", "Şekil kopuk: 2 parça",
    "Bu şekil dikdörtgen değil"…), şekil kırmızı parlayıp yıkılır, ızgara
    **1,5 sn** kilitlenir. Rakip çizmeye devam eder.
  * Boş: "Önce şekil çiz!" (ceza yok).
* Görev süresi dolarsa iki ızgarada örnek çözüm gösterilir, yeni göreve geçilir.
* Sonuç sözleri Çarpım Dövüşü kuralıyla: kazanan hatasızsa **TEBRİKLER!**,
  hatalıysa ek olarak **Daha çok çalışmalısın!**, kaybeden **Çok
  çalışmalısın!**. Yanlış yapılan görevler örnek cevabıyla "Tekrar çalış"
  listesindedir.

## Modlar ve görevler (`tasks.rs`)

| Mod | Görevler |
|---|---|
| Kolay | alanı verilen dikdörtgen (%70; her uygun kenar çifti kabul: 24 = 6×4 = 3×8), alanı verilen kare (%30) |
| Orta | alanı ve çevresi verilen dikdörtgen (%40), alanı verilen **en kısa çevreli** dikdörtgen (%30), çevresi verilen **en büyük alanlı** dikdörtgen (%30) |
| Usta | alanı ve çevresi verilen tek parça, boşluksuz şekil (%65; L, T, basamak…), alanı verilen dik üçgen (%35) |

Her görevle birlikte **örnek çözüm** de üretilir; böylece 12 × 8 ızgarada
çözülebilirliği garantidir (testte her görevin örneği denetleyiciden geçer).
Usta şekilleri ızgarada rastgele büyütülerek (toplu ya da kollu) elde edilir;
çevresi aynı alandaki hiçbir dikdörtgenin çevresine eşit olmayan şekil seçilir,
yani çözüm mutlaka birleşik şekildir.

Canlı sayaç (menüde, öğretmen için) açıkken çizim sırasında alan, çevre ve
parça sayısı (üçgende `6 × 4 ÷ 2 = 12 br²`) görünür; kapalıyken öğrenci kendisi
hesaplar.

## Modüller

| Dosya | Görev |
|---|---|
| `grid.rs` | 12 × 8 `bool` ızgarası; dikdörtgen doldurma, çizgi boyama |
| `geometry_eval.rs` | alan, dış çevre, parça sayısı (BFS), boşluk, dikdörtgenlik; hepsi O(W × H) |
| `tasks.rs` | görev ve örnek çözüm üretimi, şekil denetimi ve hata iletileri |
| `combat.rs` | kale canı, hasar/kritik, mermi yolu (Bezier), kırıntılar, saldırı zaman çizelgesi |
| `input.rs` | `TouchRouter`: parmak → oyuncu yarısı |
| `game.rs` | durum makinesi, araçlar ve vuruşlar, kilit, süre, ses işaretleri |
| `render.rs` | savaş şeridi, kaleler, görev kartı, ızgaralar, 3B kule, menü, maç sonu; ızgara hücre/köşe isabeti |
| `canvas.rs` | tiny-skia + fontdue çizim yardımcıları, `V2`, ekrana sığdırma |
| `sound.rs` | efekt üretimi, hazır anons kayıtları, espeak-ng yedeği |

## Geometri değerlendirme motoru

```rust
pub fn analyze(g: &Grid) -> Analysis {
    // 1) alan ve sınır kutusu: dolu hücreleri say
    // 2) parçalar: her ziyaret edilmemiş dolu hücreden 4-komşulu BFS
    // 3) dış boşluk: ızgarayı bir hücre payla genişlet, (-1,-1)'den boş hücrelerde BFS
    // 4) dış çevre: dolu hücrenin "dış" boş hücreye bakan kenarları
    // 5) boşluk: dışarıdan ulaşılamayan boş hücreler
    // 6) dikdörtgen: alan == sınır kutusu alanı
}
```

Örnek: 6 × 4 dikdörtgen → alan 24, çevre 20; içi boş 3 × 3 halka → alan 8,
dış çevre 12, 1 boşluk hücresi; `##.##` → 2 parça.

## Ses

Efektler program içinde üretilir (dokunma, doğru, yanlış/yıkılma, taş
fırlatma, çarpma, görev başı gong, süre bitti, zafer). Anonslar videolardaki
EMA Lightning sesiyle hazır kayıtlardır (`/usr/share/alansavunmasi/ses`):
Yeni görev!, Kritik vuruş!, Yanlış şekil!, Süre bitti!, Kale yıkıldı!, kazanan
ve 6 övgü (Çarpım Dövüşü ile ortak). Üretim: `tools/anons_uret.py`. Menüdeki SES
düğmesi `~/.config/alansavunmasi/sessiz` ile hatırlanır; `ALAN_SESSIZ=1` ses
aygıtını hiç açmaz.

## Geliştirme

```sh
ALAN_PENCERE=1 cargo run --release            # pencerede (fare tek parmak)
cargo run --release -- --onizleme /tmp/a      # örnek kareler PNG
ALAN_OLCUM=1 cargo run --release -- --onizleme /tmp/a   # kare süresi ölçümü
cargo deb --no-build -o ../dist/amd64
```

Klavye: `C` canlı sayaç, `M` ses, menüde `1 2 3`, `Enter` tekrar oyna, `Esc`
menü/çıkış, `F11` tam ekran.
