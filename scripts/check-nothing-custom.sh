#!/bin/sh
# Checks that Cubby's views compose Skaera's widgets and draw no controls of
# their own (the "nothing custom" rule: docs/design.md, "Built from
# widgets"). It fails on, in app code:
#
#   - a raw fill that answers hover or a press (`press_fill`, `hover_fill`,
#     `rimmed_*`): a hand-built button or row;
#   - painting on a canvas (`canvas(`);
#   - a rounded box with a fill of its own (`.rounded*` and `.bg(` on one
#     element): a hand-built pill, badge, button or card;
#   - a header's or footer's shadow placed by hand (`header_shadow(`,
#     `footer_shadow(`, `scroll_shadow(`) or a gradient of its own
#     (`linear_gradient(`): every page, pane and dialog casts its shadows
#     from Skaera's `ToolbarView`.
#
# Each is allowed only for drawing that is truly Cubby's own, marked where
# it's drawn with a comment naming one of the kinds below:
#
#   // nothing-custom: <kind>, <why>
#
# within the few lines above the flagged one. The kinds, each with why no
# widget can draw it:
#
#   qr-code     The sign-in QR code: modules painted from the service's
#               code, a picture of data, not a control.
#   game-art    Covers, key art, screenshots and their washes: a game's own
#               pictures, clipped to the card shape they're shown in, with
#               the art's colour behind the window (docs/design.md, the
#               game page).
#   web-view    The store's web view: the page a browser engine renders,
#               placed and clipped where it's drawn.
#   message     A chat message's bubble: what someone said, in a
#               conversation's own look; GTK and libadwaita have no widget
#               for one.
#
# Run with the tests (`cargo test` runs it: crates/cubby/src/view/mod.rs),
# or alone: scripts/check-nothing-custom.sh
set -eu
cd "$(dirname "$0")/.."

ALLOWED="qr-code game-art web-view message"

find crates/cubby/src -name '*.rs' \
    ! -path '*/ui_tests.rs' ! -path '*/ui_tests/*' | sort |
    xargs awk -v allowed="$ALLOWED" '
function marked(file, at,    i, kind, rest) {
    # A marker in the lines above `at` (or on it) allows it, if its kind is
    # one of the allowed.
    for (i = at; i >= at - 12 && i >= 1; i--) {
        if (index(lines[i], "nothing-custom:") == 0) continue
        rest = lines[i]
        sub(/.*nothing-custom:[ \t]*/, "", rest)
        kind = rest
        sub(/[ ,].*/, "", kind)
        if ((" " allowed " ") ~ (" " kind " ")) return 1
        printf "%s:%d: unknown nothing-custom kind \"%s\"\n", file, i, kind
        bad = 1
        return 1
    }
    return 0
}
function check(file,    i, j, from, to, found, line) {
    for (i = 1; i <= n; i++) {
        line = lines[i]
        # Comments say what code does; only code is checked.
        if (line ~ /^[ \t]*\/\//) continue
        why = ""
        if (line ~ /(press_fill|hover_fill|rimmed_[a-z_]*)[ \t]*\(/) {
            why = "a raw hover or press fill: use a widget (Button, a row, ListView)"
        } else if (line ~ /canvas[ \t]*\(/) {
            why = "painting on a canvas: use a widget"
        } else if (line ~ /(header_shadow|footer_shadow|scroll_shadow|linear_gradient)[ \t]*\(/) {
            why = "a shadow placed by hand: cast it from Skaera ToolbarView (top_bar, bottom_bar, scroll)"
        } else if (line ~ /\.rounded(_[a-z0-9]+)?\(/) {
            # The element this is part of: back to where it starts, on to
            # where its children (or the next element) start.
            from = i
            for (j = i - 1; j >= 1 && j >= i - 12; j--) {
                if (lines[j] ~ /div\(\)|img\(|\.child\(|\.children\(|;[ \t]*$/) break
                from = j
            }
            # The last line of a statement (`.bg(..);`) is still part of the element.
            to = i
            for (j = i + 1; j <= n && j <= i + 12 && line !~ /;[ \t]*$/; j++) {
                if (lines[j] ~ /div\(\)|\.child\(|\.children\(|^[ \t]*\}/) break
                to = j
                if (lines[j] ~ /;[ \t]*$/) break
            }
            found = 0
            for (j = from - 1; j <= to; j++) {
                if (j >= 1 && lines[j] ~ /\.bg\(|\.backdrop_blur\(/) found = 1
            }
            # An element kept in a `let` and filled after: `bubble.bg(..)`.
            held = ""
            for (j = i; j >= 1 && j >= i - 12; j--) {
                if (lines[j] ~ /let [a-z_]+ = /) {
                    held = lines[j]
                    sub(/.*let /, "", held)
                    sub(/ = .*/, "", held)
                    break
                }
                if (lines[j] ~ /;[ \t]*$/ && j < i) break
            }
            if (held != "") {
                for (j = to + 1; j <= n && j <= to + 15; j++) {
                    if (lines[j] ~ ("(^|[^a-z_])" held "[ \t]*$") && lines[j + 1] ~ /^[ \t]*\.bg\(/) found = 1
                    if (index(lines[j], held ".bg(") > 0) found = 1
                }
            }
            if (found) why = "a rounded box with a fill of its own: use a widget (Button, Tag, Badge, Avatar, a row)"
        }
        if (why != "" && !marked(file, i)) {
            printf "%s:%d: %s\n    %s\n", file, i, why, line
            bad = 1
        }
    }
}
FNR == 1 && NR != 1 { check(name); n = 0 }
{ name = FILENAME; lines[++n] = $0 }
END {
    if (n > 0) check(name)
    if (bad) {
        print ""
        print "Hand-built controls in app code (scripts/check-nothing-custom.sh says what is allowed)."
        exit 1
    }
}
'
