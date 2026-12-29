# Using Cubby

How to use Cubby, from signing in to a store to backing up your saves.

- [Getting started](#getting-started)
- [The window](#the-window)
- [The library](#the-library)
- [Installing and updating](#installing-and-updating)
- [Playing](#playing)
- [Adding your own games](#adding-your-own-games)
- [Windows games and Proton](#windows-games-and-proton)
- [Steam games](#steam-games)
- [Saves and backups](#saves-and-backups)
- [Friends and chat](#friends-and-chat)
- [The stores](#the-stores)
- [ARM computers](#arm-computers)
- [Settings](#settings)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Touch](#touch)
- [Files and privacy](#files-and-privacy)
- [Known limits](#known-limits)

## Getting started

1. Open the menu at the top of the sidebar and choose Settings.
2. Under Integrations, press Sign in beside Epic Games or Steam.
   - Epic Games: sign in on Epic's own page, which opens inside Cubby.
   - Steam: type your account name and password, or scan the QR code with
     the Steam app on your phone. Then approve the sign-in or enter your
     Steam Guard code.
3. Your games appear in the library. Choose one and press Install.

You need a keyring to sign in, such as GNOME Keyring or KWallet. Cubby keeps
your sign-ins there. You can also use Cubby without any account, for
[games you add yourself](#adding-your-own-games).

To play Windows games, open Settings, Compatibility and press Set up now. It
downloads about 1 GB. If you skip this, Cubby does it when you first start a
Windows game.

## The window

The sidebar has four groups:

| Group | What's there |
| --- | --- |
| At the top | All games and Favourites |
| Libraries | One place for each store you're signed in to, and Local for games you added |
| You | Friends and Downloads |
| Shop | Each store's website, and your Steam wishlist |

The menu at the top of the sidebar has Settings, Keyboard shortcuts and About
Cubby. About shows the version, and system details to copy into a bug report.

In a narrow window the sidebar becomes a page of its own. Choosing a place
opens it, and Back returns to the sidebar.

## The library

Choose a cover to open the game's page. Installed games come first; the rest
are faded.

- Search: press Ctrl+F, or start typing. Enter goes to the first game found.
- Sort by title, recently played, most played or size on disk.
- Favourites: press the heart on a game's page.

A game's page has the main button (Install, Play, Update or Stop) and tabs.
Which tabs you see depends on the game:

| Tab | What it's for |
| --- | --- |
| Overview | The description, play time, folder, and how well the game runs on Linux |
| Settings | Proton version, launch options and updates; for some Steam games, language and beta versions |
| Saves | Cloud saves and backups |
| Add-ons | DLC you own, and optional parts of the game |
| Achievements | What you've unlocked, and what's left |
| News | The developer's posts on Steam |
| Workshop | The Steam Workshop items you subscribe to |

## Installing and updating

1. Open a game's page and press Install.
2. Choose a drive, or another folder. The dialog shows how much room each
   drive has.
3. Tick any add-ons you want.
4. Press Install, or Add to queue if something else is downloading.

Downloads shows what's downloading, what's next and what has finished. You can
pause, cancel or reorder downloads and set a speed limit. Downloads carry on
after you close the window, and a notification tells you when one ends.

Games update by themselves unless you turn that off, for a whole store in
Settings or for one game on its Settings tab. A game that is running updates
after you quit. To look for updates straight away, press Check for updates in
Downloads.

The More menu on a game's page also has:

- Check and repair files: finds damaged or missing files and downloads them
  again.
- Move…: moves the game to another drive or folder. If a move between drives
  stops, resume it to check and reuse the files copied so far. Cancel to
  remove the unfinished copy.
- Uninstall: removes the game. You can also remove its Windows files and
  shader cache (graphics prepared for your computer). Saves kept only in the
  Windows files are lost if you do.

If an update stops or fails, the version you had still works.

## Playing

Press Play. The first start can take a few minutes while Cubby gets the game
ready. A card shows each step, and Show log opens the details.

To quit from Cubby, press Stop. It asks the game to close, and ends it after
10 seconds if it hasn't. Progress you haven't saved may be lost.

To start a game from your desktop's app grid, choose Add to app grid in its
More menu. Your desktop asks you to confirm.

These extras can be turned on for each game on its Settings tab:

| Extra | What it does |
| --- | --- |
| Run in a window of its own | Runs the game in Gamescope, at the size you choose |
| Frame rate overlay | Shows frame rate and timing with MangoHud. Right Shift+Backspace shows or hides it |
| Full speed while playing | Asks your computer for full speed, through GameMode |

Gamescope and MangoHud are installed separately. Settings, Compatibility copies
the command for each, then offers to restart Cubby so it can use them.

## Adding your own games

Press Add game above the library, then choose one:

- Program: a Windows or Linux program on your computer. Cubby works out
  whether it needs Proton. You can also drop the program on the window.
- Flatpak: a game you installed as a Flatpak.

Cubby looks for a cover on the Steam store, and uses it only when the name
matches exactly.

Flatpak games need your permission first, because Cubby has to start another
app. Close Cubby, run these once, then open it again. The second one stops Cubby
fully, along with any game or download.

```sh
flatpak override --user --talk-name=org.freedesktop.Flatpak io.github.Mars7x.Cubby
flatpak kill io.github.Mars7x.Cubby
```

This lets Cubby run programs outside its sandbox, so only do it if you want
Flatpak games.

## Windows games and Proton

Windows games run through Proton, Valve's tool for running them on Linux.
Cubby uses GE-Proton, a community version, and keeps it up to date. Each game
gets its own folder of Windows files, called a prefix.

If a game doesn't work, try another version of Proton on its Settings tab. You
can add versions in two ways:

- Install one from Flathub, such as Proton-GE.
- Put its folder in
  `~/.var/app/io.github.Mars7x.Cubby/data/Steam/compatibilitytools.d/`.

Only versions that support Wayland are listed.

The Overview tab shows the game's ProtonDB rating and what is known about its
anti-cheat. Some games don't allow online play on Linux, and Cubby can't change
that.

## Steam games

Most Steam games need Steam to be running. Cubby keeps the real Steam app
hidden and starts it for you.

- The first Steam game downloads Steam and asks you to sign in once more, in
  Steam's own window. After that it stays hidden.
- The first game after a break takes about half a minute longer, while Steam
  starts.
- Close any other Steam app before you play. Only one can run at a time.
- Sign in to the same account in both. Settings, Integrations shows which
  account Steam is using, and has a button to switch.

To see games you installed with your own Steam app, choose its folder in
Settings, Integrations. Pick the folder that has `steamapps` in it. The games
stay where they are.

## Saves and backups

For games with cloud saves, Cubby gets the newest save before you play and
sends yours after you quit. The Saves tab shows whether this computer and the
cloud match.

- If both have changed, the newer save is used. If a newer cloud save replaces
  the one on your computer, yours is backed up first.
- If the cloud save can't be downloaded, Cubby asks whether to try again or
  play with the save on this computer.
- Steam games always sync. For Epic games you can turn it off on the Saves tab.

For other games, Cubby looks up where the saves are in a public list from
Ludusavi, a save backup tool. Press Back up now to make a copy. If Cubby
doesn't find the saves, choose the folder yourself.

Cubby keeps the newest ten backups of each game. Press Restore beside one to go
back to it. Your current save is backed up first.

## Friends and chat

Friends shows your Epic Games and Steam friends together, in three tabs:
Chats, Friends and Requests. Press + to add someone, by name on Epic Games or
by friend code on Steam.

Your picture at the top right opens your account card. Choose Online, Away,
Busy or Offline there.

Open a friend's profile to see the games you both have and compare
achievements. A private profile says so and shows very little.

Steam keeps your chat history. Epic Games doesn't, so its messages are there
only while Cubby runs.

## The stores

Each store's own website opens inside Cubby, already signed in. Buy games as
you would in a browser. Install and Play buttons on the site work in Cubby.

Links that leave the store open in your browser. If you own the game you're
looking at, a bar at the foot opens its page in Cubby.

Your Steam wishlist is under Shop, with games on sale first.

## ARM computers

Cubby runs on 64-bit ARM computers, with some differences:

- Windows games run with Proton's ARM version, which translates them.
- Linux games made for ordinary PCs run through FEX, a translator from Valve.
  Cubby downloads it from Steam when a game first needs it, so you must be
  signed in to Steam, even for games from elsewhere.
- If a Steam game has an ARM version, Cubby installs that one.
- MangoHud isn't available.
- Games with anti-cheat haven't been tested.

## Settings

Open Settings from the menu or with Ctrl+,.

General:

| Section | What you can change |
| --- | --- |
| Integrations | Sign in and out, and choose which parts of each store to show: games, shop, friends |
| Games | Where new games are installed, and the download speed limit |
| Automatic updates | Whether each store's games update by themselves |
| New games start with | The settings a newly added game gets |

Compatibility shows whether your computer is ready for Windows games, the
extras for playing, and which version of Proton is the default.

Signing out asks first and lists everything it signs out of. Your installed
games stay.

## Keyboard shortcuts

| Keys | What they do |
| --- | --- |
| Ctrl+F, or start typing | Search the library. Ctrl+F again closes it |
| Enter or Down, in the search | First game found |
| Ctrl+, | Settings |
| Ctrl+? | Keyboard shortcuts |
| Ctrl+W or Ctrl+Q | Close the window |
| Alt+Left | Back |
| Alt+Right | Forward |
| Tab | Next part of the window |
| Shift+Tab | Previous part of the window |
| Arrow keys | Move between games, places and buttons |
| Home or End | First or last game |
| Page Up or Page Down | Move a screen up or down |
| Enter | Open the game, or press the chosen button |
| Escape | Close a menu or a dialog, leave a game or a profile, or close search: one at a time |
| Backspace | Leave a game or a profile |
| Ctrl+L | Go from a shop's page to the header |

A game opens on Play or Install, and going back returns to its cover.

On a shop's page, the website has the keyboard, with Tab and Escape. Ctrl+L
leaves it. Back, Forward, Settings and closing the window work there as elsewhere.

A mouse's back and forward buttons work too.

## Touch

Swipe right to go back and left to go forward, with one finger on a
touchscreen or two on a touchpad. This doesn't work on a store's website,
which scrolls sideways itself.

## Files and privacy

Cubby keeps everything in `~/.var/app/io.github.Mars7x.Cubby/`:

| Folder | What's in it |
| --- | --- |
| `data/cubby/games/` | Games, unless you chose another place |
| `data/cubby/prefixes/` | Windows files for each game |
| `data/cubby/save-backups/` | Backups of saves |
| `data/Steam/` | The hidden Steam app, and versions of Proton |
| `config/cubby/` | Your settings |
| `.local/state/cubby/logs/` | Logs |
| `cache/cubby/` | Pictures and other files that can be downloaded again |

On another drive, games go in a folder called `Cubby`.

Take care: if you uninstall Cubby and delete its data, games and backups in
this folder go too.

- Your sign-ins are kept in your system's keyring, not in a file.
- Chat messages are never saved to your computer.
- Cubby talks to the stores you sign in to. It also downloads public
  information about games from the Steam store, ProtonDB, AreWeAntiCheatYet,
  Ludusavi and umu-launcher.

Cubby isn't made or approved by Epic Games or Valve. Steam's terms don't allow
other apps to use its network, so you use Steam in Cubby at your own risk.

## Known limits

- Steam's overlay (Shift+Tab in a game) doesn't show.
- Windows games that can't run on Wayland don't work.
- Cubby links its downloads into Steam's Workshop folder if the game has no
  folder there yet. Games that ask Steam for a list of installed items can
  still miss them. Palworld has its own folder setting.
- Epic Games chat has no history.
- Cubby warns you if Steam reports a sign-in elsewhere. It can still miss
  another Steam app with Remote Play turned off, and a game may fail to start.
