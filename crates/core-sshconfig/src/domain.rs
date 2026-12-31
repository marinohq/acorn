//! Conversion from resolved OpenSSH entries to [`core_domain::Host`] values.

use std::path::PathBuf;

use core_domain::{Host, Hostname, Label, Port, Username};

use crate::{ImportResult, JumpSpec, Warning, WarningKind};

/// A validated [`core_domain::Host`] paired with imported metadata (`identity_files`,
/// `proxy_jump`, and config `source`) for the application layer to wire into
/// credentials and jump-host references.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DomainImport {
    /// Validated domain host (`label = alias`, `hostname`, `port`, `username`).
    pub host: Host,
    /// Resolved `IdentityFile` paths in order of preference.
    pub identity_files: Vec<PathBuf>,
    /// Parsed `ProxyJump` hops in order.
    pub proxy_jump: Vec<JumpSpec>,
    /// File path and 1-based line number where the host alias was first declared.
    pub source: (PathBuf, usize),
}

impl ImportResult {
    /// Convert all resolved hosts into [`DomainImport`] entries.
    ///
    /// Entries whose alias, hostname, username, or port fail `core-domain` validation
    /// are skipped and reported as [`WarningKind::InvalidDomainHost`] warnings in the
    /// returned `Vec<Warning>` (conversion warnings only, without duplicating
    /// `self.warnings`). Never panics.
    #[must_use]
    pub fn to_domain(&self) -> (Vec<DomainImport>, Vec<Warning>) {
        let mut imported = Vec::with_capacity(self.hosts.len());
        let mut warnings = Vec::new();

        for h in &self.hosts {
            let label = match Label::new(&h.alias) {
                Ok(l) => l,
                Err(error) => {
                    warnings.push(Warning {
                        file: h.source.0.clone(),
                        line: h.source.1,
                        kind: WarningKind::InvalidDomainHost { error },
                    });
                    continue;
                }
            };

            let hostname = match Hostname::new(&h.hostname) {
                Ok(hn) => hn,
                Err(error) => {
                    warnings.push(Warning {
                        file: h.source.0.clone(),
                        line: h.source.1,
                        kind: WarningKind::InvalidDomainHost { error },
                    });
                    continue;
                }
            };

            let port = match Port::new(h.port) {
                Ok(p) => p,
                Err(error) => {
                    warnings.push(Warning {
                        file: h.source.0.clone(),
                        line: h.source.1,
                        kind: WarningKind::InvalidDomainHost { error },
                    });
                    continue;
                }
            };

            let username = match &h.user {
                Some(u) => match Username::new(u) {
                    Ok(valid) => Some(valid),
                    Err(error) => {
                        warnings.push(Warning {
                            file: h.source.0.clone(),
                            line: h.source.1,
                            kind: WarningKind::InvalidDomainHost { error },
                        });
                        continue;
                    }
                },
                None => None,
            };

            let mut host = Host::new(label, hostname);
            host.port = port;
            host.username = username;

            imported.push(DomainImport {
                host,
                identity_files: h.identity_files.clone(),
                proxy_jump: h.proxy_jump.clone(),
                source: h.source.clone(),
            });
        }

        (imported, warnings)
    }
}
