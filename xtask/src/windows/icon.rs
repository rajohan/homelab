//! Rasterize the three white polygons of the shared brand SVG into the public Windows icon sizes.
use super::*;
use std::io::Write;
type Point = (f64, f64);
fn numbers(value: &str) -> Result<Vec<f64>> {
    value
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(|v| {
            v.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| "Invalid SVG coordinate".into())
        })
        .collect()
}
fn render(
    box_: [f64; 4],
    polygons: &[Vec<Point>],
    size: u16,
    transparent: bool,
) -> Result<Vec<u8>> {
    // Compute uniform subpixel coverage using horizontal intersections (SVG even-odd fill).
    let side = usize::from(size);
    let samples = 8;
    let full = side * samples;
    let mut coverage = vec![0u8; side * side];
    for sy in 0..full {
        let y = box_[1] + (sy as f64 + 0.5) * box_[3] / full as f64;
        let mut row = vec![false; full];
        for polygon in polygons {
            let mut crossings = Vec::new();
            for (&(x0, y0), &(x1, y1)) in
                polygon.iter().zip(polygon.iter().cycle().skip(1))
            {
                if (y0 > y) != (y1 > y) {
                    crossings.push(x0 + (y - y0) * (x1 - x0) / (y1 - y0));
                }
            }
            crossings.sort_by(f64::total_cmp);
            if crossings.len() % 2 != 0 {
                return Err("Invalid closed polygon".into());
            }
            for span in crossings.as_chunks::<2>().0 {
                let sample = |x: f64| {
                    (((x - box_[0]) * full as f64 / box_[2] - 0.5).ceil() as isize)
                        .clamp(0, full as isize) as usize
                };
                row[sample(span[0])..sample(span[1])].fill(true);
            }
        }
        for (x, on) in row.into_iter().enumerate() {
            if on {
                coverage[sy / samples * side + x / samples] += 1;
            }
        }
    }
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, u32::from(size), u32::from(size));
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    let pixels: Vec<_> = coverage
        .into_iter()
        .flat_map(|c| {
            let alpha = ((u16::from(c) * 255 + 32) / 64) as u8;
            if transparent {
                [255, 255, 255, alpha]
            } else {
                [alpha, alpha, alpha, 255]
            }
        })
        .collect();
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok(output)
}
pub(super) fn generate(input: &Path, out: &Path) -> Result {
    let source = fs::read_to_string(input)?;
    let svg = roxmltree::Document::parse(&source)?;
    let svg = svg.root_element();
    if svg.tag_name().name() != "svg"
        || svg.tag_name().namespace() != Some("http://www.w3.org/2000/svg")
    {
        return Err("Expected SVG icon".into());
    }
    let bounds: [f64; 4] = numbers(svg.attribute("viewBox").ok_or("Missing viewBox")?)?
        .try_into()
        .map_err(|_| "Invalid viewBox")?;
    if bounds[2] <= 0.0 || bounds[2] != bounds[3] {
        return Err("Expected square icon".into());
    }
    let mut polygons = Vec::new();
    let mut black = false;
    for node in svg.children().filter(|n| n.is_element()) {
        match node.tag_name().name() {
            "rect" if node.attribute("fill") == Some("#000") => black = true,
            "polygon" => {
                let coords = numbers(node.attribute("points").ok_or("Missing polygon")?)?;
                if coords.len() < 6 || coords.len() % 2 != 0 {
                    return Err("Invalid polygon".into());
                }
                polygons.push(
                    coords
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| (p[0], p[1]))
                        .collect(),
                );
            }
            "defs" => {}
            _ => return Err("Requalify the updated artwork".into()),
        }
    }
    if polygons.len() != 3 || !black {
        return Err("Expected the shared monochrome artwork".into());
    }
    // Setup draws the white mark on its own panel. Preserve the SVG's
    // padding and subpixel coverage without the launcher icon's black tile.
    if out.extension() == Some(OsStr::new("png")) {
        fs::write(out, render(bounds, &polygons, 360, true)?)?;
        return Ok(());
    }
    let sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut images = Vec::new();
    for size in sizes {
        images.push(render(bounds, &polygons, size, false)?);
    }
    let apple = render(bounds, &polygons, 180, false)?;
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut offset = 6 + 16 * sizes.len();
    for (size, png) in sizes.into_iter().zip(&images) {
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend((offset as u32).to_le_bytes());
        offset += png.len();
    }
    for png in &images {
        ico.write_all(png)?;
    }
    let stem = out
        .file_stem()
        .and_then(OsStr::to_str)
        .ok_or("Expected ICO output")?;
    fs::write(out.with_file_name(format!("{stem}-180.png")), apple)?;
    fs::write(
        out.with_extension("png"),
        images.last().ok_or("Missing icon image")?,
    )?;
    fs::write(out, ico)?;
    Ok(())
}
