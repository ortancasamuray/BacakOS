"""Oyun anonslarını videolardaki EMA Lightning sesiyle üretir.

Anons listesi oyunun kendisinden alınır (`terazibuyucu --anons-listesi`). EMA'da
duygu ayarı olmadığından canlılık üç yoldan sağlanır:
  1. biraz hızlı söyletme (SPEED),
  2. her anons için birçok tohum: faster-whisper metni doğru duyanlar arasından
     perdesi en çok inip çıkan ve sesi en güçlü olanı seçme,
  3. sox ile işleme: perdeyi biraz yükseltme (hız değişmez), tizleri açma,
     sıkıştırma; sonra tepe düzeyine getirme.
Sonuç 16 bit tek kanal WAV.

kullanım (EMA ortamıyla):
  ~/.cache/bacak-video/ema-venv/bin/python tools/anons_uret.py \
      target/release/terazibuyucu assets/ses [--hepsi]

Var olan kayıtlar atlanır; `--hepsi` hepsini yeniden üretir.
"""
import difflib
import os
import re
import subprocess
import sys
import wave

import numpy as np

SPEED = 1.12
SEEDS = [7, 1, 2, 3, 4, 5, 11, 13, 17, 21]
SOX_FX = ["gain", "-6", "pitch", "150", "treble", "+4", "3200",
          "compand", "0.003,0.12", "6:-70,-70,-40,-12,0,-4", "0", "-20", "0.005",
          "norm", "-0.5"]
from ema_lightning import EMA
from faster_whisper import WhisperModel

cto, out = sys.argv[1:3]
again = "--hepsi" in sys.argv[3:]
os.makedirs(out, exist_ok=True)
lines = subprocess.run([cto, "--anons-listesi"], capture_output=True, text=True, check=True).stdout
phrases = [l.split("\t", 1) for l in lines.splitlines() if "\t" in l]

tts = EMA()
whisper = WhisperModel("medium", device="cpu", compute_type="int8")
norm = lambda s: re.sub(r"[^a-zçğıöşü ]", "", s.replace("I", "ı").replace("İ", "i").lower()).strip()


def read(path):
    w = wave.open(path)
    rate, ch, width = w.getframerate(), w.getnchannels(), w.getsampwidth()
    raw = w.readframes(w.getnframes())
    if width == 2:
        a = np.frombuffer(raw, np.int16).astype(np.float32) / 32768
    elif width == 4:
        a = np.frombuffer(raw, np.int32).astype(np.float32) / 2**31
    else:
        raise SystemExit(f"{path}: {width * 8} bit desteklenmiyor")
    if ch > 1:
        a = a.reshape(-1, ch).mean(1)
    return a, rate


def heard(a, rate):
    x = a[:: max(1, rate // 16000)]  # Whisper 16 kHz bekler (48k → 16k)
    return "".join(s.text for s in whisper.transcribe(x, language="tr", beam_size=5)[0]).strip()


def liveliness(a, rate):
    """Perde oynaklığı (yarım ton cinsinden yayılım) + ses gücü."""
    win, hop = int(0.04 * rate), int(0.01 * rate)
    lo, hi = int(rate / 420), int(rate / 80)
    rms_all = np.sqrt(np.mean(a**2)) + 1e-9
    f0 = []
    for i in range(0, len(a) - win, hop):
        x = a[i:i + win] - a[i:i + win].mean()
        e = np.sqrt(np.mean(x**2))
        if e < rms_all * 0.6:
            continue
        ac = np.correlate(x, x, "full")[win - 1:]
        lag = lo + int(np.argmax(ac[lo:hi]))
        if ac[lag] > 0.45 * ac[0]:
            f0.append(rate / lag)
    if len(f0) < 5:
        return 0.0
    st = 12 * np.log2(np.array(f0))
    spread = np.percentile(st, 90) - np.percentile(st, 10)
    crest_db = 20 * np.log10(rms_all / (np.abs(a).max() + 1e-9))  # yüksek = daha dolu ses
    return float(spread) + 0.3 * float(crest_db)


def process(src, dst):
    subprocess.run(["sox", src, "-b", "16", "-c", "1", dst, *SOX_FX], check=True)


def trim(a, rate, thr=0.02, pad=0.04):
    idx = np.nonzero(np.abs(a) > thr)[0]
    if len(idx) == 0:
        return a
    p = int(pad * rate)
    return a[max(0, idx[0] - p): min(len(a), idx[-1] + p)]


tmp = os.path.join(out, ".aday.wav")
for file, text in phrases:
    if not again and os.path.exists(os.path.join(out, f"{file}.wav")):
        continue
    cands = []
    for seed in SEEDS:
        tts.say(text, speed=SPEED, seed=seed, path=tmp)
        a, rate = read(tmp)
        r = difflib.SequenceMatcher(None, norm(heard(a, rate)), norm(text)).ratio()
        cands.append((r, liveliness(a, rate), seed, a, rate))
    good = sorted([c for c in cands if c[0] >= 0.95], key=lambda c: -c[1])
    good += sorted([c for c in cands if c[0] < 0.95], key=lambda c: -c[0])
    raw = os.path.join(out, ".ham.wav")
    dst = os.path.join(out, f"{file}.wav")
    for r, live, seed, a, rate in good[:4]:
        with wave.open(raw, "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(rate)
            w.writeframes((trim(a, rate) / max(1e-6, np.abs(a).max()) * 0.8 * 32767).astype(np.int16).tobytes())
        process(raw, dst)
        b, rate = read(dst)
        h = heard(b, rate)
        r2 = difflib.SequenceMatcher(None, norm(h), norm(text)).ratio()
        if r2 >= 0.9:
            break
    print(f"{file:18} {r2:.2f} seed={seed:2} canlılık={live:4.1f} {len(b) / rate:4.2f} sn | {text} → {h}", flush=True)
for f in (tmp, os.path.join(out, ".ham.wav")):
    if os.path.exists(f):
        os.remove(f)
