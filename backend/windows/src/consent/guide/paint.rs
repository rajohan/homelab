//! Premultiplied BGRA for the click-through guide. No screen pixels are read here.
use windows_sys::Win32::Foundation::SIZE;

fn color(rgb: u32, opacity: f32) -> u32 {
    let a = (opacity.clamp(0., 1.) * 255.).round() as u32;
    let channel = |shift: u32| (((rgb >> shift & 255) * a + 127) / 255) << shift;
    (a << 24) | channel(16) | channel(8) | channel(0)
}

/// Distance to the four finite edges keeps the outline round at the tip and notch.
fn pointer(x: f32, y: f32) -> f32 {
    let mut inside = false;
    let mut d2 = f32::MAX;
    let (mut a, mut b) = (0., 0.);
    for (u, v) in [(18., 13.), (8., 14.), (2., 23.), (0., 0.)] {
        let (dx, dy) = (u - a, v - b);
        if (b > y) != (v > y) && x < a + (y - b) * dx / dy {
            inside = !inside;
        }
        let t = (((x - a) * dx + (y - b) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        d2 = d2.min((x - a - t * dx).powi(2) + (y - b - t * dy).powi(2));
        (a, b) = (u, v);
    }
    if inside { -d2.sqrt() } else { d2.sqrt() }
}

pub(super) fn cursor(pixels: &mut [u32], size: SIZE, scale: f32, t: f32) {
    let phase = (t * 2.).min(1.);
    let radius = 9. + phase * 13.;
    for (i, v) in pixels.iter_mut().enumerate() {
        let x = (i % size.cx as usize) as f32 / scale - 24.;
        let y = (i / size.cx as usize) as f32 / scale - 24.;
        let d = x.hypot(y);
        // Leave the right side of the hotspot free for the Windows pointer.
        let edge = pointer(-x - 1., y - 1.);
        *v = if edge < 1.5 {
            let light = ((edge - 0.5) * scale + 0.5).clamp(0., 1.);
            let mix =
                |blue: f32, white: f32| (blue + light * (white - blue)).round() as u32;
            color(
                mix(40., 245.) << 16 | mix(116., 249.) << 8 | mix(239., 255.),
                1.,
            )
        } else if edge < 3. {
            let shadow = ((edge - 2.) * scale + 0.5).clamp(0., 1.);
            let light = (1. - shadow) * 255.;
            color(
                (light as u32) * 0x010101,
                (3. - edge).min(1.) * (1. - 0.4 * shadow),
            )
        } else {
            let ring = (1.5 - (radius - d).abs()).clamp(0., 1.) * (1. - phase) * 0.95;
            color(0x5bafff, ring + (1. - d / 23.).max(0.) * 0.35)
        }
    }
}

pub(super) fn outline(pixels: &mut [u32], size: SIZE, scale: f32) {
    let width = size.cx as usize;
    let (w, h) = (size.cx as f32 / 2., size.cy as f32 / 2.);
    let r = (8. * scale).min(w.min(h));
    let edge = (4. * scale).ceil() as usize;
    let fill = color(0x508fff, 0.10);
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        let dy = (y as f32 + 0.5 - h).abs() - h + r;
        let shade = |x: usize| {
            let dx = (x as f32 + 0.5 - w).abs() - w + r;
            let d = (r - dx.max(dy).min(0.) - dx.max(0.).hypot(dy.max(0.))) / scale;
            if d < 1. {
                color(0x082553, 0.85 * d * scale)
            } else if d < 3. {
                color(0x64b3ff, 1.)
            } else if d < 4. {
                color(0x153d75, 0.6 * (4. - d))
            } else {
                fill
            }
        };
        if dy <= 0.
            && h >= edge as f32
            && width > 2 * edge
            && y >= edge
            && y + edge < size.cy as usize
        {
            row.fill(fill);
            for x in 0..edge {
                row[x] = shade(x);
                row[width - 1 - x] = row[x];
            }
        } else {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = shade(x);
            }
        }
    }
}
