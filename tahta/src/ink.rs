//! Shared helpers for panels that stamp their drawing onto the page as
//! ordinary ink ("Tahtaya bas" in `graph.rs` and `solid.rs`): polyline
//! resampling, dashing, and a tiny single-line stroke font for numbers
//! and letters (vertex names, element symbols) (the real-font `font_atlas` only draws screen-space
//! UI text, never ink).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use bacak_dil::yazi::Yazici;
use crate::font_atlas::fitted;
use glam::Vec2;

/// One polyline to stamp onto the page, in screen space.
pub struct InkLine {
    pub points: Vec<Vec2>,
    pub color: [f32; 4],
    pub width: f32,
}

/// Resamples a polyline so consecutive points are at most `spacing` apart
/// — `stroke.rs` smooths ink through segment midpoints, which would round
/// a sparse polyline's corners (an axis arrow, a digit's edges) away.
pub fn densify(points: &[Vec2], spacing: f32) -> Vec<Vec2> {
    let mut out = vec![points[0]];
    for w in points.windows(2) {
        let n = (w[0].distance(w[1]) / spacing).ceil().max(1.0) as usize;
        for k in 1..=n {
            out.push(w[0].lerp(w[1], k as f32 / n as f32));
        }
    }
    out
}

/// Cuts a polyline into dashes (`dash` long, `gap` apart) with the
/// pattern running continuously across its vertices — a hidden edge made
/// of many short segments (a cylinder's back rim) still reads as one
/// evenly dashed line.
pub fn dash_polyline(points: &[Vec2], dash: f32, gap: f32) -> Vec<Vec<Vec2>> {
    let mut out = Vec::new();
    let mut current: Vec<Vec2> = Vec::new();
    let period = dash + gap;
    let mut phase = 0.0f32; // position within the dash+gap period
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.distance(b);
        if len <= f32::EPSILON {
            continue;
        }
        let mut s = 0.0f32;
        while s < len {
            let in_dash = phase < dash;
            let left_in_state = if in_dash { dash - phase } else { period - phase };
            let step = left_in_state.min(len - s);
            let p0 = a.lerp(b, s / len);
            let p1 = a.lerp(b, (s + step) / len);
            if in_dash {
                if current.is_empty() {
                    current.push(p0);
                }
                current.push(p1);
            }
            s += step;
            phase += step;
            if phase >= period - 1e-4 {
                phase = 0.0;
            }
            if in_dash && phase >= dash - 1e-4 && current.len() >= 2 {
                out.push(std::mem::take(&mut current));
            }
        }
    }
    if current.len() >= 2 {
        out.push(current);
    }
    out
}

/// Single-line stroke glyphs, in a box 0.6 wide × 1 tall (y down). Each
/// glyph is one or more polylines.
pub fn stroke_glyph(c: char) -> &'static [&'static [(f32, f32)]] {
    match c {
        '0' => &[&[(0.3, 0.0), (0.55, 0.12), (0.6, 0.5), (0.55, 0.88), (0.3, 1.0), (0.05, 0.88), (0.0, 0.5), (0.05, 0.12), (0.3, 0.0)]],
        '1' => &[&[(0.1, 0.2), (0.35, 0.0), (0.35, 1.0)]],
        '2' => &[&[(0.02, 0.18), (0.25, 0.0), (0.5, 0.05), (0.6, 0.25), (0.5, 0.48), (0.0, 1.0), (0.6, 1.0)]],
        '3' => &[&[(0.02, 0.1), (0.3, 0.0), (0.55, 0.12), (0.55, 0.38), (0.25, 0.48), (0.58, 0.6), (0.58, 0.88), (0.3, 1.0), (0.0, 0.9)]],
        '4' => &[&[(0.45, 1.0), (0.45, 0.0), (0.0, 0.68), (0.6, 0.68)]],
        '5' => &[&[(0.58, 0.0), (0.05, 0.0), (0.02, 0.45), (0.3, 0.4), (0.55, 0.52), (0.6, 0.78), (0.45, 0.97), (0.2, 1.0), (0.0, 0.9)]],
        '6' => &[&[(0.5, 0.02), (0.2, 0.12), (0.02, 0.5), (0.05, 0.88), (0.3, 1.0), (0.55, 0.88), (0.58, 0.62), (0.32, 0.5), (0.05, 0.6)]],
        '7' => &[&[(0.0, 0.0), (0.6, 0.0), (0.2, 1.0)]],
        '8' => &[&[(0.3, 0.48), (0.08, 0.36), (0.08, 0.1), (0.3, 0.0), (0.52, 0.1), (0.52, 0.36), (0.3, 0.48), (0.02, 0.62), (0.05, 0.9), (0.3, 1.0), (0.55, 0.9), (0.58, 0.62), (0.3, 0.48)]],
        '9' => &[&[(0.55, 0.4), (0.28, 0.5), (0.03, 0.38), (0.03, 0.12), (0.28, 0.0), (0.55, 0.12), (0.58, 0.5), (0.4, 0.88), (0.1, 0.98)]],
        '-' => &[&[(0.05, 0.55), (0.45, 0.55)]],
        ',' => &[&[(0.15, 0.85), (0.15, 1.0), (0.08, 1.12)]],
        'φ' => &[&[(0.3, 0.38), (0.53, 0.45), (0.6, 0.66), (0.53, 0.87), (0.3, 0.94), (0.07, 0.87), (0.0, 0.66), (0.07, 0.45), (0.3, 0.38)], &[(0.3, 0.12), (0.3, 1.22)]],
        '·' => &[&[(0.12, 0.5), (0.18, 0.5), (0.18, 0.58), (0.12, 0.58), (0.12, 0.5)]],
        '−' => &[&[(0.05, 0.55), (0.5, 0.55)]],
        '%' => &[&[(0.1, 0.0), (0.22, 0.05), (0.25, 0.17), (0.17, 0.3), (0.05, 0.26), (0.02, 0.14), (0.1, 0.0)], &[(0.58, 0.0), (0.05, 1.0)], &[(0.45, 0.72), (0.57, 0.77), (0.6, 0.89), (0.52, 1.0), (0.4, 0.97), (0.37, 0.85), (0.45, 0.72)]],
        '.' => &[&[(0.12, 0.88), (0.18, 0.88), (0.18, 0.96), (0.12, 0.96), (0.12, 0.88)]],
        '×' => &[&[(0.08, 0.45), (0.48, 0.95)], &[(0.48, 0.45), (0.08, 0.95)]],
        ':' => &[&[(0.12, 0.3), (0.18, 0.3), (0.18, 0.38), (0.12, 0.38), (0.12, 0.3)], &[(0.12, 0.88), (0.18, 0.88), (0.18, 0.96), (0.12, 0.96), (0.12, 0.88)]],
        '°' => &[&[(0.15, 0.0), (0.27, 0.05), (0.3, 0.15), (0.27, 0.25), (0.15, 0.3), (0.03, 0.25), (0.0, 0.15), (0.03, 0.05), (0.15, 0.0)]],
        'x' => &[&[(0.0, 0.35), (0.55, 1.0)], &[(0.55, 0.35), (0.0, 1.0)]],
        'y' => &[&[(0.0, 0.35), (0.3, 0.8)], &[(0.6, 0.35), (0.15, 1.25)]],
        'A' => &[&[(0.0, 1.0), (0.3, 0.0), (0.6, 1.0)], &[(0.12, 0.62), (0.48, 0.62)]],
        'B' => &[&[(0.0, 0.5), (0.0, 0.0), (0.4, 0.0), (0.55, 0.1), (0.55, 0.38), (0.4, 0.48), (0.0, 0.48), (0.42, 0.48), (0.6, 0.6), (0.6, 0.88), (0.45, 1.0), (0.0, 1.0), (0.0, 0.5)]],
        'C' => &[&[(0.6, 0.12), (0.45, 0.0), (0.2, 0.0), (0.03, 0.15), (0.0, 0.5), (0.03, 0.85), (0.2, 1.0), (0.45, 1.0), (0.6, 0.88)]],
        'D' => &[&[(0.0, 0.0), (0.0, 1.0), (0.3, 1.0), (0.55, 0.82), (0.6, 0.5), (0.55, 0.18), (0.3, 0.0), (0.0, 0.0)]],
        'E' => &[&[(0.6, 0.0), (0.0, 0.0), (0.0, 1.0), (0.6, 1.0)], &[(0.0, 0.5), (0.45, 0.5)]],
        'F' => &[&[(0.6, 0.0), (0.0, 0.0), (0.0, 1.0)], &[(0.0, 0.5), (0.45, 0.5)]],
        'G' => &[&[(0.6, 0.12), (0.45, 0.0), (0.2, 0.0), (0.03, 0.15), (0.0, 0.5), (0.03, 0.85), (0.2, 1.0), (0.45, 1.0), (0.6, 0.85), (0.6, 0.55), (0.35, 0.55)]],
        'H' => &[&[(0.0, 0.0), (0.0, 1.0)], &[(0.6, 0.0), (0.6, 1.0)], &[(0.0, 0.5), (0.6, 0.5)]],
        'I' => &[&[(0.3, 0.0), (0.3, 1.0)]],
        'J' => &[&[(0.5, 0.0), (0.5, 0.8), (0.35, 1.0), (0.12, 0.95), (0.02, 0.8)]],
        'K' => &[&[(0.0, 0.0), (0.0, 1.0)], &[(0.6, 0.0), (0.0, 0.6)], &[(0.2, 0.45), (0.6, 1.0)]],
        'L' => &[&[(0.0, 0.0), (0.0, 1.0), (0.6, 1.0)]],
        'T' => &[&[(0.0, 0.0), (0.6, 0.0)], &[(0.3, 0.0), (0.3, 1.0)]],
        'M' => &[&[(0.0, 1.0), (0.0, 0.0), (0.3, 0.6), (0.6, 0.0), (0.6, 1.0)]],
        'N' => &[&[(0.0, 1.0), (0.0, 0.0), (0.6, 1.0), (0.6, 0.0)]],
        'O' => &[&[(0.400, 0.000), (0.504, 0.017), (0.600, 0.067), (0.683, 0.146), (0.746, 0.250), (0.786, 0.371), (0.800, 0.500), (0.786, 0.629), (0.746, 0.750), (0.683, 0.854), (0.600, 0.933), (0.504, 0.983), (0.400, 1.000), (0.296, 0.983), (0.200, 0.933), (0.117, 0.854), (0.054, 0.750), (0.014, 0.629), (0.000, 0.500), (0.014, 0.371), (0.054, 0.250), (0.117, 0.146), (0.200, 0.067), (0.296, 0.017), (0.400, 0.000)]],
        'P' => &[&[(0.0, 1.0), (0.0, 0.0), (0.4, 0.0), (0.57, 0.12), (0.57, 0.4), (0.4, 0.52), (0.0, 0.52)]],
        'Q' => &[&[(0.400, 0.000), (0.504, 0.017), (0.600, 0.067), (0.683, 0.146), (0.746, 0.250), (0.786, 0.371), (0.800, 0.500), (0.786, 0.629), (0.746, 0.750), (0.683, 0.854), (0.600, 0.933), (0.504, 0.983), (0.400, 1.000), (0.296, 0.983), (0.200, 0.933), (0.117, 0.854), (0.054, 0.750), (0.014, 0.629), (0.000, 0.500), (0.014, 0.371), (0.054, 0.250), (0.117, 0.146), (0.200, 0.067), (0.296, 0.017), (0.400, 0.000)], &[(0.5, 0.7), (0.82, 1.05)]],
        'R' => &[&[(0.0, 1.0), (0.0, 0.0), (0.4, 0.0), (0.57, 0.12), (0.57, 0.4), (0.4, 0.52), (0.0, 0.52)], &[(0.3, 0.52), (0.6, 1.0)]],
        'S' => &[&[(0.57, 0.12), (0.4, 0.0), (0.15, 0.02), (0.03, 0.15), (0.08, 0.38), (0.3, 0.48), (0.52, 0.6), (0.58, 0.82), (0.45, 0.98), (0.18, 1.0), (0.0, 0.88)]],
        'U' => &[&[(0.0, 0.0), (0.0, 0.78), (0.12, 0.96), (0.3, 1.0), (0.48, 0.96), (0.6, 0.78), (0.6, 0.0)]],
        'V' => &[&[(0.0, 0.0), (0.3, 1.0), (0.6, 0.0)]],
        'W' => &[&[(0.0, 0.0), (0.15, 1.0), (0.3, 0.4), (0.45, 1.0), (0.6, 0.0)]],
        'X' => &[&[(0.0, 0.0), (0.6, 1.0)], &[(0.6, 0.0), (0.0, 1.0)]],
        'Y' => &[&[(0.0, 0.0), (0.3, 0.5), (0.6, 0.0)], &[(0.3, 0.5), (0.3, 1.0)]],
        'Z' => &[&[(0.0, 0.0), (0.6, 0.0), (0.0, 1.0), (0.6, 1.0)]],
        'a' => &[&[(0.5, 0.45), (0.3, 0.4), (0.08, 0.5), (0.02, 0.75), (0.1, 0.95), (0.3, 1.0), (0.5, 0.9)], &[(0.5, 0.4), (0.5, 1.0)]],
        'b' => &[&[(0.0, 0.0), (0.0, 1.0)], &[(0.0, 0.6), (0.2, 0.42), (0.4, 0.4), (0.55, 0.55), (0.58, 0.75), (0.5, 0.95), (0.3, 1.0), (0.0, 0.9)]],
        'c' => &[&[(0.55, 0.48), (0.35, 0.4), (0.12, 0.45), (0.02, 0.7), (0.12, 0.95), (0.35, 1.0), (0.55, 0.92)]],
        'd' => &[&[(0.58, 0.0), (0.58, 1.0)], &[(0.58, 0.6), (0.38, 0.42), (0.18, 0.4), (0.03, 0.55), (0.0, 0.75), (0.08, 0.95), (0.28, 1.0), (0.58, 0.9)]],
        'e' => &[&[(0.02, 0.7), (0.56, 0.7), (0.5, 0.48), (0.3, 0.4), (0.1, 0.47), (0.02, 0.7), (0.1, 0.93), (0.32, 1.0), (0.54, 0.92)]],
        'f' => &[&[(0.5, 0.05), (0.35, 0.0), (0.22, 0.08), (0.2, 0.25), (0.2, 1.0)], &[(0.02, 0.42), (0.45, 0.42)]],
        'g' => &[&[(0.55, 0.4), (0.55, 1.1), (0.45, 1.25), (0.2, 1.25), (0.05, 1.15)], &[(0.55, 0.55), (0.38, 0.4), (0.15, 0.42), (0.02, 0.62), (0.08, 0.85), (0.3, 0.92), (0.55, 0.8)]],
        'h' => &[&[(0.0, 0.0), (0.0, 1.0)], &[(0.0, 0.6), (0.2, 0.42), (0.42, 0.4), (0.55, 0.52), (0.55, 1.0)]],
        'i' => &[&[(0.2, 0.42), (0.2, 1.0)], &[(0.2, 0.15), (0.2, 0.22)]],
        'j' => &[&[(0.35, 0.42), (0.35, 1.12), (0.25, 1.25), (0.05, 1.2)], &[(0.35, 0.15), (0.35, 0.22)]],
        'k' => &[&[(0.05, 0.0), (0.05, 1.0)], &[(0.5, 0.42), (0.05, 0.75)], &[(0.2, 0.65), (0.55, 1.0)]],
        'l' => &[&[(0.15, 0.0), (0.15, 0.9), (0.25, 1.0), (0.35, 0.98)]],
        'm' => &[&[(0.0, 0.4), (0.0, 1.0)], &[(0.0, 0.55), (0.12, 0.42), (0.25, 0.42), (0.3, 0.55), (0.3, 1.0)], &[(0.3, 0.55), (0.42, 0.42), (0.55, 0.42), (0.6, 0.55), (0.6, 1.0)]],
        'n' => &[&[(0.02, 0.4), (0.02, 1.0)], &[(0.02, 0.58), (0.2, 0.42), (0.42, 0.4), (0.55, 0.52), (0.55, 1.0)]],
        'o' => &[&[(0.3, 0.4), (0.52, 0.48), (0.6, 0.7), (0.52, 0.92), (0.3, 1.0), (0.08, 0.92), (0.0, 0.7), (0.08, 0.48), (0.3, 0.4)]],
        'p' => &[&[(0.02, 0.4), (0.02, 1.25)], &[(0.02, 0.55), (0.22, 0.41), (0.42, 0.42), (0.56, 0.56), (0.58, 0.75), (0.48, 0.94), (0.28, 1.0), (0.02, 0.88)]],
        'q' => &[&[(0.56, 0.4), (0.56, 1.25)], &[(0.56, 0.55), (0.36, 0.41), (0.16, 0.42), (0.02, 0.56), (0.0, 0.75), (0.1, 0.94), (0.3, 1.0), (0.56, 0.88)]],
        'r' => &[&[(0.05, 0.4), (0.05, 1.0)], &[(0.05, 0.62), (0.2, 0.45), (0.35, 0.4), (0.5, 0.43)]],
        's' => &[&[(0.52, 0.45), (0.32, 0.4), (0.1, 0.44), (0.06, 0.58), (0.2, 0.68), (0.42, 0.74), (0.54, 0.86), (0.45, 0.98), (0.25, 1.0), (0.03, 0.94)]],
        't' => &[&[(0.22, 0.12), (0.22, 0.9), (0.32, 1.0), (0.48, 0.97)], &[(0.02, 0.42), (0.45, 0.42)]],
        'u' => &[&[(0.02, 0.4), (0.02, 0.85), (0.15, 1.0), (0.38, 0.98), (0.55, 0.82)], &[(0.55, 0.4), (0.55, 1.0)]],
        'v' => &[&[(0.0, 0.4), (0.28, 1.0), (0.56, 0.4)]],
        'w' => &[&[(0.0, 0.4), (0.15, 1.0), (0.3, 0.6), (0.45, 1.0), (0.6, 0.4)]],
        'z' => &[&[(0.03, 0.42), (0.55, 0.42), (0.03, 1.0), (0.57, 1.0)]],
        'ü' => &[&[(0.02, 0.4), (0.02, 0.85), (0.15, 1.0), (0.38, 0.98), (0.55, 0.82)], &[(0.55, 0.4), (0.55, 1.0)], &[(0.15, 0.2), (0.15, 0.27)], &[(0.42, 0.2), (0.42, 0.27)]],
        'ö' => &[&[(0.3, 0.4), (0.52, 0.48), (0.6, 0.7), (0.52, 0.92), (0.3, 1.0), (0.08, 0.92), (0.0, 0.7), (0.08, 0.48), (0.3, 0.4)], &[(0.18, 0.2), (0.18, 0.27)], &[(0.42, 0.2), (0.42, 0.27)]],
        'ç' => &[&[(0.55, 0.48), (0.35, 0.4), (0.12, 0.45), (0.02, 0.7), (0.12, 0.95), (0.35, 1.0), (0.55, 0.92)], &[(0.33, 1.0), (0.33, 1.1), (0.22, 1.2)]],
        'ş' => &[&[(0.52, 0.45), (0.32, 0.4), (0.1, 0.44), (0.06, 0.58), (0.2, 0.68), (0.42, 0.74), (0.54, 0.86), (0.45, 0.98), (0.25, 1.0), (0.03, 0.94)], &[(0.28, 1.0), (0.28, 1.1), (0.17, 1.2)]],
        'ğ' => &[&[(0.55, 0.4), (0.55, 1.1), (0.45, 1.25), (0.2, 1.25), (0.05, 1.15)], &[(0.55, 0.55), (0.38, 0.4), (0.15, 0.42), (0.02, 0.62), (0.08, 0.85), (0.3, 0.92), (0.55, 0.8)], &[(0.12, 0.17), (0.28, 0.28), (0.44, 0.17)]],
        'ı' => &[&[(0.2, 0.42), (0.2, 1.0)]],
        'İ' => &[&[(0.3, 0.0), (0.3, 1.0)], &[(0.3, -0.22), (0.3, -0.13)]],
        'Ü' => &[&[(0.0, 0.0), (0.0, 0.78), (0.12, 0.96), (0.3, 1.0), (0.48, 0.96), (0.6, 0.78), (0.6, 0.0)], &[(0.15, -0.22), (0.15, -0.13)], &[(0.45, -0.22), (0.45, -0.13)]],
        'Ö' => &[&[(0.400, 0.000), (0.504, 0.017), (0.600, 0.067), (0.683, 0.146), (0.746, 0.250), (0.786, 0.371), (0.800, 0.500), (0.786, 0.629), (0.746, 0.750), (0.683, 0.854), (0.600, 0.933), (0.504, 0.983), (0.400, 1.000), (0.296, 0.983), (0.200, 0.933), (0.117, 0.854), (0.054, 0.750), (0.014, 0.629), (0.000, 0.500), (0.014, 0.371), (0.054, 0.250), (0.117, 0.146), (0.200, 0.067), (0.296, 0.017), (0.400, 0.000)], &[(0.25, -0.22), (0.25, -0.13)], &[(0.55, -0.22), (0.55, -0.13)]],
        'Ç' => &[&[(0.6, 0.12), (0.45, 0.0), (0.2, 0.0), (0.03, 0.15), (0.0, 0.5), (0.03, 0.85), (0.2, 1.0), (0.45, 1.0), (0.6, 0.88)], &[(0.33, 1.0), (0.33, 1.1), (0.22, 1.2)]],
        'Ş' => &[&[(0.57, 0.12), (0.4, 0.0), (0.15, 0.02), (0.03, 0.15), (0.08, 0.38), (0.3, 0.48), (0.52, 0.6), (0.58, 0.82), (0.45, 0.98), (0.18, 1.0), (0.0, 0.88)], &[(0.3, 1.0), (0.3, 1.1), (0.19, 1.2)]],
        'Ğ' => &[&[(0.6, 0.12), (0.45, 0.0), (0.2, 0.0), (0.03, 0.15), (0.0, 0.5), (0.03, 0.85), (0.2, 1.0), (0.45, 1.0), (0.6, 0.85), (0.6, 0.55), (0.35, 0.55)], &[(0.15, -0.25), (0.3, -0.12), (0.45, -0.25)]],
        '[' => &[&[(0.35, -0.05), (0.12, -0.05), (0.12, 1.05), (0.35, 1.05)]],
        ']' => &[&[(0.05, -0.05), (0.28, -0.05), (0.28, 1.05), (0.05, 1.05)]],
        '(' => &[&[(0.3, 0.0), (0.12, 0.2), (0.05, 0.5), (0.12, 0.8), (0.3, 1.0)]],
        ')' => &[&[(0.05, 0.0), (0.23, 0.2), (0.3, 0.5), (0.23, 0.8), (0.05, 1.0)]],
        '+' => &[&[(0.05, 0.55), (0.5, 0.55)], &[(0.275, 0.33), (0.275, 0.77)]],
        '=' => &[&[(0.05, 0.45), (0.5, 0.45)], &[(0.05, 0.68), (0.5, 0.68)]],
        '/' => &[&[(0.0, 1.05), (0.4, -0.05)]],
        'θ' => &[&[(0.3, 0.0), (0.53, 0.15), (0.6, 0.5), (0.53, 0.85), (0.3, 1.0), (0.07, 0.85), (0.0, 0.5), (0.07, 0.15), (0.3, 0.0)], &[(0.02, 0.5), (0.58, 0.5)]],
        'Δ' => &[&[(0.3, 0.0), (0.62, 1.0), (-0.02, 1.0), (0.3, 0.0)]],
        'Ω' => &[&[(0.0, 1.0), (0.2, 1.0), (0.2, 0.86), (0.05, 0.66), (0.0, 0.42), (0.1, 0.15), (0.3, 0.0), (0.5, 0.15), (0.6, 0.42), (0.55, 0.66), (0.4, 0.86), (0.4, 1.0), (0.6, 1.0)]],
        '\'' => &[&[(0.12, -0.02), (0.06, 0.28)]],
        'λ' => &[&[(0.05, 0.0), (0.2, 0.05), (0.6, 1.0)], &[(0.33, 0.45), (0.0, 1.0)]],
        'α' => &[&[(0.62, 0.35), (0.5, 0.72), (0.36, 0.95), (0.18, 1.0), (0.04, 0.86), (0.02, 0.6), (0.14, 0.4), (0.32, 0.36), (0.46, 0.55), (0.62, 1.0)]],
        'μ' => &[&[(0.05, 0.35), (0.05, 1.25)], &[(0.05, 0.78), (0.14, 0.96), (0.32, 1.0), (0.48, 0.88), (0.55, 0.7)], &[(0.55, 0.35), (0.55, 1.0)]],
        _ => &[],
    }
}

/// Pen advance after a stroke glyph, in glyph heights — the minus sign
/// and comma are narrow, so a fixed advance would leave "- 8" gaps.
fn stroke_advance(c: char) -> f32 {
    match c {
        '-' => 0.55,
        ',' | ':' | '.' | '·' => 0.35,
        '−' => 0.6,
        '×' => 0.6,
        '°' => 0.4,
        '/' => 0.55,
        '\'' => 0.3,
        '=' => 0.65,
        'I' | 'İ' | 'i' | 'ı' | 'l' | '[' | ']' | '(' | ')' => 0.5,
        'r' | 'f' | 't' | 'j' => 0.65,
        // A full circle, so it never reads as the digit 0.
        'O' | 'Q' | 'Ö' => 1.0,
        _ => 0.8,
    }
}

/// Width of the translation of `text`; see `stroke_text`.
pub fn stroke_text_width(text: &str, height: f32) -> f32 {
    let (shown, scale) = fitted(text, height, |t| stroke_width_raw(t, height));
    stroke_width_raw(shown, height * scale)
}

fn stroke_width_raw(text: &str, height: f32) -> f32 {
    if !has_strokes(text) {
        return traced(text, height).1;
    }
    // The last glyph's ink ends at its box width, not at its advance.
    let advance: f32 = text.chars().map(stroke_advance).sum();
    match text.chars().last() {
        Some(last) => (advance - stroke_advance(last) + if matches!(last, 'O' | 'Q' | 'Ö') { 0.8 } else { 0.6 }) * height,
        None => 0.0,
    }
}

/// Pen advance of `text` (where the next glyph would start), for laying
/// out runs of different sizes one after another.
pub fn stroke_text_advance(text: &str, height: f32) -> f32 {
    if !has_strokes(text) {
        return traced(text, height).1;
    }
    text.chars().map(stroke_advance).sum::<f32>() * height
}

/// The translation of `text` as single-line strokes, made smaller where it
/// is much wider than the Turkish.
pub fn stroke_text(text: &str, top_left: Vec2, height: f32) -> Vec<Vec<Vec2>> {
    let (shown, scale) = fitted(text, height, |t| stroke_width_raw(t, height));
    stroke_text_raw(shown, top_left + Vec2::new(0.0, height * (1.0 - scale) * 0.6), height * scale)
}

pub fn stroke_text_raw(text: &str, top_left: Vec2, height: f32) -> Vec<Vec<Vec2>> {
    if !has_strokes(text) {
        return traced(text, height).0.iter().map(|l| l.iter().map(|&p| top_left + p * height).collect()).collect();
    }
    let mut out = Vec::new();
    let mut x = 0.0;
    for c in text.chars() {
        let origin = top_left + Vec2::new(x * height, 0.0);
        for poly in stroke_glyph(c) {
            out.push(poly.iter().map(|&(gx, gy)| origin + Vec2::new(gx, gy) * height).collect());
        }
        x += stroke_advance(c);
    }
    out
}

/// Whether every character has a stroke glyph; other alphabets are traced
/// from the fonts instead.
fn has_strokes(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || !stroke_glyph(c).is_empty())
}

type Traced = Rc<Vec<Vec<Vec2>>>;

thread_local! {
    static WRITER: RefCell<Yazici> = RefCell::new(Yazici::yeni(crate::font_atlas::embedded_font(), false));
    static TRACED: RefCell<HashMap<String, (Traced, f32)>> = RefCell::default();
}

/// Center lines of `text`'s glyphs for a cap height of 1 (top-left origin,
/// y down), and its width at `height`.
fn traced(text: &str, height: f32) -> (Traced, f32) {
    const PX: u32 = 56;
    const CAP: f32 = PX as f32 * 0.729;
    if let Some((lines, w)) = TRACED.with_borrow(|t| t.get(text).cloned()) {
        return (lines, w * height);
    }
    let (lines, width) = WRITER.with_borrow_mut(|w| {
        let s = w.satir(text, PX);
        let mut lines = Vec::new();
        for y in &s.yerler {
            let g = w.glif(y.font, y.glif, PX);
            let at = Vec2::new(y.x + g.xmin as f32, CAP - y.y - (g.ymin + g.height as i32) as f32);
            lines.extend(center_lines(&g.bitmap, g.width, g.height).into_iter().map(|l| l.into_iter().map(|p| (at + p) / CAP).collect()));
        }
        (Rc::new(lines), s.genislik / CAP)
    });
    TRACED.with_borrow_mut(|t| {
        if t.len() > 500 {
            t.clear();
        }
        t.insert(text.to_string(), (lines.clone(), width));
    });
    (lines, width * height)
}

/// Thins a coverage bitmap to one-pixel lines (Zhang–Suen) and follows them.
fn center_lines(bitmap: &[u8], w: usize, h: usize) -> Vec<Vec<Vec2>> {
    // One empty pixel all around, so neighbours always exist.
    let (gw, gh) = (w + 2, h + 2);
    let mut on = vec![false; gw * gh];
    for y in 0..h {
        for x in 0..w {
            on[(y + 1) * gw + x + 1] = bitmap[y * w + x] > 110;
        }
    }
    let ring = |i: usize| [i - gw, i - gw + 1, i + 1, i + gw + 1, i + gw, i + gw - 1, i - 1, i - gw - 1];
    loop {
        let mut changed = false;
        for pass in 0..2 {
            let mut gone = Vec::new();
            for i in (0..on.len()).filter(|&i| on[i]) {
                let n = ring(i).map(|k| on[k]);
                let count = n.iter().filter(|b| **b).count();
                let turns = (0..8).filter(|&k| !n[k] && n[(k + 1) % 8]).count();
                let open = if pass == 0 { !(n[0] && n[2] && n[4]) && !(n[2] && n[4] && n[6]) } else { !(n[0] && n[2] && n[6]) && !(n[0] && n[4] && n[6]) };
                if (2..=6).contains(&count) && turns == 1 && open {
                    gone.push(i);
                }
            }
            changed |= !gone.is_empty();
            for i in gone {
                on[i] = false;
            }
        }
        if !changed {
            break;
        }
    }
    let point = |i: usize| Vec2::new((i % gw) as f32 - 0.5, (i / gw) as f32 - 0.5);
    let ends: Vec<usize> = (0..on.len()).filter(|&i| on[i] && ring(i).iter().filter(|k| on[**k]).count() == 1).collect();
    let mut used = vec![false; on.len()];
    let mut lines = Vec::new();
    for start in ends.into_iter().chain(0..on.len()) {
        if !on[start] || used[start] {
            continue;
        }
        // Start from the line this one branches off.
        let mut path: Vec<usize> = ring(start).into_iter().filter(|&k| used[k]).take(1).collect();
        let mut at = start;
        loop {
            used[at] = true;
            path.push(at);
            // Straight neighbours first: a diagonal would skip a corner.
            let r = ring(at);
            let Some(next) = [0, 2, 4, 6, 1, 3, 5, 7].map(|k| r[k]).into_iter().find(|&k| on[k] && !used[k]) else { break };
            at = next;
        }
        // Close a loop, or join the line it runs into.
        let last = *path.last().unwrap();
        if let Some(&k) = ring(last).iter().find(|&&k| on[k] && used[k] && path.len() > 3 && k != path[path.len() - 2]) {
            path.push(k);
        }
        let mut pts: Vec<Vec2> = path.into_iter().map(point).collect();
        if pts.len() == 1 {
            pts.push(pts[0] + Vec2::new(0.5, 0.0));
        }
        lines.push(simplify(&pts, 0.7));
    }
    lines
}

/// Drops the points closer than `tolerance` to the line without them.
fn simplify(pts: &[Vec2], tolerance: f32) -> Vec<Vec2> {
    let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else { return Vec::new() };
    let d = (b - a).normalize_or_zero();
    let away = |p: Vec2| if d == Vec2::ZERO { p.distance(a) } else { (p - a).perp_dot(d).abs() };
    let far = (1..pts.len().saturating_sub(1)).max_by(|&i, &j| away(pts[i]).total_cmp(&away(pts[j])));
    match far.filter(|&i| away(pts[i]) > tolerance) {
        Some(i) => {
            let mut v = simplify(&pts[..=i], tolerance);
            v.pop();
            v.extend(simplify(&pts[i..], tolerance));
            v
        }
        None => vec![a, b],
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn other_alphabets_are_traced_from_the_font() {
        assert!(has_strokes("Nüfus: 3"));
        assert!(!has_strokes("Население"));
        // An "L" of filled strokes becomes one line with its corner.
        let (w, h) = (20, 30);
        let bitmap: Vec<u8> = (0..w * h).map(|i| if i % w < 5 || i / w >= 25 { 255 } else { 0 }).collect();
        let lines = center_lines(&bitmap, w, h);
        let length: f32 = lines.iter().flat_map(|l| l.windows(2).map(|p| p[0].distance(p[1]))).sum();
        assert!((32.0..50.0).contains(&length), "{length} {lines:?}");
        let s = stroke_text_raw("Ж", Vec2::ZERO, 20.0);
        assert!(!s.is_empty() && s.iter().flatten().all(|p| p.y > -2.0 && p.y < 22.0), "{s:?}");
    }

    use super::*;

    #[test]
    fn dashes_run_across_vertices() {
        // 10 + 10 long L-shape, dash 4 gap 2: dashes at 0-4, 6-10 (corner),
        // 12-16, 18-20.
        let pts = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0)];
        let dashes = dash_polyline(&pts, 4.0, 2.0);
        assert_eq!(dashes.len(), 4);
        // The dash over the corner keeps the corner point.
        assert!(dashes[1].contains(&Vec2::new(10.0, 0.0)));
        let total: f32 = dashes.iter().flat_map(|d| d.windows(2).map(|w| w[0].distance(w[1]))).sum();
        assert!((total - 14.0).abs() < 1e-3, "{total}");
    }

    #[test]
    fn every_label_char_has_a_glyph() {
        for c in "0123456789-,:.×·−φ%°+=/'θΔαμλΩ[]()ABCÇDEFGĞHIİJKLMNOÖPQRSŞTUÜVWXYZabcçdefgğhıijklmnoöpqrsştuüvwxyz".chars() {
            assert!(!stroke_glyph(c).is_empty(), "{c}");
        }
    }
}
