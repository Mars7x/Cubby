<p align="center">
  <img src="data/icons/hicolor/scalable/apps/io.github.Mars7x.Cubby.svg" width="128" height="128" alt="">
</p>

<h1 align="center">Cubby</h1>

<p align="center">A game launcher for Linux.</p>

![Cubby showing a library of games](docs/images/cubby.png)

Cubby keeps your Epic Games, Steam and own games in one library, and installs,
updates and starts them. It fits a desktop, a laptop or a phone-sized screen.

Cubby is written in Rust with the [Skaera](https://github.com/Mars7x/Skaera)
toolkit, and runs on Linux with Wayland.

## Features

- One library for Epic Games, Steam and games you add yourself
- Downloads and updates that carry on after you close the window
- Windows games through Proton, which Cubby sets up for you
- Cloud saves, with backups you can go back to
- Achievements, add-ons, friends and chat
- The Epic Games and Steam stores inside Cubby, already signed in
- Cover art for your own games
- Gamescope, MangoHud and GameMode for those who want them

## Install

You need:

- a Wayland desktop
- a graphics card with a Vulkan driver
- `flatpak`
- a keyring, such as GNOME Keyring or KWallet, to remember your sign-ins

Then download the file for your computer from the
[latest release](https://github.com/Mars7x/Cubby/releases/latest) and open it:

- `cubby-x86_64.flatpak` for most PCs (Intel and AMD)
- `cubby-aarch64.flatpak` for 64-bit ARM computers

To update, do the same with the new release.

### Build it yourself

You also need `git`. Get Flathub's builder and the code:

```sh
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user flathub org.flatpak.Builder
git clone https://github.com/Mars7x/Cubby
cd Cubby
```

Then build Cubby and add it to your app grid, for your user only:

```sh
flatpak run org.flatpak.Builder --user --install --force-clean --disable-rofiles-fuse \
  --state-dir=target/flatpak-state --install-deps-from=flathub \
  target/flatpak-build packaging/flatpak/io.github.Mars7x.Cubby.yml
```

The first time, it also downloads the rest of the build tools, so it takes a while. To
update, run `git pull`, then build it again.

To uninstall:

```sh
flatpak uninstall io.github.Mars7x.Cubby
```

## Coming from Skiff

Cubby used to be called Skiff.
[This script](https://github.com/Mars7x/Cubby/blob/v2026.12.29/scripts/move-from-skiff.sh)
brings over your games, saves and settings. Install Cubby, close Skiff, then run it.
Afterwards, remove Skiff with `flatpak uninstall io.github.Mars7x.Skiff`.

Nothing is downloaded again. You sign in to Epic and Steam again once.

## Good to know

- Most Steam games need Steam itself. Cubby runs the real Steam client out of
  sight, so close any other Steam before you play.
- Games and settings are kept in `~/.var/app/io.github.Mars7x.Cubby/`, unless
  you choose another folder for games.
- Games with anti-cheat haven't been tested on ARM computers.
- Cubby isn't on Flathub yet.

## Documentation

- [Using Cubby](docs/usage.md): the user guide, with every keyboard shortcut
- [Design](docs/design.md): how Cubby looks and behaves
- [Engineering](docs/engineering.md): how to build, test and change it
- [Decisions](docs/decisions.md): why it's made the way it is
- [Changelog](CHANGELOG.md): what changed, newest first

## Licence

MIT or Apache 2.0, at your choice. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE). Cubby's icons are Skaera's, based on
Lucide's (ISC).
