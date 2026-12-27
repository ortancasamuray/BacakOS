#!/usr/bin/env python3
"""BacakOS uygulamalarının çeviri aracı.

    dil.py topla  [uygulama…]     kaynaktaki yazıları listeler/sayar
    dil.py eksik  <kod>           ortak bellekte çevirisi olmayan yazılar
    dil.py ekle   <kod> <dosya>   eksik listesinin sırasıyla satır satır çeviri
    dil.py uret   [uygulama…]     lang/<kod>/LC_MESSAGES/<ad>.po, diller.rs, .desktop
    dil.py esitle                 bacak-dil kopyalarını ayrı depolara yayar
    dil.py denetle                yer tutucular ve kopyalar

Kaynak dil Türkçedir. Bütün çeviriler `ceviri/<kod>.po` belleğindedir; aynı
yazı bütün uygulamalarda aynı çeviriyi alır.
"""
import json
import re
import shutil
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from dil_cevir import TOK, testsiz  # noqa: E402
from dil_rust import GUNLUK, GUNLUK_IC, ic, sabitler  # noqa: E402
from dil_slint import yazi_mi  # noqa: E402

SDK = Path(__file__).resolve().parent.parent
KOK = SDK.parent
BELLEK = SDK / 'ceviri'
DILLER = ('en ar ca cs de es eu fr gl hi hu it kn ko ml nl oc pl pt ro ru sv uk vi zh_CN zh_TW').split()
UYGULAMALAR = json.loads((Path(__file__).parent / 'dil_uygulamalar.json').read_text(encoding='utf-8'))


def coz(s):
    s = re.sub(r'\\\n\s*', '', s)
    s = re.sub(r'\\u\{(\w+)\}', lambda m: chr(int(m[1], 16)), s)
    return re.sub(r'\\(.)', lambda m: {'n': '\n', 't': '\t'}.get(m[1], m[1]), s)


def kacis(s):
    return s.replace('\\', '\\\\').replace('"', '\\"').replace('\n', '\\n').replace('\t', '\\t')


def po_oku(yol):
    k = {}
    if not yol.exists():
        return k
    for m in re.finditer(r'^msgid "(.*)"\nmsgstr "(.*)"$', yol.read_text(encoding='utf-8'), re.M):
        if m[1]:
            k[coz(m[1])] = coz(m[2])
    return k


def po_yaz(yol, kod, girdiler):
    yol.parent.mkdir(parents=True, exist_ok=True)
    s = ['msgid ""', 'msgstr "Content-Type: text/plain; charset=UTF-8\\n"', f'"Language: {kod}\\n"', '']
    for i, c in girdiler:
        s += [f'msgid "{kacis(i)}"', f'msgstr "{kacis(c)}"', '']
    yeni = '\n'.join(s)
    if not yol.exists() or yol.read_text(encoding='utf-8') != yeni:
        yol.write_text(yeni, encoding='utf-8')


def rust_yazilari(t, havuz, haric):
    """tr/trf/trt çağrıları ve `// dil: tablo` işaretli sabitler; `havuz` ise bütün yazılar."""
    t = testsiz(t)
    tablo = []
    for a, b in sabitler(t):
        if re.search(r'// dil: tablo[^\n]*\n(?:\s*(?://|#\[)[^\n]*\n)*\s*$', t[max(0, a - 400):a]):
            tablo.append((a, b))
    for m in re.finditer(r'// dil: tablo-blok(.*?)// dil: son', t, re.S):
        tablo.append(m.span())
    for m in TOK.finditer(t):
        if m['s'] is None:
            continue
        s, a = coz(m['s']), m.start()
        on = t[max(0, a - 60):a]
        if re.search(r'\b(trf|trt|tr|ceviri)!?\(\s*$', on):
            yield s
        elif any(x <= a < y for x, y in tablo):
            if re.search(r'[^\W\d_]{2,}', s) and not re.fullmatch(r'[a-z0-9_:/.-]+', s) and s not in haric:
                yield s
        elif havuz and yazi_mi(m['s']) and s not in haric:
            if not GUNLUK.search(t[max(0, a - 200):a]) and not ic(t, a, GUNLUK_IC) and 'dil: yok' not in t[a:t.find('\n', a)]:
                yield s


def slint_yazilari(t):
    for m in re.finditer(r'@tr\(\s*"((?:[^"\\]|\\.)*)"', t):
        yield coz(m[1])


def html_coz(s):
    return s.replace('&#10;', '').replace('&lt;', '<').replace('&gt;', '>').replace('&amp;', '&')


def betik_yazilari(t, sh):
    """Python'da `tr("…")`, kabukta `T "…"`."""
    for m in re.finditer(r'\bT "((?:[^"\\]|\\.)*)"' if sh else r'\btr\("((?:[^"\\]|\\.)*)"\)', t):
        yield coz(m[1])


def web_yazilari(t, html):
    """app.js'te `tr("…")` ve tf`…`; HTML'de etiketler arası yazılar."""
    if html:
        # `data-dil`: içindeki etiketlerle birlikte tek yazı.
        for m in re.finditer(r'<(\w+)[^>]*\sdata-dil[ >][^\n]*?</\1>', t):
            yield re.sub(r'^<[^>]*>|</\w+>$', '', m[0]).strip()
        for m in re.finditer(r'<input[^>]*\sdata-dil-deger[^>]*\svalue="([^"]*)"', t):
            yield m[1]
        betik = ''.join(re.findall(r'<script>(.*?)</script>', t, re.S))
        t = re.sub(r'<(script|style)\b.*?</\1>|<(\w+)[^>]*\sdata-dil[ >][^\n]*?</\2>', '', t, flags=re.S)
        if betik:
            for m in re.finditer(r'\s(?:title|placeholder|alt)="([^"]*[^\W\d_]{3}[^"]*)"', t):
                yield m[1]
        for m in re.finditer(r'>([^<>]+)<', t):
            if re.search(r'[^\W\d_]{2,}', m[1]):
                yield html_coz(m[1].strip())
        if betik:
            yield from web_yazilari(betik, False)
        return
    for m in re.finditer(r'\b(?:tr|coz)\("((?:[^"\\]|\\.)*)"\)|\btf`', t):
        if m[1] is not None:
            yield coz(m[1])
            continue
        # Şablon: iç içe `${…}` ayraçları sayılarak {} yapılır.
        i, s = m.end(), ''
        while t[i] != '`':
            if t.startswith('${', i):
                d, i = 1, i + 2
                while d:
                    d += {'{': 1, '}': -1}.get(t[i], 0)
                    i += 1
                s += '{}'
            else:
                n = 2 if t[i] == '\\' else 1
                s += t[i:i + n]
                i += n
        yield coz(s)


BIRIM = r'(?:km²|km|cm|mm|kg|sn|dk|sa|AB|UTC|Hz|atm|mol|kelvin|MiB|KiB|GiB|TiB|MB|GB|br²|sin|cos|tan|log|ln|abs|rad|nR?T|PV|max|net)'


def veri_yazilari(v, anahtarlar):
    if isinstance(v, list):
        return [s for x in v for s in veri_yazilari(x, anahtarlar)]
    if isinstance(v, dict):
        return [s for a, x in v.items() for s in ([x] if a in anahtarlar and isinstance(x, str) else veri_yazilari(x, anahtarlar))]
    return []


def cevrilmez(s):
    """Anahtar, biçim dizgesi, formül, özel ad: çevrilmez."""
    s = re.sub(r'\{\{([^{}]*)\}\}', r'\1', s)
    if re.search(r'\{[^{}\d][^{}]*\}', s) or 'obj\n' in s or re.fullmatch(r'(?:Ctrl|Shift|Alt|Del|Delete|Enter|Esc|[+A-Z0-9])+', s) and '+' in s:
        return True
    if re.fullmatch(r'[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+|[a-z0-9]+[-+:_][a-z0-9{}:_-]*|oto:\w+|zh_\w+|[0-9A-F]{6}|[A-Z][a-z]?', s):
        return True
    if re.search(r'→', s) and re.fullmatch(r'[A-Za-z0-9()+→ ]+', s) or re.fullmatch(r'(?:[A-Z][a-z]?[₂₃₄₅₆23456]*)+[A-Z₂₃₄₅₆23456][₂₃₄₅₆23456]*', s) and re.search('[₂-₆2-6]', s):
        return True
    if re.search(r'(?<![^\W\d_])(?:sa|dk|sn)(?![^\W\d_])', s):  # Türkçe birim kısaltmaları
        return False
    kalan = re.sub(BIRIM, ' ', re.sub(r'\{\d*\}', ' ', s))
    return not re.search(r'[^\W\d_]{2,}', kalan)


def topla(ad):
    u = UYGULAMALAR[ad]
    k = {}
    haric = set(u.get('haric', []))
    for d in u['kaynak']:
        for f in sorted((KOK / u['dizin']).glob(d)):
            if '/target' in str(f) or f.name == 'diller.rs':
                continue
            t = f.read_text(encoding='utf-8')
            if f.suffix in ('.js', '.html'):
                yazilar = web_yazilari(t, f.suffix == '.html')
            elif f.suffix == '.py' or f.parent.name == 'bin':
                yazilar = betik_yazilari(t, f.suffix != '.py')
            elif f.suffix == '.slint':
                yazilar = slint_yazilari(t)
            else:
                yazilar = rust_yazilari(t, u.get('havuz'), haric)
            for s in yazilar:
                if s.strip():
                    k[s] = None
    # Türkçe harfi olmayan küçük harfli kelimeler anahtar sanılır; ekranda görünenler elle yazılır.
    k.update(dict.fromkeys(u.get('ek', [])))
    # Uygulamanın JSON verisinde, verilen anahtarların altındaki yazılar.
    for d, anahtarlar in u.get('veri', {}).items():
        k.update(dict.fromkeys(veri_yazilari(json.loads((KOK / u['dizin'] / d).read_text(encoding='utf-8')), anahtarlar)))
    # Başka süreçlerin (servis, yardımcı) Türkçe iletileri: `cozumle` ile çevrilir.
    for d in u.get('gelen', []):
        for f in sorted((KOK / u['dizin']).glob(d)):
            t = f.read_text(encoding='utf-8')
            for m in TOK.finditer(testsiz(t)):
                s, a = m['s'], m.start()
                if s is None or len(s) > 300 or not (re.search('[çğıöşüÇĞİÖŞÜ]', s) or s in u.get('gelen_ek', [])) or s in haric:
                    continue
                satir = t[t.rfind('\n', 0, a) + 1:a]
                if GUNLUK.search(t[max(0, a - 200):a]) or ic(t, a, GUNLUK_IC) or re.search(r'#\[(?!error)', satir) or 'dil: yok' in t[a:t.find('\n', a)]:
                    continue
                if not re.search(r'[^\W\d_]{2,}', re.sub(r'\{[^}]*\}', '', s)):
                    continue
                k[re.sub(r'\{[^{}]*\}', '{}', coz(s))] = None
    if u.get('sdk'):
        for s in slint_yazilari((SDK / 'crates/bacak-sdk-slint/ui/bacak.slint').read_text(encoding='utf-8')):
            k[s] = None
    for s in u.get('ek', []):
        k[s] = None
    for f in masaustu(u):
        for m in re.finditer(r'^(?:Name|GenericName|Comment)\[tr\]=(.*)$', f.read_text(encoding='utf-8'), re.M):
            k[m[1]] = None
    return [s for s in k if s in u.get('ek', []) or not cevrilmez(s)]


def masaustu(u):
    return [f for d in u.get('masaustu', []) for f in sorted((KOK / u['dizin']).glob(d))]


def hepsi():
    k = {}
    for ad in UYGULAMALAR:
        for s in topla(ad):
            k.setdefault(s, ad)
    return k


def yerler(s):
    return re.findall(r'\{(\d*)\}', s)


def hata(i, c):
    n = len(yerler(i))
    y = yerler(c)
    if any(x == '' for x in y) and any(x != '' for x in y):
        return 'numaralı ve numarasız yer karışık'
    if all(x == '' for x in y) and y and len(y) != n:
        return f'{len(y)} yer, {n} olmalı'
    if any(x != '' and int(x) >= n for x in y):
        return 'olmayan yer'
    if n and not y:
        return 'yer tutucu yok'
    if i.startswith(' ') != c.startswith(' ') or i.endswith(' ') != c.endswith(' '):
        return 'baştaki/sondaki boşluk'
    if i.count('\n') and not c.count('\n'):
        return 'satır sonu yok'
    return None


def ozel(b, ad):
    """Aynı Türkçe kelimenin bu uygulamadaki ayrı anlamı: bellekte `Kas@vucut`."""
    son = '@' + ad
    return {**b, **{i[:-len(son)]: c for i, c in b.items() if i.endswith(son) and c}}


def uret(ad):
    u = UYGULAMALAR[ad]
    if u.get('po') is None:
        return
    d = KOK / u.get('lang', u['dizin'])
    yazilar = topla(ad)
    eksik = 0
    var = []
    en = po_oku(BELLEK / 'en.po')
    for kod in DILLER:
        b = po_oku(BELLEK / f'{kod}.po')
        if not b:
            continue
        # Çevirisi eksik yazı Türkçe değil İngilizce görünür.
        b = {**en, **{i: c for i, c in b.items() if c}}
        var.append(kod)
        b = ozel(b, ad)
        g = [(i, b[i]) for i in yazilar if b.get(i)]
        eksik += len(yazilar) - len(g)
        if not u.get('json'):
            po_yaz(d / 'lang' / kod / 'LC_MESSAGES' / f'{u["po"]}.po', kod, g)
    if u.get('json'):
        # Bağımsız derlenen Takip: katalog .po yerine JSON.
        h = d / u['json']
        h.mkdir(parents=True, exist_ok=True)
        for kod in var:
            b = {**en, **{i: c for i, c in po_oku(BELLEK / f'{kod}.po').items() if c}}
            b = ozel(b, ad)
            (h / f'{kod}.json').write_text(json.dumps({i: b[i] for i in yazilar if b.get(i)}, ensure_ascii=False, indent=0) + '\n', encoding='utf-8')
        if u.get('diller'):
            geri = '../' * (len(Path(u['diller']).parts) - 1)
            s = '// BacakOsSDK/araclar/dil.py uret yazar.\npub const KATALOGLAR: &[(&str, &str)] = &[\n'
            s += ''.join(f'    ("{k}", include_str!("{geri}{u["json"]}/{k}.json")),\n' for k in var) + '];\n'
            (d / u['diller']).write_text(s, encoding='utf-8')
    elif u.get('diller'):
        f = KOK / u['dizin'] / u['diller']
        geri = '../' * (len(f.relative_to(d).parts) - 1)
        s = '//! `BacakOsSDK/araclar/dil.py uret` yazar.\n\n'
        s += f'pub const KATALOGLAR: {u.get("tur", "bacak_sdk::dil")}::Kataloglar = &[\n'
        s += ''.join(f'    ("{k}", include_str!("{geri}lang/{k}/LC_MESSAGES/{u["po"]}.po")),\n' for k in var) + '];\n'
        if f.read_text(encoding='utf-8') != s:
            f.write_text(s, encoding='utf-8')
    for f in masaustu(u):
        masaustu_yaz(f, var)
    print(f'{ad:16} {len(yazilar):5} yazı, {len(var)} dil, {eksik} eksik')


def masaustu_yaz(f, var):
    """`Name[tr]=` satırlarından öteki dilleri yazar; dilsiz satır İngilizce olur."""
    bellek = {k: po_oku(BELLEK / f'{k}.po') for k in var}
    satirlar = [s for s in f.read_text(encoding='utf-8').split('\n') if not re.match(r'(Name|GenericName|Comment)\[(?!tr\])\w+\]=', s)]
    cikti = []
    for s in satirlar:
        m = re.match(r'(Name|GenericName|Comment)\[tr\]=(.*)', s)
        if m:
            en = bellek.get('en', {}).get(m[2])
            for i in range(len(cikti) - 1, -1, -1):
                if cikti[i].startswith('['):
                    break
                if cikti[i] == f'{m[1]}={m[2]}' and en:
                    cikti[i] = f'{m[1]}={en}'
        cikti.append(s)
        if m:
            cikti += [f'{m[1]}[{k}]={bellek[k][m[2]]}' for k in var if k != 'en' and bellek[k].get(m[2])]
    f.write_text('\n'.join(cikti), encoding='utf-8')


def eksikler(kod):
    b = po_oku(BELLEK / f'{kod}.po')
    return [i for i in hepsi() if not b.get(i)]


def main():
    k, *a = sys.argv[1:] or ['?']
    if k == 'topla':
        top = {}
        for ad in a or UYGULAMALAR:
            y = topla(ad)
            yeni = [s for s in y if s not in top]
            top.update(dict.fromkeys(y))
            print(f'{ad:16} {len(y):5} yazı, {len(yeni):5} yeni')
        print('toplam', len(top), 'yazı,', sum(map(len, top)), 'karakter')
    elif k == 'eksik':
        for i in eksikler(a[0]):
            print(kacis(i))
    elif k == 'ekle':
        kod, dosya = a[:2]
        yol = BELLEK / f'{kod}.po'
        b = po_oku(yol)
        c = Path(dosya).read_text(encoding='utf-8').rstrip('\n').split('\n')
        kaynak = [coz(x) for x in Path(a[2]).read_text(encoding='utf-8').rstrip('\n').split('\n')] if len(a) > 2 else eksikler(kod)[:len(c)]
        if len(kaynak) != len(c):
            sys.exit(f'{dosya}: {len(c)} satır, {len(kaynak)} olmalı')
        kotu = 0
        for n, (i, x) in enumerate(zip(kaynak, c), 1):
            if x == '=':  # çevrilmeyecek
                continue
            x = coz(x)
            # Kenar boşlukları kaynaktan alınır.
            x = i[:len(i) - len(i.lstrip(' '))] + x.strip(' ') + i[len(i.rstrip(' ')):]
            h = hata(i, x)
            if h:
                print(f'{n}: {h}: {kacis(i)!r} → {kacis(x)!r}')
                kotu += 1
                continue
            b[i] = x
        po_yaz(yol, kod, b.items())
        print(f'{kod}: {len(c) - kotu} eklendi, {kotu} hatalı, bellekte {len(b)}')
    elif k == 'uret':
        for ad in a or UYGULAMALAR:
            uret(ad)
    elif k == 'esitle':
        for ad, u in UYGULAMALAR.items():
            if u.get('kopya'):
                h = KOK / u['dizin'] / u['kopya']
                shutil.copytree(SDK / 'crates/bacak-dil', h, dirs_exist_ok=True)
                print(h.relative_to(KOK))
    elif k == 'denetle':
        kotu = 0
        for kod in DILLER:
            for i, c in po_oku(BELLEK / f'{kod}.po').items():
                if c and (h := hata(i, c)):
                    print(kod, h, repr(i), repr(c))
                    kotu += 1
        sys.exit(bool(kotu))
    else:
        sys.exit(__doc__)


if __name__ == '__main__':
    main()
