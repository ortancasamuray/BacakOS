# Uzak Yönetim

🌐 **Türkçe** · [English](README.md)

Farklı ağlardaki BacakOS bilgisayarlarını tek bir web panelinden yönetir:

- **Kullanıcı tanımlama:** uzak makinede hesap açar ve aynı anda **Bacak Onay**
  iki adımlı giriş kaydını yapar (QR panelde gösterilir, kişi telefonla okutur).
- **Ekran izleme:** belirlenen aralıkla (30 sn – 1 sa) ekran görüntüsü alır;
  izleme açıkken makinenin ekranında **"İzleniyor"** göstergesi görünür.
- **Kargu olayları:** Kargu'nun istemci kipinde çalıştığı makinelerin güvenlik
  olayları **Kargu** sekmesinde toplanır. Canlı port, cihaz ve karantina
  görünümleri vardır. Makinenin yerel ayarı izin veriyorsa süreç sonlandırma,
  cihaz engelleme ve karantina gibi eylemler de yapılabilir.
- **Denetim kaydı:** kim, ne zaman, hangi makinede ne yaptı.

```
 Yönetici (tarayıcı)                      Merkez sunucu                       BacakOS makineleri
 ┌──────────────────┐  HTTPS :8443   ┌───────────────────────┐   mTLS :8444  ┌──────────────────────┐
 │ Web paneli       │───────────────►│ uzakyonetim-sunucu    │◄──────────────│ uzakyonetim-ajan     │
 │ parola +         │                │  özel CA, SQLite,     │  ajan DIŞARI  │ (root servis)        │
 │ Bacak Onay kodu  │                │  denetim, ekranlar    │  bağlanır     │  hesap · Bacak Onay  │
 └──────────────────┘                └───────────────────────┘  (NAT sorun   │  · ekran (grim)      │
                                                                  değil)      └──────────────────────┘
```

Ajanlar sunucuya **dışarı doğru** bağlandığı için makinelerin bulunduğu ağlarda
port açmak gerekmez; yalnızca sunucunun 8444 (ajan) ve 8443 (panel) portları
erişilebilir olmalıdır.

## Yetkisiz kullanıma karşı

| Tehdit | Önlem |
|---|---|
| Sahte makinenin filoya katılması | Yalnızca panelin ürettiği **tek kullanımlık, süreli katılım koduyla** kayıt. Ajan anahtarını kendisi üretir; sunucu yalnızca CSR'ın açık anahtarını alır, sertifikanın tüm alanlarını (CN = makine kimliği, yalnız `clientAuth`, CA değil) kendisi belirler. Jetonun yalnızca SHA-256'sı saklanır. |
| Sahte sunucu / araya girme (MITM) | Katılım kodu sunucu CA'sının SHA-256 parmak izini taşır; ajan **ilk bağlantıda bile** yalnızca bu CA'ya güvenir. Sonrasında karşılıklı TLS (mTLS). |
| Panele yetkisiz giriş | Argon2id parola **ve** zorunlu Bacak Onay kodu (tekrar kullanılamaz). IP ve kullanıcı başına 5 hatada 15 dk kilit. Unutulan parola yalnızca Bacak Onay koduyla yenilenir ("Parolamı unuttum"): bu yol sadece yeni parola belirletir ve eski oturumları kapatır, 3 hatada 15 dk kilit. Sunucu tarafı oturum (30 dk hareketsizlik / 8 sa üst sınır), `HttpOnly; Secure; SameSite=Strict` çerez, her değiştirici istekte CSRF jetonu, sıkı CSP. |
| Sunucunun ele geçirilmesi | Ajan **keyfi komut çalıştırmaz**; yalnızca sabit işlemler: kullanıcı listele, hesap aç (asla `sudo` grubuna değil), hesap sil (yönetici ve sistem hesapları asla; ev dizini de silinir), Bacak Onay başlat/onayla/kaldır (yöneticilerin kaydına asla dokunmaz — sunucu QR'ı gördüğü için aksi halde bir yöneticinin ikinci adımını kendi bildiği bir anahtarla değiştirebilirdi), ekran al. Kayıt öncesi bağlantıda ilk çerçeve 64 KiB ile sınırlı. Her makinede `/etc/uzakyonetim/politika.toml` bu işlemleri tek tek kapatabilir. |
| Gizli anahtarların sızması | Bacak Onay anahtarı **ajanda** üretilir, QR panelde bir kez gösterilir, sunucuda saklanmaz; telefon doğru kodu gönderene kadar etkinleşmez. Parolalar `chpasswd`'ye stdin'den verilir (argv'de görünmez). |
| Kargu verisinin izinsiz toplanması | Kargu varsayılan olarak **bağımsız** çalışır ve olaylar makineden çıkmaz. Olayları ajan ancak makinenin yerel yöneticisi `calisma_kipi = istemci` seçtiğinde iletebilir. Bunu kargud denetler: `uzak_abone` bağımsız kipte reddedilir. Sunucunun isteyebileceği eylemler sabit bir listededir. Hangilerinin yapılacağına makinedeki `uzak_eylem` ayarına göre kargud karar verir. Sunucu da yalnız istemci kipini bildiren makinenin olaylarını saklar; olaylar 30 gün tutulur ve makine filodan çıkınca silinir. |
| Ele geçen/çalınan makine | Panelden **"Filodan çıkar"**: sertifika iptal edilir, açık bağlantı o anda kapatılır (gelen ekran görüntüleri de durur), bir daha bağlanamaz. |
| Gizli izleme | İzleme açıkken ekranda "İzleniyor" göstergesi (compositor çizer, ajan durunca systemd göstergeyi kaldırır). Göstergenin kendisi ekran görüntüsünde de görünür. Panelden **anlık** istenen görüntü de sessiz değildir: ajan önce göstergeyi açar, belirmesini bekler, sonra görüntüyü alır ve gösterge 1 dakika daha kalır. İzleme kapalıyken ajanın kendiliğinden gönderdiği görüntüleri sunucu atar. |

Sunucu ayrı `uzakyonetim` sistem kullanıcısıyla, `ProtectSystem=strict`,
boş yetki kümesi ve sistem çağrısı filtresiyle çalışır.

## Bileşenler

```
crates/uzy-proto/    ajan ↔ sunucu protokolü (uzunluk önekli JSON çerçeveler)
crates/uzy-sunucu/   web paneli (axum, HTTPS) + ajan kapısı (rustls mTLS), CA (rcgen),
                     SQLite, oturum/CSRF, denetim; uçtan uca TLS güvenlik testleri
crates/uzy-ajan/     kayıt, mTLS oturumu, hesap/Bacak Onay işlemleri (bacakonay-core),
                     grim ile ekran görüntüsü, izleme göstergesi
web/                 panel arayüzü (çerçevesiz JS, CSP uyumlu)
paket/               systemd servisleri, politika dosyası, deb betikleri
```

"İzleniyor" göstergesi `bacak-compositor` içindedir
(`/run/uzakyonetim/izleniyor` dosyası varken sağ üstte çizilir).

## Kurulum

### 1. Sunucu (internetten ya da tüm ağlardan erişilebilir bir Debian/BacakOS makinesi)

```sh
sudo apt install uzakyonetim-sunucu
```

Paket CA'yı, sertifikaları ve veritabanını kendisi oluşturur (ajan adresleri:
varsayılan yolun IP'si, diğer IPv4'ler ve makine adı), servisi başlatır ve tek
kullanımlık bir bağlantı yazar: `https://<ip>:8443/#kurulum=<jeton>`. Bu
bağlantıyı tarayıcıda açıp ilk yöneticiyi oluşturun (parola + Bacak Onay QR);
bir yönetici oluşunca bağlantı geçersizleşir. Kaybettiyseniz: `sudo cat
/var/lib/uzakyonetim-sunucu/kurulum-jetonu`. Başka yöneticiler: panel →
**Ayarlar → Yöneticiler** (herkes kendi QR'ını okutur) ya da `sudo -u
uzakyonetim uzakyonetim-sunucu yonetici-ekle <ad>`. Farklı adresler için
paketi `purge` edip `sudo -u uzakyonetim uzakyonetim-sunucu kurulum --adres …`
komutunu elle çalıştırın.

`--adres`: ajanların sunucuya ulaşacağı alan adı/IP'ler (sertifikaya yazılır;
ilki katılım kodlarında kullanılır). Güvenlik duvarında 8443/tcp (panel) ve
8444/tcp (ajan) açılmalı. Panel varsayılan olarak sunucunun kendi CA'sıyla
imzalı sertifika kullanır (tarayıcı uyarı verir; `ca.crt`'yi tarayıcıya
ekleyebilirsiniz). Genel geçer bir sertifika (ör. Let's Encrypt) için
`/var/lib/uzakyonetim-sunucu/ayar.json` içinde `panel_sertifika` /
`panel_anahtar` yollarını verin — ajanlar bundan etkilenmez, özel CA'yı kullanır.

### 2. Her BacakOS makinesi

1. Panel → **+ Makine ekle** → komutu kopyalayın (tek kullanımlık, 60 dk geçerli).
2. Makinede:
   ```sh
   sudo apt install uzakyonetim-ajan     # bacakonay ve grim'i de çeker
   sudo uzakyonetim-ajan kaydol uzy1.eyJ…                    # panelden kopyalanan komut
   sudo systemctl enable --now uzakyonetim-ajan
   ```
3. Makine panelde çevrimiçi görünür.

İsterseniz kayıttan önce `/etc/uzakyonetim/politika.toml`'da işlemleri kapatın.

### 3. Kullanım

- **Ayarlar → Ekran izleme** aralığını seçin (varsayılan 1 dk; "Kapalı" göstergeyi de kaldırır).
- Makine kartına tıklayın: canlı/geçmiş ekranlar, kullanıcılar, **Yeni hesap**.
- "Bacak Onay iki adımlı girişi kur" işaretliyse hesap açılınca QR çıkar; kişi
  telefonunda Bacak Onay → **QR tara** ile okutur, uygulamadaki kodu panele
  girersiniz → kayıt etkinleşir. Kişi artık Turan giriş ekranında parolasından
  sonra kodu girer.

- **Kargu** sekmesi: tüm makinelerin olayları, önem süzgeci. Bir olaya
  tıklanınca açıklama, önerilen adımlar ve ham veri görünür. Makine kartındaki
  **Kargu** düğmesi o makinenin canlı durumunu, portlarını, cihazlarını ve
  karantinasını gösterir. Makinede Kargu'yu istemci kipine almak için yerel
  yönetici Kargu paneli → Ayarlar → **Olayları Uzak Yönetim sunucusuna gönder**'i
  açar (ya da `sudo kargu politika kip istemci` komutunu çalıştırır).

## Derleme ve test

```sh
cargo test        # protokol, oturum/limit, jeton, gerçek TLS ile kayıt/mTLS/iptal/MITM testleri
cargo build --release
cargo deb --no-build -p uzy-sunucu -o target/debian
cargo deb --no-build -p uzy-ajan   -o target/debian
```

## Bilinen sınırlar

- Ekran görüntüsü ajanın bağlı olduğu andaki seat0 oturumundan (ya da giriş
  ekranından) alınır; çoklu monitörde tüm çıkışlar tek görüntüde birleşir.
- Yönetici TOTP anahtarları sunucu veritabanında (0600, yalnızca `uzakyonetim`
  kullanıcısı) düz saklanır; sunucu diskini şifreleyin.
- Sertifika yenileme/rotasyon yok (ajan sertifikası 5 yıl); makine yeniden
  kaydedilerek yenilenir.
