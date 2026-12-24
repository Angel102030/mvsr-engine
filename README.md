# MVS-R — deterministic realtime 2D engine

> **Language note:** This README is in English. The canonical documentation
> and error messages are written in Spanish by design; code identifiers and
> JSON keys include both Spanish and legacy English names. See
> [`README.es.md`](README.es.md) for the Spanish entry point and the docs under
> [`docs/`](docs/).

MVS-R is a small **realtime-first, deterministic, data-driven** 2D top-down
engine in Rust. Entities live on a grid with fixed-point positions (1024 units
per cell); content is declarative JSON (manifests, maps, conditions, actions,
offers) and the engine validates it hard before loading it. The simulation
(`Mundo`) is pure: it does no I/O and never reads the wall clock — a driver
decides when to advance ticks and how to present the world
(`Mundo -> Marco -> driver`). Loading content (`faro`) and compiling maps
(`mapa-mvsr`) are explicit calls outside the tick loop.

This repository contains **only the engine**: no renderer, server, networking,
game CLI or game content. It ships the minimal test corpus in `contenido/labs/`
and a headless example.

## Heads-up: agents at work

Almost everything here —code, tests and docs— is written and maintained by AI
agents working in parallel, with a human setting direction and reviewing what
ships. It is young and moves fast: the data format and APIs still change
between commits, so expect rough edges, breaking changes and the occasional
bug. If something breaks, open an issue — and don't build anything on top that
you can't afford to migrate.

## Workspace

| crate | role |
|---|---|
| `motor-reloj` | the engine: world, tick step, content loader (`faro`), offers (`agencia`), save, replay, maps, tiles |
| `vocabulario` | declarative content types (conditions, actions, definitions) |
| `mapa-mvsr` | compiler from ASCII `.map` sources to the binary map artifact |
| `formato-mapa` | neutral binary map format (header, chunks, RLE) |
| `comun` | deterministic xorshift64* RNG shared by the engine |

## Requirements and build

- Rust stable (edition 2024).
- No system dependencies beyond a Rust toolchain.

```bash
cargo build --workspace
cargo test --workspace
```

Tests compile maps from `contenido/labs/**/maps/*.map` into `.map.bin`
archetypes (ignored by git) before loading the worlds.

## Quick start

Run a lab of the internal corpus for 20 ticks:

```bash
cargo run -p motor-reloj --example simular_lab -- lab_dominios_mvsr 20
```

Programmatically:

1. Compile the maps of a content root: `mapa_mvsr::compilar_directorio(raiz)`.
2. Load a lab or game manifest: `let mut m = faro::cargar(&raiz, "lab_dominios_mvsr")?;`.
3. Advance the world: `m.mundo.paso(&[]);` (or pass `Orden` values).
4. Read state from `m.mundo` (tick, entities, vars, digest via `agencia::digest`).

A content root holds `labs/<id>/manifest.json` plus its `maps/` (ASCII `.map`
sources; the runtime reads only the compiled `.map.bin`). The repo's internal
test corpus lives in [`contenido/labs/`](contenido/labs/) and is indexed in
[`docs/CORPUS.md`](docs/CORPUS.md).

## Documentation

Canonical docs are in Spanish (the project's working language):

- [`docs/DISENO.md`](docs/DISENO.md) — what the engine is and its design.
- [`docs/FORMATO-DATOS.md`](docs/FORMATO-DATOS.md) — manifest, maps, tiles,
  rules, items, and save format.
- [`docs/DOCTRINA-INFRAESTRUCTURA.md`](docs/DOCTRINA-INFRAESTRUCTURA.md) —
  growth doctrine: the engine is infrastructure, games are tests.
- [`docs/CORPUS.md`](docs/CORPUS.md) — the internal lab corpus.
- [`docs/schemas/`](docs/schemas/) — JSON Schemas for manifests and saves.

## License

- **Code** (the Rust crates and tooling in this repository): dual-licensed
  under `Apache-2.0 OR MIT` — see [`LICENSE-MIT`](LICENSE-MIT) and
  [`LICENSE-APACHE`](LICENSE-APACHE).
- **Content and documentation** (`contenido/` and `docs/`): `CC-BY-4.0` — see
  [`LICENSE-CC-BY-4.0`](LICENSE-CC-BY-4.0).
