#!/bin/bash
# E-imza testlerinin sahte sertifika ve imzalarını yeniden üretir (gerçek kişi ya da makam yoktur).
set -e
cd "$(dirname "$0")"
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
printf 'deneme evrakı\n' > icerik.txt
cat > "$T/c.cnf" <<C
[ca]
default_ca=a
[a]
database=$T/db
serial=$T/seri
crlnumber=$T/crlno
new_certs_dir=$T
default_md=sha384
policy=p
default_crl_days=9000
[p]
commonName=supplied
[makam]
basicConstraints=critical,CA:TRUE,pathlen:0
keyUsage=critical,keyCertSign,cRLSign
subjectKeyIdentifier=hash
[kisi]
basicConstraints=CA:FALSE
keyUsage=critical,digitalSignature,nonRepudiation
subjectKeyIdentifier=hash
crlDistributionPoints=URI:http://ornek.invalid/liste.crl
[yetkisiz]
basicConstraints=CA:FALSE
keyUsage=critical,keyEncipherment
C
touch "$T/db"; echo 1000 > "$T/seri"; echo 01 > "$T/crlno"
ec() { openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-384 -out "$1"; }
ec "$T/makam.key"
openssl req -x509 -utf8 -new -key "$T/makam.key" -sha384 -subj "/CN=Deneme Makamı" -not_before 20200101000000Z -not_after 20491231000000Z -config "$T/c.cnf" -extensions makam -out "$T/makam.pem" 2>/dev/null || {
  openssl req -utf8 -new -key "$T/makam.key" -subj "/CN=Deneme Makamı" -out "$T/m.csr"
  openssl ca -batch -notext -utf8 -config "$T/c.cnf" -selfsign -keyfile "$T/makam.key" -in "$T/m.csr" -startdate 20200101000000Z -enddate 20491231000000Z -extensions makam -out "$T/makam.pem"; }
ver() { # ad anahtar-dosyası uzantı bitiş
  openssl req -utf8 -new -key "$T/$2.key" -subj "/CN=$1" -out "$T/$2.csr"
  openssl ca -batch -notext -utf8 -config "$T/c.cnf" -cert "$T/makam.pem" -keyfile "$T/makam.key" -in "$T/$2.csr" -startdate 20200101000000Z -enddate "$4" -extensions "$3" -out "$T/$2.pem"
}
ec "$T/ayse.key"; ver "AYŞE ÖRNEK" ayse kisi 20491231000000Z
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$T/ali.key"; ver "ALİ ÖRNEK" ali kisi 20491231000000Z
ec "$T/eski.key"; ver "ESKİ ÖRNEK" eski kisi 20210101000000Z
ec "$T/yetkisiz.key"; ver "YETKİSİZ ÖRNEK" yetkisiz yetkisiz 20491231000000Z
imzala() { openssl cms -sign -binary -cades -in icerik.txt -outform DER "$@"; }
imzala -signer "$T/ayse.pem" -inkey "$T/ayse.key" -md sha384 -signer "$T/ali.pem" -inkey "$T/ali.key" -md sha256 -out iki.p7s
imzala -signer "$T/eski.pem" -inkey "$T/eski.key" -out eski.p7s
imzala -signer "$T/yetkisiz.pem" -inkey "$T/yetkisiz.key" -out yetkisiz.p7s
imzala -signer "$T/ayse.pem" -inkey "$T/ayse.key" -nodetach -stream -out icinde.p7s
openssl x509 -in "$T/makam.pem" -outform DER -out makam.der
liste() { openssl ca -config "$T/c.cnf" -cert "$T/makam.pem" -keyfile "$T/makam.key" -gencrl | openssl crl -outform DER -out "$1"; }
liste bos.crl
openssl ca -config "$T/c.cnf" -cert "$T/makam.pem" -keyfile "$T/makam.key" -revoke "$T/ali.pem"
liste iptal.crl
