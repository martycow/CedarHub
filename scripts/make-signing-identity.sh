#!/bin/sh
# Makes a signing identity for CedarHub.app on this Mac: a self-signed certificate named
# "CedarHub Local Signing" with its private key, in your login keychain. It is run once, by you.
#
# Why: without it the app gets an ad-hoc signature that is different for every build, so after
# each update macOS asks again to let CedarHub read its keys in the Keychain. Signed with this
# identity, every build is the same application to the Keychain, and "Always Allow" lasts.
#
# It writes outside the repository: one certificate and one key into the login keychain.
# Nothing is trusted system-wide and nothing leaves this Mac. To undo it, delete
# "CedarHub Local Signing" (the certificate and the key) in Keychain Access.
#
#   scripts/make-signing-identity.sh
set -eu

name="CedarHub Local Signing"
keychain="$HOME/Library/Keychains/login.keychain-db"

if security find-identity -p codesigning "$keychain" 2>/dev/null | grep -q "\"$name\""; then
    echo "The identity \"$name\" is already in the login keychain. Nothing to do."
    exit 0
fi

umask 077
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/cert.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $name
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF

# The system's own openssl: its PKCS#12 files are the kind `security import` reads.
pass=$(/usr/bin/openssl rand -hex 16)
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config "$work/cert.cnf" \
    -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
/usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" -name "$name" \
    -out "$work/identity.p12" -passout "pass:$pass"
security import "$work/identity.p12" -k "$keychain" -P "$pass" -T /usr/bin/codesign

echo "Made the identity \"$name\"."
echo "Next: scripts/install-app.sh  (the first time, macOS asks to let codesign use the key:"
echo "choose Always Allow, so that updates started from inside CedarHub can sign too)."
echo "After that, when CedarHub asks for its keys in the Keychain, choose Always Allow once."
