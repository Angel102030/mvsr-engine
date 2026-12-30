# Changelog — MVS-R

Engine release notes. Full format, field, and compatibility details live in
[`docs/FORMATO-DATOS.md`](docs/FORMATO-DATOS.md) and
[`docs/schemas/`](docs/schemas/).

## [0.2.0] - 2026-12-30

### Save

- **Save bump to v75**: adds `detona_al_impactar` on in-flight projectiles
  and on legacy-template `al_expirar` (additive; absent = `false`). The
  reader remains backward-compatible with **v1–v75**; missing fields in old
  saves use their defaults.
- Also includes the additive v74 changes (`empuje_blanco`) and the remaining
  fields documented in `FORMATO-DATOS.md`.

### New APIs

- **`empuje_blanco` (B5)**: opt-in integer physical impulse on instant
  attacks, projectiles, and `ImpactoArea`, with faro bounds and clamping on
  save load.
- **`Orden::Despawn` (B6)**: deterministic removal without death, drops, or
  death events, with reference cleanup.
- **`Orden::Curar` and `DestinatarioCron` (B7)**: healing capped by effective
  `hp_max` and cron recipient selection by def/role.
- **`Mundo::linea_vista` (B8)**: public sightline query with integer
  Bresenham, cost, and remaining budget.
- **`Mundo::buscar_nacimiento` (B12)**: deterministic ring search using
  `puede_engendrar`, bounded by map size (or 256 without a map).
- **`al_expirar.detona_al_impactar` (C2)**: opt-in boolean (default `false`)
  so a projectile with `colision: "todo"` detonates its area on hitting a
  body or wall, at the last free point before the solid cell on wall hits,
  without double detonation with TTL, `punto_llegada`, or `al_impactar`.

### Breaking balance / replay changes

- **Fixed the `cadencia` off-by-one (`N+1 -> N`)**: `cadencia: N` now fires
  every `N` ticks instead of `N+1`, for both automatic turrets and manual
  instant/projectile attacks. `cadencia: 1` doubles automatic turret output
  (30 -> 60 in 60 ticks); `cadencia: 3` goes from 15 to 20; `cadencia: 20`
  goes from every 21 ticks to every 20 ticks.
- This changes balance and **state digests for prior replays with turrets or
  manual attacks**; there is no automatic replay migration.
- Pre-existing limitation documented (follow-up): two instant shots in the
  same tick (two manual orders or manual + automatic) still do not block
  each other.

### Other

- The engine RNG now lives inside `motor-reloj` as the `rng` module (the
  `comun` crate is gone).
- Manifest/save schemas and `docs/FORMATO-DATOS.md` updated for the new
  contracts.
