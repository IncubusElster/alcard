//! Handheld camera. Media frames and user input meet only on the UI thread.
mod isp;
mod media;
mod preferences;
mod still;
mod thumbnails;
mod ui;
use alcard_input::{interpret, Intent, Key};
use alcard_ui::{
    preferences::{ConfigSource, Overrides},
    shm::Buffers,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{calloop::EventLoop, calloop_wayland_source::WaylandSource},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        xdg::{
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
            XdgShell,
        },
        WaylandSurface,
    },
    shm::{Shm, ShmHandler},
};
use std::{error::Error, time::Duration};
use tiny_skia::Pixmap;
use ui::{Camera, Direction};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{
        wl_keyboard::WlKeyboard,
        wl_output::{self, WlOutput},
        wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
    Connection, Proxy, QueueHandle,
};

struct Runtime {
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    shm: Shm,
    window: Window,
    buffers: Buffers,
    keyboard: Option<(WlSeat, WlKeyboard)>,
    focused: bool,
    modifiers: Modifiers,
    size: (u32, u32),
    scale: i32,
    configured: bool,
    pending: bool,
    camera: Camera,
}
fn main() -> Result<(), Box<dyn Error>> {
    // libcamera reads the VC4 buffer policy when opening the camera. Set it
    // before Wayland or GStreamer can start any threads.
    if std::env::var_os("LIBCAMERA_RPI_CONFIG_FILE").is_none() {
        std::env::set_var(
            "LIBCAMERA_RPI_CONFIG_FILE",
            "/usr/share/alcard/camera/still.yaml",
        );
    }
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<Runtime>(&conn)?;
    let qh = queue.handle();
    let mut events = EventLoop::try_new()?;
    WaylandSource::new(conn.clone(), queue).insert(events.handle())?;
    let compositor = CompositorState::bind(&globals, &qh)?;
    let shell = XdgShell::bind(&globals, &qh)?;
    let window = shell.create_window(
        compositor.create_surface(&qh),
        WindowDecorations::RequestServer,
        &qh,
    );
    window.set_app_id("alcard-camera");
    let source = ConfigSource::from_environment(Overrides::default());
    let config = source.path().map(|path| path.with_file_name("camera.toml"));
    let (prefs, warning) = source.startup();
    if let Some(error) = warning {
        eprintln!("Camera preferences: {error}");
    }
    let locale = prefs.locale.resolve();
    window.set_title(locale.text("Camera", "Камера", "Cámara"));
    window.set_fullscreen(None);
    window.commit();
    let shm = Shm::bind(&globals, &qh)?;
    let buffers = Buffers::new(&shm)?;
    let mut camera = Camera::new(locale, prefs.theme, config);
    camera.live();
    let mut state = Runtime {
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &qh),
        outputs: OutputState::new(&globals, &qh),
        shm,
        window,
        buffers,
        keyboard: None,
        focused: false,
        modifiers: Modifiers::default(),
        size: (320, 170),
        scale: 1,
        configured: false,
        pending: false,
        camera,
    };
    let mut image = Pixmap::new(320, 170).unwrap();
    while !state.camera.exit {
        events.dispatch(Duration::from_millis(33), &mut state)?;
        state.camera.tick();
        if state.configured && !state.pending && state.camera.dirty {
            state.camera.paint(&mut image);
            let surface = state.window.wl_surface();
            if state
                .buffers
                .attach(&image, surface, state.size, state.scale)?
            {
                if surface.version() >= 3 {
                    surface.set_buffer_scale(state.scale);
                }
                surface.damage(0, 0, i32::MAX, i32::MAX);
                surface.frame(&qh, FrameCallbackData(surface.clone()));
                surface.commit();
                state.camera.presented();
                state.pending = true;
                state.camera.dirty = false;
            }
        }
    }
    Ok(())
}
impl CompositorHandler for Runtime {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        scale: i32,
    ) {
        self.scale = scale.max(1);
        self.camera.dirty = true;
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {
        self.pending = false;
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
}
impl WindowHandler for Runtime {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.camera.close();
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        c: WindowConfigure,
        _: u32,
    ) {
        self.size = (
            c.new_size.0.map_or(320, |n| n.get()),
            c.new_size.1.map_or(170, |n| n.get()),
        );
        self.configured = true;
        self.camera.dirty = true;
    }
}
impl OutputHandler for Runtime {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}
impl SeatHandler for Runtime {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(&mut self, _: &Connection, q: &QueueHandle<Self>, s: WlSeat, c: Capability) {
        if c == Capability::Keyboard && self.keyboard.is_none() {
            if let Ok(k) = self.seats.get_keyboard(q, &s, None) {
                self.keyboard = Some((s, k));
            }
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        s: WlSeat,
        c: Capability,
    ) {
        if c == Capability::Keyboard && self.keyboard.as_ref().is_some_and(|(seat, _)| seat == &s) {
            let (_, k) = self.keyboard.take().unwrap();
            if k.version() >= 3 {
                k.release();
            }
            self.focused = false;
        }
    }
    fn remove_seat(&mut self, c: &Connection, q: &QueueHandle<Self>, s: WlSeat) {
        self.remove_capability(c, q, s, Capability::Keyboard);
    }
}
impl KeyboardHandler for Runtime {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        s: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.focused = s == self.window.wl_surface();
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
    ) {
        self.focused = false;
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        e: KeyEvent,
    ) {
        let mods = self.modifiers;
        if !self.focused || mods.ctrl || mods.alt || mods.logo || mods.shift {
            return;
        }
        let direction = match (e.raw_code, e.keysym) {
            (33, _) | (_, Keysym::Up) => Some(Direction::Up),
            (45, _) | (_, Keysym::Down) => Some(Direction::Down),
            (44, _) | (_, Keysym::Left) => Some(Direction::Left),
            (46, _) | (_, Keysym::Right) => Some(Direction::Right),
            _ => None,
        };
        if let Some(direction) = direction {
            self.camera.navigate(direction);
            return;
        }
        let key = match e.keysym {
            Keysym::Return | Keysym::KP_Enter => Key::Enter,
            Keysym::Escape | Keysym::BackSpace => Key::Escape,
            Keysym::space => Key::Space,
            Keysym::Tab => Key::Digit(6),
            Keysym::F3 => Key::Digit(7),
            _ => match e.raw_code {
                5..=9 => Key::Digit((e.raw_code - 1) as u8),
                _ => match e.utf8.as_deref() {
                    Some("4") => Key::Digit(4),
                    Some("5") => Key::Digit(5),
                    Some("6") => Key::Digit(6),
                    Some("7") => Key::Digit(7),
                    Some("8") => Key::Digit(8),
                    _ => return,
                },
            },
        };
        if let Intent::Soft(i) = interpret(key, false) {
            self.camera.key(i);
        }
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers = modifiers;
    }
}
impl ShmHandler for Runtime {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}
impl ProvidesRegistryState for Runtime {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}
delegate_dispatch2!(Runtime);
delegate_registry!(Runtime);
