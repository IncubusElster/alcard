//! Click-through Shell surfaces on the Shell's SCTK connection.
use crate::{render, shm::Buffers, wayland::Runtime};
use smithay_client_toolkit::{
    compositor::{CompositorState, Region},
    shell::{
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerSurface},
        WaylandSurface,
    },
    shm::Shm,
};
use std::{error::Error, io};
use tiny_skia::Pixmap;
use wayland_client::{protocol::wl_output::WlOutput, QueueHandle};

pub const HEIGHT: u32 = 40;
const KEYBOARD: KeyboardInteractivity = KeyboardInteractivity::None;
const EXCLUSIVE_ZONE: i32 = -1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub title: String,
    pub background: u32,
    pub foreground: u32,
    pub accent: u32,
}

pub struct PanelSurface {
    pub layer: LayerSurface,
    pub configured: bool,
    pub mapped: bool,
    pub dirty: bool,
    pub frame_pending: bool,
    pub size: (u32, u32),
    pub scale: i32,
    banner: Option<Banner>,
    pub buffers: Buffers,
    pub image: Pixmap,
}
impl PanelSurface {
    pub fn new(
        shell: &LayerShell,
        compositor: &CompositorState,
        shm: &Shm,
        qh: &QueueHandle<Runtime>,
        output: Option<&WlOutput>,
        banner: Option<Banner>,
    ) -> Result<Self, Box<dyn Error>> {
        let surface = compositor.create_surface(qh);
        let region = Region::new(compositor)?;
        surface.set_input_region(Some(region.wl_region()));
        let (level, namespace, height) = if banner.is_some() {
            (Layer::Overlay, "alcard-notifications", HEIGHT)
        } else {
            (Layer::Top, "alcard-status", render::STATUS_HEIGHT)
        };
        let layer = shell.create_layer_surface(qh, surface, level, Some(namespace), output);
        if banner.is_some() {
            layer.set_size(render::WIDTH as u32, height);
            layer.set_anchor(Anchor::TOP);
            layer.set_margin(8, 0, 0, 0);
            layer.set_exclusive_zone(EXCLUSIVE_ZONE);
        } else {
            layer.set_size(0, height);
            layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(height as i32);
        }
        layer.set_keyboard_interactivity(KEYBOARD);
        let buffers = Buffers::new(shm)?;
        let image = Pixmap::new(render::WIDTH as u32, height)
            .ok_or_else(|| io::Error::other("notification image allocation failed"))?;
        layer.commit(); // SCTK acknowledges configure before the first attach.
        Ok(Self {
            layer,
            configured: false,
            mapped: false,
            dirty: true,
            frame_pending: false,
            size: (render::WIDTH as u32, height),
            scale: 1,
            banner,
            buffers,
            image,
        })
    }
    pub fn update(&mut self, banner: Banner) {
        if self.banner.as_ref() != Some(&banner) {
            self.banner = Some(banner);
            self.dirty = true;
        }
    }
    pub fn paint(&mut self, state: &crate::model::Shell, clock: &str) {
        let Some(banner) = &self.banner else {
            render::paint_status(&mut self.image, state, clock);
            return;
        };
        render::paint_notification(
            &mut self.image,
            &banner.title,
            banner.background,
            banner.foreground,
            banner.accent,
            &state.theme.id,
        );
    }
}

#[cfg(test)]
#[path = "unit_tests/layer.rs"]
mod tests;
