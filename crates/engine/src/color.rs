//! Colour arithmetic used by Office themes.

fn rgb(hex: &str) -> Option<[f64; 3]> {
    let hex = if hex.len() == 8 { &hex[2..] } else { hex };
    let n = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6)?;
    Some([(n >> 16) as f64 / 255.0, (n >> 8 & 255) as f64 / 255.0, (n & 255) as f64 / 255.0])
}
fn hex(c: [f64; 3]) -> String {
    c.iter().map(|v| format!("{:02X}", (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect()
}
fn to_hsl([r, g, b]: [f64; 3]) -> [f64; 3] {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return [0.0, 0.0, l];
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s, l]
}
fn from_hsl([h, s, l]: [f64; 3]) -> [f64; 3] {
    if s == 0.0 {
        return [l; 3];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    [h + 1.0 / 3.0, h, h - 1.0 / 3.0].map(|t| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    })
}

/// Spreadsheet tint: negative darkens, positive lightens.
pub fn tint(color: &str, t: f64) -> String {
    let Some(c) = rgb(color) else { return color.into() };
    let [h, s, l] = to_hsl(c);
    hex(from_hsl([h, s, if t < 0.0 { l * (1.0 + t) } else { l * (1.0 - t) + t }]))
}

/// Scales and shifts lightness, as `lumMod` and `lumOff` do in drawings.
pub fn luminance(color: &str, scale: f64, shift: f64) -> String {
    let Some(c) = rgb(color) else { return color.into() };
    let [h, s, l] = to_hsl(c);
    hex(from_hsl([h, s, (l * scale + shift).clamp(0.0, 1.0)]))
}

/// Blends towards white (`t` > 0) or black (`t` < 0).
pub fn blend(color: &str, t: f64) -> String {
    let Some(c) = rgb(color) else { return color.into() };
    hex(c.map(|v| if t < 0.0 { v * (1.0 + t) } else { v + (1.0 - v) * t }))
}

/// WCAG contrast ratio between two colours.
pub fn contrast(a: &str, b: &str) -> f64 {
    let lum = |c: &str| {
        let [r, g, b] = rgb(c).unwrap_or([0.0; 3]).map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (lum(a), lum(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_values() {
        assert_eq!(tint("4472C4", 0.0), "4472C4");
        assert_eq!(tint("FFFFFF", -0.5), "808080");
        assert!((contrast("000000", "FFFFFF") - 21.0).abs() < 0.01);
        assert_eq!(luminance("000000", 0.5, 0.5), "808080");
    }
}
