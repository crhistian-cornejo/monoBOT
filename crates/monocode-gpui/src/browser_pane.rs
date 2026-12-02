//! The Browser tab: an address field and the app's web view. On macOS the
//! page is a `WKWebView` with its own non-persistent store. Elsewhere the
//! address opens in the system browser.
use crate::{
    input::{Input, Submitted},
    monos::html::{self, Browse, Html},
    right_panel::pane_header,
    theme::*,
};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription, div, prelude::*, px,
};

pub(crate) struct BrowserPane {
    address: Entity<Input>,
    page: Entity<Html>,
    shown: bool,
    focus: FocusHandle,
    _submit: Subscription,
}

impl EventEmitter<()> for BrowserPane {}
impl Focusable for BrowserPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BrowserPane {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| {
            let mut input =
                Input::field("Address", "Search or enter an address", content(0.35), cx);
            input.set_font_size(12.);
            input
        });
        let page = cx.new(|_| Html::browse(Browse::Page("about:blank".into())));
        let focus = address.focus_handle(cx);
        let _submit = cx.subscribe(&address, |this, _, _: &Submitted, cx| this.go(cx));
        Self {
            address,
            page,
            shown: false,
            focus,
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
        }
        cx.notify();
    }

    fn go(&mut self, cx: &mut Context<Self>) {
        let raw = self.address.read(cx).content.trim().to_owned();
        let Some(url) = normalize_address(&raw) else {
            return;
        };
        self.address
            .update(cx, |input, cx| input.set_text(url.clone(), cx));
        if html::can_browse() {
            self.page.update(cx, |page, cx| {
                page.navigate(Browse::Page(url), cx);
            });
        } else {
            cx.open_url(&url);
        }
        cx.notify();
    }

    fn current(&self, cx: &App) -> String {
        self.page
            .read(cx)
            .current_url()
            .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
            .unwrap_or_else(|| "about:blank".into())
    }
}

/// A bare host becomes `https://`. Several words become a search.
pub(crate) fn normalize_address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with("https://") || raw.starts_with("http://") {
        return Some(raw.to_owned());
    }
    if raw.contains(' ') || !raw.contains('.') {
        return Some(format!("https://duckduckgo.com/?q={}", query_encode(raw)));
    }
    Some(format!("https://{raw}"))
}

fn query_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

impl gpui::Render for BrowserPane {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("browser-pane")
            .debug_selector(|| "browser-pane".into())
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                pane_header("browser-header", "Browser")
                    .child(
                        icon_button("browser-back", "Back", "chevron-left")
                            .on_click(cx.listener(|this, _, _, cx| this.page.read(cx).go_back())),
                    )
                    .child(
                        icon_button("browser-forward", "Forward", "chevron-right").on_click(
                            cx.listener(|this, _, _, cx| this.page.read(cx).go_forward()),
                        ),
                    )
                    .child(
                        icon_button("browser-reload", "Reload", "refresh-cw")
                            .on_click(cx.listener(|this, _, _, cx| this.page.read(cx).reload())),
                    )
                    .child(div().flex_1().min_w_0().child(self.address.clone()))
                    .child(
                        icon_button("browser-external", "Open in Browser", "external-link")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let url = this.current(cx);
                                if url.starts_with("http://") || url.starts_with("https://") {
                                    cx.open_url(&url);
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(self.shown && html::can_browse(), |d| {
                        d.child(self.page.clone())
                    })
                    .when(!html::can_browse(), |d| {
                        d.flex()
                            .items_center()
                            .justify_center()
                            .px_4()
                            .text_size(px(12.))
                            .text_color(content(0.55))
                            .child("Pages open in the system browser on this platform.")
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_address;

    #[test]
    fn addresses_and_searches_become_urls() {
        assert_eq!(
            normalize_address("example.com").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            normalize_address("https://example.com/a").as_deref(),
            Some("https://example.com/a")
        );
        assert_eq!(
            normalize_address("rust gui").as_deref(),
            Some("https://duckduckgo.com/?q=rust+gui")
        );
        assert_eq!(normalize_address("  "), None);
    }
}
