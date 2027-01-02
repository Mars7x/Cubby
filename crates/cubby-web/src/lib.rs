//! The shop's web view (decisions 0017, 0018): the messages between
//! Cubby's window and `cubby-web`, the helper that runs a service's shop
//! site in Chromium (CEF) off screen. The window says which site and its
//! rules ([`Site`]); the helper knows no service.
//!
//! The window starts the helper with the path of a socket it listens on;
//! the helper connects and says [`FromWeb::Ready`]. Frames come as patches:
//! each changed rectangle's pixels (BGRA, premultiplied, as CEF paints
//! them), split into bands small enough for one message, so a still page
//! costs nothing and a scroll costs what changed. The window keeps the
//! whole picture and patches it. Input goes the other way, in the view's
//! own points.
//!
//! This library is plain Rust; only the helper binary (feature `engine`)
//! links CEF, so Cubby's own build compiles no C++.

use serde::{Deserialize, Serialize};

pub mod keys;

pub use cubby_proto::{DecodeError, FrameDecoder, MAX_FRAME_LEN, encode};

/// The rules for the site the view shows: where it may go, what of its
/// pages to hide, and which of its links are for the service's launcher.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    /// The hosts that open in the view (each with its subdomains); links to
    /// any other go to the user's browser.
    pub hosts: Vec<String>,
    /// The scheme the site's pages ask the service's launcher by: such
    /// links come to the window ([`FromWeb::Launcher`]).
    pub launcher_scheme: Option<String>,
    /// CSS selectors for parts of its pages to hide.
    pub hidden: Vec<String>,
    /// A script run on the page after the window took a launcher link.
    pub handed_off: Option<String>,
    /// The colour the window's header is in beside the page (`0xRRGGBB`):
    /// a see-through, blurred bar along the page's top is drawn solid in
    /// it, to meet the header exactly and spare the blur's cost.
    #[serde(default)]
    pub bar_colour: Option<u32>,
    /// Where the service's sign-in ends: a page loading at an address
    /// starting with this has its text read and sent to the window
    /// ([`FromWeb::SignInAnswer`]).
    #[serde(default)]
    pub sign_in_answer: Option<String>,
    /// Other sites the service's sign-in goes through ("Sign in with
    /// Google"): they open in the view too, so the sign-in comes back to it.
    #[serde(default)]
    pub sign_in_hosts: Vec<String>,
}

impl Site {
    /// Whether `url` opens in the view: one of the site's hosts or its
    /// sign-in's, or a page of no host (`about:blank`, `data:`); never `mailto:`.
    pub fn allows(&self, url: &str) -> bool {
        let Some(rest) = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
        else {
            return !url.starts_with("mailto:");
        };
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = host.rsplit_once(':').map_or(host, |(host, _)| host);
        self.hosts
            .iter()
            .chain(&self.sign_in_hosts)
            .any(|domain| host == domain || host.ends_with(&format!(".{domain}")))
    }

    /// Whether `url` is the page the service's sign-in ends on.
    pub fn is_sign_in_answer(&self, url: &str) -> bool {
        self.sign_in_answer
            .as_deref()
            .is_some_and(|answer| !answer.is_empty() && url.starts_with(answer))
    }

    /// Whether `url` is a link for the service's launcher.
    pub fn is_launcher_link(&self, url: &str) -> bool {
        self.launcher_scheme
            .as_deref()
            .is_some_and(|scheme| url.starts_with(scheme))
    }

    /// The style sheet that hides the site's own parts, if any.
    pub fn hiding(&self) -> String {
        if self.hidden.is_empty() {
            String::new()
        } else {
            format!("{} {{ display: none !important; }}", self.hidden.join(", "))
        }
    }
}

/// `text` as a JavaScript string literal.
pub fn js_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '<' => out.push_str("\\x3c"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// The most pixel bytes one patch carries; a bigger change is sent as
/// several bands.
pub const PATCH_BYTES: usize = 8 * 1024 * 1024;

/// What the window tells the helper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToWeb {
    /// Load this address, keeping to the site's rules from now on.
    Open {
        /// The address.
        url: String,
        /// The site it's on.
        site: Site,
    },
    /// The view's size in points, and how many pixels make a point.
    Resize {
        /// Width in points.
        width: u32,
        /// Height in points.
        height: u32,
        /// Pixels per point.
        scale: f32,
    },
    /// The pointer moved, was pressed or released, or left the view.
    Mouse(Mouse),
    /// The wheel or touchpad scrolled, by this many points.
    Wheel {
        /// Where the pointer is.
        x: i32,
        /// Where the pointer is.
        y: i32,
        /// Sideways.
        dx: i32,
        /// Down is negative, as CEF takes it.
        dy: i32,
    },
    /// A key went down or up, or typed text.
    Key(Key),
    /// The view has the keyboard, or lost it.
    Focus(bool),
    /// Back in the page's history.
    Back,
    /// Forward in the page's history.
    Forward,
    /// Load the page again.
    Reload,
    /// The view is shown or hidden; a hidden one paints nothing.
    Visible(bool),
    /// Copy what's selected (or cut it): the helper sends it back
    /// ([`FromWeb::Copied`]) for the desktop's clipboard.
    Copy {
        /// Cut rather than copy: the selection goes from the page.
        cut: bool,
    },
    /// Paste this text, from the desktop's clipboard, where the page's
    /// caret is (at most [`MAX_CLIPBOARD`] bytes).
    Paste(String),
    /// The input method's text being composed, not yet typed, and where
    /// in it the caret is (in UTF-16 units).
    Compose {
        /// The text so far.
        text: String,
        /// The caret, in it.
        caret: u32,
    },
    /// The input method typed this, ending any composing.
    Commit(String),
    /// The input method's composing ends, keeping what it has.
    FinishComposing,
    /// The input method's composing ends, its text gone.
    CancelComposing,
    /// Draw this many frames a second at most: the display's refresh rate,
    /// as the compositor gives it to the window.
    FrameRate(u32),
    /// Keep these cookies (a service's sign-in for its shop), before the
    /// page that needs them is opened.
    SetCookies(Vec<Cookie>),
    /// Forget every cookie of these hosts and their subdomains: the
    /// service's sign-in to its shop, once signed out of it.
    ForgetCookies(Vec<String>),
}

/// A cookie for a site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cookie {
    /// The site it's for (`https://store.steampowered.com`): it's kept for
    /// that host alone.
    pub url: String,
    /// Its name.
    pub name: String,
    /// Its value.
    pub value: String,
    /// Sent over HTTPS only, and hidden from the page's scripts.
    pub secure: bool,
}

/// A pointer event, in the view's points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Mouse {
    /// What happened.
    pub kind: MouseKind,
    /// Where.
    pub x: i32,
    /// Where.
    pub y: i32,
    /// Which button, for presses and releases.
    pub button: Button,
    /// 1 for a click, 2 for a double click.
    pub clicks: u8,
    /// Shift, Control, Alt, Super held.
    pub modifiers: Modifiers,
}

/// What a pointer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseKind {
    /// Moved.
    Move,
    /// A button went down.
    Down,
    /// A button came up.
    Up,
    /// Left the view.
    Leave,
}

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Button {
    /// The primary button.
    Left,
    /// The wheel.
    Middle,
    /// The secondary button.
    Right,
}

/// Modifier keys held.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Control.
    pub control: bool,
    /// Alt.
    pub alt: bool,
    /// Super (the Windows key), which Chromium calls Meta.
    pub meta: bool,
}

/// A key event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Down or up.
    pub kind: KeyKind,
    /// The key's Windows virtual key code, which Chromium keys its handling
    /// on everywhere; 0 for a key it has none for ([`keys::codes`]).
    pub code: u16,
    /// The key's X keycode, from which Chromium on Linux tells the
    /// page which key it was (`KeyboardEvent.code`); 0 if unknown.
    pub native: u32,
    /// The text it types as it goes down, if any ([`keys::typed`]).
    pub text: String,
    /// Shift, Control, Alt, Super held.
    pub modifiers: Modifiers,
}

/// What a key did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyKind {
    /// Pressed.
    Down,
    /// Released.
    Up,
}

/// A rectangle of the view, in points.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    /// Its left edge.
    pub x: i32,
    /// Its top edge.
    pub y: i32,
    /// Its width.
    pub width: i32,
    /// Its height.
    pub height: i32,
}

impl Rect {
    /// Whether the point (`x`, `y`) is in it.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// Which of the page's pictures a frame is of: the page, or a popup over
/// it (a `<select>`'s list), which Chromium off screen draws apart and
/// leaves to its host to show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layer {
    /// The page.
    #[default]
    Page,
    /// The popup over it.
    Popup,
}

/// Where a popup shows, as Chromium places it and as the view shows it:
/// moved inside the view where it would stick out, as CEF's own
/// `cefclient` does, since the view is all there is of the screen. This
/// can go if Chromium is ever told the real screen and the view's place on
/// it (`GetScreenInfo`, `GetScreenPoint`), and the window can draw past the
/// view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Popup {
    /// Where Chromium has it, in the view's points.
    pub placed: Rect,
    /// Where it shows, inside the view.
    pub shown: Rect,
}

impl Popup {
    /// A popup Chromium placed at `placed`, in a view this many points
    /// across and down.
    pub fn new(placed: Rect, (width, height): (u32, u32)) -> Popup {
        let (width, height) = (width as i32, height as i32);
        let mut shown = placed;
        shown.x = shown.x.min(width - shown.width).max(0);
        shown.y = shown.y.min(height - shown.height).max(0);
        Popup { placed, shown }
    }

    /// A point of the view as Chromium sees it: over the popup as shown,
    /// where it is on the popup as placed.
    pub fn to_placed(&self, x: i32, y: i32) -> (i32, i32) {
        if self.shown.contains(x, y) {
            (
                x + self.placed.x - self.shown.x,
                y + self.placed.y - self.shown.y,
            )
        } else {
            (x, y)
        }
    }
}

/// The most text the clipboard carries between the window and the page,
/// in bytes: well under a message's limit.
pub const MAX_CLIPBOARD: usize = 1024 * 1024;

/// `text` fit for the clipboard between window and page: none if empty,
/// cut to [`MAX_CLIPBOARD`] bytes (at a character), without NULs, which
/// no text field takes.
pub fn clipboard_text(text: &str) -> Option<String> {
    let mut end = text.len().min(MAX_CLIPBOARD);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let text: String = text[..end].chars().filter(|c| *c != '\0').collect();
    (!text.is_empty()).then_some(text)
}

/// The native function the helper gives each of the site's pages, in the
/// main frame only, for its script to report the page's scrolling:
/// `__cubbyScrolled(token, offset, content, view)`. It does nothing without
/// the helper's token, which only the helper's own script holds, so the
/// page's scripts can't move Cubby's scrollbar.
pub const SCROLL_FUNCTION: &str = "__cubbyScrolled";

/// The message the page's renderer sends the helper with a scroll report:
/// three integers, offset, content and view.
pub const SCROLL_MESSAGE: &str = "cubby-scroll";

/// Where the helper's token goes to each renderer, in what it's told of
/// the browser when made.
pub const TOKEN_KEY: &str = "cubby-token";

/// What the helper tells the window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FromWeb {
    /// It's connected and running.
    Ready,
    /// The picture changed: these rectangles, of a picture this many pixels
    /// across and down. A size different from before starts a new picture.
    Frame {
        /// The page's, or its popup's.
        layer: Layer,
        /// The picture's width in pixels.
        width: u32,
        /// Its height in pixels.
        height: u32,
        /// What changed.
        patches: Vec<Patch>,
    },
    /// Where the page is, and whether it's loading.
    Page {
        /// Its address.
        url: String,
        /// Its title.
        title: String,
        /// Still loading.
        loading: bool,
        /// Back has somewhere to go.
        can_back: bool,
        /// Forward has somewhere to go.
        can_forward: bool,
    },
    /// The pointer's shape over the page.
    Cursor(Cursor),
    /// A link left the store: open it in the user's browser.
    External(String),
    /// A new picture, drawn on the GPU: a dma-buf, sent with this message
    /// (SCM_RIGHTS), one BGRA plane laid out by a DRM format modifier.
    GpuFrame {
        /// The page's, or its popup's.
        layer: Layer,
        /// Its size in pixels.
        width: u32,
        /// Its size in pixels.
        height: u32,
        /// Bytes a row.
        stride: u32,
        /// Where the plane starts.
        offset: u32,
        /// Its DRM format modifier.
        modifier: u64,
        /// The buffer's identity (its inode): Chromium cycles a few.
        key: u64,
    },
    /// The page asked the service's own launcher to do something, by the
    /// site's launcher scheme: install or play a game, say.
    Launcher(String),
    /// How far the page is scrolled, how tall it is, and how much of it
    /// shows, in points: for the window's own scrollbar.
    Scroll {
        /// Scrolled down this far.
        offset: u32,
        /// The page's whole height.
        content: u32,
        /// The view's height.
        view: u32,
    },
    /// A popup (a `<select>`'s list) shows here over the page, in the
    /// view's points, or none does.
    Popup(Option<Rect>),
    /// What was selected, copied or cut: for the desktop's clipboard.
    Copied(String),
    /// Where the input method's text being composed is on the page, for
    /// its list of candidates to show beside; none while not composing.
    Composing(Option<Rect>),
    /// The text of the page the service's sign-in ended on
    /// ([`Site::sign_in_answer`]), read by Chromium, not the page's
    /// scripts: the code that signs the account in.
    SignInAnswer(String),
}

/// A rectangle of new pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Patch {
    /// Where, in pixels.
    pub x: u32,
    /// Where, in pixels.
    pub y: u32,
    /// How wide.
    pub width: u32,
    /// How tall.
    pub height: u32,
    /// The pixels, BGRA, row by row, `width * 4` bytes each.
    pub pixels: Vec<u8>,
}

/// Pointer shapes a page asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cursor {
    /// The arrow.
    Arrow,
    /// A link.
    Hand,
    /// Text.
    Text,
    /// A draggable item at rest.
    Grab,
    /// A drag in progress.
    Grabbing,
    /// East-west resize.
    Horizontal,
    /// North-south resize.
    Vertical,
    /// Top-left to bottom-right resize.
    NorthWestSouthEast,
    /// Top-right to bottom-left resize.
    NorthEastSouthWest,
}

/// Sends `bytes` on `socket`, with `fd` alongside if given (the receiver
/// gets its own copy of it).
pub fn send_with_fd(
    socket: &std::os::unix::net::UnixStream,
    bytes: &[u8],
    fd: Option<std::os::fd::BorrowedFd<'_>>,
) -> std::io::Result<()> {
    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
    use std::io::{IoSlice, Write};
    let Some(fd) = fd else {
        let mut socket = socket;
        return socket.write_all(bytes);
    };
    let fds = [fd];
    let mut space = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    control.push(SendAncillaryMessage::ScmRights(&fds));
    // The descriptor goes with the first part; the rest follows plainly.
    let sent = sendmsg(
        socket,
        &[IoSlice::new(bytes)],
        &mut control,
        SendFlags::NOSIGNAL,
    )?;
    let mut socket = socket;
    socket.write_all(&bytes[sent..])
}

/// Reads what's there into `buffer`, and any descriptors sent with it.
pub fn receive_with_fds(
    socket: &std::os::unix::net::UnixStream,
    buffer: &mut [u8],
) -> std::io::Result<(usize, Vec<std::os::fd::OwnedFd>)> {
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
    use std::io::IoSliceMut;
    let mut space = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(8))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let read = recvmsg(
        socket,
        &mut [IoSliceMut::new(buffer)],
        &mut control,
        RecvFlags::CMSG_CLOEXEC,
    )?;
    let mut fds = Vec::new();
    for message in control.drain() {
        if let RecvAncillaryMessage::ScmRights(received) = message {
            fds.extend(received);
        }
    }
    Ok((read.bytes, fds))
}

/// A buffer's identity, for [`FromWeb::GpuFrame::key`]: its inode.
pub fn buffer_key(fd: std::os::fd::BorrowedFd<'_>) -> u64 {
    rustix::fs::fstat(fd).map_or(0, |stat| stat.st_ino)
}

/// Cuts the rectangle (`x`, `y`, `width`, `height`) of a `stride`-pixel-wide
/// BGRA picture into patches of at most [`PATCH_BYTES`] each.
pub fn patches(
    picture: &[u8],
    stride: u32,
    (x, y, width, height): (u32, u32, u32, u32),
) -> Vec<Patch> {
    let row = width as usize * 4;
    if row == 0 || height == 0 {
        return Vec::new();
    }
    let rows_per_patch = (PATCH_BYTES / row).max(1) as u32;
    let mut out = Vec::new();
    let mut top = y;
    while top < y + height {
        let rows = rows_per_patch.min(y + height - top);
        let mut pixels = Vec::with_capacity(row * rows as usize);
        for line in top..top + rows {
            let start = (line as usize * stride as usize + x as usize) * 4;
            match picture.get(start..start + row) {
                Some(bytes) => pixels.extend_from_slice(bytes),
                None => return out,
            }
        }
        out.push(Patch {
            x,
            y: top,
            width,
            height: rows,
            pixels,
        });
        top += rows;
    }
    out
}

/// A whole picture the window keeps, patched as frames come.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picture {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// BGRA, row by row.
    pub pixels: Vec<u8>,
}

impl Picture {
    /// Applies a frame: a new size starts over, cleared.
    pub fn apply(&mut self, width: u32, height: u32, patches: &[Patch]) {
        if (width, height) != (self.width, self.height) {
            *self = Picture {
                width,
                height,
                pixels: vec![0; width as usize * height as usize * 4],
            };
        }
        for patch in patches {
            let row = patch.width as usize * 4;
            for line in 0..patch.height {
                let (Some(to_y), true) = (
                    Some(patch.y + line).filter(|y| *y < height),
                    patch.x + patch.width <= width,
                ) else {
                    continue;
                };
                let start = (to_y as usize * width as usize + patch.x as usize) * 4;
                let from = line as usize * row;
                if let (Some(to), Some(from)) = (
                    self.pixels.get_mut(start..start + row),
                    patch.pixels.get(from..from + row),
                ) {
                    to.copy_from_slice(from);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_goes_as_patches_and_comes_back_whole() {
        // A 4×3 picture whose pixels count up.
        let source: Vec<u8> = (0..4 * 3 * 4).map(|n| n as u8).collect();
        let sent = patches(&source, 4, (1, 1, 2, 2));
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].pixels.len(), 2 * 2 * 4);
        let mut kept = Picture::default();
        kept.apply(4, 3, &patches(&source, 4, (0, 0, 4, 3)));
        assert_eq!(kept.pixels, source);
        // A new size starts over.
        kept.apply(2, 2, &[]);
        assert_eq!(kept.pixels, vec![0; 16]);
    }

    #[test]
    fn a_big_change_is_split_into_bands() {
        let width = 2048u32;
        let height = 2048u32;
        let source = vec![7u8; (width * height * 4) as usize];
        let sent = patches(&source, width, (0, 0, width, height));
        assert!(sent.len() > 1);
        assert!(sent.iter().all(|patch| patch.pixels.len() <= PATCH_BYTES));
        assert_eq!(sent.iter().map(|patch| patch.height).sum::<u32>(), height);
        // Each band fits in one message.
        assert!(
            encode(&FromWeb::Frame {
                layer: Layer::Page,
                width,
                height,
                patches: vec![sent[0].clone()],
            })
            .len()
                <= MAX_FRAME_LEN + 4
        );
    }
}

#[cfg(test)]
mod site_tests {
    use super::Site;

    #[test]
    fn only_the_sites_hosts_open_in_the_view() {
        let site = Site {
            hosts: vec!["epicgames.com".into()],
            launcher_scheme: Some("com.epicgames.launcher:".into()),
            ..Site::default()
        };
        assert!(site.allows("https://store.epicgames.com/en-US/p/fortnite"));
        assert!(site.allows("https://epicgames.com"));
        assert!(!site.allows("https://example.com/epicgames.com"));
        assert!(!site.allows("https://notepicgames.com/"));
        assert!(site.allows("about:blank"));
        assert!(!site.allows("mailto:a@b"));
        assert!(site.is_launcher_link("com.epicgames.launcher://apps/x"));
        assert!(!site.is_launcher_link("https://store.epicgames.com/"));
        assert!(!Site::default().is_launcher_link("com.epicgames.launcher://apps/x"));
        let site = Site {
            sign_in_answer: Some("https://www.epicgames.com/id/api/redirect".into()),
            ..site
        };
        assert!(site.is_sign_in_answer(
            "https://www.epicgames.com/id/api/redirect?clientId=x&responseType=code"
        ));
        assert!(!site.is_sign_in_answer("https://www.epicgames.com/id/login"));
        assert!(!Site::default().is_sign_in_answer("https://www.epicgames.com/"));
        // Sign-in through another site opens in the view too.
        assert!(!site.allows("https://accounts.google.com/o/oauth2"));
        let site = Site {
            sign_in_hosts: vec!["accounts.google.com".into()],
            ..site
        };
        assert!(site.allows("https://accounts.google.com/o/oauth2"));
        assert!(!site.allows("https://google.com/"));
    }

    #[test]
    fn text_goes_into_scripts_as_a_string() {
        assert_eq!(
            super::js_string("a'b\\c\n</style>"),
            "'a\\'b\\\\c\\n\\x3c/style>'"
        );
    }
}

#[cfg(test)]
mod fd_tests {
    #[test]
    fn a_descriptor_goes_with_its_message() {
        use std::os::fd::AsFd;
        let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
        let file = tempfile_like();
        super::send_with_fd(&a, b"hello", Some(file.as_fd())).unwrap();
        let mut buffer = [0u8; 16];
        let (read, fds) = super::receive_with_fds(&b, &mut buffer).unwrap();
        assert_eq!(&buffer[..read], b"hello");
        assert_eq!(fds.len(), 1);
        assert_eq!(
            super::buffer_key(fds[0].as_fd()),
            super::buffer_key(file.as_fd())
        );
    }

    fn tempfile_like() -> std::fs::File {
        std::fs::File::open("/proc/self/exe").unwrap()
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;

    #[test]
    fn clipboard_text_is_capped_at_a_character_and_never_empty() {
        assert_eq!(clipboard_text(""), None);
        assert_eq!(clipboard_text("\0"), None);
        assert_eq!(clipboard_text("a\0b").as_deref(), Some("ab"));
        let long = "é".repeat(MAX_CLIPBOARD);
        let cut = clipboard_text(&long).unwrap();
        assert!(cut.len() <= MAX_CLIPBOARD);
        assert!(cut.chars().all(|c| c == 'é'));
    }

    #[test]
    fn clipboard_messages_fit_in_one_frame_and_come_back() {
        let text = clipboard_text(&"x".repeat(MAX_CLIPBOARD * 2)).unwrap();
        for message in [ToWeb::Paste(text.clone()), ToWeb::Copy { cut: true }] {
            let frame = encode(&message);
            assert!(frame.len() <= MAX_FRAME_LEN + 4);
            let mut decoder = FrameDecoder::new();
            decoder.push(&frame);
            assert_eq!(decoder.next::<ToWeb>().unwrap(), Some(message));
        }
        let frame = encode(&FromWeb::Copied(text.clone()));
        let mut decoder = FrameDecoder::new();
        decoder.push(&frame);
        assert_eq!(
            decoder.next::<FromWeb>().unwrap(),
            Some(FromWeb::Copied(text))
        );
    }

    #[test]
    fn a_popup_sticking_out_of_the_view_shows_inside_it_and_takes_clicks_there() {
        let placed = Rect {
            x: 700,
            y: 500,
            width: 200,
            height: 300,
        };
        let popup = Popup::new(placed, (800, 600));
        assert_eq!(
            popup.shown,
            Rect {
                x: 600,
                y: 300,
                ..placed
            }
        );
        // A click on the shown popup lands on the placed one.
        assert_eq!(popup.to_placed(610, 310), (710, 510));
        // Elsewhere, as it is.
        assert_eq!(popup.to_placed(10, 10), (10, 10));
        // One inside the view stays put.
        let inside = Popup::new(
            Rect {
                x: 10,
                y: 20,
                width: 50,
                height: 50,
            },
            (800, 600),
        );
        assert_eq!(inside.shown, inside.placed);
    }
}
