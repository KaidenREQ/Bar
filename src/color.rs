//! Picks a vivid accent color from album art. Pure logic.
//!
//! Purple hues are remapped (to blue-cyan or hot pink) to keep the island's no-purple palette.

/// RGB (0..255) → (hue 0..360, saturation 0..1, value 0..1).
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

/// (hue 0..360, saturation, value) → RGB.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let c = v * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [((r + m) * 255.0).round() as u8, ((g + m) * 255.0).round() as u8, ((b + m) * 255.0).round() as u8]
}

/// Most prominent vivid hue of a 128x128 RGBA image, neon-boosted. `None` for gray/dull art.
pub fn dominant_accent(rgba: &[u8]) -> Option<[u8; 3]> {
    let mut weight = [0.0f32; 12];
    let mut hue_sum = [0.0f32; 12]; // hue offset from bucket center, weighted
    let mut sat_sum = [0.0f32; 12];
    for px in rgba.chunks_exact(4).step_by(7) {
        if px[3] < 200 {
            continue;
        }
        let (h, s, v) = rgb_to_hsv(px[0], px[1], px[2]);
        if s < 0.25 || v < 0.25 {
            continue;
        }
        let w = s * s * v;
        let b = (((h + 15.0) / 30.0) as usize) % 12;
        let off = ((h - b as f32 * 30.0) + 180.0).rem_euclid(360.0) - 180.0;
        weight[b] += w;
        hue_sum[b] += off * w;
        sat_sum[b] += s * w;
    }
    let (best, &w) = weight.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))?;
    if w < 5.0 {
        return None;
    }
    let mut h = (best as f32 * 30.0 + hue_sum[best] / w).rem_euclid(360.0);
    let s = (sat_sum[best] / w).clamp(0.7, 1.0);
    if (255.0..=300.0).contains(&h) {
        h = if h < 278.0 { 205.0 } else { 330.0 };
    }
    Some(hsv_to_rgb(h, s, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn solid(r: u8, g: u8, b: u8) -> Vec<u8> {
        [r, g, b, 255].repeat(128 * 128)
    }
    #[test]
    fn red_stays_red() {
        let c = dominant_accent(&solid(220, 20, 20)).unwrap();
        assert!(c[0] > 240 && c[1] < 60 && c[2] < 60, "{c:?}");
    }
    #[test]
    fn gray_is_none() {
        assert!(dominant_accent(&solid(120, 120, 120)).is_none());
    }
    #[test]
    fn purple_is_remapped() {
        let c = dominant_accent(&solid(150, 0, 255)).unwrap();
        let (h, _, _) = rgb_to_hsv(c[0], c[1], c[2]);
        assert!(!(255.0..=300.0).contains(&h), "hue {h}");
    }
    #[test]
    fn hsv_roundtrip() {
        let (h, s, v) = rgb_to_hsv(0, 255, 0);
        assert_eq!(hsv_to_rgb(h, s, v), [0, 255, 0]);
    }
}
