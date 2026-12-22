# Skiff's human interface guidelines

The rules Skiff's interface is built to, and the reason for each. Read
this before changing how Skiff looks or behaves.

Skiff is built on [Skaera](https://github.com/Mars7x/skaera), a UI toolkit
shared with Aera, a file browser. Most rules live in
[Skaera's guidelines](https://github.com/Mars7x/skaera/blob/main/docs/hig.md):
the window frame, buttons, menus, dialogs, switches, scrollbars, the focus
ring, motion timings, colours and type. This page repeats a shared rule
only where Skiff depends on it. Otherwise it covers what is Skiff's own: a
library of games, their pages, downloads, friends and the shops.

If the code and this page disagree, one of them is wrong: fix it, or ask.
How the code is organised is in [engineering.md](engineering.md).

## Principles

- **The art is the colour.** Cover art, and the colours worked out from
  it, are the only saturated things on screen besides the accent.
  *Why:* games are recognised by their art, so the interface stays neutral
  around it.
- **Nothing sits over the art.** No buttons, badges, text or frosted
  controls go on a cover or on key art. *Why:* you should always see the
  whole picture, and controls over art had contrast problems.
- **The cleanest design wins.** Between two ways of doing something, pick
  the simpler one that is easier to maintain. Fix a look once in Skaera
  rather than adding a special case to Skiff. *Why:* one rule stays
  consistent; many exceptions don't.
- **The service is always the truth.** The window shows what `skiffd` (the
  background service) reports. An action shows its result once the
  service confirms it, not before. *Why:* a window closed and opened again
  never disagrees with itself.
- **Every control is a Skaera widget.** Skiff draws no buttons, rows or
  menus of its own (see [Built from widgets](#built-from-widgets)).
  *Why:* one look and one behaviour, keyboard and screen readers included,
  across every app on Skaera.
- **Nothing pops in.** Things fade or move into place. With GNOME's
  animations turned off, everything happens at once. *Why:* motion shows
  where something came from; without it, changes feel abrupt.
- **Mockups first.** A visible change starts as a few options drawn as
  mockups. The owner picks one, and this page records it
  ([Chosen from mockups](#chosen-from-mockups)). *Why:* design choices are
  the owner's, and cheaper to try in a mockup than in code.

## The window

### Sidebar

- **The sidebar runs the window's full height, flush with its edge.** It
  is never a floating card, and never a panel over the page on a dimmed
  background (a scrim). *Why:* it reads as part of the window, as in
  GNOME's own apps.
- **Places come in four groups:**
  - All games and Favourites.
  - **Libraries:** each service you're signed in to (Epic Games, Steam),
    then Local once you've added games of your own.
  - **You:** Friends and Downloads.
  - **Shop:** each service's shop, and its wishlist.

  *Why:* "Libraries" (where your games are) reads apart from "Shop" (where
  you buy).
- **No numbers beside places.** A place shows its name only, never how
  many games it holds. *Why:* counts are noise when nothing needs doing.
- **Activity badges stay.** Friends shows how many messages and requests
  wait (or an "Online" tag while a friend is online), Downloads how many
  jobs are left, and a wishlist how many of its games are on sale. *Why:*
  each flags something that needs your attention.
- **The current download sits at the sidebar's foot**, as a card that
  opens Downloads. It's hidden while Downloads is open. *Why:* downloads
  carry on with the window closed, so on reopening you see at once what's
  happening.
- **The sidebar's header holds the app's name and the main menu:**
  Settings (Ctrl+,), Keyboard Shortcuts (Ctrl+?) and About Skiff. *Why:*
  that's where GNOME's apps keep them.

### Header bars and window buttons

- Every page has a header bar 56 points high, as tall as the sidebar's.
  Both move the window when dragged.
- Close, Minimize and Maximize follow GNOME's button layout: shown where
  GNOME shows them, at the start or end as GNOME places them.
- A double click on a header's empty space does what GNOME is set to do
  (maximize by default). A press on a header button can drag the window,
  but never counts towards a double click.
- A header casts a soft shadow only once content has scrolled under it.
  *Why:* the shadow says there's more above, and only then.

### Adaptive layout (phone widths)

Skiff works at a phone's width, as GNOME's adaptive apps do. The window
can be as small as 360 × 294 points.

- **Below 600 points wide, the sidebar becomes its own full-screen page.**
  Choosing a place pushes that place's page over it, with Back in its
  header (also Alt+Left, Escape or Backspace). The window opens on the
  library; Back shows the sidebar.
- **Below 550 points, a game's tabs move to the foot** as a bar, each tab
  its icon over its label.
- **On a phone:** covers are smaller, two across. A game's page is one
  column, with a smaller cover (112 × 168) beside the title and Play
  nearly the page's width. Dialogs become sheets that rise from the foot.
- **A conversation is pushed over the friends list** when the two don't
  fit side by side.
- Pages narrower than 560 points have 20 points of padding instead of 32.

*Why:* the same widgets and the same moves at every size, and nothing is
cut off at the narrowest.

### Page width

- Downloads and a game's page keep their content in one centred column,
  at most 920 points wide. *Why:* on a wide or ultrawide screen, margins
  read better than stretched rows.
- The library grid alone uses the full width, to show more covers across.

## Keyboard, focus and pointer

- **The arrow keys reach everything.** They move the focus to the nearest
  control in that direction: sidebar places, covers, buttons, tabs, rows.
  A widget with arrows of its own (a list, a menu) uses them first and
  passes them on at its edges. *Why:* getting around by keyboard should
  feel quick, and it prepares Skiff for controller navigation later.
- **Tab and Shift+Tab move between sections:** the sidebar, the header
  bar, the page and any bar at the foot. Not through every control.
- **The focus ring is a lift and an accent outline.** The focused item
  rises a little, as it does under the pointer, and gets a thin accent
  outline just outside its own corners. A cover's ring is a rounded
  rectangle round its card, never a capsule. The ring shows only while
  you use the keyboard. *Why:* the lift reads from across a room, and the
  outline follows the item's real shape.
- **Escape goes back**, or closes what's open. Escape and Backspace also
  leave a game's page or a profile.
- **A swipe goes back or forward** where there's a page to go to: right for
  back, the page following the fingers off the one under it, a game's art
  fading with it; left for forward, the next page coming in over this one
  the same way. Not on a shop's page, whose site scrolls
  sideways itself.
- **Back and Forward stay within the current place.** The mouse's back and
  forward buttons, Alt+Left and Alt+Right never jump to another sidebar
  place; choosing a place starts its history afresh. Back from a game
  returns to the place it was opened from. Changing a game's tab isn't a
  step. On a shop, they move through the shop's own pages. *Why:* these
  are the buttons people already reach for, without stepping back through
  every tab click.
- **Only links show the hand cursor.** Buttons, rows, switches and covers
  keep the arrow, as in GNOME's apps. A shop's page shows whatever cursor
  its site asks for. *Why:* the hand means "this goes somewhere else".
- **Every shortcut is listed in Keyboard Shortcuts** (Ctrl+?). No action
  needs an F key.

## Motion

Skiff uses Skaera's motion: one easing curve, the same durations
everywhere, and springs only for presses. Skaera's guidelines list the
timings.

- **Pages, tabs, profiles and conversations come in fading and rising a
  little**, in place of the last one. The page you leave goes at once, and
  the header stays still. *Why:* nothing waits on the page being left.
- **Choices fill in place; nothing slides.** A chosen tab, filter or
  sidebar place fades its fill in where it is, while the old one fades
  out. Tabs and the accent buttons (Play, Install, Sign in) spring when
  pressed; sidebar places only fade, with no spring. *Why:* a highlight
  sliding between choices ran into the hover fill already under the
  pointer, and always looked glitchy.
- **Rows join and leave lists smoothly.** A new download, a save notice or
  a banner opens its gap, then fades in. Leaving, it fades, then its gap
  closes.
- **Content that loads fades in**, pictures included.
- **The window's colours blend** when moving into a shop's colours, onto a
  game's page, or between dark and light.
- A slow frame holds motion back rather than skipping ahead.
- With GNOME's animations off, all of it happens at once.

## Colour

- **Neutral greys, with one accent.** Surfaces, hover and selection are
  grey. The accent marks the main action, a switch that's on, progress
  and the focus ring.
- **The accent follows the desktop's.** Skiff reads GNOME's accent colour
  and uses the nearest of Skaera's nine muted accents, in its dark or
  light shade. *Why:* a muted accent sits better with the greys, and Skiff
  and Aera share it.
- **On a game's page, the accent comes from the game's art** (see
  [The game page's colours](#the-game-pages-colours)).
- **Dark mode stays dark.** Colours taken from art, or from a shop's site,
  stay dark in the dark palette, even over bright art. *Why:* a bright
  page in dark mode is hard on the eyes.
- **Frosted glass only where there's blur beneath.** Menus, dialogs and
  popovers are solid. They're frosted (blurred and tinted) only over a
  game page that blurs its art. There's no "Liquid Glass" look: no
  refraction, glassy rims or jelly motion. *Why:* blur earns its place
  only over something worth seeing through.
- **Blur is off by default.** Settings, Appearance, Blur turns it on. With
  it off, a game's page shows its art's flat colour and every surface is
  solid. *Why:* the flat colour reads cleaner, and blur is costly on some
  machines.
- **Skiff follows GNOME's dark or light style, accent and high contrast**
  as they change. High contrast keeps its own palette, and colours from
  art give way to it.

Colour values live in `crates/skiff/src/theme.rs` and Skaera's `style.rs`.

## Words and type

- **Plain words first, the tool's name second:** "Frame rate overlay",
  with MangoHud in the small print. *Why:* say what a thing does in a
  player's words.
- **Never "·" (a middle dot) as a separator.** Join with words or commas:
  "Epic Games and Steam", "Installed today, 2.1 GB". *Why:* words read
  better, and the dot was asked to go.
- **Facts read as words:** "41 hours", "Yesterday", "42.1 GB".
- **Sizes are decimal** (1 GB is 1,000 MB). *Why:* the stores and GNOME
  use decimal units; mixing would make one game look two sizes.
- **Values not known yet say so** ("Checking…") rather than show a guess.
- **A refusal says why:** on a game's page, in a line in the error colour
  under the buttons; elsewhere, in a notice at the window's foot for six
  seconds. *Why:* a button that seems to do nothing is worse than one that
  explains.
- **No disabled menu rows.** A row that can't apply is left out.
- Sentence case for labels and headings. British spelling: colour,
  favourite, licence.
- **Type is Inter**, in Skaera's scale (libadwaita's): Medium for labels,
  Regular for secondary text, Semibold for titles only. A game's name on
  its page (40 points, 24 on a phone) is the one size of Skiff's own.

## The library

- **A grid of portrait covers** (3:4, as the stores supply them), about 200
  points wide, with 24 points between their cards both ways. The covers
  share the row's width, so it's full at any window size; how many are
  across changes to keep them near 200. A phone has two across, 12 points
  apart. *Why:* box art is how people recognise a game. Covers of one fixed
  size were tried, and left wide empty gaps at some window sizes.
- **Each cover sits on a card of its game's own colour**, worked out from
  its art: the colour its page opens in. A game that isn't installed sits
  on a grey card, faded, its title muted. Until its colour is read, a card
  is grey.
- **A cover lifts 3 points under the pointer**, or with the keyboard's
  focus. Nothing appears over it.
- **No buttons over covers.** A cover opens its game's page, and the page
  is where you act. *Why:* a Play button over the cover was tried, and
  dropped as clutter over the art.
- **Under the cover:** the title, on up to two lines, then a second line
  only when something is under way or waiting: "Update ready"; a download
  bar with "Downloading", "Paused" or "Queued"; or a spinner with
  "Uninstalling…", "Checking files…" or "Moving…". Never the game's size
  or play time. A favourite has a small heart there, a mark rather than a
  button.
- **The store's name shows as a small tag** under the cover only where
  stores mix (All games, Favourites). *Why:* in a store's own library it
  would say the same word under every cover.
- **Installed games come first**, in the chosen order, then those not
  installed. There are no filter buttons. *Why:* what can be played is
  what people look for first.
- **No "Continue playing" shelf** above the grid. *Why:* it was tried and
  dropped; the grid stays clean.
- **The header has Search, Sort and Add game.**
  - **Search** opens a bar under the header. Ctrl+F, or typing anywhere
    over the library, opens it too. It filters as you type: every word
    you type must appear in the title, ignoring case. Escape empties the
    field, then closes the bar.
  - **Sort** orders by title, recently played, most played or size on
    disk. Skiff remembers the choice.

## The game page

### Layout

From the top, inside the centred column:

1. **The header:** Back (a plain arrow) and the window buttons.
2. **The cover**, whole, as a rounded card (172 × 258). A game with only
   wide art shows that instead, 300 points wide. One with no art shows a
   card with a gamepad.
3. **Beside the cover:** the title (large and heavy), the store and
   platforms in plain words, then the main button, the favourite and More,
   then the figures that matter: played (in the accent), last played, and
   size on disk.
4. **The tabs**, then the open tab's content.

*Why:* the cover is what people know a game by. Beside the title, it keeps
Play and the figures on the first screen at every size.

### The main button

Each page has one accent button, shaped as a capsule. It shows the one
next step:

| State | Button |
| --- | --- |
| Not installed | Install |
| Installed | Play |
| An update waits for you to ask | Update. More then offers Play without updating |
| Installing or updating | The button fills as it goes, with Pause beside it |
| Getting ready to start | "Starting…" with a spinner, and a small stop button beside it |
| Running | Stop, in a plain fill with a square icon |

- **Starting shows its steps.** A card under the title ticks off what the
  runner reports: setting up umu-launcher, downloading Proton, updating
  the game runtime, creating the game's Windows files, applying fixes,
  installing Windows runtime libraries, then starting the game, with Show
  log. *Why:* a first start can take minutes; seeing each step is the
  difference between waiting and wondering whether it worked.
- **Play time counts only once the game's own program runs**, and only
  then does the button become Stop.
- **Stop stops the game at once, without asking.** *Why:* the button where
  Play was is where people look to quit, and a question would be one more
  step for something they meant.
- **More** offers only what applies to this game: Play without updating,
  Show game files, Add to (or Remove from) app grid, Check and repair
  files, Move…, Uninstall, and Remove from library for your own games.

### The game page's colours

The page's colours are worked out from its art
(`crates/skiff/src/view/art_colours.rs`). Each is checked for contrast as
it's chosen, so they work for any art (white, black, grey or neon), in
dark and light:

- **The page** is the art's average colour, kept within a band of
  lightness (dark in the dark palette) and toned down. It deepens a little
  towards the foot.
- **Text** is held to 7:1 contrast on the page; quiet text and the accent
  to 4.5:1.
- **The accent** is the art's most colourful part, adjusted until it reads.
  Grey art has no hue to take, so it gets Skiff's teal.
- The accent runs through Play, the chosen tab, the played figure,
  progress bars and switches.
- **With Blur on**, a blurred copy of the art fills the page behind
  everything, washed towards the page's colour, and the sidebar becomes a
  darker see-through panel over it.

*Why:* each game's page feels like its own, and nothing taken from art is
ever hard to read.

### Tabs

- **A game's tabs are settled when its page opens**, so none arrives late:
  - every game: Overview and Settings;
  - Saves: a store's games whose cloud saves it keeps, and every
    installed game;
  - Steam and Epic games: Achievements;
  - Steam games: News;
  - Add-ons and Workshop: when the store says the game has them.

  A tab with nothing in it says so. *Why:* tabs popping in after the page
  opened felt unfinished.
- **Overview** opens first: the store's description, play time, how far
  through its achievements, details (what runs it, its ProtonDB rating,
  cloud saves, and the store page with Open in browser) and the game's
  folder.
- **Settings** holds the game's Proton version (or that a Linux game runs
  directly), launch options, what runs while playing, and updates ("Same
  as Steam", "Automatically" or "Only when I ask"). A game's own choice
  wins over its store's. Launch options are a field that saves itself
  half a second after you stop typing.
- **Saves (cloud saves)** opens with where the saves stand, in a sentence ("Your saves
  are in sync"), and the one action that moves them on (Sync now, Bring
  it down now, Send them now). Then this computer and the cloud side by
  side, each marked Up to date, Newer or Older, with when it was saved.
  Then earlier saves from this computer, each with Restore. A game no
  service syncs still has Saves: where its files are (found from
  Ludusavi's list of save locations, or chosen by you), with Back up now.
  *Why:* saves are what players fear losing, so the tab says plainly which
  side is newer and what will happen.
- **Restore asks first**, saying the current saves are backed up before
  the restored one replaces them.
- **A save notice** under the title, on every tab, reports a sync that
  replaced or skipped saves, until you dismiss it.
- **Add-ons** lists DLC you own and optional content, each with Install or
  Remove. They can also be ticked in the install dialog.
- **Achievements** start with a progress card, then Unlocked (newest
  first) and Locked (most common first, so the rarest come last). A rare
  one (under 5% of players) shows in gold. A hidden one you haven't
  unlocked stays hidden.

## Installing and adding games

- **Install opens a dialog** asking where the game goes: the download
  size, the installed size and the room left; the drives, each with a bar
  of what's used and this game's share; the folder; then Install, or Add
  to queue while another download runs. Add-ons can be ticked under the
  drives. *Why:* where a game goes is the one real choice in installing
  it, so the dialog shows what each drive can take before you choose.
- A drive without room for the game plus 500 MB is greyed out, saying what
  it needs.
- Escape, the close button or a click outside closes the dialog; there's
  no Cancel.
- **Move…** opens the same dialog to move an installed game.
- **Add game asks one thing at a time:** Flatpak or Program. Flatpak lists
  the installed Flatpaks filed as games. Program opens the file chooser,
  then asks only the title, guessed from the file name. Whether it needs
  Proton is read from the file. Dropping a program on the window adds it
  the same way. *Why:* one question at a time, with good guesses filled
  in.
- **Your own games get cover art** from the Steam store for the game of
  the same name, only on an exact match (ignoring case, spacing and marks
  like ™). *Why:* the wrong game's picture is worse than none.

## Downloads

- **The running job is a banner over its game's colours:** the cover,
  where it's going, the title, a large percentage, a thick bar, the size
  done, speed and time left, with Pause and Cancel.
- **Updates waiting for you to ask** are listed, each with Update, and
  Update all.
- **Up next** can be reordered by dragging, or with Move up. A job for a
  game being played says "Waits until you stop playing".
- **Finished** says what each job did and when ("Installed today, 2.1 GB"),
  with Play. A failed one says why in the error colour, with Retry (and
  Choose drive for an install that ran out of room).
- **The header has the download speed limit, Pause all and Check for
  updates.** Check for updates asks every store now, instead of waiting
  for its hourly check. It says "Checking…" until they answer, then "Up to
  date" for a moment if nothing has an update.

*Why:* each row offers the one next step that makes sense for it, and a
failure says what to do about it.

## Friends and chat

- **Friends is a place in the sidebar**, not a panel from a header
  button. *Why:* chat needs room, and a sidebar place is simpler.
- **It has three tabs:** Chats (friends and group chats, latest first),
  Friends, and Requests (with Accept, Decline and Cancel, and anyone
  blocked).
- **Friends are grouped** Playing, Online now, Recently online, Today, This
  week and Earlier. A friend shows as online only when the service says
  so. *Why:* an honest "last online" beats a green dot that may be wrong.
- **Your picture sits at the end of the header** while a service with
  friends is signed in. It opens a card with your name, your status
  (Online, Away, Do not disturb, Appear offline) and each account's
  profile.
- **A friend's profile is its own page**, like a game's: their picture,
  name, last online, achievements, mutual friends and the games you both
  have, each with two bars (theirs and yours). A game can be compared
  achievement by achievement. A private profile says so.
- Messages are kept only in memory, never on disk.

## The shops

- **Each store's own website shows inside Skiff**, not in your browser:
  Epic Games Store and Steam Store, under Shop. *Why:* the real store,
  with its search, sales and checkout, without leaving Skiff.
- It opens signed in to the account Skiff uses.
- The site runs edge to edge. Back, Forward and Reload sit at the start
  of the header, and stay within that shop.
- **While a shop shows, the window takes the shop's colours**, dark
  whatever the desktop's style. *Why:* nothing grey sits beside the site.
- The site's own header and footer are hidden. Links that leave the
  store's sites open in your browser.
- On a game you own, a bar at the foot says it's in your library, with
  Play (or Install) and Open its page.
- **The wishlist** lists what's on sale first.

## Settings and Compatibility

- **Settings is one dialog** with two pages, General and Compatibility,
  opened from the main menu or with Ctrl+,. On a phone it's a sheet with
  tabs at its foot.
- **General:** Integrations (each service, with Sign in, or who's signed
  in and Sign out), where new games are installed, the speed limit,
  automatic updates for each store, what new games start with, and Blur.
- **A service is on while you're signed in**, with no switch of its own.
  Its parts (games, shop, friends) each have a switch. Off, nothing of it
  shows. *Why:* someone who plays only their own games sees a launcher for
  those, not one waiting for an account.
- **Steam's sign-in** takes a name and password, or a QR code for the
  Steam app, then Steam Guard. To see games your own Steam client
  installed, choose its folder there.
- **Compatibility** opens with where things stand: "Windows games need
  Proton" with Set up now, or "Ready for Windows games". Then the extras
  (Gamescope, MangoHud, GameMode), each saying what it does and whether
  it's installed, with how to install it if not. Then what runs Windows
  games: umu-launcher, the Steam Linux Runtime and each Proton build.
  *Why:* the page is about whether Windows games run, in plain words.
- **The Proton menus** offer "Default (GE-Proton)" first, then every
  installed build that has Wine's Wayland driver, newest first. A chosen
  build that's gone stays listed, marked "(not installed)".
- **After you install an extension**, a card asks you to restart Skiff,
  as Flatpak shows new extensions only to a fresh start. While a game
  runs, the restart waits until it has closed and its saves are up.
- **A row with a switch takes the click across its whole width.** Other
  rows don't light up as a whole; only their control does. *Why:* only
  what will act is lit.

## Menus, dialogs and notices

These are Skaera's and follow its guidelines. What Skiff relies on:

- Menus open on the press, with no arrow. A click outside closes one and
  does nothing else.
- Dialogs keep their title and ways out in a header bar. A form has
  Cancel and its action; others a close button. A question whose answer
  can't be undone (Uninstall, Leave) tints that answer red and starts
  with the keyboard on Cancel.
- On a phone, dialogs are sheets from the foot.
- **About Skiff** shows the whale, the version, what's new, system details
  to copy into a bug report, and credits.

## Built from widgets

- **Views compose Skaera's widgets and draw no controls of their own.**
  Rows are `ActionRow`s, groups `PreferencesGroup`s, menus `MenuButton`s,
  fields `Entry`s, links `LinkButton`s, and so on. Shadows come from
  `ToolbarView`, never placed by hand.
- `scripts/check-nothing-custom.sh`, run by `cargo test`, fails on a
  hand-made hover fill, painting on a canvas, a rounded box with its own
  fill, or a hand-placed shadow.
- **Only Skiff's own content is drawn by hand**, each marked where it's
  drawn: the sign-in QR code, game art (covers, key art and their cards),
  the shop's web view, and chat bubbles.
- A test checks that Skiff's views never set the hand cursor themselves.

*Why:* one look and one behaviour across every app on Skaera, and a fix to
a widget reaches them all.

## Ruled out

Tried or proposed, and decided against. Don't bring these back unless the
owner asks.

| Idea | Why not |
| --- | --- |
| A highlight that slides between choices | It ran into the hover fill under the pointer and always looked glitchy |
| Play or Install buttons over a hovered cover | Clutter over the art; the game's page is where you act |
| A "Continue playing" shelf above the grid | The grid stays clean |
| Counts beside sidebar places | Noise; only badges that need attention stay |
| Filter buttons over the library | Installed games come first instead |
| "Liquid Glass" (refraction, glassy rims, jelly springs) | Not wanted; frosted blur only, and only over art |
| Frosted controls or text over key art | Contrast problems, and the art should show whole |
| Blur as the game page's default look | The flat colour reads cleaner |
| Friends as a panel from a header button | Chat needs room; it's a sidebar place |
| Shops as links to the browser | The store shows inside Skiff instead |
| A sidebar floating over the page | The sidebar is flush and full height; on a phone it's a page |
| A Skiff overlay inside games | On hold until GNOME has an official way to draw over a fullscreen game ([0019](decisions/0019-in-game-overlays.md)) |

## Chosen from mockups

Each design was picked from mockups, and comments in the code refer to
these letters.

| Area | Option |
| --- | --- |
| Overall layout | Direction A: Aera's sidebar and a cover grid |
| Library | 1 (large portrait covers); G (each on a card of its game's colour) |
| Game page | K (cover beside the title, accent from the art); D (art whole as a card, washed behind with Blur on) |
| Update in place of Play | B |
| Starting card | K |
| Install dialog | Q |
| Downloads | V |
| Compatibility restart card | C |
| Saves tab | O; backups AD; restore AE; save notices AF |
| Stop | AG |
| Proton on Compatibility | AJ, AL |
| Add-ons tab | X |
| Achievements | AB |
| Friends | AT, AW, DP, DV; account card DU; status BD |
| Profiles | AZ (a friend's), BA (private), BE (yours), BF (games), BG (compared) |
| Shop | BB (the site in the window), BC (owned-game bar) |
| Integrations | BJ |
| About | A |
| Steam folder | FA |
| Focus ring | C (lift and accent) |
