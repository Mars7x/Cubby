//! `cubby-web`: a service's shop site in Chromium (CEF), drawn off screen
//! for Cubby's window (decisions 0017, 0018).
//!
//! Started by the window with `--socket PATH --cache DIR --resources DIR`;
//! CEF starts the same program again for its own processes (renderer, GPU),
//! with `--type=…`, and those return at once. The browser process connects
//! to the window, then runs CEF's loop on this thread, between turns
//! handling what the window sent and handing frames to a writer thread.
//! When the window goes, the socket closes and the helper quits.
//!
//! Only the site's hosts open here, as the window's [`Site`] says; a link
//! elsewhere goes to the user's browser. The helper knows no service.
//!
//! In the page's renderer (a `--type=renderer` process of this program),
//! the helper gives each of the site's pages a function for its script to
//! report the page's scrolling, which reaches the helper as a CEF process
//! message ([`cubby_web::SCROLL_FUNCTION`]).

#![allow(unsafe_code)]

use cef::{args::Args, rc::Rc, *};
use cubby_web::{
    Button, Cursor as PageCursor, FrameDecoder, FromWeb, Key, KeyKind, Layer, Modifiers, Mouse,
    MouseKind, Popup, Rect as ViewRect, Site, ToWeb, encode, patches,
};
use std::cell::RefCell;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Run on each page the site loads, as it starts and again as it ends (it
/// runs once): hides the site's own parts that Cubby shows itself (the
/// site's `HIDING` style sheet) and Chromium's scrollbar (Cubby draws its
/// own), and reports the page's scrolling for it, through the function the
/// renderer gives the page (`SCROLLED`), with the helper's token. Off
/// screen, everything that moves costs a frame copied to the window: a
/// blurred bar along the top is drawn solid in the header's colour (`BAR`),
/// a background fixed to the window moves to a layer of its own, and a
/// decorative looping video stops on its first frame. A site that
/// moves between pages without loading keeps it working from one load.
const TRIM: &str = r#"(function () {
  if (window.__cubby) return; window.__cubby = true;
  var style = document.createElement('style');
  style.textContent = HIDING + ' html { scrollbar-width: none; } ::-webkit-scrollbar { display: none; }';
  // Chromium off screen has no desktop theme to take its selection colour
  // from, and draws selected text with none: a default, Cubby's accent.
  // Rules of the page's own come first (this one is the least specific).
  var selection = document.createElement('style');
  selection.textContent = ':where(html) ::selection { background-color: rgba(91, 154, 148, 0.45); }';
  (document.head || document.documentElement).prepend(selection);
  (document.head || document.documentElement).appendChild(style);
  // What scrolls: the document, unless the page scrolls an element of its
  // own (a panel filling the window), taken as the one last scrolled down
  // or up that's made to: a carousel moving sideways, or a tall box that
  // only clips, never is. Cubby's scrollbar follows it, and drags it.
  var scroller = null;
  var tops = new WeakMap();
  function root() { return document.scrollingElement || document.documentElement; }
  function scrolls(element) {
    return element && element.scrollHeight > element.clientHeight + 1
      && element.clientHeight > window.innerHeight / 2
      && /auto|scroll|overlay/.test(getComputedStyle(element).overflowY);
  }
  document.addEventListener('scroll', function (event) {
    var target = event.target;
    if (target === document || target === root()) { scroller = null; return; }
    if (!(target instanceof Element)) return;
    var was = tops.has(target) ? tops.get(target) : 0;
    tops.set(target, target.scrollTop);
    if (target.scrollTop !== was && scrolls(target)) scroller = target;
  }, { capture: true, passive: true });
  // Only when it changed: Cubby's scrollbar follows it. Read on the next
  // frame after a scroll or resize (once however many came), and a few
  // times a second for a page still growing: reading its size each frame
  // would make a heavy page lay itself out again sixty times a second.
  // The offset never reports past the end. Taken now, before the page's
  // scripts could wrap it (they can't replace it: it's read-only).
  var scrolled = window[SCROLLED];
  var last = '';
  function report() {
    if (scroller && !(scroller.isConnected && scrolls(scroller))) scroller = null;
    var element = scroller || root();
    var height = Math.round(element.scrollHeight);
    var view = Math.round(element.clientHeight);
    var top = Math.min(Math.round(element.scrollTop), Math.max(height - view, 0));
    var line = top + ' ' + height + ' ' + view;
    if (line !== last && scrolled) { last = line; scrolled(TOKEN, top, height, view); }
  }
  var asked = false;
  function soon() {
    if (asked) return;
    asked = true;
    requestAnimationFrame(function () { asked = false; report(); });
  }
  document.addEventListener('scroll', soon, { capture: true, passive: true });
  window.addEventListener('resize', soon, { passive: true });
  setInterval(report, 250);
  soon();
  // A bar along the top with a blur behind it: solid, by its class, so the
  // page's own redraws of it keep to it. Looked for as the page builds.
  var bar = BAR;
  var calmed = {};
  var calm = document.createElement('style');
  (document.head || document.documentElement).appendChild(calm);
  function bars() {
    if (!bar || !document.body) return;
    var all = document.body.getElementsByTagName('*');
    for (var i = 0; i < all.length; i++) {
      var element = all[i];
      var name = element.classList[0];
      if (!name || calmed[name]) continue;
      var filter = getComputedStyle(element).backdropFilter;
      if (!filter || filter === 'none') continue;
      var box = element.getBoundingClientRect();
      if (box.top > 200 || box.height > 160 || box.width < window.innerWidth / 2) continue;
      calmed[name] = true;
      calm.textContent += '.' + CSS.escape(name) + ' { backdrop-filter: none !important;'
        + ' background: ' + bar + ' !important; }';
    }
  }
  // A background fixed to the window (Steam's glow) has Chromium redraw
  // the page on its busy main thread at every step of a scroll, and stall
  // while the page builds: it moves to a layer fixed behind the page,
  // which looks the same and scrolls without waiting.
  var unfixed = document.createElement('style');
  (document.head || document.documentElement).appendChild(unfixed);
  function unfix() {
    var rules = '';
    [['html', document.documentElement], ['body', document.body]].forEach(function (pair) {
      if (!pair[1]) return;
      var look = getComputedStyle(pair[1]);
      if (look.backgroundAttachment.indexOf('fixed') < 0 || look.backgroundImage === 'none') return;
      rules += pair[0] + '::before { content: ""; position: fixed; inset: 0; z-index: -1;'
        + ' pointer-events: none; background-image: ' + look.backgroundImage + ';'
        + ' background-position: ' + look.backgroundPosition + ';'
        + ' background-size: ' + look.backgroundSize + ';'
        + ' background-repeat: ' + look.backgroundRepeat + '; } '
        + pair[0] + ' { background-image: none !important; }';
    });
    if (rules) unfixed.textContent = rules;
  }
  function settle() { unfix(); bars(); }
  [0, 500, 1500, 4000].forEach(function (wait) { setTimeout(settle, wait); });
  window.addEventListener('load', settle);
  window.addEventListener('resize', function () { setTimeout(bars, 200); });
  // A looping video with no controls is decoration: it shows its first
  // frame and stays.
  document.addEventListener('playing', function (event) {
    var video = event.target;
    if (video instanceof HTMLVideoElement && video.loop && !video.controls) video.pause();
  }, true);
})();"#;

/// The page script for `site`, reporting with `token`.
fn trim(site: &Site, token: &str) -> String {
    let bar = site.bar_colour.map_or_else(
        || "null".to_owned(),
        |colour| cubby_web::js_string(&format!("#{colour:06x}")),
    );
    // The site's own style sheet last: what it holds can't be taken for
    // another placeholder.
    TRIM.replacen(
        "SCROLLED",
        &cubby_web::js_string(cubby_web::SCROLL_FUNCTION),
        1,
    )
    .replacen("TOKEN", &cubby_web::js_string(token), 1)
    .replacen("BAR", &bar, 1)
    .replacen("HIDING", &cubby_web::js_string(&site.hiding()), 1)
}

/// A secret for this run of the helper, which the page's scroll reports
/// must carry: 128 bits from the system's random source.
fn token() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut random) = std::fs::File::open("/dev/urandom") {
        let _ = random.read_exact(&mut bytes);
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What wakes the helper's loop: the window, or Chromium asking to be
/// pumped (after this long).
enum Wake {
    Window(ToWeb),
    Pump(Duration),
    /// The window's connection closed: time to quit.
    Gone,
}

/// Where Chromium's pump requests go: they may come from any of its
/// threads.
static PUMP: std::sync::OnceLock<std::sync::Mutex<mpsc::Sender<Wake>>> = std::sync::OnceLock::new();

/// The view before the window says its size.
const START_SIZE: (u32, u32) = (1280, 800);

/// What the helper needs from its command line.
struct Options {
    socket: PathBuf,
    cache: PathBuf,
    resources: PathBuf,
    /// Pixels over the socket instead of GPU frames.
    software: bool,
}

fn options() -> Option<Options> {
    let mut socket = None;
    let mut cache = None;
    let mut resources = None;
    let mut software = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => socket = args.next().map(PathBuf::from),
            "--cache" => cache = args.next().map(PathBuf::from),
            "--resources" => resources = args.next().map(PathBuf::from),
            "--software" => software = true,
            _ => {}
        }
    }
    Some(Options {
        socket: socket?,
        cache: cache?,
        resources: resources?,
        software,
    })
}

/// What the page is showing, sent whole each time part of it changes.
#[derive(Default)]
struct PageState {
    url: String,
    title: String,
    loading: bool,
    can_back: bool,
    can_forward: bool,
}

/// What the handlers share, all on CEF's main thread.
struct Shared {
    /// The view's size in points, and pixels per point.
    size: (u32, u32),
    scale: f32,
    page: PageState,
    /// The site's rules, as the window last said.
    site: Site,
    /// The secret the page's scroll reports carry ([`token`]).
    token: String,
    /// The text selected on the page, as Chromium last said, for copying.
    selection: String,
    /// The popup showing over the page, if any.
    popup: Option<Popup>,
    /// The browser has closed: Chromium may shut down.
    closed: bool,
    out: mpsc::Sender<Outgoing>,
}

/// A message for the window, and a descriptor to go with it (a GPU frame's
/// buffer).
type Outgoing = (FromWeb, Option<std::os::fd::OwnedFd>);

type State = std::rc::Rc<RefCell<Shared>>;

impl Shared {
    fn send(&self, message: FromWeb) {
        let _ = self.out.send((message, None));
    }

    fn send_page(&self) {
        self.send(FromWeb::Page {
            url: self.page.url.clone(),
            title: self.page.title.clone(),
            loading: self.page.loading,
            can_back: self.page.can_back,
            can_forward: self.page.can_forward,
        });
    }
}

#[derive(Clone)]
struct Helper;

wrap_browser_process_handler! {
    struct ProcessHandlerBuilder { helper: Helper, }
    impl BrowserProcessHandler {
        // Chromium says when it next has work: the loop wakes then, instead
        // of on a fixed tick.
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            if let Some(pump) = PUMP.get() {
                let delay = Duration::from_millis(delay_ms.max(0) as u64);
                let _ = pump
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .send(Wake::Pump(delay));
            }
        }
    }
}

wrap_app! {
    struct AppBuilder { app: Helper, }
    impl App {
        fn browser_process_handler(&self) -> Option<cef::BrowserProcessHandler> {
            Some(ProcessHandlerBuilder::new(Helper))
        }

        fn render_process_handler(&self) -> Option<cef::RenderProcessHandler> {
            Some(RendererBuilder::new(Helper))
        }

        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&cef::CefStringUtf16>,
            command_line: Option<&mut cef::CommandLine>,
        ) {
            let Some(command_line) = command_line else { return };
            command_line.append_switch(Some(&"no-startup-window".into()));
            command_line.append_switch(Some(&"noerrdialogs".into()));
            // Cubby draws the page's scrollbar; Chromium's never shows, not
            // even before the page's script runs.
            command_line.append_switch(Some(&"hide-scrollbars".into()));
            // Cubby glides the wheel as its own lists do; Chromium's own
            // smoothing on top made the two fight.
            command_line.append_switch(Some(&"disable-smooth-scrolling".into()));
            // Pages drawn on the GPU, not only put together there: a store's
            // heavy pages (banners, carousels) scroll without waiting on the
            // processor.
            command_line.append_switch(Some(&"enable-gpu-rasterization".into()));
            command_line.append_switch(Some(&"enable-zero-copy".into()));
            // What a store's view needs none of: Chrome's own updates and
            // background requests, translation, casting.
            command_line.append_switch(Some(&"disable-background-networking".into()));
            command_line.append_switch(Some(&"disable-component-update".into()));
            command_line.append_switch(Some(
                &"disable-features=Translate,MediaRouter,OptimizationHints,AutofillServerCommunication"
                    .into(),
            ));
        }
    }
}

thread_local! {
    /// In a renderer: each browser's token, as the helper made it
    /// ([`cubby_web::TOKEN_KEY`]), by the browser's identifier.
    static TOKENS: RefCell<std::collections::HashMap<i32, String>> = RefCell::default();
}

wrap_render_process_handler! {
    struct RendererBuilder { helper: Helper, }
    impl RenderProcessHandler {
        fn on_browser_created(
            &self,
            browser: Option<&mut Browser>,
            extra_info: Option<&mut DictionaryValue>,
        ) {
            let (Some(browser), Some(extra_info)) = (browser, extra_info) else { return };
            let token = CefString::from(&extra_info.string(Some(&cubby_web::TOKEN_KEY.into())))
                .to_string();
            if !token.is_empty() {
                TOKENS.with(|tokens| tokens.borrow_mut().insert(browser.identifier(), token));
            }
        }

        fn on_browser_destroyed(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                TOKENS.with(|tokens| tokens.borrow_mut().remove(&browser.identifier()));
            }
        }

        // Each new page of the main frame gets the function its script
        // reports scrolling by: read-only, so the page can't swap it for
        // one of its own and catch the token.
        fn on_context_created(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            let (Some(browser), Some(frame), Some(context)) = (browser, frame, context) else {
                return;
            };
            if frame.is_main() != 1 {
                return;
            }
            let Some(token) = TOKENS.with(|tokens| tokens.borrow().get(&browser.identifier()).cloned())
            else {
                return;
            };
            let name = CefString::from(cubby_web::SCROLL_FUNCTION);
            let mut handler = ScrollReporter::new(token);
            let (Some(global), Some(mut function)) = (
                context.global(),
                v8_value_create_function(Some(&name), Some(&mut handler)),
            ) else {
                return;
            };
            let attributes = sys::cef_v8_propertyattribute_t::V8_PROPERTY_ATTRIBUTE_READONLY
                | sys::cef_v8_propertyattribute_t::V8_PROPERTY_ATTRIBUTE_DONTENUM
                | sys::cef_v8_propertyattribute_t::V8_PROPERTY_ATTRIBUTE_DONTDELETE;
            global.set_value_bykey(Some(&name), Some(&mut function), attributes.into());
        }
    }
}

wrap_v8_handler! {
    struct ScrollReporter { token: String, }
    impl V8Handler {
        // `__cubbyScrolled(token, offset, content, view)`: with the right
        // token, from the main frame, sent on to the helper.
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> ::std::os::raw::c_int {
            let Some([Some(token), numbers @ ..]) = arguments else { return 1 };
            if token.is_string() != 1
                || CefString::from(&token.string_value()).to_string() != self.token
                || numbers.len() != 3
            {
                return 1;
            }
            let Some(frame) = v8_context_get_current_context()
                .and_then(|context| context.frame())
                .filter(|frame| frame.is_main() == 1)
            else {
                return 1;
            };
            let Some(mut message) =
                process_message_create(Some(&cubby_web::SCROLL_MESSAGE.into()))
            else {
                return 1;
            };
            let Some(list) = message.argument_list() else { return 1 };
            for (index, number) in numbers.iter().enumerate() {
                let value = match number {
                    Some(number) if number.is_int() == 1 => f64::from(number.int_value()),
                    Some(number) if number.is_double() == 1 => number.double_value(),
                    _ => return 1,
                };
                list.set_int(index, value.round().clamp(0., f64::from(i32::MAX)) as i32);
            }
            frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            1
        }
    }
}

#[derive(Clone)]
struct Handlers {
    state: State,
}

wrap_render_handler! {
    struct RenderHandlerBuilder { handlers: Handlers, }
    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                let (width, height) = self.handlers.state.borrow().size;
                rect.width = width.max(1) as _;
                rect.height = height.max(1) as _;
            }
        }

        fn screen_info(
            &self,
            _browser: Option<&mut Browser>,
            screen_info: Option<&mut ScreenInfo>,
        ) -> ::std::os::raw::c_int {
            let Some(screen_info) = screen_info else { return 0 };
            screen_info.device_scale_factor = self.handlers.state.borrow().scale;
            1
        }

        // A popup (a `<select>`'s list) opens or closes. Off screen,
        // Chromium draws it apart (`PaintElementType::POPUP`), for the
        // window to show over the page.
        fn on_popup_show(&self, browser: Option<&mut Browser>, show: ::std::os::raw::c_int) {
            if show == 1 {
                return;
            }
            let mut state = self.handlers.state.borrow_mut();
            state.popup = None;
            state.send(FromWeb::Popup(None));
            drop(state);
            // The page beneath is drawn whole again, as `cefclient` does.
            if let Some(host) = browser.and_then(|browser| browser.host()) {
                host.invalidate(PaintElementType::VIEW);
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            let Some(rect) = rect else { return };
            let mut state = self.handlers.state.borrow_mut();
            let placed = ViewRect {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
            };
            let popup = Popup::new(placed, state.size);
            state.popup = Some(popup);
            state.send(FromWeb::Popup(Some(popup.shown)));
        }

        // What's selected, kept for copying: Chromium off screen has no
        // clipboard of the desktop's (`ozone-platform=headless`). A
        // password field's selection comes empty.
        fn on_text_selection_changed(
            &self,
            _browser: Option<&mut Browser>,
            selected_text: Option<&CefString>,
            _selected_range: Option<&Range>,
        ) {
            self.handlers.state.borrow_mut().selection =
                selected_text.map(ToString::to_string).unwrap_or_default();
        }

        // Where the input method's text being composed is, for the window
        // to put its candidates beside.
        fn on_ime_composition_range_changed(
            &self,
            _browser: Option<&mut Browser>,
            _selected_range: Option<&Range>,
            character_bounds: Option<&[Rect]>,
        ) {
            let first = character_bounds.and_then(|bounds| bounds.first()).map(|rect| ViewRect {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
            });
            self.handlers.state.borrow().send(FromWeb::Composing(first));
        }

        fn on_accelerated_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            info: Option<&AcceleratedPaintInfo>,
        ) {
            use std::os::fd::BorrowedFd;
            let Some(info) = info else { return };
            let Some(layer) = layer(type_) else { return };
            if info.plane_count != 1 || info.planes[0].fd < 0 {
                return;
            }
            let plane = &info.planes[0];
            // SAFETY: CEF's descriptor is open for this call; it's
            // duplicated before the call ends.
            let borrowed = unsafe { BorrowedFd::borrow_raw(plane.fd) };
            let Ok(fd) = borrowed.try_clone_to_owned() else { return };
            let key = cubby_web::buffer_key(borrowed);
            let message = FromWeb::GpuFrame {
                layer,
                width: info.extra.coded_size.width.max(0) as u32,
                height: info.extra.coded_size.height.max(0) as u32,
                stride: plane.stride,
                offset: plane.offset as u32,
                modifier: info.modifier,
                key,
            };
            let _ = self.handlers.state.borrow().out.send((message, Some(fd)));
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: ::std::os::raw::c_int,
            height: ::std::os::raw::c_int,
        ) {
            let Some(layer) = layer(type_) else { return };
            if buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            let (width, height) = (width as u32, height as u32);
            // SAFETY: CEF hands a BGRA buffer of `width * height` pixels,
            // valid for this call.
            let picture = unsafe {
                std::slice::from_raw_parts(buffer, width as usize * height as usize * 4)
            };
            let rects: Vec<(u32, u32, u32, u32)> = match dirty_rects {
                Some(rects) if !rects.is_empty() => rects
                    .iter()
                    .map(|rect| {
                        let x = (rect.x.max(0) as u32).min(width);
                        let y = (rect.y.max(0) as u32).min(height);
                        (
                            x,
                            y,
                            (rect.width.max(0) as u32).min(width - x),
                            (rect.height.max(0) as u32).min(height - y),
                        )
                    })
                    .collect(),
                _ => vec![(0, 0, width, height)],
            };
            let state = self.handlers.state.borrow();
            for rect in rects {
                for patch in patches(picture, width, rect) {
                    state.send(FromWeb::Frame {
                        layer,
                        width,
                        height,
                        patches: vec![patch],
                    });
                }
            }
        }
    }
}

wrap_display_handler! {
    struct DisplayHandlerBuilder { handlers: Handlers, }
    impl DisplayHandler {
        fn on_address_change(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            if frame.is_some_and(|frame| frame.is_main() == 1) {
                let mut state = self.handlers.state.borrow_mut();
                state.page.url = url.map(ToString::to_string).unwrap_or_default();
                state.send_page();
            }
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            let mut state = self.handlers.state.borrow_mut();
            state.page.title = title.map(ToString::to_string).unwrap_or_default();
            state.send_page();
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: ::std::os::raw::c_ulong,
            type_: CursorType,
            _custom_cursor_info: Option<&CursorInfo>,
        ) -> ::std::os::raw::c_int {
            use sys::cef_cursor_type_t::*;
            let cursor = match type_.as_ref() {
                CT_HAND => PageCursor::Hand,
                CT_IBEAM => PageCursor::Text,
                CT_GRAB => PageCursor::Grab,
                CT_GRABBING => PageCursor::Grabbing,
                CT_EASTRESIZE | CT_WESTRESIZE | CT_EASTWESTRESIZE | CT_COLUMNRESIZE => PageCursor::Horizontal,
                CT_NORTHRESIZE | CT_SOUTHRESIZE | CT_NORTHSOUTHRESIZE | CT_ROWRESIZE => PageCursor::Vertical,
                CT_NORTHWESTRESIZE | CT_SOUTHEASTRESIZE | CT_NORTHWESTSOUTHEASTRESIZE => PageCursor::NorthWestSouthEast,
                CT_NORTHEASTRESIZE | CT_SOUTHWESTRESIZE | CT_NORTHEASTSOUTHWESTRESIZE => PageCursor::NorthEastSouthWest,
                _ => PageCursor::Arrow,
            };
            self.handlers.state.borrow().send(FromWeb::Cursor(cursor));
            1
        }
    }
}

wrap_load_handler! {
    struct LoadHandlerBuilder { handlers: Handlers, }
    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: ::std::os::raw::c_int,
            can_go_back: ::std::os::raw::c_int,
            can_go_forward: ::std::os::raw::c_int,
        ) {
            let host = browser.and_then(|browser| browser.host());
            let mut state = self.handlers.state.borrow_mut();
            // Only within the shop shown (`step_in_site`).
            let within = |step: i32| {
                host.as_ref()
                    .is_some_and(|host| step_in_site(host, &state.site, step))
            };
            let (can_back, can_forward) =
                (can_go_back == 1 && within(-1), can_go_forward == 1 && within(1));
            state.page.loading = is_loading == 1;
            state.page.can_back = can_back;
            state.page.can_forward = can_forward;
            state.send_page();
        }

        // A new document: the last page's scrolling no longer holds (the
        // window hides its scrollbar until this one reports), and the
        // script starts now, so it reports from the first frame rather
        // than once everything has loaded.
        fn on_load_start(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            let Some(frame) = frame.filter(|frame| frame.is_main() == 1) else { return };
            self.handlers.state.borrow().send(FromWeb::Scroll { offset: 0, content: 0, view: 0 });
            let script = {
                let state = self.handlers.state.borrow();
                trim(&state.site, &state.token)
            };
            frame.execute_java_script(Some(&script.as_str().into()), None, 0);
        }

        fn on_load_end(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: ::std::os::raw::c_int,
        ) {
            let Some(frame) = frame.filter(|frame| frame.is_main() == 1) else { return };
            // The page the service's sign-in ends on: its text, read by
            // Chromium rather than a script of the page's, goes to the
            // window, which signs in with it.
            let url = CefString::from(&frame.url()).to_string();
            if self.handlers.state.borrow().site.is_sign_in_answer(&url) {
                let mut visitor = AnswerVisitor::new(self.handlers.clone());
                frame.text(Some(&mut visitor));
                return;
            }
            let script = {
                let state = self.handlers.state.borrow();
                trim(&state.site, &state.token)
            };
            frame.execute_java_script(Some(&script.as_str().into()), None, 0);
        }
    }
}

wrap_life_span_handler! {
    struct LifeSpanHandlerBuilder { handlers: Handlers, }
    impl LifeSpanHandler {
        // A new window: the site's own pages open in place, anything else in the
        // user's browser. No popups are made.
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let url = target_url.map(ToString::to_string).unwrap_or_default();
            let site = self.handlers.state.borrow().site.clone();
            if site.is_launcher_link(&url) {
                if user_gesture == 0 || !frame.as_ref().is_some_and(|frame| frame.is_main() == 1) {
                    return 1;
                }
                self.handlers.state.borrow().send(FromWeb::Launcher(url));
                return 1;
            }
            if site.allows(&url) {
                if let Some(frame) = browser.and_then(|browser| browser.main_frame()) {
                    frame.load_url(Some(&url.as_str().into()));
                }
            } else {
                self.handlers.state.borrow().send(FromWeb::External(url));
            }
            1
        }

        // The browser is gone, its cookies handed to the cookie store:
        // Chromium can be flushed and shut down.
        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            self.handlers.state.borrow_mut().closed = true;
        }
    }
}

wrap_string_visitor! {
    struct AnswerVisitor { handlers: Handlers, }
    impl CefStringVisitor {
        fn visit(&self, string: Option<&CefString>) {
            let text = string.map(ToString::to_string).unwrap_or_default();
            if let Some(text) = cubby_web::clipboard_text(&text) {
                self.handlers.state.borrow().send(FromWeb::SignInAnswer(text));
            }
        }
    }
}

wrap_navigation_entry_visitor! {
    struct History { entries: std::rc::Rc<RefCell<Vec<(i32, String, bool)>>>, }
    impl NavigationEntryVisitor {
        fn visit(
            &self,
            entry: Option<&mut NavigationEntry>,
            current: ::std::os::raw::c_int,
            index: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            if let Some(entry) = entry {
                let url = CefString::from(&entry.url()).to_string();
                self.entries.borrow_mut().push((index, url, current == 1));
            }
            1
        }
    }
}

/// Whether the page `step` back (-1) or forward (1) in `host`'s history is
/// one of `site`'s. One view shows every shop, so its history runs from one
/// shop's pages into another's: Back and Forward keep to the shop shown,
/// or the window would show one shop's page as another's.
fn step_in_site(host: &BrowserHost, site: &cubby_web::Site, step: i32) -> bool {
    let entries = std::rc::Rc::new(RefCell::new(Vec::new()));
    let mut visitor = History::new(entries.clone());
    host.navigation_entries(Some(&mut visitor), 0);
    let entries = entries.borrow();
    let Some(&(current, _, _)) = entries.iter().find(|(_, _, current)| *current) else {
        return false;
    };
    entries
        .iter()
        .find(|(index, _, _)| *index == current + step)
        .is_some_and(|(_, url, _)| site.allows(url))
}

wrap_completion_callback! {
    struct Flushed { done: std::rc::Rc<std::cell::Cell<bool>>, }
    impl CompletionCallback {
        fn on_complete(&self) {
            self.done.set(true);
        }
    }
}

wrap_cookie_visitor! {
    struct ForgetCookies { hosts: Vec<String>, }
    impl CookieVisitor {
        // Each of the browser's cookies in turn: those of the hosts go.
        fn visit(
            &self,
            cookie: Option<&Cookie>,
            _count: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
            delete_cookie: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let domain = cookie.map(|cookie| cookie.domain.to_string()).unwrap_or_default();
            let domain = domain.trim_start_matches('.');
            let of_hosts = self.hosts.iter().any(|host| {
                domain == host || domain.ends_with(&format!(".{host}"))
            });
            if of_hosts && let Some(delete) = delete_cookie {
                *delete = 1;
            }
            1
        }
    }
}

wrap_request_handler! {
    struct RequestHandlerBuilder { handlers: Handlers, }
    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let url = request
                .map(|request| CefString::from(&request.url()).to_string())
                .unwrap_or_default();
            // The page asking the service's launcher to install or play:
            // Cubby does.
            let site = self.handlers.state.borrow().site.clone();
            if site.is_launcher_link(&url) {
                if user_gesture == 0 || !frame.as_ref().is_some_and(|frame| frame.is_main() == 1) {
                    return 1;
                }
                self.handlers.state.borrow().send(FromWeb::Launcher(url));
                if let (Some(frame), Some(script)) = (frame, &site.handed_off) {
                    frame.execute_java_script(Some(&script.as_str().into()), None, 0);
                }
                return 1;
            }
            let main = frame.is_some_and(|frame| frame.is_main() == 1);
            if main && !site.allows(&url) {
                self.handlers.state.borrow().send(FromWeb::External(url));
                return 1;
            }
            0
        }
    }
}

wrap_client! {
    struct ClientBuilder {
        handlers: Handlers,
        render: RenderHandler,
        display: DisplayHandler,
        load: LoadHandler,
        life_span: LifeSpanHandler,
        request: RequestHandler,
    }
    impl Client {
        fn render_handler(&self) -> Option<cef::RenderHandler> {
            Some(self.render.clone())
        }
        fn display_handler(&self) -> Option<cef::DisplayHandler> {
            Some(self.display.clone())
        }
        fn load_handler(&self) -> Option<cef::LoadHandler> {
            Some(self.load.clone())
        }
        fn life_span_handler(&self) -> Option<cef::LifeSpanHandler> {
            Some(self.life_span.clone())
        }
        fn request_handler(&self) -> Option<cef::RequestHandler> {
            Some(self.request.clone())
        }

        // The page's scroll report, from its renderer (`ScrollReporter`):
        // the main frame's only.
        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let Some(message) = message else { return 0 };
            if CefString::from(&message.name()).to_string() != cubby_web::SCROLL_MESSAGE {
                return 0;
            }
            if !frame.is_some_and(|frame| frame.is_main() == 1) {
                return 1;
            }
            let Some(list) = message.argument_list().filter(|list| list.size() == 3) else {
                return 1;
            };
            let number = |index| list.int(index).max(0) as u32;
            self.handlers.state.borrow().send(FromWeb::Scroll {
                offset: number(0),
                content: number(1),
                view: number(2),
            });
            1
        }
    }
}

/// Which picture a paint is of; none for another kind.
fn layer(type_: PaintElementType) -> Option<Layer> {
    match type_ {
        PaintElementType::VIEW => Some(Layer::Page),
        PaintElementType::POPUP => Some(Layer::Popup),
        _ => None,
    }
}

fn flags(modifiers: Modifiers) -> u32 {
    let mut flags = 0;
    if modifiers.shift {
        flags |= sys::cef_event_flags_t::EVENTFLAG_SHIFT_DOWN.0;
    }
    if modifiers.control {
        flags |= sys::cef_event_flags_t::EVENTFLAG_CONTROL_DOWN.0;
    }
    if modifiers.alt {
        flags |= sys::cef_event_flags_t::EVENTFLAG_ALT_DOWN.0;
    }
    if modifiers.meta {
        flags |= sys::cef_event_flags_t::EVENTFLAG_COMMAND_DOWN.0;
    }
    flags
}

/// The point (`x`, `y`) of the view as Chromium sees it: on a popup moved
/// to show inside the view, where Chromium has it.
fn placed(popup: Option<Popup>, x: i32, y: i32) -> (i32, i32) {
    popup.map_or((x, y), |popup| popup.to_placed(x, y))
}

fn mouse(host: &BrowserHost, mouse: Mouse, popup: Option<Popup>) {
    let (x, y) = placed(popup, mouse.x, mouse.y);
    let event = MouseEvent {
        x,
        y,
        modifiers: flags(mouse.modifiers),
    };
    let button = MouseButtonType::from(match mouse.button {
        Button::Left => sys::cef_mouse_button_type_t::MBT_LEFT,
        Button::Middle => sys::cef_mouse_button_type_t::MBT_MIDDLE,
        Button::Right => sys::cef_mouse_button_type_t::MBT_RIGHT,
    });
    match mouse.kind {
        MouseKind::Move => host.send_mouse_move_event(Some(&event), 0),
        MouseKind::Leave => host.send_mouse_move_event(Some(&event), 1),
        MouseKind::Down => {
            host.send_mouse_click_event(Some(&event), button, 0, i32::from(mouse.clicks.max(1)))
        }
        MouseKind::Up => {
            host.send_mouse_click_event(Some(&event), button, 1, i32::from(mouse.clicks.max(1)))
        }
    }
}

/// A key, as CEF's `cefclient` sends one on Linux: down (`RAWKEYDOWN`) and
/// then the text it types (`CHAR`), or up; each with the key's Windows code,
/// which Chromium handles keys by, and its X keycode, which it tells the
/// page the key by.
fn key(host: &BrowserHost, key: &Key) {
    if key.code == 0 && key.text.is_empty() {
        return;
    }
    let first = key.text.encode_utf16().next().unwrap_or(0);
    let mut event = KeyEvent {
        modifiers: flags(key.modifiers),
        windows_key_code: i32::from(key.code),
        native_key_code: key.native as i32,
        character: first,
        unmodified_character: first,
        ..Default::default()
    };
    match key.kind {
        KeyKind::Down => {
            if key.code != 0 {
                event.type_ = KeyEventType::from(sys::cef_key_event_type_t::KEYEVENT_RAWKEYDOWN);
                host.send_key_event(Some(&event));
            }
            for unit in key.text.encode_utf16() {
                event.type_ = KeyEventType::from(sys::cef_key_event_type_t::KEYEVENT_CHAR);
                // Text from no key Chromium knows (an input method's one
                // character) goes by the character itself.
                if key.code == 0 {
                    event.windows_key_code = i32::from(unit);
                }
                event.character = unit;
                event.unmodified_character = unit;
                host.send_key_event(Some(&event));
            }
        }
        KeyKind::Up => {
            event.type_ = KeyEventType::from(sys::cef_key_event_type_t::KEYEVENT_KEYUP);
            host.send_key_event(Some(&event));
        }
    }
}

/// No range: where text goes in, the selection is replaced
/// (`CefRange::InvalidRange`).
const NO_RANGE: Range = Range {
    from: u32::MAX,
    to: u32::MAX,
};

/// Lets Chromium run for at most `limit`, or until `done` says so.
fn pump_until(limit: Duration, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() && began.elapsed() < limit {
        do_message_loop_work();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn main() -> std::process::ExitCode {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let Some(command_line) = args.as_cmd_line() else {
        return 1.into();
    };
    let browser_process = command_line.has_switch(Some(&CefString::from("type"))) != 1;
    let mut app = AppBuilder::new(Helper);
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if !browser_process {
        return (code.max(0) as u8).into();
    }
    let Some(options) = options() else {
        eprintln!("cubby-web: started by Cubby’s window, with --socket, --cache and --resources");
        return 2.into();
    };
    let stream = match UnixStream::connect(&options.socket) {
        Ok(stream) => stream,
        Err(err) => {
            eprintln!("cubby-web: couldn’t reach the window: {err}");
            return 1.into();
        }
    };

    // Frames and page news go out on a thread of their own.
    let (out, outgoing) = mpsc::channel::<Outgoing>();
    let writer = match stream.try_clone() {
        Ok(writer) => writer,
        Err(err) => {
            eprintln!("cubby-web: {err}");
            return 1.into();
        }
    };
    std::thread::spawn(move || {
        use std::os::fd::AsFd;
        for (message, fd) in outgoing {
            let fd = fd.as_ref().map(|fd| fd.as_fd());
            if cubby_web::send_with_fd(&writer, &encode(&message), fd).is_err() {
                return;
            }
        }
    });
    // What the window sends arrives on another.
    let (incoming, from_window) = mpsc::channel::<Wake>();
    let _ = PUMP.set(std::sync::Mutex::new(incoming.clone()));
    let mut reader = stream;
    std::thread::spawn(move || {
        let mut decoder = FrameDecoder::new();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match reader.read(&mut buffer) {
                // The window's gone: say so, since the pump holds a sender
                // too, so the channel alone never closes.
                Ok(0) | Err(_) => {
                    let _ = incoming.send(Wake::Gone);
                    return;
                }
                Ok(read) => decoder.push(&buffer[..read]),
            }
            while let Ok(Some(message)) = decoder.next::<ToWeb>() {
                if incoming.send(Wake::Window(message)).is_err() {
                    return;
                }
            }
        }
    });

    let resources = options.resources.to_string_lossy().into_owned();
    let settings = Settings {
        windowless_rendering_enabled: true as _,
        external_message_pump: true as _,
        // Chromium's sandbox comes from zypak, inside Cubby's Flatpak
        // (decision 0022).
        no_sandbox: false as _,
        root_cache_path: CefString::from(options.cache.to_string_lossy().as_ref()),
        resources_dir_path: CefString::from(resources.as_str()),
        locales_dir_path: CefString::from(format!("{resources}/locales").as_str()),
        persist_session_cookies: true as _,
        ..Default::default()
    };
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    ) != 1
    {
        eprintln!("cubby-web: Chromium didn’t start");
        return 1.into();
    }
    let state: State = std::rc::Rc::new(RefCell::new(Shared {
        size: START_SIZE,
        scale: 1.,
        page: PageState::default(),
        site: Site::default(),
        token: token(),
        selection: String::new(),
        popup: None,
        closed: false,
        out: out.clone(),
    }));
    let _ = out.send((FromWeb::Ready, None));

    let handlers = Handlers {
        state: state.clone(),
    };
    let mut client = ClientBuilder::new(
        handlers.clone(),
        RenderHandlerBuilder::new(handlers.clone()),
        DisplayHandlerBuilder::new(handlers.clone()),
        LoadHandlerBuilder::new(handlers.clone()),
        LifeSpanHandlerBuilder::new(handlers.clone()),
        RequestHandlerBuilder::new(handlers),
    );
    let mut browser: Option<cef::Browser> = None;
    let mut hidden = false;
    // Pumped when Chromium asks, and at least once a frame while shown (as
    // CEF advises); the window's messages are taken the moment they come.
    let mut frame_rate: u32 = 60;
    let mut next_pump = Some(Instant::now());
    let mut last_pump = Instant::now();
    'run: loop {
        let fallback = Duration::from_millis(if hidden {
            100
        } else {
            u64::from(1000 / frame_rate.max(1))
        });
        let due = next_pump
            .unwrap_or(last_pump + fallback)
            .min(last_pump + fallback);
        let wait = due.saturating_duration_since(Instant::now());
        let first = match from_window.recv_timeout(wait) {
            Ok(wake) => Some(wake),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break 'run,
        };
        let mut pending: Vec<Wake> = first.into_iter().collect();
        loop {
            match from_window.try_recv() {
                Ok(wake) => pending.push(wake),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break 'run,
            }
        }
        for wake in pending {
            let message = match wake {
                Wake::Pump(delay) => {
                    let at = Instant::now() + delay;
                    next_pump = Some(next_pump.map_or(at, |due| due.min(at)));
                    continue;
                }
                Wake::Window(message) => message,
                Wake::Gone => break 'run,
            };
            let host = browser.as_ref().and_then(|browser| browser.host());
            match message {
                ToWeb::Open { url, site } => {
                    state.borrow_mut().site = site;
                    match &browser {
                        Some(browser) => {
                            if let Some(frame) = browser.main_frame() {
                                frame.load_url(Some(&url.as_str().into()));
                            }
                        }
                        None => {
                            // Drawn on the GPU and handed over as dma-bufs, unless
                            // asked not to (the window falls back to pixels).
                            let window_info = WindowInfo {
                                windowless_rendering_enabled: true as _,
                                shared_texture_enabled: (!options.software) as _,
                                ..Default::default()
                            };
                            let browser_settings = BrowserSettings {
                                windowless_frame_rate: frame_rate as i32,
                                ..Default::default()
                            };
                            // The token goes to each of its renderers, for
                            // the page's scroll reports.
                            let mut extra_info = dictionary_value_create();
                            if let Some(extra_info) = &extra_info {
                                extra_info.set_string(
                                    Some(&cubby_web::TOKEN_KEY.into()),
                                    Some(&state.borrow().token.as_str().into()),
                                );
                            }
                            browser = browser_host_create_browser_sync(
                                Some(&window_info),
                                Some(&mut client),
                                Some(&url.as_str().into()),
                                Some(&browser_settings),
                                extra_info.as_mut(),
                                None,
                            );
                        }
                    }
                }
                ToWeb::Resize {
                    width,
                    height,
                    scale,
                } => {
                    let changed_scale = {
                        let mut state = state.borrow_mut();
                        let changed = (state.scale - scale).abs() > f32::EPSILON;
                        state.size = (width.max(1), height.max(1));
                        state.scale = scale;
                        changed
                    };
                    if let Some(host) = host {
                        if changed_scale {
                            host.notify_screen_info_changed();
                        }
                        host.was_resized();
                    }
                }
                ToWeb::Mouse(event) => {
                    if let Some(host) = host {
                        mouse(&host, event, state.borrow().popup);
                    }
                }
                ToWeb::Wheel { x, y, dx, dy } => {
                    if let Some(host) = host {
                        let (x, y) = placed(state.borrow().popup, x, y);
                        let event = MouseEvent { x, y, modifiers: 0 };
                        host.send_mouse_wheel_event(Some(&event), dx, dy);
                    }
                }
                ToWeb::Key(event) => {
                    if let Some(host) = host {
                        key(&host, &event);
                    }
                }
                ToWeb::Focus(focused) => {
                    if let Some(host) = host {
                        host.set_focus(i32::from(focused));
                    }
                }
                ToWeb::Back => {
                    if let (Some(browser), Some(host)) = (&browser, &host)
                        && step_in_site(host, &state.borrow().site, -1)
                    {
                        browser.go_back();
                    }
                }
                ToWeb::Forward => {
                    if let (Some(browser), Some(host)) = (&browser, &host)
                        && step_in_site(host, &state.borrow().site, 1)
                    {
                        browser.go_forward();
                    }
                }
                ToWeb::Reload => {
                    if let Some(browser) = &browser {
                        browser.reload();
                    }
                }
                ToWeb::SetCookies(cookies) => {
                    // The browser's own cookie store, where its pages'
                    // cookies are: kept with them, and sent with requests to
                    // their sites.
                    if let Some(manager) = cookie_manager_get_global_manager(None) {
                        for cookie in &cookies {
                            let set = Cookie {
                                name: cookie.name.as_str().into(),
                                value: cookie.value.as_str().into(),
                                path: "/".into(),
                                secure: cookie.secure as _,
                                httponly: cookie.secure as _,
                                ..Default::default()
                            };
                            manager.set_cookie(Some(&cookie.url.as_str().into()), Some(&set), None);
                        }
                    }
                }
                ToWeb::ForgetCookies(hosts) => {
                    if let Some(manager) = cookie_manager_get_global_manager(None) {
                        let mut visitor = ForgetCookies::new(hosts);
                        manager.visit_all_cookies(Some(&mut visitor));
                    }
                }
                ToWeb::FrameRate(rate) => {
                    frame_rate = rate.clamp(30, 240);
                    if let Some(host) = host {
                        host.set_windowless_frame_rate(frame_rate as i32);
                    }
                }
                // Chromium off screen has no clipboard of the desktop's
                // (`ozone-platform=headless`): the selection goes to the
                // window, which puts it there, and Chromium copies or cuts it
                // too (a cut takes it from the page; the page hears of
                // either). This can go if the helper ever draws through a
                // display connection of its own, which has the clipboard.
                ToWeb::Copy { cut } => {
                    let selection = state.borrow().selection.clone();
                    if let Some(text) = cubby_web::clipboard_text(&selection) {
                        state.borrow().send(FromWeb::Copied(text));
                    }
                    if let Some(frame) =
                        browser.as_ref().and_then(|browser| browser.focused_frame())
                    {
                        if cut {
                            frame.cut();
                        } else {
                            frame.copy();
                        }
                    }
                }
                // The desktop's clipboard, from the window, typed in where
                // the caret is, in place of what's selected. The page sees
                // typing, not a `paste` event: a field that splits a pasted
                // code across boxes takes it as typed. Goes with copying,
                // above.
                ToWeb::Paste(text) => {
                    if let (Some(host), Some(text)) = (host, cubby_web::clipboard_text(&text)) {
                        host.ime_commit_text(Some(&text.as_str().into()), Some(&NO_RANGE), 0);
                    }
                }
                ToWeb::Compose { text, caret } => {
                    if let Some(host) = host {
                        let caret = Range {
                            from: caret,
                            to: caret,
                        };
                        host.ime_set_composition(
                            Some(&text.as_str().into()),
                            None,
                            Some(&NO_RANGE),
                            Some(&caret),
                        );
                    }
                }
                ToWeb::Commit(text) => {
                    if let Some(host) = host {
                        host.ime_commit_text(Some(&text.as_str().into()), Some(&NO_RANGE), 0);
                    }
                }
                ToWeb::FinishComposing => {
                    if let Some(host) = host {
                        host.ime_finish_composing_text(0);
                    }
                }
                ToWeb::CancelComposing => {
                    if let Some(host) = host {
                        host.ime_cancel_composition();
                    }
                }
                ToWeb::Visible(visible) => {
                    hidden = !visible;
                    if let Some(host) = host {
                        host.was_hidden(i32::from(hidden));
                    }
                }
            }
        }
        let now = Instant::now();
        if next_pump.is_none_or(|due| due <= now) || now >= last_pump + fallback {
            next_pump = None;
            last_pump = now;
            do_message_loop_work();
        }
    }
    // Closed in Chromium's own time: done when it says the browser is gone,
    // then the cookie store written out, so a sign-in is kept. Each wait is
    // capped, well within the time the window gives before it kills the
    // helper (`CLOSE_WITHIN`, 3 s).
    if let Some(host) = browser.as_ref().and_then(|browser| browser.host()) {
        host.close_browser(1);
        pump_until(Duration::from_millis(1500), || state.borrow().closed);
    }
    drop(browser);
    if let Some(manager) = cookie_manager_get_global_manager(None) {
        let done = std::rc::Rc::new(std::cell::Cell::new(false));
        let mut flushed = Flushed::new(done.clone());
        if manager.flush_store(Some(&mut flushed)) == 1 {
            pump_until(Duration::from_millis(1000), || done.get());
        }
    }
    shutdown();
    std::process::ExitCode::SUCCESS
}
