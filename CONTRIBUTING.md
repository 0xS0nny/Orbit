# Contributing

Thanks for helping. A few things keep the app safe for the racks it runs on.

## How changes get in

- `main` is protected. Every change, from people and from coding agents alike, goes on its own branch and
  comes in as a pull request; the maintainer reviews and merges it.
- One topic per pull request. Say what you changed, why, and **how you tried it**: on a real rack (which
  shape: how many Sparks, which head), in a second profile (`ORBIT_APP_HOME=<folder>`), or by tests only.
- `cargo test` must pass, and `cargo build --release` must build without warnings.

## Rules of the house

- **Nothing changes a device unasked.** Reading is free; anything that writes, starts, stops, deletes or
  restarts runs only on the user's click (most on a second click) and says what it will do.
- **Vade is the engine.** Use Vade's own commands and documented ways (`vade up`, `vade down`, `vade pull`,
  `vade status`, ...). Do not start engines behind Vade's back or edit Vade's files beyond what its guide says.
- **Every device part is removable.** Anything new that Orbit puts on a device also goes into the uninstall
  (`src/uninstall.rs`, `bundle/desktop-bits.sh`) and into the guide's "What it changes" table.
- **SSH:** share one connection per device (see `prep.rs`); many new connections trip firewalls that rate-limit
  port 22.
- **No personal data** in code, tests, screenshots or logs: use placeholder names (`spark-a1`) and addresses
  (`10.0.0.x`, `192.168.1.x`).
- Scripts that run on devices are tested for syntax (`bash -n`) in the unit tests; keep it that way.

## Reporting bugs

Open an issue with what you did, what you expected, what happened, and the job's log (Models → Activity has
a Copy button on each). Remove addresses and names you do not want public. For security problems see
[SECURITY.md](SECURITY.md).
