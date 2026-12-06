// SPDX-License-Identifier: GPL-3.0-or-later
fn main() {
    let source = "src/isp.c";
    println!("cargo:rerun-if-changed={source}");
    let mut build = cc::Build::new();
    let libraries = ["gstreamer-app-1.0", "gstreamer-video-1.0"];
    for library in libraries {
        let config = pkg_config::Config::new()
            .cargo_metadata(false)
            .atleast_version("1.24")
            .probe(library)
            .expect("Camera requires gst-plugins-base-dev");
        build.includes(config.include_paths);
    }
    build.file(source).compile("alcard_camera_isp");
    // Link the ISP archive before its shared-library providers under --as-needed.
    for library in libraries {
        pkg_config::probe_library(library).expect("Camera requires gst-plugins-base-dev");
    }
}
