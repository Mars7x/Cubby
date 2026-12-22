<p align="center">
  <img src="data/icons/io.github.Mars7x.Skiff.svg" width="128" alt="">
</p>

<h1 align="center">Skiff</h1>

<p align="center">A game launcher for GNOME, for your Epic Games, Steam and own games.</p>

![Skiff](docs/images/skiff.png)

Skiff keeps all your games in one library. It installs and updates them,
runs Windows games with Proton, keeps their cloud saves in step, and shows
achievements, friends and chat. Each store's own website opens inside
Skiff, signed in.

Skiff is written in Rust, on the [Skaera](https://github.com/Mars7x/skaera)
UI toolkit. It runs on Linux with Wayland, and comes only as a Flatpak.

## Install

Download Skiff from the
[latest release](https://github.com/Mars7x/Skiff/releases/latest) and open
it:

- `skiff-x86_64.flatpak` for most PCs (Intel and AMD);
- `skiff-aarch64.flatpak` for 64-bit ARM computers, such as Snapdragon X
  laptops. It's new, and comes with the first release after 0.1.0; until
  then, [build it yourself](#build-it-yourself).

Or install it from a terminal, which picks the right one:

```sh
flatpak install --user skiff-$(uname -m).flatpak
```

Its runtime comes from Flathub, which is added if you don't have it. Skiff
itself isn't published on Flathub.

You need a Wayland session, a Vulkan driver, and a keyring (GNOME Keyring,
KWallet or the Secret portal) to remember your sign-ins.

## Build it yourself

You need only `flatpak` and `git`. Rust and everything else come from the
Flatpak SDK.

```sh
git clone https://github.com/Mars7x/Skiff
cd Skiff
scripts/install-flatpak.sh
flatpak run io.github.Mars7x.Skiff
```

The script:

1. clones Skaera beside Skiff (into `../skaera`) the first time;
2. installs Flathub's builder (`org.flatpak.Builder`) if it's missing;
3. builds the Flatpak and installs it for your user.

The first build downloads the SDK and takes a while. Run the script again
to update. More detail is in
[packaging/flatpak/](packaging/flatpak/README.md).

## How it works with each store

### Epic Games

- **Sign in** on Epic's own page, shown inside Skiff.
- **Downloads and updates** come straight from Epic's servers.
- **Cloud saves** sync before and after each session.

### Steam

- **Sign in** with your name and password, or a QR code from the Steam
  app, then Steam Guard.
- **Downloads and updates** come straight from Steam's servers, through
  Skiff's own Steam client code.
- **Playing:** most Steam games need a running Steam client. Skiff keeps
  the real Steam client hidden inside its Flatpak and starts each game
  beside it, so you never see Steam. Skiff doesn't imitate Steam or change
  any game's files.
- **One Steam at a time:** Steam allows one client per account, so close
  any other Steam before you play.
- **Games you installed with your own Steam client** show too, once you
  choose its folder in Settings.

### Your own games

- **Add** a program (Windows or Linux) or a game installed as a Flatpak
  with **+** in the library, or drop a program on the window.
- Skiff finds cover art for it by name.
- Its saves are found and backed up using
  [Ludusavi's](https://github.com/mtkennerly/ludusavi) list of save
  locations.

### Windows games

Windows games run with Proton (GE-Proton by default), through
[umu-launcher](https://github.com/Open-Wine-Components/umu-launcher). Each
game gets a Windows folder of its own (a prefix). Skiff downloads Proton
and keeps it up to date.

### On ARM computers

- **Windows games** run with Proton's ARM build, which translates them.
- **Linux games** made for x86 run through FEX, Valve's translator. Skiff
  installs it from Steam when a game first needs it, so you must be signed
  in to Steam. A game with an ARM build gets that instead.
- **Games with anti-cheat** haven't been tested on ARM.
- **MangoHud** isn't available: Flathub has no ARM build of it.

## Good to know

- **Downloads carry on after you close the window.** A small background
  service, `skiffd`, does the work, and stops itself when there's nothing
  to do.
- **Your files:** everything Skiff keeps is under
  `~/.var/app/io.github.Mars7x.Skiff/`. Games go there too, unless you
  choose another folder or drive.
- **Extras while playing:** Gamescope and MangoHud (as Flatpak extensions;
  MangoHud not on ARM) and GameMode. Settings, Compatibility says how to install them.

## How Skiff is made

- [docs/](docs/README.md): the interface guidelines, how the code is split,
  every workaround, and the decisions behind it all.
- [CHANGELOG.md](CHANGELOG.md): what changed in each release.

## Licence

MIT or Apache 2.0, at your choice. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE).
