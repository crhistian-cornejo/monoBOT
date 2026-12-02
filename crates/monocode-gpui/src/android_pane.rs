//! The Android column: a device booted with the SDK emulator and touched with
//! `adb shell input`. The picture is the emulator's shared screen
//! (`-share-vid`, `videmulator<port>`). A device started without that flag
//! falls back to `adb screencap`. Work stays off the interface thread. The
//! column is offered only for an Android project.
use crate::{
    right_panel::{pane_empty, pane_header},
    theme::*,
};
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, Image, ImageFormat, ImageSource,
    MouseButton, ObjectFit, RenderImage, Task, div, img, prelude::*, px,
};
use monocode_core::simulator::android_video::{self, SharedVideo};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::Arc,
    time::Duration,
};

const FRAME_GAP: Duration = Duration::from_millis(700);
const LIVE_GAP: Duration = Duration::from_millis(16);

pub(crate) struct AndroidPane {
    focus: FocusHandle,
    shown: bool,
    generation: u64,
    devices: Vec<String>,
    avds: Vec<String>,
    serial: Option<String>,
    frame: Option<ScreenPicture>,
    native_frame: Option<u32>,
    pixels: Option<(u32, u32)>,
    note: Option<String>,
    screen: crate::popover::AnchorSlot,
    _poll: Option<Task<()>>,
}

impl EventEmitter<()> for AndroidPane {}
impl Focusable for AndroidPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AndroidPane {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            shown: false,
            generation: 0,
            devices: Vec::new(),
            avds: Vec::new(),
            serial: None,
            frame: None,
            native_frame: None,
            pixels: None,
            note: None,
            screen: Default::default(),
            _poll: None,
        }
    }

    pub(crate) fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        self.generation = self.generation.wrapping_add(1);
        if shown {
            self.start(cx);
        } else {
            self._poll = None;
        }
        cx.notify();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation;
        self._poll = Some(cx.spawn(async move |this, cx| {
            let mut feed = NativeFeed::empty();
            let mut devices = Vec::new();
            let mut avds = Vec::new();
            let mut listed: Option<std::time::Instant> = None;
            loop {
                let still = this
                    .update(cx, |this, _| this.shown && this.generation == generation)
                    .unwrap_or(false);
                if !still {
                    break;
                }
                let serial = this
                    .update(cx, |this, _| this.serial.clone())
                    .ok()
                    .flatten();
                let refresh = listed.is_none_or(|at| at.elapsed() >= FRAME_GAP);
                let (snapshot, kept, known_devices, known_avds) = cx
                    .background_executor()
                    .spawn(async move {
                        if refresh {
                            devices = list_devices();
                            avds = list_avds();
                        }
                        let snapshot =
                            capture(&mut feed, serial.as_deref(), devices.clone(), avds.clone());
                        (snapshot, feed, devices, avds)
                    })
                    .await;
                feed = kept;
                devices = known_devices;
                avds = known_avds;
                if refresh {
                    listed = Some(std::time::Instant::now());
                }
                let live = snapshot.watching;
                let alive = this
                    .update(cx, |this, cx| {
                        if !this.shown || this.generation != generation {
                            return false;
                        }
                        this.apply(snapshot, cx);
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
                let gap = if live { LIVE_GAP } else { FRAME_GAP };
                cx.background_executor().timer(gap).await;
            }
        }));
    }

    fn apply(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        let changed = self.devices != snapshot.devices
            || self.avds != snapshot.avds
            || self.note != snapshot.note;
        self.devices = snapshot.devices;
        self.avds = snapshot.avds;
        if self
            .serial
            .as_ref()
            .is_none_or(|id| !self.devices.contains(id))
        {
            self.serial = self.devices.first().cloned();
        }
        self.note = snapshot.note;
        if let Some(live) = snapshot.live {
            if self.native_frame == Some(live.video.frame) && self.frame.is_some() {
                if changed {
                    cx.notify();
                }
                return;
            }
            if let Some(old) = self.frame.take() {
                old.evict(cx);
            }
            let (width, height) = (live.video.width, live.video.height);
            if let Some(image) = image::RgbaImage::from_raw(width, height, live.bgra) {
                self.pixels = Some((width, height));
                self.native_frame = Some(live.video.frame);
                self.frame = Some(ScreenPicture::Live(Arc::new(RenderImage::new(vec![
                    image::Frame::new(image),
                ]))));
            }
        } else if let Some(png) = snapshot.png {
            self.native_frame = None;
            if let Some(old) = self.frame.take() {
                old.evict(cx);
            }
            self.pixels = png_size(&png);
            self.frame = Some(ScreenPicture::Png(Arc::new(Image::from_bytes(
                ImageFormat::Png,
                png,
            ))));
        }
        cx.notify();
    }

    fn boot(&mut self, name: String, cx: &mut Context<Self>) {
        self.note = Some(format!("Booting {name}…"));
        cx.background_executor()
            .spawn(async move {
                let _ = tool("emulator")
                    .args([
                        "-avd",
                        &name,
                        "-netdelay",
                        "none",
                        "-netspeed",
                        "full",
                        "-share-vid",
                        "-qt-hide-window",
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
            })
            .detach();
        cx.notify();
    }

    fn tap(&mut self, event: &gpui::ClickEvent, cx: &mut Context<Self>) {
        let Some(bounds) = self.screen.get() else {
            return;
        };
        let Some((width, height)) = self.pixels else {
            return;
        };
        let Some(serial) = self.serial.clone() else {
            return;
        };
        let view_w = bounds.size.width.as_f32();
        let view_h = bounds.size.height.as_f32();
        if view_w <= 1. || view_h <= 1. {
            return;
        }
        let scale = (view_w / width as f32).min(view_h / height as f32);
        let drawn_w = width as f32 * scale;
        let drawn_h = height as f32 * scale;
        let origin_x = bounds.left().as_f32() + (view_w - drawn_w) / 2.;
        let origin_y = bounds.top().as_f32() + (view_h - drawn_h) / 2.;
        let x = event.position().x.as_f32() - origin_x;
        let y = event.position().y.as_f32() - origin_y;
        if x < 0. || y < 0. || x > drawn_w || y > drawn_h {
            return;
        }
        let px = (x / scale).round() as i32;
        let py = (y / scale).round() as i32;
        cx.background_executor()
            .spawn(async move {
                let _ = tool("adb")
                    .args([
                        "-s",
                        &serial,
                        "shell",
                        "input",
                        "tap",
                        &px.to_string(),
                        &py.to_string(),
                    ])
                    .output();
            })
            .detach();
    }
}

#[derive(Clone)]
enum ScreenPicture {
    Png(Arc<Image>),
    Live(Arc<RenderImage>),
}

impl ScreenPicture {
    fn source(&self) -> ImageSource {
        match self {
            Self::Png(image) => ImageSource::Image(image.clone()),
            Self::Live(image) => ImageSource::Render(image.clone()),
        }
    }

    fn evict(self, cx: &mut App) {
        match self {
            Self::Png(image) => ImageSource::Image(image).evict(cx),
            Self::Live(image) => ImageSource::Render(image).evict(cx),
        }
    }
}

struct LivePixels {
    video: SharedVideo,
    bgra: Vec<u8>,
}

struct Snapshot {
    devices: Vec<String>,
    avds: Vec<String>,
    png: Option<Vec<u8>>,
    live: Option<LivePixels>,
    /// The shared screen is mapped, so the next look can be soon.
    watching: bool,
    note: Option<String>,
}

fn capture(
    feed: &mut NativeFeed,
    serial: Option<&str>,
    devices: Vec<String>,
    avds: Vec<String>,
) -> Snapshot {
    let serial = serial
        .filter(|id| devices.iter().any(|device| device == id))
        .map(str::to_owned)
        .or_else(|| devices.first().cloned());
    let live = serial.as_deref().and_then(|id| feed.frame(id));
    let watching = feed.open();
    let png = if live.is_none() && !watching {
        serial.as_deref().and_then(screencap)
    } else {
        None
    };
    let note = if sdk_root().is_none() && which_missing("adb") {
        Some("Install the Android SDK and adb to use the emulator.".into())
    } else if devices.is_empty() {
        Some("No emulator is running.".into())
    } else {
        None
    };
    Snapshot {
        avds,
        devices,
        png,
        live,
        watching,
        note,
    }
}

fn list_devices() -> Vec<String> {
    let Ok(output) = tool("adb").arg("devices").output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            (parts.next() == Some("device")).then(|| serial.to_owned())
        })
        .collect()
}

fn list_avds() -> Vec<String> {
    let Ok(output) = tool("emulator").arg("-list-avds").output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn screencap(serial: &str) -> Option<Vec<u8>> {
    let output = tool("adb")
        .args(["-s", serial, "exec-out", "screencap", "-p"])
        .output()
        .ok()?;
    if output.status.success() && png_size(&output.stdout).is_some() {
        Some(output.stdout)
    } else {
        None
    }
}

fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    Some((
        u32::from_be_bytes(png[16..20].try_into().ok()?),
        u32::from_be_bytes(png[20..24].try_into().ok()?),
    ))
}

fn sdk_root() -> Option<PathBuf> {
    for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(path) = std::env::var_os(key) {
            let path = PathBuf::from(path);
            if path.is_dir() {
                return Some(path);
            }
        }
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let mac = home.join("Library/Android/sdk");
    mac.is_dir().then_some(mac)
}

fn tool(name: &str) -> Command {
    if let Some(root) = sdk_root() {
        let path = match name {
            "adb" => root.join("platform-tools/adb"),
            "emulator" => root.join("emulator/emulator"),
            _ => root.join(name),
        };
        if path.is_file() {
            return Command::new(path);
        }
    }
    Command::new(name)
}

fn which_missing(name: &str) -> bool {
    tool(name).arg("--version").output().is_err()
}

/// The emulator's `videmulator<port>` region, mapped while the column watches it.
struct NativeFeed {
    serial: String,
    #[cfg(unix)]
    fd: libc::c_int,
    #[cfg(unix)]
    ptr: *mut libc::c_void,
    #[cfg(unix)]
    len: usize,
}

// The map is owned by the background task and never shared.
#[cfg(unix)]
unsafe impl Send for NativeFeed {}

impl NativeFeed {
    fn empty() -> Self {
        Self {
            serial: String::new(),
            #[cfg(unix)]
            fd: -1,
            #[cfg(unix)]
            ptr: std::ptr::null_mut(),
            #[cfg(unix)]
            len: 0,
        }
    }

    fn open(&self) -> bool {
        #[cfg(unix)]
        {
            !self.ptr.is_null()
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    fn frame(&mut self, serial: &str) -> Option<LivePixels> {
        #[cfg(unix)]
        {
            self.ensure(serial)?;
            self.copy()
        }
        #[cfg(not(unix))]
        {
            let _ = serial;
            None
        }
    }

    #[cfg(unix)]
    fn ensure(&mut self, serial: &str) -> Option<()> {
        if self.serial == serial && self.open() {
            return Some(());
        }
        self.close();
        let name = android_video::shared_video_name(serial)?;
        let fd = open_shared(&name).or_else(|| open_shared(&format!("/{name}")))?;
        let len = file_len(fd)?;
        if len < 24 {
            unsafe { libc::close(fd) };
            return None;
        }
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            unsafe { libc::close(fd) };
            return None;
        }
        self.serial = serial.to_owned();
        self.fd = fd;
        self.ptr = ptr;
        self.len = len;
        Some(())
    }

    #[cfg(unix)]
    fn copy(&self) -> Option<LivePixels> {
        let bytes = unsafe { std::slice::from_raw_parts(self.ptr.cast::<u8>(), self.len) };
        let (video, rgba) = android_video::shared_video(bytes)?;
        let before = video.frame;
        let bgra = android_video::rgba_to_bgra(rgba);
        let bytes = unsafe { std::slice::from_raw_parts(self.ptr.cast::<u8>(), self.len) };
        let (after, _) = android_video::shared_video(bytes)?;
        (after.frame == before).then_some(LivePixels { video: after, bgra })
    }

    #[cfg(unix)]
    fn close(&mut self) {
        if !self.ptr.is_null() {
            unsafe { libc::munmap(self.ptr, self.len) };
        }
        if self.fd >= 0 {
            unsafe { libc::close(self.fd) };
        }
        self.serial.clear();
        self.fd = -1;
        self.ptr = std::ptr::null_mut();
        self.len = 0;
    }
}

#[cfg(unix)]
impl Drop for NativeFeed {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(unix)]
fn open_shared(name: &str) -> Option<libc::c_int> {
    let name = std::ffi::CString::new(name).ok()?;
    let fd = unsafe { libc::shm_open(name.as_ptr(), libc::O_RDONLY, 0) };
    (fd >= 0).then_some(fd)
}

#[cfg(unix)]
fn file_len(fd: libc::c_int) -> Option<usize> {
    let mut stat = unsafe { std::mem::zeroed::<libc::stat>() };
    if unsafe { libc::fstat(fd, &mut stat) } != 0 || stat.st_size <= 0 {
        return None;
    }
    Some(stat.st_size as usize)
}

impl gpui::Render for AndroidPane {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = pane_header("android-header", "Android")
            .child("Android")
            .child(div().flex_1())
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(content(0.45))
                    .child(self.serial.clone().unwrap_or_else(|| "No device".into())),
            );
        let body = if let Some(frame) = self.frame.clone() {
            div()
                .id("android-screen")
                .debug_selector(|| "android-screen".into())
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(background_base())
                .child(self.screen.probe())
                .child(
                    img(frame.source())
                        .object_fit(ObjectFit::Contain)
                        .size_full(),
                )
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| this.tap(event, cx)))
                .into_any_element()
        } else {
            let mut column = div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .child(pane_empty(
                    "android-empty",
                    "smart-phone",
                    "Looking for an Android emulator…",
                ))
                .when_some(self.note.clone(), |d, note| {
                    d.child(
                        div()
                            .px_3()
                            .text_size(px(12.))
                            .text_color(content(0.55))
                            .child(note),
                    )
                });
            for name in self.avds.clone() {
                let label = name.clone();
                column = column.child(
                    div()
                        .id(gpui::SharedString::from(format!("android-boot-{name}")))
                        .role(gpui::Role::Button)
                        .aria_label(format!("Boot {label}"))
                        .cursor_pointer()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_size(px(12.))
                        .text_color(content(0.85))
                        .hover(|s| s.bg(content(0.08)))
                        .child(format!("Boot {label}"))
                        .on_click(cx.listener(move |this, _, _, cx| this.boot(label.clone(), cx))),
                );
            }
            column.into_any_element()
        };
        div()
            .id("android-pane")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(header)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::png_size;

    #[test]
    fn a_png_header_reports_its_size() {
        let mut png = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
        png.extend_from_slice(&[0; 8]);
        png.extend_from_slice(&400u32.to_be_bytes());
        png.extend_from_slice(&800u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((400, 800)));
        assert_eq!(png_size(b"not a png"), None);
    }
}
