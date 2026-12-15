//! The tray item: an icon with the favorite provider's primary meter. A left click opens the usage popover (like the
//! macOS menu bar popover); the context menu (right click) lists every connected provider's meters, then Refresh
//! now, Open Usaige and Quit Usaige. Follows the "Show in tray" switch.
//!
//! Like the macOS menu bar ring (SPEC §3.2): the **ring is the time left until the limit resets** (full right
//! after a reset, empty at the reset), the **number is the usage percent**. Without a known window length the ring
//! falls back to the usage percent.
//!
//! Windows: Tauri's tray icon. Linux: Usaige's own StatusNotifierItem (`ksni`), because AppIndicator always opens
//! the menu and never tells the app about a left click.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use tauri::AppHandle;

use crate::model::{self, now_unix, View};

/// The app icon's size, and the Linux tray icon's base size (Windows draws at the taskbar's own size).
#[cfg_attr(windows, allow(dead_code))]
const SIZE: usize = 32;

/// Creates the tray item. Linux: a tray host may not be running; the app keeps working without one.
pub fn create(app: &AppHandle, view: &View) -> tauri::Result<()> {
    #[cfg(windows)]
    windows::create(app, view)?;
    #[cfg(target_os = "linux")]
    linux::create(app, view);
    Ok(())
}

/// Redraws the tray item. Callable from any thread.
pub fn update(app: &AppHandle, view: &View) {
    #[cfg(windows)]
    windows::update(app, view);
    #[cfg(target_os = "linux")]
    linux::update(app, view);
}

/// What the icon shows: the ring and the tooltip, or `None` for the app icon.
fn icon_and_tooltip(view: &View) -> Option<(Ring, String)> {
    let now = now_unix();
    let meter = view
        .favorite()
        .and_then(|p| p.usage.as_ref())
        .and_then(|u| u.primary_meter())?;
    let percent = meter.used_percent?;
    let fill = meter
        .time_left_fraction(now)
        .unwrap_or(percent.clamp(0.0, 100.0) / 100.0);
    let mut tip = format!("Used {}", model::percent(percent));
    if let Some(reset) = meter.resets_at {
        tip.push_str(&format!(", resets in {}", model::countdown(reset, now)));
    }
    Some((Ring { percent, fill }, tip))
}

fn refresh_text(view: &View) -> &'static str {
    if view.refreshing {
        "Refreshing…"
    } else {
        "Refresh now"
    }
}

fn refresh_enabled(view: &View) -> bool {
    !view.refreshing && view.providers.iter().any(|p| p.connected)
}

/// The usage lines (disabled items): per connected provider, favorite first, a header and one line per meter.
/// Returns the menu's shape (one key per line) and the texts.
fn menu_lines(view: &View, now: i64) -> (Vec<String>, Vec<String>) {
    let mut shape = Vec::new();
    let mut texts = Vec::new();
    let providers = view.connected_favorite_first();
    if providers.is_empty() {
        shape.push("empty".into());
        texts.push("No providers connected: open Usaige and click Connect".into());
    }
    for p in providers {
        let mut header = p.name.to_string();
        if let Some(plan) = p.usage.as_ref().and_then(|u| u.plan.as_ref()) {
            header.push_str(&format!(" · {plan}"));
        }
        shape.push(format!("{:?}", p.id));
        texts.push(header);
        for m in p.usage.iter().flat_map(|u| &u.meters) {
            shape.push(format!("{:?}.{}", p.id, m.id));
            texts.push(format!("    {}: {}", m.label, model::meter_summary(m, now)));
        }
        if let Some(error) = &p.error {
            shape.push(format!("{:?}.error", p.id));
            texts.push(format!("    ⚠ {}", shorten(error, 70)));
        }
    }
    (shape, texts)
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!("{}…", text.chars().take(max).collect::<String>())
    } else {
        text.to_string()
    }
}

/// The app icon (32×32 PNG) for the tray while nothing is connected.
fn app_icon_png() -> &'static [u8] {
    include_bytes!("../../icons/32x32.png")
}

// MARK: - Ring icon

const TEAL: [u8; 3] = [0x21, 0xA9, 0xB5];
const RED: [u8; 3] = [0xEF, 0x44, 0x44];
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];
/// Windows' own text colour on a light taskbar.
#[cfg_attr(not(windows), allow(dead_code))]
const INK: [u8; 3] = [0x1C, 0x1C, 0x1C];

/// How the number is drawn: its colour, whether it gets a soft dark edge, and its size.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Look {
    text: [u8; 3],
    halo: bool,
    /// One or two digits' height as a share of the icon (three digits are drawn smaller).
    digits: f64,
}

impl Look {
    /// Linux: panels of any colour, so white with a dark edge, which reads on both.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub const PANEL: Look = Look {
        text: WHITE,
        halo: true,
        digits: 0.53,
    };

    /// Windows: the taskbar's own text colour (dark on a light taskbar, white on a dark one) with no edge, as
    /// Windows draws its tray icons, and smaller, so the number sits clear of the ring at 16 pixels.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn taskbar(light: bool) -> Look {
        Look {
            text: if light { INK } else { WHITE },
            halo: false,
            digits: 0.46,
        }
    }
}

/// The tray ring for one meter: `fill` (0…1) of the ring drawn clockwise from the top, and the usage `percent`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ring {
    pub percent: f64,
    pub fill: f64,
}

impl Ring {
    /// A `size`×`size` RGBA image: the ring (the rest of it a faint track) and the usage percent in the middle, drawn
    /// with `look`. Red at ≥ 90 %. Drawn as vectors at the requested size, so small tray icons stay sharp.
    pub fn draw(&self, size: usize, look: &Look) -> Vec<u8> {
        const SUB: usize = 4; // 4×4 samples per pixel for smooth edges
        let n = size as f64;
        let k = n / 32.0; // the design is in 32-pixel units
        let outer = n / 2.0 - 0.4 * k;
        let inner = outer - 2.6 * k;
        let color = if self.percent >= 90.0 { RED } else { TEAL };
        let fill = self.fill.clamp(0.0, 1.0);
        let value = self.percent.clamp(0.0, 999.0).round() as u32;
        let number = Number::layout(value, n, look.digits);
        let halo = if look.halo { (1.1 * k).max(0.8) } else { 0.0 };

        let mut rgba = vec![0u8; size * size * 4];
        for y in 0..size {
            for x in 0..size {
                let (mut ring, mut ink, mut edge) = (0.0, 0.0, 0.0);
                for sy in 0..SUB {
                    for sx in 0..SUB {
                        let px = x as f64 + (sx as f64 + 0.5) / SUB as f64;
                        let py = y as f64 + (sy as f64 + 0.5) / SUB as f64;
                        let (dx, dy) = (px - n / 2.0, py - n / 2.0);
                        let r = dx.hypot(dy);
                        if (inner..=outer).contains(&r) {
                            // Clockwise from 12 o'clock, 0…1.
                            let along = (dx.atan2(-dy) / std::f64::consts::TAU).rem_euclid(1.0);
                            ring += if along <= fill { 1.0 } else { 0.3 };
                        }
                        let d = number.distance(px, py);
                        if d <= number.radius {
                            ink += 1.0;
                        } else if d <= number.radius + halo {
                            edge += 1.0;
                        }
                    }
                }
                let samples = (SUB * SUB) as f64;
                let mut pixel = [0.0, 0.0, 0.0, 0.0]; // straight-alpha RGBA, 0…1
                over(&mut pixel, color, ring / samples);
                over(&mut pixel, [0, 0, 0], 0.45 * edge / samples);
                over(&mut pixel, look.text, ink / samples);
                let i = (y * size + x) * 4;
                for c in 0..4 {
                    rgba[i + c] = (pixel[c] * 255.0).round() as u8;
                }
            }
        }
        rgba
    }
}

/// Paints `color` at `alpha` over `pixel` (straight alpha).
fn over(pixel: &mut [f64; 4], color: [u8; 3], alpha: f64) {
    if alpha <= 0.0 {
        return;
    }
    let under = pixel[3] * (1.0 - alpha);
    let out = alpha + under;
    for c in 0..3 {
        pixel[c] = (color[c] as f64 / 255.0 * alpha + pixel[c] * under) / out;
    }
    pixel[3] = out;
}

type Stroke = Vec<(f64, f64)>;

/// The number's strokes, placed in the icon: line segments drawn with a round pen of `radius` pixels.
struct Number {
    segments: Vec<((f64, f64), (f64, f64))>,
    radius: f64,
}

impl Number {
    /// Centres `value` in an icon of `size` pixels: one or two digits `digits` of the icon tall, three smaller.
    fn layout(value: u32, size: f64, digits: f64) -> Number {
        let text = value.to_string();
        let height = size * digits * if text.len() >= 3 { 0.68 } else { 1.0 };
        let sy = height / 10.0; // glyph units → pixels
        let sx = sy * 0.94;
        let radius = 0.9 * sy;
        let gap = 0.06 * size;
        let width = text.len() as f64 * 6.0 * sx + (text.len() - 1) as f64 * gap;
        let (x0, y0) = ((size - width) / 2.0, (size - height) / 2.0);

        let mut segments = Vec::new();
        for (n, ch) in text.bytes().enumerate() {
            let gx = x0 + n as f64 * (6.0 * sx + gap);
            for stroke in glyph(ch - b'0') {
                let points: Vec<_> = stroke
                    .iter()
                    .map(|&(u, v)| (gx + u * sx, y0 + v * sy))
                    .collect();
                segments.extend(points.windows(2).map(|w| (w[0], w[1])));
            }
        }
        Number { segments, radius }
    }

    /// Distance from a point to the nearest stroke centre line.
    fn distance(&self, x: f64, y: f64) -> f64 {
        self.segments
            .iter()
            .map(|&((ax, ay), (bx, by))| {
                let (vx, vy) = (bx - ax, by - ay);
                let len = vx * vx + vy * vy;
                let t = if len > 0.0 {
                    (((x - ax) * vx + (y - ay) * vy) / len).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (x - ax - t * vx).hypot(y - ay - t * vy)
            })
            .fold(f64::INFINITY, f64::min)
    }
}

/// An elliptical arc from `from` to `to` degrees (counter-clockwise from 3 o'clock, like maths; y points down).
fn arc(cx: f64, cy: f64, rx: f64, ry: f64, from: f64, to: f64) -> Stroke {
    const STEPS: usize = 24;
    (0..=STEPS)
        .map(|i| {
            let t = (from + (to - from) * i as f64 / STEPS as f64).to_radians();
            (cx + rx * t.cos(), cy - ry * t.sin())
        })
        .collect()
}

fn joined(parts: &[Stroke]) -> Stroke {
    parts.concat()
}

/// Rounded digit centre lines in a 6×10 box (y down). With the round pen the ink fills about 0…6 × 0…10.
fn glyph(digit: u8) -> Vec<Stroke> {
    match digit {
        0 => vec![arc(3.0, 5.0, 2.0, 4.0, 0.0, 360.0)],
        1 => vec![vec![(1.7, 2.6), (3.3, 1.0), (3.3, 9.0)]],
        2 => vec![joined(&[
            arc(3.0, 3.0, 2.0, 2.0, 160.0, -30.0),
            vec![(1.0, 9.0), (5.0, 9.0)],
        ])],
        3 => vec![joined(&[
            arc(3.0, 3.0, 2.0, 2.0, 150.0, -90.0),
            arc(3.0, 7.0, 2.0, 2.0, 90.0, -150.0),
        ])],
        4 => vec![vec![(4.0, 9.0), (4.0, 1.0), (1.0, 6.4), (5.0, 6.4)]],
        5 => vec![joined(&[
            vec![(4.8, 1.0), (1.4, 1.0), (1.2, 4.7)],
            arc(3.0, 6.6, 2.0, 2.4, 125.0, -145.0),
        ])],
        6 => vec![
            arc(3.0, 6.6, 2.0, 2.4, 0.0, 360.0),
            vec![(4.4, 1.1), (1.35, 5.6)],
        ],
        7 => vec![vec![(1.0, 1.0), (5.0, 1.0), (2.2, 9.0)]],
        8 => vec![
            arc(3.0, 2.9, 1.75, 1.9, 0.0, 360.0),
            arc(3.0, 6.9, 2.0, 2.1, 0.0, 360.0),
        ],
        _ => vec![
            arc(3.0, 3.4, 2.0, 2.4, 0.0, 360.0),
            vec![(4.65, 4.4), (1.6, 8.9)],
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(rgba: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * size + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    }

    #[test]
    fn ring_fill_and_colour() {
        let half = Ring {
            percent: 54.0,
            fill: 0.5,
        }
        .draw(SIZE, &Look::PANEL);
        assert_eq!(half.len(), SIZE * SIZE * 4);
        // Right side (3 o'clock) is filled, left side (9 o'clock) is only the faint track.
        let right = pixel(&half, SIZE, 30, 16);
        let left = pixel(&half, SIZE, 1, 16);
        assert_eq!(&right[..3], &TEAL);
        assert!(right[3] > 200, "{right:?}");
        assert!(left[3] < 100, "{left:?}");
        // Corners stay transparent; the number is white.
        assert_eq!(pixel(&half, SIZE, 0, 0)[3], 0);
        assert!(half.chunks(4).any(|p| p == [255, 255, 255, 255]));
        // ≥ 90 % turns red.
        let red = Ring {
            percent: 95.0,
            fill: 1.0,
        }
        .draw(SIZE, &Look::PANEL);
        assert_eq!(&pixel(&red, SIZE, 30, 16)[..3], &RED);
    }

    #[test]
    fn numbers_stay_inside_the_ring() {
        for look in [Look::PANEL, Look::taskbar(true)] {
            for size in [16, 20, 22, 24, 32, 64] {
                for value in [0.0, 7.0, 54.0, 88.0, 100.0, 250.0] {
                    let n = size as f64;
                    let inner = n / 2.0 - 0.4 * n / 32.0 - 2.6 * n / 32.0;
                    let number = Number::layout(value as u32, n, look.digits);
                    for &(a, b) in &number.segments {
                        for (x, y) in [a, b] {
                            let r = (x - n / 2.0).hypot(y - n / 2.0) + number.radius;
                            assert!(r <= inner + 0.5, "{value} at {size}px: {r} > {inner}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn taskbar_look() {
        let ring = Ring {
            percent: 70.0,
            fill: 0.6,
        };
        let light = ring.draw(16, &Look::taskbar(true));
        let dark = ring.draw(16, &Look::taskbar(false));
        // Dark digits on a light taskbar, white on a dark one; no dark edge around white digits.
        assert!(light.chunks(4).any(|p| p == [0x1C, 0x1C, 0x1C, 255]));
        assert!(dark.chunks(4).any(|p| p == [255, 255, 255, 255]));
        assert!(!dark
            .chunks(4)
            .any(|p| p[3] > 0 && p[0] < 0x40 && p[1] < 0x40 && p[2] < 0x40));
        // Smaller digits than on Linux panels.
        let height = |digits: f64| {
            let n = Number::layout(70, 16.0, digits);
            let ys = n.segments.iter().flat_map(|&(a, b)| [a.1, b.1]);
            let (lo, hi) = ys.fold((f64::MAX, f64::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
            hi - lo
        };
        assert!(height(Look::taskbar(true).digits) < 0.9 * height(Look::PANEL.digits));
    }
}
