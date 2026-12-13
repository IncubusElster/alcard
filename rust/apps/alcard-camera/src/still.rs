//! Read packed I420 from y4menc, which removes any camera DMA stride padding.
use super::media::Frame;
use std::io::{self, BufRead, Read, Write};
use std::sync::Arc;
use tiny_skia::Pixmap;

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub wide: bool,
    pub full: bool,
}

#[derive(Clone, Copy)]
struct Crop {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

impl Settings {
    pub fn source(self) -> (usize, usize) {
        if self.full {
            (3280, 2464)
        } else {
            (1640, 1232)
        }
    }

    fn crop(self) -> Crop {
        let (w, h) = self.source();
        // An exact 16:9 rectangle with even coordinates for subsampled chroma.
        let width = if self.wide { w / 32 * 32 } else { w };
        let height = if self.wide { width / 16 * 9 } else { h };
        Crop {
            x: ((w - width) / 2) & !1,
            y: ((h - height) / 2) & !1,
            width,
            height,
        }
    }
}

enum Pixels {
    Packed(Vec<u8>),
    Isp(super::isp::Sample),
}

pub struct Photo {
    settings: Settings,
    pixels: Pixels,
}

impl Photo {
    pub fn dimensions(&self) -> (usize, usize) {
        let crop = self.settings.crop();
        (crop.width, crop.height)
    }

    pub fn write_i420(&self, mut out: impl Write) -> io::Result<()> {
        let (width, height) = self.settings.source();
        let packed;
        let raw = match &self.pixels {
            Pixels::Packed(raw) => raw,
            Pixels::Isp(sample) => {
                packed = sample.copy_i420(width, height)?;
                &packed
            }
        };
        if !self.settings.wide {
            return out.write_all(raw);
        }
        let crop = self.settings.crop();
        let size = width * height;
        for (start, divisor) in [(0, 1), (size, 2), (size + size / 4, 2)] {
            let stride = width / divisor;
            let offset = start + (crop.y / divisor) * stride + crop.x / divisor;
            for y in 0..crop.height / divisor {
                let row = offset + y * stride;
                out.write_all(&raw[row..row + crop.width / divisor])?;
            }
        }
        Ok(())
    }
}

fn line(input: &mut impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    input.take(512).read_line(&mut line)?;
    if !line.ends_with('\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Incomplete Y4M header",
        ));
    }
    Ok(line)
}

pub fn header(input: &mut impl BufRead, settings: Settings) -> io::Result<()> {
    let header = line(input)?;
    let fields: Vec<_> = header.split_whitespace().collect();
    let (width, height) = settings.source();
    if fields.first() != Some(&"YUV4MPEG2")
        || !fields.contains(&format!("W{width}").as_str())
        || !fields.contains(&format!("H{height}").as_str())
        || !fields
            .iter()
            .any(|s| matches!(*s, "C420" | "C420jpeg" | "C420mpeg2" | "C420paldv"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unexpected camera stream",
        ));
    }
    Ok(())
}

pub fn read(input: &mut impl BufRead, settings: Settings) -> io::Result<Frame> {
    if line(input)?.split_whitespace().next() != Some("FRAME") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Missing frame marker",
        ));
    }
    let (width, height) = settings.source();
    let size = width * height;
    let mut raw = vec![0; size + size / 2];
    input.read_exact(&mut raw)?;
    Ok(Frame {
        preview: preview(&raw, settings, 1),
        still: Some(Arc::new(Photo {
            pixels: Pixels::Packed(raw),
            settings,
        })),
    })
}

pub(super) fn isp_frame(settings: Settings, photo: super::isp::Sample, small: &[u8]) -> Frame {
    Frame {
        preview: preview(small, settings, 8),
        still: Some(Arc::new(Photo {
            pixels: Pixels::Isp(photo),
            settings,
        })),
    }
}

// Both ISP outputs cover the same sensor rectangle. Sample the same normalized
// coordinates, including the wide crop, on either the full or reduced plane.
fn preview(raw: &[u8], settings: Settings, divisor: usize) -> Pixmap {
    let (sw, sh) = settings.source();
    let (width, height) = (sw / divisor, sh / divisor);
    let size = width * height;
    let crop = settings.crop();
    let pw: usize = if settings.wide { 256 } else { 192 };
    let mut preview = Pixmap::new(pw as u32, 144).unwrap();
    for (index, pixel) in preview
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let x = crop.x + (index % pw * (crop.width - 1) + (pw - 1) / 2) / (pw - 1);
        let y = crop.y + (index / pw * (crop.height - 1) + 71) / 143;
        let (x, y) = (x / divisor, y / divisor);
        let chroma = y / 2 * (width / 2) + x / 2;
        let luma = 298 * (i32::from(raw[y * width + x]) - 16);
        let u = i32::from(raw[size + chroma]) - 128;
        let v = i32::from(raw[size + size / 4 + chroma]) - 128;
        let channel = |value: i32| ((value + 128) >> 8).clamp(0, 255) as u8;
        pixel.copy_from_slice(&[
            channel(luma + 409 * v),
            channel(luma - 100 * u - 208 * v),
            channel(luma + 516 * u),
            255,
        ]);
    }
    preview
}

#[cfg(test)]
#[path = "unit_tests/still.rs"]
mod tests;
