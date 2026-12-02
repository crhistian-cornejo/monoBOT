//! The Video tab: a file from disk, or a link the app already knows how to
//! play (a file, YouTube, Vimeo). Local files use the system player on
//! macOS. Links use the same page as a video opened from a chat.
use crate::{
    input::{Input, Submitted},
    monos::html::{self, Browse, Html},
    right_panel::pane_header,
    theme::*,
};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription, div, prelude::*, px,
};
use monocode_core::user_links::{self, LinkTarget};
use std::path::Path;

pub(crate) struct VideoPane {
    address: Entity<Input>,
    page: Entity<Html>,
    shown: bool,
    focus: FocusHandle,
    note: Option<String>,
    #[cfg(target_os = "macos")]
    local: Option<crate::file_editor::LocalPlayer>,
    _submit: Subscription,
}

impl EventEmitter<()> for VideoPane {}
impl Focusable for VideoPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl VideoPane {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| {
            let mut input = Input::field("Video", "Paste a video link", content(0.35), cx);
            input.set_font_size(12.);
            input
        });
        let page = cx.new(|_| Html::browse(Browse::Page("about:blank".into())));
        let focus = address.focus_handle(cx);
        let _submit = cx.subscribe(&address, |this, _, _: &Submitted, cx| this.play_address(cx));
        Self {
            address,
            page,
            shown: false,
            focus,
            note: None,
            #[cfg(target_os = "macos")]
            local: None,
            _submit,
        }
    }

    pub(crate) fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        if !shown {
            self.page.read(cx).hide();
            #[cfg(target_os = "macos")]
            if let Some(local) = &self.local {
                local.hide();
            }
        }
        cx.notify();
    }

    fn play_address(&mut self, cx: &mut Context<Self>) {
        let raw = self.address.read(cx).content.trim().to_owned();
        if raw.is_empty() {
            return;
        }
        match user_links::classify_link(&raw) {
            LinkTarget::Video(video) => {
                self.clear_local();
                if !html::can_browse() {
                    cx.open_url(&video.url);
                    return;
                }
                let (html, origin) = video.player_page("#000000");
                self.note = None;
                self.page.update(cx, |page, cx| {
                    page.navigate(Browse::Player { html, origin }, cx);
                });
            }
            _ => {
                self.note = Some("That address is not a video.".into());
            }
        }
        cx.notify();
    }

    fn open_file(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open video".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                let path = path.to_string_lossy().into_owned();
                let _ = this.update(cx, |this, cx| this.play_file(path, cx));
            }
        })
        .detach();
    }

    fn play_file(&mut self, path: String, cx: &mut Context<Self>) {
        if !is_video_file(&path) {
            self.note = Some("Choose an mp4, mov, m4v or webm file.".into());
            cx.notify();
            return;
        }
        self.address
            .update(cx, |input, cx| input.set_text(path.clone(), cx));
        self.page.read(cx).hide();
        #[cfg(target_os = "macos")]
        {
            self.local = Some(crate::file_editor::LocalPlayer::new(path));
            self.note = None;
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = path;
            self.note = Some("Local playback uses the system player on macOS.".into());
        }
        cx.notify();
    }

    fn clear_local(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.local = None;
        }
    }

    fn showing_file(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.local.is_some()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }
}

fn is_video_file(path: &str) -> bool {
    matches!(
        Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("mp4" | "m4v" | "mov" | "webm")
    )
}

impl gpui::Render for VideoPane {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let file = self.showing_file();
        div()
            .id("video-pane")
            .debug_selector(|| "video-pane".into())
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .bg(background_base())
            .child(
                pane_header("video-header", "Video")
                    .child(div().flex_1().min_w_0().child(self.address.clone()))
                    .child(
                        icon_button("video-play", "Play", "play")
                            .on_click(cx.listener(|this, _, _, cx| this.play_address(cx))),
                    )
                    .child(
                        icon_button("video-open", "Open File", "folder-open")
                            .on_click(cx.listener(|this, _, _, cx| this.open_file(cx))),
                    ),
            )
            .when_some(self.note.clone(), |d, note| {
                d.child(
                    div()
                        .px_3()
                        .py_1()
                        .text_size(px(12.))
                        .text_color(content(0.55))
                        .child(note),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(self.shown && !file && html::can_browse(), |d| {
                        d.child(self.page.clone())
                    })
                    .when(self.shown && file, |d| {
                        #[cfg(target_os = "macos")]
                        {
                            d.child(self.local.as_ref().unwrap().element())
                        }
                        #[cfg(not(target_os = "macos"))]
                        d
                    }),
            )
    }
}
