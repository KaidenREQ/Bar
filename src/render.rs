//! Software renderer: tiny-skia vectors + ab_glyph text → premultiplied RGBA pixmap.
//!
//! All coordinates in this file are LOGICAL pixels; `Scene::scale` (DPI) is applied
//! through a transform. Edit the layout constants in `collapsed()` / `expanded()`
//! to change the look.
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use island_core::config::Config;
use island_core::pet::{Pet, PetKind, PetState, HAPPY_SECS};
use island_core::track::TrackInfo;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LinearGradient, Mask, Paint, Path,
    PathBuilder, Pattern, Pixmap, PixmapPaint, Point, Rect, Shader, SpreadMode, Stroke, Transform,
};

/// Transparent margin around the pill (room for the drop shadow and spring overshoot).
pub const PAD: f32 = 28.0;
const K: f32 = 0.5523;

/// Loaded UI fonts (Segoe UI from the Windows fonts folder).
pub struct Fonts {
    pub regular: Option<FontVec>,
    pub bold: Option<FontVec>,
}

impl Fonts {
    /// Loads fonts; missing fonts simply mean no text (never a panic).
    pub fn load() -> Fonts {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let try_load = |names: &[&str]| -> Option<FontVec> {
            for n in names {
                if let Ok(bytes) = std::fs::read(format!("{dir}\\Fonts\\{n}")) {
                    if let Ok(f) = FontVec::try_from_vec(bytes) {
                        return Some(f);
                    }
                }
            }
            None
        };
        Fonts {
            regular: try_load(&["segoeui.ttf", "arial.ttf"]),
            bold: try_load(&["segoeuib.ttf", "arialbd.ttf"]),
        }
    }
}

/// Everything needed to draw one frame.
pub struct Scene<'a> {
    pub cfg: &'a Config,
    /// Expansion 0..1 (can overshoot).
    pub p: f32,
    /// Seconds since start (animation clock).
    pub t: f32,
    pub time: &'a str,
    pub date: &'a str,
    pub track: Option<&'a TrackInfo>,
    pub progress: f32,
    pub art: Option<&'a Pixmap>,
    pub pet: &'a Pet,
    pub scale: f32,
    pub fonts: &'a Fonts,
    /// Current (animated) accent color.
    pub accent: [u8; 3],
    pub pet_color: [u8; 3],
    /// Beat pulse 0..1 (1 right on a beat).
    pub beat: f32,
    /// Smoothed loudness 0..1.
    pub level: f32,
    pub beat_count: u32,
    /// True while music plays: the pet dances.
    pub dancing: bool,
    /// Active notification text, if any.
    pub notif: Option<&'a str>,
    /// Notification expansion 0..1 (spring).
    pub notif_p: f32,
    /// Countdown text (e.g. "24:31") while a timer runs.
    pub timer: Option<&'a str>,
}

// ---------- layout shared with hit-testing (logical canvas coords) ----------

/// Pet position (cx, cy, radius) when expanded.
pub fn pet_spot_expanded(cfg: &Config) -> (f32, f32, f32) {
    (PAD + cfg.width_expanded - 38.0, 42.0, 15.0)
}
/// Pet position when collapsed.
pub fn pet_spot_collapsed(cfg: &Config) -> (f32, f32, f32) {
    let cw = cfg.width_expanded + 2.0 * PAD;
    (cw / 2.0 - cfg.width_collapsed / 2.0 + 20.0, cfg.height_collapsed / 2.0, 9.0)
}
/// Centers of the prev / play / next buttons.
pub fn control_centers(cfg: &Config) -> ((f32, f32), (f32, f32), (f32, f32)) {
    let cx = PAD + cfg.width_expanded / 2.0;
    ((cx - 54.0, 124.0), (cx, 124.0), (cx + 54.0, 124.0))
}

/// Clickable progress bar area (x, y, w, h) in logical canvas coordinates.
pub fn progress_rect(cfg: &Config) -> (f32, f32, f32, f32) {
    (PAD + 18.0, 86.0, cfg.width_expanded - 36.0, 18.0)
}

// ---------- helpers ----------

fn paint(c: [u8; 3], a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8);
    p.anti_alias = true;
    p
}

fn grad(x0: f32, y0: f32, x1: f32, y1: f32, stops: &[(f32, [u8; 3], f32)]) -> Option<Paint<'static>> {
    let st: Vec<GradientStop> = stops
        .iter()
        .map(|(o, c, a)| GradientStop::new(*o, Color::from_rgba8(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8)))
        .collect();
    let shader: Shader<'static> =
        LinearGradient::new(Point::from_xy(x0, y0), Point::from_xy(x1, y1), st, SpreadMode::Pad, Transform::identity())?;
    let mut p = Paint::default();
    p.shader = shader;
    p.anti_alias = true;
    Some(p)
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Rounded rect with separate top / bottom corner radii.
fn rrect(x: f32, y: f32, w: f32, h: f32, rt: f32, rb: f32) -> Option<Path> {
    let lim = (w / 2.0).min(h / 2.0).max(0.0);
    let (rt, rb) = (rt.clamp(0.0, lim), rb.clamp(0.0, lim));
    let k = 1.0 - K;
    let mut pb = PathBuilder::new();
    pb.move_to(x + rt, y);
    pb.line_to(x + w - rt, y);
    pb.cubic_to(x + w - rt * k, y, x + w, y + rt * k, x + w, y + rt);
    pb.line_to(x + w, y + h - rb);
    pb.cubic_to(x + w, y + h - rb * k, x + w - rb * k, y + h, x + w - rb, y + h);
    pb.line_to(x + rb, y + h);
    pb.cubic_to(x + rb * k, y + h, x, y + h - rb * k, x, y + h - rb);
    pb.line_to(x, y + rt);
    pb.cubic_to(x, y + rt * k, x + rt * k, y, x + rt, y);
    pb.close();
    pb.finish()
}

fn poly(pts: &[(f32, f32)]) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for p in &pts[1..] {
        pb.line_to(p.0, p.1);
    }
    pb.close();
    pb.finish()
}

fn oval(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    Rect::from_xywh(x, y, w, h).and_then(PathBuilder::from_oval)
}

fn fillp(pm: &mut Pixmap, path: Option<Path>, c: [u8; 3], a: f32, tr: Transform) {
    if let Some(p) = path {
        pm.fill_path(&p, &paint(c, a), FillRule::Winding, tr, None);
    }
}

fn strokep(pm: &mut Pixmap, path: Option<Path>, c: [u8; 3], a: f32, width: f32, tr: Transform) {
    if let Some(p) = path {
        let st = Stroke { width, line_cap: LineCap::Round, ..Default::default() };
        pm.stroke_path(&p, &paint(c, a), &st, tr, None);
    }
}

fn line(x0: f32, y0: f32, x1: f32, y1: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    pb.finish()
}

// ---------- text ----------

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

fn measure(font: &FontVec, s: &str, px: f32) -> f32 {
    let sc = font.as_scaled(PxScale::from(px));
    let mut w = 0.0;
    let mut prev = None;
    for ch in s.chars() {
        let id = sc.glyph_id(ch);
        if let Some(p) = prev {
            w += sc.kern(p, id);
        }
        w += sc.h_advance(id);
        prev = Some(id);
    }
    w
}

fn draw_glyphs(font: &FontVec, pm: &mut Pixmap, s: &str, x: f32, baseline: f32, px: f32, col: [u8; 3], alpha: f32) {
    let scale = PxScale::from(px);
    let sc = font.as_scaled(scale);
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    let mut caret = x;
    let mut prev = None;
    for ch in s.chars() {
        let id = sc.glyph_id(ch);
        if let Some(p) = prev {
            caret += sc.kern(p, id);
        }
        let g = id.with_scale_and_position(scale, point(caret, baseline));
        caret += sc.h_advance(id);
        prev = Some(id);
        if let Some(og) = font.outline_glyph(g) {
            let b = og.px_bounds();
            let (bx, by) = (b.min.x as i32, b.min.y as i32);
            og.draw(|gx, gy, cov| {
                let (xx, yy) = (bx + gx as i32, by + gy as i32);
                if xx < 0 || yy < 0 || xx >= pw || yy >= ph {
                    return;
                }
                let a = (cov * alpha).clamp(0.0, 1.0);
                if a <= 0.003 {
                    return;
                }
                let i = ((yy * pw + xx) * 4) as usize;
                let inv = 1.0 - a;
                for c in 0..3 {
                    data[i + c] = (col[c] as f32 * a + data[i + c] as f32 * inv) as u8;
                }
                data[i + 3] = (255.0 * a + data[i + 3] as f32 * inv) as u8;
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn text(sc: &Scene, pm: &mut Pixmap, bold: bool, s: &str, x: f32, y: f32, size: f32, col: [u8; 3], a: f32, al: Align, max_w: Option<f32>) {
    let font = match if bold { &sc.fonts.bold } else { &sc.fonts.regular } {
        Some(f) => f,
        None => return,
    };
    let px = size * sc.scale;
    let owned: String;
    let mut txt = s;
    if let Some(mw) = max_w {
        if measure(font, txt, px) > mw * sc.scale {
            let mut t = s.to_string();
            while !t.is_empty() && measure(font, &format!("{t}…"), px) > mw * sc.scale {
                t.pop();
            }
            owned = format!("{t}…");
            txt = &owned;
        }
    }
    let wpx = measure(font, txt, px);
    let x0 = match al {
        Align::Left => x * sc.scale,
        Align::Center => x * sc.scale - wpx / 2.0,
        Align::Right => x * sc.scale - wpx,
    };
    draw_glyphs(font, pm, txt, x0, y * sc.scale, px, col, a);
}

// ---------- frame ----------

/// Draws one full frame into `main` (canvas-sized). `content` is scratch space of the same size.
pub fn draw(sc: &Scene, main: &mut Pixmap, content: &mut Pixmap) {
    let cfg = sc.cfg;
    let ts = Transform::from_scale(sc.scale, sc.scale);
    let (wc, hc, we, he) = (cfg.width_collapsed, cfg.height_collapsed, cfg.width_expanded, cfg.height_expanded);
    let p = sc.p;
    // Notification: the collapsed pill grows a little (fades out as it expands).
    let np = sc.notif_p.max(0.0) * (1.0 - p.clamp(0.0, 1.0));
    let w = wc + (we - wc) * p + np * cfg.notif_grow;
    let h = hc + (he - hc) * p + np * 6.0;
    let cw = we + 2.0 * PAD;
    let (px, py) = ((cw - w) / 2.0, 0.0);
    let rb = ((hc / 2.0).min(cfg.corner_radius) * (1.0 - p) + cfg.corner_radius * p).min(h / 2.0).min(w / 2.0);
    // Flush with the screen top → square top corners (reads as part of the display notch).
    let rt = if cfg.top_offset > 0.5 { rb } else { 0.0 };
    let acc = sc.accent;

    main.fill(Color::TRANSPARENT);

    // Soft drop shadow: stacked translucent rects.
    for i in 1..=10 {
        let g = i as f32 * 2.6;
        let a = cfg.shadow * 0.045 * (1.0 - i as f32 / 11.0);
        fillp(main, rrect(px - g, py, w + 2.0 * g, h + g * 1.5, rt, rb + g), [0, 0, 0], a, ts);
    }

    let Some(pill) = rrect(px, py, w, h, rt, rb) else { return };

    // Glass body: near-black gradient, more translucent with higher `glass`.
    let a = 1.0 - 0.28 * cfg.glass;
    if let Some(pt) = grad(0.0, py, 0.0, py + h, &[(0.0, [20, 20, 24], a), (1.0, [0, 0, 0], a)]) {
        main.fill_path(&pill, &pt, FillRule::Winding, ts, None);
    }
    // Neon bloom pooling at the bottom edge.
    if let Some(pt) = grad(0.0, py, 0.0, py + h, &[(0.0, acc, 0.0), (0.55, acc, 0.0), (1.0, acc, 0.10 + 0.12 * cfg.glass)]) {
        main.fill_path(&pill, &pt, FillRule::Winding, ts, None);
    }
    // Top gloss.
    if let Some(gl) = rrect(px + 1.0, py + 1.0, w - 2.0, h * 0.5, rt, rb * 0.8) {
        if let Some(pt) = grad(0.0, py, 0.0, py + h * 0.5, &[(0.0, [255, 255, 255], 0.05 + 0.12 * cfg.glass), (1.0, [255, 255, 255], 0.0)]) {
            main.fill_path(&gl, &pt, FillRule::Winding, ts, None);
        }
    }

    // Clip mask = the pill.
    let mut mask = Mask::new(main.width(), main.height());
    if let Some(m) = mask.as_mut() {
        m.fill_path(&pill, FillRule::Winding, true, ts);
    }

    // Content layers cross-fade with expansion.
    content.fill(Color::TRANSPARENT);
    let ac = 1.0 - smooth(p / 0.35);
    let ae = smooth((p - 0.5) / 0.4);
    if ac > 0.01 {
        collapsed(sc, content, ts, cw, w, h, ac);
    }
    if ae > 0.01 {
        expanded(sc, content, ts, ae);
    }
    main.draw_pixmap(0, 0, content.as_ref(), &PixmapPaint::default(), Transform::identity(), mask.as_ref());

    // Specular sweep while expanding / collapsing.
    if p > 0.03 && p < 0.97 {
        let cx = px + w * (-0.2 + 1.4 * p);
        if let Some(band) = poly(&[(cx, py), (cx + 22.0, py), (cx + 22.0 - h * 0.35, py + h), (cx - h * 0.35, py + h)]) {
            if let Some(pt) = grad(cx, 0.0, cx + 22.0, 0.0, &[(0.0, [255, 255, 255], 0.0), (0.5, [255, 255, 255], 0.14), (1.0, [255, 255, 255], 0.0)]) {
                main.fill_path(&band, &pt, FillRule::Winding, ts, mask.as_ref());
            }
        }
    }

    // Rim light: white on top, accent on the bottom.
    let st = Stroke { width: 1.0, ..Default::default() };
    if let Some(pt) = grad(0.0, py, 0.0, py + h, &[(0.0, [255, 255, 255], 0.30), (0.5, [255, 255, 255], 0.06), (1.0, acc, 0.45)]) {
        main.stroke_path(&pill, &pt, &st, ts, None);
    }
}

fn collapsed(sc: &Scene, pm: &mut Pixmap, ts: Transform, cw: f32, w: f32, h: f32, a: f32) {
    let (cx, cy) = (cw / 2.0, h / 2.0);
    let (left, right) = (cx - w / 2.0, cx + w / 2.0);
    if sc.cfg.show_pet {
        draw_pet(sc, pm, ts, left + 20.0, cy, 9.0, a);
    }
    if let Some(n) = sc.notif {
        text(sc, pm, true, n, cx + 8.0, cy + 4.5, 13.0, [255, 255, 255], a, Align::Center, Some(w - 72.0));
        let pulse = 0.6 + 0.4 * (sc.t * 7.0).sin();
        fillp(pm, PathBuilder::from_circle(right - 16.0, cy, 3.5), sc.accent, a * pulse, ts);
        return;
    }
    text(sc, pm, true, sc.time, cx, cy + 5.0, 14.0, [255, 255, 255], a, Align::Center, None);
    if let Some(tm) = sc.timer {
        text(sc, pm, true, tm, right - 14.0, cy + 4.5, 12.0, sc.accent, a, Align::Right, None);
    } else if sc.cfg.show_equalizer {
        if let Some(t) = sc.track {
            equalizer(sc, pm, ts, right - 32.0, cy, t.playing, a);
        }
    }
}

fn equalizer(sc: &Scene, pm: &mut Pixmap, ts: Transform, x: f32, cy: f32, playing: bool, a: f32) {
    const PH: [f32; 4] = [0.0, 1.3, 2.6, 0.7];
    const SP: [f32; 4] = [7.0, 9.0, 6.0, 8.0];
    let lv = (sc.level * 2.2).min(1.0); // real output loudness from the audio meter
    for i in 0..4 {
        let hgt = if playing { 3.0 + 11.0 * lv * (0.45 + 0.55 * (sc.t * SP[i] + PH[i]).sin().abs()) } else { 3.0 };
        let alpha = if playing { a } else { a * 0.4 };
        fillp(pm, rrect(x + i as f32 * 5.5, cy - hgt / 2.0, 3.0, hgt, 1.5, 1.5), sc.accent, alpha, ts);
    }
}

fn expanded(sc: &Scene, pm: &mut Pixmap, ts: Transform, a: f32) {
    let cfg = sc.cfg;
    let (ex, we) = (PAD, cfg.width_expanded);
    let cx = ex + we / 2.0;
    let white = [255, 255, 255];

    if let Some(t) = sc.track {
        let mut tx = ex + 22.0;
        if cfg.show_art {
            tx = ex + 92.0;
            album_art(sc, pm, ts, ex + 18.0, 18.0, 62.0, a);
        }
        let maxw = ex + we - tx - if cfg.show_pet { 62.0 } else { 22.0 };
        text(sc, pm, true, &t.title, tx, 38.0, 17.0, white, a, Align::Left, Some(maxw));
        text(sc, pm, false, &t.artist, tx, 58.0, 13.0, [185, 185, 190], a, Align::Left, Some(maxw));
        text(sc, pm, false, &t.album, tx, 76.0, 11.5, [115, 115, 122], a, Align::Left, Some(maxw));

        // Progress bar.
        let (bx, bw, by) = (ex + 18.0, we - 36.0, 94.0);
        fillp(pm, rrect(bx, by, bw, 4.0, 2.0, 2.0), white, 0.16 * a, ts);
        if sc.progress > 0.0 {
            fillp(pm, rrect(bx, by, (bw * sc.progress).max(4.0), 4.0, 2.0, 2.0), sc.accent, a, ts);
        }

        // Transport controls.
        let (pv, pl, nx) = control_centers(cfg);
        skip_icon(pm, ts, pv.0, pv.1, true, white, a);
        skip_icon(pm, ts, nx.0, nx.1, false, white, a);
        fillp(pm, PathBuilder::from_circle(pl.0, pl.1, 15.0), sc.accent, a, ts);
        if t.playing {
            fillp(pm, rrect(pl.0 - 5.5, pl.1 - 6.0, 4.0, 12.0, 1.2, 1.2), [8, 8, 8], a, ts);
            fillp(pm, rrect(pl.0 + 1.5, pl.1 - 6.0, 4.0, 12.0, 1.2, 1.2), [8, 8, 8], a, ts);
        } else {
            fillp(pm, poly(&[(pl.0 - 4.0, pl.1 - 7.0), (pl.0 - 4.0, pl.1 + 7.0), (pl.0 + 7.0, pl.1)]), [8, 8, 8], a, ts);
        }

        if let Some(n) = sc.notif {
            text(sc, pm, true, n, cx + 70.0, 129.0, 12.5, sc.accent, a, Align::Center, Some(we / 2.0 - 40.0));
        } else {
            if cfg.show_date {
                text(sc, pm, false, sc.date, ex + 18.0, 129.0, 12.0, [120, 120, 126], a, Align::Left, None);
            }
            text(sc, pm, false, sc.time, ex + we - 18.0, 129.0, 12.0, [190, 190, 196], a, Align::Right, None);
        }
    } else {
        text(sc, pm, true, sc.time, cx, 78.0, 40.0, white, a, Align::Center, None);
        if cfg.show_date {
            text(sc, pm, false, sc.date, cx, 102.0, 14.0, [150, 150, 156], a, Align::Center, None);
        }
        if let Some(n) = sc.notif {
            text(sc, pm, true, n, cx, 134.0, 12.5, sc.accent, a, Align::Center, Some(we - 60.0));
        } else {
            text(sc, pm, false, "Nothing playing", cx, 134.0, 11.5, [100, 100, 108], a, Align::Center, None);
        }
    }
    if cfg.show_pet {
        let (px, py, r) = pet_spot_expanded(cfg);
        draw_pet(sc, pm, ts, px, py, r, a);
    }
}

fn album_art(sc: &Scene, pm: &mut Pixmap, ts: Transform, x: f32, y: f32, sz: f32, a: f32) {
    let Some(path) = rrect(x, y, sz, sz, 12.0, 12.0) else { return };
    if let Some(img) = sc.art {
        let tr = Transform::from_translate(x, y).pre_scale(sz / img.width() as f32, sz / img.height() as f32);
        let mut p = Paint::default();
        p.shader = Pattern::new(img.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, a, tr);
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, ts, None);
    } else {
        // No art: dark tile with an accent music note.
        fillp(pm, Some(path), sc.accent, 0.12 * a, ts);
        fillp(pm, PathBuilder::from_circle(x + 24.0, y + 42.0, 6.0), sc.accent, a, ts);
        fillp(pm, rrect(x + 28.5, y + 16.0, 3.0, 26.0, 1.0, 1.0), sc.accent, a, ts);
        fillp(pm, poly(&[(x + 31.5, y + 16.0), (x + 44.0, y + 22.0), (x + 31.5, y + 28.0)]), sc.accent, a, ts);
    }
}

fn skip_icon(pm: &mut Pixmap, ts: Transform, x: f32, y: f32, prev: bool, c: [u8; 3], a: f32) {
    if prev {
        fillp(pm, poly(&[(x + 7.0, y - 7.0), (x + 7.0, y + 7.0), (x - 4.0, y)]), c, a, ts);
        fillp(pm, rrect(x - 8.0, y - 7.0, 2.6, 14.0, 1.0, 1.0), c, a, ts);
    } else {
        fillp(pm, poly(&[(x - 7.0, y - 7.0), (x - 7.0, y + 7.0), (x + 4.0, y)]), c, a, ts);
        fillp(pm, rrect(x + 5.4, y - 7.0, 2.6, 14.0, 1.0, 1.0), c, a, ts);
    }
}

// ---------- pets (unit-space vector art; r = 1) ----------

fn heart() -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, 0.9);
    pb.cubic_to(-1.4, -0.1, -0.5, -1.0, 0.0, -0.3);
    pb.cubic_to(0.5, -1.0, 1.4, -0.1, 0.0, 0.9);
    pb.close();
    pb.finish()
}

fn eyes(pm: &mut Pixmap, tr: Transform, xs: &[f32], y: f32, closed: bool, dark: [u8; 3], a: f32) {
    for &x in xs {
        if closed {
            let mut pb = PathBuilder::new();
            pb.move_to(x - 0.15, y);
            pb.quad_to(x, y + 0.18, x + 0.15, y);
            strokep(pm, pb.finish(), dark, a, 0.09, tr);
        } else {
            fillp(pm, oval(x - 0.11, y - 0.17, 0.22, 0.34), dark, a, tr);
        }
    }
}

fn draw_pet(sc: &Scene, pm: &mut Pixmap, ts: Transform, cx: f32, cy: f32, r: f32, a: f32) {
    let pet = sc.pet;
    let t = sc.t;
    let age = (t - pet.since).max(0.0);
    let (body, acc, dark) = (sc.pet_color, sc.accent, [14, 14, 16]);
    let (mut dy, mut sy) = (0.0f32, 1.0f32);
    match pet.state {
        PetState::Idle => {
            sy = 1.0 + 0.03 * (t * 2.2).sin();
            if sc.dancing {
                // Follow the music: hop on every beat, squash on the landing.
                dy = -sc.beat * r * 0.5;
                sy = 1.0 - 0.10 * sc.beat + 0.04 * sc.level.min(1.0);
            }
        }
        PetState::Hover => dy = -(t * 9.0).sin().abs() * r * 0.28,
        PetState::Happy => {
            let k = (1.0 - age / HAPPY_SECS).max(0.0);
            dy = -(age * 11.0).sin().abs() * r * 0.6 * k;
        }
        PetState::Sleep => {
            sy = 1.0 + 0.05 * (t * 1.2).sin();
            dy = r * 0.08;
        }
    }
    if pet.kind == PetKind::Ghost {
        dy += (t * 2.0).sin() * r * 0.12;
    }
    // Notification: the pet hops around and shows a "!" bubble.
    let alert = sc.notif_p.clamp(0.0, 1.0);
    if alert > 0.05 {
        dy -= (t * 14.0).sin().abs() * r * 0.45 * alert;
    }
    // Sway left/right on alternating beats.
    let sway = if sc.dancing && pet.state == PetState::Idle {
        (if sc.beat_count % 2 == 0 { 1.0 } else { -1.0 }) * sc.beat * 9.0
    } else {
        0.0
    };
    let tr = ts.pre_translate(cx, cy + dy).pre_concat(Transform::from_rotate(sway)).pre_scale(r, r * sy);
    let closed = pet.state == PetState::Sleep || (t % 4.2) > 4.08;
    let happy = pet.state == PetState::Happy;

    match pet.kind {
        PetKind::Cat => {
            fillp(pm, poly(&[(-0.95, -0.1), (-0.88, -1.1), (-0.15, -0.72)]), body, a, tr);
            fillp(pm, poly(&[(0.95, -0.1), (0.88, -1.1), (0.15, -0.72)]), body, a, tr);
            fillp(pm, oval(-1.0, -0.85, 2.0, 1.75), body, a, tr);
            fillp(pm, poly(&[(-0.78, -0.35), (-0.74, -0.86), (-0.36, -0.65)]), acc, 0.8 * a, tr);
            fillp(pm, poly(&[(0.78, -0.35), (0.74, -0.86), (0.36, -0.65)]), acc, 0.8 * a, tr);
            eyes(pm, tr, &[-0.38, 0.38], -0.05, closed, dark, a);
            fillp(pm, poly(&[(-0.09, 0.2), (0.09, 0.2), (0.0, 0.31)]), acc, a, tr);
            for s in [-1.0f32, 1.0] {
                strokep(pm, line(s * 0.75, 0.25, s * 1.35, 0.15), [255, 255, 255], 0.5 * a, 0.06, tr);
                strokep(pm, line(s * 0.75, 0.38, s * 1.35, 0.45), [255, 255, 255], 0.5 * a, 0.06, tr);
            }
        }
        PetKind::Blob => {
            let wob = (t * 3.0).sin() * 0.05;
            let (rx, ry) = (1.05 + wob, 0.85 - wob);
            fillp(pm, oval(-rx, -ry + 0.1, 2.0 * rx, 2.0 * ry), body, a, tr);
            eyes(pm, tr, &[-0.35, 0.35], 0.0, closed, dark, a);
            fillp(pm, PathBuilder::from_circle(-0.62, 0.28, 0.14), acc, 0.55 * a, tr);
            fillp(pm, PathBuilder::from_circle(0.62, 0.28, 0.14), acc, 0.55 * a, tr);
            if happy {
                let mut pb = PathBuilder::new();
                pb.move_to(-0.2, 0.3);
                pb.quad_to(0.0, 0.55, 0.2, 0.3);
                strokep(pm, pb.finish(), dark, a, 0.08, tr);
            }
        }
        PetKind::Ghost => {
            let mut pb = PathBuilder::new();
            pb.move_to(-0.9, 0.9);
            pb.line_to(-0.9, -0.1);
            pb.cubic_to(-0.9, -1.0, 0.9, -1.0, 0.9, -0.1);
            pb.line_to(0.9, 0.9);
            pb.quad_to(0.6, 0.6, 0.3, 0.9);
            pb.quad_to(0.0, 0.6, -0.3, 0.9);
            pb.quad_to(-0.6, 0.6, -0.9, 0.9);
            pb.close();
            fillp(pm, pb.finish(), body, a, tr);
            eyes(pm, tr, &[-0.33, 0.33], -0.15, closed, dark, a);
            if happy {
                fillp(pm, PathBuilder::from_circle(0.0, 0.25, 0.1), dark, a, tr);
            }
            fillp(pm, PathBuilder::from_circle(-0.6, 0.12, 0.13), acc, 0.5 * a, tr);
            fillp(pm, PathBuilder::from_circle(0.6, 0.12, 0.13), acc, 0.5 * a, tr);
        }
    }

    if happy {
        for i in 0..3 {
            let ph = age - i as f32 * 0.18;
            if ph > 0.0 && ph < 1.2 {
                let ha = (1.0 - ph / 1.2) * a;
                let hx = cx + (i as f32 - 1.0) * r * 0.7 + (ph * 6.0).sin() * 2.0;
                let hy = cy - r - ph * r * 1.6;
                let size = r * 0.28;
                fillp(pm, heart(), acc, ha, ts.pre_translate(hx, hy).pre_scale(size, size));
            }
        }
    }
    if pet.state == PetState::Sleep {
        let f = (t * 0.6).fract();
        text(sc, pm, true, "z", cx + r * 0.7 + f * r * 0.5, cy - r * 0.4 - f * r * 0.9, r * 0.9, acc, a * (1.0 - f), Align::Left, None);
    }
    if alert > 0.3 {
        text(sc, pm, true, "!", cx + r * 0.95, cy - r * 0.55, r * 1.4, acc, a * alert, Align::Left, None);
    }
}
