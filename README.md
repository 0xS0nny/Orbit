<p align="center">
  <img src="bundle/orbit-app.svg" width="112" height="112" alt="Orbit's icon: a planet with a moon on its orbit">
</p>

<h1 align="center">Orbit</h1>

<p align="center">
  <b>Your rack of NVIDIA DGX Sparks, from one window.</b><br>
  Find the devices, start a model across the Sparks, chat with it or open your coding agent on it.<br>
  Runs on <a href="https://vade.lol">Vade</a>.
</p>

<p align="center">
  <a href="https://github.com/0xS0nny/orbit/releases/latest">Download</a> ·
  <a href="#install">Install</a> ·
  <a href="docs/guide.md">Guide</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

## What it does

Vade is the engine: it runs a model across one or several Sparks over their fast cables. Orbit is the rest,
from one window on any Linux computer that can reach the rack:

- **Setup that finds your devices.** It searches the local network, you say what is what (Sparks, the head
  that runs the rack, a storage box, a switch), and it prepares each one: its own SSH key, Vade's installer,
  the head's access to the Sparks. No terminal steps.
- **Models.** Vade's models, which Spark holds which weights, downloads with Vade's own file check, copies
  from storage or between Sparks over the cables, start on the Sparks you choose, stop, logs, benchmarks.
- **Chat and coding agents.** Talk to the running model, or open OpenCode, Pi, Codex, Claude Code or Hermes
  on it in a terminal, from any computer, through a small key-protected gateway on the head.
- **The rack at a glance.** Devices drawn as they are cabled, live readings, updates for every device, cable
  health and speed, tokens and energy over time, power and cool mode for the Sparks.
- **On Omarchy:** a bar widget and a section in the Agents panel.

Orbit changes a device only when you ask, most of it on a second click, and `orbit uninstall` takes all of
its parts out again. See [the guide](docs/guide.md) for what it does, what it changes and where.

## Install

Three steps, no sudo:

1. **Download** the package for your computer from the [latest release](https://github.com/0xS0nny/orbit/releases/latest):
   `orbit-app-x86_64.tar.gz` for most PCs and laptops, `orbit-app-aarch64.tar.gz` for ARM (a Spark, a Mac with Linux),
   `orbit-app-arm64.tar.gz` for a Mac (Apple Silicon).
2. **Install** it:
   ```sh
   tar -xzf orbit-app-x86_64.tar.gz
   ./orbit-app-x86_64/install.sh
   ```
   On a Mac:
   ```sh
   tar -xzf orbit-app-arm64.tar.gz
   ./orbit-app-arm64/install.sh
   ```
3. **Start** it with `orbit` (or from your app launcher; on a Mac, from `~/Applications/Orbit.app`). On the first
   start it searches your network and walks you through the setup with buttons.

It installs into your home (`~/.local/bin`, on a Mac `~/Applications/Orbit.app` and `~/.local/bin`), needs no sudo,
and updates itself from the releases here.
Needs Linux with Wayland or X11 and `ssh`, `ping`, `ip` and `curl` — or macOS 12+ on Apple Silicon.

## Build

```sh
cargo build --release
./target/release/orbit-app
```

`scripts/package.sh --build <aarch64|x86_64> <out.tar.gz>` builds a release package.

## Status

Young and moving fast. It is built on and for one real rack (four DGX Sparks in a cable ring, a MikroTik
switch, a storage box, a head that is not a Spark); other shapes (one Spark, a Spark as the head, up to
eight Sparks) are handled but less tried. Issues and pull requests are welcome; see
[CONTRIBUTING.md](CONTRIBUTING.md).

Orbit is not made by NVIDIA or by the Vade project.

## License

[Apache-2.0](LICENSE). The background field and the wordmark's letterforms are a port of the vade.lol front
page (Apache-2.0); the fonts are under the SIL Open Font License. See [NOTICE](NOTICE).
