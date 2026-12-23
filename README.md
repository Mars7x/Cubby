<p align="center">
  <img src="data/icons/io.github.Mars7x.Skiff.svg" width="128" height="128" alt="">
</p>

<h1 align="center">Skiff</h1>

<p align="center">A game launcher for Linux.</p>

![Skiff showing a library of games](docs/images/skiff.png)

Skiff keeps your Epic Games, Steam and own games in one library, and installs,
updates and starts them. It fits a desktop, a laptop or a phone-sized screen.

Skiff is written in Rust with the [Skaera](https://github.com/Mars7x/Skaera)
toolkit, and runs on Linux with Wayland.

## Features

- One library for Epic Games, Steam and games you add yourself
- Downloads and updates that carry on after you close the window
- Windows games through Proton, which Skiff sets up for you
- Cloud saves, with backups you can go back to
- Achievements, add-ons, friends and chat
- The Epic Games and Steam stores inside Skiff, already signed in
- Cover art for your own games
- Gamescope, MangoHud and GameMode for those who want them
- 64-bit ARM computers, as well as ordinary PCs
- Swiping back and forward, on a touchpad or a touchscreen
- Light and dark styles that follow your desktop

## Install

You need:

- a Wayland desktop
- a graphics card with a Vulkan driver
- `git` and `flatpak`
- a keyring, such as GNOME Keyring or KWallet, to remember your sign-ins

Then run:

```sh
git clone https://github.com/Mars7x/Skiff
cd Skiff
scripts/install-flatpak.sh
```

This builds Skiff and adds it to your app grid, for your user only. The first
time, it also downloads the build tools, and Skaera into a folder beside Skiff,
so it takes a while.

To update, get the new code and install again. Do the same in the `skaera`
folder beside it:

```sh
git -C ../skaera pull
git pull
scripts/install-flatpak.sh
```

To uninstall:

```sh
flatpak uninstall io.github.Mars7x.Skiff
```

## Good to know

- Most Steam games need Steam itself. Skiff runs the real Steam client out of
  sight, so close any other Steam before you play.
- Games and settings are kept in `~/.var/app/io.github.Mars7x.Skiff/`, unless
  you choose another folder for games.
- Games with anti-cheat haven't been tested on ARM computers.
- Skiff isn't on Flathub, and there's no ready-made download yet.

## Documentation

- [Using Skiff](docs/usage.md): the user guide, with every keyboard shortcut
- [Design](docs/design.md): how Skiff looks and behaves
- [Engineering](docs/engineering.md): how to build, test and change it
- [Decisions](docs/decisions.md): why it's made the way it is
- [Changelog](CHANGELOG.md): what changed, newest first

## Licence

MIT or Apache 2.0, at your choice. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE). Skiff's icons are Skaera's, based on
Lucide's (ISC).
