# Changelog

Changes that someone using or building Skiff would notice, newest first. Each
release has a section; work not yet released sits under "Unreleased".

## Unreleased

### ARM computers

- **Skiff runs on 64-bit ARM Linux**, with a Flatpak of its own
  (`skiff-aarch64.flatpak`) beside the x86_64 one in each release. Windows
  games from Steam, Epic and your own files run with Proton for ARM, and
  Steam's own ARM client runs hidden beside its games.
- **x86 Linux games** run through FEX, Valve's translator, which Skiff
  installs from Steam the first time one needs it (decision 0026). A game
  with an ARM build gets that instead.
- **Only what works there is offered:** no MangoHud, which Flathub doesn't
  build for ARM, and no Proton builds made for the other processor.

### The window

- **Check for updates** on Downloads, in its header and on its empty page:
  asks Steam and Epic now rather than at their hourly check, says
  "Checking…" until both have answered, and "Up to date" for a moment if
  nothing has an update.
- **Every icon-only button says what it does** when the pointer rests on it,
  with the keys that do the same: Sort and the menu had nothing. The words
  are the same as in Aera and Henday ("Menu", "Search", "Back").
- **Pages sliding** with a swipe have a soft shadow at their edge, as in Aera
  and Henday.
- **About Skiff** has a larger icon, and its pages slide in whole and follow
  a swipe back. System details has Report a problem beside Copy. It's second
  last in the menu, with Settings under it.
- **New icons**, all of one weight and sharp on any screen, shared with
  Aera and Henday. Steam and Epic Games have their own logos in the
  sidebar, and their stores the logo on a shopping bag.
- **No counts beside sidebar places.** Places show their names only. The
  badges for messages waiting, downloads left and wishlist games on sale
  stay.
- **Swipe between pages:** two fingers on a touchpad, or one on a
  touchscreen, going right leave a game's page or a profile, the page
  following them. Left goes forward again, the page coming in with them. In a narrow window, right goes
  back to the sidebar too.
- **Settings and the account card** are a dark grey rather than black, as
  every dialog and menu is.
- **Covers fill the row.** The space between them is the same at every
  window size, and they grow or shrink a little to fit, where a narrow
  window used to leave a wide gap down the middle.
- **Covers fade in as Skiff opens**, with their cards' colours, as those you
  scroll to do.
- **The store's name** has room between it and the game's title.
- **Pages come in** with Skaera's shared motion, so every app on Skaera
  moves the same way.

### For other apps

- **`skiff-steam`** can search a game's Workshop, and its QR sign-in can
  name the app asking, so other apps can use it as a git dependency.

### Documentation

- **README, interface guidelines, engineering and packaging pages**
  rewritten to match the code, in plainer words.

## 0.1.0, 2026-12-14

The first release, as a Flatpak for x86_64.

### Packaging

- **Licence:** MIT or Apache 2.0, at your choice, in place of GPL-3.0-or-later.
  About names the developer and the licence.
- **Flatpak:** Skiff ships as `io.github.Mars7x.Skiff`, with as few
  permissions as it can take (decision 0022). umu-launcher, Chromium (CEF),
  Fossilize and Valve's Steam launcher are built in. Chromium's renderers
  run in Flatpak sub-sandboxes through zypak.
- **Folders and other apps:** the Flatpak reaches its own folder and
  drives under `/run/media`, `/media` and `/mnt`; any other install folder
  is granted through the file chooser. Flatpak games need the user's own
  `org.freedesktop.Flatpak` grant, and Skiff explains where it's missing.
- **Only the Flatpak:** Skiff no longer runs outside it. The systemd unit,
  the umu-launcher and Chromium downloads and the other host-only paths are
  gone.

### The window and the service

- **Two programs:** `skiffd` keeps the library, the download queue and
  running games, so they carry on with the window closed. `skiff` starts it
  when needed, follows its changes live and reconnects by itself. A service
  from an older Skiff makes way for the new one.
- **Shortcuts after coming back:** Ctrl+Q, Ctrl+W and Ctrl+F work without a
  click on the window first, also when the button last pressed is gone.
- **Search when you type, wherever the keyboard is:** typing over the
  library starts a search after a press on a pill or cover too, and Ctrl+F
  brings the caret back to an open search rather than closing it (it closes
  it only from inside).
- **Text fields as GTK's:** Ctrl+Left and Right by word, Ctrl+Backspace and
  Delete by word, Shift with Home and End, undo and redo, Ctrl+Insert and
  Shift+Insert, middle-click paste, word-by-word drag after a double click,
  and a caret that blinks as GNOME sets it. They're Skaera's own, shared
  with Aera.
- **GNOME's window buttons:** Minimize and Maximize show where GNOME is set
  to show them, at the start or end as it places them, and a double click
  on a header does what GNOME is set to. The frame and header bar are
  Skaera's, as in Aera.
- **A main menu** in the sidebar's header: Settings (also Ctrl+,),
  Keyboard Shortcuts (also Ctrl+?) and About Skiff. Settings is Skaera's
  Preferences dialog, with General and Compatibility pages. About has the
  version, what's new, the system's details to copy into a bug report, and
  what Skiff is built on, as Aera's does.
- **The service stops when idle:** after five minutes with no window, game,
  download or game to keep updated. A window starts it again.
- **The library:** a grid of covers, each on a card of its game's colour,
  with the store's tag where stores mix, updates, download progress and
  favourites. Installed games come first, then the rest, faded. Search
  (Ctrl+F, or typing over the library) and sort, remembered between
  launches. Sidebar places for each service signed in, Local, Favourites,
  Downloads, Friends and the shops. Only the rows on screen are drawn, so
  large libraries stay quick.
- **A game's page:** its cover beside a large title, over a colour worked
  out from its art, with an accent taken from the art too, each held to its
  contrast; Install, Play, Update or Stop; played, last played and size; tabs for Overview, Settings, Saves, Add-ons, Achievements, News and
  Workshop, where the game has them. The Overview has the store's
  description, the game's anti-cheat and how it stands on Linux, and its
  ProtonDB rating.
- **Adding your own games:** Add game asks Flatpak or Program. A program's
  file says whether it runs through Proton. Dropping a program on the window
  adds it too.
- **Opening on a place:** `skiff GAME-ID` (`skiff epic:Fortnite`),
  `skiff downloads`, `skiff compatibility`, `skiff settings`,
  `skiff friends`, `skiff shop`.
- **Getting around:** the mouse's back and forward buttons, and Alt+Left and
  Alt+Right, move within the place you're on; Escape and Backspace leave a
  game's page or a profile. Tab and Shift+Tab move between the sidebar, the
  header bar and the page, and the arrows walk the sidebar and the covers.
  Ctrl+W and Ctrl+Q close the window.
- **Blur, off by default:** a switch in Settings. Off, a game's page shows
  its art's colour, flat, and nothing is frosted; on, the art blurred
  behind the page, and dialogs and menus over it frosted.
- **Phones:** Skiff fits widths down to 360 points: the sidebar becomes a
  page of its own, a game's tabs go to its foot, and dialogs are sheets.
- **Icon:** a teal whale, with a star, a D-pad and a button in its spout.
- **Look and feel:** Aera's colours, type, window frame, buttons, switches
  and scrollbars, following the desktop's colour scheme and accent. Menus are
  Skaera's, drawn in the window. Wheel scrolling glides, a whole pixel at a time. A refused
  action says why.
- **Memory:** the window restarts itself once with lighter settings (only
  this computer's GPU drivers, two allocation arenas): about 100 MB rather
  than 123 MB. Games aren't affected.

- **Signing in and out, kept in step:**
  - Signing out asks first, and says everything it signs out of: Skiff,
    the store page and, for Steam, Steam's hidden client.
  - The store page forgets its sign-in when you sign out, and a failed
    sign-in there is no longer remembered as a success.
  - A service that signs you out without being asked (an expired or
    revoked sign-in, or a keyring Skiff can't read) says why in a bar over
    the library and in Accounts, with Sign in again.
  - Accounts shows who Steam's client is signed in as, and offers Sign in
    or Switch account. Protocol version 48.
- **Processes tidied up:**
  - Stopping or restarting the service no longer ends running games.
  - Steam's hidden client quits when the service stops, or when a game
    fails to start.
  - Finished helper processes no longer linger as zombies.
  - An installer that times out is ended with all of Wine's processes.
  - The store's browser closes cleanly, saving its cookies.
  - A game can't be started twice while it gets ready.
- **Steam games only through Skiff's own Steam:** every Steam game runs
  beside Skiff's hidden Steam client, including those your own Steam
  installed. "Play with Steam", handing games to your own Steam client and
  installing through it are gone. Protocol version 49.
- **Asked before playing without the cloud save:** if a game's cloud save
  can't be brought down before it starts, Skiff asks: try again, play anyway
  from this computer's save, or cancel. Protocol version 52.
- **Steam games always sync their cloud saves:** their switch is gone, as
  Steam's client sends saves up whatever it says. Every save folder Steam
  names for a game comes down before it starts, not only the first. A game
  doesn't start while Steam's client is signed in to another account.
- **Compatibility settings show only the Proton version:** the Game fixes
  row (which waited on umu's database) and the Windows files row are gone.
  umu's fixes are still applied as a game starts.
- **A new library layout** (chosen from mockups):
  - The sidebar is grouped as Libraries (each store, and Local once it has
    games), You (Friends, with a dot while a friend is online, and
    Downloads) and Shop (the stores, and the wishlist with how many are on
    sale). Compatibility is a page of Settings. Its rows are there from the
    first frame, as last shown, rather than arriving with the service.
  - The grid is a gallery: larger covers with room between them, four
    across in a usual window. Covers lift a little under the pointer;
    store badges only where stores mix; "Not installed" no longer runs
    under nearly every cover.
  - The library's sort is remembered between launches. The filter pills
    are gone: installed games come first, and updates waiting to be asked
    for are listed in Downloads, with Update and Update all.
  - Pictures are smooth: covers, avatars, achievement icons and thumbnails
    are each shrunk once, carefully, to the size they're drawn at, rather
    than squeezed on the GPU into jagged edges.
  - Downloads' Up next and Finished sections open and close as a whole:
    Clear closes Finished smoothly, heading and all.
- **A start can be stopped:** a small stop beside "Starting…" ends it at
  whatever step it's on, an installer included (it runs again next time).
- **Nothing pops in** (chosen from mockups):
  - Pages, a game's page, tabs, profiles and conversations come in fading
    and rising; the page left goes at once.
  - Dialogs, menus, the profile card and notices fade in rising and fade
    out when closed, taking no clicks while they go.
  - Content after "Checking…", covers, avatars, icons and key art fade in
    as they arrive; the key art's card keeps its height while it loads.
  - Hover eases on and off.
  - Downloads joining or leaving the lists, the save notice, the start card
    and the signed-out bar open their place, then fade in, and the reverse.
  - Tabs, the status choice and other segmented choices, sidebar places
    and the chosen chat fill in place when chosen, fading; tabs and
    segments spring when pressed, as Play does.
  - The pointer stays an arrow everywhere, as in GNOME's apps: no hand
    over buttons, rows or links.
  - The window's colours blend into a shop's and back, and into the
    desktop's other palette. A game's art fades in over the window's own
    colour, and out again after its page, the sidebar's shades with it;
    the window no longer shows what's behind it for a moment as a game's
    page opens.
  - A slow frame, such as a page being built, holds motion back rather
    than making it skip ahead.
- **Text takes its new colour:** a label whose colour changed but not its
  size (the sidebar's Library heading after a game's page, a filter pill
  once chosen) kept its old colour, as Skaera reused its shaped text.
  - The desktop's animations setting is followed: off, everything happens
    at once, and turning it off takes effect straight away.
- **Every screen draws in half the time or less:** Skaera keeps
  each frame's layout for the next where nothing changed, rather than
  working it all out again; release builds are optimised as one program.
  A frame of the library takes 1.2 ms (was 2.1), a game's page 0.3 (0.7),
  300 friends 0.9 (4.3), a long chat 1.3 (6.6).
- **Long lists scroll smoothly:** a game's achievements (some have over
  500), the same beside a friend's, the wishlist, the friends and chats
  lists and a conversation build only the rows near the screen, whatever
  their length. A frame of a 547-achievement list took 21 ms, now 2; a 300-game
  wishlist's 16 ms, now 3; 300 friends' 30 ms, now 4. A conversation opens
  on its newest message, and a row measured taller than guessed above the
  screen no longer moves what's on it.
- **Profiles and chats open at once:** a friend's profile, the chats
  list and a conversation's messages show what was last known while Skiff
  asks again in the background. Chats load as Skiff connects. Profiles are
  kept between runs; chats and messages only while Skiff runs, so no one's
  messages are written to disk. A profile could wait 30 seconds when Steam
  left a call unanswered.
- **Achievements open at once:** a game's achievements, and yours beside
  a friend's, show what was last known (kept between runs) while Skiff
  asks Steam or Epic again in the background, and change in place if
  anything did. The first look no longer waits on their pictures. Before,
  each look asked again and could take seconds.
- **Friends open at once:** each service's friends load as Skiff connects
  or the account signs in, not only when the page opens, which could leave
  it asking forever if opened just after a start.
- **Rounded corners stay round as they scroll under the header:** a cover
  or game art cut by a point turned square at once (Skaera).
- **No scrollbar over an empty place:** a place with no games showed the
  scrollbar of the last place's grid.
- **Syncing after play no longer spins for a minute:** when Steam's
  client found nothing new to send as a game quit, Skiff kept waiting for
  an upload that wasn't coming, then offered to send the saves. It now
  follows the client's own cloud log and is done when the client is.
- **Cloud saves beside Steam's client:** Steam's hidden client sends a
  game's saves up as it exits, so Skiff no longer sends them too; it waits
  for the client's upload and notes it. Saves a game keeps through Steam's
  own API are brought down before it starts, into the client's folder for
  them, which the client doesn't do for games it didn't start.
- **Cloud saves of native games in the Flatpak:** a native game looked for
  its saves in the app's own config folder while its cloud save came down
  under `~/.config`, so its first start began a new game. Native games now
  see the usual folders under the home.
- **Cloud saves on a game's first start:** a Steam game's first start
  beside Steam's client found no cloud save, which came down into another
  folder than Proton's; it loaded only from the second start. New prefixes
  are now one folder for both.
- **Standard folders** (decision 0024): preferences, data, state (logs, the
  queue) and cache (pictures, shader caches, shared installers) each in
  their XDG folder; in the Flatpak, all under
  `~/.var/app/io.github.Mars7x.Skiff/`. Games install into Skiff's data
  folder by default, or `<drive>/Skiff` on another drive, and the
  `~/Games/Skiff` permission is gone. umu keeps one runtime, beside the
  hidden Steam client, instead of two. `skiffd export-to-flatpak` and the
  reading of older Skiffs' files are gone: start fresh.
- **Steam's client on the Accounts page:** a check mark and "Ready" once
  it's signed in; a spinner while it starts (its first start downloads it)
  and while it waits for you to sign in. It no longer shows "Not signed in"
  again just after you signed in. Protocol version 51.
- **Uninstall asks first**, and can remove the game's Windows prefix and
  shader cache too.
- **Updates download only what changed** inside a changed file; Epic asks a
  slow chunk again from another CDN.
- **Space and drives:** free space is checked while downloading too, and
  Steam's shared installers, anti-cheat runtimes and Workshop items keep to
  the speed limit. Folders picked in the file chooser install at their real
  location when the Flatpak reaches it. Game folder names are safe on exFAT
  and NTFS drives.
- **Verify** checks DLC too, and checks repaired files again.
- **Runtime updates:** the Steam Linux Runtime and UMU-Proton are brought up
  to date daily, so playing only Steam games keeps them current.
- **Installs that can't break a game:** files are staged and moved into
  place together, so a stopped or failed update leaves the build that was
  there; a resumed install drops files staged for another build; an install
  is refused into a folder with files or another game in it; a move between
  drives updates the library before removing the original; update, verify,
  move and uninstall wait for the game to be quit; Steam builds get their
  symbolic links, empty folders and files that differ only in case.

### Installing and playing

- **Pictures for your own games:** an imported program or Flatpak gets the
  Steam store's cover and key art when its name matches a game there.
- **Downloads:** a queue with pause, resume, cancel and reorder (drag a
  waiting job), a speed limit for all downloads together, and resuming
  after a restart. Installs check the drive has room first. The Downloads
  page shows the current job as a banner over its game's colours, then Up
  next and Finished.
- **The install dialog:** each drive with its room, the folder, the
  download and installed sizes, and the add-ons to tick. It opens at once:
  sizes are measured ahead and kept.
- **Installs:** into the service's folder inside the install folder (by
  default Skiff's data folder, `games/Epic Games/TITLE`). Check and repair, updates, uninstall,
  and moving a game to another drive (Move… in its menu). Cancelling an install removes what it
  wrote.
- **Updates:** on their own or when asked, chosen for each store in
  Settings and for each game on its Settings tab. One waiting to be asked
  for puts Update in Play's place, with Play without updating in More. An update waits while its
  game is played, and a game can't start while its files are changing. A
  desktop notification says when an install or update ends or fails, with
  the window closed too; pressing it opens the game's page, or Downloads
  for a failure.
- **Add-ons** (decision 0013): a build's optional parts and owned DLC, for
  Epic and Steam, chosen when installing and changed later on the Add-ons
  tab.
- **Windows games:** through umu-launcher with GE-Proton by default, or any
  Proton build installed that has Wine's Wayland driver, per game or for
  new games (decisions 0005, 0011, 0025). Games draw on Wayland alone; X11
  is kept only for Steam's hidden client.
- **The app grid:** More on a game page adds it to the desktop's app grid
  with its own name and its program's own icon, so the dock and window
  switcher show it as itself while it plays, and it starts from there
  (`skiff play`). GNOME confirms each one (decision 0025).
  32-bit games run through Wine's WoW64. Compatibility sets Proton up ahead
  of the first start. MangoHud and Gamescope join when on and installed;
  Compatibility copies the command that installs either, then offers to
  restart Skiff so it sees it (once no game is running). GameMode is asked
  through its portal for the game's own process once it runs, which is the
  first time it has worked: `gamemoderun` never reached it from inside the
  Steam runtime's container. MangoHud can start hidden, as it does by
  default: right Shift+Backspace shows it.
  Started from there, a small frosted window shows the game getting
  ready, with the step it's on and how far, and closes once it runs. It's
  glass like Skiff's menus, the desktop blurred behind it on GNOME 51 or
  later, and in the desktop's light or dark from its first frame.
- **A game's tabs are there from the start:** Achievements for Steam and
  Epic games and News for Steam's, always; Add-ons and Workshop when
  Steam's product info says a game has them. No tab arrives late.
- **Starting a game:** Play shows each step while the game gets ready, with
  its log. Playtime counts from when the game's own program runs, looked for
  among that game's own processes, Steam launch options too. Preparing a
  Steam game's shaders shows how far it has got. Stop asks
  the game to close, and ends it after 10 seconds (decision 0015),
  also when its anti-cheat hides it. An Unreal game that hangs while closing
  is ended by itself.
- **Saves:** cloud saves for Epic and Steam games, synced around each start
  and backed up before a newer one replaces them (decision 0012). Syncs that
  failed offline are tried again every two minutes. Every installed game has
  a Saves tab: where no service syncs its saves, Ludusavi's list finds them
  (decision 0020). Backups can be restored.
- **Achievements:** for Epic and Steam games, with progress, rarity and when
  each was unlocked (decision 0014).

### Epic Games Store

- **Signing in** on Epic's page in the store, which signs the store in too;
  nothing to copy (decisions 0006, 0017). The session is kept in the system keyring (decision 0010).
- **The library:** the account's games with their art and descriptions,
  kept in step hourly. Games whose DRM checks an ownership token get one at
  launch.
- **Games start in your desktop's language** (`-epiclocale`).
- **The store** in the window, signed in, in Chromium (decision 0017). Get,
  Install and Play on its pages act in Skiff. It signs in again after 8
  hours, as Epic ends the browser's session within a day.
- **Friends and status** (decision 0016): friends, requests, profiles and
  comparisons, live status over Epic's chat, and messages while Skiff runs.

### The stores in the window

- **Dropdowns, every key, input methods, and copy and paste** work in the
  Epic and Steam stores. The store keeps its sign-in when Skiff closes,
  and shows its own colour while a page loads.

### Steam

Through Skiff's own client of Steam's servers, `skiff-steam` (decision 0021).

- **Signing in:** in Settings, with name and password or a QR code for the
  Steam app, then Steam Guard. The sign-in is kept in the system keyring.
- **The library:** your games, family-shared ones included, with playtime,
  pictures and descriptions, and free games you added but never played.
  Apps that aren't games are left out.
- **Installing:** from Steam's content servers, the Linux build when there
  is one, with verify, updates, uninstall, DLC, betas (with beta codes),
  languages and pre-loads. Before a Windows game's first start, its
  redistributables run as Steam would run them: the shared ones (Visual
  C++, DirectX) first, then the game's own in its script's order. One
  that fails is tried again at the next start, up to three times. A
  game whose folder name isn't plain ASCII (Stellar Blade™) starts
  through a plain-named link to it, as Wine often couldn't start it
  there. Steam's shader cache is
  downloaded and prepared for this GPU before a start.
- **Beside a hidden Steam client** (decision 0023): in the Flatpak, the
  Steam games Skiff installed run beside a Steam client Skiff keeps hidden,
  with the Proton build you chose. Games that need Steam's API, its DRM or
  online play get them from Valve's own client. Proton games with Easy
  Anti-Cheat or BattlEye get Valve's runtimes for them, Epic games too
  (Fortnite's Linux beta needs Easy Anti-Cheat's), whatever the anti-cheat
  list says of Linux.
- **Games the Steam client installed:** listed once Skiff can see Steam's
  folder (in the Flatpak, once you choose it in Settings), and started in
  place with that client's prefix and Proton, beside Skiff's own hidden
  Steam client like every Steam game.
- **Friends and chat:** friends beside Epic's, with status, what they're
  playing, nicknames and blocking; requests by friend code; conversations
  and group chats with Steam's history; Join a friend's game. The status
  chosen in Skiff holds while a game runs: the hidden Steam client signs
  in as Online, and Skiff sets the chosen one again. Another Steam (the
  Flathub app) signing in to the account ends Skiff's hidden client's
  session; the next game started from Skiff takes it back, rather than
  waiting for a sign-in that never comes. While another Steam is open,
  Play says to close it: two Steam clients can't serve games side by
  side.
- **The store and wishlist:** the Steam Store in Skiff, signed in, its
  Install and Play links Skiff's; the wishlist under Shop, what's on sale
  first.
- **Steam Cloud** for games that use Auto-Cloud, and **News** and
  **Workshop** tabs for a game's posts and subscribed items. Palworld is
  told where they are, as Steam's hidden client can't tell it.

### Documentation

- Design rules, the engineering overview, the workarounds list, and decision
  records 0001 to 0025.
