// SPDX-License-Identifier: GPL-3.0-or-later
fn main() {
    let source = "src/bin/alcard-camera/isp.c";
    println!("cargo:rerun-if-changed={source}");
    let mut build = cc::Build::new();
    for library in ["gstreamer-app-1.0", "gstreamer-video-1.0"] {
        let config = pkg_config::Config::new()
            .atleast_version("1.24")
            .probe(library)
            .expect("Camera requires gst-plugins-base-dev");
        build.includes(config.include_paths);
    }
    build.file(source).compile("alcard_camera_isp");
}
