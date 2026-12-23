# Küme

Debian tabanlı dokunmatik cihazlar (etkileşimli tahta, tablet, dokunmatik
dizüstü) için uygulama mağazası ve paket yöneticisi. Rust + Slint; APT,
Flatpak ve yerel `.deb` dosyalarıyla çalışır.

```sh
cargo build --release
cargo deb                      # target/debian/kume_0.1.0-2_amd64.deb
kume                           # mağaza
kume --guncellemeler           # doğrudan Kitaplık › Güncellemeler
kume ~/İndirilenler/x.deb      # .deb dosyasının detay sayfası
```

## Ekran akışı

```
 ┌──────── Keşfet ────────┐  ┌── Kategoriler ──┐  ┌──── Ara ────┐  ┌──── Kitaplık ────┐
 │ Günün uygulaması       │  │ İnternet  Medya │  │ [ ara...  ] │  │ Güncellemeler (n)│
 │ Editörün Seçimi  ◀───▶ │  │ Grafik    Ofis  │  │ çipler ◀──▶ │  │ Kurulu  (.deb)   │
 │ Dokunmatik araçlar ◀▶  │  │ Eğitim    Oyun  │  │ sonuçlar    │  │ Kuyruk           │
 │ Eğitim / Sistem ve Ağ  │  │ Geliştirme Sist.│  │             │  │ Geçmiş           │
 └───────────┬────────────┘  └───────┬─────────┘  └──────┬──────┘  └────────┬─────────┘
             └────────── herhangi bir kart ──────────────┴──────────────────┘
                                     ▼
            Detay: simge, kaynak çipi (APT | Flatpak), sürüm, boyut,
            [Kur | Aç | Güncelle | Kaldır], ilerleme, ekran görüntüleri
            (dokununca tam ekran, kaydırarak gezilir), açıklama,
            kurulum özeti (indirme, disk, ek paketler), izinler
```

- Gezinti çubuğu her ekranda altta; geniş ekranda düğmeler ortada toplanır.
  Detay sayfası sağdan kayar; alttaki Geri düğmesi ya da sol kenardan
  sağa kaydırma ile kapanır.
- Bütün dokunma hedefleri en az 48×48 px; hover, sağ tık ya da pencere
  kenarı gerektiren bir şey yok. Raflar ve çipler yatay kaydırılır.
- Arama çubuğu 56 px yüksekliğinde, 19 px yazı: ekran klavyesiyle rahat.
  Türkçe harfler ve aksanlar katlanır ("isik" → "Işık").
- Kaldırma ve paket kaldıran kurulumlar alttan çıkan onay sayfası ister.

## Mimari

```
            arayüz iş parçacığı (Slint)                 arka plan
 ┌──────────────────────────────────────────┐
 │ main.rs  Durum: Katalog, modeller, işler │──▶ Katalog::yukle (≈0,5 sn)
 │          ile(|d| …) ile tek giriş         │──▶ apt-get -s (plan, güncellemeler)
 │ medya.rs simge/ekran görüntüsü önbelleği  │──▶ 4 indirici (~/.cache/kume/medya)
 └──────────────┬───────────────────────────┘
                │ Is { Hedef::Apt(Komut) | Hedef::Flatpak(args) }
                ▼
 ┌──────────────────────────────┐  stdin: KUR gimp     ┌─────────────────────────┐
 │ kuyruk.rs (tek iş parçacığı) │─────────────────────▶│ pkexec kume-yardimci    │
 │ sıralı işler, hız ölçümü     │◀─────────────────────│ (kök) apt-get           │
 └──────────────────────────────┘  stdout: ASAMA indir │  -o APT::Status-Fd=3    │
                │                          42.5 …       └─────────────────────────┘
                └── flatpak install/uninstall/update (kullanıcı; flatpak kendi Polkit'i)
```

`src/lib.rs` arayüzden bağımsızdır:

| Modül | Görev |
|---|---|
| `deb822` | `Packages` listeleri ve `/var/lib/dpkg/status` |
| `appstream` | DEP-11 YAML (bağımlılıksız küçük ayrıştırıcı) ve Flatpak `appstream.xml` |
| `katalog` | Uygulamalar + paketler + kurulu durum; APT/Flatpak kayıtlarını birleştirme, kategoriler, puanlı arama |
| `apt` | Yetkisiz simülasyon (`apt-get -s`), aday sürüm, güncellemeler, `/proc/locks` ile kilit sahibi, hata metinleri |
| `koruma` | Essential/required paketlerin kaldırılmasını engeller; masaüstü ve paket sistemi paketleri için onay ister |
| `protokol` | Arayüz ↔ yardımcı satır protokolü, `Status-Fd` satırlarının aşamalara çevrilmesi |
| `kuyruk` | Arka plan işçisi; yardımcıyı kuyruk boyunca açık tutar (tek parola), boşalınca kapatır |
| `flatpak` | Kurulu uygulamalar, güncellemeler, izin özeti, boyutlar |
| `gecmis` | `~/.local/share/kume/gecmis.jsonl` |

### Güvenlik

- Arayüz hiçbir zaman kök olarak çalışmaz. Yalnız `kume-yardimci`
  `pkexec` ile yükseltilir. Depo işlemleri `org.bacakos.kume.yonet`
  (`auth_admin_keep`) ile; imzasız yerel `.deb` ise ayrı bir yardımcı
  süreçte `kume-yardimci --yerel` olarak `org.bacakos.kume.yerel`
  (`auth_admin`, yetki tutulmaz) ile kurulur: `--yerel` kipi tek bir `DEB`
  komutu işleyip çıkar, olağan kip `DEB` komutunu reddeder. Böylece tutulan
  yetkiyle aynı oturumdaki başka bir süreç kök olarak paket kuramaz.
- Arayüz `PR_SET_DUMPABLE` ile kendini korur: aynı kullanıcının başka
  süreçleri `/proc/<pid>/fd` üzerinden yardımcının stdin borusunu açamaz.
- Yardımcı yalnız `apt-get`'i sabit seçeneklerle çağırır. Paket adları
  Debian kurallarına göre doğrulanır (`-o …` gibi seçenek sokulamaz), `.deb`
  yolu mutlak, var olan bir dosya olmalı ve denetim karakteri içermemeli.
- Flatpak izin özeti varsayılan olarak reddeder: tanınmayan her izin
  olduğu gibi gösterilir, korumalı alanı aşabilecekler (oturum/sistem veri
  yolu, ev dizinine ya da ayar dosyalarına yazma, geliştirici kipi…)
  "Dikkat" ile işaretlenir. İzinler okunamazsa kurulum yapılmaz; raftaki
  Kur düğmesi Flatpak için önce detay sayfasını açar. `flatpak update -y`
  yeni izinleri sessizce kabul ettiğinden, izni artan güncellemeler için
  önce onay istenir.
- Her işten önce yardımcı planı yeniden simüle eder: temel paketleri
  kaldıracak plan hiçbir koşulda çalışmaz, korunan paketler için arayüzden
  açık onay (`KALDIR!`) gerekir. Arayüz aynı denetimi kuyruğa almadan önce
  de yapar ve kullanıcıya gösterir.
- dpkg kilidi tutuluyorsa yardımcı en çok 3 dakika bekler ve hangi sürecin
  tuttuğunu bildirir.

### İlerleme

`apt-get -o APT::Status-Fd=3`: `dlstatus` indirme yüzdesi, `pmstatus`
satırları "Paketler açılıyor / Yapılandırılıyor / Kaldırılıyor" aşamaları.
İndirme hızı, simülasyondaki paket boylarının toplamı ve yüzde değişiminden
hesaplanır.

### Editör seçimleri

`/usr/share/kume/secimler.json` (kullanıcı için `~/.config/kume/secimler.json`):
`editor`, `dokunmatik`, `egitim` listeleri; AppStream kimliği ya da paket adı.

`depo`: AppStream verisi yayımlamayan depolar (Anadolu Panteri) için raf başlığı
ve uygulama listesi (`paket`, `ad`, `kategori`, `ozet`, `simge`, `masaustu`,
`anahtarlar`). Listede olup depoda bulunan paketler uygulama kartı olarak
Keşfet rafında, kategorilerde ve aramada görünür; listede olmayanlar yalnız
"Tüm paketler" çipiyle bulunur. Kurulu olmayan uygulamanın simgesi diskte
olmadığından baş harfiyle gösterilir.

## Geliştirme

```sh
# Yetkisiz deneme kipi: yardımcı apt-get -s planından sahte ilerleme üretir.
KUME_DENEME=1 KUME_YARDIMCI=$PWD/target/release/kume-yardimci ./target/release/kume
cargo test
```

`appstream` paketi Küme'nin bağımlılığıdır. Yine de AppStream verisi yoksa
Keşfet bir uyarı ve düğme gösterir: paket eksikse kurup listeyi yeniler, paket
kuruluysa yalnız listeyi yeniler. Arama "Tüm paketler" çipiyle yine çalışır. Debian medya sunucusu
yeniden üretilip yerel DEP-11 verisindeki adresler eskidiğinde, simge ve ekran
görüntüleri sunucunun dizin listesinden güncel karma ve en yakın boyla bulunur.
