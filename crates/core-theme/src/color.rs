use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ThemeError;

/// WCAG 2.2 Level AA minimum contrast ratio for normal text.
pub const WCAG_AA_RATIO: f64 = 4.5;
/// WCAG 2.2 Level AAA minimum contrast ratio for normal text.
pub const WCAG_AAA_RATIO: f64 = 7.0;

/// An sRGB 24-bit color (`#RRGGBB`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Construct an [`Rgb`] color from channel bytes.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parse `#RRGGBB`, `RRGGBB`, or `#RGB` hex color strings.
    ///
    /// # Errors
    /// Returns [`ThemeError::InvalidColor`] if the string is not a valid hex color.
    pub fn from_hex(input: &str) -> Result<Self, ThemeError> {
        let s = input.trim();
        let hex = s.strip_prefix('#').unwrap_or(s);
        // The places below are bytes, and a sign such as € has three of them.
        match hex.len() {
            _ if !hex.is_ascii() => Err(ThemeError::InvalidColor(input.to_owned())),
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16)
                    .map_err(|_| ThemeError::InvalidColor(input.to_owned()))?;
                let g = u8::from_str_radix(&hex[2..4], 16)
                    .map_err(|_| ThemeError::InvalidColor(input.to_owned()))?;
                let b = u8::from_str_radix(&hex[4..6], 16)
                    .map_err(|_| ThemeError::InvalidColor(input.to_owned()))?;
                Ok(Self { r, g, b })
            }
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16)
                    .map_err(|_| ThemeError::InvalidColor(input.to_owned()))?;
                let g = u8::from_str_radix(&hex[1..2], 16)
                    .map_err(|_| ThemeError::InvalidColor(input.to_owned()))?;
                let b = u8::from_str_radix(&hex[2..3], 16)
                    .map_err(|_| ThemeError::InvalidColor(input.to_owned()))?;
                Ok(Self {
                    r: r * 17,
                    g: g * 17,
                    b: b * 17,
                })
            }
            _ => Err(ThemeError::InvalidColor(input.to_owned())),
        }
    }

    /// Construct from normalized `[0.0, 1.0]` floating-point RGB channels (used by iTerm2).
    #[must_use]
    pub fn from_f64(r: f64, g: f64, b: f64) -> Self {
        let to_u8 = |v: f64| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };
        Self {
            r: to_u8(r),
            g: to_u8(g),
            b: to_u8(b),
        }
    }

    /// Format as lowercase `#rrggbb`.
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// Relative luminance according to WCAG 2.2 (`0.0` = black, `1.0` = white).
    #[must_use]
    pub fn relative_luminance(self) -> f64 {
        let lin = |c: u8| -> f64 {
            let s = f64::from(c) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// WCAG 2.2 contrast ratio between two colors (`1.0..=21.0`).
    #[must_use]
    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (lighter + 0.05) / (darker + 0.05)
    }

    /// Whether this color is perceptually dark (`relative_luminance < 0.25`).
    #[must_use]
    pub fn is_dark(self) -> bool {
        self.relative_luminance() < 0.25
    }

    /// Blend `self` toward `target` by `factor` in `[0.0, 1.0]`.
    #[must_use]
    pub fn mix(self, target: Self, factor: f64) -> Self {
        let t = factor.clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| -> u8 {
            (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as u8
        };
        Self {
            r: lerp(self.r, target.r),
            g: lerp(self.g, target.g),
            b: lerp(self.b, target.b),
        }
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::from_hex(&s).map_err(serde::de::Error::custom)
    }
}

/// Adjust `fg` toward white (on dark backgrounds) or black (on light backgrounds)
/// until it achieves at least `min_ratio` contrast against `bg`.
#[must_use]
pub fn auto_adjust_foreground(fg: Rgb, bg: Rgb, min_ratio: f64) -> Rgb {
    if fg.contrast_ratio(bg) >= min_ratio {
        return fg;
    }
    let white = Rgb::new(255, 255, 255);
    let black = Rgb::new(0, 0, 0);
    let target = if bg.contrast_ratio(white) >= bg.contrast_ratio(black) {
        white
    } else {
        black
    };

    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut best = target;
    for _ in 0..16 {
        let mid = f64::midpoint(lo, hi);
        let candidate = fg.mix(target, mid);
        if candidate.contrast_ratio(bg) >= min_ratio {
            best = candidate;
            hi = mid;
        } else {
            lo = mid;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_and_contrast() {
        let white = Rgb::from_hex("#ffffff").unwrap();
        let black = Rgb::from_hex("#000").unwrap();
        assert!((white.contrast_ratio(black) - 21.0).abs() < 0.01);
        assert!(Rgb::from_hex("not-a-color").is_err());
    }

    #[test]
    fn a_color_of_other_signs_is_an_error_and_no_crash() {
        for odd in ["#€", "€", "#€€", "#é1234", "#12é4", "#aé", "#한글"] {
            assert!(Rgb::from_hex(odd).is_err(), "{odd}");
        }
    }

    #[test]
    fn auto_adjust_fixes_low_contrast() {
        let bg = Rgb::from_hex("#1e1e2e").unwrap();
        let low_fg = Rgb::from_hex("#45475a").unwrap();
        assert!(low_fg.contrast_ratio(bg) < WCAG_AA_RATIO);
        let fixed = auto_adjust_foreground(low_fg, bg, WCAG_AA_RATIO);
        assert!(fixed.contrast_ratio(bg) >= WCAG_AA_RATIO);
    }
}
