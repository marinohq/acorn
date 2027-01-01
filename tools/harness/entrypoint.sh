#!/bin/sh
# Test-only sshd entrypoint. Host keys are regenerated on every container create.
set -eu

ssh-keygen -A >/dev/null
echo "tester:${TEST_PASSWORD:-harness-password}" | chpasswd >/dev/null 2>&1

install -d -m 700 -o tester -g tester /home/tester/.ssh
if [ -f /harness/id_ed25519.pub ]; then
  install -m 600 -o tester -g tester /harness/id_ed25519.pub /home/tester/.ssh/authorized_keys
fi

sshd=/usr/sbin/sshd
kbd=no
extra_opts=""
case "${AUTH:-key}" in
  password) pw=yes pk=no ;;
  key) pw=no pk=yes ;;
  both)
    # Password and key. `cshell` has a login shell that isn't POSIX; others may write to the home
    # folder of `opendoor`, so its keys don't count.
    pw=yes pk=yes
    for u in cshell opendoor; do
      echo "$u:${TEST_PASSWORD:-harness-password}" | chpasswd >/dev/null 2>&1
    done
    chmod g+w /home/opendoor
    # It is about to change its key: both are announced, and only the first is used.
    ssh-keygen -q -t ed25519 -N "" -f /etc/ssh/next_ed25519_key
    extra_opts="-o HostKey=/etc/ssh/ssh_host_ed25519_key -o HostKey=/etc/ssh/next_ed25519_key \
      -o HostKey=/etc/ssh/ssh_host_ecdsa_key"
    ;;
  cert)
    pw=no pk=yes
    rm -f /home/tester/.ssh/authorized_keys
    # The quantum-safe key exchange of OpenSSH 9.0 to 9.8, and nothing newer.
    extra_opts="-o TrustedUserCAKeys=/harness/ca_ed25519.pub \
      -o KexAlgorithms=sntrup761x25519-sha512@openssh.com"
    ;;
  legacy)
    # An old server that can only prove itself with SHA-1. Clients must refuse it.
    pw=yes pk=no
    extra_opts="-o HostKeyAlgorithms=ssh-rsa"
    ;;
  otp)
    # PAM keyboard-interactive: password, then a TOTP code. `tester` signs in with
    # that alone; `twofactor` must pass a public key first (partial success).
    pw=no pk=yes kbd=yes
    sshd=/usr/sbin/sshd.pam
    echo "twofactor:${TEST_PASSWORD:-harness-password}" | chpasswd >/dev/null 2>&1
    install -d -m 700 -o twofactor -g twofactor /home/twofactor/.ssh
    install -m 600 -o twofactor -g twofactor /harness/id_ed25519.pub /home/twofactor/.ssh/authorized_keys
    rm -f /home/tester/.ssh/authorized_keys
    for u in tester twofactor; do
      printf '%s\n" TOTP_AUTH\n' "${TEST_TOTP_SECRET:-JBSWY3DPEHPK3PXP}" >"/home/$u/.google_authenticator"
      chown "$u:$u" "/home/$u/.google_authenticator"
      chmod 600 "/home/$u/.google_authenticator"
    done
    mkdir -p /etc/pam.d
    cat >/etc/pam.d/sshd <<'PAM'
auth required pam_unix.so
auth required pam_google_authenticator.so
account required pam_unix.so
session required pam_permit.so
PAM
    cat >/etc/ssh/sshd_config <<'CONF'
UsePAM yes
AuthenticationMethods keyboard-interactive
Match User twofactor
  AuthenticationMethods publickey,keyboard-interactive
CONF
    ;;
  *)
    echo "entrypoint: unknown AUTH=${AUTH}" >&2
    exit 1
    ;;
esac

if [ "${ALLOW_ROTATE:-0}" = "1" ]; then
  # Test-only trigger on port 2222: regenerates host keys and reloads sshd (PID 1).
  # Runs only on the isolated harness container network.
  (
    while true; do
      nc -l -p 2222 -e /bin/sh -c 'rm -f /etc/ssh/ssh_host_* && ssh-keygen -A >/dev/null && kill -HUP 1 && echo rotated' || sleep 0.2
    done
  ) &
fi

# Tests fail auth on purpose; sshd would otherwise start refusing the client's address.
# shellcheck disable=SC2086
exec "$sshd" -D -e \
  -o "PasswordAuthentication=${pw}" \
  -o "PubkeyAuthentication=${pk}" \
  -o "KbdInteractiveAuthentication=${kbd}" \
  -o PermitRootLogin=no \
  -o PerSourcePenalties=no \
  -o AllowTcpForwarding=yes \
  -o "AcceptEnv=LC_*" \
  -o GatewayPorts=clientspecified \
  -o X11Forwarding=no \
  -o "Subsystem=sftp /usr/lib/ssh/sftp-server" \
  $extra_opts
