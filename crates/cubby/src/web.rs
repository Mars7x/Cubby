//! The shop's web view, the window's side (decision 0017): starts
//! `cubby-web` (Chromium off screen) when a shop is first opened, keeps the
//! picture it sends, and passes the view's size and input to it.
//!
//! The helper connects to a socket the window listens on, in the runtime
//! folder; reading and writing run on threads of their own, and what
//! arrives is applied on the window's thread. If the helper or Chromium
//! can't be found or start, the shop says why instead.
//!
//! The view takes the input method's text ([`skaera::EntityInputHandler`])
//! and passes it to Chromium to compose, and passes the desktop's
//! clipboard to and from the page, which Chromium off screen has no way
//! to reach.

use cubby_web::{FrameDecoder, FromWeb, Layer, Picture, ToWeb, encode};
use skaera::{Context, RenderImage, SharedString, Task};
use std::io::Write;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What the page is showing.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct PageInfo {
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) loading: bool,
    pub(crate) can_back: bool,
    pub(crate) can_forward: bool,
}

/// Where the web view stands.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum WebState {
    /// The helper is starting.
    Starting,
    /// Connected; the page shows.
    Running,
    /// It couldn't start, or stopped, and why.
    Failed(SharedString),
}

/// One of the page's pictures (the page's, or its popup's), as the window
/// keeps it.
#[derive(Default)]
struct Drawing {
    picture: Picture,
    /// The latest frame drawn on the GPU, if the helper sends them.
    gpu_frame: Option<skaera::DmaBufFrame>,
    /// The picture as Skaera draws it, rebuilt when it has changed.
    image: Option<Arc<RenderImage>>,
    changed: bool,
}

/// A picture ready to draw.
pub(crate) enum Drawn {
    /// Drawn on the GPU: shown as it is.
    Gpu(skaera::DmaBufFrame),
    /// Pixels sent over the socket.
    Image(Arc<RenderImage>),
}

impl Drawing {
    /// Its size in pixels.
    fn size(&self) -> (u32, u32) {
        match &self.gpu_frame {
            Some(frame) => (frame.width, frame.height),
            None => (self.picture.width, self.picture.height),
        }
    }

    /// What to draw: the GPU's frame, or the picture, rebuilt if frames
    /// came since; the image it replaces goes to `spent`, to free.
    fn drawn(&mut self, spent: &mut Vec<Arc<RenderImage>>) -> Option<Drawn> {
        if let Some(frame) = &self.gpu_frame {
            return Some(Drawn::Gpu(frame.clone()));
        }
        if self.changed && self.picture.width > 0 {
            self.changed = false;
            let frame = image::RgbaImage::from_raw(
                self.picture.width,
                self.picture.height,
                self.picture.pixels.clone(),
            )
            .map(image::Frame::new);
            if let Some(frame) = frame {
                let fresh = Arc::new(RenderImage::new([frame]));
                if let Some(old) = self.image.replace(fresh) {
                    spent.push(old);
                }
            }
        }
        self.image.clone().map(Drawn::Image)
    }

    /// Clears it, its image to `spent`.
    fn clear(&mut self, spent: &mut Vec<Arc<RenderImage>>) {
        spent.extend(std::mem::take(self).image);
    }
}

/// The store's browser, as the window holds it.
pub(crate) struct WebView {
    pub(crate) state: WebState,
    pub(crate) page: PageInfo,
    pub(crate) cursor: cubby_web::Cursor,
    /// How the page is scrolled, as it last said: offset, height, and how
    /// much shows, in points.
    pub(crate) scroll: Option<(u32, u32, u32)>,
    /// After switching to another shop's site: that site, until a frame of
    /// it has come. Till then nothing's drawn, so the last shop's page
    /// never shows under the new one's name.
    pub(crate) waiting_for: Option<cubby_web::Site>,
    /// The page's picture.
    drawing: Drawing,
    /// A popup's picture (a `<select>`'s list), and where it shows over the
    /// page, while one is open.
    popup: Drawing,
    popup_at: Option<cubby_web::Rect>,
    /// The input method's text being composed, as it last said.
    marked: Option<String>,
    /// Where on the page that text is, as Chromium last said.
    composing: Option<cubby_web::Rect>,
    /// Images drawn before, to free once the next is drawn.
    pub(crate) spent: Vec<Arc<RenderImage>>,
    out: Option<std::sync::mpsc::Sender<ToWeb>>,
    /// The size last sent: points across and down, and pixels per point.
    sent_size: Option<(u32, u32, u32)>,
    /// Where the scrollbar last scrolled the page to, and when: the
    /// page's reports come late, so a drag goes on from here.
    asked: std::rc::Rc<std::cell::Cell<Option<(f32, std::time::Instant)>>>,
    /// The display's refresh rate last told to the helper, in whole
    /// frames a second.
    refresh: Option<u32>,
    child: Option<std::process::Child>,
    socket: Option<PathBuf>,
    /// The helper's end of the socket, once it has connected: closed to
    /// tell it to quit.
    stream: Arc<std::sync::Mutex<Option<UnixStream>>>,
    _reading: Option<Task<()>>,
}

/// How long the helper has to close Chromium (and save its cookies) once
/// told to, before it's killed.
const CLOSE_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);
/// How long the helper has to connect once started.
const CONNECT_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

impl Drop for WebView {
    fn drop(&mut self) {
        // The helper quits when its socket closes: Chromium closes the page
        // and saves its cookies. Killed if it hasn't within a while, off the
        // UI thread.
        self.out = None;
        if let Some(stream) = self
            .stream
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
        {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        if let Some(mut child) = self.child.take() {
            let _ = std::thread::Builder::new()
                .name("web-close".into())
                .spawn(move || {
                    let began = std::time::Instant::now();
                    while began.elapsed() < CLOSE_WITHIN {
                        if !matches!(child.try_wait(), Ok(None)) {
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                });
        }
        if let Some(socket) = &self.socket {
            let _ = std::fs::remove_file(socket);
        }
    }
}

/// Waits for the helper to connect to `listener`, at `socket`: gives up
/// after a while, or once the view has gone (its socket removed), so a
/// helper that died first doesn't leave this waiting.
fn accept(listener: &UnixListener, socket: &Path) -> Option<UnixStream> {
    listener.set_nonblocking(true).ok()?;
    let began = std::time::Instant::now();
    while began.elapsed() < CONNECT_WITHIN && socket.exists() {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).ok()?;
                return Some(stream);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => return None,
        }
    }
    None
}

/// What the store's page asks of the window.
pub(crate) enum WebEvent {
    /// A link for the service's own launcher, by the shop's launcher scheme.
    Launcher(String),
    /// The text of the page the service's sign-in ended on, to sign in
    /// with.
    SignInAnswer(String),
}

impl skaera::EventEmitter<WebEvent> for WebView {}

/// Where Chromium is: built into Cubby's Flatpak, named by `CUBBY_CEF`.
pub(crate) fn chromium() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("CUBBY_CEF")?);
    folder.join("libcef.so").is_file().then_some(folder)
}

/// Where the helper's cookies and cache go, so a sign-in lasts.
pub(crate) fn cache() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(base.join("cubby/web"))
}

impl WebView {
    /// Starts the helper; it shows nothing until told where to go
    /// ([`WebView::send`] with `ToWeb::Open`).
    pub(crate) fn new(cx: &mut Context<'_, WebView>) -> WebView {
        let mut view = WebView::idle();
        if let Err(why) = view.start(cx) {
            view.state = WebState::Failed(why.into());
        }
        view
    }

    /// A view with no helper behind it, and what it would be sent, for tests.
    #[cfg(all(test, feature = "ui-tests"))]
    pub(crate) fn for_test() -> (WebView, std::sync::mpsc::Receiver<ToWeb>) {
        let (out, sent) = std::sync::mpsc::channel();
        let mut view = WebView::idle();
        view.out = Some(out);
        (view, sent)
    }

    fn idle() -> WebView {
        WebView {
            state: WebState::Starting,
            page: PageInfo::default(),
            cursor: cubby_web::Cursor::Arrow,
            scroll: None,
            drawing: Drawing::default(),
            popup: Drawing::default(),
            popup_at: None,
            marked: None,
            composing: None,
            waiting_for: None,
            spent: Vec::new(),
            out: None,
            sent_size: None,
            asked: std::rc::Rc::default(),
            refresh: None,
            child: None,
            socket: None,
            stream: Arc::default(),
            _reading: None,
        }
    }

    fn start(&mut self, cx: &mut Context<'_, WebView>) -> Result<(), String> {
        let resources = chromium().ok_or("Chromium, which shows the store, isn't set up yet")?;
        let helper = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|folder| folder.join("cubby-web")))
            .filter(|helper| helper.is_file())
            .ok_or("cubby-web, which shows the store, isn't beside Cubby")?;
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .ok_or("XDG_RUNTIME_DIR isn't set")?
            .join("cubby");
        std::fs::create_dir_all(&runtime).map_err(|err| err.to_string())?;
        // One per view, so two at once (a shop reopened) don't share it.
        static VIEWS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let view = VIEWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let socket = runtime.join(format!("web-{}-{view}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).map_err(|err| err.to_string())?;
        self.socket = Some(socket.clone());
        let cache = cache().ok_or("neither XDG_CACHE_HOME nor HOME is set")?;
        // Through zypak, which gives Chromium its sandbox inside Cubby's
        // Flatpak (decision 0022).
        let mut command = std::process::Command::new("zypak-wrapper");
        command.arg(&helper);
        let child = command
            .arg("--socket")
            .arg(&socket)
            .arg("--cache")
            .arg(&cache)
            .arg("--resources")
            .arg(&resources)
            .args(std::env::var_os("CUBBY_WEB_SOFTWARE").map(|_| "--software"))
            // Workaround: on Wayland, Chromium (158) ignores the scale the
            // helper gives it off screen and draws at 1x, so on a 2x screen
            // the page filled a quarter of the view, and clicks missed what
            // they were over. On X11 it keeps to it. It has to be on the
            // command line: Chromium chooses before the helper's own code
            // runs. Can go once a page at 2x on Wayland comes at 2x.
            .args(std::env::var_os("DISPLAY").map(|_| "--ozone-platform=x11"))
            .env("LD_LIBRARY_PATH", &resources)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(log_file(&cache))
            .spawn()
            .map_err(|err| format!("couldn't start cubby-web: {err}"))?;
        self.child = Some(child);

        // Bounded: a stalled window holds the helper back rather than
        // piling up frames (and their descriptors).
        let (to_window, arrived) =
            async_channel::bounded::<(FromWeb, Option<std::os::fd::OwnedFd>)>(16);
        let (out, outgoing) = std::sync::mpsc::channel::<ToWeb>();
        self.out = Some(out);
        self.refresh = None;
        let kept_stream = self.stream.clone();
        std::thread::Builder::new()
            .name("web-socket".into())
            .spawn(move || {
                let Some(stream) = accept(&listener, &socket) else {
                    return;
                };
                drop(listener);
                let (Ok(mut writer), Ok(kept)) = (stream.try_clone(), stream.try_clone()) else {
                    return;
                };
                *kept_stream
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(kept);
                std::thread::spawn(move || {
                    for message in outgoing {
                        if writer.write_all(&encode(&message)).is_err() {
                            return;
                        }
                    }
                });
                let reader = stream;
                let mut decoder = FrameDecoder::new();
                let mut buffer = vec![0; 256 * 1024];
                // Descriptors arrive with the message that names them
                // (a GPU frame's), in order.
                let mut fds = std::collections::VecDeque::new();
                loop {
                    match cubby_web::receive_with_fds(&reader, &mut buffer) {
                        Ok((0, _)) | Err(_) => return,
                        Ok((read, received)) => {
                            decoder.push(&buffer[..read]);
                            fds.extend(received);
                        }
                    }
                    loop {
                        match decoder.next::<FromWeb>() {
                            Ok(Some(message)) => {
                                let fd = matches!(message, FromWeb::GpuFrame { .. })
                                    .then(|| fds.pop_front())
                                    .flatten();
                                if to_window.send_blocking((message, fd)).is_err() {
                                    return;
                                }
                            }
                            Ok(None) => break,
                            Err(_) => return,
                        }
                    }
                }
            })
            .map_err(|err| err.to_string())?;
        self._reading = Some(cx.spawn(async move |this, cx| {
            while let Ok((message, fd)) = arrived.recv().await {
                if this
                    .update(cx, |view, cx| view.arrived(message, fd, cx))
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |view, cx| {
                view.state = WebState::Failed("The store's browser stopped".into());
                cx.notify();
            });
        }));
        Ok(())
    }

    fn arrived(
        &mut self,
        message: FromWeb,
        fd: Option<std::os::fd::OwnedFd>,
        cx: &mut Context<'_, WebView>,
    ) {
        match message {
            FromWeb::GpuFrame {
                layer,
                width,
                height,
                stride,
                offset,
                modifier,
                key,
            } => {
                self.arrived_frame();
                if let Some(fd) = fd {
                    self.layer(layer).gpu_frame = Some(skaera::DmaBufFrame {
                        fd: Arc::new(fd),
                        key,
                        width,
                        height,
                        stride,
                        offset,
                        modifier,
                    });
                }
            }
            FromWeb::Launcher(url) => cx.emit(WebEvent::Launcher(url)),
            FromWeb::Frame {
                layer,
                width,
                height,
                patches,
            } => {
                self.arrived_frame();
                let drawing = self.layer(layer);
                drawing.picture.apply(width, height, &patches);
                drawing.changed = true;
            }
            FromWeb::Popup(at) => {
                self.popup_at = at;
                if at.is_none() {
                    self.popup.clear(&mut self.spent);
                }
            }
            // Text only, never more than the helper may send.
            FromWeb::Copied(text) => {
                if let Some(text) = cubby_web::clipboard_text(&text) {
                    cx.write_to_clipboard(skaera::ClipboardItem::new_string(text));
                }
            }
            FromWeb::Composing(at) => self.composing = at,
            FromWeb::SignInAnswer(text) => cx.emit(WebEvent::SignInAnswer(text)),
            FromWeb::Ready => self.state = WebState::Running,
            FromWeb::Page {
                url,
                title,
                loading,
                can_back,
                can_forward,
            } => {
                self.page = PageInfo {
                    url,
                    title,
                    loading,
                    can_back,
                    can_forward,
                };
            }
            FromWeb::Cursor(cursor) => self.cursor = cursor,
            FromWeb::Scroll {
                offset,
                content,
                view,
            } => self.scroll = Some((offset, content, view)),
            FromWeb::External(url) => cx.open_url(&url),
        }
        cx.notify();
    }

    /// The page's scrolling, for the overlay scrollbar, with the page's top
    /// in the window at `top`; `None` before it has said.
    pub(crate) fn scrolled(&self, top: f32) -> Option<WebScroll> {
        let (offset, content, view) = self.scroll?;
        Some(WebScroll {
            top,
            offset,
            content,
            view,
            width: self.sent_size.map_or(0, |(width, _, _)| width),
            asked: self.asked.clone(),
            out: self.out.clone()?,
        })
    }

    /// Sends `message` to the helper; nothing while it isn't running.
    pub(crate) fn send(&self, message: ToWeb) {
        if let Some(out) = &self.out {
            let _ = out.send(message);
        }
    }

    /// Tells the helper to draw as many frames a second as the window's
    /// display refreshes (`rate`, as Skaera has it), if that changed.
    pub(crate) fn follow_refresh(&mut self, rate: Option<f32>) {
        let Some(rate) = rate.map(|rate| rate.round() as u32) else {
            return;
        };
        if self.refresh != Some(rate) {
            self.refresh = Some(rate);
            self.send(ToWeb::FrameRate(rate));
        }
    }

    /// Tells the helper the view's size, if it changed.
    pub(crate) fn resize(&mut self, width: u32, height: u32, scale: f32) {
        let key = (width, height, (scale * 100.).round() as u32);
        if self.sent_size == Some(key) || width == 0 || height == 0 {
            return;
        }
        self.sent_size = Some(key);
        self.send(ToWeb::Resize {
            width,
            height,
            scale,
        });
    }

    /// The picture's size in pixels, to draw it at its own size while a
    /// resize waits for a new one.
    pub(crate) fn picture_size(&self) -> (u32, u32) {
        self.drawing.size()
    }

    /// The page's picture to draw, if there's one to show.
    pub(crate) fn drawn(&mut self) -> Option<Drawn> {
        if self.waiting_for.is_some() {
            return None;
        }
        self.drawing.drawn(&mut self.spent)
    }

    /// The popup's picture to draw over the page, and where, in the view's
    /// points, while one is open.
    pub(crate) fn popup_drawn(&mut self) -> Option<(cubby_web::Rect, Drawn)> {
        let at = self.popup_at.filter(|_| self.waiting_for.is_none())?;
        Some((at, self.popup.drawn(&mut self.spent)?))
    }

    fn layer(&mut self, layer: Layer) -> &mut Drawing {
        match layer {
            Layer::Page => &mut self.drawing,
            Layer::Popup => &mut self.popup,
        }
    }

    /// A frame came: if the page is now on the site switched to, it shows.
    fn arrived_frame(&mut self) {
        if self
            .waiting_for
            .as_ref()
            .is_some_and(|site| !self.page.url.is_empty() && site.allows(&self.page.url))
        {
            self.waiting_for = None;
        }
    }
}

/// The input method's text, passed to Chromium to compose in the page: the
/// text being composed is the view's only text, the page's own being
/// Chromium's.
impl skaera::EntityInputHandler for WebView {
    fn text_for_range(
        &mut self,
        range: std::ops::Range<usize>,
        adjusted_range: &mut Option<std::ops::Range<usize>>,
        _: &mut skaera::Window,
        _: &mut Context<'_, Self>,
    ) -> Option<String> {
        let units: Vec<u16> = self.marked.as_ref()?.encode_utf16().collect();
        let range = range.start.min(units.len())..range.end.min(units.len());
        *adjusted_range = Some(range.clone());
        Some(String::from_utf16_lossy(&units[range]))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut skaera::Window,
        _: &mut Context<'_, Self>,
    ) -> Option<skaera::UTF16Selection> {
        let end = self
            .marked
            .as_ref()
            .map_or(0, |marked| marked.encode_utf16().count());
        Some(skaera::UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _: &mut skaera::Window,
        _: &mut Context<'_, Self>,
    ) -> Option<std::ops::Range<usize>> {
        self.marked
            .as_ref()
            .map(|marked| 0..marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut skaera::Window, _: &mut Context<'_, Self>) {
        if self.marked.take().is_some() {
            self.send(ToWeb::FinishComposing);
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: &mut skaera::Window,
        _: &mut Context<'_, Self>,
    ) {
        let composing = self.marked.take().is_some();
        if !text.is_empty() {
            self.send(ToWeb::Commit(text.to_owned()));
        } else if composing {
            self.send(ToWeb::CancelComposing);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        selected: Option<std::ops::Range<usize>>,
        _: &mut skaera::Window,
        _: &mut Context<'_, Self>,
    ) {
        if text.is_empty() {
            if self.marked.take().is_some() {
                self.send(ToWeb::CancelComposing);
            }
            return;
        }
        let caret = selected.map_or_else(|| text.encode_utf16().count(), |range| range.end);
        self.marked = Some(text.to_owned());
        self.send(ToWeb::Compose {
            text: text.to_owned(),
            caret: caret as u32,
        });
    }

    fn bounds_for_range(
        &mut self,
        _: std::ops::Range<usize>,
        element_bounds: skaera::Bounds<skaera::Pixels>,
        _: &mut skaera::Window,
        _: &mut Context<'_, Self>,
    ) -> Option<skaera::Bounds<skaera::Pixels>> {
        let at = self.composing?;
        Some(skaera::Bounds::new(
            element_bounds.origin + skaera::point(skaera::px(at.x as f32), skaera::px(at.y as f32)),
            skaera::size(skaera::px(at.width as f32), skaera::px(at.height as f32)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: skaera::Point<skaera::Pixels>,
        _: &mut skaera::Window,
        _: &mut Context<'_, Self>,
    ) -> Option<usize> {
        None
    }
}

/// Chromium's own log, beside its cache.
fn log_file(cache: &Path) -> std::process::Stdio {
    let _ = std::fs::create_dir_all(cache);
    std::fs::File::create(cache.join("cubby-web.log"))
        .map(std::process::Stdio::from)
        .unwrap_or_else(|_| std::process::Stdio::null())
}

/// The store's page as the overlay scrollbar sees it: where it was last
/// reported scrolled, and the way to scroll it.
#[derive(Clone)]
pub(crate) struct WebScroll {
    /// The page's top in the window.
    pub(crate) top: f32,
    /// Scrolled this far, of `content`, with `view` showing, in points.
    pub(crate) offset: u32,
    pub(crate) content: u32,
    pub(crate) view: u32,
    /// The view's width, in points: the wheel is turned by its right edge.
    pub(crate) width: u32,
    /// Where the bar last scrolled the page to, and when ([`WebView`]'s).
    pub(crate) asked: std::rc::Rc<std::cell::Cell<Option<(f32, std::time::Instant)>>>,
    pub(crate) out: std::sync::mpsc::Sender<ToWeb>,
}

/// How long the bar's own word for where the page is outlasts the page's
/// reports, which come late while it's busy.
const ASKED_HOLDS: std::time::Duration = std::time::Duration::from_millis(400);

impl WebScroll {
    /// Where the bar last scrolled the page to, while that's recent.
    fn recently_asked(&self) -> Option<f32> {
        self.asked
            .get()
            .filter(|(_, at)| at.elapsed() < ASKED_HOLDS)
            .map(|(down, _)| down)
    }

    /// The wheel's turn that scrolls the page from `from` points down to
    /// `to`: the bar scrolls as the wheel does, which Chromium moves at once
    /// however busy the page, where setting its place waits on its script.
    fn wheel_between(&self, from: f32, to: f32) -> Option<ToWeb> {
        let dy = (from - to).round() as i32;
        (dy != 0).then(|| ToWeb::Wheel {
            x: self.width.saturating_sub(24) as i32,
            y: (self.view / 2) as i32,
            dx: 0,
            dy,
        })
    }
}

impl skaera::widgets::Scrolled for WebScroll {
    fn top(&self) -> f32 {
        self.top
    }
    fn viewport(&self) -> f32 {
        self.view as f32
    }
    fn range(&self) -> f32 {
        self.content.saturating_sub(self.view) as f32
    }
    fn offset(&self) -> f32 {
        // While dragged, where the drag put it: the thumb stays under the
        // pointer, not behind the page's late reports.
        -self.recently_asked().unwrap_or(self.offset as f32)
    }
    fn set_offset(&self, offset: f32) {
        let to = (-offset).clamp(0., self.range());
        let from = self.recently_asked().unwrap_or(self.offset as f32);
        self.asked.set(Some((to, std::time::Instant::now())));
        if let Some(wheel) = self.wheel_between(from, to) {
            let _ = self.out.send(wheel);
        }
    }
    fn reported(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_bar_scrolls_the_page_as_the_wheel_does_and_its_thumb_keeps_up() {
        use skaera::widgets::Scrolled;
        let (out, sent) = std::sync::mpsc::channel();
        let scroll = super::WebScroll {
            top: 0.,
            offset: 100,
            content: 5000,
            view: 1000,
            width: 1200,
            asked: std::rc::Rc::default(),
            out,
        };
        // Dragged down to 600, then on to 900 before the page says so.
        scroll.set_offset(-600.);
        scroll.set_offset(-900.);
        let turns: Vec<i32> = sent
            .try_iter()
            .map(|message| match message {
                cubby_web::ToWeb::Wheel { dy, .. } => dy,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(turns, [-500, -300], "each step goes on from the last");
        assert_eq!(scroll.offset(), -900., "the thumb is where it was dragged");
        // Never past the end.
        scroll.set_offset(-99_999.);
        assert_eq!(scroll.offset(), -4000.);
    }
}
