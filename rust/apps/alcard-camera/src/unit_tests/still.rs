use super::*;
use std::io::Cursor;

#[test]
fn preview_and_jpeg_input_use_the_same_luma_and_chroma_rectangle() {
    for (full, wide, left, top, w, h) in [
        (false, false, 0, 0, 1640, 1232),
        (false, true, 4, 156, 1632, 918),
        (true, false, 0, 0, 3280, 2464),
        (true, true, 8, 314, 3264, 1836),
    ] {
        let settings = Settings { full, wide };
        let (sw, sh) = settings.source();
        let mut data = format!("YUV4MPEG2 C420mpeg2 W{sw} H{sh} Ip\nFRAME\n").into_bytes();
        let start = data.len();
        data.resize(start + sw * sh * 3 / 2, 128);
        for ((x, y), level) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)]
            .into_iter()
            .zip([16, 81, 145, 235])
        {
            data[start + (top + y) * sw + left + x] = level;
        }
        // Mark the first and last selected row in each chroma plane, away from the corners.
        for (n, mark) in [42, 210].into_iter().enumerate() {
            let plane = start + sw * sh + n * (sw * sh / 4);
            for row in [0, h / 2 - 1] {
                data[plane + (top / 2 + row) * (sw / 2) + left / 2 + 1] = mark;
            }
        }
        let mut input = Cursor::new(data);
        header(&mut input, settings).unwrap();
        let frame = read(&mut input, settings).unwrap();
        let pw = if wide { 256 } else { 192 };
        assert_eq!(frame.preview.width() as usize, pw);
        for (i, val) in [0, pw - 1, 143 * pw, 144 * pw - 1]
            .into_iter()
            .zip([0, 76, 150, 255])
        {
            assert_eq!(frame.preview.data()[4 * i], val);
        }
        let photo = frame.still.unwrap();
        assert_eq!(photo.dimensions(), (w, h));
        let mut packed = Vec::new();
        photo.write_i420(&mut packed).unwrap();
        assert_eq!(packed.len(), w * h * 3 / 2);
        for (i, level) in [0, w - 1, (h - 1) * w, w * h - 1]
            .into_iter()
            .zip([16, 81, 145, 235])
        {
            assert_eq!(packed[i], level);
        }
        for (n, mark) in [42, 210].into_iter().enumerate() {
            let plane = w * h + n * (w * h / 4);
            for row in [0, h / 2 - 1] {
                assert_eq!(packed[plane + row * (w / 2) + 1], mark);
            }
        }
        assert!(read(&mut input, settings).is_err());
    }
}

#[test]
fn rejects_unexpected_dimensions_and_incomplete_frame() {
    let settings = Settings::default();
    assert!(header(&mut &b"YUV4MPEG2 W3280 H2464 C420\n"[..], settings).is_err());
    assert!(read(&mut &b"FRAME\nshort"[..], settings).is_err());
}

#[test]
fn reduced_isp_preview_samples_the_same_sensor_bounds_in_both_formats() {
    for (wide, x0, y0, x1, y1, pw) in [(false, 0, 0, 409, 307, 192), (true, 1, 39, 408, 268, 256)] {
        let mut small = vec![128; 410 * 308 * 3 / 2];
        for ((x, y), level) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
            .into_iter()
            .zip([16, 81, 145, 235])
        {
            small[y * 410 + x] = level;
        }
        let pixmap = preview(&small, Settings { full: true, wide }, 8);
        for (i, expected) in [0, pw - 1, pw * 143, pw * 144 - 1]
            .into_iter()
            .zip([0, 76, 150, 255])
        {
            assert_eq!(pixmap.data()[i * 4], expected);
        }
    }
}
