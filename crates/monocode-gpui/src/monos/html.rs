//! Generated HTML lives in an opaque sandbox with no app bridge or network.
#[cfg(target_os = "windows")]
use super::html_windows::{self, Frame, Hosted};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use gpui::canvas;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use gpui::div;
use gpui::{Context, Window, prelude::*};
#[cfg(target_os = "macos")]
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject,
};
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSView, NSWindowOrderingMode};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSObject, NSObjectProtocol};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL, NSURLRequest};
#[cfg(target_os = "macos")]
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationType,
    WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::{cell::RefCell, rc::Rc, sync::Arc};
#[cfg(target_os = "macos")]
define_class!(
    #[unsafe(super(NSView))]
    #[name = "MonocodeArtifactClip"]
    #[thread_kind = MainThreadOnly]
    #[ivars = std::cell::Cell<bool>]
    struct ArtifactClip;
    unsafe impl NSObjectProtocol for ArtifactClip {}
    impl ArtifactClip {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            if !self.ivars().get() {
                None
            } else {
                unsafe { msg_send![super(self), hitTest: point] }
            }
        }
    }
);
#[cfg(target_os = "macos")]
struct GuardState {
    app: gpui::AsyncApp,
    /// The link viewer: the web may load, a new window opens in place, and
    /// other schemes go to the system.
    browse: bool,
}
#[cfg(target_os = "macos")]
define_class!(
    #[unsafe(super(NSObject))]
    #[name = "MonocodeArtifactNavigation"]
    #[thread_kind=MainThreadOnly]
    #[ivars=GuardState]
    struct NavigationGuard;
    unsafe impl NSObjectProtocol for NavigationGuard {}
    unsafe impl WKNavigationDelegate for NavigationGuard {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        unsafe fn decide(
            &self,
            web: &WKWebView,
            action: &WKNavigationAction,
            reply: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let url = unsafe { action.request().URL() }
                .and_then(|url| url.absoluteString())
                .map(|url| url.to_string());
            let clicked = unsafe { action.navigationType() } == WKNavigationType::LinkActivated;
            let state = self.ivars();
            let policy = if state.browse {
                // WKFrameInfo is not among the bindings' features: ask directly.
                let new_window: bool = unsafe {
                    let frame: Option<Retained<objc2::runtime::AnyObject>> =
                        msg_send![action, targetFrame];
                    frame.is_none()
                };
                match browse_policy(url.as_deref(), clicked, new_window) {
                    BrowsePolicy::Allow => true,
                    BrowsePolicy::InPlace => {
                        let _ = unsafe { web.loadRequest(&action.request()) };
                        false
                    }
                    BrowsePolicy::System(url) => {
                        state.app.clone().update(|cx| cx.open_url(&url));
                        false
                    }
                    BrowsePolicy::Refuse => false,
                }
            } else {
                if clicked
                    && let Some(url) = url.as_ref()
                    && (url.starts_with("https://") || url.starts_with("http://"))
                {
                    let url = url.clone();
                    state.app.clone().update(|cx| cx.open_url(&url));
                }
                url.as_ref()
                    .is_none_or(|s| s.starts_with("about:blank") || s.starts_with("about:srcdoc"))
            };
            reply.call((if policy {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }
    }
);
/// What the link viewer does with a navigation.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, PartialEq)]
enum BrowsePolicy {
    Allow,
    /// A link that asked for a new window loads in this one.
    InPlace,
    /// A scheme only the system handles (`mailto:`, an app's own) on a click.
    System(String),
    Refuse,
}
#[cfg(any(target_os = "macos", test))]
fn browse_policy(url: Option<&str>, clicked: bool, new_window: bool) -> BrowsePolicy {
    let Some(url) = url else {
        return BrowsePolicy::Allow;
    };
    let lower = url.to_ascii_lowercase();
    let web = lower.starts_with("https://") || lower.starts_with("http://");
    if web && new_window {
        BrowsePolicy::InPlace
    } else if web
        || ["about:", "blob:", "data:"]
            .iter()
            .any(|s| lower.starts_with(s))
    {
        BrowsePolicy::Allow
    } else if clicked
        && let monocode_core::user_links::LinkTarget::External(url) =
            monocode_core::user_links::classify_link(url)
    {
        BrowsePolicy::System(url)
    } else {
        BrowsePolicy::Refuse
    }
}
#[cfg(target_os = "macos")]
struct Hosted {
    clip: Retained<ArtifactClip>,
    web: Retained<WKWebView>,
    _guard: Retained<NavigationGuard>,
    markup: Arc<str>,
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
struct Markup {
    ink: gpui::Hsla,
    accent: gpui::Hsla,
    html: Arc<str>,
}
/// What the link viewer's web view loads.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Browse {
    Page(String),
    /// A page that holds one video's player, loaded under `origin`.
    Player {
        html: String,
        origin: String,
    },
}
pub(crate) struct Html {
    body: String,
    /// An email's sanitized HTML, shown as its own page under a policy that runs no
    /// script and loads nothing but inline pictures (`mail::mail_document`).
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "windows")),
        expect(dead_code, reason = "Only the native web views read it.")
    )]
    mail: bool,
    /// A page or player from the web instead of generated markup.
    browse: Option<Browse>,
    interactive: bool,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    markup: Option<Markup>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    view: Rc<RefCell<Option<Hosted>>>,
    /// The pictures the page asks for under `i.monocode.invalid`, answered from memory.
    /// `NavigateToString` refuses a document over ~2 MB, so on Windows a picture never
    /// travels inside the markup (`html_windows::host_images`).
    #[cfg(target_os = "windows")]
    images: html_windows::HostedImages,
}
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
#[cfg(target_os = "windows")]
pub(crate) fn focus_content(window: &Window) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = windows::Win32::Foundation::HWND(handle.hwnd.get() as _);
    let _ = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(hwnd)) };
}
fn sandbox(body: &str) -> String {
    let color = |value: gpui::Hsla| {
        let value: gpui::Rgba = value.into();
        format!(
            "#{:02x}{:02x}{:02x}",
            (value.r * 255.) as u8,
            (value.g * 255.) as u8,
            (value.b * 255.) as u8
        )
    };
    let ink: gpui::Rgba = crate::theme::content(1.).into();
    let foreground = color(crate::theme::content(1.));
    let accent = color(crate::theme::accent_color());
    let light = ink.r * 0.2126 + ink.g * 0.7152 + ink.b * 0.0722 < 0.5;
    let background = if light { "#fafafa" } else { "#141414" };
    let muted = if light { "#737373" } else { "#969696" };
    let surface = if light { "#eeeeee" } else { "#222222" };
    let border = if light { "#d4d4d4" } else { "#383838" };
    let source = format!(
        "<!doctype html><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'unsafe-inline' https:; style-src 'unsafe-inline' https:; img-src data: blob: https:; font-src data: https:; media-src data: blob: https:; worker-src blob:; connect-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'\"><meta name=viewport content=\"width=device-width,initial-scale=1\"><style>:root{{--background:{background};--foreground:{foreground};--muted:{muted};--surface:{surface};--border:{border};--accent:{accent};--link:{accent};--positive:#10b981;--negative:#f43f5e;--chart-1:{accent};--chart-2:#10b981;--chart-3:#f59e0b;--chart-4:#f43f5e;--chart-5:#a78bfa;--chart-6:#22d3ee;--font-sans:system-ui;--font-mono:ui-monospace,monospace;--radius:0;color-scheme:{scheme}}}body{{font:14px var(--font-sans);margin:20px;color:var(--foreground);background:var(--background)}}a{{color:var(--link)}}</style>{body}",
        scheme = if light { "light" } else { "dark" }
    );
    format!(
        "<!doctype html><style>html,body,iframe{{margin:0;border:0;width:100%;height:100%;overflow:hidden;background:{background}}}</style><iframe sandbox=\"allow-scripts\" referrerpolicy=\"no-referrer\" srcdoc=\"{}\"></iframe>",
        escape(&source)
    )
}
/// An email's page in the app's colors, resolved for a page that cannot read its tokens.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn mail_page(body: &str) -> String {
    let color = |value: gpui::Hsla| {
        let value: gpui::Rgba = value.opacity(1.).into();
        format!(
            "#{:02x}{:02x}{:02x}",
            (value.r * 255.) as u8,
            (value.g * 255.) as u8,
            (value.b * 255.) as u8
        )
    };
    monocode_core::inbox::mail::mail_document(
        body,
        &monocode_core::inbox::mail::Colors {
            text: color(crate::theme::content(1.)),
            background: color(crate::theme::background_base()),
            link: color(crate::theme::accent_color()),
        },
        &Default::default(),
    )
}
impl Html {
    pub(super) fn new(body: String) -> Self {
        Self::with(body, false)
    }
    /// An email's sanitized HTML (with any pictures the user allowed already in place).
    pub(crate) fn mail(body: String) -> Self {
        Self::with(body, true)
    }
    fn with(body: String, mail: bool) -> Self {
        Self {
            body,
            mail,
            browse: None,
            interactive: true,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            markup: None,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            view: Rc::new(RefCell::new(None)),
            #[cfg(target_os = "windows")]
            images: Default::default(),
        }
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn markup(&mut self) -> Arc<str> {
        let ink = crate::theme::content(1.);
        let accent = crate::theme::accent_color();
        if self
            .markup
            .as_ref()
            .is_none_or(|m| m.ink != ink || m.accent != accent)
        {
            let document = if self.mail {
                mail_page(&self.body)
            } else {
                sandbox(&self.body)
            };
            #[cfg(target_os = "windows")]
            let document = {
                let (document, images) = html_windows::host_images(&document);
                *self.images.borrow_mut() = images;
                document
            };
            self.markup = Some(Markup {
                ink,
                accent,
                html: document.into(),
            });
        }
        self.markup.as_ref().unwrap().html.clone()
    }
    /// A web page or a video player for the link viewer.
    pub(crate) fn browse(browse: Browse) -> Self {
        let mut html = Self::with(String::new(), false);
        html.browse = Some(browse);
        html
    }
    pub(crate) fn browsing(&self) -> Option<&Browse> {
        self.browse.as_ref()
    }
    /// The address the viewer is on now, after the user followed links.
    pub(crate) fn current_url(&self) -> Option<String> {
        #[cfg(target_os = "macos")]
        if let Some(view) = self.view.borrow().as_ref()
            && let Some(url) = unsafe { view.web.URL() }.and_then(|url| url.absoluteString())
        {
            return Some(url.to_string());
        }
        match self.browse.as_ref()? {
            Browse::Page(url) => Some(url.clone()),
            Browse::Player { .. } => None,
        }
    }
    pub(crate) fn go_back(&self) {
        #[cfg(target_os = "macos")]
        if let Some(view) = self.view.borrow().as_ref() {
            let _ = unsafe { view.web.goBack() };
        }
    }
    pub(crate) fn go_forward(&self) {
        #[cfg(target_os = "macos")]
        if let Some(view) = self.view.borrow().as_ref() {
            let _ = unsafe { view.web.goForward() };
        }
    }
    pub(crate) fn reload(&self) {
        #[cfg(target_os = "macos")]
        if let Some(view) = self.view.borrow().as_ref() {
            let _ = unsafe { view.web.reload() };
        }
    }
    /// Loads another page or player. A view that is not on screen yet picks
    /// this up the next time it is created.
    pub(crate) fn navigate(&mut self, browse: Browse, cx: &mut Context<Self>) {
        self.browse = Some(browse);
        #[cfg(target_os = "macos")]
        self.load_browse();
        cx.notify();
    }
    #[cfg(target_os = "macos")]
    fn load_browse(&self) {
        let Some(browse) = self.browse.clone() else {
            return;
        };
        let held = self.view.borrow();
        let Some(view) = held.as_ref() else {
            return;
        };
        unsafe {
            match browse {
                Browse::Page(url) => {
                    if let Some(url) = NSURL::URLWithString(&NSString::from_str(&url)) {
                        let _ = view.web.loadRequest(&NSURLRequest::requestWithURL(&url));
                    }
                }
                Browse::Player { html, origin } => {
                    let base = NSURL::URLWithString(&NSString::from_str(&origin));
                    let _ = view
                        .web
                        .loadHTMLString_baseURL(&NSString::from_str(&html), base.as_deref());
                }
            }
        }
    }
    /// Shows another body, such as the same email once its pictures landed.
    pub(crate) fn set_body(&mut self, body: String, cx: &mut Context<Self>) {
        if self.body != body {
            self.body = body;
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            {
                self.markup = None;
            }
            cx.notify();
        }
    }
    pub(super) fn set_interactive(&mut self, interactive: bool) {
        if self.interactive != interactive {
            self.interactive = interactive;
        }
    }
    pub(crate) fn hide(&self) {
        #[cfg(target_os = "macos")]
        if let Some(view) = self.view.borrow().as_ref() {
            view.clip.setHidden(true);
        }
        #[cfg(target_os = "windows")]
        if let Some(view) = self.view.borrow().as_ref() {
            view.hide();
        }
    }
}
impl gpui::Render for Html {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "macos")]
        {
            let view = self.view.clone();
            let browse = self.browse.clone();
            // A browsed page never reloads from markup: the key stays put.
            let html = if browse.is_some() {
                self.markup
                    .get_or_insert_with(|| Markup {
                        ink: crate::theme::content(1.),
                        accent: crate::theme::accent_color(),
                        html: Arc::from(""),
                    })
                    .html
                    .clone()
            } else {
                self.markup()
            };
            let app = cx.to_async();
            let interactive = self.interactive;
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Ok(handle) = HasWindowHandle::window_handle(window) else {
                        return;
                    };
                    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
                        return;
                    };
                    // GPUI keeps its AppKit content view alive throughout paint.
                    let parent = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
                    // AppKit frames are in window points; GPUI's are divided
                    // by the interface zoom.
                    let zoom = window.content_zoom();
                    let clipped = bounds
                        .intersect(&window.content_mask().bounds)
                        .map(|v| v * zoom);
                    let bounds = bounds.map(|v| v * zoom);
                    let mut view = view.borrow_mut();
                    if clipped.size.width <= gpui::px(0.) || clipped.size.height <= gpui::px(0.) {
                        if let Some(view) = view.as_ref() {
                            view.clip.setHidden(true);
                        }
                        return;
                    }
                    let x = f64::from(clipped.origin.x);
                    let y = f64::from(clipped.origin.y);
                    let clip_width = f64::from(clipped.size.width);
                    let clip_height = f64::from(clipped.size.height);
                    let width = f64::from(bounds.size.width);
                    let height = f64::from(bounds.size.height);
                    let y = if parent.isFlipped() {
                        y
                    } else {
                        parent.bounds().size.height - y - clip_height
                    };
                    let rect =
                        NSRect::new(NSPoint::new(x, y), NSSize::new(clip_width, clip_height));
                    // Keep the document at its full layout size while its
                    // native host follows GPUI's moving content mask.
                    let web_rect = NSRect::new(
                        NSPoint::new(
                            f64::from(bounds.left() - clipped.left()),
                            f64::from(bounds.top() - clipped.top()),
                        ),
                        NSSize::new(width, height),
                    );
                    if view.is_none() {
                        let Some(mtm) = MainThreadMarker::new() else {
                            return;
                        };
                        // No message handlers, file base URL,
                        // app credentials or persistent website data are installed.
                        let hosted = unsafe {
                            let clip = ArtifactClip::alloc(mtm)
                                .set_ivars(std::cell::Cell::new(interactive));
                            let clip: Retained<ArtifactClip> =
                                msg_send![super(clip), initWithFrame: rect];
                            clip.setWantsLayer(true);
                            clip.setClipsToBounds(true);
                            let config = WKWebViewConfiguration::new(mtm);
                            config
                                .preferences()
                                .setJavaScriptCanOpenWindowsAutomatically(false);
                            config.setWebsiteDataStore(
                                &WKWebsiteDataStore::nonPersistentDataStore(mtm),
                            );
                            let web = WKWebView::initWithFrame_configuration(
                                WKWebView::alloc(mtm),
                                web_rect,
                                &config,
                            );
                            let guard = NavigationGuard::alloc(mtm).set_ivars(GuardState {
                                app: app.clone(),
                                browse: browse.is_some(),
                            });
                            let guard: Retained<NavigationGuard> = msg_send![super(guard), init];
                            web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*guard)));
                            match &browse {
                                Some(Browse::Page(url)) => {
                                    web.setAllowsBackForwardNavigationGestures(true);
                                    if let Some(url) =
                                        NSURL::URLWithString(&NSString::from_str(url))
                                    {
                                        let _ =
                                            web.loadRequest(&NSURLRequest::requestWithURL(&url));
                                    }
                                }
                                Some(Browse::Player { html, origin }) => {
                                    let base = NSURL::URLWithString(&NSString::from_str(origin));
                                    let _ = web.loadHTMLString_baseURL(
                                        &NSString::from_str(html),
                                        base.as_deref(),
                                    );
                                }
                                None => {
                                    web.loadHTMLString_baseURL(&NSString::from_str(&html), None);
                                }
                            }
                            clip.addSubview(&web);
                            Hosted {
                                clip,
                                web,
                                _guard: guard,
                                markup: html.clone(),
                            }
                        };
                        *view = Some(hosted);
                    }
                    if let Some(view) = view.as_mut() {
                        if !Arc::ptr_eq(&view.markup, &html) {
                            unsafe {
                                view.web
                                    .loadHTMLString_baseURL(&NSString::from_str(&html), None);
                            }
                            view.markup = html.clone();
                        }
                        parent.addSubview_positioned_relativeTo(
                            &view.clip,
                            NSWindowOrderingMode::Above,
                            None,
                        );
                        view.clip.ivars().set(interactive);
                        view.clip.setFrame(rect);
                        view.web.setFrame(web_rect);
                        unsafe { view.web.setPageZoom(f64::from(zoom)) };
                        view.clip.setHidden(false);
                    }
                },
            )
            .size_full()
            .into_any_element()
        }
        #[cfg(target_os = "windows")]
        {
            let _ = cx;
            let view = self.view.clone();
            let images = self.images.clone();
            let html = self.markup();
            let interactive = self.interactive;
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Ok(handle) = HasWindowHandle::window_handle(window) else {
                        return;
                    };
                    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                        return;
                    };
                    let parent = windows::Win32::Foundation::HWND(handle.hwnd.get() as _);
                    // Win32 child windows are in physical pixels; GPUI's are
                    // logical and divided by the interface zoom.
                    let zoom = window.content_zoom();
                    let scale = zoom * window.scale_factor();
                    let clipped = bounds.intersect(&window.content_mask().bounds);
                    let mut view = view.borrow_mut();
                    if clipped.size.width <= gpui::px(0.) || clipped.size.height <= gpui::px(0.) {
                        if let Some(view) = view.as_ref() {
                            view.hide();
                        }
                        return;
                    }
                    let pixel = |value: gpui::Pixels| (f32::from(value) * scale).round() as i32;
                    let rect = |left, top, right, bottom| windows::Win32::Foundation::RECT {
                        left: pixel(left),
                        top: pixel(top),
                        right: pixel(right),
                        bottom: pixel(bottom),
                    };
                    // The page keeps its full layout size inside the clip,
                    // which follows GPUI's moving content mask.
                    let frame = Frame {
                        clip: rect(
                            clipped.left(),
                            clipped.top(),
                            clipped.right(),
                            clipped.bottom(),
                        ),
                        page: rect(
                            bounds.left() - clipped.left(),
                            bounds.top() - clipped.top(),
                            bounds.right() - clipped.left(),
                            bounds.bottom() - clipped.top(),
                        ),
                        zoom: f64::from(zoom),
                    };
                    if view.is_none() {
                        *view = Hosted::new(parent, images.clone());
                    }
                    if let Some(view) = view.as_ref() {
                        view.show(&html, frame, interactive);
                    }
                },
            )
            .size_full()
            .into_any_element()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = cx;
            div().p_4().child(self.body.clone()).into_any_element()
        }
    }
}
/// Whether this platform's web view can browse: elsewhere a page goes to the
/// system browser.
pub(crate) const fn can_browse() -> bool {
    cfg!(target_os = "macos")
}

/// A link from a chat, opened in monoBOT's own window: a page with back,
/// forward and reload, or one video's player. "Open in Browser" hands the
/// address in view to the system.
pub(crate) struct LinkViewer {
    title: gpui::SharedString,
    /// The address as clicked, for "Open in Browser" when the page has none.
    url: String,
    page: gpui::Entity<Html>,
}

/// The one viewer window, reused for every link.
#[derive(Default)]
struct ViewerWindow(Option<gpui::WindowHandle<LinkViewer>>);
impl gpui::Global for ViewerWindow {}

impl LinkViewer {
    fn new(browse: Browse, title: String, url: String, cx: &mut Context<Self>) -> Self {
        Self {
            title: title.into(),
            url,
            page: cx.new(|_| Html::browse(browse)),
        }
    }
    fn show(&mut self, browse: Browse, title: String, url: String, cx: &mut Context<Self>) {
        self.page.read(cx).hide();
        self.page = cx.new(|_| Html::browse(browse));
        self.title = title.into();
        self.url = url;
        cx.notify();
    }
    #[cfg(test)]
    pub(crate) fn page(&self) -> &gpui::Entity<Html> {
        &self.page
    }
}

/// Opens `browse` in the viewer window, made the first time and brought
/// forward after. `url` is what "Open in Browser" opens for a player.
pub(crate) fn open_viewer(browse: Browse, title: String, url: String, cx: &mut gpui::App) {
    let existing = cx.default_global::<ViewerWindow>().0;
    if let Some(handle) = existing
        && handle
            .update(cx, |viewer, window, cx| {
                viewer.show(browse.clone(), title.clone(), url.clone(), cx);
                window.set_window_title(&title);
                window.activate_window();
            })
            .is_ok()
    {
        return;
    }
    let bounds = gpui::WindowBounds::Windowed(gpui::Bounds::centered(
        None,
        gpui::size(gpui::px(1100.), gpui::px(760.)),
        cx,
    ));
    let options = gpui::WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(title.clone().into()),
            ..Default::default()
        }),
        focus: true,
        ..Default::default()
    };
    if let Ok(handle) = cx.open_window(options, |_, cx| {
        cx.new(|cx| LinkViewer::new(browse, title, url, cx))
    }) {
        cx.set_global(ViewerWindow(Some(handle)));
        let _ = handle.update(cx, |_, window, _| window.activate_window());
    }
}

impl gpui::Render for LinkViewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::theme::{background_base, content, icon_button, pane_fill};
        use gpui::{FontWeight, Role, div, px};
        let page = self.page.read(cx);
        let player = matches!(page.browsing(), Some(Browse::Player { .. }));
        let toolbar = div()
            .id("link-viewer-toolbar")
            .role(Role::Toolbar)
            .aria_label("Link viewer")
            .h(px(36.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .bg(pane_fill())
            .border_b_1()
            .border_color(content(0.06))
            .when(!player, |d| {
                d.child(
                    icon_button("link-viewer-back", "Back", "chevron-left")
                        .on_click(cx.listener(|this, _, _, cx| this.page.read(cx).go_back())),
                )
                .child(
                    icon_button("link-viewer-forward", "Forward", "chevron-right")
                        .on_click(cx.listener(|this, _, _, cx| this.page.read(cx).go_forward())),
                )
            })
            .child(
                icon_button("link-viewer-reload", "Reload", "refresh-cw")
                    .on_click(cx.listener(|this, _, _, cx| this.page.read(cx).reload())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .truncate()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(content(0.7))
                    .child(self.title.clone()),
            )
            .child(
                icon_button("link-viewer-browser", "Open in Browser", "external-link").on_click(
                    cx.listener(move |this, _, _, cx| {
                        let url = this
                            .page
                            .read(cx)
                            .current_url()
                            .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
                            .filter(|_| !player)
                            .unwrap_or_else(|| this.url.clone());
                        cx.open_url(&url);
                    }),
                ),
            );
        div()
            .id("link-viewer")
            .role(Role::Group)
            .aria_label(self.title.clone())
            .size_full()
            .flex()
            .flex_col()
            .bg(background_base())
            .text_color(content(1.))
            .font_family(crate::fonts::ui())
            .child(toolbar)
            .child(div().flex_1().min_h_0().child(self.page.clone()))
    }
}

#[cfg(target_os = "macos")]
impl Drop for Html {
    fn drop(&mut self) {
        if let Some(view) = self.view.borrow_mut().take() {
            view.clip.removeFromSuperview();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_markup_cannot_escape_the_opaque_iframe() {
        let html = sandbox("\"><script>window.top.postMessage('x','*')</script>");
        assert!(html.contains("sandbox=\"allow-scripts\""));
        assert!(!html.contains("allow-same-origin"));
        assert!(html.contains("connect-src 'none'"));
        assert!(html.contains("&lt;script&gt;"));
    }
    #[test]
    fn the_link_viewer_keeps_the_web_and_hands_other_schemes_to_the_system() {
        assert_eq!(
            browse_policy(Some("https://example.com/a"), true, false),
            BrowsePolicy::Allow
        );
        assert_eq!(
            browse_policy(Some("https://example.com/new"), true, true),
            BrowsePolicy::InPlace
        );
        assert_eq!(
            browse_policy(Some("about:blank"), false, false),
            BrowsePolicy::Allow
        );
        assert_eq!(
            browse_policy(Some("mailto:a@b.c"), true, false),
            BrowsePolicy::System("mailto:a@b.c".into())
        );
        // Unasked, nothing leaves the page; scripts and files never do.
        assert_eq!(
            browse_policy(Some("zoommtg://join"), false, false),
            BrowsePolicy::Refuse
        );
        assert_eq!(
            browse_policy(Some("file:///etc/passwd"), true, false),
            BrowsePolicy::Refuse
        );
        assert_eq!(
            browse_policy(Some("javascript:alert(1)"), true, false),
            BrowsePolicy::Refuse
        );
    }
}
