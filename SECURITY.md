# Security Policy

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues, discussions, or pull requests.

Instead, report them privately with [GitHub Private Vulnerability Reporting](https://github.com/marinohq/acorn/security/advisories/new). Until the repository is public, contact a maintainer directly.

When reporting an issue, please include:

- A description of the vulnerability and its potential impact
- Steps to reproduce or a proof of concept
- Affected crate, component, or version (if applicable)

## Response Expectations

- We will acknowledge receipt of your report within 72 hours.
- We will keep you informed of the progress toward a fix and coordinate disclosure timing.

## Supported Versions

Only the newest release gets security fixes.

## Scope

Security-critical areas include:

- Vault cryptography, key derivation, and key wrapping (`core-vault`)
- Encrypted storage and secret redaction (`core-store`)
- SSH transport, authentication, and host-key verification (`core-ssh`)
- Config and known-hosts parsers (`core-sshconfig`, `core-ssh`)
- Desktop IPC boundaries, CSP, and Tauri capabilities (`apps/desktop`)
