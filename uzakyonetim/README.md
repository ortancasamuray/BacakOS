# Uzak Yönetim

🌐 [Türkçe](README.tr.md) · **English**

Manage BacakOS computers on different networks from one web panel:

- **User provisioning:** create an account on a remote machine and enroll
  **Bacak Onay** two-step login at the same time (QR shown in the panel, the
  person scans it with their phone).
- **Screen monitoring:** periodic screenshots (30 s – 1 h); while monitoring is
  on, the machine shows a visible **"İzleniyor"** (being monitored) badge.
- **Kargu events:** security events from machines whose Kargu (HIDS) runs in
  client mode are gathered in the **Kargu** tab. It has live port, device and
  quarantine views. Where the machine's local setting allows it, the panel can
  also kill a process, block a device or quarantine a file.
- **Audit log:** who did what, when, on which machine.

Agents dial **out** to the server (mTLS on 8444), so the machines' networks need
no open ports; only the server's 8444 (agents) and 8443 (panel) must be reachable.

## Preventing unauthorised use

| Threat | Mitigation |
|---|---|
| Rogue machine joining | Enrollment only with a **single-use, expiring join code** from the panel. The agent generates its own key; the server takes only the CSR's public key and sets every certificate field itself (CN = machine id, `clientAuth` only, not a CA). Only the token's SHA-256 is stored. |
| Fake server / MITM | The join code carries the SHA-256 of the server CA; the agent trusts only that CA **even on first contact**. Mutual TLS afterwards. |
| Unauthorised panel login | Argon2id password **and** mandatory Bacak Onay code (no replay). 5 failures per IP or user → 15 min lock. A forgotten password is reset with the Bacak Onay code alone ("Parolamı unuttum"): it only sets a new password and ends the old sessions, 3 failures → 15 min lock. Server-side sessions (30 min idle / 8 h max), `HttpOnly; Secure; SameSite=Strict` cookie, CSRF token on every state change, strict CSP. |
| Compromised server | The agent runs **no arbitrary commands** — only: list users, create account (never in `sudo`), delete account (never admins or system accounts; removes the home directory), Bacak Onay begin/confirm/remove (never for admins — the server sees the QR, so it could otherwise swap an admin's second factor for a secret it knows), screenshot. Before enrollment the first frame is capped at 64 KiB. `/etc/uzakyonetim/politika.toml` on each machine can switch any of these off. |
| Secret leakage | Bacak Onay secrets are generated **on the agent**, shown once as a QR, never stored on the server, and only activated after the phone returns a valid code. Passwords reach `chpasswd` via stdin, never argv. |
| Kargu data collected without consent | Kargu runs **standalone** by default and its events never leave the machine. The agent can forward them only after the machine's local admin sets `calisma_kipi = istemci`. kargud enforces this: `uzak_abone` is refused in standalone mode. The actions a server may request come from a fixed list. kargud decides which of them run, according to the machine's `uzak_eylem` setting. The server stores events only from machines that report client mode. Events are kept for 30 days and deleted when the machine leaves the fleet. |
| Stolen machine | **"Filodan çıkar"** revokes its certificate and closes its open connection at once (pushed screenshots stop too). |
| Covert monitoring | Visible "İzleniyor" badge drawn by the compositor while monitoring is on; systemd removes it whenever the agent stops. The badge is part of the screenshots too. An **on-demand** screenshot from the panel is never silent either: the agent raises the badge, waits for it to appear, then captures, and the badge stays for another minute. Screenshots an agent pushes while monitoring is off are dropped by the server. |

The server runs as a dedicated `uzakyonetim` system user with
`ProtectSystem=strict`, an empty capability set and a syscall filter.

## Layout

```
crates/uzy-proto/    agent ↔ server protocol (length-prefixed JSON frames)
crates/uzy-sunucu/   web panel (axum, HTTPS) + agent gateway (rustls mTLS), CA (rcgen),
                     SQLite, sessions/CSRF, audit; end-to-end TLS security tests
crates/uzy-ajan/     enrollment, mTLS session, account/Bacak Onay ops (bacakonay-core),
                     screenshots via grim, monitoring flag
web/                 panel UI (framework-free JS, CSP-clean)
paket/               systemd units, policy file, deb maintainer scripts
```

The badge lives in `bacak-compositor` (drawn top-right while
`/run/uzakyonetim/izleniyor` exists).

## Setup

**Server** (reachable from all networks):

```sh
sudo apt install uzakyonetim-sunucu
```

The package creates the CA, certificates and database itself (agent
addresses: the default-route IP, the other IPv4s and the host name), starts
the service and prints a one-time link `https://<ip>:8443/#kurulum=<token>`.
Open it to create the first admin (password + Bacak Onay QR); the link stops
working once an admin exists. Lost it? `sudo cat
/var/lib/uzakyonetim-sunucu/kurulum-jetonu`. More admins: panel → **Ayarlar →
Yöneticiler** (each scans their own QR), or `sudo -u uzakyonetim
uzakyonetim-sunucu yonetici-ekle <name>`. Other addresses: purge and run
`sudo -u uzakyonetim uzakyonetim-sunucu kurulum --adres …` yourself.

Open 8443/tcp and 8444/tcp. The panel uses a certificate from the server's own
CA by default; set `panel_sertifika` / `panel_anahtar` in
`/var/lib/uzakyonetim-sunucu/ayar.json` for a public one (agents keep using the private CA).

**Each BacakOS machine:** panel → **+ Makine ekle** → copy the command, then

```sh
sudo apt install uzakyonetim-ajan
sudo uzakyonetim-ajan kaydol uzy1.eyJ…
sudo systemctl enable --now uzakyonetim-ajan
```

## Build & test

```sh
cargo test
cargo build --release
cargo deb --no-build -p uzy-sunucu -o target/debian
cargo deb --no-build -p uzy-ajan   -o target/debian
```

## Known limits

- Screenshots capture the current seat0 session (or the login screen); multiple
  monitors end up in one image.
- Admin TOTP secrets are stored in the server DB (0600, `uzakyonetim` only) —
  encrypt the server's disk.
- No certificate rotation (agent certs last 5 years); re-enroll to renew.
