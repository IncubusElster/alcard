use super::*;
use std::io::Cursor;

#[test]
fn preview_includes_all_four_sensor_corners_and_keeps_the_same_original() {
    let mut data = b"YUV4MPEG2 C420mpeg2 W3280 H2464 Ip F5:1 A1:1\nFRAME\n".to_vec();
    let start = data.len();
    data.resize(start + WIDTH * HEIGHT * 3 / 2, 128);
    let corners = [0, WIDTH - 1, WIDTH * (HEIGHT - 1), WIDTH * HEIGHT - 1];
    for (offset, level) in corners.into_iter().zip([16, 81, 145, 235]) {
        data[start + offset] = level;
    }
    let mut input = Cursor::new(data);
    header(&mut input).unwrap();
    let frame = read(&mut input).unwrap();
    for (i, val) in [0, 191, 143 * 192, 144 * 192 - 1]
        .into_iter()
        .zip([0, 76, 150, 255])
    {
        assert_eq!(frame.preview.data()[4 * i], val);
    }
    assert_eq!(frame.still.unwrap()[WIDTH * HEIGHT - 1], 235);
    assert!(read(&mut input).is_err());
}
