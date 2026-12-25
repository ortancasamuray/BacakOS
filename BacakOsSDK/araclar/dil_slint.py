#!/usr/bin/env python3
"""`.slint` dosyalarındaki Türkçe yazıları `@tr("…")` içine alır.

    dil_slint.py [-n] dosya.slint…      (-n: yazmadan listele)

`sayi + " uygulama"` gibi birleştirmeler tek kalıba çevrilir:
`@tr("{} uygulama", sayi)`. Karşılaştırmalar (`== "x"`) ve geri çağrı
argümanları (`eylem(k, "kur")`) olduğu gibi kalır.
"""
import re
import sys

TOK = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:[^"\\]|\\.)*"', re.S)
HARF = r'A-Za-zçğıöşüÇĞİÖŞÜâîû'


def yazi_mi(s):
    """Dizge içeriği ekranda görünen bir yazı mı?"""
    s = re.sub(r'\\u\{\w+\}', '', s)
    if re.search(r'[çğıöşüÇĞİÖŞÜâîû]', s):
        return True
    if not re.search(rf'[{HARF}]{{2,}}', s):
        return False
    if re.fullmatch(r'[a-z0-9_.*/:-]+', s) or re.search(r'https?://|www\.|github\.com|\.(svg|png|slint|ttf)$', s):
        return False
    if re.fullmatch(r'[MmLlHhVvCcSsQqTtAaZz0-9 ,.\-e]+', s) and re.search(r'\d', s):
        return False  # SVG yolu
    return True


def operand_sol(t, i):
    """`i`den (hariç) geriye doğru bir operandın başı."""
    j = i
    while j > 0 and t[j - 1] in ' \n':
        j -= 1
    while j > 0:
        c = t[j - 1]
        if c in ')]':
            der, j = 0, j - 1
            while True:
                if t[j] in ')]':
                    der += 1
                elif t[j] in '([':
                    der -= 1
                    if der == 0:
                        break
                elif t[j] == '"':
                    j -= 1
                    while t[j] != '"' or t[j - 1] == '\\':
                        j -= 1
                j -= 1
        elif c == '"':
            j -= 2
            while t[j] != '"' or t[j - 1] == '\\':
                j -= 1
            return j - 3 if t[j - 3:j] == '@tr' else j
        elif c.isalnum() or c in '_.@' or (c == '-' and j > 1 and t[j - 2].isalnum()):
            j -= 1
        else:
            break
    return j


def operand_sag(t, i):
    j = i
    while t[j] in ' \n':
        j += 1
    if t[j] == '"':
        return TOK.match(t, j).end()
    while j < len(t):
        c = t[j]
        if c in '([':
            der = 0
            while True:
                m = TOK.match(t, j)
                if m:
                    j = m.end()
                    continue
                if t[j] in '([':
                    der += 1
                elif t[j] in ')]':
                    der -= 1
                    if der == 0:
                        j += 1
                        break
                j += 1
        elif c.isalnum() or c in '_.@' or (c == '-' and t[j + 1].isalnum()):
            j += 1
        else:
            break
    return j


def zincir(t, a, b):
    """Konumu (a, b) olan operandın bulunduğu `+` zinciri: [(başı, sonu)…]."""
    v = [(a, b)]
    while True:
        m = re.search(r'\s*\+\s*$', t[max(0, v[0][0] - 200):v[0][0]])
        if not m:
            break
        son = v[0][0] - len(m[0])
        bas = operand_sol(t, son)
        if bas >= son:
            break
        v.insert(0, (bas, son))
    while True:
        m = re.match(r'\s*\+\s*', t[v[-1][1]:])
        if not m:
            break
        bas = v[-1][1] + m.end()
        son = operand_sag(t, bas)
        if son <= bas:
            break
        v.append((bas, son))
    return v


def cevir(t, haric=()):
    """(yeni metin, [(satır, eski, yeni)…])"""
    liste = []
    konum = 0
    while True:
        m = TOK.search(t, konum)
        if not m:
            return t, liste
        a, b = m.span()
        konum = b
        if t[a] != '"':
            continue
        s = t[a + 1:b - 1]
        if not yazi_mi(s) or s in haric:
            continue
        on = t[:a].rstrip()
        if on.endswith(('==', '!=', '@tr(', '@image-url(', 'import', 'from', 'font-family:')) or re.match(r'\s*(==|!=)', t[b:]):
            continue
        z = zincir(t, a, b)
        if len(z) == 1:
            yeni = f'@tr({t[a:b]})'
            if '{' in s:
                yeni = yeni.replace('{', '{{').replace('}', '}}')
            liste.append((t.count('\n', 0, a) + 1, t[a:b], yeni))
            t = t[:a] + yeni + t[b:]
            konum = a + len(yeni)
            continue
        kalip, arg = '', []
        for x, y in z:
            o = t[x:y].strip()
            if o[0] == '"' and o[-1] == '"' and TOK.match(o).end() == len(o):
                kalip += o[1:-1].replace('{', '{{').replace('}', '}}')
            else:
                kalip += '{}'
                arg.append(cevir(o, haric)[0])
        x, y = z[0][0], z[-1][1]
        eski = t[x:y]
        yeni = f'@tr("{kalip}", {", ".join(arg)})' if arg else f'@tr("{kalip}")'
        liste.append((t.count('\n', 0, x) + 1, eski, yeni))
        t = t[:x] + yeni + t[y:]
        konum = x + len(yeni)


if __name__ == '__main__':
    d = sys.argv[1:]
    kuru = '-n' in d
    for f in (x for x in d if x != '-n'):
        t = open(f, encoding='utf-8').read()
        y, l = cevir(t)
        for s, e, n in l:
            if len(e) + 5 != len(n):
                print(f'{f}:{s}: {e}\n    → {n}')
        print(f'{len(l):5} {f}')
        if not kuru:
            open(f, 'w', encoding='utf-8').write(y)
