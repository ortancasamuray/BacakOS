#!/usr/bin/env python3
"""Çeviriyi parça parça yapmak için: her 20 satırda bir `@N` işareti kaymayı yakalar.

  dil_parca.py bol DİZİN [satır]      çevrilecekleri DİZİN/NN.txt parçalarına böler
  dil_parca.py ekle DİZİN NN kod DOSYA  çevrilmiş parçayı belleğe yazar
"""
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import dil


# İngilizcesi Türkçesiyle aynı olup başka dilde değişenler
AYNI = set('''Bravo!|BRAVO!|Mar|May|Panel|video|Normal|Letter|Legal|Video|Modern|1 orbital|Proton|Marmara|Türkiye|Neon|Argon|Tungsten|Radon|Oganesson|Alkali metal|Metal|Polar|Mars|Türkiye 1990|Türkiye 2023|Niger|Plan|Deimos|Europa|Enceladus|Titan|Titania|Triton|Andromeda|Sirius|Vega|Greenwich (UTC) {}|Tokyo|New York|Mumbai|Model|Proto'''.split('|'))


def isaretle(v):
    c = []
    for n, s in enumerate(v):
        if n % 20 == 0:
            c.append(f'@{n}')
        c.append(s)
    return c


def main():
    k, d, *a = sys.argv[1:]
    d = Path(d)
    if k == 'bol':
        en = int(a[0]) if a else 400
        d.mkdir(parents=True, exist_ok=True)
        # Önce arayüzler, sonra ders içeriği; İngilizcesi olmayan (kod) ve özel ad atlanır.
        ingilizce = dil.po_oku(dil.BELLEK / 'en.po')
        sira = 'turan kur bacakonay-ayar ruzgar bacak-belge kume altay takip-ogrenci takip uzakyonetim'.split()
        sira += [a for a in dil.UYGULAMALAR if a not in sira + ['tahta', 'gunessistemi', 'vucut']] + ['tahta', 'gunessistemi', 'vucut']
        k = {}
        for a in sira:
            for s in dil.topla(a):
                i = ingilizce.get(s)
                if i and (i != s or s in AYNI):
                    k[s] = None
        v = [dil.kacis(s) for s in k]
        for n in range(0, len(v), en):
            (d / f'{n // en:02}.txt').write_text('\n'.join(isaretle(v[n:n + en])) + '\n', encoding='utf-8')
        print(len(v), 'yazı,', (len(v) + en - 1) // en, 'parça')
        return
    nn, kod, dosya = a
    kaynak = (d / f'{nn}.txt').read_text(encoding='utf-8').rstrip('\n').split('\n')
    ceviri = Path(dosya).read_text(encoding='utf-8').rstrip('\n').split('\n')
    for i, s in enumerate(kaynak):
        if s.startswith('@') and s[1:].isdigit() and (i >= len(ceviri) or ceviri[i] != s):
            onceki = max([j for j, x in enumerate(ceviri[:i]) if x[:1] == '@' and x[1:].isdigit()], default=0)
            sys.exit(f'{kod} {nn}: {s} işareti kaymış; hata {ceviri[onceki]} bölümünde')
    if len(kaynak) != len(ceviri):
        sys.exit(f'{kod} {nn}: {len(ceviri)} satır, {len(kaynak)} olmalı')
    cift = [(i, c) for i, c in zip(kaynak, ceviri) if not (i.startswith('@') and i[1:].isdigit())]
    g = Path(dosya).with_suffix('.gecici')
    g.write_text('\n'.join(c for _, c in cift) + '\n', encoding='utf-8')
    kg = Path(dosya).with_suffix('.kaynak')
    kg.write_text('\n'.join(i for i, _ in cift) + '\n', encoding='utf-8')
    subprocess.run([sys.executable, str(Path(__file__).parent / 'dil.py'), 'ekle', kod, str(g), str(kg)], check=True)
    g.unlink()
    kg.unlink()


main()
