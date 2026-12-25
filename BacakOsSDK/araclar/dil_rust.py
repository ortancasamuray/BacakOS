#!/usr/bin/env python3
"""Rust kaynağındaki Türkçe arayüz yazılarını `tr("…")`/`trf("…", …)` yapar.

    dil_rust.py [-n] [+Kur +Medya …] [-yazı …] dosya.rs…      (-n: yazmadan listele)

Türkçe harf içermeyen dizgeler (`"Kur"`, `"Package"`) ancak `+` ile
verilirse çevrilir; ötekiler "ASCII" satırında listelenir. `-yazı` Türkçe
harfli bir dizgeyi dışarıda bırakır. `@dosya`: her satırı bir `+`/`-` öğesi.

`tr` aldığı dizgenin türünü değiştirmediği için (`&'static str`) dönüşüm
sabitler ve kalıplar dışında her yerde derlenir. Çevrilemeyen yerler
(const/static, match kalıbı, karşılaştırma) "ELLE" diye listelenir.
`// dil: yok` ile biten satırlar atlanır.
"""
import re
import sys

from dil_cevir import TOK, cevir as bicimler, test_basi
from dil_slint import yazi_mi

GUNLUK = re.compile(r'\b(e?print(ln)?|log::\w+|(tracing::)?(info|warn|error|debug|trace)|expect|assert\w*|debug_assert\w*|panic|unreachable|todo|include_\w+|env|option_env|concat|cfg)!?\s*\(\s*$')
GUNLUK_IC = re.compile(r'\b(e?print(ln)?|log::\w+|(tracing::)?(info|warn|error|debug|trace)|assert\w*|panic|unreachable)!\s*\(')


def sabitler(t):
    """const/static öğelerinin aralıkları."""
    v = []
    for m in re.finditer(r'^\s*(?:pub(?:\([^)]*\))? )?(?:const|static) \w+\s*:', t, re.M):
        i, der = m.end(), 0
        while True:
            k = TOK.match(t, i)
            if k:
                i = k.end()
                continue
            c = t[i]
            if c in '([{':
                der += 1
            elif c in ')]}':
                der -= 1
            elif c == ';' and der == 0:
                break
            i += 1
        v.append((m.start(), i))
    return v


def ic(t, a, desen):
    """`a` konumu, `desen`e uyan bir çağrının parantezleri içinde mi?"""
    for m in desen.finditer(t, max(0, a - 1500), a):
        i, der = m.end(), 1
        while i < a and der:
            k = TOK.match(t, i)
            if k:
                i = k.end()
                continue
            der += (t[i] in '([{') - (t[i] in ')]}')
            i += 1
        if der:
            return True
    return False


TRH = re.compile(r'[çğıöşüÇĞİÖŞÜ]')


def cevir(t, kabul=(), haric=(), ad='trf', ascii=None):
    ascii = {} if ascii is None else ascii

    def uygun(s):
        yalin = re.sub(r'\{[^}]*\}', '', s)
        if s in haric or '<?xml' in s or '=\\"' in s or not yazi_mi(yalin):
            return False
        if TRH.search(yalin) or s in kabul:
            return True
        ascii[s] = None
        return False
    t, n = bicimler(t, ad, uygun)
    son = test_basi(t)
    sbt = sabitler(t)
    blok = [m.span() for m in re.finditer(r'// dil: tablo-blok.*?// dil: son', t, re.S)]
    cikti, k, liste, elle = [], 0, [], []
    for m in TOK.finditer(t, 0, son):
        s = m['s']
        if s is None:
            continue
        a, b = m.span()
        if re.search(r'\b(trf|trt|tr)\(\s*$', t[max(0, a - 60):a]) or not uygun(s):
            continue
        if any(x <= a < y for x, y in blok):
            continue
        satir = t.count('\n', 0, a) + 1
        ss = t.rfind('\n', 0, a) + 1
        tam = t[ss:t.find('\n', b)]
        on = t[ss:a]
        if 'dil: yok' in tam or re.match(r'\s*#!?\[', on):
            continue
        uz = t[max(0, a - 200):a]
        if re.search(r'\b(trf|trt|tr)\(\s*$', uz) or GUNLUK.search(uz) or ic(t, a, GUNLUK_IC):
            continue
        if any(x <= a < y for x, y in sbt):
            elle.append((satir, 'SABİT', s))
            continue
        sonra = t[b:b + 60]
        if re.match(r'\s*(=>|\|(?!\|))', sonra) or re.search(r'(^|\s)\|\s*$', uz) and re.match(r'\s*(=>|\||\))', sonra):
            elle.append((satir, 'KALIP', s))
            continue
        if re.search(r'(==|!=)\s*&?$', uz) or re.match(r'\s*(==|!=)', sonra) or re.search(r'(contains|starts_with|ends_with|find|split|strip_prefix|strip_suffix|trim_start_matches|trim_end_matches|replace|split_once|get|eq|var|var_os|remove|arg|insert|join)\(&?\s*$', uz):
            elle.append((satir, 'KARŞI', s))
            continue
        if re.search(r'\b(format|write|writeln|bail|anyhow|vec)!\([^"]*$', uz) and not re.search(r'vec!\[?[^"]*$', uz) and '{' in s:
            elle.append((satir, 'BİÇİM', s))
            continue
        cikti.append(t[k:a] + f'tr({t[a:b]})')
        k = b
        liste.append((satir, s))
    cikti.append(t[k:])
    return ''.join(cikti), n, liste, elle


def ice_aktar(t, yol):
    """Kullanılan işlevler için `use` satırı ekler ya da günceller."""
    t = re.sub(rf'^use {re.escape(yol)}::(\{{[^}}]*\}}|\w+);\n', '', t, flags=re.M)
    govde = t[:test_basi(t)]
    ad = [a for a in ('cozumle', 'tr', 'trf', 'trt') if re.search(rf'(?<![\w.:]){a}\(', govde) and not re.search(rf'\bfn {a}\b', t)]
    if not ad:
        return t
    s = f'use {yol}::{ad[0] if len(ad) == 1 else "{" + ", ".join(ad) + "}"};\n'
    m = re.search(r'^use ', t, re.M)
    if m and m.start() < len(govde):
        return t[:m.start()] + s + t[m.start():]
    # Başlık yorumundan sonra.
    m = re.match(r'(?:\s*(?://[^\n]*|#!\[[^\n]*)\n)*\n?', t)
    return t[:m.end()] + s + '\n' + t[m.end():]


def ogeler(d):
    kabul, haric, dosya = set(), set(), []
    for x in d:
        if x.startswith('@'):
            k, h, _ = ogeler(open(x[1:], encoding='utf-8').read().split('\n'))
            kabul |= k
            haric |= h
        elif x.startswith('+'):
            kabul.add(x[1:])
        elif x.startswith('-') and x != '-n':
            haric.add(x[1:])
        elif x != '-n':
            dosya.append(x)
    return kabul, haric, dosya


if __name__ == '__main__':
    kabul, haric, dosyalar = ogeler(sys.argv[1:])
    kuru = '-n' in sys.argv
    yol = next((x[4:] for x in sys.argv if x.startswith('use=')), 'bacak_sdk::dil')
    dosyalar = [x for x in dosyalar if not x.startswith('use=')]
    for f in dosyalar:
        if not f:
            continue
        t = open(f, encoding='utf-8').read()
        asc = {}
        y, n, l, e = cevir(t, kabul, haric, ascii=asc)
        if not (n or l or e or asc):
            continue
        print(f'## {f}: {n} biçim, {len(l)} yazı, {len(e)} elle')
        if kuru:
            for s, x in l:
                print(f'  {s} {x}'[:160])
        for s, tur, x in e:
            print(f'  ELLE {tur} {s} {x}'[:160])
        if asc and kuru:
            print('  ASCII ' + ' | '.join(asc))
        if not kuru and y != t:
            y = re.sub(r'write!\((\w+), (tr\("(?:[^"\\]|\\.)*"\))\)', r'\1.write_str(\2)', y)
            y = ice_aktar(y, yol)
            open(f, 'w', encoding='utf-8').write(y)
