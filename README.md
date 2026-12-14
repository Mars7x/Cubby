<p align="center">
  <img src="data/icons/io.github.Mars7x.Skiff.svg" width="128" alt="">
</p>

<h1 align="center">Skiff</h1>

<p align="center">A game launcher for Linux, for Epic Games and Steam, written in Rust.</p>

![Skiff](docs/images/skiff.png)

## How it works

- **Epic Games:** sign in on Epic's own page, inside Skiff. Skiff downloads
  and updates your games straight from Epic.
- **Steam:** sign in with your password or a QR code, and Steam Guard.
  Skiff downloads games from Steam's servers itself. Games that need Steam
  run beside a Steam client Skiff keeps hidden inside its Flatpak, so you
  never see it. Steam allows one client per account, so close any other
  Steam before you play.
- **Your own games:** add a program (Windows or Linux) or a game installed
  as a Flatpak with **+**. Skiff finds its cover art by name.
- **Windows games** run with Proton (GE-Proton, through umu-launcher), each
  in a prefix of its own, which Skiff downloads and keeps up to date.
- **For both stores,** cloud saves sync around each launch, and
  achievements, friends and the stores themselves are in the window.
- **Downloads** run in a small background service, so they carry on after
  the window closes. Everything Skiff keeps, games included unless you pick
  another folder, is under `~/.var/app/io.github.Mars7x.Skiff/`.

## Install

Download `skiff-x86_64.flatpak` from the
[latest release](https://github.com/Mars7x/Skiff/releases/latest) and open
it, or install it with:

```sh
flatpak install --user skiff-x86_64.flatpak
```

## Build

To build it yourself you need only `flatpak` and `git`: Rust and everything
else come from the Flatpak SDK.

```sh
git clone https://github.com/Mars7x/Skiff
cd Skiff
scripts/install-flatpak.sh
```

The script fetches [Skaera](https://github.com/Mars7x/skaera), the UI toolkit,
beside Skiff the first time, installs Flathub's builder if needed, then builds
the Flatpak and installs it for your user. The first build downloads the SDK
and takes a while. Run it again to update.

How Skiff is made is in [docs/](docs/README.md), and the Flatpak in
[packaging/flatpak/](packaging/flatpak/README.md).

## Licence

MIT or Apache 2.0, at your choice. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE).
