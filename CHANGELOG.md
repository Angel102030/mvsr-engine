# Changelog — MVS-R

Engine release notes. Full format, field, and compatibility details live in
[`docs/FORMATO-DATOS.md`](docs/FORMATO-DATOS.md) and
[`docs/schemas/`](docs/schemas/).

## [0.4.0] - 2026-12-31

### Save

- **No save schema/version change**: remains **v76** and the reader stays
  backward-compatible with **v1–v76**.
- `exposicion_pasajeros` and `blindaje_direccional` are content-by-def:
  they are rehydrated from the manifest on load, copied by in-place morphs,
  and not persisted in saves.

### New APIs / combat

- **Passenger exposure (`exposicion_pasajeros: 0..=100`, default `0`)**:
  all incoming vehicle damage —projectile, instant, area, effects/DoT,
  cron `Dano`, and `Mundo::daniar`, except `Orden::Danar`— replicates
  `floor(incoming * exposure / 100)` to each passenger still inside,
  using raw incoming damage before vehicle mitigation. Passengers apply
  their own resistances/layers with the same aggressor and channel. An
  immortal (`hp: None`) vehicle still replicates exposure.
- **Directional armor (`blindaje_direccional: { frente, costado, espalda }`)**:
  integer percentages `0..=500` (default `100` each) classified against the
  defender's `rumbo` in three fixed 120° zones using integer dot products.
  Projectiles use `-vel` at impact (post-bounce), instants use the
  target→origin vector, and areas use target→area-center. Damage without
  direction or an unoriented body applies `100%`. Applied before
  resistances and layers; `exposicion_pasajeros` keeps using raw incoming
  damage before directional armor/resistances/layers.
- **Public impact face**: internal `Hecho::Dano` carries `cara:
  Option<CaraImpacto>` (`Frente | Costado | Espalda`) and is projected to
  drivers as `Effect::Dano { victima, agresor, cantidad, canal, cara }`,
  drained through `Mundo::drenar_efectos()`. The driver effect queue is
  bounded to `EFECTOS_TOPE` (1024), dropping oldest entries if not drained.
- Manifest schema and `docs/FORMATO-DATOS.md` document both new fields,
  including `plantillas`.

### Fixes / behavior changes

- **One shot per turret per tick**: a manual instant shot reserves cadence
  so a second manual order or the automatic turret cannot fire again in
  the same tick; a pending manual projectile order blocks automatic fire
  for that turret in the same tick.
- **Collision-aware fixed-fuse preview**: with `detona_al_impactar` the
  preview stops at walls and visible body impacts, matching `paso`;
  hidden bodies behind fog/veil do not shorten the aim.
- **Incremental per-cell navigation cache invalidation (D1)**: local
  terrain changes patch `pasa_tablas`, visibility, disks, block edges and
  bounded caches in place instead of clearing all navigation caches;
  `invalidar_campos()` remains the full fallback. Portal selection is now
  deterministic and independent of cache history (can change routes
  versus earlier first-caller behavior). Release benchmark on the
  1000×1000 lab: break tick `244.40 ms → 13.38 ms`, next tick
  `41.40 ms → 9.48 ms`.

### Breaking / compatibility changes

- **`Effect` adds the `Dano` variant**: external exhaustive `match`
  expressions over `Effect` must add the new arm or `_`.
- **`Cuerpo` / `Entidad` add fields** (`exposicion_pasajeros`,
  `blindaje_direccional`): external struct literals must declare them or
  use `..Cuerpo::nuevo()`.
- New public exports: `BlindajeDireccional`, `CaraImpacto`, `EFECTOS_TOPE`.
- Replays/balance may change from the single-shot-per-tick fix and from
  deterministic navigation portal selection; no automatic replay
  migration.

## [0.3.0] - 2026-12-31

### Save

- **Save bump to v76**: adds `predecir` on stored turrets (additive; absent
  = `false`, preserving historical linear prediction). The reader remains
  backward-compatible with **v1–v76**; missing fields in old saves use their
  defaults.
- No save change for the new orders or public readings: orders are not
  persisted and `utilidad` is content rehydrated from manifests.

### New APIs

- **`predecir_impacto` and turret `predecir` (B1)**: pure deterministic
  integer quadratic intercept helper with checked arithmetic and no
  floating point; opt-in `predecir: true` on projectile turrets (default
  `false`) accounts for cannon offset and sets predictive `punto_llegada`
  destinations.
- **Normalized utility traits (C1 #1/#2)**: `agencia::mejor_oferta` scores
  traits on a fixed integer scale `0..=1024` (`1024 = 1.0`): `cercania =
  1 - distancia / alcance`, `dano` relative to target `hp_max`, and `vida`
  relative to recipient `hp_max`. New `Pesos.urgencia` exposes the actor's
  missing-HP fraction on healing `Usar` offers.
- **Atomic item and damage orders**: `Orden::DarItem`, `Orden::QuitarItem`,
  `Orden::SoltarDrop`, and `Orden::Danar`; `Danar` runs through resistances
  and ordered layers and is the only path that bypasses `DentroDe`
  suspension.
- **Public pure readings**: `Mundo::casillas()` and
  `Mundo::vars_globales_def()`.

### Breaking / compatibility changes

- **Utility weight scale changed** from raw trait units to the normalized
  `0..=1024` fixed scale (`1024 = 1.0`); existing manifests with `utilidad`
  must recalibrate `utilidad.pesos`.
- **`SetTile` now allows non-blocking tiles under entities** (including
  `al_cero` transitions), which may change old replays.
- **`Orden` adds four variants** (`DarItem`, `QuitarItem`, `SoltarDrop`,
  `Danar`), breaking exhaustive external `match` expressions.
- Passenger death drops now fall at the vehicle's current position;
  `SoltarDrop` rejects coordinates outside map bounds.

### Other

- Drop state participates in the agency revision photo.
- Manifest/save schemas and `docs/FORMATO-DATOS.md` updated for the new
  contracts.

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
