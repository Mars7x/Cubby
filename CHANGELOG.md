# Changelog

What changed in Cubby, newest first.

## 2026.12.27

Dialogs, menus, switches and tabs move more calmly, and covers fade in from left to right.

### Changed

- Each row of covers fades in from left to right.
- Dialogs, menus and switches settle with hardly any bounce. So does the highlight that
  slides between tabs.
- A tab's icon rocks only as the highlight runs into it, and as hard as that was going.

### Fixed

- `scripts/install-flatpak.sh` works on Ubuntu.

### Known problems

- Another program on your computer could cut Cubby off from the desktop with a malformed
  message ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)).

## 2026.12.26

### A new name

- Skiff is now Cubby, with a bear for its icon.
- `scripts/move-from-skiff.sh` brings over your games, saves and settings. You
  sign in to Epic and Steam again once.

### ARM computers

- Cubby runs on 64-bit ARM Linux, with a Flatpak of its own.
- Windows games run with Proton for ARM, beside Steam's own ARM client.
- Linux games made for x86 run through FEX, Valve's translator, which Cubby
  installs from Steam when first needed. A game's ARM build is used if it has one.
- Only what works on ARM is offered: no MangoHud, and no Proton made for x86.

### The window

- Pages scroll more smoothly, and what's under the pointer lights up once they stop.
- The keyboard's focus ring hides after three seconds with no key pressed. The next key
  shows it again.
- The scroll bar is thinner and lighter, and squashes against its end as a page
  bounces.
- A menu too tall for the screen scrolls right to its edges, with the scroll bar
  showing.
- Swipe right to go back and left to go forward, with two fingers on a touchpad
  or one on a touchscreen. The page follows your fingers.
- Highlights under the pointer are equally clear everywhere, quicker, and always
  rounded. What's chosen lights too.
- Dragging any button in the header moves the window, the menu's and Close too. Menus
  open as you let go.
- Everything that scrolls bounces at its ends, on a touchpad or a touchscreen.
- New icons, shared with Jellyfiche and Henday. In the sidebar, Steam and Epic Games
  have their logos in outline, and their shops a bag with the logo's mark.
- The arrow keys go to what's nearest: up from your profile to Back, along the header
  from end to end, and straight back to what you left. They move along tabs without
  opening them, and Enter opens one.
- The focus ring goes round a whole row on a card.
- The download at the foot of the sidebar keeps its size as it runs, and lights with
  round corners.
- Search has no × in it. Escape empties it, and closing it no longer lights what's
  behind.
- Every button with only an icon says what it does when the pointer rests on it.
- Places in the sidebar no longer show counts. Badges for messages, downloads and
  sales stay.
- Settings and the account card are dark grey rather than black, as other dialogs
  are.
- The line beside the sidebar on a game's page is gone. A page sliding in or out has
  it on its own edge instead, as in Jellyfiche.
- The search bar drops into place without a bounce, and without shaking the page.
- Menus, dialogs, sheets and highlights move smoothly every time, even just after a
  pause.
- Menus and cards grow out of the pointer or the button that opens them.
- A choice between a few, such as your status, has its background in dialogs too.
- The chosen toggle or tab slides to the next one, and every highlight fades in and
  out.
- Game covers press in under a click, and games on a profile light under the pointer.
- Menus, dialogs, messages and the window that starts a game are solid. The Blur
  setting is gone, and a game's page always takes its flat colour from the art.
- A message at the window's foot shows over an open dialog, not behind it.
- Tooltips show for the pointer, not as you move with the keyboard.
- The accent keeps the hue you chose on your desktop. Yellow used to come out
  green.
- About Cubby has a larger icon, and System details has Report a problem.
- Dates put the month first: December 12.
- The sidebar grows, shrinks and slides as the window changes size, and covers move to
  their new places.

### The library

- Covers fill the row at every window size, with the same space between them.
- Covers fade in as Cubby opens, the top row first and each row from right to left.
- The store's name has more room beside a game's title.

### Steam friends

- A friend's status can no longer hang the friends list by naming itself. Found and
  reported by Bartosz Joachimiak (chimerascope).
- A percent sign in what a friend is doing is shown as it is.
- What a friend is doing is cut off after 512 characters.

### Keyboard and screen readers

- An arrow at the end of the sidebar no longer scrolls the page beside it.
- A page or sidebar that fits its window stays still under a swipe, where it bounced and
  hitched.
- Highlights fade in without a flash at the start.
- An item lights as the focus ring opens round it, not ahead of it.
- In Settings, the focus ring goes round a whole row, one with a switch too.
- The focus ring stands clear of its item, and is on the next one at once. A key with
  nowhere to go gives it a small nudge.
- Up from the header nudges the ring too. It scrolled the page instead.
- A game opens on Play or Install, and a profile on its first control. Going back
  returns to where you were.
- Dialogs keep the keyboard from step to step and give it back as they close.
- Shortcuts no longer change the page behind an open dialog or menu.
- Enter in the Install dialog no longer installs while another control is in use.
- Escape goes back one step at a time: from a game found by searching, to the
  results.
- Enter or Down in the search goes to the first game found.
- Home and End reach the first and last game.
- A shop's page can be reached with Tab and left with Ctrl+L.
- A profile's games open by keyboard.
- The window that starts a game from the desktop works by keyboard.
- Screen readers hear what a cover shows, achievements, news, messages, errors and
  what's under way.

### Downloads

- Check for updates asks Steam and Epic straight away, rather than at the hourly
  check.

### For other apps

- `cubby-steam` can search a game's Workshop, and its QR sign-in can name the app
  asking. Other apps can use it as a git dependency.

## 0.1.0, 2026-12-14

The first version, as a Flatpak for x86_64.

### Library and window

- Your Epic Games, Steam and own games in one library, with covers, search,
  sorting and favourites.
- A page for each game, in colours taken from its art, with achievements, saves,
  add-ons, news and Workshop items where it has them.
- Follows the desktop's light or dark style, accent colour and animations.
- Works by keyboard, and in windows as narrow as a phone.

### Installing and updating

- Downloads carry on after the window closes, with pause, resume, reordering and a
  speed limit.
- Updates by themselves or only when you ask, for each store and each game.
- Only the parts of a game that changed are downloaded.
- A stopped or failed update leaves the version you had.
- Check and repair files, move a game to another drive, and uninstall.

### Playing

- Windows games run through umu-launcher and GE-Proton, or another Proton version
  for each game.
- Each step shows while a game gets ready, and a start can be stopped.
- Gamescope, a MangoHud overlay and GameMode for each game.
- Games can be added to the desktop's app grid with their own icon.
- What is known about a game's anti-cheat, and its ProtonDB rating, on its page.

### Epic Games

- Sign in on Epic's own page inside Skiff.
- Cloud saves, achievements, add-ons, friends, status and messages.

### Steam

- Sign in with a password or QR code, with Steam Guard.
- Games run beside a hidden copy of Valve's own Steam client, so achievements and
  online play work.
- Steam Cloud, betas, DLC, friends, group chats, news, Workshop items and the
  wishlist.
- Games installed by your own Steam client show once you choose its folder.

### Your own games

- Add a Windows or Linux program or a Flatpak, or drop a program on the window.
- Covers come from the Steam store when the name matches.
- Saves are found with Ludusavi's list, and can be backed up and restored.

### The stores

- The Epic Games Store and Steam Store open inside Skiff, signed in.
- Install and Play buttons on their pages work in Skiff.

### Privacy and packaging

- Sign-ins are kept in the system keyring, and chat messages are never written to
  disk.
- The Flatpak asks for as few permissions as it can.
- Licensed under MIT or Apache 2.0, at your choice.
