# Design

How Cubby looks and behaves, and why. Read this before changing the
interface. Rules shared by every Skaera app (window frame, buttons, menus,
dialogs, switches, type, motion timings) are in
[Skaera's design guidelines](https://github.com/Mars7x/Skaera/blob/main/docs/hig.md).
This page covers only what is Cubby's own.

- [Highlights and labels](#highlights-and-labels)
- [Principles](#principles)
- [The window](#the-window)
- [The library](#the-library)
- [The game page](#the-game-page)
- [Installing and adding games](#installing-and-adding-games)
- [Downloads](#downloads)
- [Friends and chat](#friends-and-chat)
- [The shops](#the-shops)
- [Settings and Compatibility](#settings-and-compatibility)
- [Colour](#colour)
- [Type and words](#type-and-words)
- [Motion](#motion)
- [Keyboard and touch](#keyboard-and-touch)
- [Accessibility](#accessibility)
- [Ruled out](#ruled-out)

## Highlights and labels

Use Skaera’s translucent highlights over store colours, artwork and the solid
account menu. Keep game source labels and discounts in pill-shaped tags.

## Principles

- The art is the colour. Covers, and colours taken from them, are the only
  saturated things on screen besides the accent. People know games by their
  art, so the interface stays neutral around it.
- Nothing sits over the art. No buttons, badges or text go on a cover or key
  art, so the picture shows whole and nothing has contrast problems.
- The service is always the truth. The window shows what the background
  service, `cubbyd`, reports. An action shows its result once the service
  confirms it, so a window closed and reopened never disagrees with itself.
- The simplest design wins. Fix a look once in Skaera rather than adding a
  special case to Cubby.
- Nothing pops in. Things fade or move into place.
- The owner chooses the design. A visible change starts as a few mockups, and
  this page describes the one picked.

### Built from widgets

Views compose Skaera's widgets and draw no controls of their own. Header and
footer shadows come from `ToolbarView`.

Only Cubby's own content is drawn by hand, and marked where it's drawn: the
sign-in QR code, game art, the shop's web view, chat bubbles and the line
in the cloud sync diagram.
The check in `crates/cubby/src/view/nothing_custom.rs` flags hand-drawn
controls and cursor overrides. These exceptions cover content only. Skaera
owns the hit target, focus and press feedback around each picture.

- Library covers use `PictureCard`. Cubby supplies artwork, job progress and
  the status line. Compact thumbnails share one size-based crop. Raised
  covers on the game and transfer pages use the same shadow.
- A profile game uses an `ActionRow` with achievement bars below its title.
  Skaera handles the focus, press, hover and navigation indicator.
- Use `ButtonRow` for a single settings action. A row that also displays
  a value or has several actions uses `ActionRow` and the same card palette
  on each neutral button. Only the button responds to a press.
- A locked achievement fades its artwork only. Award labels use the normal
  foreground in high contrast or if gold lacks contrast on the card or page.
- The line between local and cloud saves is part of a sync diagram. Its colour
  conveys sync status. Keep that treatment local to the diagram and use
  Skaera separators between ordinary rows.
- Use `ScrolledWindow` for the sidebar, profile, game, drive picker and
  Flatpak list. The library's virtual grid, Wishlist and Downloads share the
  page overlay so switching between them keeps a single scroll indicator.
- Keep named focus handles across navigation. A virtualized row can be
  unmounted for many frames before Back needs its focus again.
- Submit and Cancel belong in the header for Install, Move and password
  sign-in. Approval and one-time code steps keep a Close button.
- Neutral controls on settings cards use Skaera's card palette. The account
  status selector uses standard segments and the same options as the menu.

## The window

### Sidebar

- It is flush with the window's edge and as tall as the window.
- Places come in four groups: All games and Favourites, then Libraries, You and
  Shop. "Libraries" is where your games are, "Shop" is where you buy them.
- Local shows only once you've added a game of your own.
- Places show no counts. A badge appears only for something that needs you:
  messages and requests waiting, downloads left, wishlist games on sale. While
  nothing waits, Friends has an Online tag if a friend is online.
- The current download sits at the foot and opens Downloads. It's hidden while
  Downloads is open.
- The rows are there from the first frame, as last shown, rather than arriving
  with the service.

### Narrow windows

The smallest window is 360 by 294 points.

| Below | What changes |
| --- | --- |
| 600 points | The sidebar becomes a page of its own, and a place opens over it with Back |
| 550 points of page | A game's tabs move to a bar at the foot |
| A phone's width | Toolbar highlights keep their desktop corners, covers go two across, a game's cover shrinks to 112 by 168, dialogs become sheets |

A conversation opens over the friends list when the two don't fit side by side.

### Page width

Downloads and a game's page keep to one centred column, at most 920 points
wide, since stretched rows are hard to read. Only the library grid uses the
full width.

## The library

- Covers are portrait, 3:4, about 200 points wide with 24 points between cards.
  They grow or shrink to fill the row at any window width.
- Each cover sits on a card of its game's own colour, the one its page opens
  in. A game that isn't installed is faded, on a grey card.
- A cover stays still under the pointer, and sinks in under a press. Nothing
  appears over it. It opens the game's page, which is where you act.
- Under the cover is the title, on one line. A second line shows only
  when something is under way or waiting, such as "Update ready" or a download
  bar. It never shows size or play time.
- The store's name shows as a small tag only where stores mix.
- Installed games come first in the chosen order, then the rest.
- Search needs every typed word to be in the title, in any case.

## The game page

From the top:

1. The header, with Back and the window buttons.
2. The cover, whole, as a rounded card (172 by 258). Wide art shows 300 wide. A
   game with no art gets a card with a gamepad.
3. Beside it: the title, the store and platforms, the main button, favourite
   and More, then time played, last played and size.
4. The tabs, and the open tab.

This keeps Play and the main figures on the first screen at every size.

### The main button

One accent button shows the next step:

| State | Button |
| --- | --- |
| Not installed | Install |
| Installed | Play |
| An update waits for you | Update, with Play without updating in More |
| Installing or updating | Fills as it goes, with Pause beside it |
| Getting ready | "Starting…", with a small stop button |
| Running | Stop, in a plain fill |

- Starting shows its steps on a card under the title, with Show log. A first
  start can take minutes, and each step shows it's working.
- The button becomes Stop, and play time counts, only once the game's own
  program runs.
- Stop doesn't ask first. A press means stop.
- More lists only what applies to this game.

### The game page's colours

They are worked out from the art in `crates/cubby/src/view/art_colours.rs`, and
checked for contrast, so they work over any art in dark and light:

- The page is the art's average colour, toned down and kept dark in the dark
  palette.
- Text has at least 7:1 contrast. Quiet text and the accent have at least 4.5:1.
- The accent is the art's most colourful part, adjusted until it reads. Grey art
  gets Cubby's teal.
- On a phone, Back and the tabs float over it in a lighter shade of the page's
  colour, or a deeper one in the light palette, so they stand out from it.

### Tabs

Skaera draws the selected highlight and floating surface. Game artwork
provides the surrounding palette and the checked contrast for secondary text.

- The tabs are settled when the page opens, so none arrives late. A tab with
  nothing in it says so.
- Every game has Overview and Settings. Steam and Epic games have Achievements,
  Steam games have News. Saves, Add-ons and Workshop show where they apply.
- A game's own setting wins over its store's.
- Add-ons can also be ticked in the install dialog.
- Achievements list the unlocked ones newest first, then the locked ones with
  the rarest last. One you have that under 5% of players have is gold. A hidden
  one stays hidden until unlocked.

### Cloud saves

Losing a save is what players fear most, so the Saves tab is plain about it:

- It opens with one sentence on where the saves stand, and the one action that
  moves them on.
- This computer and the cloud sit side by side, each marked Up to date, Newer or
  Older, with its time.
- Backups are listed below, each with Restore. Restoring asks first, and says
  the current saves are backed up.
- A game no service syncs still has the tab, with its save folder and Back up
  now.
- If a sync replaced or skipped saves, a notice stays under the title on every
  tab until dismissed.

## Installing and adding games

- Install opens a dialog about where the game goes, the one real choice. It
  shows each drive's room and this game's share of it.
- A drive needs room for the game plus 500 MB. One without it is greyed out and
  says what it needs.
- Move… opens the same dialog.
- Add game asks one thing at a time, with good guesses filled in.
- A cover for your own game is used only on an exact name match. The wrong
  game's picture is worse than none.

## Downloads

- The running job is a banner over its game's colours.
- Then come updates waiting to be asked for, Up next and Finished.
- Each row offers the one next step that makes sense for it. A failure says why
  in the error colour, with Retry.
- The service decides the queue order asynchronously. A queued job uses
  Skaera's `ProgressRow`, `DragIcon` and drop feedback. Resolve both job IDs
  against the live queue on drop and ignore jobs that left it. Keep Move up
  available to keyboard users. `OrderedRows` requires an immediate local
  reorder, which the service cannot guarantee.

## Friends and chat

- Friends is a place in the sidebar, since chat needs room. Every service's
  friends are together, each marked with its service.
- Friends are grouped by how recently they were online. One shows as online
  only when the service says so.
- Your picture at the header's end opens a card with your status and profiles.
- A friend's profile is a page like a game's, with the games you both have.
  Removing a friend asks for confirmation by name. Cancel has initial focus.

## The shops

- The real website shows inside Cubby, edge to edge and signed in. Its own
  header and footer are hidden.
- The window takes the shop's colours while it shows, dark whatever the
  desktop's style, so nothing grey sits beside the site.
- Back, Forward and Reload are in the header.
- Links keep the arrow. Text, resize and drag areas use their usual cursors.
  Skaera's `ScrollGlide` handles wheel motion. The web bridge converts the
  movement to whole pixels. Turning animations off finishes pending motion
  immediately and settles the page colours.
- On the page of a game you own, a bar at the foot has Play or Install.

## Settings and Compatibility

- A service is on while you're signed in, and shows nothing when you're not.
  Someone who plays only their own games sees a launcher for those.
- Signed in, its parts (games, shop, friends) each have a switch.
- Compatibility opens with whether Windows games run, in plain words. The tools
  behind that come after.
- A chosen Proton build that's gone stays listed, marked "(not installed)".
- After you install Gamescope or MangoHud, a banner offers to restart Cubby,
  because Flatpak shows them only to a fresh start. It waits for a running
  game.

## Colour

- Surfaces, hover and selection are grey. The accent marks the main action,
  switches, progress and focus.
- The accent follows the desktop's, in the same hue but a little softer. On a
  game's page it comes from the art.
- Dark mode stays dark, even over bright art or a bright site.
- Menus and dialogs are solid.
- High contrast keeps its own palette, over any colour from art.

Values live in `crates/cubby/src/theme.rs` and Skaera's `style.rs`.

## Type and words

- Plain words first, the tool's name second: "Frame rate overlay", with
  MangoHud in the small print.
- Facts read as words: "41 hours", "Yesterday", "Installed today, 2.1 GB".
- Sizes are decimal (1 GB is 1,000 MB), as the stores show them.
- A value not known yet says "Checking…" rather than show a guess.
- A refusal says why: under the buttons on a game's page, elsewhere in a notice
  at the window's foot for six seconds.
- A menu row that can't apply is left out, not greyed.
- Game titles use Skaera's `TITLE_1` on wide pages and `TITLE_2` on phones.
  Game statistics use `TITLE_2` and `TITLE_3` respectively.

## Motion

- Pages, tabs, profiles and conversations fade in and rise a little. The page
  you leave goes at once, so nothing waits for it.
- In tabs and toggle groups the chosen fill slides to the next one.
- Covers fade in as they load, the top row first and each row from left to right.
- A row joining a list opens its gap, then fades in. Leaving is the reverse.
- The window's colours blend when it moves into a shop or a game's page.
- A slow frame holds motion back rather than skipping ahead.

## Keyboard and touch

Every shortcut is listed in Keyboard shortcuts (Ctrl+?) and in
[Using Cubby](usage.md#keyboard-shortcuts). None needs an F key.

- Tab moves between parts of the window. The arrow keys move to the nearest
  control and reach everything.
- A page opens on its main control: Play or Install, or a profile's first. Going
  back returns to what it was opened from, scrolled into view.
- Escape undoes one thing at a time: a menu, a dialog, a field's text, the page,
  then the search.
- With a dialog or a menu open, shortcuts do nothing to the page behind it.
- Enter in a dialog presses the control in use, or the dialog's main button when
  none is.
- A shop's page is a Tab stop. Its site has every key but Cubby's own, and Ctrl+L
  leaves it.
- Back and Forward stay within the current place. Back from a game returns to
  where it was opened. Changing a tab isn't a step.
- A swipe right goes back and a swipe left goes forward, the page following the
  fingers. Not on a shop's page, which scrolls sideways itself.
- Links, controls and shop links use the ordinary arrow. Text uses the I-beam.
  Keep specialized cursors for resizing and dragging.

## Accessibility

- The focused cover gets an accent outline that follows its card. It shows only
  while you use the keyboard.
- With the desktop's animations off, everything happens at once.
- Status is said in words as well as colour, such as the Online tag.
- Buttons with only an icon have a name for screen readers and a tooltip.
- A cover says what it shows: not installed, downloading, an update, a favourite,
  its store.
- Errors, a start's steps, new messages and a search with no match are read out.
- A button that can't be used says so, and Tab passes it.

## Ruled out

Tried or proposed, and decided against. Don't bring these back unless the owner
asks.

| Idea | Why not |
| --- | --- |
| Play or Install over a hovered cover | Clutter over the art |
| A "Continue playing" shelf | The grid stays clean |
| Counts beside sidebar places | Noise when nothing needs doing |
| Filter buttons over the library | Installed games come first instead |
| Backdrop blur outside floating tab pills | Solid surfaces keep menus and controls legible over artwork |
| Friends as a panel from a header button | Chat needs room |
| Shops as links to the browser | The store shows inside Cubby |
| A sidebar floating over the page | It's flush, or a page of its own |
| A Cubby overlay inside games | See [decision 0019](decisions.md#0019-in-game-overlays) |
