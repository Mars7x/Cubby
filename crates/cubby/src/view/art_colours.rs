//! A game page's colours, worked out from its art (option K, chosen from
//! mockups; docs/design.md, "The game page's colours"): the page, its
//! text, its quiet text, its accent and its chosen tab, each checked for
//! contrast as it's chosen, so they read over any art, white, black, grey
//! or neon, in the dark palette and the light.
//!
//! Worked in OKLCH (OKLab's lightness, chroma and hue), the space the
//! art's wash already uses. Contrast is WCAG 2's ratio. Body text is held
//! to 7:1 on every background it can sit on; everything else to 4.5:1.

/// An sRGB colour, each channel 0 to 1.
pub(crate) type Rgb = [f32; 3];

/// Text on the dark page and the light: Cubby's usual near-white and
/// near-black.
const INK_DARK: Rgb = srgb_hex(0xf2f4f5);
const INK_LIGHT: Rgb = srgb_hex(0x15191c);
/// The accent for art with no colour to take (greys): Cubby's teal.
const TEAL: Rgb = srgb_hex(0x2a95a5);

/// Body text's least contrast, and everything else's. A little over 4.5,
/// so rounding to 8 bits never takes a colour under it.
const TEXT_CONTRAST: f32 = 7.;
const CONTRAST: f32 = 4.6;
/// How far what floats stands out from the page, dark and light.
const FLOAT_CONTRAST: [f32; 2] = [1.5, 1.3];

/// A game page's colours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GameColours {
    /// The page at its top and at its foot.
    pub(crate) top: Rgb,
    pub(crate) foot: Rgb,
    /// Text, and quiet text.
    pub(crate) ink: Rgb,
    pub(crate) muted: Rgb,
    /// The accent (Play, the playtime, progress), and text on it.
    pub(crate) accent: Rgb,
    pub(crate) on_accent: Rgb,
    /// The chosen tab: a tint of the accent, and its text.
    pub(crate) tab: Rgb,
    pub(crate) tab_ink: Rgb,
    /// What floats over the page on a phone (Back, the tabs), quiet text on
    /// it, and the chosen tab there.
    pub(crate) float: Rgb,
    pub(crate) float_muted: Rgb,
    pub(crate) float_tab: Rgb,
    pub(crate) float_tab_ink: Rgb,
}

impl GameColours {
    /// The colours for art whose pixels are `pixels` (a small blurred copy
    /// is plenty), for the light palette or the dark.
    ///
    /// 1. **The page:** the art's average colour, its lightness laid into a
    ///    fixed band and its colourfulness capped, so bright art never
    ///    makes a bright page in the dark palette, nor black art a dead one.
    /// 2. **Text:** the usual near-white or near-black; if it falls under
    ///    7:1 anywhere, the page moves further from it until it passes.
    /// 3. **Quiet text:** a grey tinted with the page's hue, stepped away
    ///    from the page until it's 4.5:1 everywhere.
    /// 4. **The accent:** the art's most colourful hue (Cubby's teal for
    ///    grey art), kept to a sensible colourfulness and stepped lighter
    ///    (dark) or darker (light) until it's 4.5:1 everywhere, with its
    ///    label dark or white, whichever reads.
    /// 5. **The chosen tab:** the accent's tint, its text the accent pushed
    ///    further, or the page's text where that doesn't read.
    /// 6. **What floats:** the page's colour, stepped lighter (dark) or deeper
    ///    (light) until it stands out from the page. Its quiet text is worked
    ///    out on it as the page's is, and its chosen tab is near the page's
    ///    own colour.
    pub(crate) fn of(pixels: impl IntoIterator<Item = [u8; 3]>, light: bool) -> GameColours {
        let dark = !light;
        let mut sum = [0f32; 3];
        let mut count = 0usize;
        let mut chromas: Vec<Lch> = Vec::new();
        for pixel in pixels {
            let linear = pixel.map(|c| linear(f32::from(c) / 255.));
            for (sum, c) in sum.iter_mut().zip(linear) {
                *sum += c;
            }
            count += 1;
            chromas.push(lch(oklab_linear(linear)));
        }
        let average = if count == 0 {
            Lch::default()
        } else {
            lch(oklab_linear(sum.map(|c| c / count as f32)))
        };

        // 1 and 2: the page, moved from the text until it reads at 7:1.
        let chroma = if dark {
            (average.c * 0.8).min(0.085)
        } else {
            (average.c * 0.6).min(0.045)
        };
        let ink = if dark { INK_DARK } else { INK_LIGHT };
        let mut top_l = if dark {
            0.22 + 0.15 * average.l
        } else {
            0.90 + 0.03 * average.l
        };
        let mut page = Page::new(top_l, chroma, average.h, ink, light);
        for _ in 0..40 {
            if worst(ink, &page.backgrounds) >= TEXT_CONTRAST {
                break;
            }
            top_l += if dark { -0.01 } else { 0.01 };
            page = Page::new(top_l, chroma, average.h, ink, light);
        }

        // 3: quiet text.
        let mut muted_l: f32 = if dark { 0.62 } else { 0.52 };
        let mut muted = colour(muted_l, 0.015, average.h);
        for _ in 0..40 {
            if worst(muted, &page.backgrounds) >= CONTRAST {
                break;
            }
            muted_l += if dark { 0.01 } else { -0.01 };
            muted = colour(muted_l, 0.015, average.h);
        }

        // 4: the accent, from the art's most colourful part: the pixel at
        // the 95th centile of colourfulness, so a speck doesn't decide it.
        chromas.sort_by(|a, b| a.c.total_cmp(&b.c));
        let vivid = chromas
            .get(chromas.len().saturating_sub(1) * 95 / 100)
            .copied()
            .unwrap_or_default();
        let seed = if vivid.c < 0.045 {
            lch(oklab_linear(TEAL.map(linear)))
        } else {
            vivid
        };
        let accent_c = seed.c.clamp(0.09, 0.17);
        let mut accent_l = if dark {
            seed.l.max(0.72)
        } else {
            seed.l.min(0.58)
        };
        let dark_label = colour(0.2, 0.03, seed.h);
        let label_for = |accent: Rgb| {
            if contrast(dark_label, accent) >= contrast([1.; 3], accent) {
                dark_label
            } else {
                [1.; 3]
            }
        };
        let mut accent = colour(accent_l, accent_c, seed.h);
        let mut on_accent = label_for(accent);
        for _ in 0..60 {
            if worst(accent, &page.backgrounds) >= CONTRAST
                && contrast(on_accent, accent) >= CONTRAST
            {
                break;
            }
            accent_l += if dark { 0.01 } else { -0.01 };
            accent = colour(accent_l, accent_c, seed.h);
            on_accent = label_for(accent);
        }

        // 5: the chosen tab.
        let tint = if dark { 0.2 } else { 0.16 };
        let tab = over(accent, tint, page.top);
        let deeper = colour(
            if dark {
                (accent_l + 0.1).min(0.96)
            } else {
                (accent_l - 0.12).max(0.2)
            },
            accent_c * 0.8,
            seed.h,
        );
        let ink_on = |tab: Rgb| {
            if contrast(deeper, tab) >= CONTRAST {
                deeper
            } else {
                ink
            }
        };
        let tab_ink = ink_on(tab);

        // 6: what floats.
        let (away, float_chroma) = if dark {
            (0.01, chroma)
        } else {
            (-0.01, chroma * 1.4)
        };
        let mut float_l = top_l;
        let mut float = page.top;
        for _ in 0..40 {
            if contrast(float, page.top) >= FLOAT_CONTRAST[usize::from(light)] {
                break;
            }
            float_l += away;
            float = colour(float_l, float_chroma, average.h);
        }
        let mut float_muted = muted;
        for _ in 0..40 {
            if contrast(float_muted, float) >= CONTRAST {
                break;
            }
            muted_l += if dark { 0.01 } else { -0.01 };
            float_muted = colour(muted_l, 0.015, average.h);
        }
        // Back toward the page, where text reads best.
        let float_tab = over(accent, 0.1, page.foot);
        let float_tab_ink = ink_on(float_tab);

        GameColours {
            top: page.top,
            foot: page.foot,
            ink,
            muted,
            accent,
            on_accent,
            tab,
            tab_ink,
            float,
            float_muted,
            float_tab,
            float_tab_ink,
        }
    }

    #[cfg(test)]
    /// Every background on the page, for checking: its top and foot, the
    /// sidebar beside it, and cards on it.
    pub(crate) fn backgrounds(&self, light: bool) -> Vec<Rgb> {
        backgrounds(self.top, self.foot, self.ink, light)
    }
}

/// A palette over a game's colour (its page, option K, and its card in
/// the library, option G; docs/design.md,
/// "The game page's colours"): its text, quiet text and accent worked out
/// from the art ([`GameColours`]), so each reads on the page at the
/// contrast the rule checks; cards, fills and lines translucent shades of
/// that text, taking on the colour beneath. High contrast keeps its own.
pub(crate) fn palette(theme: &crate::theme::Theme, colours: &GameColours) -> crate::theme::Theme {
    if theme.high_contrast {
        return theme.clone();
    }
    let colour = |c: Rgb| -> skaera::Hsla { skaera::rgb(hex(c)).into() };
    let mut with_ink = theme.clone();
    with_ink.text = colour(colours.ink);
    let mut page = with_ink.over_art();
    // What the page fades to under the tabs floating over its foot.
    page.main = colour(colours.foot);
    page.muted = colour(colours.muted);
    page.settings_description = colour(colours.muted);
    page.accent = colour(colours.accent);
    // As the widgets' own accent: 12% toward white under the pointer, and a
    // switch's knob white with a little of it.
    page.accent_hover = colour(over([1.; 3], 0.12, colours.accent));
    page.knob_on = colour(over(colours.accent, 0.14, [1.; 3]));
    page.on_accent = colour(colours.on_accent);
    page.text_selection = page.selection_of(page.accent);
    page.selected_text = page.selected_text_of(page.accent);
    page
}

/// The page's colours at one lightness, and every background on it.
struct Page {
    top: Rgb,
    foot: Rgb,
    backgrounds: Vec<Rgb>,
}

impl Page {
    fn new(top_l: f32, chroma: f32, hue: f32, ink: Rgb, light: bool) -> Page {
        let top = colour(top_l, chroma, hue);
        let foot = if light {
            colour((top_l + 0.04).min(0.975), chroma * 0.85, hue)
        } else {
            colour(top_l - 0.06, chroma * 0.85, hue)
        };
        Page {
            top,
            foot,
            backgrounds: backgrounds(top, foot, ink, light),
        }
    }
}

/// The sidebar's panel over the page's colour: this colour, this much of
/// the way (docs/design.md).
pub(crate) fn panel(light: bool) -> (Rgb, f32) {
    if light {
        ([1., 1., 1.], 0.5)
    } else {
        ([0.031, 0.031, 0.039], 0.42)
    }
}

/// A page's backgrounds: its top and foot, the sidebar's panel over its
/// top, and a card (the text at 6%, or 5% light) over each end.
fn backgrounds(top: Rgb, foot: Rgb, ink: Rgb, light: bool) -> Vec<Rgb> {
    let (shade, amount) = panel(light);
    let card = if light { 0.05 } else { 0.06 };
    vec![
        top,
        foot,
        over(shade, amount, top),
        over(ink, card, top),
        over(ink, card, foot),
    ]
}
/// `theme`, a game page's, for what floats over the page on a phone: Back and
/// the tabs.
pub(crate) fn floating(theme: &crate::theme::Theme, colours: &GameColours) -> crate::theme::Theme {
    let mut floating = theme.clone();
    if !theme.high_contrast {
        let colour = |c: Rgb| -> skaera::Hsla { skaera::rgb(hex(c)).into() };
        floating.menu_over_dialog = colour(colours.float);
        floating.muted = colour(colours.float_muted);
        floating.selected = colour(colours.float_tab);
    }
    floating
}

/// `colour` laid over `under`, `amount` of the way, as blending draws it.
pub(crate) fn over(colour: Rgb, amount: f32, under: Rgb) -> Rgb {
    [0, 1, 2].map(|c| colour[c] * amount + under[c] * (1. - amount))
}

/// `colour` as `0xRRGGBB`, for Skaera.
pub(crate) fn hex(colour: Rgb) -> u32 {
    let [r, g, b] = colour.map(|c| (c.clamp(0., 1.) * 255.).round() as u32);
    (r << 16) | (g << 8) | b
}

/// WCAG 2's contrast ratio of two colours.
pub(crate) fn contrast(a: Rgb, b: Rgb) -> f32 {
    let luminance = |c: Rgb| {
        let [r, g, b] = c.map(linear);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The least contrast of `colour` on any of `backgrounds`.
fn worst(colour: Rgb, backgrounds: &[Rgb]) -> f32 {
    backgrounds
        .iter()
        .map(|&background| contrast(colour, background))
        .fold(f32::INFINITY, f32::min)
}

/// A colour in OKLCH.
#[derive(Debug, Clone, Copy, Default)]
struct Lch {
    l: f32,
    c: f32,
    h: f32,
}

fn lch([l, a, b]: [f32; 3]) -> Lch {
    Lch {
        l,
        c: a.hypot(b),
        h: b.atan2(a),
    }
}

/// The sRGB colour of OKLCH `l`, `c`, `h`, its chroma lowered as far as it
/// takes to be one sRGB can show, so its hue and lightness hold.
fn colour(l: f32, c: f32, h: f32) -> Rgb {
    let at = |c: f32| linear_srgb([l, c * h.cos(), c * h.sin()]);
    let fits = |rgb: Rgb| rgb.iter().all(|&v| (-1e-4..=1. + 1e-4).contains(&v));
    let best = if fits(at(c)) {
        at(c)
    } else {
        let (mut low, mut high) = (0., c);
        for _ in 0..24 {
            let mid = (low + high) / 2.;
            if fits(at(mid)) {
                low = mid;
            } else {
                high = mid;
            }
        }
        at(low)
    };
    best.map(|v| encode(v.clamp(0., 1.)))
}

/// `0xRRGGBB` as sRGB.
const fn srgb_hex(hex: u32) -> Rgb {
    [
        ((hex >> 16) & 0xff) as f32 / 255.,
        ((hex >> 8) & 0xff) as f32 / 255.,
        (hex & 0xff) as f32 / 255.,
    ]
}

/// An sRGB channel in linear light.
fn linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A linear-light channel in sRGB.
fn encode(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1. / 2.4) - 0.055
    }
}

/// A linear-light sRGB colour in OKLab (Björn Ottosson's).
fn oklab_linear([r, g, b]: [f32; 3]) -> [f32; 3] {
    let l = (0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_99 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// An OKLab colour in linear-light sRGB, unclipped.
fn linear_srgb([lightness, a, b]: [f32; 3]) -> Rgb {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mockup's hardest art, as the colours of its parts: a sunset,
    /// near white, near black, neon, grey and a dim red.
    fn arts() -> Vec<(&'static str, Vec<[u8; 3]>)> {
        let hex = |list: &[u32]| {
            list.iter()
                .map(|&h| [(h >> 16) as u8, (h >> 8) as u8, h as u8])
                .collect::<Vec<_>>()
        };
        vec![
            (
                "sunset",
                hex(&[0x284f5e, 0x5f949c, 0xeaa572, 0x27555f, 0x12323b, 0x0d232a]),
            ),
            (
                "white",
                hex(&[0xdfe7ee, 0xf2f6f9, 0xffffff, 0xe4eaef, 0xc3ced8, 0x9aa7b2]),
            ),
            (
                "black",
                hex(&[0x030407, 0x07090f, 0x11141f, 0x06080e, 0x020305, 0x000000]),
            ),
            (
                "neon",
                hex(&[0x1b2a05, 0x7fae12, 0xe9ff3b, 0x2f4a08, 0x142004, 0x0a1202]),
            ),
            (
                "grey",
                hex(&[0x3a3a3a, 0x7a7a7a, 0xbdbdbd, 0x555555, 0x2a2a2a, 0x1a1a1a]),
            ),
            (
                "ember",
                hex(&[0x2a0c1c, 0x8e2a3c, 0xf07a3c, 0x3a1420, 0x1a0710, 0x12050a]),
            ),
            (
                "violet",
                hex(&[0x221a42, 0x6a4fb0, 0xf0a6d4, 0x3a2c6a, 0x1a1438, 0x120c26]),
            ),
        ]
    }

    /// 8 bits a channel, as drawn.
    fn drawn(c: Rgb) -> Rgb {
        c.map(|v| (v * 255.).round() / 255.)
    }

    #[test]
    fn every_colour_reads_over_any_art_in_either_palette() {
        for (name, art) in arts() {
            for light in [false, true] {
                let colours = GameColours::of(art.iter().copied(), light);
                let backgrounds: Vec<Rgb> =
                    colours.backgrounds(light).into_iter().map(drawn).collect();
                let least = |c: Rgb| worst(drawn(c), &backgrounds);
                let case = format!("{name}, light {light}: {colours:?}");
                assert!(least(colours.ink) >= 7., "text {case}");
                assert!(least(colours.muted) >= 4.5, "quiet text {case}");
                assert!(least(colours.accent) >= 4.5, "accent {case}");
                assert!(
                    contrast(drawn(colours.on_accent), drawn(colours.accent)) >= 4.5,
                    "Play’s label {case}"
                );
                assert!(
                    contrast(drawn(colours.tab_ink), drawn(colours.tab)) >= 4.5,
                    "chosen tab {case}"
                );
                let float = drawn(colours.float);
                for on_it in [colours.ink, colours.float_muted] {
                    assert!(contrast(drawn(on_it), float) >= 4.5, "what floats {case}");
                }
                assert!(
                    contrast(drawn(colours.float_tab_ink), drawn(colours.float_tab)) >= 4.5,
                    "chosen tab there {case}"
                );
                let chosen = contrast(drawn(colours.float_tab), float);
                assert!(chosen >= 1.2, "chosen tab in the bar {chosen} {case}");
                let stands_out = contrast(float, drawn(colours.top));
                assert!(
                    stands_out >= if light { 1.25 } else { 1.45 },
                    "{stands_out} {case}"
                );
            }
        }
    }

    #[test]
    fn dark_stays_dark_and_light_stays_light() {
        for (name, art) in arts() {
            let dark = GameColours::of(art.iter().copied(), false);
            let light = GameColours::of(art.iter().copied(), true);
            assert!(oklab_of(dark.top)[0] < 0.4, "{name} {dark:?}");
            assert!(oklab_of(dark.foot)[0] < oklab_of(dark.top)[0], "{name}");
            assert!(oklab_of(light.top)[0] > 0.85, "{name} {light:?}");
        }
    }

    #[test]
    fn the_accent_takes_the_arts_colour_and_grey_art_gets_teal() {
        let accent = |name: &str| {
            let (_, art) = arts().into_iter().find(|(n, _)| *n == name).unwrap();
            lch(oklab_of(GameColours::of(art, false).accent))
        };
        let teal = lch(oklab_of(TEAL));
        let near = |a: f32, b: f32| {
            (a - b)
                .rem_euclid(std::f32::consts::TAU)
                .min((b - a).rem_euclid(std::f32::consts::TAU))
                < 0.35
        };
        assert!(near(accent("grey").h, teal.h));
        // Neon green stays green, ember orange stays warm.
        assert!(!near(accent("neon").h, teal.h));
        let ember = accent("ember").h.to_degrees().rem_euclid(360.);
        assert!(ember < 90., "{ember}");
    }

    #[test]
    fn oklab_round_trips() {
        for colour in [
            [0_u8, 0, 0],
            [255, 255, 255],
            [16, 16, 16],
            [220, 40, 40],
            [40, 90, 200],
        ] {
            let lab = oklab_linear(colour.map(|c| linear(f32::from(c) / 255.)));
            let back = linear_srgb(lab).map(|c| encode(c.clamp(0., 1.)));
            for (channel, value) in colour.into_iter().zip(back) {
                assert!(
                    (f32::from(channel) - value * 255.).abs() < 0.6,
                    "{colour:?} {back:?}"
                );
            }
        }
    }

    fn oklab_of(c: Rgb) -> [f32; 3] {
        oklab_linear(c.map(linear))
    }
}
