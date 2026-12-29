//! Key art, read once in the background: the picture, ready for Skaera, so a
//! game's page shows it without decoding or uploading it on the UI thread
//! again; its shape, so the page shows all of it; and its colours, which
//! tint the page and its sidebar (docs/design.md).
//!
//! The page's colour under the sidebar has the sidebar's panel mixed in
//! here rather than drawn over it as a second layer: two layers each
//! smoothed at the window's rounded corner let the one beneath show through
//! there, as a light ring. Both are dithered on their way to 8 bits by half
//! a level at most, so their slow gradients don't step into bands.

use super::art_colours::{GameColours, panel};
use image::RgbaImage;
use skaera::widgets::preferences::CONTENT_MAX;
use skaera::{App, RenderImage, Window};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// How wide the art is sampled for its colours, in pixels: small enough
/// that its blur is cheap and leaves only colour.
const SAMPLE_WIDTH: u32 = 48;
/// The sample's blur, in its own pixels.
const SAMPLE_BLUR: f32 = 3.;
/// How wide the page's colour is made: about as wide as the page draws it,
/// so its dither stays a pixel fine rather than stretching into visible
/// grain.
const AMBIENT_WIDTH: u32 = 1280;

/// A piece of key art, read.
pub(crate) struct Art {
    /// The picture, as Skaera draws it: `None` while only the colours are
    /// known ([`Art::tinted`]).
    pub(crate) picture: Option<Arc<RenderImage>>,
    /// The page's own colour from the art ([`GameColours`]), deepening toward
    /// the foot, to fill the window...
    pub(crate) ambient: Arc<RenderImage>,
    /// ...and the same with the sidebar's panel over it, drawn behind the
    /// sidebar.
    pub(crate) panel: Arc<RenderImage>,
    /// The page's colours, worked out from the art (option K).
    pub(crate) colours: GameColours,
    /// The picture softly blurred, the page's colour washed over it most on
    /// the left, for a banner with text over its left side (the download
    /// card, option DD). One layer, so its rounded edge shows no ring. Comes
    /// with the picture.
    pub(crate) banner: Option<Arc<RenderImage>>,
    /// Its width over its height, known with the picture.
    pub(crate) aspect: Option<f32>,
}

impl Art {
    /// The art before its picture is read, from the colours its card in the
    /// library already has ([`known_colours`]): its game's page opens in
    /// them, rather than turning to them once a large picture is read.
    pub(crate) fn tinted(colours: GameColours, light: bool) -> Art {
        let size = (AMBIENT_WIDTH, AMBIENT_WIDTH * 9 / 16);
        let (ambient, panel) = ambient(&colours, light, size);
        Art {
            picture: None,
            ambient: render(ambient),
            panel: render(panel),
            colours,
            banner: None,
            aspect: None,
        }
    }

    /// Reads the picture at `path`, with its ambient copy for the light
    /// palette or the dark, for a display of `scale` pixels per point;
    /// `None` if it can't be read. Slow: run it in the background.
    ///
    /// The picture is kept no wider than the game page ever draws it (the
    /// content column's widest, [`CONTENT_MAX`], in this display's pixels):
    /// a 1920-pixel picture drawn at most 920 wide held four times the
    /// pixels that reach the screen. Shrunk here with a good filter, it
    /// looks the same, or sharper than the GPU shrinking it each frame.
    pub(crate) fn read(path: &Path, light: bool, scale: f32) -> Option<Art> {
        let picture = decode(path)?;
        let (width, height) = picture.dimensions();
        if width == 0 || height == 0 {
            return None;
        }
        let widest = (CONTENT_MAX * scale.max(1.)).ceil() as u32;
        let sample = sample(&picture);
        let size = (AMBIENT_WIDTH, (AMBIENT_WIDTH * height / width).max(1));
        let colours = colours_of_sample(&sample, light);
        let (ambient, panel) = ambient(&colours, light, size);
        let banner = banner(&picture, light);
        let picture = if width > widest {
            let fitted = (widest * height / width).max(1);
            image::imageops::resize(
                &picture,
                widest,
                fitted,
                image::imageops::FilterType::CatmullRom,
            )
        } else {
            picture
        };
        Some(Art {
            ambient: render(ambient),
            panel: render(panel),
            colours,
            banner: Some(render(banner)),
            picture: Some(render(picture)),
            aspect: Some(width as f32 / height as f32),
        })
    }
}

/// `picture` shrunk to [`SAMPLE_WIDTH`] across and blurred: only its
/// colours are left.
fn sample(picture: &RgbaImage) -> RgbaImage {
    let (width, height) = picture.dimensions();
    let sample_height = (SAMPLE_WIDTH * height / width.max(1)).max(1);
    let sample = image::imageops::resize(
        picture,
        SAMPLE_WIDTH,
        sample_height,
        image::imageops::FilterType::Triangle,
    );
    image::imageops::blur(&sample, SAMPLE_BLUR)
}

/// A game's colours from its art's sample ([`sample`]).
fn colours_of_sample(sample: &RgbaImage, light: bool) -> GameColours {
    GameColours::of(
        sample
            .pixels()
            .map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]]),
        light,
    )
}

/// How large the art is decoded for its colours alone: a few times the
/// sample's width, so shrinking it to the sample still averages well.
const COLOURS_DECODE: u32 = 4 * SAMPLE_WIDTH;

/// The colours of the art at `path` ([`GameColours`]), as its game's page
/// works them out, read at a small size: for the library's cards, which
/// need the colours and not the picture. `None` if it can't be read. Slow:
/// run it in the background.
pub(crate) fn colours(path: &Path, light: bool) -> Option<GameColours> {
    let bytes = std::fs::read(path).ok()?;
    let target = skaera::DecodeTarget::Fit {
        width: COLOURS_DECODE,
        height: COLOURS_DECODE,
        cover: true,
    };
    let decoded = skaera::decode_image(&bytes, target).ok()?;
    let picture = decoded.frames.into_iter().next()?.into_buffer();
    if picture.width() == 0 || picture.height() == 0 {
        return None;
    }
    // Skaera's frames are BGRA; the colours are worked out in RGBA.
    let mut picture = picture;
    for pixel in picture.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(colours_of_sample(&sample(&picture), light))
}

/// Games' colours read lately (Skaera global), by art file and palette:
/// `None` while one is read, or if it couldn't be. Each is a few floats,
/// so all are kept.
#[derive(Default)]
pub(crate) struct Colours(std::collections::HashMap<(PathBuf, bool), Option<GameColours>>);

impl skaera::Global for Colours {}

/// The colours of the art at `path` for the light palette or the dark, once
/// read ([`colours`]); read in the background the first time, the windows
/// drawn again when they come.
pub(crate) fn colours_for(path: &Path, light: bool, cx: &mut App) -> Option<GameColours> {
    let key = (path.to_path_buf(), light);
    let known = &mut colours_mut(cx).0;
    if let Some(known) = known.get(&key) {
        return *known;
    }
    known.insert(key.clone(), None);
    cx.spawn(async move |cx| {
        let (path, light) = key.clone();
        let read = cx
            .background_executor()
            .spawn(async move { colours(&path, light) })
            .await;
        let _ = cx.update(|cx| {
            colours_mut(cx).0.insert(key, read);
            cx.refresh_windows();
        });
    })
    .detach();
    None
}

/// The colours of the art at `path`, if a card has read them already
/// ([`colours_for`]).
pub(crate) fn known_colours(path: &Path, light: bool, cx: &App) -> Option<GameColours> {
    let known = &cx.try_global::<Colours>()?.0;
    *known.get(&(path.to_path_buf(), light))?
}

/// The cards' colours read so far.
fn colours_mut(cx: &mut App) -> &mut Colours {
    if !cx.has_global::<Colours>() {
        cx.set_global(Colours::default());
    }
    cx.global_mut::<Colours>()
}

/// The page's colour, and its copy under the sidebar's panel: `colours`' top
/// deepening to its foot, at `size` (the two laid out alike, so they meet
/// seamlessly), dithered to 8 bits.
fn ambient(
    colours: &GameColours,
    light: bool,
    (width, height): (u32, u32),
) -> (RgbaImage, RgbaImage) {
    let (over, amount) = panel(light);
    let rows = height.max(2) - 1;
    let quantise = |mix: bool| {
        RgbaImage::from_fn(width, height, |x, y| {
            let t = y as f32 / rows as f32;
            let channel = |c: usize| {
                let mut value = colours.top[c] + (colours.foot[c] - colours.top[c]) * t;
                if mix {
                    value += (over[c] - value) * amount;
                }
                (value * 255. + dither(x, y, c as u32))
                    .round()
                    .clamp(0., 255.) as u8
            };
            image::Rgba([channel(0), channel(1), channel(2), 255])
        })
    };
    (quantise(false), quantise(true))
}

/// How wide the banner copy is: blurred, it needs few pixels.
const BANNER_WIDTH: u32 = 480;
/// Its blur, in its own pixels: soft, the scene still there.
const BANNER_BLUR: f32 = 4.;

/// The banner copy of `picture`: shrunk, blurred, and washed with the
/// page's colour, most on the left (where text goes) and least on the
/// right, dithered to 8 bits, every pixel opaque.
fn banner(picture: &RgbaImage, light: bool) -> RgbaImage {
    let (width, height) = picture.dimensions();
    let small_height = (BANNER_WIDTH * height / width.max(1)).max(1);
    let small = image::imageops::resize(
        picture,
        BANNER_WIDTH,
        small_height,
        image::imageops::FilterType::Triangle,
    );
    let blurred = image::imageops::blur(&small, BANNER_BLUR);
    let page = if light {
        crate::theme::PAGE_LIGHT
    } else {
        crate::theme::PAGE_DARK
    };
    let page = [
        ((page >> 16) & 0xff) as f32 / 255.,
        ((page >> 8) & 0xff) as f32 / 255.,
        (page & 0xff) as f32 / 255.,
    ];
    RgbaImage::from_fn(BANNER_WIDTH, small_height, |x, y| {
        let pixel = blurred.get_pixel(x, y).0;
        // Washed 88% at the left edge, 55% at the right.
        let across = x as f32 / (BANNER_WIDTH - 1).max(1) as f32;
        let wash = 0.88 - 0.33 * across;
        let channel = |c: usize| {
            let value = pixel[c] as f32 / 255.;
            let mixed = value + (page[c] - value) * wash;
            (mixed * 255. + dither(x, y, c as u32))
                .round()
                .clamp(0., 255.) as u8
        };
        image::Rgba([channel(0), channel(1), channel(2), 255])
    })
}

/// Dither of half a level either way, from a hash of the pixel and
/// channel: enough to break a gradient's steps, the same every run, with no
/// pattern the eye picks up.
fn dither(x: u32, y: u32, channel: u32) -> f32 {
    let hash = |seed: u32| {
        let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ seed;
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297a_2d39);
        h ^= h >> 15;
        h as f32 / u32::MAX as f32
    };
    hash(channel + 1) - 0.5
}

/// The picture at `path`, whole, decoded in one of Skaera's sandboxed
/// workers (`skaera::decode_image`; in-process in tests), as RGBA: a file
/// from a store's image server is never parsed in Cubby's own process.
/// The decoder goes by what the file holds, not its name (Epic's image
/// server can answer a `.png` with a JPEG), and turns it upright and into
/// sRGB. Its first frame, for an animated one. Blocks: call it from a
/// background task.
fn decode(path: &Path) -> Option<RgbaImage> {
    let bytes = std::fs::read(path).ok()?;
    let decoded = skaera::decode_image(&bytes, skaera::DecodeTarget::ORIGINAL).ok()?;
    // Skaera's frames are BGRA; the work here is done in RGBA.
    let mut picture = decoded.frames.into_iter().next()?.into_buffer();
    for pixel in picture.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(picture)
}

/// `picture` as Skaera draws it: its images are BGRA.
fn render(mut picture: RgbaImage) -> Arc<RenderImage> {
    for pixel in picture.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(picture)]))
}

/// The key art read lately, by file and palette: `None` while one is being
/// read, or if it couldn't be. It keeps the last [`ArtCache::KEEP`] used,
/// the rest dropped: each decoded picture is several megabytes.
#[derive(Default)]
pub(crate) struct ArtCache {
    /// Least recently used first.
    entries: Vec<(Key, Option<Rc<Art>>)>,
    /// Each picture's shape (width over height), from its file's header, so
    /// its card has its height before the picture is read.
    aspects: std::collections::HashMap<PathBuf, Option<f32>>,
    /// The pictures whose shape is being read now.
    probing: std::collections::HashSet<PathBuf>,
}

/// A picture's file, and whether its colours are for the light palette.
/// The scale it's read for, in hundredths: a display of another scale
/// reads it again.
type Key = (PathBuf, bool, u32);

impl ArtCache {
    /// How many pictures it keeps.
    const KEEP: usize = 12;

    /// What's known of the art at `path` for the light palette or the dark,
    /// at `scale`, if anything, as just used.
    pub(crate) fn get(&mut self, path: &Path, light: bool, scale: f32) -> Option<Option<Rc<Art>>> {
        let hundredths = hundredths(scale);
        let index = self.entries.iter().position(|((known, palette, at), _)| {
            known == path && *palette == light && *at == hundredths
        })?;
        let entry = self.entries.remove(index);
        let art = entry.1.clone();
        self.entries.push(entry);
        Some(art)
    }

    /// The picture's shape at `path` (width over height), once its file's
    /// header has been read ([`probe`]): `None` until then, `Some(None)` if
    /// it can't be.
    pub(crate) fn aspect(&self, path: &Path) -> Option<Option<f32>> {
        self.aspects.get(path).copied()
    }

    /// Marks `path`'s shape as being read: whether it wasn't already, so
    /// the caller starts reading it.
    pub(crate) fn begin_probe(&mut self, path: &Path) -> bool {
        self.probing.insert(path.to_owned())
    }

    /// Records `path`'s shape, read.
    pub(crate) fn set_aspect(&mut self, path: PathBuf, aspect: Option<f32>) {
        self.probing.remove(&path);
        self.aspects.insert(path, aspect);
    }

    /// Records the art at `path` (`None` while it's read), dropping the
    /// least recently used beyond [`ArtCache::KEEP`].
    pub(crate) fn insert(&mut self, path: PathBuf, light: bool, scale: f32, art: Option<Rc<Art>>) {
        let key = (path, light, hundredths(scale));
        self.entries.retain(|(known, _)| *known != key);
        self.entries.push((key, art));
        if self.entries.len() > Self::KEEP {
            self.entries.remove(0);
        }
    }
}

/// The shape (width over height) of the picture at `path`, from its file's
/// header: a few hundred microseconds, but a round trip to one of Skaera's
/// sandboxed decoders (nothing from a file is parsed in Cubby's own
/// process), so it's read on the background executor, never the UI thread.
/// `None` if the header can't be read.
pub(crate) fn probe(path: &Path) -> Option<f32> {
    let bytes = std::fs::read(path).ok()?;
    let info = skaera::probe_image(&bytes).ok()?;
    let (width, height) = (info.width, info.height);
    (width > 0 && height > 0).then(|| width as f32 / height as f32)
}

/// The picture at `path` shrunk, in one go with a careful filter, to
/// `width` pixels across (its height in proportion), or as it is if it's
/// no wider. Skaera draws an image by sampling it on the GPU without
/// mipmaps, so a cover several times larger than its tile (Epic's are
/// 1200 by 1600) came out jagged; shrunk to the pixels it fills, it's
/// drawn one to one. `None` if it can't be read.
pub(crate) fn shrunk(path: &Path, width: u32) -> Option<Arc<RenderImage>> {
    let picture = decode(path)?;
    let (from_width, from_height) = picture.dimensions();
    if from_width == 0 || from_height == 0 || width == 0 {
        return None;
    }
    let picture = if from_width > width {
        let height = (width * from_height / from_width).max(1);
        image::imageops::resize(
            &picture,
            width,
            height,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        picture
    };
    Some(render(picture))
}

/// Pictures shrunk to the width they're drawn at ([`shrunk`]), by file and
/// width in pixels: `None` while one is being read, or if it couldn't be.
/// Keeps the last [`Shrunk::KEEP`] used; each is a few hundred kilobytes.
#[derive(Default)]
pub(crate) struct Shrunk {
    /// Least recently used first.
    entries: Vec<(ShrunkKey, Option<Arc<RenderImage>>)>,
}

/// A shrunk picture's file, and its width in pixels.
type ShrunkKey = (PathBuf, u32);

impl Shrunk {
    /// How many it keeps: a large library's covers.
    const KEEP: usize = 400;

    /// What's known of `path` at `width`, if anything, as just used.
    pub(crate) fn get(&mut self, path: &Path, width: u32) -> Option<Option<Arc<RenderImage>>> {
        let index = self
            .entries
            .iter()
            .position(|((known, at), _)| known == path && *at == width)?;
        let entry = self.entries.remove(index);
        let picture = entry.1.clone();
        self.entries.push(entry);
        Some(picture)
    }

    /// `path` at the width nearest `width` that's been read: what stands in
    /// while it's read at `width` itself, so a cover that changes size never
    /// goes blank.
    fn nearest(&self, path: &Path, width: u32) -> Option<Arc<RenderImage>> {
        self.entries
            .iter()
            .filter(|((known, _), _)| known == path)
            .filter_map(|((_, at), picture)| Some((*at, picture.clone()?)))
            .min_by_key(|(at, _)| at.abs_diff(width))
            .map(|(_, picture)| picture)
    }

    /// Records `path` at `width` (`None` while it's read).
    pub(crate) fn insert(&mut self, path: PathBuf, width: u32, picture: Option<Arc<RenderImage>>) {
        let key = (path, width);
        self.entries.retain(|(known, _)| *known != key);
        self.entries.push((key, picture));
        if self.entries.len() > Self::KEEP {
            self.entries.remove(0);
        }
    }
}

/// The pictures shrunk for drawing, kept for the whole app (Skaera global),
/// so any view's picture can be drawn from one ([`sharp`]).
#[derive(Default)]
pub(crate) struct Pictures(Shrunk);

impl skaera::Global for Pictures {}

/// The picture at `path`, drawn `points` across, as Skaera loads it: from a
/// copy shrunk to the pixels it fills at the window's scale ([`shrunk`]),
/// read in the background the first time; until then one read at another
/// width, or loading (so a picture's fade-in plays as it comes).
pub(crate) fn sharp(path: PathBuf, points: f32) -> skaera::ImageSource {
    skaera::ImageSource::Custom(Arc::new(move |window, cx| {
        let width = pixels(points, window);
        let pictures = pictures_mut(cx);
        let meanwhile = pictures.nearest(&path, width);
        if let Some(known) = pictures.get(&path, width) {
            return known.or(meanwhile).map(Ok);
        }
        pictures.insert(path.clone(), width, None);
        let reading = path.clone();
        cx.spawn(async move |cx| {
            let from = reading.clone();
            let picture = cx
                .background_executor()
                .spawn(async move { shrunk(&from, width) })
                .await;
            let _ = cx.update(|cx| {
                pictures_mut(cx).insert(reading, width, picture);
                cx.refresh_windows();
            });
        })
        .detach();
        meanwhile.map(Ok)
    }))
}

/// `points` across in the pixels of `window`'s display.
fn pixels(points: f32, window: &Window) -> u32 {
    (points * window.scale_factor()).ceil() as u32
}

/// The pictures kept so far.
fn pictures_mut(cx: &mut App) -> &mut Shrunk {
    if !cx.has_global::<Pictures>() {
        cx.set_global(Pictures::default());
    }
    &mut cx.global_mut::<Pictures>().0
}

/// How long after one card of a row the next comes in, at the soonest.
const NEXT_CARD: std::time::Duration = std::time::Duration::from_millis(30);

/// The last row asked for, until it has been read and its cards are coming in
/// (Skaera global): what the next row waits for.
#[derive(Default)]
struct LastRow(Option<skaera::Task<()>>);

impl skaera::Global for LastRow {}

/// One card to read for a row: the cover, and the art its colour is from.
pub(crate) struct CardArt {
    pub(crate) cover: Option<PathBuf>,
    pub(crate) colour: Option<PathBuf>,
}

/// Reads what isn't yet of a row's `cards`, their covers `points` across.
/// They're read at once but shown one after another in the order given, each
/// cover with its card's colour, however long each took. A row waits for those
/// asked for before it, so the page fills from the top.
pub(crate) fn read_row(
    cards: impl IntoIterator<Item = CardArt>,
    points: f32,
    light: bool,
    window: &Window,
    cx: &mut App,
) {
    let width = pixels(points, window);
    let mut reading = Vec::new();
    for card in cards {
        // Marked as being read, so nothing else reads it too.
        let cover = card.cover.filter(|path| {
            let pictures = pictures_mut(cx);
            let new = pictures.get(path, width).is_none();
            if new {
                pictures.insert(path.clone(), width, None);
            }
            new
        });
        let colour = card.colour.map(|path| (path, light)).filter(|key| {
            let known = &mut colours_mut(cx).0;
            let new = !known.contains_key(key);
            if new {
                known.insert(key.clone(), None);
            }
            new
        });
        if cover.is_none() && colour.is_none() {
            continue;
        }
        let read = cx.background_executor().spawn(async move {
            let cover = cover.map(|path| {
                let picture = shrunk(&path, width);
                (path, picture)
            });
            let colour = colour.map(|key| {
                let read = colours(&key.0, key.1);
                (key, read)
            });
            (cover, colour)
        });
        reading.push(read);
    }
    if reading.is_empty() {
        return;
    }
    let animate = super::motion::animate(cx);
    if !cx.has_global::<LastRow>() {
        cx.set_global(LastRow::default());
    }
    let above = cx.global_mut::<LastRow>().0.take();
    let row = cx.spawn(async move |cx| {
        if let Some(above) = above {
            above.await;
        }
        let mut cards = Vec::with_capacity(reading.len());
        for read in reading {
            cards.push(read.await);
        }
        // They come in on their own, so the next row starts just after this
        // one does: a long scroll never waits for every card above.
        cx.spawn(async move |cx| {
            for (at, (cover, colour)) in cards.into_iter().enumerate() {
                if at > 0 && animate {
                    cx.background_executor().timer(NEXT_CARD).await;
                }
                let _ = cx.update(|cx| {
                    if let Some((path, picture)) = cover {
                        pictures_mut(cx).insert(path, width, picture);
                    }
                    if let Some((key, read)) = colour {
                        colours_mut(cx).0.insert(key, read);
                    }
                    cx.refresh_windows();
                });
            }
        })
        .detach();
        if animate {
            cx.background_executor().timer(NEXT_CARD).await;
        }
    });
    cx.global_mut::<LastRow>().0 = Some(row);
}

/// A scale in hundredths, for comparing.
fn hundredths(scale: f32) -> u32 {
    (scale * 100.).round() as u32
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_page_is_one_colour_across_deepening_downward() {
        let red = RgbaImage::from_pixel(8, 4, image::Rgba([200, 30, 30, 255]));
        let colours = GameColours::of(red.pixels().map(|p| [p.0[0], p.0[1], p.0[2]]), false);
        let (page, panel) = ambient(&colours, false, (40, 40));
        let row = |y| page.get_pixel(0, y).0.map(i32::from);
        let (top, foot) = (row(0), row(39));
        // Across a row, no more than the dither apart.
        assert!((0..3).all(|c| (page.get_pixel(39, 0).0[c] as i32 - top[c]).abs() <= 1));
        assert!(foot[0] < top[0], "{top:?} {foot:?}");
        assert!(panel.get_pixel(0, 0).0[0] < page.get_pixel(0, 0).0[0]);
    }

    use super::*;

    #[test]
    fn a_cover_is_shrunk_to_the_pixels_it_fills() {
        let folder = std::env::temp_dir().join(format!("cubby-shrunk-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("cover.png");
        image::RgbaImage::from_pixel(1200, 1600, image::Rgba([200, 80, 40, 255]))
            .save(&path)
            .unwrap();
        let picture = shrunk(&path, 200).unwrap();
        let size = picture.size(0);
        assert_eq!((size.width.0, size.height.0), (200, 266));
        // No larger than it is: a small picture stays as it was.
        let small = shrunk(&path, 4000).unwrap();
        assert_eq!(small.size(0).width.0, 1200);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The rows' pictures are read in any order (the test executor's own), yet
    /// a row shows nothing until all of the one above has been read.
    #[cfg(feature = "ui-tests")]
    #[skaera::test(iterations = 20)]
    fn rows_come_in_from_the_top(cx: &mut skaera::TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let rows: Vec<Vec<PathBuf>> = (0..3)
            .map(|row| {
                (0..3)
                    .map(|card| {
                        let path = folder.path().join(format!("{row}-{card}.png"));
                        RgbaImage::from_pixel(8, 8, image::Rgba([200, 80, 40, 255]))
                            .save(&path)
                            .unwrap();
                        path
                    })
                    .collect()
            })
            .collect();
        let window = cx.add_empty_window();
        window.update(|window, cx| {
            for row in &rows {
                let cards = row.iter().map(|path| CardArt {
                    cover: Some(path.clone()),
                    colour: None,
                });
                read_row(cards, 8., false, window, cx);
            }
        });
        let mut came: Vec<PathBuf> = Vec::new();
        for _ in 0..200 {
            loop {
                let ran = window.executor().tick();
                window.update(|window, cx| {
                    let width = pixels(8., window);
                    for path in rows.iter().flatten() {
                        let shown = matches!(pictures_mut(cx).get(path, width), Some(Some(_)));
                        if shown && !came.contains(path) {
                            came.push(path.clone());
                        }
                    }
                });
                if !ran {
                    break;
                }
            }
            window.executor().advance_clock(NEXT_CARD / 3);
        }
        assert_eq!(came.len(), 9, "all of them came");
        for (row, above) in rows.iter().skip(1).zip(&rows) {
            let at = |path: &PathBuf| came.iter().position(|shown| shown == path);
            assert!(at(&row[0]) > at(&above[0]), "from the top: {came:?}");
            assert!(
                at(&row[0]) < at(&row[1]) && at(&row[1]) < at(&row[2]),
                "in order: {came:?}"
            );
        }
    }

    #[test]
    fn the_picture_is_kept_no_wider_than_it_is_drawn() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("hero.png");
        RgbaImage::from_pixel(1920, 1080, image::Rgba([90, 40, 160, 255]))
            .save(&path)
            .unwrap();
        let at_one = Art::read(&path, false, 1.).unwrap();
        assert_eq!(at_one.picture.as_ref().unwrap().size(0).width.0, 920);
        assert_eq!(at_one.picture.as_ref().unwrap().size(0).height.0, 517);
        // A sharper display keeps more, up to the picture's own size.
        let at_two = Art::read(&path, false, 2.).unwrap();
        assert_eq!(at_two.picture.unwrap().size(0).width.0, 1840);
        assert_eq!(
            Art::read(&path, false, 3.)
                .unwrap()
                .picture
                .unwrap()
                .size(0)
                .width
                .0,
            1920
        );
        assert!((at_one.aspect.unwrap() - 1920. / 1080.).abs() < 1e-6);
    }

    #[test]
    fn the_banner_is_washed_darkest_where_the_text_goes() {
        let white = RgbaImage::from_pixel(64, 32, image::Rgba([255, 255, 255, 255]));
        let banner = banner(&white, false);
        assert_eq!(banner.width(), BANNER_WIDTH);
        let left = banner.get_pixel(0, 0).0[0];
        let right = banner.get_pixel(BANNER_WIDTH - 1, 0).0[0];
        assert!(left < right, "{left} < {right}");
        assert!(banner.pixels().all(|pixel| pixel.0[3] == 255));
    }

    #[test]
    fn a_games_card_takes_the_colours_its_page_does() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("hero.png");
        // A sunset: warm on top, a teal sea below.
        RgbaImage::from_fn(960, 540, |_, y| {
            if y < 300 {
                image::Rgba([234, 165, 114, 255])
            } else {
                image::Rgba([39, 85, 95, 255])
            }
        })
        .save(&path)
        .unwrap();
        for light in [false, true] {
            let page = Art::read(&path, light, 1.).unwrap().colours;
            let card = colours(&path, light).unwrap();
            let near =
                |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2. / 255.);
            assert!(near(page.top, card.top), "{page:?} {card:?}");
            assert!(near(page.accent, card.accent), "{page:?} {card:?}");
            assert_eq!(page.ink, card.ink);
        }
        assert!(colours(&folder.path().join("missing.png"), false).is_none());
    }

    #[test]
    fn the_cache_keeps_the_art_used_last() {
        let mut cache = ArtCache::default();
        let path = |n: usize| PathBuf::from(format!("/art/{n}.png"));
        for n in 0..ArtCache::KEEP {
            cache.insert(path(n), false, 1., None);
        }
        // Using the oldest keeps it; the next oldest goes when one more comes.
        assert!(cache.get(&path(0), false, 1.).is_some());
        cache.insert(path(99), false, 1., None);
        assert!(cache.get(&path(0), false, 1.).is_some());
        assert!(cache.get(&path(1), false, 1.).is_none());
        // Another display scale is read again.
        assert!(cache.get(&path(0), false, 2.).is_none());
        assert_eq!(cache.entries.len(), ArtCache::KEEP);
    }

    #[test]
    fn a_page_opens_in_its_cards_colours_before_its_picture_is_read() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("wide.png");
        RgbaImage::from_pixel(320, 180, image::Rgba([200, 40, 40, 255]))
            .save(&path)
            .unwrap();
        let known = colours(&path, false).unwrap();
        let tinted = Art::tinted(known, false);
        assert!(tinted.picture.is_none() && tinted.banner.is_none());
        assert_eq!(tinted.colours.top, known.top);
        assert_eq!(tinted.ambient.size(0).width.0, 1280);
    }

    #[test]
    fn art_keeps_its_shape_and_a_small_copy_of_its_colours() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("wide.png");
        RgbaImage::from_pixel(320, 180, image::Rgba([200, 40, 40, 255]))
            .save(&path)
            .unwrap();
        let art = Art::read(&path, false, 1.).unwrap();
        assert!((art.aspect.unwrap() - 16. / 9.).abs() < 0.01);
        let size = art.ambient.size(0);
        assert_eq!((size.width.0, size.height.0), (1280, 720));
        assert!(Art::read(&folder.path().join("missing.png"), false, 1.).is_none());
        // A JPEG under a `.png` name still reads.
        let misnamed = folder.path().join("misnamed.png");
        let jpeg = folder.path().join("real.jpg");
        image::RgbImage::from_pixel(32, 18, image::Rgb([10, 200, 10]))
            .save(&jpeg)
            .unwrap();
        std::fs::rename(&jpeg, &misnamed).unwrap();
        assert!(Art::read(&misnamed, false, 1.).is_some());
    }

    #[test]
    fn a_pictures_shape_comes_from_its_file_before_it_is_read() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("wide.png");
        image::RgbaImage::new(300, 100).save(&path).unwrap();
        assert_eq!(probe(&path), Some(3.));
        assert_eq!(probe(&folder.path().join("missing.png")), None);
        // Kept once read, and read only once.
        let mut cache = ArtCache::default();
        assert_eq!(cache.aspect(&path), None);
        assert!(cache.begin_probe(&path));
        assert!(!cache.begin_probe(&path));
        cache.set_aspect(path.clone(), Some(3.));
        assert_eq!(cache.aspect(&path), Some(Some(3.)));
    }
}
