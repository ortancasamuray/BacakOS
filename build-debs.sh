#!/usr/bin/env bash
# build-debs.sh — tüm BacakOS bileşenlerini deb paketi olarak derler.
#
# Kullanım:
#   sudo bash setup-deps.sh          # bir kez: derleme + çalışma zamanı bağımlılıkları
#   sudo bash setup-deps.sh --cross  # bir kez: arm64/riscv64 çapraz derleme ortamı
#   bash build-debs.sh               # yalnız amd64 — root gerekmez
#   bash build-debs.sh arm64 riscv64 # verilen mimariler, sırayla
#   BACAK_CROSS_TARGET_DIR=/mnt/disk2/bacak-target bash build-debs.sh arm64
#                                    # çapraz derleme çıktısı başka diske
#   ls dist/<mimari>/                # oluşan paketler (dist/amd64, dist/arm64, dist/riscv64)
#
# Kurmak için (hedef makinede):
#   sudo apt install ./dist/amd64/*.deb
#   — veya tek paketle (bağımlılık listesi üzerinden aynı şeyi yapar):
#   sudo apt install ./dist/amd64/bacakos_*.deb
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
BACAK_SRC="$HERE/bacak"
ALTAY_SRC="$HERE/altay"
TURAN_SRC="$HERE/turan"
DIST="$HERE/dist"

c_blue=$'\033[1;34m'; c_grn=$'\033[1;32m'; c_red=$'\033[1;31m'; c_rst=$'\033[0m'
log()  { printf '%s[build-debs]%s %s\n' "$c_blue" "$c_rst" "$*"; }
ok()   { printf '%s[build-debs] %s%s\n' "$c_grn" "$*" "$c_rst"; }
die()  { printf '%s[build-debs] HATA: %s%s\n' "$c_red" "$*" "$c_rst" >&2; exit 1; }

# sudo altında cargo PATH'te olmayabilir
for dir in "$HOME/.cargo/bin" "/home/${SUDO_USER:-}/.cargo/bin" "/root/.cargo/bin"; do
    [ -x "$dir/cargo" ] && export PATH="$dir:$PATH" && break
done
command -v cargo >/dev/null || die "cargo bulunamadı — önce: sudo bash setup-deps.sh"

if ! command -v cargo-deb >/dev/null 2>&1; then
    log "cargo-deb kuruluyor…"
    cargo install cargo-deb
fi

# ---------------------------------------------------------------------------
# Mimari seçimi: her mimarinin paketleri dist/<mimari>/ altına yazılır.
# Ana makine mimarisi --target'sız derlenir (target/release); diğerleri Debian
# multiarch çapraz gcc'si ve /usr/lib/<üçlü>/pkgconfig ile.
# ---------------------------------------------------------------------------
HOST_ARCH="$(dpkg --print-architecture)"
ARCHES=("$@")
[ ${#ARCHES[@]} -gt 0 ] || ARCHES=("$HOST_ARCH")

TARGET_ARGS=()
OUT=""
# Çapraz derlemede hedefin pkg-config arama yolu (ana makinede boş).
CROSS_PC_LIBDIR=""

# setup_arch <deb-mimarisi>: TARGET_ARGS + OUT'u ayarlar, çapraz ortamı export eder.
setup_arch() {
    local arch="$1" triple gnu
    case "$arch" in
        amd64)   triple=x86_64-unknown-linux-gnu;    gnu=x86_64-linux-gnu ;;
        arm64)   triple=aarch64-unknown-linux-gnu;   gnu=aarch64-linux-gnu ;;
        riscv64) triple=riscv64gc-unknown-linux-gnu; gnu=riscv64-linux-gnu ;;
        *) die "bilinmeyen mimari: $arch (amd64 | arm64 | riscv64)" ;;
    esac
    OUT="$DIST/$arch"
    mkdir -p "$OUT"
    unset LD MAKE LLVM_OBJDUMP
    if [ "$arch" = "$HOST_ARCH" ]; then
        TARGET_ARGS=()
        CROSS_PC_LIBDIR=""
        return
    fi
    command -v "$gnu-gcc" >/dev/null \
        || die "$gnu-gcc yok — önce: sudo bash setup-deps.sh --cross"
    rustup target list --installed | grep -qx "$triple" \
        || die "Rust hedefi $triple yok — önce: sudo bash setup-deps.sh --cross"
    TARGET_ARGS=(--target "$triple")
    local t="${triple//-/_}"
    # tr + C yerel ayarı: ${t^^} Türkçe ortamda i → İ yapar.
    export "CARGO_TARGET_$(LC_ALL=C tr a-z A-Z <<<"$t")_LINKER=$gnu-gcc"
    export "CC_$t=$gnu-gcc" "CXX_$t=$gnu-g++" "AR_$t=$gnu-ar"
    CROSS_PC_LIBDIR="/usr/lib/$gnu/pkgconfig:/usr/share/pkgconfig"
    export "PKG_CONFIG_SYSROOT_DIR_$t=/"
    export "BINDGEN_EXTRA_CLANG_ARGS_$t=--target=$gnu"
    export PKG_CONFIG_ALLOW_CROSS=1

    # mupdf-sys make'e CC/CXX geçirir ama LD'yi geçirmez; gömülü fontları
    # `$(LD) -r -b binary` ile nesneye çevirirken make'in varsayılanı olan ana
    # makine ld'si x86_64 nesne üretir ve hedef bağlayıcı bunları reddeder.
    export LD="$gnu-ld"

    # ffmpeg-sys-next sürüm/özellik denetimini ana makine gcc'siyle derleyip
    # çalıştırır; pkg-config'in -I/usr/include/<üçlü>'sü oraya glibc'nin hedef
    # başlıklarını da sokar ve derleme kırılır. FFMPEG_DIR'e yalnız libav*
    # başlıklarını içeren bir include dizini verilir.
    local ff="${XDG_CACHE_HOME:-$HOME/.cache}/bacak-cross/ffmpeg-$arch"
    mkdir -p "$ff/include"
    ln -sfn "/usr/lib/$gnu" "$ff/lib"
    for h in /usr/include/"$gnu"/libav* /usr/include/"$gnu"/libsw*; do
        ln -sfn "$h" "$ff/include/$(basename "$h")"
    done
    export FFMPEG_DIR="$ff"

    # ruzgar: libwebkitgtk-6.0-dev Multi-Arch: same değil, ana makinenin amd64
    # -dev'iyle birlikte kurulamaz. webkit6-sys C başlığı derlemez, bağlamak
    # için .pc ve .so bağı yeter: hedefin kütüphanesine (setup-deps.sh --cross
    # kurar) işaret eden küçük bir pkg-config dizini üretilir.
    local wk="${XDG_CACHE_HOME:-$HOME/.cache}/bacak-cross/webkit-$arch" wkv
    wkv="$(dpkg-query -W -f='${Version}' "libwebkitgtk-6.0-4:$arch" 2>/dev/null || true)"
    if [ -n "$wkv" ]; then
        mkdir -p "$wk"
        ln -sfn "/usr/lib/$gnu/libwebkitgtk-6.0.so.4" "$wk/libwebkitgtk-6.0.so"
        cat > "$wk/webkitgtk-6.0.pc" <<EOF
Name: WebKitGTK
Description: WebKitGTK $arch (build-debs.sh çapraz derleme için üretti)
Version: ${wkv%%-*}
Requires: glib-2.0 gtk4 libsoup-3.0 javascriptcoregtk-6.0
Libs: -L$wk -lwebkitgtk-6.0
Cflags:
EOF
        CROSS_PC_LIBDIR="$wk:$CROSS_PC_LIBDIR"
    fi
    export "PKG_CONFIG_LIBDIR_$t=$CROSS_PC_LIBDIR"

    # mozjs_sys (tahta → servo) makefile.cargo'su Rust üçlüsünü configure'a
    # --target olarak verir; aarch64'ü GNU adına çevirir ama riscv64gc'yi
    # çevirmez ve config.sub "riscv64gc-unknown" makinesini tanımaz. MAKE
    # sarmalayıcısı makefile.cargo'nun eşleme eklenmiş bir kopyasını çalıştırır.
    if [ "$arch" = riscv64 ]; then
        local mk="${XDG_CACHE_HOME:-$HOME/.cache}/bacak-cross/make-riscv64"
        cat > "$mk" <<'EOF'
#!/usr/bin/env bash
args=()
while [ $# -gt 0 ]; do
    if [ "$1" = -f ] && [ "${2##*/}" = makefile.cargo ]; then
        awk '/^\tifeq \(aarch64-unknown-linux-gnu,\$\(TARGET\)\)/ {
                 print "\tifeq (riscv64gc-unknown-linux-gnu,$(TARGET))"
                 print "\t\tTARGET = riscv64-linux-gnu"
                 print "\tendif"
             } { print }' "$2" > "$PWD/makefile.cargo.riscv64"
        args+=(-f "$PWD/makefile.cargo.riscv64"); shift 2; continue
    fi
    args+=("$1"); shift
done
exec make "${args[@]}"
EOF
        chmod +x "$mk"
        export MAKE="$mk"

        # riscv64 için hazır mozjs arşivi yok, kaynaktan derlenir ve configure
        # llvm-objdump ister; Debian yalnız sürümlü olanı kurar (llvm-19).
        if ! command -v llvm-objdump >/dev/null; then
            local od
            od="$(ls /usr/lib/llvm-*/bin/llvm-objdump 2>/dev/null | sort -V | tail -1)"
            [ -n "$od" ] || die "llvm-objdump yok — önce: sudo bash setup-deps.sh"
            export LLVM_OBJDUMP="$od"
        fi
    fi
}

# BACAK_CROSS_TARGET_DIR verilirse çapraz derleme çıktısı ana diski doldurmasın
# diye oraya yazılır (çalışma alanı başına bir alt dizin: bacak, kur, …).
use_cross_target_dir() {
    if [ -n "${BACAK_CROSS_TARGET_DIR:-}" ] && [ ${#TARGET_ARGS[@]} -gt 0 ]; then
        local ws="${PWD#"$HERE"/}"
        export CARGO_TARGET_DIR="$BACAK_CROSS_TARGET_DIR/${ws//\//_}"
    fi
}

# Hedef mimarinin kütüphanelerini soran pkg-config (ana makinede düz pkg-config).
hedef_pkg_config() {
    if [ -n "$CROSS_PC_LIBDIR" ]; then
        PKG_CONFIG_LIBDIR="$CROSS_PC_LIBDIR" PKG_CONFIG_SYSROOT_DIR=/ pkg-config "$@"
    else
        pkg-config "$@"
    fi
}

cbuild() { use_cross_target_dir; cargo build --release "${TARGET_ARGS[@]}" "$@"; }
cdeb()   { use_cross_target_dir; cargo deb --no-build "${TARGET_ARGS[@]}" -o "$OUT" "$@"; }

build_arch() {
local ARCH="$1"
setup_arch "$ARCH"
log "##### mimari: $ARCH → $OUT #####"

# ---------------------------------------------------------------------------
# bacak workspace: compositor, plugin'ler, CLI
# ---------------------------------------------------------------------------
log "=== bacak workspace derleniyor ==="
(
    cd "$BACAK_SRC"

    log "compositor derleniyor (udev feature)…"
    cbuild -p bacak-compositor --features udev

    log "CLI derleniyor…"
    cbuild -p bacak-cli

    log "bacak-compositor deb oluşturuluyor"
    cdeb -p bacak-compositor

    log "bacak-plugin-audio deb oluşturuluyor"
    cdeb -p bacak-plugin-audio

    log "bacak-plugin-network deb oluşturuluyor"
    cdeb -p bacak-plugin-network

    log "bacak-plugin-desktop-settings deb oluşturuluyor"
    cdeb -p bacak-plugin-desktop-settings

    log "bacak-icons deb oluşturuluyor"
    cdeb -p bacak-icons

    log "bacak-desktop-defaults deb oluşturuluyor"
    cdeb -p bacak-desktop-defaults

    log "bacak-grub-theme deb oluşturuluyor"
    cdeb -p bacak-grub-theme

    log "bacak-plymouth-theme deb oluşturuluyor"
    cdeb -p bacak-plymouth-theme

    log "bacak-plugin-uzakel deb oluşturuluyor"
    cdeb -p bacak-plugin-uzakel

    log "bacak (CLI) deb oluşturuluyor"
    cdeb -p bacak-cli
)

# ---------------------------------------------------------------------------
# turan workspace: display manager, greeter, session launcher
# ---------------------------------------------------------------------------
log "=== turan workspace derleniyor ==="
(
    cd "$TURAN_SRC"

    log "bacak-display-manager derleniyor (system-pam)…"
    cbuild -p bacak-display-manager --features system-pam

    log "bacak-greeter derleniyor (gui)…"
    cbuild -p bacak-greeter --features gui

    log "bacak-session-launcher derleniyor…"
    cbuild -p bacak-session-launcher

    log "bacak-display-manager deb oluşturuluyor"
    cdeb -p bacak-display-manager
)

# ---------------------------------------------------------------------------
# bacakonay: Turan girişi için iki adımlı doğrulama (bacakonay CLI + PAM modülü)
# ---------------------------------------------------------------------------
log "=== bacakonay derleniyor ==="
BACAKONAY_SRC="$HERE/bacakonay/linux"
(
    cd "$BACAKONAY_SRC"

    log "bacakonay derleniyor (CLI + pam_bacakonay.so)…"
    cbuild -p bacakonay-cli -p pam-bacakonay

    log "bacakonay deb oluşturuluyor"
    # PAM modülünün dizini mimariye göre değişir (Cargo.toml'daki variant'lar).
    if [ "$ARCH" = "$HOST_ARCH" ]; then
        cdeb -p bacakonay-cli
    else
        cdeb -p bacakonay-cli --variant "$ARCH"
    fi

    # Masaüstü penceresi (GTK4) ayrı pakette: GTK -dev paketleri yoksa
    # yalnız o atlanır, giriş için gereken CLI ve PAM modülü yine çıkar.
    if hedef_pkg_config --exists gtk4; then
        log "bacakonay-ayar derleniyor (masaüstü penceresi)…"
        cbuild -p bacakonay-ayar
        cdeb -p bacakonay-ayar
    else
        log "UYARI: bacakonay-ayar ATLANDI ($ARCH) — GTK4 geliştirme paketleri yok."
    fi
)

# ---------------------------------------------------------------------------
# uzakyonetim: filo yönetimi — ajan (her BacakOS) + sunucu (merkez makine)
# ---------------------------------------------------------------------------
log "=== uzakyonetim derleniyor ==="
UZAKYONETIM_SRC="$HERE/uzakyonetim"
(
    cd "$UZAKYONETIM_SRC"

    log "uzakyonetim derleniyor (ajan + sunucu)…"
    cbuild

    log "uzakyonetim-ajan deb oluşturuluyor"
    cdeb -p uzy-ajan

    log "uzakyonetim-sunucu deb oluşturuluyor"
    cdeb -p uzy-sunucu
)

# ---------------------------------------------------------------------------
# uzakel-daemon: Uzakel telefon uygulamasının BacakOS tarafı (girdi + dosya)
# ---------------------------------------------------------------------------
log "=== uzakel-daemon derleniyor ==="
UZAKEL_SRC="$HERE/uzakel/uzakel-android/daemon"
(
    cd "$UZAKEL_SRC"

    log "uzakel-daemon derleniyor…"
    cbuild

    log "uzakel-daemon deb oluşturuluyor"
    cdeb
)

# ---------------------------------------------------------------------------
# altay: dosya yöneticisi
# ---------------------------------------------------------------------------
log "=== altay derleniyor ==="
(
    cd "$ALTAY_SRC"

    log "altay derleniyor…"
    cbuild

    log "altay deb oluşturuluyor"
    cdeb
)

# ---------------------------------------------------------------------------
# Belgeler: birleşik belge ve resim görüntüleyici
# ---------------------------------------------------------------------------
log "=== bacak-belge derleniyor ==="
BELGELER_SRC="$HERE/Belgeler"
(
    cd "$BELGELER_SRC"

    log "bacak-belge derleniyor…"
    cbuild -p bacak-belge

    log "bacak-belge deb oluşturuluyor"
    cdeb -p bacak-belge
)

# ---------------------------------------------------------------------------
# tahta: dijital beyaz tahta
# ---------------------------------------------------------------------------
log "=== tahta derleniyor ==="
TAHTA_SRC="$HERE/tahta"
(
    cd "$TAHTA_SRC"

    log "tahta derleniyor…"
    cbuild

    log "tahta deb oluşturuluyor"
    cdeb
)

# ---------------------------------------------------------------------------
# bacak-guncel: otomatik güncelleyici (açılıştan sonra arka planda)
# ---------------------------------------------------------------------------
log "=== bacak-guncel derleniyor ==="
(
    cd "$HERE/guncel"
    cbuild
    log "bacak-guncel deb oluşturuluyor"
    cdeb
)

# ---------------------------------------------------------------------------
# yzsunucu: okul içi yapay zekâ sunucusu (tahta "Sor" kartı) — ISO'ya girmez,
# okulda ekran kartlı tek sunucuya kurulur. yzsunucu-model-indir şimdilik
# yalnız x86-64 llama.cpp derlemesini indirir.
# ---------------------------------------------------------------------------
if [ "$ARCH" = amd64 ]; then
    log "=== yzsunucu derleniyor ==="
    (
        cd "$HERE/yzsunucu"
        cbuild
        log "yzsunucu deb oluşturuluyor"
        cdeb
    )
else
    log "yzsunucu ATLANDI ($ARCH): model indirici yalnız amd64 llama.cpp derlemesi getiriyor"
fi

# ---------------------------------------------------------------------------
# kargu: koruma kalkanı (HIDS) — kargud servisi + kargu istemcisi; YZ için
# yerel Ollama'yı kullanır, yoksa kural motoruyla çalışır.
# ---------------------------------------------------------------------------
log "=== kargu derleniyor ==="
(
    cd "$HERE/kargu"
    cbuild
    log "kargu deb oluşturuluyor"
    cdeb
    # Grafik panel ayrı paket: kargud arayüzsüz makinelerde hafif kalsın.
    log "kargu-panel derleniyor"
    cbuild -p kargu-panel
    log "kargu-panel deb oluşturuluyor"
    cdeb -p kargu-panel
)

# ---------------------------------------------------------------------------
# ruzgar: web tarayıcısı (WebKitGTK; adres çubuğu altta, sayfaya çizim)
# ---------------------------------------------------------------------------
log "=== ruzgar derleniyor ==="
# WebKitGTK/GTK4 -dev paketleri yoksa derleme pkg-config'te düşer ve betik
# kur'a varamadan durur; atla, nedenini söyle (setup-deps.sh kurar).
if hedef_pkg_config --exists webkitgtk-6.0 javascriptcoregtk-6.0 libsoup-3.0 gtk4; then
(
    cd "$HERE/ruzgar"
    cbuild
    log "ruzgar deb oluşturuluyor"
    cdeb
)
else
    log "UYARI: ruzgar ATLANDI ($ARCH) — WebKitGTK/GTK4 geliştirme paketleri yok."
    if [ ${#TARGET_ARGS[@]} -gt 0 ]; then
        log "       Kurmak için: sudo bash setup-deps.sh --cross"
    else
        log "       Kurmak için: sudo apt install libgtk-4-dev libwebkitgtk-6.0-dev  (ya da ./setup-deps.sh)"
    fi
fi

# ---------------------------------------------------------------------------
# kur: sistem yükleyici
# ---------------------------------------------------------------------------
log "=== kur derleniyor ==="
KUR_SRC="$HERE/kur"
(
    cd "$KUR_SRC"

    log "kur derleniyor…"
    cbuild

    log "kur deb oluşturuluyor"
    cdeb
)

# ---------------------------------------------------------------------------
# eta-touchdrv: Fatih akıllı tahta dokunmatik sürücüsü (Pardus kaynağı, DKMS)
# ---------------------------------------------------------------------------
# eta-touchdrv/ upstream Pardus deposunun klonudur (bacakos'ta takip edilmez);
# BacakOS değişiklikleri paketleme/eta-touchdrv/yamalar/ altındadır. Kaynak,
# paketleme/eta-touchdrv/TABAN commit'inden git archive ile geçici bir dizine
# çıkarılır ve yamalar sırayla uygulanır — klonun çalışma ağacı derlemeyi
# etkilemez. debhelper + dh-dkms gerekir (setup-deps.sh).
# Vestel sunucu programları hazır ikili: amd64 tam, arm64 yalnız 4 kameralı
# (OTD) sensör; riscv64 için ikili yok.
ETA_SRC="$HERE/eta-touchdrv"
ETA_PKG="$HERE/paketleme/eta-touchdrv"
if [ "$ARCH" != amd64 ] && [ "$ARCH" != arm64 ]; then
    log "eta-touchdrv ATLANDI: $ARCH için Vestel sunucu programı yok"
elif [ ! -d "$ETA_SRC/.git" ]; then
    log "eta-touchdrv ATLANDI: kaynak yok (git clone https://github.com/pardus/eta-touchdrv.git)"
elif ! command -v dh >/dev/null || [ ! -x /usr/bin/dh_dkms ]; then
    log "eta-touchdrv ATLANDI: debhelper/dh-dkms yok (sudo bash setup-deps.sh)"
else
    log "=== eta-touchdrv derleniyor ==="
    ETA_BASE="$(cat "$ETA_PKG/TABAN")"
    git -C "$ETA_SRC" cat-file -e "$ETA_BASE^{commit}" 2>/dev/null \
        || die "eta-touchdrv: taban commit $ETA_BASE klonda yok (git -C eta-touchdrv fetch)"
    ETA_TMP=$(mktemp -d)
    mkdir "$ETA_TMP/eta-touchdrv"
    git -C "$ETA_SRC" archive "$ETA_BASE" | tar -x -C "$ETA_TMP/eta-touchdrv"
    while read -r yama; do
        [ -n "$yama" ] || continue
        patch -s -p1 -d "$ETA_TMP/eta-touchdrv" < "$ETA_PKG/yamalar/$yama" \
            || die "eta-touchdrv: yama uygulanamadı: $yama"
    done < "$ETA_PKG/yamalar/series"
    ETA_ARCH_ARGS=()
    [ "$ARCH" = "$HOST_ARCH" ] || ETA_ARCH_ARGS=(-a "$ARCH")
    (cd "$ETA_TMP/eta-touchdrv" && dpkg-buildpackage -b -us -uc "${ETA_ARCH_ARGS[@]}")
    cp "$ETA_TMP"/eta-touchdrv_*_"$ARCH".deb "$OUT/"
    rm -rf "$ETA_TMP"
    log "ISO'ya almak için: cp $OUT/eta-touchdrv_*_$ARCH.deb Buildeba/config/packages.chroot/"
fi

# ---------------------------------------------------------------------------
# meb-sertifika: MEB okul ağları kök sertifikası (Architecture: all)
# ---------------------------------------------------------------------------
log "=== meb-sertifika oluşturuluyor ==="
sh "$HERE/paketleme/meb-sertifika/yap.sh" "$OUT"

# ---------------------------------------------------------------------------
# bacakos: içeriksiz meta-paket — tek `apt install` ile tüm bileşenleri kurar
# ---------------------------------------------------------------------------
log "=== bacakos meta-paketi oluşturuluyor ==="
(
    cd "$BACAK_SRC"
    cdeb -p bacakos
)

# NOT: Ayarlar/ dizini kaldırıldı — BT/Wi-Fi/Ses/Ayarlar artık ayrı uygulama
# değil, bacak-compositor içindedir. (bkz. project-tree.md)

# NOT: dist/*.deb artık ISO'nun config/packages.chroot'una kopyalanmıyor.
# BacakOS paketlerinin tamamı ISO build'i sırasında depo.anadolupanteri.org.tr
# APT deposundan kuruluyor (bkz. config/hooks/normal/anadolupanteri.chroot ve
# config/package-lists/bacakos.list.chroot). packages.chroot'ta hem yerel
# hem de depo kopyası aynı anda bulunursa, versiyonlar eşitse apt hangisini
# kuracağına karar veremiyor/eskiyi seçebiliyor — bu yüzden yeni deb'leri
# ISO'ya değil, depo.anadolupanteri.org.tr'ye yüklemek gerekiyor.
#
# ---------------------------------------------------------------------------
ok "=== $ARCH paketleri hazır: $OUT ==="
}

for a in "${ARCHES[@]}"; do
    build_arch "$a"
done

echo ""
for a in "${ARCHES[@]}"; do
    ok "=== $a ==="
    ls -lh "$DIST/$a"/*.deb
done
echo ""
log "Hedef makinede kurmak için:"
log "  sudo apt install $DIST/<mimari>/*.deb"
