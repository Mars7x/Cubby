//! Checks that Cubby's views compose Skaera's widgets and draw no controls of their own (the
//! "nothing custom" rule: docs/design.md, "Built from widgets"). It fails on, in app code:
//!
//! - a pointing hand on a clickable surface, including web content,
//! - a raw fill that answers hover or a press (`press_fill`, `hover_fill`, `rimmed_*`): a
//!   hand-built button or row;
//! - painting on a canvas (`canvas(`);
//! - a rounded box with a fill of its own (`.rounded*` and `.bg(` on one element): a hand-built
//!   pill, badge, button or card;
//! - a header's or footer's shadow placed by hand (`header_shadow(`, `footer_shadow(`,
//!   `scroll_shadow(`) or a gradient of its own (`linear_gradient(`): every page, pane and dialog
//!   casts its shadows from Skaera's `ToolbarView`.
//!
//! Each is allowed only for drawing that is truly Cubby's own, marked within the few lines above
//! it with a comment naming one of [`KINDS`]:
//!
//! ```text
//! // nothing-custom: <kind>, <why>
//! ```

use std::path::{Path, PathBuf};

/// What Cubby draws itself, each with why no widget can.
const KINDS: [&str; 4] = [
    // The sign-in QR code: modules painted from the service's code, a picture of data, not a
    // control.
    "qr-code",
    // Covers, key art, screenshots and their washes: a game's own pictures, clipped to the card
    // shape they're shown in, with the art's colour behind the window (docs/design.md, the game
    // page).
    "game-art",
    // The store's web view: the page a browser engine renders, placed and clipped where it's drawn.
    "web-view",
    // A chat message's bubble: what someone said, in a conversation's own look; GTK and
    // libadwaita have no widget for one.
    "message",
];

/// How many lines up and down an element, or the comment that allows it, may be.
const NEAR: usize = 12;

#[test]
fn views_draw_no_controls_of_their_own() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&source, &mut files);
    files.sort();
    assert!(files.len() > 10, "the views are in {}", source.display());
    let mut found = String::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("the source is there");
        let name = file.strip_prefix(&source).unwrap_or(&file).display();
        for (line, why) in problems(&text) {
            found += &format!("src/{name}:{line}: {why}\n");
        }
    }
    assert!(
        found.is_empty(),
        "hand-built controls in app code:\n{found}"
    );
}

/// The app's own source under `folder`: not its tests, nor this.
fn rust_files(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("the source is there") {
        let path = entry.expect("the source is there").path();
        if path.is_dir() {
            if !path.ends_with("ui_tests") {
                rust_files(&path, files);
            }
        } else if path.extension().is_some_and(|kind| kind == "rs")
            && !path.ends_with("ui_tests.rs")
            && !path.ends_with("nothing_custom.rs")
        {
            files.push(path);
        }
    }
}

/// The controls `text` draws by hand: each one's line, counted from 1, and what to do instead.
fn problems(text: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut problems = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        // Comments say what code does; only code is checked.
        if line.trim_start().starts_with("//") {
            continue;
        }
        // No exception for web content. A site requesting a hand keeps the arrow.
        if line.contains("PointingHand") || calls(line, "cursor_pointer") {
            problems.push((
                at + 1,
                "use the ordinary arrow for buttons and links".into(),
            ));
            continue;
        }
        let why = if ["press_fill", "hover_fill", "row_fill"]
            .iter()
            .any(|name| calls(line, name))
            || calls_any(line, "rimmed_")
        {
            "a raw hover or press fill: use a widget (Button, a row, ListView)"
        } else if line.contains("Role::Button") {
            "assigning a button role by hand: use Button or ActionRow"
        } else if calls(line, "canvas") {
            "painting on a canvas: use a widget"
        } else if [
            "header_shadow",
            "footer_shadow",
            "scroll_shadow",
            "linear_gradient",
        ]
        .iter()
        .any(|name| calls(line, name))
        {
            "a shadow placed by hand: cast it from Skaera's ToolbarView (top_bar, bottom_bar, scroll)"
        } else if rounds(line) && filled(&lines, at) {
            "a rounded box with a fill of its own: use a widget (Button, Tag, Badge, Avatar, a row)"
        } else {
            continue;
        };
        match kind(&lines, at) {
            Some(kind) if KINDS.contains(&kind) => {}
            Some(kind) => {
                problems.push((at + 1, format!("unknown nothing-custom kind \"{kind}\"")))
            }
            None => problems.push((at + 1, format!("{why}\n    {}", line.trim()))),
        }
    }
    problems
}

/// Whether `line` calls `name`.
fn calls(line: &str, name: &str) -> bool {
    line.match_indices(name)
        .any(|(at, _)| line[at + name.len()..].trim_start().starts_with('('))
}

/// Whether `line` calls something whose name goes on from `start`.
fn calls_any(line: &str, start: &str) -> bool {
    line.match_indices(start).any(|(at, _)| {
        let rest = line[at + start.len()..]
            .trim_start_matches(|c: char| c.is_ascii_lowercase() || c == '_');
        rest.trim_start().starts_with('(')
    })
}

/// Whether `line` rounds an element: `.rounded(` or one of its kind, such as `.rounded_full(`.
fn rounds(line: &str) -> bool {
    line.match_indices(".rounded").any(|(at, name)| {
        let rest = &line[at + name.len()..];
        let rest = match rest.strip_prefix('_') {
            Some(kind) => kind.trim_start_matches(|c: char| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'
            }),
            None => rest,
        };
        rest.starts_with('(')
    })
}

fn has(line: &str, any: &[&str]) -> bool {
    any.iter().any(|part| line.contains(part))
}

/// Whether `line` is the last of a statement.
fn ends(line: &str) -> bool {
    line.trim_end().ends_with(';')
}

/// Whether the element rounded on line `at` has a fill of its own.
fn filled(lines: &[&str], at: usize) -> bool {
    // Back to where the element starts, on to where its children, or the next one, start.
    let mut from = at;
    for i in (at.saturating_sub(NEAR)..at).rev() {
        if has(lines[i], &["div()", "img(", ".child(", ".children("]) || ends(lines[i]) {
            break;
        }
        from = i;
    }
    // The last line of a statement (`.bg(..);`) is still part of the element.
    let mut to = at;
    if !ends(lines[at]) {
        for (i, line) in lines.iter().enumerate().skip(at + 1).take(NEAR) {
            if has(line, &["div()", ".child(", ".children("]) || line.trim_start().starts_with('}')
            {
                break;
            }
            to = i;
            if ends(line) {
                break;
            }
        }
    }
    if lines[from.saturating_sub(1)..=to]
        .iter()
        .any(|line| has(line, &[".bg(", ".backdrop_blur("]))
    {
        return true;
    }
    // An element kept in a `let` and filled after: `bubble.bg(..)`.
    let mut held = None;
    for i in (at.saturating_sub(NEAR)..=at).rev() {
        if let Some((_, rest)) = lines[i].split_once("let ")
            && let Some((name, _)) = rest.split_once(" = ")
            && !name.is_empty()
            && name.chars().all(|c| c.is_ascii_lowercase() || c == '_')
        {
            held = Some(name);
            break;
        }
        if i < at && ends(lines[i]) {
            break;
        }
    }
    let Some(held) = held else { return false };
    let filled = format!("{held}.bg(");
    (to + 1..lines.len().min(to + 16)).any(|i| {
        let named = lines[i]
            .trim_end()
            .strip_suffix(held)
            .is_some_and(|before| !before.ends_with(|c: char| c.is_ascii_lowercase() || c == '_'));
        let next = lines
            .get(i + 1)
            .is_some_and(|line| line.trim_start().starts_with(".bg("));
        named && next || lines[i].contains(&filled)
    })
}

/// The kind of drawing that a comment on line `at`, or just above, says this is.
fn kind<'a>(lines: &[&'a str], at: usize) -> Option<&'a str> {
    let near = lines[at.saturating_sub(NEAR)..=at].iter().rev();
    let (_, said) = near
        .filter_map(|line| line.split_once("nothing-custom:"))
        .next()?;
    said.trim_start().split([' ', ',']).next()
}

#[test]
fn it_finds_what_is_drawn_by_hand() {
    let lines =
        |text: &str| -> Vec<usize> { problems(text).iter().map(|(line, _)| *line).collect() };
    assert_eq!(lines(".cursor(CursorStyle::PointingHand)"), [1]);
    assert_eq!(
        lines("// nothing-custom: web-view, site link\n.cursor_pointer()"),
        [2]
    );
    assert!(lines(".cursor(CursorStyle::IBeam)").is_empty());
    assert_eq!(lines("press_fill(id, fill)"), [1]);
    assert_eq!(lines("row_fill(id, theme)"), [1]);
    assert_eq!(lines(".role(skaera::Role::Button)"), [1]);
    assert_eq!(lines("rimmed_hover_fill (id)"), [1]);
    assert_eq!(lines("\ncanvas(|_, _, _| {}, draw)"), [2]);
    assert_eq!(lines("scroll_shadow(1.)"), [1]);
    assert_eq!(lines("div()\n    .rounded(px(8.))\n    .bg(red)"), [2]);
    assert_eq!(
        lines("div()\n    .bg(red)\n    .p_2()\n    .rounded_full()"),
        [4]
    );
    assert_eq!(
        lines("let bubble = div().rounded(px(8.));\nbubble.bg(red)"),
        [1]
    );
    assert_eq!(
        lines("let bubble = div().rounded(px(8.));\nbubble\n    .bg(red)"),
        [1]
    );
    // Nothing of its own: its child's fill, a comment, or only rounded.
    assert!(lines("div()\n    .rounded(px(8.))\n    .child(div().bg(red))").is_empty());
    assert!(lines("// canvas(").is_empty());
    assert!(lines("div().rounded(px(8.))").is_empty());
    // Marked, by a kind there is.
    assert!(lines("// nothing-custom: qr-code, a picture of data\ncanvas(a, b)").is_empty());
    assert_eq!(
        lines("// nothing-custom: button, why not\ncanvas(a, b)"),
        [2]
    );
}
