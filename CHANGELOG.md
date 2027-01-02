# Changelog

What changed in Cubby, newest first.

## 2027.1.2

### Changed

- Profile games, save actions and game details use the same controls as settings. Game titles, cover corners and achievement labels follow shared styles.
- Removing a friend asks for confirmation by name.
- Game covers, installation forms, lists and keyboard navigation now use shared Skaera controls. The pointer stays an arrow over store links.
- Menus and floating actions use solid backgrounds. Floating view tabs keep their blur.

### Fixed

- Turning off animations immediately settles shop scrolling and colour transitions. Embedded pages preserve resize and drag cursors.
- Queue drops use the current job order even when downloads change during a drag. Flatpaks already added have a disabled Add control.
- The highlight on a notification’s close button now follows the circular countdown.

## 2027.1.1

### Changed

- Menus open beside their buttons on both phones and desktops. The button stays visible while the menu is open.

## 2026.12.31

### Fixed

- Keyboard focus no longer lingers over a dialog as it opens.
- Links keep the arrow cursor. Scrolling during a page transition puts the moving picture back in its scroll area.
- A finger sliding a control in one window no longer blocks swiping in another.

## 2026.12.30

### Changed

- Settings tabs sit in the title bar on desktop and stay at the bottom on phones.

### Fixed

- Header buttons keep desktop-sized mouse highlights in narrow windows.
- Switching back to a view with vector artwork reuses drawing textures.
- Full-window dialogs no longer leave a gap around the edges when the desktop draws the window frame.
- Toolbar highlights keep the same rounded corners when the window narrows or a button is pressed.
- Settings cards slide between tabs without cutting off controls at their resting edges.
- Dragging across a row or tile and back no longer opens it when you let go.
- Switching back to a tab quickly keeps rows and tiles moving individually.
- On phones, content behind floating tabs can extend to the bottom of the screen.

## 2026.12.29

### Changed

- At phone width the top buttons sit directly on the page and light up when pressed. Menus pick up colour from the page. Switches stretch as they slide.
- System details in About includes the Skaera version when you view or copy it.
- At narrow widths, menus stay clear of Close and labels appear in sequence as the menu grows.
- Switching tabs brings rows and tiles into view in a short sequence, with each heading beside its group.
- Header shadows fade smoothly. Floating pills sit directly on the content without shading the page.
- At phone width the menu grows from its button and folds back into it.

- Floating tabs pick up a little colour from the page. The highlight stays translucent as the pointer moves over the tabs.

- Search and banners open without slowing the rest of the window.
- On a phone a game’s tabs stand out from its page, in another shade of its colour.
- On a phone a game’s tabs float over its page in a pill.
- Sideways swipes no longer scroll a page up or down.
- The app icon has raised buttons and softer light.

### Fixed

- On a touchscreen the scrollbar widens as soon as you touch it. You can drag it
  straight away, with one pulse when you take hold.

- Moving a game to another drive picks up where it stopped. Cubby checks each file before using the copy.
- Moving a game keeps save dates and stops if Cubby detects a change or the new drive can’t keep every filename.
- If Steam can’t confirm a cloud sync, Cubby asks before you play. Steam keeps its own record of the saves it downloads.
- Cubby finds Steam saves even when it doesn’t recognise the first folder listed. It also follows Steam’s folder mappings for Windows games.
- Cubby checks downloaded saves against Steam’s sizes and checksums when available.
- Cubby warns you if Steam reports a sign-in elsewhere while you’re starting a game.
- Games that look in Steam’s usual Workshop folder can find Cubby’s downloads there when the folder is free.
- You can scroll a page as soon as you switch tabs, even while it slides into place.
- A shop page can only ask Cubby to install or play a game when you press a link.
- Steam downloads use HTTPS and Cubby checks each piece against its name and size.
- Updating a game keeps the links and empty folders it still needs. Checking its files
  puts missing links back.
- Tapping between tabs quickly shows one highlight, not several.
- Cubby fits a screen 360 points wide. It ran off the edge.
- Adding a Flatpak game says in the dialog what Cubby needs to be allowed first. It said there were none, and why only for a moment.
- A game’s store shows under its cover only when your games are from more than one.
- On a phone a banner’s button goes under its words, which had almost no room beside it.
- On a phone the foot of a game’s page fades to the game’s colour. It faded to black.
- A game’s page opens in its game’s colours. It opened grey and turned to them later.
- Going back to the tab just left always slides the highlight there. It could jump.

## 2026.12.27

The first release: your Epic Games, Steam and own games in one library, on a desktop, a
laptop or a phone-sized screen.

- One library for Epic Games, Steam and games you add yourself, with cover art
- Downloads and updates that carry on after you close the window
- Windows games through Proton, which Cubby sets up for you
- Cloud saves, with backups you can go back to
- Achievements, add-ons, friends and chat
- The Epic Games and Steam stores inside Cubby, already signed in
- Gamescope, MangoHud and GameMode for those who want them
- Light and dark styles and an accent colour that follow the desktop
- Works by touch, touchpad, mouse or keyboard
- Flatpaks for Intel, AMD and 64-bit ARM computers, where games made for x86 run through
  Proton for ARM and FEX

### Known problems

- Another program on your computer could cut Cubby off from the desktop with a malformed
  message ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)).
