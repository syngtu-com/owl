//! 系统 WebView 只做离屏排版。滚动、弹窗、快捷键及图片授权仍由 GPUI 管理。
use super::*;
use model::reading::{ImageSource, Node, WebDocument};
use std::{borrow::Cow, cell::RefCell, sync::mpsc, time::Duration};
use wry::{
    PageLoadEvent, Rect, WebViewBuilder,
    dpi::{LogicalPosition, LogicalSize},
    http::{Request, Response},
};
mod platform;

const CSP: &str = "default-src 'none'; img-src 'self' owlmail:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-src 'none'; object-src 'none'; script-src 'none'; connect-src 'none'; font-src 'none'; media-src 'none'";
const CSS: &str = r#"
html,body{margin:0;padding:0;overflow:hidden;background:white;color:#242830;
    font:400 14px/1.6 -apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",Arial,sans-serif;
    -webkit-font-smoothing:antialiased;overflow-wrap:anywhere}
body{display:flow-root;box-sizing:border-box}
body[data-reader]{padding:clamp(10px,2.2vw,22px);margin:0 auto;max-width:1244px}
body[data-reader] :where(p){margin:0 0 1em}
body[data-reader] :where(h1,h2,h3,h4){line-height:1.35;margin:0.75em 0 0.55em}
body[data-reader] :where(blockquote){margin:1em 0;padding-left:1em;border-left:3px solid #d9dfe6;color:#535d6c}
img,table,div,section,main,header,footer{max-width:100%;box-sizing:border-box}
img{height:auto;vertical-align:middle}
img:not([src]){display:inline-block;overflow:hidden;max-width:100%;padding:4px;
    font:12px/1.5 -apple-system,sans-serif;background:#f3f5f7;color:#667080;border-radius:4px}
a{color:#146bd6}pre{white-space:pre-wrap}body:after{display:block;content:"";clear:both}
"#;

// 只读取几何尺寸。为待加载图片预留位置，无有效宽高时保留紧凑的替代文字。
const MEASURE: &str = r#"(() => {
    for (const img of document.querySelectorAll('img:not([src])')) {
        const w = Number(img.getAttribute('width')), h = Number(img.getAttribute('height'));
        if (w >= 16 && h >= 16 && w <= 8192 && h <= 8192 && h <= w * 2) {
            img.style.aspectRatio = w + '/' + h;
            img.style.maxHeight = '640px';
        } else {
            img.style.height = 'auto';
            if (w > 0) img.style.maxWidth = 'min(100%, 200px)';
        }
    }
    const page = document.body;
    return page.scrollWidth > window.innerWidth + 1 ? 0 :
        Math.ceil(Math.max(page.getBoundingClientRect().height, page.scrollHeight));
})()"#;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Key {
    pub id: String,
    pub width: u32,
    pub resources: Vec<(String, usize, u64)>,
    pub document: Option<Arc<WebDocument>>,
    pub temporary: bool,
}

impl Key {
    // 仅新增资源或窗口缩放时可暂时沿用同一封信的画面。撤权、换图和换信立即失效。
    fn may_hold(&self, old: &Self) -> bool {
        self.id == old.id
            && self.document == old.document
            && (!old.temporary || self.temporary)
            && old.resources.iter().all(|r| self.resources.contains(r))
    }
    fn reusable(&self) -> bool {
        self.document.is_some() && !self.temporary
    }
}

struct Frame {
    key: Key,
    picture: Arc<RenderImage>,
    height: f32,
}

impl Frame {
    fn view(&self, width: u32) -> Div {
        let height = self.height * width as f32 / self.key.width as f32;
        div()
            .w_full()
            .min_w_0()
            .h(px(height))
            .bg(rgb(0xffffff))
            .flex_shrink_0()
            .overflow_hidden()
            .rounded(px(10.))
            .child(img(self.picture.clone()).size_full().rounded(px(10.)))
    }
}

// 冷启动时只给出安静的占位，不让两套引擎在一封信上交替排版。
fn pending() -> Div {
    v_flex()
        .w_full()
        .p_4()
        .gap_3()
        .rounded(px(10.))
        .bg(rgb(LIST))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(SUB))
                .child("正在排版…"),
        )
        .children(
            [0.72, 0.94, 0.54].map(|n| div().w(relative(n)).h(px(8.)).rounded_md().bg(rgb(HOVER))),
        )
}

struct Job {
    key: Key,
    html: String,
    images: Vec<Arc<Image>>,
    settling: bool,
}
impl Job {
    fn serve(&self, req: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
        let response = Response::builder()
            .header("Content-Security-Policy", CSP)
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .header("Referrer-Policy", "no-referrer");
        let uri = req.uri();
        if req.method() == "GET"
            && uri.scheme_str() == Some("owlmail")
            && uri.authority().is_some_and(|a| a == "localhost")
            && uri.query().is_none()
        {
            let path = uri.path();
            if path == "/body" {
                return response
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(Cow::Owned(self.html.as_bytes().to_vec()))
                    .unwrap();
            }
            if let Some(index) = path
                .strip_prefix('/')
                .and_then(|s| s.strip_suffix(".png"))
                .and_then(|s| s.parse::<usize>().ok())
                && let Some(img) = self.images.get(index)
            {
                return response
                    .header("Content-Type", "image/png")
                    .body(Cow::Owned(img.bytes().to_vec()))
                    .unwrap();
            }
        }
        response.status(403).body(Cow::Borrowed(&[][..])).unwrap()
    }
}

#[derive(Default)]
pub(super) struct Renderer {
    wanted: RefCell<Option<Key>>,
    request: RefCell<Option<Job>>,
    current: Option<Key>,
    frames: Vec<Frame>,
    failed: bool,
    purge: bool,
    task: Option<Task<()>>,
    generation: u64,
}

impl Renderer {
    pub(super) fn invalidate(&mut self) {
        self.purge = true;
    }

    pub(super) fn show(
        &self,
        key: Key,
        settling: bool,
        nodes: &[Node],
        quote: Option<&Node>,
        mut image: impl FnMut(&ImageSource, usize) -> Option<Arc<Image>>,
    ) -> Option<Div> {
        if !(160..=2400).contains(&key.width) {
            return None;
        }
        self.wanted.replace(Some(key.clone()));
        let same = !self.purge && self.current.as_ref() == Some(&key);
        if same && self.failed {
            return None;
        }
        if !self.purge
            && let Some(frame) = self.frames.iter().find(|f| f.key == key)
        {
            return Some(frame.view(key.width));
        }
        let previous = || {
            if !self.purge
                && let Some(f) = self.frames.last().filter(|f| key.may_hold(&f.key))
            {
                return f.view(key.width);
            }
            pending()
        };
        if same {
            return Some(previous());
        }
        let doc = key.document.as_deref();
        let mut images = Vec::<Arc<Image>>::new();
        let mut remaining = protocol::MAX_BYTES;
        let mut slot = |source: &ImageSource, i: usize| {
            let img = image(source, i)?;
            if let Some(id) = images.iter().position(|v| Arc::ptr_eq(v, &img)) {
                return Some(id);
            }
            if images.len() >= 64 || !img.bytes().starts_with(b"\x89PNG\r\n\x1a\n") {
                return None;
            }
            remaining = remaining.checked_sub(img.bytes().len())?;
            let id = images.len();
            images.push(img);
            Some(id)
        };
        let content = if let Some(doc) = doc {
            doc.materialize(&mut slot)?
        } else {
            protocol::preview_html(nodes, quote, &mut slot).ok()?
        };
        if content.len() > 2 * 1024 * 1024 {
            return None;
        }
        let head = format!(
            r#"<meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="{CSP}"><style>{CSS}</style>"#
        );
        let html = if doc.is_some() {
            format!(
                "<!doctype html><html><head>{head}</head><body data-reader>{content}</body></html>"
            )
        } else {
            content.replacen("<head>", &format!("<head>{head}"), 1)
        };
        let placeholder = previous();
        self.request.replace(Some(Job {
            key,
            html,
            images,
            settling,
        }));
        Some(placeholder)
    }
}

fn bounds(width: u32, height: u32) -> Rect {
    Rect {
        position: LogicalPosition::new(-20000., -20000.).into(),
        size: LogicalSize::new(width as f64, height as f64).into(),
    }
}
fn open(job: Job, w: &Window) -> wry::Result<(wry::WebView, mpsc::Receiver<()>)> {
    let width = job.key.width;
    let (tx, rx) = mpsc::channel();
    let url = if cfg!(windows) {
        "http://owlmail.localhost/body"
    } else {
        "owlmail://localhost/body"
    };
    let view = WebViewBuilder::new()
        .with_bounds(bounds(width, 16))
        .with_visible(cfg!(windows))
        .with_focused(false)
        .with_incognito(true)
        .with_devtools(false)
        .with_javascript_disabled()
        .with_clipboard(false)
        .with_back_forward_navigation_gestures(false)
        .with_hotkeys_zoom(false)
        .with_custom_protocol("owlmail".into(), move |_, req| job.serve(&req))
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_navigation_handler(move |dest| dest == url)
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_on_page_load_handler(move |event, _| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = tx.send(());
            }
        })
        .with_url(url)
        .build_as_child(w)?;
    Ok((view, rx))
}

// 异步回调超时或进程退出时沿用原生排版。不会在空闲时轮询。
async fn receive<T>(rx: mpsc::Receiver<T>, executor: &BackgroundExecutor) -> Option<T> {
    for _ in 0..120 {
        match rx.try_recv() {
            Ok(value) => return Some(value),
            Err(mpsc::TryRecvError::Disconnected) => return None,
            Err(mpsc::TryRecvError::Empty) => executor.timer(Duration::from_millis(16)).await,
        }
    }
    None
}
async fn snapshot(
    view: wry::WebView,
    ready: mpsc::Receiver<()>,
    width: u32,
    executor: &BackgroundExecutor,
) -> Option<(Vec<u8>, f32)> {
    receive(ready, executor).await?;
    let (tx, rx) = mpsc::channel();
    // 仅宿主执行固定的几何测量，不执行正文脚本，也不把正文拼进脚本。
    view.evaluate_script_with_callback(MEASURE, move |s| {
        let _ = tx.send(s);
    })
    .ok()?;
    let height = receive(rx, executor)
        .await?
        .parse::<u32>()
        .ok()?
        .checked_add(2)?;
    if !(4..=4096).contains(&height) || width * height > 3_600_000 {
        return None;
    }
    view.set_bounds(bounds(width, height)).ok()?;
    executor.timer(Duration::from_millis(35)).await;
    let (tx, rx) = mpsc::channel();
    platform::capture(&view, tx)?;
    let bytes = receive(rx, executor).await?;
    Some((bytes, height as f32))
}

// 当前画面之外仅保留最近两封信，按解码后的像素字节而非 PNG 大小限额。
const HISTORY_BYTES: usize = 12 * 1024 * 1024;

impl Renderer {
    fn prune(&mut self, w: &mut Window, cx: &mut Context<Owl>) {
        let mut bytes = HISTORY_BYTES;
        let mut slots = 2;
        let mut remove = Vec::new();
        for (i, frame) in self.frames.iter().enumerate().rev() {
            if !self.purge {
                if let Some(key) = &self.current {
                    if frame.key == *key
                        || (i + 1 == self.frames.len()
                            && !self.failed
                            && self.task.is_some()
                            && key.may_hold(&frame.key))
                    {
                        continue;
                    }
                    // 同一文档的旧尺寸、旧授权组合不进入历史。
                    if key.id == frame.key.id {
                        remove.push(i);
                        continue;
                    }
                }
                let size = frame.picture.as_bytes(0).map_or(usize::MAX, |v| v.len());
                if frame.key.reusable() && slots > 0 && size <= bytes {
                    slots -= 1;
                    bytes -= size;
                    continue;
                }
            }
            remove.push(i);
        }
        for i in remove {
            cx.drop_image(self.frames.remove(i).picture, Some(w));
        }
        self.purge = false;
    }
}

impl Owl {
    pub(super) fn flush_web(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let renderer = &mut self.web;
        let wanted = renderer.wanted.take();
        let request = renderer.request.take();
        if !renderer.purge && renderer.current == wanted {
            return;
        }
        renderer.generation = renderer.generation.wrapping_add(1);
        let generation = renderer.generation;
        renderer.task = None;
        renderer.current = wanted;
        renderer.failed = false;
        if !renderer.purge
            && let Some(index) = renderer
                .frames
                .iter()
                .position(|f| Some(&f.key) == renderer.current.as_ref())
        {
            let hit = renderer.frames.remove(index);
            renderer.frames.push(hit);
        } else if let Some(job) = request {
            let width = job.key.width;
            let delay = if job.settling { 220 } else { 45 };
            let executor = cx.background_executor().clone();
            let svg = cx.svg_renderer();
            renderer.task = Some(cx.spawn_in(w, async move |this, cx| {
                executor.timer(Duration::from_millis(delay)).await;
                let result = async {
                    let (view, ready) = this.update_in(cx, |_, w, _| open(job, w)).ok()?.ok()?;
                    let (bytes, height) = snapshot(view, ready, width, &executor).await?;
                    let picture = executor
                        .spawn(async move {
                            Image::from_bytes(ImageFormat::Png, bytes)
                                .to_image_data(svg)
                                .ok()
                        })
                        .await?;
                    Some((picture, height))
                }
                .await;
                let _ = this.update_in(cx, |this, w, cx| {
                    let r = &mut this.web;
                    if r.generation != generation || r.purge {
                        return;
                    }
                    r.failed = result.is_none();
                    if let Some((picture, height)) = result
                        && let Some(key) = r.current.clone()
                    {
                        r.frames.push(Frame {
                            key,
                            picture,
                            height,
                        });
                    }
                    r.prune(w, cx);
                    cx.notify();
                });
            }));
        } else if renderer.current.is_some()
            && !renderer
                .frames
                .iter()
                .any(|f| Some(&f.key) == renderer.current.as_ref())
        {
            renderer.failed = true;
        }
        renderer.prune(w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{CSP, Job, Key, Request};
    #[test]
    fn previous_frame_requires_same_mail_and_all_previous_images() {
        let old = Key {
            id: "first".into(),
            width: 640,
            resources: vec![("a.example".into(), 0, 42)],
            document: Some(Default::default()),
            temporary: false,
        };
        let mut next = old.clone();
        next.width = 390;
        next.resources.push(("b.example".into(), 0, 43));
        assert!(next.may_hold(&old));
        assert!(!old.may_hold(&next));
        next.resources[0].2 += 1;
        assert!(!next.may_hold(&old));
        next = old.clone();
        next.resources[0].0 = "b.example".into();
        assert!(!next.may_hold(&old));
        next = old.clone();
        next.id = "second".into();
        assert!(!next.may_hold(&old));
        next = old.clone();
        next.document = None;
        assert!(!next.may_hold(&old) && !next.reusable());
        next = old.clone();
        next.temporary = true;
        assert!(!old.may_hold(&next) && !next.reusable());
    }

    #[test]
    fn protocol_is_limited_to_one_document_and_its_authorized_slots() {
        let job = Job {
            key: Key {
                id: "one".into(),
                width: 390,
                resources: vec![],
                document: None,
                temporary: false,
            },
            html: "<p>safe</p>".into(),
            settling: false,
            images: vec![],
        };
        let request = |method: &str, url: &str| {
            job.serve(
                &Request::builder()
                    .method(method)
                    .uri(url)
                    .body(vec![])
                    .unwrap(),
            )
        };
        let ok = request("GET", "owlmail://localhost/body");
        assert_eq!(ok.status(), 200);
        assert_eq!(ok.headers()["Content-Security-Policy"], CSP);
        assert_eq!(ok.headers()["Cache-Control"], "no-store");
        for url in [
            "owlmail://localhost/0.png",
            "owlmail://localhost/body?u=0",
            "owlmail://other/body",
            "owlmail://localhost:1/body",
            "http://localhost/body",
            "owlmail://localhost/../body",
        ] {
            assert_eq!(request("GET", url).status(), 403);
        }
        assert_eq!(request("POST", "owlmail://localhost/body").status(), 403);
    }
}
