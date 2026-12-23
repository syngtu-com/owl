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
const CSS: &str = r#"html,body{margin:0;padding:0;overflow:hidden;background:white;color:#202124;font:14px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",Arial,sans-serif;overflow-wrap:anywhere}
body{display:flow-root}img,table,div,section,main,header,footer{max-width:100%;box-sizing:border-box}img{height:auto;vertical-align:middle}img:not([src]){display:inline-block;width:auto!important;height:auto!important;max-width:100%;padding:6px;font-size:12px;background:#f0f2f5;color:#586270}a{color:#146bd6}pre{white-space:pre-wrap}body:after{display:block;content:"";clear:both}"#;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Key {
    pub id: String,
    pub width: u32,
    pub resources: Vec<(String, usize, u64)>,
}
struct Job {
    key: Key,
    html: String,
    images: Vec<Arc<Image>>,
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
    frame: Option<(Arc<RenderImage>, f32)>,
    task: Option<Task<()>>,
    generation: u64,
}
impl Renderer {
    pub(super) fn show(
        &self,
        key: Key,
        doc: Option<&WebDocument>,
        nodes: &[Node],
        quote: Option<&Node>,
        mut image: impl FnMut(&ImageSource, usize) -> Option<Arc<Image>>,
    ) -> Option<Div> {
        if !(160..=2400).contains(&key.width) {
            return None;
        }
        self.wanted.replace(Some(key.clone()));
        if self.current.as_ref() == Some(&key) {
            return self.frame.as_ref().map(|(picture, height)| {
                div()
                    .w_full()
                    .min_w_0()
                    .h(px(*height))
                    .bg(rgb(0xffffff))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .rounded(px(10.))
                    .child(img(picture.clone()).size_full())
            });
        }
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
            format!("<!doctype html><html><head>{head}</head><body>{content}</body></html>")
        } else {
            content.replacen("<head>", &format!("<head>{head}"), 1)
        };
        self.request.replace(Some(Job { key, html, images }));
        None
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
    view.evaluate_script_with_callback(
        "document.body.scrollWidth > window.innerWidth + 1 ? 0 : Math.ceil(Math.max(document.body.getBoundingClientRect().height,document.body.scrollHeight))",
        move |s| {
            let _ = tx.send(s);
        },
    )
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

impl Owl {
    pub(super) fn flush_web(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let renderer = &mut self.web;
        let wanted = renderer.wanted.take();
        let request = renderer.request.take();
        if renderer.current == wanted {
            return;
        }
        renderer.generation = renderer.generation.wrapping_add(1);
        let generation = renderer.generation;
        renderer.task = None;
        if let Some((old, _)) = renderer.frame.take() {
            cx.drop_image(old, Some(w));
        }
        renderer.current = wanted;
        let Some(job) = request else { return };
        let width = job.key.width;
        let executor = cx.background_executor().clone();
        let svg = cx.svg_renderer();
        renderer.task = Some(cx.spawn_in(w, async move |this, cx| {
            executor.timer(Duration::from_millis(90)).await;
            let Ok(Ok((view, ready))) = this.update_in(cx, |_, w, _| open(job, w)) else {
                return;
            };
            let Some((bytes, height)) = snapshot(view, ready, width, &executor).await else {
                return;
            };
            let frame = executor
                .spawn(async move {
                    Image::from_bytes(ImageFormat::Png, bytes)
                        .to_image_data(svg)
                        .ok()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.web.generation == generation
                    && let Some(frame) = frame
                {
                    this.web.frame = Some((frame, height));
                    cx.notify();
                }
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::{CSP, Job, Key, Request};
    #[test]
    fn protocol_is_limited_to_one_document_and_its_authorized_slots() {
        let job = Job {
            key: Key {
                id: "one".into(),
                width: 390,
                resources: vec![],
            },
            html: "<p>safe</p>".into(),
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
