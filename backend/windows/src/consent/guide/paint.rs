//! Premultiplied BGRA for the click-through guide. No screen pixels are read here.
use windows_sys::Win32::Foundation::SIZE;

fn color(rgb: u32, opacity: f32) -> u32 {
    let a = (opacity.clamp(0., 1.) * 255.).round() as u32;
    let channel = |shift: u32| (((rgb >> shift & 255) * a + 127) / 255) << shift;
    (a << 24) | channel(16) | channel(8) | channel(0)
}

fn triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let edge = |(x, y): (f32, f32), (u, v): (f32, f32)| {
        ((u - x) * (p.1 - y) - (v - y) * (p.0 - x)) / (u - x).hypot(v - y)
    };
    edge(a, b).min(edge(b, c)).min(edge(c, a))
}

pub(super) fn cursor(pixels: &mut [u32], size: SIZE, scale: f32, t: f32) {
    let phase = (t * 1.5) % 1.;
    let radius = 9. + phase * 13.;
    let rise = (1. - (t * 6.).min(1.)).powi(3) * 6.;
    for (i, v) in pixels.iter_mut().enumerate() {
        let x = (i % size.cx as usize) as f32 / scale - 24.;
        let y = (i / size.cx as usize) as f32 / scale - 24.;
        let d = x.hypot(y);
        let p = (x - rise * 0.6, y - rise);
        // Split the pointer at its notch. The tip settles at the requested pixel.
        let arrow = triangle(p, (0., 0.), (19., 14.), (8., 15.)).max(triangle(
            p,
            (0., 0.),
            (8., 15.),
            (2., 24.),
        ));
        *v = if arrow > -0.4 {
            color(0x2874ef, 1.)
        } else if arrow > -2. {
            color(0xf5f9ff, (-arrow * 3.).min((arrow + 2.) * scale))
        } else if arrow > -3.6 {
            color(0x071227, 0.55 * (arrow + 3.6))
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
