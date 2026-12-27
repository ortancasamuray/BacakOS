#!/usr/bin/env python3
"""Rust kaynağındaki Türkçe `format!("…")` çağrılarını `trf`/`trt`ye çevirir.

    dil_cevir.py trt|trf dosya.rs…

`format!("A {x:.1} b {}", y)` → `trf("A {} b {}", &[&format!("{x:.1}"), &y])`
Yorumlara, testlere ve günlük satırlarına (eprintln! …) dokunmaz.
"""
import re
import sys

TOK = re.compile(
    r'//[^\n]*|/\*.*?\*/|r#".*?"#|r"[^"]*"|b"(?:[^"\\]|\\.)*"'
    r"|'(?:[^'\\\n]|\\[^\n][^'\n]*)'"
    r'|"(?P<s>(?:[^"\\]|\\.)*)"', re.S)


def test_basi(t):
    m = re.search(r'#\[cfg\(test\)\]\s*(?:pub )?mod \w+\s*\{', t)
    return m.start() if m else len(t)


def testsiz(t):
    """Test modülleri aynı uzunlukta boşlukla değiştirilir: konumlar kaymaz, dosyanın kalanı okunur."""
    return re.sub(r'#\[cfg\(test\)\]\s*(?:pub )?mod \w+\s*\{.*?\n\}',
                  lambda m: re.sub(r'[^\n]', ' ', m[0]), t, flags=re.S)


def turkce(s):
    s = re.sub(r'\{[^}]*\}', '', s)
    return bool(re.search(r'[çğıöşüÇĞİÖŞÜâî]', s) or re.search(r'[A-Za-zА-я]{2,}', s))


def anahtar(s):
    """Önbellek anahtarı, yol, günlük adı gibi gösterilmeyen dizge."""
    return bool(re.search(r'[/\\@<>_=]|::|^[a-z]+-|^\w+:?\{|\}\.\w+$', s)) and not re.search(r'[çğıöşüÇĞİÖŞÜ]', s)


def parcala(t, i):
    """`i`: açılış parantezinden sonrası. Üst düzey virgüllerle bölünmüş argümanlar ve kapanış konumu."""
    der, son, v, bas = 0, i, [], i
    while True:
        m = TOK.match(t, son)
        if m:
            son = m.end()
            continue
        c = t[son]
        if c in '([{':
            der += 1
        elif c in ')]}':
            if der == 0:
                v.append(t[bas:son])
                return [a.strip() for a in v if a.strip()], son
            der -= 1
        elif c == ',' and der == 0:
            v.append(t[bas:son])
            bas = son + 1
        son += 1


def cevir(t, ad, sec=lambda s: True):
    son = test_basi(t)
    bul = re.compile(r'\bformat!\(\s*')
    cikti, k, n = [], 0, 0
    atla = {m.start(): m.end() for m in TOK.finditer(t)}
    yorum = [(a, b) for a, b in atla.items()]
    for m in bul.finditer(t, 0, son):
        if m.start() < k or any(a <= m.start() < b for a, b in yorum):
            continue
        arg, kap = parcala(t, m.end())
        lit = TOK.match(arg[0]) if arg else None
        if not lit or lit['s'] is None or lit.end() != len(arg[0]):
            continue
        s = lit['s']
        if not turkce(s) or anahtar(s) or not sec(s):
            continue
        adli = {}
        sirali = []
        for a in arg[1:]:
            e = re.match(r'(\w+)\s*=(?!=)\s*(.*)', a, re.S)
            if e:
                adli[e[1]] = e[2]
            else:
                sirali.append(a)
        deger, sira = [], 0

        def yer(m2):
            nonlocal sira
            if m2[0] in ('{{', '}}'):
                return m2[0]
            isim, _, bic = m2[1].partition(':')
            if isim == '':
                x = sirali[sira]
                sira += 1
            elif isim.isdigit():
                x = sirali[int(isim)]
            else:
                x = adli.get(isim, isim)
            if bic:
                bic = re.sub(r'(\w+)\$', r'\1$', bic)
                x = f'format!("{{:{bic}}}", {x})'
            deger.append('&' + (x if re.fullmatch(r'[\w.:()\[\]!&*"{}, $%#?<>-]*', x) and not re.search(r' (?:[-+*/%]|as|==|<|>) ', x) else f'({x})'))
            return '{}'
        yeni = re.sub(r'\{\{|\}\}|\{([^{}]*)\}', yer, s)
        cikti.append(t[k:m.start()] + f'{ad}("{yeni}", &[{", ".join(deger)}])')
        k = kap + 1
        n += 1
    cikti.append(t[k:])
    return ''.join(cikti), n


if __name__ == '__main__':
    ad = sys.argv[1]
    for f in sys.argv[2:]:
        t = open(f, encoding='utf-8').read()
        y, n = cevir(t, ad)
        if n:
            open(f, 'w', encoding='utf-8').write(y)
        print(f'{n:4} {f}')
