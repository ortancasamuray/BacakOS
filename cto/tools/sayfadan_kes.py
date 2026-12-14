"""Karakter tanıtım sayfasından (ör. Gemini "PLAYER 2" sayfası, 2720×1530)
pozları kesip saydam PNG yapar. Kutular o sayfaya göredir; yeni sayfada
koordinatları güncelleyin.

kullanım: python3 -I sayfadan_kes.py SAYFA.jpeg ../assets/karakter/oyuncu2"""
import sys, numpy as np
from PIL import Image
from scipy import ndimage as ndi

src, out = sys.argv[1], sys.argv[2]
im = np.asarray(Image.open(src).convert("RGB")).astype(np.int16)
# (ad, x0, y0, x1, y1) asıl piksel
boxes = [
    # (ad, x0, y0, x1, y1, çevir) — çevir: pozun saldırı yönü sola ise sağa çevir
    ("bekleme", 159, 930, 450, 1345, False),  # sayfada zaten sağa bakıyor
    ("tekme",   485, 935, 885, 1345, False),  # sağa bakıyor, tekme sağa
    ("sersem",  905, 905, 1160, 1345, True),
    ("ozel",   1190, 920, 1660, 1345, True),
]
for name, x0, y0, x1, y1, flip in boxes:
    a = im[y0:y1, x0:x1]
    mn, mx = a.min(2), a.max(2)
    # açık zemin + gri yer gölgesi (koyu dış çizgi doldurmayı durdurur)
    light = ((mn > 188) & ((mx - mn) < 34)) | ((mn > 140) & ((mx - mn) < 22))
    lab, n = ndi.label(light)
    border = set(np.unique(np.concatenate([lab[0], lab[-1], lab[:, 0], lab[:, -1]]))) - {0}
    bg = np.isin(lab, list(border))
    # İçe kapalı zemin cepleri: büyük, düz renkli açık alanlar
    sizes = ndi.sum(np.ones_like(lab), lab, range(1, n + 1))
    for i, sz in enumerate(sizes, 1):
        if i in border or sz < 150:
            continue
        m = lab == i
        if a[m].std(0).max() < 6 and a[m].mean(0)[2] >= a[m].mean(0)[0]:
            bg |= m
    fg = ~bg
    # ince çizgileri (hız çizgisi, yıldız halkası) at: aç, en büyük parçayı al, geri büyüt
    opened = ndi.binary_opening(fg, structure=np.ones((7, 7)))
    fl, fn = ndi.label(opened, structure=np.ones((3, 3)))
    if fn > 1:
        fs = ndi.sum(np.ones_like(fl), fl, range(1, fn + 1))
        opened = fl == 1 + int(np.argmax(fs))
    fg = fg & ndi.binary_dilation(opened, iterations=4)
    # yumuşak kenar: zemine komşu ön plan pikselleri yarı saydam
    edge = fg & ~ndi.binary_erosion(fg)
    alpha = np.where(fg, 255, 0).astype(np.uint8)
    alpha[edge] = 170
    rgba = np.dstack([a.astype(np.uint8), alpha])
    ys, xs = np.nonzero(fg)
    rgba = rgba[ys.min():ys.max() + 1, xs.min():xs.max() + 1]
    img = Image.fromarray(rgba, "RGBA")
    if flip:
        img = img.transpose(Image.FLIP_LEFT_RIGHT)
    img.save(f"{out}/{name}.png")
    print(name, img.size)
