// SPDX-License-Identifier: GPL-3.0-or-later
// Uzak Yönetim web panel. No framework, no inline script (strict CSP), and
// every server/agent-provided string goes into the DOM via textContent.
"use strict";

let csrf = "";
let refreshTimer = null;
const $ = (id) => document.getElementById(id);

// ---- language --------------------------------------------------------------
// The source language is Turkish. /dil.js (loaded first) sets window.DIL to
// { kod, secili, diller: [[code, name]…], katalog: { turkish: translation } }.

const LOCALE = DIL.kod === "tr" ? "tr-TR" : DIL.kod.replace("_", "-");
const CATALOG = new Map(Object.entries(DIL.katalog));
const tr = (s) => CATALOG.get(s) ?? s;

/** Fills `{}` (in order) or `{0}`, `{1}`… */
function fill(pattern, values) {
  let i = 0;
  return pattern.replace(/\{(\d*)\}/g, (_, n) => String(values[n === "" ? i++ : Number(n)] ?? ""));
}
/** Tagged template: tf`${ad} ekranı` looks up "{} ekranı". */
const tf = (parts, ...values) => fill(tr(parts.join("{}")), values);

/** Translates a finished message of the server, an agent or Kargu. */
function coz(s) {
  if (typeof s !== "string" || s.length > 500 || CATALOG.has(s)) return s && tr(s);
  let best = null;
  for (const [pattern, text] of CATALOG) {
    if (!pattern.includes("{}") || (best && pattern.length <= best.length)) continue;
    const parts = pattern.split("{}");
    if (!parts.some((p) => /\p{L}/u.test(p))) continue;
    const re = new RegExp(`^${parts.map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("([^]*?)")}$`);
    const m = re.exec(s);
    if (m) best = { length: pattern.length, text, values: m.slice(1).map(tr) };
  }
  return best ? fill(best.text, best.values) : s;
}

/** Translates the static page and fills the language menus. */
function translatePage() {
  document.documentElement.lang = LOCALE;
  document.documentElement.dir = DIL.kod === "ar" ? "rtl" : "ltr";
  document.title = tr(document.title);
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const s = n.data.trim();
    if (s && CATALOG.has(s)) n.data = n.data.replace(s, () => tr(s));
  }
  document.querySelectorAll("select.dil").forEach((sel) => {
    sel.setAttribute("aria-label", tr("Dil"));
    sel.replaceChildren(...[["", tr("Sistem dili")], ...DIL.diller].map(([kod, ad]) => {
      const o = document.createElement("option");
      o.value = kod;
      o.textContent = ad;
      return o;
    }));
    sel.value = DIL.secili;
    sel.addEventListener("change", () => {
      document.cookie = `uzy_dil=${sel.value}; path=/; secure; samesite=strict; max-age=${sel.value ? 31536000 : 0}`;
      location.reload();
    });
  });
}
translatePage();

function el(tag, attrs = {}, ...children) {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === "class") n.className = v;
    else if (k.startsWith("on")) n.addEventListener(k.slice(2), v);
    else if (v !== undefined && v !== null && v !== false) n.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children.flat()) {
    if (c === null || c === undefined || c === false) continue;
    n.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return n;
}

async function api(method, path, body) {
  const opts = { method, headers: {}, credentials: "same-origin" };
  if (method !== "GET") opts.headers["x-uzy-csrf"] = csrf;
  if (body !== undefined) {
    opts.headers["content-type"] = "application/json";
    opts.body = JSON.stringify(body);
  }
  const r = await fetch(path, opts);
  if (r.status === 401 && path !== "/api/giris" && path !== "/api/parola-kurtar") {
    showLogin();
    throw new Error(tr("Oturum sona erdi"));
  }
  const data = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(coz(data.hata) || tf`Hata ${r.status}`);
  return data;
}

const fmtTime = (s) => (s ? new Date(s * 1000).toLocaleString(LOCALE) : "—");
function ago(s) {
  if (!s) return tr("hiç");
  const d = Math.max(0, Math.floor(Date.now() / 1000 - s));
  if (d < 60) return tf`${d} sn önce`;
  if (d < 3600) return tf`${Math.floor(d / 60)} dk önce`;
  if (d < 86400) return tf`${Math.floor(d / 3600)} sa önce`;
  return fmtTime(s);
}

// ---- login -----------------------------------------------------------------

function showLogin() {
  clearInterval(refreshTimer);
  $("uygulama").hidden = true;
  $("kurulum").hidden = true;
  $("giris").hidden = false;
  showRecovery(false);
}

function showRecovery(on) {
  $("giris-formu").hidden = on;
  $("kurtarma-formu").hidden = !on;
  $("giris-hata").hidden = true;
  $("kurtarma-hata").hidden = true;
}

function showApp(name) {
  $("giris").hidden = true;
  $("kurulum").hidden = true;
  $("uygulama").hidden = false;
  $("yonetici").textContent = name;
  loadMachines();
  clearInterval(refreshTimer);
  refreshTimer = setInterval(loadMachines, 10000);
}

$("giris-formu").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  $("giris-hata").hidden = true;
  try {
    const r = await api("POST", "/api/giris", {
      kullanici: f.get("kullanici").trim(), parola: f.get("parola"), kod: f.get("kod").trim(),
    });
    csrf = r.csrf;
    e.target.reset();
    showApp(r.yonetici);
  } catch (err) {
    $("giris-hata").textContent = err.message;
    $("giris-hata").hidden = false;
  }
});

$("unuttum").addEventListener("click", () => showRecovery(true));
$("girise-don").addEventListener("click", () => showRecovery(false));

$("kurtarma-formu").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const hata = (msg) => { $("kurtarma-hata").textContent = msg; $("kurtarma-hata").hidden = false; };
  $("kurtarma-hata").hidden = true;
  if (f.get("yeni_parola") !== f.get("yeni_parola2")) return hata(tr("Yeni parolalar aynı değil."));
  try {
    const r = await api("POST", "/api/parola-kurtar", {
      kullanici: f.get("kullanici").trim(), kod: f.get("kod").trim(), yeni_parola: f.get("yeni_parola"),
    });
    csrf = r.csrf;
    e.target.reset();
    showApp(r.yonetici);
  } catch (err) {
    hata(err.message);
  }
});

$("cikis").addEventListener("click", async () => {
  try { await api("POST", "/api/cikis"); } catch (_) { /* already gone */ }
  csrf = "";
  showLogin();
});

// ---- tabs ------------------------------------------------------------------

document.querySelectorAll(".sekme").forEach((b) => b.addEventListener("click", () => {
  document.querySelectorAll(".sekme").forEach((x) => x.classList.toggle("etkin", x === b));
  for (const s of ["makineler", "pinler", "kargu", "denetim", "ayarlar"]) $(`sekme-${s}`).hidden = s !== b.dataset.sekme;
  if (b.dataset.sekme === "pinler") loadPins();
  if (b.dataset.sekme === "kargu") loadKargu();
  if (b.dataset.sekme === "denetim") loadAudit();
  if (b.dataset.sekme === "ayarlar") { loadSettings(); loadAdmins(); }
}));

// ---- machines grid ---------------------------------------------------------

let machines = [];
let karguSummary = {};

async function loadMachines() {
  let list;
  try { list = await api("GET", "/api/makineler"); } catch (_) { return; }
  try { karguSummary = await api("GET", "/api/kargu/ozet"); } catch (_) { karguSummary = {}; }
  machines = list;
  $("bos-filo").hidden = list.length > 0;
  $("izgara").replaceChildren(...list.map(machineCard));
  const total = Object.values(karguSummary).reduce((a, n) => a + n, 0);
  $("kargu-sayac").hidden = total === 0;
  $("kargu-sayac").textContent = String(total);
  fillMachineFilter();
}

function screenImg(m, cls = "ekran") {
  if (!m.son_ekran) return el("div", { class: cls }, tr("Görüntü yok"));
  return el("img", { class: cls, alt: tf`${m.ad} ekranı`, src: `/api/makineler/${m.id}/ekran?t=${m.son_ekran}` });
}

/** "Adı değiştir" button; when unusable it stays visible, saying why. */
function renameButton(m) {
  const why = m.iptal ? tr("Makine filodan çıkarılmış")
    : !m.cevrimici ? tr("Makine çevrimdışı")
    : m.politika?.bilgisayar_adi === undefined ? tr("Ajan bu özelliği desteklemiyor (uzakyonetim-ajan 0.1.0-14 ve sonrası gerekir)")
    : m.politika.bilgisayar_adi !== true ? tr("Makinenin yerel politikası ad değiştirmeyi kapatıyor")
    : "";
  return el("button", {
    disabled: why !== "",
    title: why || tr("Bilgisayarın adını (hostname) değiştir"),
    onclick: () => openRename(m),
  }, tr("Adı değiştir"));
}

/** Rename the computer (hostname) on the machine itself. */
function openRename(m) {
  const back = () => openScreen(m);
  const err = el("p", { class: "hata" });
  const input = el("input", { name: "ad", required: true, maxlength: 63, value: m.ad, pattern: "[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?", autocomplete: "off" });
  const form = el("form", { class: "kart" },
    el("label", {}, tr("Yeni bilgisayar adı"), input),
    el("p", { class: "soluk kucuk" },
      tr("İngilizce harf, rakam ve kısa çizgi; Türkçe harf, boşluk ve nokta olmaz (ör. tahta-12, Lab1-Sinif3). "),
      tr("Ad makinede hemen değişir; açık oturumlardaki bazı uygulamalar için oturumu kapatıp açmak ya da yeniden başlatmak gerekebilir.")),
    err,
    el("div", { class: "satir" },
      el("button", { class: "birincil", type: "submit" }, tr("Adı değiştir")),
      el("button", { type: "button", onclick: back }, tr("Vazgeç"))));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    err.textContent = "";
    const ad = input.value.trim();
    if (ad === m.ad) { err.textContent = tr("Ad aynı."); return; }
    try {
      const r = await api("POST", `/api/makineler/${m.id}/ad`, { ad });
      m.ad = r.ad;
      loadMachines();
      back();
    } catch (ex) { err.textContent = ex.message; }
  });
  openDialog(header(tf`${m.ad} — Bilgisayar adı`), form);
  input.focus();
  input.select();
}

// ---- Ağ ayarı (statik IP / DHCP) ------------------------------------------------

/** "Ağ" button; like "Adı değiştir", visible but disabled (with the reason). */
function networkButton(m) {
  const why = m.iptal ? tr("Makine filodan çıkarılmış")
    : !m.cevrimici ? tr("Makine çevrimdışı")
    : m.politika?.ag_ayari === undefined ? tr("Ajan bu özelliği desteklemiyor (uzakyonetim-ajan 0.1.0-15 ve sonrası gerekir)")
    : m.politika.ag_ayari !== true ? tr("Makinenin yerel politikası ağ ayarını kapatıyor")
    : "";
  return el("button", {
    disabled: why !== "",
    title: why || tr("Ethernet / Wi-Fi bağlantılarına statik IP ya da DHCP"),
    onclick: () => openNetwork(m),
  }, tr("IP değiştir"));
}

const NET_STATUS = {
  uygulaniyor: [tr("Uygulanıyor"), ""], uygulandi: [tr("Uygulandı"), "onay"],
  geri_alindi: [tr("Geri alındı"), "yonetici"], hata: [tr("Hata"), "onem-kritik"],
};

/** Network window: the machine's connections and their IPv4 settings. */
async function openNetwork(m) {
  const box = el("div", {}, el("p", { class: "soluk" }, tr("Bağlantılar yükleniyor…")));
  openDialog(header(tf`${m.ad} — IP ayarı`, el("button", { onclick: () => openNetwork(m) }, tr("Yenile")),
    el("button", { onclick: () => openScreen(m) }, tr("Geri"))), box);
  let r;
  try { r = await api("GET", `/api/makineler/${m.id}/ag`); }
  catch (e) { box.replaceChildren(el("p", { class: "hata" }, e.message)); return; }
  const parts = [];
  if (r.son) {
    const [label, cls] = NET_STATUS[r.son.durum] || [r.son.durum, ""];
    parts.push(el("p", { class: r.son.durum === "geri_alindi" || r.son.durum === "hata" ? "uyari" : "soluk kucuk" },
      tf`Son değişiklik (${fmtTime(r.son.zaman)}): `, el("span", { class: `rozet ${cls}` }, label), ` ${r.son.baglanti} — ${coz(r.son.ayrinti)}`));
  }
  if (!r.baglantilar.length) parts.push(el("p", { class: "soluk" }, tr("Ethernet ya da Wi-Fi bağlantısı yok.")));
  for (const c of r.baglantilar) parts.push(connectionCard(m, c));
  box.replaceChildren(...parts);
}

function connectionCard(m, c) {
  const gateway = (g) => (g ? ` · ${tf`ağ geçidi ${g}`}` : "");
  const method = c.yontem === "manual" ? tf`Statik: ${c.adresler.join(", ") || "—"}` + gateway(c.gecit)
    : c.yontem === "auto" ? tr("DHCP (otomatik)") : tf`Yöntem: ${c.yontem}`;
  const now = c.etkin
    ? tf`Şu an: ${c.gecerli_adresler.join(", ") || tr("adres yok")}` + gateway(c.gecerli_gecit)
    : tr("Etkin değil");
  const form = el("div");
  const card = el("div", { class: "kart" },
    el("div", { class: "satir" },
      el("strong", {}, c.ad),
      el("span", { class: "rozet" }, c.tur === "wifi" ? "Wi-Fi" : "Ethernet"),
      c.aygit ? el("span", { class: "soluk kucuk" }, c.aygit) : null,
      c.sunucu_yolu ? el("span", { class: "rozet onay", title: tr("Ajan sunucuya bu bağlantıdan ulaşıyor") }, tr("sunucu bağlantısı")) : null),
    el("div", { class: "soluk kucuk" }, now),
    el("div", { class: "soluk kucuk" }, method, c.dns.length ? ` · DNS ${c.dns.join(", ")}` : ""),
    el("div", { class: "satir" }, el("button", { onclick: () => form.replaceChildren(networkForm(m, c)) }, tr("Düzenle"))),
    form);
  return card;
}

function networkForm(m, c) {
  const statik = c.yontem === "manual";
  // DHCP'den geçerken bugünkü adres iyi bir başlangıç değeridir.
  const adres = (statik ? c.adresler[0] : c.gecerli_adresler[0]) || "";
  const gecit = (statik ? c.gecit : c.gecerli_gecit) || "";
  const err = el("p", { class: "hata" });
  const ipIn = el("input", { name: "adres", value: adres, placeholder: "192.168.1.50/24", autocomplete: "off" });
  const gwIn = el("input", { name: "gecit", value: gecit, placeholder: "192.168.1.1", autocomplete: "off" });
  const dnsIn = el("input", { name: "dns", value: c.dns.join(" "), placeholder: "192.168.1.1 8.8.8.8", autocomplete: "off" });
  const fields = el("div", {},
    el("label", {}, tr("IP adresi / ağ öneki"), ipIn),
    el("label", {}, tr("Ağ geçidi (boş bırakılabilir)"), gwIn),
    el("label", {}, tr("DNS sunucuları (boşlukla ayırın, en çok 3)"), dnsIn));
  const radio = (value, text, checked) => el("label", { class: "satir" },
    el("input", { type: "radio", name: `yontem-${c.uuid}`, value, checked, onchange: () => { fields.hidden = value === "dhcp"; } }), ` ${text}`);
  fields.hidden = !statik;
  const form = el("form", { autocomplete: "off" },
    radio("dhcp", tr("Otomatik (DHCP)"), !statik),
    radio("statik", tr("Statik IP"), statik),
    fields,
    c.sunucu_yolu
      ? el("p", { class: "uyari kucuk" },
          tr("Bu bağlantı sunucuyla iletişimde kullanılıyor: adres değişince makine kısa süre çevrimdışı görünür. "),
          tr("Yeni ayarla 60 saniye içinde sunucuya ulaşamazsa makine eski ayara kendiliğinden döner."))
      : el("p", { class: "soluk kucuk" }, c.etkin
          ? tr("Bağlantı kısa süre kopup yeniden kurulur. Sunucuya ulaşılamazsa eski ayara dönülür.")
          : tr("Bağlantı şu an etkin değil: ayar kaydedilir, bir sonraki bağlanmada geçerli olur.")),
    err,
    el("div", { class: "satir" },
      el("button", { class: "birincil", type: "submit" }, tr("Uygula")),
      el("button", { type: "button", onclick: () => form.remove() }, tr("Vazgeç"))));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    err.textContent = "";
    const dhcp = form.querySelector(`input[name="yontem-${c.uuid}"]:checked`).value === "dhcp";
    const ipv4 = dhcp ? { yontem: "dhcp" } : {
      yontem: "statik", adres: ipIn.value.trim(), gecit: gwIn.value.trim(),
      dns: dnsIn.value.split(/[\s,]+/).filter(Boolean),
    };
    const what = dhcp ? "DHCP" : tf`statik ${ipv4.adres}`;
    if (c.sunucu_yolu && !confirm(tf`${m.ad} — "${c.ad}" bağlantısı ${what} olarak ayarlansın mı?\n\nMakine kısa süre çevrimdışı görünecek; sunucuya ulaşamazsa 60 sn içinde eski ayara döner.`)) return;
    try {
      const r = await api("POST", `/api/makineler/${m.id}/ag`, { uuid: c.uuid, ad: c.ad, ipv4 });
      form.replaceChildren(el("p", { class: "soluk" }, r.etkin
        ? tf`Gönderildi: ${what}. Makine birkaç saniye içinde uygular; ${r.geri_alma_sn} sn içinde sunucuya ulaşamazsa eski ayara döner. Sonucu görmek için yaklaşık bir dakika sonra "Yenile"ye basın.`
        : tf`Kaydedildi: ${what} (bağlantı etkin olunca geçerli).`));
      if (!r.etkin) setTimeout(() => { if (form.isConnected) openNetwork(m); }, 1200);
    } catch (ex) { err.textContent = ex.message; }
  });
  return form;
}

function machineCard(m) {
  const users = el("button", { disabled: !m.cevrimici || m.iptal, onclick: (e) => { e.stopPropagation(); openUsers(m); } }, tr("Kullanıcılar"));
  const add = el("button", {
    class: "birincil", disabled: !canAddUser(m),
    title: canAddUser(m) ? tr("Bu bilgisayarda yeni oturum hesabı aç (Bacak Onay ile)") : tr("Makine çevrimdışı ya da yerel politikası hesap açmayı kapatıyor"),
    onclick: (e) => { e.stopPropagation(); openUsers(m, true); },
  }, tr("+ Kullanıcı ekle"));
  const kargu = karguClient(m)
    ? el("button", { onclick: (e) => { e.stopPropagation(); openKargu(m); } }, "Kargu")
    : null;
  return el("div", { class: `makine${m.iptal ? " iptal" : ""}`, onclick: () => openScreen(m) },
    screenImg(m),
    el("div", { class: "makine-bilgi" },
      el("div", { class: "ad" }, el("span", { class: `nokta${m.cevrimici ? " acik" : ""}` }), m.ad, m.iptal ? el("span", { class: "rozet" }, tr("iptal")) : null),
      el("div", { class: "soluk kucuk" },
        m.cevrimici ? tr("Çevrimiçi") : tf`Son görülme: ${ago(m.son_gorulme)}`,
        " · ", m.son_ekran ? (m.son_ekran_oturum ? tf`Oturum: ${m.son_ekran_oturum}` : tr("Giriş ekranı")) : "—"),
      el("div", { class: "soluk kucuk" }, m.isletim_sistemi || ""),
      karguLine(m),
      el("div", { class: "satir" }, add, users, kargu)));
}

// ---- Kargu -------------------------------------------------------------------

const karguClient = (m) => m.kargu?.kip === "istemci";
const ACTION_NAMES = {
  sureci_sonlandir: tr("Süreci sonlandır"), cihazi_engelle: tr("Cihazı engelle"), karantina: tr("Karantinaya al"),
  cihaza_izin_ver: tr("Cihaza izin ver"), izin_listesine_ekle: tr("İzin listesine ekle"),
};
const PROTECTIVE = ["sureci_sonlandir", "cihazi_engelle", "karantina"];
/** Whether the machine's own Kargu setting lets the server ask for this action. */
function actionAllowed(m, action) {
  if (!m || !karguClient(m) || !m.cevrimici) return false;
  if (m.kargu.uzak_eylem === "hepsi") return action in ACTION_NAMES;
  return m.kargu.uzak_eylem === "koruyucu" && PROTECTIVE.includes(action);
}
const onemBadge = (o) => el("span", { class: `rozet onem-${o}` }, tr(o));

function karguLine(m) {
  if (!m.kargu) return null;
  if (!karguClient(m)) return el("div", { class: "soluk kucuk" }, tr("Kargu: bağımsız (olaylar makinede kalır)"));
  const n = karguSummary[m.id] || 0;
  return el("div", { class: "kucuk" }, tr("Kargu: "),
    n ? el("span", { class: "rozet onem-kritik" }, tf`${n} önemli olay (24 sa)`) : el("span", { class: "soluk" }, tr("son 24 saatte önemli olay yok")));
}

function fillMachineFilter() {
  const sel = $("kargu-makine");
  const cur = sel.value;
  sel.replaceChildren(el("option", { value: "" }, tr("Tüm makineler")),
    ...machines.filter((m) => m.kargu).map((m) => el("option", { value: m.id }, m.ad)));
  sel.value = machines.some((m) => m.id === cur) ? cur : "";
}

function eventRows(rows, showMachine = true) {
  return rows.map((r) => el("tr", { class: "tikla", onclick: () => openKarguEvent(r) },
    el("td", { class: "kucuk" }, fmtTime(Math.floor(r.zaman_ms / 1000))),
    showMachine ? el("td", {}, r.makine_ad) : null,
    el("td", {}, onemBadge(r.onem), el("span", { class: "soluk kucuk" }, ` ${r.skor}`)),
    el("td", {}, r.baslik, el("div", { class: "soluk kucuk" }, r.tur)),
    el("td", { class: "kucuk" }, r.ozne)));
}

async function loadKargu() {
  const q = new URLSearchParams({ onem: $("kargu-onem").value, adet: "300" });
  if ($("kargu-makine").value) q.set("makine", $("kargu-makine").value);
  try {
    const rows = await api("GET", `/api/kargu/olaylar?${q}`);
    $("kargu-bos").hidden = rows.length > 0;
    $("kargu-satirlari").replaceChildren(...eventRows(rows));
  } catch (_) { /* 401 handled */ }
}
$("kargu-yenile").addEventListener("click", loadKargu);
$("kargu-makine").addEventListener("change", loadKargu);
$("kargu-onem").addEventListener("change", loadKargu);

async function runAction(m, action, target, status) {
  if (!confirm(tf`${m.ad}: ${ACTION_NAMES[action]} — ${target}\nEylem makinede hemen uygulanır ve denetim kaydına yazılır.`)) return;
  status.textContent = tr("Uygulanıyor…");
  status.className = "soluk";
  try {
    const r = await api("POST", `/api/makineler/${m.id}/kargu/eylem`, { eylem: action, hedef: target });
    status.textContent = `✓ ${coz(r.mesaj || "tamam")}`;
  } catch (e) {
    status.textContent = e.message;
    status.className = "hata";
  }
}

function actionButton(m, action, target, status, label) {
  if (!actionAllowed(m, action)) return null;
  return el("button", { class: action === "sureci_sonlandir" || action === "karantina" ? "tehlike" : "",
    onclick: () => runAction(m, action, target, status) }, label || ACTION_NAMES[action]);
}

/** One event: assessment, reason, suggested actions (as far as the machine allows) and raw data. */
function openKarguEvent(r) {
  const m = machines.find((x) => x.id === r.makine);
  const o = r.kayit?.olay || {};
  const d = r.kayit?.degerlendirme || {};
  const status = el("p", { class: "soluk" });
  const steps = (d.adimlar || []).filter((a) => a.eylem in ACTION_NAMES && a.hedef);
  const blocked = steps.length && !steps.some((a) => actionAllowed(m, a.eylem));
  openDialog(
    header(`${r.makine_ad} — ${coz(o.baslik || r.tur)}`, m && karguClient(m) ? el("button", { onclick: () => openKargu(m) }, tr("Makinenin Kargu'su")) : null),
    el("p", {}, onemBadge(r.onem), " ", tf`skor ${r.skor}`, ` · ${fmtTime(Math.floor(r.zaman_ms / 1000))} · `, d.kaynak === "yz" ? tf`YZ (${d.model || "?"})` : tr("kural motoru")),
    d.ozet ? el("p", {}, d.ozet) : null,
    d.neden ? el("p", { class: "soluk" }, coz(d.neden)) : null,
    steps.length ? el("h3", {}, tr("Önerilen adımlar")) : null,
    ...steps.map((a) => el("div", { class: "satir" },
      actionButton(m, a.eylem, a.hedef, status),
      el("span", { class: "kucuk" }, a.aciklama || ""), el("span", { class: "soluk kucuk" }, a.hedef))),
    blocked ? el("p", { class: "uyari kucuk" }, m?.cevrimici === false
      ? tr("Makine çevrimdışı.")
      : tf`Bu makinenin yerel Kargu ayarı (uzak_eylem = ${m?.kargu?.uzak_eylem || "?"}) bu eylemleri sunucuya açmıyor.`) : null,
    status,
    el("h3", {}, tr("Ayrıntı")),
    el("pre", { class: "veri" }, JSON.stringify({ tur: o.tur, ozne: o.ozne, veri: o.veri, isaretler: o.isaretler }, null, 2)));
}

/** A machine's Kargu: live status, ports, devices, quarantine and its events. */
function openKargu(m) {
  const body = el("div");
  const status = el("p", { class: "soluk" });
  const views = { olaylar: tr("Olaylar"), durum: tr("Durum"), portlar: tr("Portlar"), cihazlar: tr("Cihazlar"), karantina: tr("Karantina") };
  const buttons = Object.entries(views).map(([k, v]) => el("button", { onclick: () => show(k) }, v));
  async function show(view) {
    buttons.forEach((b, i) => b.classList.toggle("birincil", Object.keys(views)[i] === view));
    status.textContent = "";
    body.replaceChildren(el("p", { class: "soluk" }, tr("Yükleniyor…")));
    try {
      if (view === "olaylar") {
        const rows = await api("GET", `/api/kargu/olaylar?${new URLSearchParams({ makine: m.id, adet: "200" })}`);
        body.replaceChildren(rows.length
          ? el("table", { class: "tablo" }, el("tbody", {}, eventRows(rows, false)))
          : el("p", { class: "soluk" }, tr("Kayıtlı olay yok.")));
        return;
      }
      const v = await api("GET", `/api/makineler/${m.id}/kargu/sorgu/${view}`);
      body.replaceChildren(renderView(m, view, v, status));
    } catch (e) {
      body.replaceChildren(el("p", { class: "hata" }, e.message));
    }
  }
  const allowed = { hayir: tr("yalnız izleme"), koruyucu: tr("koruyucu eylemler"), hepsi: tr("tüm eylemler") }[m.kargu?.uzak_eylem] || "?";
  openDialog(header(tf`${m.ad} — Kargu`, el("button", { onclick: () => openScreen(m) }, tr("Ekran"))),
    el("p", { class: "soluk kucuk" }, tf`Kargu ${m.kargu?.surum || ""} · istemci kipi · sunucuya izin verilen: ${allowed}`),
    el("div", { class: "satir" }, ...buttons), status, body);
  show("olaylar");
}

function renderView(m, view, v, status) {
  const table = (head, rows) => rows.length
    ? el("table", { class: "tablo" }, el("thead", {}, el("tr", {}, ...head.map((h) => el("th", {}, h)))), el("tbody", {}, rows))
    : el("p", { class: "soluk" }, tr("Kayıt yok."));
  if (view === "durum") {
    const n = v.son_24_saat?.onem || {};
    return el("div", {},
      el("p", {}, tf`Kargu ${v.surum} · ${Math.floor((v.calisma_suresi_sn || 0) / 3600)} saattir çalışıyor`),
      el("p", {}, tf`Son 24 saat: ${n.kritik || 0} kritik · ${n["yüksek"] || 0} yüksek · ${n.orta || 0} orta`),
      el("p", {}, tf`Politika: USB ${v.politika?.usb} · çalıştırma ${v.politika?.calistirma}`),
      el("p", {}, tf`Sertlik: ${v.sertlik?.uygun}/${v.sertlik?.toplam} ayar uygun · YZ: ${v.yz_ayar?.etkin ? v.yz_ayar.model : tr("kapalı")}`));
  }
  if (view === "portlar") {
    const list = (v.liste || []).filter((p) => p.dinliyor || p.durum === "KURULU" || p.durum === "BAĞLI");
    return table([tr("Proto"), tr("Yerel"), tr("Uzak"), tr("Durum"), tr("Süreç"), ""], list.map((p) => el("tr", {},
      el("td", {}, p.proto), el("td", {}, p.yerel), el("td", {}, p.dinliyor ? "—" : p.uzak), el("td", {}, p.durum),
      el("td", {}, p.surec ? `${p.surec.ad} (${p.surec.pid}) · ${p.surec.kullanici}` : "—"),
      // Not the agent itself: that would only cut this very connection.
      el("td", {}, p.surec && p.surec.baslangic != null && p.surec.yol !== "/usr/bin/uzakyonetim-ajan"
        ? actionButton(m, "sureci_sonlandir", `${p.surec.pid}:${p.surec.baslangic}`, status, tr("Sonlandır")) : null))));
  }
  if (view === "cihazlar") {
    return table([tr("Cihaz"), tr("Kimlik"), tr("Veri yolu"), tr("Durum"), ""], (v.liste || []).map((c) => el("tr", {},
      el("td", {}, c.ad, el("div", { class: "soluk kucuk" }, (c.siniflar || []).join(", "))),
      el("td", {}, c.kimlik), el("td", {}, c.veri_yolu),
      el("td", {}, c.yetkili ? "etkin" : el("span", { class: "hata" }, "engelli"), c.izinli ? el("span", { class: "rozet" }, " izinli") : null),
      el("td", {}, c.yetkili ? actionButton(m, "cihazi_engelle", c.veri_yolu, status, tr("Engelle"))
        : actionButton(m, "cihaza_izin_ver", c.veri_yolu, status, tr("İzin ver"))))));
  }
  return table([tr("Dosya"), tr("Kaynak"), tr("Zaman"), tr("Boyut")], (v.liste || []).map((k) => el("tr", {},
    el("td", {}, k.ad), el("td", { class: "kucuk" }, k.kaynak), el("td", { class: "kucuk" }, fmtTime(Math.floor((k.zaman_ms || 0) / 1000))),
    el("td", { class: "kucuk" }, tf`${Math.round((k.boy || 0) / 1024)} KiB`))));
}

/** A new account can be opened only on a reachable machine whose local policy allows it. */
const canAddUser = (m) => m.cevrimici && !m.iptal && m.politika?.hesap_acma !== false;

// ---- dialog ----------------------------------------------------------------

function openDialog(...content) {
  $("pencere-icerik").replaceChildren(...content.filter((c) => c !== null && c !== undefined));
  if (!$("pencere").open) $("pencere").showModal();
}
const closeDialog = () => $("pencere").close();
const header = (title, ...extra) =>
  el("div", { class: "pencere-ust" }, el("h2", {}, title), ...extra, el("button", { onclick: closeDialog }, tr("Kapat")));

/** Screen window: live/history screenshots and the machine itself. */
async function openScreen(m) {
  let big = screenImg(m);
  const history = el("div", { class: "gecmis" });
  const status = el("p", { class: "soluk kucuk" });
  const shoot = el("button", { disabled: !m.cevrimici, onclick: async () => {
    shoot.disabled = true;
    try {
      const r = await api("POST", `/api/makineler/${m.id}/ekran-al`);
      m.son_ekran = r.zaman;
      openScreen(m);
    } catch (e) { status.textContent = e.message; shoot.disabled = false; }
  } }, tr("Şimdi ekran al"));
  const users = el("button", { disabled: !m.cevrimici || m.iptal, onclick: () => openUsers(m) }, tr("Kullanıcılar"));
  const revoke = el("button", { class: "tehlike", disabled: m.iptal, onclick: async () => {
    if (!confirm(tf`${m.ad} filodan çıkarılsın mı? Ajanın sertifikası iptal edilir; yeniden eklemek için yeni katılım kodu gerekir.`)) return;
    try { await api("POST", `/api/makineler/${m.id}/iptal`); closeDialog(); loadMachines(); } catch (e) { status.textContent = e.message; }
  } }, tr("Filodan çıkar"));

  openDialog(
    header(tf`${m.ad} — Ekran`, shoot, users, revoke),
    m.iptal ? null : computerBox(m),
    big, history, status,
    el("p", { class: "soluk kucuk" }, tf`${m.isletim_sistemi || ""} · ajan ${m.ajan_surumu || "?"} · kayıt ${fmtTime(m.kayit_zamani)}`),
    policyLine(m.politika));

  api("GET", `/api/makineler/${m.id}/gecmis`).then((ts) => {
    history.replaceChildren(...ts.slice(0, 30).map((t) => el("button", { onclick: () => {
      const img = el("img", { class: "ekran", alt: tr("geçmiş"), src: `/api/makineler/${m.id}/gecmis/${t}` });
      big.replaceWith(img);
      big = img;
    } }, new Date(t * 1000).toLocaleTimeString(LOCALE))));
  }).catch(() => {});
}

/** Machine window: the computer's name and IP addresses, each with its change button. */
function computerBox(m) {
  const ips = el("span", {}, "—");
  if (m.cevrimici && m.politika?.ag_ayari === true) {
    ips.textContent = tr("yükleniyor…");
    api("GET", `/api/makineler/${m.id}/ag`).then((r) => {
      const active = r.baglantilar.filter((c) => c.etkin && c.gecerli_adresler.length);
      ips.replaceChildren(...(active.length ? active.map((c, i) => el("span", {},
        i ? " · " : "",
        el("strong", {}, c.gecerli_adresler.map((a) => a.split("/")[0]).join(", ")),
        el("span", { class: "soluk kucuk" }, ` ${c.tur === "wifi" ? "Wi-Fi" : "Ethernet"}${c.yontem === "manual" ? `, ${tr("statik")}` : c.yontem === "auto" ? ", DHCP" : ""}`)))
        : [tr("adres yok")]));
    }).catch((e) => { ips.textContent = e.message; });
  } else if (!m.cevrimici) {
    ips.textContent = tr("makine çevrimdışı");
  } else {
    ips.textContent = tr("ajan bildirmiyor (uzakyonetim-ajan 0.1.0-15 ve sonrası)");
  }
  const row = (label, value, button) => el("div", { class: "satir bilgisayar-satir" },
    el("span", { class: "soluk etiket" }, label), el("span", { class: "deger" }, value), button);
  return el("div", { class: "kart bilgisayar" },
    row(tr("Bilgisayar adı"), el("strong", {}, m.ad), renameButton(m)),
    row("IP adresi", ips, networkButton(m)));
}

/** Users window: accounts on the machine, Bacak Onay, new account. */
function openUsers(m, focusNew = false) {
  const box = el("div", {}, el("p", { class: "soluk" }, tr("Kullanıcılar yükleniyor…")));
  const form = accountForm(m);
  openDialog(
    header(tf`${m.ad} — Kullanıcılar`, el("button", { onclick: () => openScreen(m) }, tr("Ekran"))),
    policyLine(m.politika),
    el("div", { class: "iki-sutun" }, box, form));
  loadUsers(m, box);
  if (focusNew) {
    form.scrollIntoView({ block: "nearest" });
    form.querySelector("input[name=kullanici]").focus();
  }
}

function policyLine(p) {
  if (!p || p.hesap_acma === undefined) return null;
  const off = [["hesap_acma", tr("hesap açma")], ["hesap_silme", tr("hesap silme")], ["bacakonay", "Bacak Onay"], ["ekran_izleme", tr("ekran izleme")], ["bilgisayar_adi", tr("bilgisayar adı")], ["ag_ayari", tr("ağ ayarı")]]
    .filter(([k]) => p[k] === false).map(([, v]) => v);
  return off.length ? el("p", { class: "uyari kucuk" }, tf`Bu makinenin yerel politikası kapalı tutuyor: ${off.join(", ")}`) : null;
}

async function loadUsers(m, box) {
  try {
    const list = await api("GET", `/api/makineler/${m.id}/kullanicilar`);
    const rows = list.map((u) => el("tr", {},
      el("td", {}, u.kullanici, u.tam_ad ? el("div", { class: "soluk kucuk" }, u.tam_ad) : null),
      el("td", {}, u.bacakonay ? el("span", { class: "rozet onay" }, "Bacak Onay") : el("span", { class: "rozet" }, tr("yalnız parola")),
        u.yonetici ? el("span", { class: "rozet yonetici" }, tr(" yönetici")) : null),
      el("td", { class: "satir" }, u.bacakonay
        ? el("button", { onclick: () => removeTotp(m, u.kullanici, box) }, tr("Bacak Onay kaldır"))
        : el("button", { onclick: () => beginTotp(m, u.kullanici) }, tr("Bacak Onay kur")),
        u.yonetici ? null : el("button", { class: "tehlike", onclick: () => deleteAccount(m, u.kullanici, box) }, tr("Sil")))));
    box.replaceChildren(rows.length
      ? el("table", { class: "tablo" }, el("tbody", {}, rows))
      : el("p", { class: "soluk" }, tr("Normal kullanıcı yok.")));
  } catch (e) {
    box.replaceChildren(el("p", { class: "hata" }, e.message));
  }
}

async function removeTotp(m, user, box) {
  if (!confirm(tf`${user} için Bacak Onay kaldırılsın mı? Giriş yalnız parolayla yapılır.`)) return;
  try { await api("POST", `/api/makineler/${m.id}/bacakonay/kaldir`, { kullanici: user }); loadUsers(m, box); }
  catch (e) { alert(e.message); }
}

async function deleteAccount(m, user, box) {
  if (!confirm(tf`${user} hesabı ${m.ad} makinesinden silinsin mi?\nEv dizini ve içindeki tüm dosyalar da silinir; geri alınamaz.`)) return;
  try { await api("POST", `/api/makineler/${m.id}/hesap/sil`, { kullanici: user }); loadUsers(m, box); }
  catch (e) { alert(e.message); }
}

function accountForm(m) {
  const err = el("p", { class: "hata" });
  const form = el("form", { class: "kart", autocomplete: "off" },
    el("h3", {}, tr("Yeni hesap")),
    el("label", {}, tr("Kullanıcı adı"), el("input", { name: "kullanici", required: true, pattern: "[a-z_][a-z0-9_-]{0,31}", placeholder: "ayse" })),
    el("label", {}, tr("Ad Soyad"), el("input", { name: "tam_ad", placeholder: tr("Ayşe Yılmaz") })),
    el("label", {}, tr("İlk parola (en az 8 karakter)"), el("input", { name: "parola", type: "password", required: true, minlength: 8, autocomplete: "new-password" })),
    el("label", { class: "satir" }, el("input", { name: "bacakonay", type: "checkbox", checked: true, style: undefined }), tr(" Bacak Onay iki adımlı girişi kur")),
    el("label", { class: "satir" }, el("input", { name: "ilk_giriste_degistir", type: "checkbox", checked: true }), tr(" İlk girişte kendi parolasını belirlesin")),
    el("p", { class: "soluk kucuk" }, tr("Önerilir: verdiğiniz ilk parola yalnız ilk giriş için geçerli olur, sonrasını siz de bilmezsiniz.")),
    err, el("button", { class: "birincil", type: "submit" }, tr("Hesabı aç")));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const f = new FormData(form);
    const user = f.get("kullanici").trim();
    err.textContent = "";
    try {
      const r = await api("POST", `/api/makineler/${m.id}/hesap`, {
        kullanici: user, tam_ad: f.get("tam_ad").trim(), parola: f.get("parola"), bacakonay: f.get("bacakonay") === "on",
        ilk_giriste_degistir: f.get("ilk_giriste_degistir") === "on",
      });
      form.reset();
      if (r.qr) showQr(m, user, r); else openUsers(m);
    } catch (ex) { err.textContent = ex.message; }
  });
  return form;
}

async function beginTotp(m, user) {
  try { showQr(m, user, await api("POST", `/api/makineler/${m.id}/bacakonay`, { kullanici: user })); }
  catch (e) { alert(e.message); }
}

/** QR + confirmation: 2FA is only switched on once the phone proves it has the secret. */
function showQr(m, user, r) {
  const msg = el("p", { class: "hata" });
  const code = el("input", { inputmode: "numeric", maxlength: 8, placeholder: tr("Telefondaki 6 haneli kod"), autocomplete: "one-time-code" });
  const ok = el("button", { class: "birincil", onclick: async () => {
    msg.textContent = "";
    try {
      await api("POST", `/api/makineler/${m.id}/bacakonay/onayla`, { kullanici: user, kod: code.value.trim() });
      openDialog(header(tf`${user} — Bacak Onay`), el("p", {}, tf`✓ ${user}@${m.ad} için iki adımlı giriş etkin. Turan giriş ekranı paroladan sonra kodu soracak.`),
        el("button", { onclick: () => openUsers(m) }, tr("Kullanıcılara dön")));
    } catch (e) { msg.textContent = e.message; }
  } }, tr("Onayla ve etkinleştir"));
  openDialog(header(tf`${user}@${m.ad} — Bacak Onay kaydı`),
    el("p", {}, tr("Kullanıcı telefonunda Bacak Onay → QR tara ile bu kodu okutsun, ardından uygulamada görünen kodu aşağıya girin.")),
    el("img", { class: "qr", alt: tr("Bacak Onay QR kodu"), src: r.qr }),
    el("p", { class: "soluk kucuk" }, tr("Kamera yoksa elle giriş anahtarı:")), el("div", { class: "kod-kutu" }, r.anahtar),
    el("p", { class: "uyari kucuk" }, tr("Bu QR bir kez gösterilir ve sunucuda saklanmaz. 10 dakika içinde onaylanmazsa geçersiz olur.")),
    el("label", {}, tr("Doğrulama kodu"), code), msg, ok);
  code.focus();
}

// ---- Turan giriş PIN'leri (filo) ------------------------------------------------

const PIN_RESULT = { basarili: tr("giriş yaptı"), yanlis: tr("yanlış PIN"), kilitli: tr("kilitliyken denedi") };
let pinState = { liste: [], makineler: [], gecmis: [] };

/** Fleet PINs: one definition, valid on every machine where the account exists. */
async function loadPins(note) {
  const box = $("pin-icerik");
  if (note !== undefined) $("pin-not").textContent = note;
  try {
    pinState = await api("GET", "/api/pinler");
  } catch (e) {
    box.replaceChildren(el("p", { class: "hata" }, e.message));
    return;
  }
  const names = Object.fromEntries(pinState.liste.map((p) => [p.id, p.ad]));
  const rows = pinState.liste.map((p) => el("tr", {},
    el("td", {}, p.ad, el("div", { class: "soluk kucuk" }, tf`hesap: ${p.kullanici}`)),
    el("td", { class: "kucuk" }, p.son_kullanim
      ? [`${fmtTime(p.son_kullanim.zaman)}`, el("div", { class: "soluk" }, p.son_kullanim.makine)]
      : el("span", { class: "soluk" }, tr("hiç kullanılmadı"))),
    el("td", { class: "kucuk soluk" }, fmtTime(p.degisiklik)),
    el("td", { class: "satir" },
      el("button", { onclick: () => $("pin-form-yeri").replaceChildren(pinForm(p)) }, tr("Değiştir")),
      el("button", { class: "tehlike", onclick: () => removePin(p) }, tr("Sil")))));
  const machineRows = pinState.makineler.map((m) => {
    const s = m.esitleme;
    let state;
    if (!m.destek) state = el("span", { class: "soluk" }, tr("desteklemiyor (eski ajan ya da yerel politika kapalı)"));
    else if (!s) state = el("span", { class: "soluk" }, m.cevrimici ? tr("henüz eşitlenmedi") : tr("bağlanınca eşitlenecek"));
    else if (s.hata) state = el("span", { class: "hata" }, coz(s.hata));
    else state = [tf`${s.uygulanan} PIN geçerli · ${fmtTime(s.zaman)}`,
      ...(s.atlanan || []).map((a) => el("div", { class: "uyari kucuk" }, `${names[a.id] || a.id}: ${coz(a.neden)}`))];
    return el("tr", {},
      el("td", {}, el("span", { class: `nokta${m.cevrimici ? " acik" : ""}` }), " ", m.ad),
      el("td", { class: "kucuk" }, state));
  });
  box.replaceChildren(
    el("div", { class: "iki-sutun" },
      el("div", {},
        rows.length
          ? el("table", { class: "tablo" },
            el("thead", {}, el("tr", {}, el("th", {}, tr("Öğretmen")), el("th", {}, tr("Son giriş")), el("th", {}, tr("Değişiklik")), el("th", {}))),
            el("tbody", {}, rows))
          : el("p", { class: "soluk" }, tr("Henüz giriş PIN'i yok.")),
        el("h3", {}, tr("Makinelerde durum")),
        el("table", { class: "tablo" }, el("tbody", {}, machineRows)),
        el("div", { class: "satir" }, el("button", { onclick: async (e) => {
          e.target.disabled = true;
          try { await api("POST", "/api/pinler/esitle"); await loadPins(tr("✓ Çevrimiçi makineler eşitlendi.")); }
          catch (ex) { $("pin-not").textContent = ex.message; e.target.disabled = false; }
        } }, tr("Şimdi eşitle")))),
      el("div", { id: "pin-form-yeri" }, pinForm(null))),
    el("h3", {}, tr("Son PIN girişleri (filo)")),
    pinState.gecmis.length
      ? el("table", { class: "tablo" }, el("tbody", {}, pinState.gecmis.map((g) => el("tr", {},
        el("td", { class: "kucuk" }, fmtTime(g.zaman)),
        el("td", {}, g.makine_ad),
        el("td", {}, g.ad || (g.pin === "kisisel" ? tr("kişisel PIN") : "—"), el("div", { class: "soluk kucuk" }, g.kullanici)),
        el("td", {}, g.sonuc === "basarili" ? el("span", { class: "rozet onay" }, PIN_RESULT[g.sonuc])
          : el("span", { class: "rozet onem-yüksek" }, PIN_RESULT[g.sonuc] || g.sonuc))))))
      : el("p", { class: "soluk" }, tr("Henüz PIN ile giriş yok.")));
}

/** Add (p = null) or change a fleet PIN. When changing, an empty PIN keeps the old one. */
function pinForm(p) {
  const err = el("p", { class: "hata" });
  const pinAttrs = { type: "password", inputmode: "numeric", pattern: "[0-9]{6,8}", minlength: 6, maxlength: 8, autocomplete: "new-password" };
  const form = el("form", { class: "kart", autocomplete: "off" },
    el("h3", {}, p ? tf`${p.ad} — değiştir` : tr("Yeni giriş PIN'i")),
    el("label", {}, tr("Öğretmenin adı"), el("input", { name: "ad", required: true, maxlength: 64, value: p?.ad || "", placeholder: tr("Ayşe Yılmaz") })),
    el("label", {}, tr("Açılacak hesap (her makinede bu adla)"),
      el("input", { name: "kullanici", required: true, pattern: "[a-z_][a-z0-9_-]{0,31}", value: p?.kullanici || "", placeholder: "ogretmen" })),
    el("label", {}, p ? tr("Yeni PIN (boş: değişmez)") : "PIN (6–8 rakam)", el("input", { name: "pin", required: !p, ...pinAttrs })),
    el("label", {}, "PIN (tekrar)", el("input", { name: "pin2", required: !p, ...pinAttrs })),
    el("p", { class: "soluk kucuk" },
      tr("PIN filodaki bütün makinelerde geçerlidir: o hesabın bulunduğu her makinenin Turan giriş ekranında Öğretmen → PIN ile Giriş. "),
      tr("Hesabın olmadığı ya da yönetici (sudo) olduğu makinede uygulanmaz. Aynı hesapta iki öğretmen aynı PIN'i kullanamaz. "),
      tr("PIN yalnız özet olarak saklanır.")),
    err,
    el("div", { class: "satir" },
      el("button", { class: "birincil", type: "submit" }, p ? tr("Kaydet") : tr("PIN'i tanımla")),
      p ? el("button", { type: "button", onclick: () => form.replaceWith(pinForm(null)) }, tr("Vazgeç")) : null));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const f = new FormData(form);
    err.textContent = "";
    if (f.get("pin") !== f.get("pin2")) { err.textContent = tr("PIN'ler aynı değil"); return; }
    const body = { ad: f.get("ad").trim(), kullanici: f.get("kullanici").trim(), pin: f.get("pin") || null };
    if (p) body.id = p.id;
    try {
      await api("POST", "/api/pinler/kaydet", body);
      await loadPins(p ? tf`✓ ${body.ad} için PIN güncellendi; çevrimiçi makinelere gönderiliyor.` : tf`✓ ${body.ad} için PIN tanımlandı; çevrimiçi makinelere gönderiliyor.`);
      setTimeout(() => loadPins(), 3000);
    } catch (ex) { err.textContent = ex.message; }
  });
  return form;
}

async function removePin(p) {
  if (!confirm(tf`${p.ad} öğretmeninin giriş PIN'i bütün filodan silinsin mi?`)) return;
  try {
    await api("POST", "/api/pinler/sil", { id: p.id });
    await loadPins(tf`✓ ${p.ad} için PIN silindi; makinelerden kaldırılıyor.`);
    setTimeout(() => loadPins(), 3000);
  } catch (e) { alert(e.message); }
}

// ---- add machine -----------------------------------------------------------

$("makine-ekle").addEventListener("click", async () => {
  try {
    const r = await api("POST", "/api/katilim-kodu", { gecerlilik_dk: 60 });
    const copy = el("button", { onclick: async () => {
      try { await navigator.clipboard.writeText(r.komut); copy.textContent = tr("Kopyalandı ✓"); } catch (_) { copy.textContent = tr("Elle kopyalayın"); }
    } }, tr("Komutu kopyala"));
    openDialog(header(tr("Makine ekle")),
      el("p", {}, tr("Eklenecek BacakOS makinesinde (uzakyonetim-ajan kurulu) şu komutu çalıştırın:")),
      el("div", { class: "kod-kutu" }, r.komut), el("div", { class: "satir" }, copy),
      el("p", { class: "soluk kucuk" }, tf`Kod tek kullanımlıktır ve ${r.gecerlilik_dk} dakika geçerlidir. Sunucunun CA parmak izini içerir; makine yalnızca bu sunucuya bağlanır.`),
      el("p", { class: "soluk kucuk" }, tr("Ardından makinede: sudo systemctl enable --now uzakyonetim-ajan")));
  } catch (e) { alert(e.message); }
});

// ---- settings / audit ------------------------------------------------------

async function loadSettings() {
  try { $("aralik").value = String((await api("GET", "/api/ayarlar")).ekran_araligi_sn); } catch (_) { /* shown via 401 */ }
}

$("aralik-kaydet").addEventListener("click", async () => {
  try {
    await api("POST", "/api/ayarlar", { ekran_araligi_sn: Number($("aralik").value) });
    $("aralik-durum").textContent = tr("Kaydedildi; bağlı makinelere hemen iletildi.");
  } catch (e) { $("aralik-durum").textContent = e.message; }
});

async function loadAudit() {
  try {
    const rows = await api("GET", "/api/denetim");
    $("denetim-satirlari").replaceChildren(...rows.map((r) => el("tr", {},
      el("td", {}, fmtTime(r.zaman)), el("td", {}, r.yonetici), el("td", {}, r.makine),
      el("td", {}, r.islem), el("td", {}, coz(r.ayrinti)), el("td", { class: r.sonuc === "tamam" ? "" : "hata" }, coz(r.sonuc)))));
  } catch (_) { /* 401 handled */ }
}

// ---- admins ----------------------------------------------------------------

async function loadAdmins() {
  try {
    const list = await api("GET", "/api/yoneticiler");
    $("yonetici-satirlari").replaceChildren(...list.map((a) => el("tr", {},
      el("td", {}, a.ad, a.sen ? el("span", { class: "rozet" }, "siz") : null),
      el("td", { class: "soluk kucuk" }, fmtTime(a.olusturma)),
      el("td", {}, a.sen ? null : el("button", { class: "tehlike", onclick: () => removeAdmin(a.ad) }, tr("Sil"))))));
  } catch (_) { /* 401 handled */ }
}

async function removeAdmin(name) {
  if (!confirm(tf`${name} panel yöneticiliğinden çıkarılsın mı? Panelde açık oturumu hemen kapanır; bilgisayarlardaki hesaplara dokunulmaz.`)) return;
  try { await api("POST", `/api/yoneticiler/${encodeURIComponent(name)}/sil`); loadAdmins(); }
  catch (e) { alert(e.message); }
}

/** QR step shared by first-run setup and adding an admin. */
function adminQr(box, name, r, confirmFn) {
  const msg = el("p", { class: "hata" });
  const code = el("input", { inputmode: "numeric", maxlength: 8, placeholder: tr("Telefondaki 6 haneli kod"), autocomplete: "one-time-code" });
  const ok = el("button", { class: "birincil", onclick: async () => {
    msg.textContent = "";
    ok.disabled = true;
    try { await confirmFn(code.value.trim()); } catch (e) { msg.textContent = e.message; ok.disabled = false; }
  } }, tr("Onayla"));
  box.replaceChildren(
    el("p", {}, tf`${name}, telefonunda Bacak Onay → QR tara ile bu kodu okutsun, ardından uygulamadaki kodu girin.`),
    el("img", { class: "qr", alt: tr("Bacak Onay QR kodu"), src: r.qr }),
    el("p", { class: "soluk kucuk" }, tr("Kamera yoksa elle giriş anahtarı:")), el("div", { class: "kod-kutu" }, r.anahtar),
    el("p", { class: "uyari kucuk" }, tr("10 dakika içinde onaylanmazsa geçersiz olur.")),
    el("label", {}, tr("Doğrulama kodu"), code), msg, ok);
  code.focus();
}

$("yonetici-formu").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const name = f.get("ad").trim();
  $("yonetici-hata").textContent = "";
  try {
    const r = await api("POST", "/api/yoneticiler", { ad: name, parola: f.get("parola") });
    e.target.reset();
    const box = el("div");
    openDialog(header(tf`${name} — yeni panel yöneticisi`), box);
    adminQr(box, name, r, async (kod) => {
      await api("POST", "/api/yoneticiler/onayla", { ad: name, kod });
      box.replaceChildren(el("p", {}, tf`✓ ${name} artık panele giriş yapabilir.`));
      loadAdmins();
    });
  } catch (ex) { $("yonetici-hata").textContent = ex.message; }
});

// ---- first-run setup ---------------------------------------------------------

function showSetup() {
  $("giris").hidden = true;
  $("uygulama").hidden = true;
  $("kurulum").hidden = false;
  const box = $("kurulum-icerik");
  const token = new URLSearchParams(location.hash.slice(1)).get("kurulum");
  if (!token) {
    box.replaceChildren(el("p", { class: "hata" }, tr("Henüz yönetici yok. Paket kurulumunun yazdığı kurulum bağlantısıyla açın.")),
      el("p", { class: "soluk kucuk" }, tr("Bağlantıyı sunucuda görmek için:")),
      el("div", { class: "kod-kutu" }, "sudo cat /var/lib/uzakyonetim-sunucu/kurulum-jetonu"),
      el("p", { class: "soluk kucuk" }, tr("ve adresin sonuna #kurulum=<jeton> ekleyin.")));
    return;
  }
  const err = el("p", { class: "hata" });
  const form = el("form", { autocomplete: "off" },
    el("label", {}, tr("Kullanıcı adı"), el("input", { name: "ad", required: true, pattern: "[a-z_][a-z0-9_\\-]{0,31}", placeholder: "mustafa" })),
    el("label", {}, tr("Parola (en az 12 karakter)"), el("input", { name: "parola", type: "password", required: true, minlength: 12, autocomplete: "new-password" })),
    el("label", {}, tr("Parola (tekrar)"), el("input", { name: "parola2", type: "password", required: true, autocomplete: "new-password" })),
    err, el("button", { class: "birincil", type: "submit" }, tr("Devam")));
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const f = new FormData(form);
    const name = f.get("ad").trim();
    err.textContent = "";
    if (f.get("parola") !== f.get("parola2")) { err.textContent = tr("Parolalar eşleşmiyor."); return; }
    try {
      const r = await api("POST", "/api/kurulum", { jeton: token, ad: name, parola: f.get("parola") });
      adminQr(box, name, r, async (kod) => {
        const s = await api("POST", "/api/kurulum/onayla", { jeton: token, ad: name, kod });
        history.replaceState(null, "", location.pathname);
        csrf = s.csrf;
        showApp(s.yonetici);
      });
    } catch (ex) { err.textContent = ex.message; }
  });
  box.replaceChildren(form);
}

// ---- boot ------------------------------------------------------------------

(async () => {
  try {
    const r = await api("GET", "/api/oturum");
    csrf = r.csrf;
    showApp(r.yonetici);
    return;
  } catch (_) { /* not logged in */ }
  try {
    if ((await api("GET", "/api/kurulum")).gerekli) { showSetup(); return; }
  } catch (_) { /* fall back to login */ }
  showLogin();
})();
