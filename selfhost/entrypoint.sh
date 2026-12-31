#!/bin/sh
# Makes the server's key once, puts the allowed public keys in place, and starts sshd.
set -eu

key=/keys/ssh_host_ed25519_key
if [ ! -f "$key" ]; then
  ssh-keygen -q -t ed25519 -N "" -C acorn-sync -f "$key"
fi

if [ -z "${ACORN_KEYS:-}" ]; then
  echo "Set ACORN_KEYS to the public key of each computer, one per line." >&2
  exit 1
fi
install -d -m 755 /etc/acorn
printf '%s\n' "$ACORN_KEYS" >/etc/acorn/authorized_keys
chmod 644 /etc/acorn/authorized_keys
chown acorn:acorn /data/files
chmod 700 /data/files

echo "Compare this with what Acorn shows at the first connection:"
ssh-keygen -l -E sha256 -f "$key.pub"
exec /usr/sbin/sshd -D -e
