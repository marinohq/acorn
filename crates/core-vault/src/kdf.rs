//! Argon2id KDF parameters, security floor / DoS bounds, and host calibration.

use std::time::{Duration, Instant};

use argon2::Params;
use serde::{Deserialize, Serialize};

use crate::VaultError;
use crate::crypto::derive_pk;

/// OWASP minimum memory cost: 19 MiB (19,456 KiB).
pub const MIN_M_KIB: u32 = 19_456;
/// OWASP minimum time cost (iterations).
pub const MIN_T_COST: u32 = 2;
/// Minimum parallelism (lanes).
pub const MIN_P_COST: u32 = 1;

/// Maximum memory cost accepted from a vault header (4 GiB) to prevent DoS.
pub const MAX_M_KIB: u32 = 4 * 1024 * 1024;
/// Maximum time cost accepted from a vault header to prevent DoS.
pub const MAX_T_COST: u32 = 64;
/// Maximum parallelism accepted from a vault header to prevent DoS.
pub const MAX_P_COST: u32 = 16;

/// Default memory cost for vault creation: 64 MiB (safe for future mobile clients).
pub const DEFAULT_M_KIB: u32 = 65_536;
/// Default starting time cost for vault creation and calibration.
pub const DEFAULT_T_COST: u32 = 3;
/// Default parallelism for vault creation and calibration.
pub const DEFAULT_P_COST: u32 = 4;

/// Argon2id (v0x13) parameters stored in plaintext in [`crate::VaultHeader`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    /// Memory size in KiB.
    pub m_kib: u32,
    /// Number of iterations.
    pub t_cost: u32,
    /// Degree of parallelism (lanes).
    pub p_cost: u32,
}

impl KdfParams {
    /// OWASP minimum floor (`m = 19 MiB, t = 2, p = 1`). Suitable for fast tests.
    #[must_use]
    pub const fn owasp_floor() -> Self {
        Self {
            m_kib: MIN_M_KIB,
            t_cost: MIN_T_COST,
            p_cost: MIN_P_COST,
        }
    }

    /// Default desktop parameters (`m = 64 MiB, t = 3, p = 4`).
    #[must_use]
    pub const fn default_desktop() -> Self {
        Self {
            m_kib: DEFAULT_M_KIB,
            t_cost: DEFAULT_T_COST,
            p_cost: DEFAULT_P_COST,
        }
    }

    /// Validate that parameters meet the security floor and do not exceed DoS upper bounds.
    ///
    /// # Errors
    /// Returns [`VaultError::InvalidKdfParams`] if any parameter is out of range or rejected by
    /// Argon2.
    pub fn validate(&self) -> Result<(), VaultError> {
        if self.m_kib < MIN_M_KIB {
            return Err(VaultError::InvalidKdfParams(
                "memory cost below 19456 KiB floor",
            ));
        }
        if self.m_kib > MAX_M_KIB {
            return Err(VaultError::InvalidKdfParams(
                "memory cost exceeds 4 GiB upper bound",
            ));
        }
        if self.t_cost < MIN_T_COST {
            return Err(VaultError::InvalidKdfParams("time cost below floor of 2"));
        }
        if self.t_cost > MAX_T_COST {
            return Err(VaultError::InvalidKdfParams(
                "time cost exceeds upper bound of 64",
            ));
        }
        if self.p_cost < MIN_P_COST {
            return Err(VaultError::InvalidKdfParams("parallelism below floor of 1"));
        }
        if self.p_cost > MAX_P_COST {
            return Err(VaultError::InvalidKdfParams(
                "parallelism exceeds upper bound of 16",
            ));
        }
        Params::new(self.m_kib, self.t_cost, self.p_cost, Some(32))
            .map_err(|_| VaultError::InvalidKdfParams("rejected by Argon2 parameter rules"))?;
        Ok(())
    }
}

impl Default for KdfParams {
    fn default() -> Self {
        Self::default_desktop()
    }
}

/// Calibrate Argon2id `t_cost` on the current host for a target unlock duration.
///
/// Keeps `m_kib = 65536` (64 MiB) and `p_cost = 4` so future mobile clients can unlock the same
/// vault without OOM, and increases `t_cost` starting from `3` until a derivation takes at least
/// `target` (capped at [`MAX_T_COST`]).
#[must_use]
pub fn calibrate(target: Duration) -> KdfParams {
    let salt = [0x11u8; 16];
    let dummy_pw = b"acorn-kdf-calibration-probe";
    let mut params = KdfParams::default_desktop();

    loop {
        let start = Instant::now();
        let _ = derive_pk(dummy_pw, &salt, params);
        let elapsed = start.elapsed();
        if elapsed >= target || params.t_cost >= MAX_T_COST {
            return params;
        }
        params.t_cost += 1;
    }
}
