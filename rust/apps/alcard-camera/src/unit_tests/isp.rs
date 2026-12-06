use super::*;

fn next_pair(streams: &mut Streams) -> (Sample, Sample) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(pair) = streams.next().unwrap() {
            return pair;
        }
    }
    panic!("No matching frame pair");
}

#[test]
fn shutter_retains_the_displayed_exposure_across_later_frames_and_close() {
    let mut streams = Streams::open(&format!(
        "videotestsrc num-buffers=7 pattern=blink ! video/x-raw,format=I420,width=3280,height=2464,colorimetry=bt601 ! tee name=t \
        t. ! {SINK} name=photo t. ! videoscale ! video/x-raw,width=410,height=308 ! {SINK} name=preview"
    )).unwrap();
    let (photo, small) = next_pair(&mut streams);
    let pixels = small.copy_i420(410, 308).unwrap();
    let original_luma = pixels[0];
    assert!(original_luma == 16 || original_luma == 235);
    assert!(pixels[..410 * 308].iter().all(|p| *p == original_luma));
    let settings = Settings {
        full: true,
        wide: true,
    };
    let frame = still::isp_frame(settings, photo, &pixels);
    assert_eq!(frame.preview.width(), 256);
    let rgb = if original_luma == 16 { 0 } else { 255 };
    let (pixels, remainder) = frame.preview.data().as_chunks::<4>();
    assert!(remainder.is_empty());
    assert!(pixels.iter().all(|&pixel| pixel == [rgb, rgb, rgb, 255]));
    let (_, later) = next_pair(&mut streams);
    assert_ne!(later.copy_i420(410, 308).unwrap()[0], original_luma);
    drop(streams);
    let retained = frame.still.unwrap();
    assert_eq!(retained.dimensions(), (3264, 1836));
    let mut jpeg_input = Vec::new();
    retained.write_i420(&mut jpeg_input).unwrap();
    assert_eq!(jpeg_input.len(), 3264 * 1836 * 3 / 2);
    assert!(jpeg_input[..3264 * 1836]
        .iter()
        .all(|p| *p == original_luma));
}

#[test]
fn different_timestamps_never_produce_a_shutter_candidate() {
    // The same frame count and frame rate, offset by half a frame period.
    let mut streams = Streams::open(&format!(
        "videotestsrc num-buffers=3 timestamp-offset=10000000 ! video/x-raw,framerate=50/1 ! {SINK} name=photo \
         videotestsrc num-buffers=3 ! video/x-raw,framerate=50/1 ! {SINK} name=preview"
    )).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match streams.next() {
            Ok(None) => continue,
            Ok(Some(_)) => panic!("Paired different exposures"),
            Err(_) => return,
        }
    }
    panic!("Failed to detect end of stream");
}

#[test]
#[ignore = "requires exclusive access to a Cardputer camera"]
fn measure_cardputer_isp_preview() {
    for wide in [false, true] {
        let settings = Settings { full: true, wide };
        let latest = Arc::new(Mutex::new(None));
        let mut worker = Worker::start(settings, Arc::clone(&latest));
        let mut displayed = None;
        let mut start = Instant::now();
        for index in 0..=26 {
            let deadline = Instant::now() + Duration::from_secs(6);
            let frame = loop {
                if let Some(frame) = latest.lock().unwrap().take() {
                    break frame;
                }
                if worker.finished() {
                    worker.join().unwrap();
                    panic!("ISP worker exited");
                }
                assert!(Instant::now() < deadline, "Timed out waiting for preview");
                thread::sleep(Duration::from_millis(5));
            };
            std::hint::black_box(&displayed);
            displayed = Some(frame);
            if index == 2 {
                start = Instant::now();
            }
        }
        let elapsed = start.elapsed();
        // Exercise the full-size DMA mapping and JPEG input crop without storing a photo.
        displayed
            .unwrap()
            .still
            .unwrap()
            .write_i420(io::sink())
            .unwrap();
        println!(
            "8 MP {}: {:.2} prepared previews/s",
            if wide { "16:9" } else { "4:3" },
            24.0 / elapsed.as_secs_f64()
        );
    }
}
