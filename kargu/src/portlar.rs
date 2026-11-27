//! Açık portlar ve bağlantılar → süreç eşleme.
//!
//! `/proc/net/{tcp,tcp6,udp,udp6}` satırlarındaki soket inode'u, her sürecin
//! `/proc/<pid>/fd/*` → `socket:[inode]` bağlarıyla eşlenir. Başka
//! kullanıcıların fd'lerini görmek root (CAP_SYS_PTRACE + DAC) ister; root
//! değilken eşleşmeyen satırlar `surec: null` kalır.

use crate::proc::{self, Surec};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Proto {
    Tcp,
    Tcp6,
    Udp,
    Udp6,
}

impl Proto {
    pub fn ad(self) -> &'static str {
        match self {
            Proto::Tcp => "tcp",
            Proto::Tcp6 => "tcp6",
            Proto::Udp => "udp",
            Proto::Udp6 => "udp6",
        }
    }
    pub fn tcp_mi(self) -> bool {
        matches!(self, Proto::Tcp | Proto::Tcp6)
    }
    /// IPv4/IPv6 ayrımı olmadan aile adı (`tcp`/`udp`).
    pub fn aile(self) -> &'static str {
        if self.tcp_mi() {
            "tcp"
        } else {
            "udp"
        }
    }
}

pub const TCP_KURULU: u8 = 0x01;
pub const TCP_SYN_GONDERILDI: u8 = 0x02;
pub const TCP_DINLIYOR: u8 = 0x0A;
pub const UDP_BAGLI: u8 = 0x01;
pub const UDP_ACIK: u8 = 0x07;

#[derive(Clone, Debug, PartialEq)]
pub struct Soket {
    pub proto: Proto,
    pub yerel: SocketAddr,
    pub uzak: SocketAddr,
    pub durum: u8,
    pub uid: u32,
    pub inode: u64,
}

impl Soket {
    pub fn dinliyor_mu(&self) -> bool {
        if self.proto.tcp_mi() {
            self.durum == TCP_DINLIYOR
        } else {
            self.durum == UDP_ACIK && self.uzak.port() == 0
        }
    }
    /// Kurulmuş ya da kurulmakta olan, uzak ucu olan bağlantı.
    pub fn bagli_mi(&self) -> bool {
        if self.proto.tcp_mi() {
            matches!(self.durum, TCP_KURULU | TCP_SYN_GONDERILDI)
        } else {
            self.durum == UDP_BAGLI && self.uzak.port() != 0
        }
    }
    pub fn durum_adi(&self) -> &'static str {
        match (self.proto.tcp_mi(), self.durum) {
            (true, 0x01) => "KURULU",
            (true, 0x02) => "SYN_GÖNDERİLDİ",
            (true, 0x03) => "SYN_ALINDI",
            (true, 0x06) => "TIME_WAIT",
            (true, 0x08) => "CLOSE_WAIT",
            (true, 0x0A) => "DİNLİYOR",
            (false, 0x07) => "AÇIK",
            (false, 0x01) => "BAĞLI",
            _ => "DİĞER",
        }
    }
}

/// `0100007F` → 127.0.0.1 (çekirdek ağ sırasını yerel endian u32 olarak yazar).
fn ipv4_coz(hex: &str) -> Option<Ipv4Addr> {
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some(Ipv4Addr::from(n.to_le_bytes()))
}

fn ipv6_coz(hex: &str) -> Option<Ipv6Addr> {
    if hex.len() != 32 {
        return None;
    }
    let mut b = [0u8; 16];
    for i in 0..4 {
        let w = u32::from_str_radix(&hex[8 * i..8 * i + 8], 16).ok()?;
        b[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
    }
    Some(Ipv6Addr::from(b))
}

fn adres_coz(s: &str, v6: bool) -> Option<SocketAddr> {
    let (ip, port) = s.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let ip: IpAddr = if v6 { IpAddr::V6(ipv6_coz(ip)?) } else { IpAddr::V4(ipv4_coz(ip)?) };
    Some(SocketAddr::new(ip, port))
}

/// Bir `/proc/net/*` dosyasının metnini ayrıştırır.
pub fn ayristir(metin: &str, proto: Proto) -> Vec<Soket> {
    let v6 = matches!(proto, Proto::Tcp6 | Proto::Udp6);
    metin
        .lines()
        .skip(1)
        .filter_map(|satir| {
            let a: Vec<&str> = satir.split_whitespace().collect();
            if a.len() < 10 {
                return None;
            }
            Some(Soket {
                proto,
                yerel: adres_coz(a[1], v6)?,
                uzak: adres_coz(a[2], v6)?,
                durum: u8::from_str_radix(a[3], 16).ok()?,
                uid: a[7].parse().ok()?,
                inode: a[9].parse().ok()?,
            })
        })
        .collect()
}

pub fn soketleri_oku(kok: &Path) -> Vec<Soket> {
    let mut v = Vec::new();
    for (ad, p) in [("tcp", Proto::Tcp), ("tcp6", Proto::Tcp6), ("udp", Proto::Udp), ("udp6", Proto::Udp6)] {
        if let Ok(m) = std::fs::read_to_string(kok.join("net").join(ad)) {
            v.extend(ayristir(&m, p));
        }
    }
    v
}

/// `adr`'ye gelen TCP bağlantılarını kabul eden dinleyici soketin sahibi (uid).
/// Joker adreste (0.0.0.0, ::) ve IPv4-eşlemeli IPv6'da dinleyenler de sayılır.
pub fn dinleyen_sahibi(adr: SocketAddr) -> Option<u32> {
    let esit = |yerel: &SocketAddr| {
        if yerel.port() != adr.port() {
            return false;
        }
        let y = match yerel.ip() {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
            ip => ip,
        };
        y.is_unspecified() || y == adr.ip()
    };
    let mut adaylar = Vec::new();
    for (ad, p) in [("tcp", Proto::Tcp), ("tcp6", Proto::Tcp6)] {
        if let Ok(m) = std::fs::read_to_string(format!("/proc/net/{ad}")) {
            adaylar.extend(ayristir(&m, p).into_iter().filter(|s| s.dinliyor_mu() && esit(&s.yerel)));
        }
    }
    // Özgül adreste dinleyen jokerden önce gelir (çekirdek de onu seçer).
    adaylar.sort_by_key(|s| s.yerel.ip().is_unspecified());
    adaylar.first().map(|s| s.uid)
}

/// Soket inode → onu tutan her süreç ve fd'leri: `[(pid, [fd…])]`, pid sırasıyla.
pub type Sahipler = HashMap<u64, Vec<(i32, Vec<i32>)>>;

/// (pid, fd hedefleri) dizisinden sahip haritası (saf; test edilebilir).
pub fn sahipler_topla<I: IntoIterator<Item = (i32, Vec<(i32, String)>)>>(it: I) -> Sahipler {
    let mut h: Sahipler = HashMap::new();
    for (pid, fdler) in it {
        for (fd, hedef) in fdler {
            let Some(i) = proc::soket_inode(&hedef) else { continue };
            let v = h.entry(i).or_default();
            if let Some(j) = v.iter().position(|(p, _)| *p == pid) {
                v[j].1.push(fd);
            } else if v.len() < 64 {
                v.push((pid, vec![fd]));
            }
        }
    }
    for v in h.values_mut() {
        v.sort_by_key(|(p, _)| *p);
        for (_, f) in v.iter_mut() {
            f.sort_unstable();
        }
    }
    h
}

/// Soket inode → onu tutan süreçlerin hepsi (fork sonrası paylaşılan
/// soketlerde ebeveyn de çocuk da görünür; yalnız birine bakmak ters kabuğu
/// gözden kaçırır).
pub fn inode_haritasi() -> Sahipler {
    let mut pidler = proc::tum_pidler();
    pidler.sort_unstable();
    sahipler_topla(pidler.into_iter().map(|p| (p, proc::fd_hedefleri(p))))
}

#[derive(Clone, Debug)]
pub struct PortKaydi {
    pub soket: Soket,
    /// Birincil sahip (en küçük pid; genelde ebeveyn).
    pub surec: Option<Surec>,
    /// Soketi tutan bütün süreçler ve bu soketin onlardaki fd numaraları.
    pub sahipler: Vec<(Surec, Vec<i32>)>,
}

impl PortKaydi {
    pub fn json(&self) -> Value {
        let s = &self.soket;
        json!({
            "proto": s.proto.ad(),
            "yerel": s.yerel.to_string(),
            "uzak": s.uzak.to_string(),
            "durum": s.durum_adi(),
            "dinliyor": s.dinliyor_mu(),
            "uid": s.uid,
            "kullanici": proc::kullanici_adi(s.uid),
            "inode": s.inode,
            "surec": self.surec.as_ref().map(|p| p.json()),
            "sahip_sayisi": self.sahipler.len(),
        })
    }
}

/// Anlık tablo: dinleyenler ve bağlı soketler, süreçleriyle.
pub fn tablo() -> Vec<PortKaydi> {
    let soketler = soketleri_oku(Path::new("/proc"));
    let harita = inode_haritasi();
    let mut onbellek: HashMap<i32, Option<Surec>> = HashMap::new();
    soketler
        .into_iter()
        .filter(|s| s.dinliyor_mu() || s.bagli_mi())
        .map(|soket| {
            let sahipler: Vec<(Surec, Vec<i32>)> = harita
                .get(&soket.inode)
                .map(|v| {
                    v.iter()
                        .filter_map(|(pid, fdler)| {
                            let s = onbellek.entry(*pid).or_insert_with(|| Surec::oku(*pid)).clone()?;
                            Some((s, fdler.clone()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let surec = sahipler.first().map(|(s, _)| s.clone());
            PortKaydi { soket, surec, sahipler }
        })
        .collect()
}

/// IP genel internete mi açılıyor? (RFC1918, CGNAT, link-local, ULA hariç.)
pub fn genel_mi(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.is_multicast()
                || (o[0] == 100 && (64..128).contains(&o[1])))
        }
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return genel_mi(&IpAddr::V4(v4));
            }
            let s = v.segments();
            !(v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80)
        }
    }
}

pub fn tum_arayuzler_mi(ip: &IpAddr) -> bool {
    ip.is_unspecified()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:0277 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 23456 1 0000000000000000 100 0 0 10 0
   1: 0F02000A:A3F2 22D8B85D:01BB 01 00000000:00000000 02:000A7D7D 00000000  1000        0 98765 2 0000000000000000 20 4 30 10 -1
";
    const TCP6: &str = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000000000000000000000000000:0016 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 111 1 0000000000000000 100 0 0 10 0
   1: 00000000000000000000000001000000:0277 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 112 1 0000000000000000 100 0 0 10 0
";
    const UDP: &str = "   sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode ref pointer drops
  100: 00000000:14E9 00000000:0000 07 00000000:00000000 00:00000000 00000000   108        0 4321 2 0000000000000000 0
";

    #[test]
    fn tcp4_ayristirma() {
        let s = ayristir(TCP, Proto::Tcp);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].yerel, "127.0.0.1:631".parse().unwrap());
        assert!(s[0].dinliyor_mu());
        assert_eq!(s[0].inode, 23456);
        assert_eq!(s[1].yerel, "10.0.2.15:41970".parse().unwrap());
        assert_eq!(s[1].uzak, "93.184.216.34:443".parse().unwrap());
        assert!(s[1].bagli_mi());
        assert_eq!(s[1].uid, 1000);
    }

    #[test]
    fn tcp6_ve_udp() {
        let s = ayristir(TCP6, Proto::Tcp6);
        assert_eq!(s[0].yerel, "[::]:22".parse().unwrap());
        assert!(tum_arayuzler_mi(&s[0].yerel.ip()));
        assert_eq!(s[1].yerel, "[::1]:631".parse().unwrap());
        let u = ayristir(UDP, Proto::Udp);
        assert_eq!(u[0].yerel.port(), 5353);
        assert!(u[0].dinliyor_mu());
        assert!(!u[0].bagli_mi());
    }

    #[test]
    fn paylasilan_soketin_butun_sahipleri() {
        let h = sahipler_topla([
            (533, vec![(0, "socket:[77]".into()), (1, "socket:[77]".into()), (2, "/dev/null".into())]),
            (7, vec![(5, "socket:[77]".into()), (6, "pipe:[1]".into())]),
        ]);
        assert_eq!(h[&77], vec![(7, vec![5]), (533, vec![0, 1])]);
    }

    #[test]
    fn genel_adresler() {
        assert!(genel_mi(&"93.184.216.34".parse().unwrap()));
        assert!(!genel_mi(&"192.168.1.5".parse().unwrap()));
        assert!(!genel_mi(&"100.100.1.1".parse().unwrap()));
        assert!(!genel_mi(&"fd00::1".parse().unwrap()));
        assert!(!genel_mi(&"::ffff:10.0.0.1".parse().unwrap()));
        assert!(genel_mi(&"2a00:1450::1".parse().unwrap()));
    }
}
