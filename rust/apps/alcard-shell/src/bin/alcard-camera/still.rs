//! Read packed I420 from y4menc, which removes any camera DMA stride padding.
use super::media::Frame;
use std::io::{self, BufRead, Read};
use std::sync::Arc;
use tiny_skia::Pixmap;

const WIDTH: usize = 3280;
const HEIGHT: usize = 2464;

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

pub fn header(input: &mut impl BufRead) -> io::Result<()> {
    let header = line(input)?;
    let fields: Vec<_> = header.split_whitespace().collect();
    if fields.first() != Some(&"YUV4MPEG2")
        || !fields.contains(&"W3280")
        || !fields.contains(&"H2464")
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

pub fn read(input: &mut impl BufRead) -> io::Result<Frame> {
    if line(input)?.split_whitespace().next() != Some("FRAME") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Missing frame marker",
        ));
    }
    let size = WIDTH * HEIGHT;
    let mut raw = vec![0; size + size / 2];
    input.read_exact(&mut raw)?;
    let mut preview = Pixmap::new(192, 144).unwrap();
    for (index, pixel) in preview
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let x = (index % 192 * (WIDTH - 1) + 95) / 191;
        let y = (index / 192 * (HEIGHT - 1) + 71) / 143;
        let chroma = y / 2 * (WIDTH / 2) + x / 2;
        let luma = 298 * (i32::from(raw[y * WIDTH + x]) - 16);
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
    Ok(Frame {
        preview,
        still: Some(Arc::new(raw)),
    })
}

#[cfg(test)]
#[path = "unit_tests/still.rs"]
mod tests;
