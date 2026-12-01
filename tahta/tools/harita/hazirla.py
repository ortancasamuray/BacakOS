#!/usr/bin/env python3
"""Natural Earth GeoJSON → tahta'nın dilsiz harita verisi (assets/map/*.bin).

Kullanım:
    python3 -I hazirla.py <ne_10m_admin_1_states_provinces.geojson> \
        <ne_110m_admin_0_countries.geojson> <çıktı dizini>

Natural Earth verisi kamu malıdır (https://www.naturalearthdata.com).

Biçim (küçük uçlu):
    "HRT1", f32 boy0, f32 en0, f32 adım (derece / birim), u16 öğe sayısı;
    her öğe: u8 ad uzunluğu, ad (UTF-8), u8 grup, u8 kod, u16 halka sayısı;
    her halka: u16 nokta sayısı, noktalar (u16 x, u16 y) — boylam =
    boy0 + x·adım, enlem = en0 + y·adım.
"""

import json
import struct
import sys

# Plaka → (il adı, bölge). Bölgeler: 0 Marmara, 1 Ege, 2 Akdeniz,
# 3 İç Anadolu, 4 Karadeniz, 5 Doğu Anadolu, 6 Güneydoğu Anadolu.
ILLER = {
    1: ("Adana", 2), 2: ("Adıyaman", 6), 3: ("Afyonkarahisar", 1), 4: ("Ağrı", 5), 5: ("Amasya", 4),
    6: ("Ankara", 3), 7: ("Antalya", 2), 8: ("Artvin", 4), 9: ("Aydın", 1), 10: ("Balıkesir", 0),
    11: ("Bilecik", 0), 12: ("Bingöl", 5), 13: ("Bitlis", 5), 14: ("Bolu", 4), 15: ("Burdur", 2),
    16: ("Bursa", 0), 17: ("Çanakkale", 0), 18: ("Çankırı", 3), 19: ("Çorum", 4), 20: ("Denizli", 1),
    21: ("Diyarbakır", 6), 22: ("Edirne", 0), 23: ("Elazığ", 5), 24: ("Erzincan", 5), 25: ("Erzurum", 5),
    26: ("Eskişehir", 3), 27: ("Gaziantep", 6), 28: ("Giresun", 4), 29: ("Gümüşhane", 4), 30: ("Hakkari", 5),
    31: ("Hatay", 2), 32: ("Isparta", 2), 33: ("Mersin", 2), 34: ("İstanbul", 0), 35: ("İzmir", 1),
    36: ("Kars", 5), 37: ("Kastamonu", 4), 38: ("Kayseri", 3), 39: ("Kırklareli", 0), 40: ("Kırşehir", 3),
    41: ("Kocaeli", 0), 42: ("Konya", 3), 43: ("Kütahya", 1), 44: ("Malatya", 5), 45: ("Manisa", 1),
    46: ("Kahramanmaraş", 2), 47: ("Mardin", 6), 48: ("Muğla", 1), 49: ("Muş", 5), 50: ("Nevşehir", 3),
    51: ("Niğde", 3), 52: ("Ordu", 4), 53: ("Rize", 4), 54: ("Sakarya", 0), 55: ("Samsun", 4),
    56: ("Siirt", 6), 57: ("Sinop", 4), 58: ("Sivas", 3), 59: ("Tekirdağ", 0), 60: ("Tokat", 4),
    61: ("Trabzon", 4), 62: ("Tunceli", 5), 63: ("Şanlıurfa", 6), 64: ("Uşak", 1), 65: ("Van", 5),
    66: ("Yozgat", 3), 67: ("Zonguldak", 4), 68: ("Aksaray", 3), 69: ("Bayburt", 4), 70: ("Karaman", 3),
    71: ("Kırıkkale", 3), 72: ("Batman", 6), 73: ("Şırnak", 6), 74: ("Bartın", 4), 75: ("Ardahan", 5),
    76: ("Iğdır", 5), 77: ("Yalova", 0), 78: ("Karabük", 4), 79: ("Kilis", 6), 80: ("Osmaniye", 2),
    81: ("Düzce", 4),
}

KITALAR = {"Europe": 0, "Asia": 1, "Africa": 2, "North America": 3, "South America": 4, "Oceania": 5}


def rings_of(geometry):
    """Outer rings and holes of a (Multi)Polygon, as lists of (lon, lat)."""
    if geometry["type"] == "Polygon":
        polys = [geometry["coordinates"]]
    else:
        polys = geometry["coordinates"]
    return [ring for poly in polys for ring in poly]


def simplify(points, tol):
    """Douglas–Peucker on a closed ring (keeps the first point)."""
    if len(points) < 5 or tol <= 0:
        return points

    def dp(pts):
        if len(pts) < 3:
            return pts
        (x0, y0), (x1, y1) = pts[0], pts[-1]
        dx, dy = x1 - x0, y1 - y0
        n = (dx * dx + dy * dy) ** 0.5
        best, idx = -1.0, 0
        for i in range(1, len(pts) - 1):
            x, y = pts[i]
            d = abs(dy * (x - x0) - dx * (y - y0)) / n if n > 0 else ((x - x0) ** 2 + (y - y0) ** 2) ** 0.5
            if d > best:
                best, idx = d, i
        if best <= tol:
            return [pts[0], pts[-1]]
        return dp(pts[: idx + 1])[:-1] + dp(pts[idx:])

    # Split the ring at its farthest point so DP has two open halves.
    far = max(range(len(points)), key=lambda i: (points[i][0] - points[0][0]) ** 2 + (points[i][1] - points[0][1]) ** 2)
    out = dp(points[: far + 1])[:-1] + dp(points[far:])
    return out if len(out) >= 4 else points


def write(path, items, lon0, lat0, step):
    out = bytearray(b"HRT1")
    out += struct.pack("<fffH", lon0, lat0, step, len(items))
    points = 0
    for name, group, code, rings in items:
        b = name.encode("utf-8")
        out += struct.pack("<B", len(b)) + b + struct.pack("<BBH", group, code, len(rings))
        for ring in rings:
            q = []
            for lon, lat in ring:
                p = (round((lon - lon0) / step), round((lat - lat0) / step))
                if not q or q[-1] != p:
                    q.append(p)
            out += struct.pack("<H", len(q))
            for x, y in q:
                out += struct.pack("<HH", x, y)
            points += len(q)
    open(path, "wb").write(out)
    print(f"{path}: {len(items)} öğe, {points} nokta, {len(out)} bayt")


def main():
    prov, world, outdir = sys.argv[1], sys.argv[2], sys.argv[3]
    d = json.load(open(prov, encoding="utf-8"))
    items = []
    for f in d["features"]:
        p = f["properties"]
        if p.get("adm0_a3") != "TUR":
            continue
        code = int(p["iso_3166_2"].split("-")[1])
        name, region = ILLER[code]
        rings = [simplify(r, 0.006) for r in rings_of(f["geometry"])]
        rings = [r for r in rings if len(r) >= 4]
        items.append((name, region, code, rings))
    assert len(items) == 81, len(items)
    items.sort(key=lambda it: it[2])
    write(f"{outdir}/turkiye.bin", items, 25.0, 35.0, 0.001)

    w = json.load(open(world, encoding="utf-8"))
    items = []
    for f in w["features"]:
        p = f["properties"]
        if p["CONTINENT"] not in KITALAR:
            continue
        rings = [r for r in rings_of(f["geometry"]) if len(r) >= 4]
        # Keep Russia / Fiji etc. on one side of the antimeridian.
        rings = [[(min(max(lon, -180.0), 180.0), lat) for lon, lat in r] for r in rings]
        items.append((p["NAME_TR"] or p["NAME"], KITALAR[p["CONTINENT"]], 0, rings))
    items.sort(key=lambda it: it[0])
    write(f"{outdir}/dunya.bin", items, -180.0, -90.0, 0.01)


if __name__ == "__main__":
    main()
