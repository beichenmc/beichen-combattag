# beichen-combattag

Independent Rust/WASM PvP combat tagger plugin for BeichenMC with CombatLogX-compatible tagging, live countdown HUD, combat restrictions, and logout punishment.

Target runtime: **BeichenMC `v0.3.0-mc26.4`** (`beichenmc:plugin@0.14.0` / `wasm32-wasip2`).

## Features

- **Configurable Combat Tagging**: PvP and optional mob combat tagging, configurable duration (default 15s), bypass permission (`combattag.bypass`), disabled worlds, and creative/spectator filtering.
- **Live Diffed Countdown HUD**: Actionbar and/or Bossbar countdown refreshed at 1 Hz only when remaining seconds change. When 0 players are tagged, the scheduler task cancels and `PlayerCommandPreprocess`/`PlayerInteract` listeners mute automatically (0.000 ms/tick when idle).
- **Combat Restrictions**: configurable blocked or whitelisted commands (`/spawn`, `/home`, `/tpa`, `/warp`, etc.), flight disable on tag, optional firework-elytra boost blocking, trident riptide blocking, and enderpearl cooldown enforcement.
- **Logout Punishment**: `kill` (instant death + broadcast), `commands` (console commands with `{player}` / `{attacker}`), `keep-tag` (resumes remaining combat timer on rejoin), or `none`.

## Commands & Permissions

| Command | Permission | Description |
|---|---|---|
| `/combattag status [player]` / `/ct status` | `combattag.status` | Check combat tag status |
| `/combattag tag <player> [seconds]` / `/ct tag` | `combattag.tag` / `combattag.admin` | Manually tag a player |
| `/combattag untag <player>` / `/ct untag` | `combattag.untag` / `combattag.admin` | Remove a player's combat tag |
| `/combattag reload` / `/ct reload` | `combattag.reload` / `combattag.admin` | Reload `plugins/combattag/config.yml` |
| *(bypass)* | `combattag.bypass` | Exempt player from being combat-tagged |

## Build & Test

```bash
rustup target add wasm32-wasip2
cargo build --release -p combattag --target wasm32-wasip2
```

Output component: `target/wasm32-wasip2/release/combattag.wasm` (deploy alongside `combattag/plugin.toml` as `combattag.toml`).

### Host unit tests (`combattag-core`)

```bash
cargo test --target x86_64-pc-windows-gnu -p combattag-core
```

## Interoperability Notice

This is an independent Rust implementation built for BeichenMC. No upstream source code is copied or bundled. Not affiliated with or endorsed by CombatLogX or its authors.

## License

MIT License (see `LICENSE`).
