//! The first web link in a user message, following sessions/model/linkPreview.ts,
//! and what a clicked link is ([`classify_link`]) so the app opens it with its
//! own viewer: a page in the browser window, a video in the player, a picture
//! in the lightbox, a PDF in the paper reader and a path in the editor.
use std::{ops::Range, sync::LazyLock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserLink {
    /// The parsed, normalized address (`URL.href`).
    pub url: String,
    /// Lowercase host without `www.`.
    pub host: String,
    pub display_url: String,
    pub github_work_item: Option<GithubWorkItemLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GithubWorkItemLink {
    /// "pr" or "issue".
    pub kind: &'static str,
    pub repo: String,
    pub number: u64,
}

/// parseUserMessageLink: the link, and the bytes of `text` it replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserMessageLink {
    pub link: UserLink,
    pub range: Range<usize>,
}

/// Find the first web URL and preserve the rest of the user's message.
pub fn parse_user_message_link(text: &str) -> Option<UserMessageLink> {
    static URL: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"(?i)https?://[^\s<>"']+"#).unwrap());
    let found = URL.find(text)?;
    let value = trim_url_punctuation(found.as_str());
    let link = parse_http_url(value)?;
    Some(UserMessageLink {
        link,
        range: found.start()..found.start() + value.len(),
    })
}

fn parse_http_url(value: &str) -> Option<UserLink> {
    let parsed = url::Url::parse(value).ok()?;
    if !matches!(parsed.scheme(), "https" | "http")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    let host = parsed
        .host_str()
        .filter(|host| !host.is_empty())?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let display_host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    let path = if parsed.path() == "/" {
        ""
    } else {
        parsed.path()
    };
    let search = parsed.query().map(|q| format!("?{q}")).unwrap_or_default();
    let hash = parsed
        .fragment()
        .map(|f| format!("#{f}"))
        .unwrap_or_default();
    Some(UserLink {
        url: parsed.as_str().to_owned(),
        display_url: format!("{display_host}{path}{search}{hash}"),
        github_work_item: github_work_item(&parsed, &display_host),
        host: display_host,
    })
}

fn github_work_item(url: &url::Url, display_host: &str) -> Option<GithubWorkItemLink> {
    if display_host != "github.com" {
        return None;
    }
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 4 {
        return None;
    }
    let kind = match parts[2].to_ascii_lowercase().as_str() {
        "pull" => "pr",
        "issues" => "issue",
        _ => return None,
    };
    let digits = parts[3];
    if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Number.isSafeInteger.
    let number = digits.parse::<u64>().ok().filter(|&n| n < 1 << 53)?;
    let owner = decode_path_part(parts[0])?;
    let name = decode_path_part(parts[1])?;
    let valid =
        |part: &str| !part.is_empty() && !part.chars().any(|c| c.is_whitespace() || c == '/');
    if !valid(&owner) || !valid(&name) {
        return None;
    }
    Some(GithubWorkItemLink {
        kind,
        repo: format!("{owner}/{name}"),
        number,
    })
}

/// decodeURIComponent, which rejects malformed escapes and invalid UTF-8.
fn decode_path_part(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = value.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn trim_url_punctuation(value: &str) -> &str {
    let mut value = value.trim_end_matches(['.', ',', '!', ';', ':']);
    for (opening, closing) in [('(', ')'), ('[', ']'), ('{', '}')] {
        while value.ends_with(closing)
            && value.matches(closing).count() > value.matches(opening).count()
        {
            value = &value[..value.len() - 1];
        }
    }
    value
}

/// UserLinkPreview's plainTextSummary: a GitHub body as one run of prose.
pub fn plain_text_summary(value: &str) -> String {
    static STEPS: LazyLock<[(regex::Regex, &str); 5]> = LazyLock::new(|| {
        [
            (r"!\[[^\]]*\]\([^)]*\)", ""),
            (r"\[([^\]]+)\]\([^)]*\)", "$1"),
            (r"<[^>]+>", " "),
            (r"[`*_>#~|-]+", " "),
            (r"\s+", " "),
        ]
        .map(|(re, with)| (regex::Regex::new(re).unwrap(), with))
    });
    let mut text = value.to_owned();
    for (re, with) in STEPS.iter() {
        text = re.replace_all(&text, *with).into_owned();
    }
    text.trim().to_owned()
}

/// What a clicked link opens as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A web page, for the in-app browser.
    Web(String),
    Video(VideoLink),
    /// A picture on the web, for the image lightbox.
    Image(String),
    /// A PDF on the web, for the paper reader.
    Pdf(String),
    /// A local path, with any `:line:column`, for the editor.
    File(String),
    /// `mailto:`, `tel:` and other schemes only the system handles.
    External(String),
    /// An in-page anchor, or nothing that can be opened.
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoLink {
    /// The address as written, for "Open in Browser".
    pub url: String,
    pub source: VideoSource,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoSource {
    YouTube {
        id: String,
        start: Option<u64>,
    },
    Vimeo {
        id: String,
    },
    /// A video file the web view plays itself (.mp4, .m4v, .mov, .webm).
    File,
}

const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];
const VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "m4v", "mov", "webm"];

/// Sorts a link the way a click should open it. Only `http(s)` addresses
/// without credentials reach the web viewers; a relative or `file://` path
/// is the editor's.
pub fn classify_link(url: &str) -> LinkTarget {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    if url.is_empty() || url.starts_with(['#', '?']) {
        return LinkTarget::Nothing;
    }
    if lower.starts_with("https://") || lower.starts_with("http://") {
        let Some(link) = parse_http_url(url) else {
            return LinkTarget::Nothing;
        };
        let Ok(parsed) = url::Url::parse(&link.url) else {
            return LinkTarget::Nothing;
        };
        if let Some(source) = video_source(&parsed, &link.host) {
            return LinkTarget::Video(VideoLink {
                url: link.url,
                source,
            });
        }
        let extension = parsed
            .path_segments()
            .and_then(|mut parts| parts.next_back())
            .and_then(|name| name.rsplit_once('.'))
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        let arxiv_pdf = link.host == "arxiv.org" && parsed.path().starts_with("/pdf/");
        return if extension == "pdf" || arxiv_pdf {
            LinkTarget::Pdf(link.url)
        } else if IMAGE_EXTENSIONS.contains(&extension.as_str()) {
            LinkTarget::Image(link.url)
        } else if VIDEO_EXTENSIONS.contains(&extension.as_str()) {
            LinkTarget::Video(VideoLink {
                url: link.url,
                source: VideoSource::File,
            })
        } else {
            LinkTarget::Web(link.url)
        };
    }
    if lower.starts_with("file://") || !url.contains(':') || is_local_path(url) {
        return LinkTarget::File(url.to_owned());
    }
    let scheme = lower.split_once(':').map_or("", |(scheme, _)| scheme);
    // Script and data addresses never leave a chat.
    if matches!(scheme, "javascript" | "data" | "vbscript" | "blob") {
        return LinkTarget::Nothing;
    }
    LinkTarget::External(url.to_owned())
}

/// `C:\…`, `/a/b.rs:12:3` and `src/x.rs:4` read as paths, not schemes.
fn is_local_path(url: &str) -> bool {
    let bytes = url.as_bytes();
    let drive = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    drive
        || url.starts_with(['/', '.', '~', '\\'])
        || !url.contains("://") && {
            let (head, _) = url.split_once(':').unwrap_or((url, ""));
            head.contains(['/', '\\', '.'])
        }
}

fn video_source(url: &url::Url, host: &str) -> Option<VideoSource> {
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    let query = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    match host {
        "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
            let id = match parts.as_slice() {
                ["watch"] => query("v")?,
                ["shorts" | "embed" | "live" | "v", id, ..] => (*id).to_owned(),
                _ => return None,
            };
            youtube_id(&id).then(|| VideoSource::YouTube {
                id,
                start: query("t")
                    .or_else(|| query("start"))
                    .and_then(|t| seconds(&t)),
            })
        }
        "youtu.be" => {
            let id = (*parts.first()?).to_owned();
            youtube_id(&id).then(|| VideoSource::YouTube {
                id,
                start: query("t").and_then(|t| seconds(&t)),
            })
        }
        "vimeo.com" | "player.vimeo.com" => {
            let id = match parts.as_slice() {
                ["video", id, ..] => *id,
                [id, ..] => *id,
                _ => return None,
            };
            (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                .then(|| VideoSource::Vimeo { id: id.to_owned() })
        }
        _ => None,
    }
}

fn youtube_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// YouTube's `t=`: `90`, `90s` or `1h2m3s`.
fn seconds(value: &str) -> Option<u64> {
    if let Ok(seconds) = value.parse() {
        return Some(seconds);
    }
    let mut total = 0u64;
    let mut number = String::new();
    for ch in value.chars() {
        if ch.is_ascii_digit() {
            number.push(ch);
            continue;
        }
        let unit = match ch {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        total += number.parse::<u64>().ok()? * unit;
        number.clear();
    }
    (number.is_empty() && total > 0).then_some(total)
}

impl VideoLink {
    /// The player's own address: an embed for YouTube and Vimeo, the file itself otherwise.
    pub fn player_url(&self) -> String {
        match &self.source {
            VideoSource::YouTube { id, start } => format!(
                "https://www.youtube-nocookie.com/embed/{id}?autoplay=1&playsinline=1{}",
                start.map(|s| format!("&start={s}")).unwrap_or_default()
            ),
            VideoSource::Vimeo { id } => format!("https://player.vimeo.com/video/{id}?autoplay=1"),
            VideoSource::File => self.url.clone(),
        }
    }

    /// A page that only holds the player, on `background`, and the origin it
    /// loads under: embeds refuse a page without one.
    pub fn player_page(&self, background: &str) -> (String, String) {
        let src = escape_attribute(&self.player_url());
        let player = match self.source {
            VideoSource::File => {
                format!("<video src=\"{src}\" controls autoplay playsinline></video>")
            }
            _ => format!(
                "<iframe src=\"{src}\" allow=\"autoplay; fullscreen; picture-in-picture; encrypted-media\" allowfullscreen referrerpolicy=\"strict-origin-when-cross-origin\"></iframe>"
            ),
        };
        let background = if background.starts_with('#')
            && background[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            background
        } else {
            "#000000"
        };
        let html = format!(
            "<!doctype html><meta name=viewport content=\"width=device-width,initial-scale=1\"><style>html,body{{margin:0;height:100%;background:{background};overflow:hidden}}video,iframe{{display:block;width:100%;height:100%;border:0;background:#000}}</style>{player}"
        );
        let origin = match self.source {
            VideoSource::YouTube { .. } => "https://www.youtube-nocookie.com/".to_owned(),
            VideoSource::Vimeo { .. } => "https://player.vimeo.com/".to_owned(),
            VideoSource::File => url::Url::parse(&self.url)
                .map(|url| url.origin().ascii_serialization() + "/")
                .unwrap_or_default(),
        };
        (html, origin)
    }
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_link_keeps_the_text_around_it() {
        let text = "hey lets review this pr\n\nhttps://github.com/hardbeat920/monocode/pull/1142 its for the native one";
        let found = parse_user_message_link(text).unwrap();
        assert_eq!(&text[..found.range.start], "hey lets review this pr\n\n");
        assert_eq!(&text[found.range.end..], " its for the native one");
        assert_eq!(
            found.link.github_work_item,
            Some(GithubWorkItemLink {
                kind: "pr",
                repo: "hardbeat920/monocode".into(),
                number: 1142,
            })
        );
        assert_eq!(found.link.host, "github.com");
    }

    #[test]
    fn trailing_punctuation_and_unbalanced_brackets_stay_text() {
        let text = "(see https://www.Example.com/a_(b)/c?q=1#x).";
        let found = parse_user_message_link(text).unwrap();
        assert_eq!(
            &text[found.range.clone()],
            "https://www.Example.com/a_(b)/c?q=1#x"
        );
        assert_eq!(found.link.host, "example.com");
        assert_eq!(found.link.display_url, "example.com/a_(b)/c?q=1#x");
        assert_eq!(found.link.github_work_item, None);
    }

    #[test]
    fn only_numbered_github_issues_and_pulls_are_work_items() {
        let item = |text: &str| parse_user_message_link(text).and_then(|f| f.link.github_work_item);
        assert_eq!(
            item("https://GitHub.com/a/b/Issues/7/").map(|i| (i.kind, i.number)),
            Some(("issue", 7))
        );
        assert_eq!(
            item("https://github.com/a/b/pull/12/files").map(|i| i.repo),
            Some("a/b".into())
        );
        for text in [
            "https://github.com/a/b/pull/0",
            "https://github.com/a/b/pull/012",
            "https://github.com/a/b/pull/12abc",
            "https://github.com/a/b/commit/12",
            "https://github.com/a/b/pull",
            "https://gist.github.com/a/b/pull/1",
            "https://github.com/a%2Fx/b/pull/1",
            "https://github.com/a%ZZ/b/pull/1",
        ] {
            assert_eq!(item(text), None, "{text}");
        }
        assert_eq!(
            parse_user_message_link("https://user:pw@github.com/a/b/pull/1"),
            None
        );
        assert_eq!(parse_user_message_link("no links here"), None);
    }

    #[test]
    fn summaries_drop_markdown_syntax() {
        assert_eq!(
            plain_text_summary(
                "## Summary\n\n![shot](a.png) Fixes [the bug](https://x.y) in `foo_bar`.\n- <b>one</b>\n> two"
            ),
            "Summary Fixes the bug in foo bar . one two"
        );
    }
    #[test]
    fn links_open_with_the_viewer_that_fits() {
        let video = |url: &str| match classify_link(url) {
            LinkTarget::Video(video) => Some(video.source),
            _ => None,
        };
        assert_eq!(
            video("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1m30s"),
            Some(VideoSource::YouTube {
                id: "dQw4w9WgXcQ".into(),
                start: Some(90)
            })
        );
        assert_eq!(
            video("https://youtu.be/dQw4w9WgXcQ?t=42"),
            Some(VideoSource::YouTube {
                id: "dQw4w9WgXcQ".into(),
                start: Some(42)
            })
        );
        assert!(matches!(
            video("https://m.youtube.com/shorts/dQw4w9WgXcQ"),
            Some(VideoSource::YouTube { .. })
        ));
        assert_eq!(
            video("https://vimeo.com/76979871"),
            Some(VideoSource::Vimeo {
                id: "76979871".into()
            })
        );
        assert_eq!(
            video("https://player.vimeo.com/video/76979871?h=1"),
            Some(VideoSource::Vimeo {
                id: "76979871".into()
            })
        );
        assert_eq!(
            video("https://cdn.test/clip.MP4?x=1"),
            Some(VideoSource::File)
        );
        assert_eq!(video("https://cdn.test/a.webm"), Some(VideoSource::File));
        // A channel, a short id and a Vimeo page that is not a video are pages.
        for page in [
            "https://www.youtube.com/@channel",
            "https://www.youtube.com/watch?v=short",
            "https://vimeo.com/channels/staffpicks",
        ] {
            assert_eq!(classify_link(page), LinkTarget::Web(page.into()), "{page}");
        }
        assert_eq!(
            classify_link("https://example.com/shot.PNG"),
            LinkTarget::Image("https://example.com/shot.PNG".into())
        );
        assert_eq!(
            classify_link("https://example.com/paper.pdf#page=2"),
            LinkTarget::Pdf("https://example.com/paper.pdf#page=2".into())
        );
        assert_eq!(
            classify_link("https://arxiv.org/pdf/2401.00001"),
            LinkTarget::Pdf("https://arxiv.org/pdf/2401.00001".into())
        );
        assert_eq!(
            classify_link("https://github.com/a/b/pull/1"),
            LinkTarget::Web("https://github.com/a/b/pull/1".into())
        );
    }

    #[test]
    fn paths_schemes_and_anchors() {
        for path in [
            "src/main.rs:12:3",
            "/Users/me/notes.md",
            "./a.txt",
            "file:///tmp/x.pdf",
            "C:\\work\\a.rs",
            "README.md",
        ] {
            assert_eq!(classify_link(path), LinkTarget::File(path.into()), "{path}");
        }
        assert_eq!(
            classify_link("mailto:a@b.c"),
            LinkTarget::External("mailto:a@b.c".into())
        );
        for nothing in [
            "",
            "#heading",
            "javascript:alert(1)",
            "data:text/html,x",
            "https://user:pw@example.com/",
        ] {
            assert_eq!(classify_link(nothing), LinkTarget::Nothing, "{nothing}");
        }
    }

    #[test]
    fn players_embed_under_their_own_origin() {
        let LinkTarget::Video(video) = classify_link("https://youtu.be/dQw4w9WgXcQ?t=5") else {
            panic!("not a video");
        };
        assert_eq!(
            video.player_url(),
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?autoplay=1&playsinline=1&start=5"
        );
        let (html, origin) = video.player_page("#141414");
        assert_eq!(origin, "https://www.youtube-nocookie.com/");
        assert!(html.contains("<iframe src=\"https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?autoplay=1&amp;playsinline=1&amp;start=5\""));
        assert!(html.contains("background:#141414"));
        let LinkTarget::Video(file) = classify_link("https://cdn.test/a.mp4?\"><script>") else {
            panic!("not a video");
        };
        let (html, origin) = file.player_page("red;}</style><script>");
        assert_eq!(origin, "https://cdn.test/");
        assert!(html.contains("<video src="));
        assert!(!html.contains("<script>"), "{html}");
        assert!(html.contains("background:#000000"));
    }
}
