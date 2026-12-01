# Dilsiz harita verisi

`assets/map/turkiye.bin` (81 il) ve `assets/map/dunya.bin` (175 ülke)
Natural Earth verisinden üretilir:

- `ne_10m_admin_1_states_provinces.geojson` (il sınırları, 1:10m)
- `ne_110m_admin_0_countries.geojson` (ülke sınırları, 1:110m)

Kaynak: https://github.com/nvkelso/natural-earth-vector (`geojson/`).
Natural Earth verisi **kamu malıdır**; izin ya da atıf gerekmez
(“Made with Natural Earth”).

İl adları ve yedi coğrafi bölge `hazirla.py` içindeki plaka tablosundan
gelir (veri yalnız sınırlar için kullanılır). İl sınırları ~0,006°
toleransla sadeleştirilir, ülke adları verinin `NAME_TR` alanından alınır.
Antarktika ve açık deniz öğeleri alınmaz.

    python3 -I hazirla.py ne_10m_admin_1_states_provinces.geojson \
        ne_110m_admin_0_countries.geojson ../../assets/map
