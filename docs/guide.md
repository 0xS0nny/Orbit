# Orbit guide

Orbit (`orbit-app`) is a desktop app for a rack of NVIDIA DGX Sparks that runs on
[Vade](https://vade.lol). Vade is the engine; Orbit sets the rack up, starts and stops models,
moves weights and shows what happens. The program is `orbit-app`, because `vade` is Vade's own command line;
the installer adds the short name `orbit`.

## Build and run

```sh
cargo build --release
./target/release/orbit-app
```

Needs Linux with Wayland or X11, `ssh`, `ssh-keygen`, `ssh-keyscan`, `ping`, `ip` and `curl`.
`scripts/package.sh --build <aarch64|x86_64> <out.tar.gz>` builds the release package (with cargo-zigbuild
against glibc 2.31 when it is there); unpack it and run `./install.sh` (no sudo).

## What it does

**First start.** A welcome, then a search of the local network (one ping per address, the neighbour table,
the first line of each SSH server, a name look-up; nothing is logged in to). You tick what belongs to the
rack, say what each device is, which one runs the rack (the *head*: a Spark, or another computer), and
whether you reach it over **Local** (the rack's local network) or **Tailscale** too.

**Preparing.** For each Spark, storage box and other computer the app shows the SSH key's fingerprint, asks
for your login once, adds its own key there and looks the device over. Then Vade: its own installer on each
Spark (`curl -fsSL https://vade.lol/install.sh | sh`), Vade's published build on a head that is not a
Spark, and the head's own access to the Sparks, which Vade needs.

**The rack.** After that the app opens on the rack. Five words at the top change what the one frame shows:

| Word | In the frame |
|---|---|
| Rack | The devices drawn in a row, their cables as Vade names them, and what runs. Click a device for its readings and a fresh look; its power, cool mode and screen memory are icons on its title line. A Spark: its updates and the weights on its disk (delete what you no longer need). A switch (MikroTik): ports, speeds, which device is on which. A storage box: where it keeps the models |
| Models | Vade's models and where each is held; weights downloaded with Vade's own `vade pull`, copied from storage or from another Spark over the cables; Vade's plan before a start; start on the Sparks you choose (pairs that are cabled together) and stop; logs, benchmark, verify; the coding agents ("Open in"), in a terminal. Jobs run side by side; each has its own card with progress and log |
| Chat | Talk to the model that runs |
| Usage | Tokens and energy of the last 24 hours and in all, written down by the keeper on the head; whether a model comes back after a power cut |
| Setup | Devices (keys, logins, updates for each, Orbit on other computers), Vade (its version everywhere, install and update), Cables (live traffic, health, a speed test, `vade cable`, addresses for cables that have none), Scan devices; at the foot of Devices, Remove Orbit from the rack |

## On the desktop

- **Updates** wait somewhere: a mark in the upper right corner with a heartbeat and their number. Pointing at it lists them; a click opens the list with a button for each (a Spark's system updates are installed by its helper; not on Sparks a model runs on). Setup → Devices has the same buttons and "Update all".
- **Pointing at a device** (on the rack, or in the strip above every view) unfolds a card with what matters about it; pointing at a day of Usage does the same for that day.
- **One window.** A second `orbit-app` hands its wish to the one that runs and ends.
- **Omarchy's bar** (`bar-plugin/orbit-app.bar`, put on the bar by the installer): Orbit's mark. It turns while a model serves, faster while the model answers. Its panel shows the model (Stop on a
  second click; a click opens the chat), every Spark with its readings, the other devices and the
  power. It shows what `orbit-app --status` prints: what the open app knows, or, when the app is
  closed, what the head answers to `vade status`.
- **Omarchy's Agents panel:** while the app is open, a section "Orbit" with the model and Spark count,
  memory and load (`~/.local/state/omarchy/agents/usage/orbit-app.json`; removed when the app closes).
- **Omarchy's icon styles:** Orbit's icon follows the style picked in Omarchy (Papercraft, Arcade, or Original,
  its own icon), in the theme's colours. The installer puts Orbit's drawing for each style in
  `~/.config/omarchy/icons/<style>/`, where Omarchy lays a user's icons over its own sets, and its own icon in
  `~/.local/share/icons/hicolor/256x256/apps`, as Omarchy's web apps do.

## A head with an encrypted disk

After a restart such a head waits for its disk password behind a small SSH door of its own (dropbear
in its boot image). Orbit knows that door by a name in this computer's `~/.ssh/config` with "unlock"
in it (e.g. `server-unlock`); the door answers only while the disk waits, as dropbear. Then the Rack
page, the head's drawing and the bar say "waits for its disk password", with **Unlock**: a terminal opens
at the door (with this computer's own key, which the door takes) and the password is typed there.

## Remote access

The round **Remote access** button in the upper right corner (left of the updates mark) puts a small gateway on the head (`~/.orbit-app/gateway.py`,
user service `orbit-app-gateway`, no root). It passes requests to Vade's engine on the head, only with
the rack's key (`Authorization: Bearer KEY` or `x-api-key: KEY`), so any OpenAI- or Anthropic-style
tool can use the model; it keeps running while the app is closed or this computer is off.

- **Local:** it listens on the head's local address; a head with ufw needs the port opened once
  (the panel does it with your sudo password).
- **Tailscale:** it listens on the head's Tailscale address, port 18181: reachable from anywhere in your
  tailnet.

This is set on the head, for every tool. How this computer itself reaches the rack is its own choice, in
Setup › Network.

### The rack at this computer's own address

On a computer that is not the head, Orbit keeps the rack's model at `http://127.0.0.1:18080/v1`, the
address Vade itself uses on the head. A user service (`~/.config/systemd/user/orbit-app-rack.service`,
no root; on a Mac the launch agent `~/Library/LaunchAgents/com.github.0xS0nny.orbit.rack.plist`) holds an SSH tunnel with the app's own key to the door on the head, to its side for the head's
own programs, which asks no key. The app puts it up while it runs and takes it away where this computer
is the head; the way to the head is chosen anew at each connection, so it follows the computer from home
to away. A tool set up for a model server of its own finds the rack there with no key and no model name:
in Hermes, a custom endpoint `http://127.0.0.1:18080/v1` with the model left blank asks at each new
session which model runs, and finds none while none does.

## Network

**Setup › Network** shows how this computer reaches the rack right now, what it sees of **Local** (its own
connection, Wi-Fi or a cable, and how fast each device answers a ping) and of **Tailscale** (this computer
and the head in your tailnet, a direct path or Tailscale's relay, how fast the head answers), and the choice
(the pointer on one says what it does):

- **Automatic:** Local while this computer is in the rack's local network, Tailscale when it is not.
- **Local:** only in the rack's local network.
- **Tailscale:** always, also in the local network.

Over Tailscale only the head is reached by its Tailscale address; the other devices are reached through
it. The choice is kept on this computer only (`way` in `rack.toml`): nothing changes on the head or the
other devices, which reach each other as before. A choice that cannot work right now (Tailscale not
connected here, the head not in your tailnet, this computer not in the local network) is not offered.

"New key" makes the old key stop working at once.

## Weights

Models lists Vade's own models (the pinned revisions of `vade pull` and Vade's docs). For the one
chosen, **Weights** says which Sparks hold it and whether the storage box's model folder has it
(`<folder>/<org>/<name>`), and offers: copy from where it is, download onto a Spark (Vade's own
`vade pull`), or download into the storage folder (`spark/hf-pull.py` on the box: the pinned revision,
the files `vade pull` takes, every file checked; started again it goes on where it stopped). This also
works while another model runs.

## Live numbers

While a model serves, the upper left corner shows it live: tokens a second and tokens so far of the
answers being written, and how many are written or waiting. Pointing at it unfolds each answer, the
last one, and the engine's totals. The tokens are counted by Orbit's door on the head
(`~/.orbit-app/gateway.py`) as they stream through it: Orbit's chat, the agents it starts and remote
access. On the head itself `orbit code` needs no setup at all.

## In the terminal

`orbit` and `orbit-app` are the same program (the installer adds the short name when no other
program is called `orbit`). `orbit help` prints this list.

| Command | What it does |
|---|---|
| `orbit` | open the app, or bring it to the front |
| `orbit open rack\|models\|chat\|usage` | open the app on that view; `orbit open device ADDRESS` on one device |
| `orbit code` | OpenCode in the folder you are in, on the model the rack runs (its own settings and server; yours stay untouched) |
| `orbit code pi\|codex\|claude\|hermes` | the same with Pi, Codex, Claude Code or Hermes; words after the name go to the agent (`orbit code claude -p "…"`). Each gets Orbit's own settings (provider "Orbit"); your own settings and logins of these programs are not used |
| `orbit connect URL KEY` | on a computer without the rack set up: keep the way to its remote access, for `orbit code` there |
| `orbit status` | what the rack does, as JSON (the bar reads this) |
| `orbit stop` | stop the model that runs (Vade's own stop) |
| `orbit power DEVICE restart\|off` | restart or power off a device, the way it allows: a Spark through the helper, a MikroTik switch with RouterOS (when the login may reboot), a storage box or computer with sudo for `poweroff` without a password |
| `orbit shell DEVICE` | a terminal on a device |
| `orbit unlock` | after a restart: a terminal at the head's unlock door, for its disk password |
| `orbit version` | which Orbit this is |
| `orbit uninstall` | remove Orbit: its parts on the rack's devices first, then everything on this computer (see Uninstall); `--here` this computer only, `--yes` without asking |

## What it changes, and where

Everything that changes a device runs only when you ask, most of it on a second click.

| Where | What |
|---|---|
| This computer | `~/.config/orbit-app/`: the rack file `rack.toml`, the app's own SSH key, its list of trusted devices. Where it is not the head: the service `~/.config/systemd/user/orbit-app-rack.service` (the rack's model at 127.0.0.1:18080, see Remote access) |
| Each prepared device | One line in `~/.ssh/authorized_keys` (the app's key) |
| The head | Its own SSH key if it has none, known-hosts lines for the Sparks, and `~/.orbit-app/` (scripts and logs of long commands, benchmark tables). On a head that is not a Spark: Vade's build in `~/.vade`. If you install the keeper: `~/.orbit-app/keeper.sh`, its history, and the service `~/.config/systemd/user/orbit-app-keeper.service` |
| Each Spark | The head's key in `~/.ssh/authorized_keys`; what Vade's installer and Vade itself write; weights under `~/models`. For copies over the cables (Vade's `vade stage`, run on the Spark that has the model): on that Spark a key of its own if it had none (`~/.ssh/id_ed25519`), the others' host keys in `~/.ssh/known_hosts` and Vade's setup for the copy in `~/.orbit-app/stage.conf`; on the others its key in `~/.ssh/authorized_keys` (lines marked `orbit-app-spark-trust`, taken away by the uninstall). If you install the helper (your sudo password, once): `/usr/local/sbin/orbit-app-helper`, `/etc/sudoers.d/orbit-app`, `/etc/systemd/system/orbit-app-gpu-clock.service` |

Where Orbit switches linger on for the keeper or the gateway (their services then run without a login), it
writes `~/.orbit-app/linger-by-orbit` there, so that an uninstall knows it may switch it off again.

The app never reads or writes your own `~/.ssh` on the computer it runs on, unless that computer is the
head and you give it access to the Sparks. A password is used for the logins you ask for and not kept.

## Uninstall

Setup → Devices → **Remove Orbit from the rack…** at the foot of the page (or `orbit open uninstall`; in a terminal `orbit uninstall`) takes Orbit out again and
leaves nothing of its own behind. It says first what goes where and what stays, and acts on a second click.

1. **The rack's devices** ("From the rack's devices too", on when a rack is set up), the head last, as the way
   to the others may lead through it. On each device: what Orbit's job scripts are doing is checked first (a
   device with a job of Orbit's still running is left alone and listed); then the root-owned parts with your
   sudo password, as the helper's install asked for it (`/usr/local/sbin/orbit-app-helper`,
   `/etc/sudoers.d/orbit-app`, cool mode's unit and setting — its stop puts the graphics card's clock back to
   normal —, `/etc/sudoers.d/orbit-app-power`, the update log, the firewall rule for remote access); then the
   login's own: the keeper's and the gateway's services, `~/.orbit-app` (history, gateway key, job scripts and
   logs, the download script on a storage box), the head's shared SSH connections, linger where Orbit wrote
   down that it switched it on and nothing else of yours needs it; and the app's key line in
   `~/.ssh/authorized_keys` last (only that line; every other line and the file's permissions stay). A switch
   gets MikroTik's own commands for the imported key. A device that is off or refuses is listed with the
   commands to type there by hand, and does not stop the others.
2. **This computer:** the program and the `orbit` link, the launcher entry and icon (and Orbit's drawing in
   Omarchy's icon styles, `~/.config/omarchy/icons/<style>/orbit-app.svg.tpl`), the bar widget and its
   place on the bar, the Agents panel's record and Orbit's mark there, `~/.config/orbit-app` (the rack file,
   the app's key, its trusted devices), what it keeps in `$XDG_RUNTIME_DIR` and its open SSH connections,
   the service that keeps the rack's model at 127.0.0.1:18080 here, and the `orbit-app` package where sudo needs no password (else the command is said). The window closes;
   a script started apart from it waits for it, removes all of that and itself, and says so on the desktop.

**Stays:** Vade (`~/.vade`, `~/.config/vade`) and what it runs — a model that runs keeps running, Orbit
stops nothing —, model weights, your rack's cabling (the cables' addresses and MTU, their firewall openings),
the head's own access to the Sparks and the storage box (Vade needs it), installed system updates, the
firmware's memory setting for a screen, Orbit installed on another computer. 
While a job of the app runs (a copy, a start, an update), Uninstall waits until it has ended.

In a second profile (`ORBIT_APP_HOME`), step 2 removes only that profile's files; the program stays.

`install.sh --remove` does step 2 only, from the same list
(`orbit_app_remove_here` in `bundle/desktop-bits.sh`).

## Options

| Option | For |
|---|---|
| `ORBIT_APP_HOME=<folder>` | Another folder than `~/.config/orbit-app`: a fresh profile |
| `ORBIT_APP_HISTORY=<file>` | Read the history from another file on the head (for trying the Usage view) |
| `ORBIT_APP_ENDPOINT=<url>` | Chat against another address than the head's (a stand-in, for trying it) |
| `code [opencode\|pi]` | A coding agent in the folder you are in, on the model the rack runs (a tunnel when the head is another computer; your own agent settings are not touched) |
| `--power ADDRESS restart\|off` | Restart or power off a Spark (needs its helper; the bar asks twice) |
| `--shell ADDRESS` | A terminal on a device |
| `--status` | What the rack does, as one JSON object (for the bar) |
| `--stop` | Vade's own stop, on the head |
| `--open rack\|models\|chat\|usage\|setup\|uninstall` | Show that view in the app that runs, or open the app |
| `--welcome` | Show the welcome although a rack is declared |
| `--scan` | The network search in the terminal, no window |
| `--bench [W H SCALE]`, `--still FILE` | The cost of the background, and one picture of it |
| `--find`, `--declare`, `--prepare`, `--engine`, `--run`, `--plan`, `--cables`, `--device ADDRESS`, `--chat TEXT`, `--history`, `--page models|devices|network|cables|theme|vade|uninstall`, `--wires`, `--words`, `--show WORD` | Go to a screen or do one reading thing by itself; used for screenshots |

## Not built yet

Switches other than MikroTik; Vade's own gateway, sessions and tools; a tray icon; a bar widget for desktops
other than Omarchy; packages for distributions (the release package installs into your home).

## Credits

The background field and the wordmark's letterforms are a port of the canvas on the vade.lol front page,
by the Vade contributors (Apache-2.0), used with the author's agreement. The device drawings and
everything else are this project's own.
