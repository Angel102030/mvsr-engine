# Benchmarks de MVS-R

Suite determinista de `Mundo::paso` y del roundtrip de `SaveMvsr`, en
`motor-reloj/examples/benchmarks.rs`. No añade dependencias: usa solo
`std::time::Instant` y `std::hint::black_box`.

## Reglas de medición

- **Siempre `--release`**. Nunca mezclar números de debug.
- El setup (construcción de mundos, compilación/carga del mapa binario,
  poblado inicial) queda fuera del cronómetro.
- Warmup por escenario antes de medir: `50` ticks en el modo normal y
  `100` ticks con `--completo`. Los ticks de warmup se descartan. En
  `save_roundtrip` el warmup se limita a `min(20)` roundtrips para no
  alargar la preparación.
- El loop medido solo llama a `Mundo::paso(ordenes)` (o al roundtrip de
  save) y cronometra con `Instant`. No hay `println!`, I/O ni
  colecciones nuevas dentro del loop; las muestras viven en un vector
  preasignado. En `save_roundtrip`, la serialización/parseo del save
  asigna su propio buffer, que es justamente el trabajo medido.
- Cada escenario usa una semilla fija (`SEMILLA_BASE` y un XOR propio).
  Al terminar se imprime `agencia::digest`; el runner vuelve a construir
  y correr el escenario desde cero y falla si el digest no coincide.
  También verifica que el digest del mundo recargado sea igual al
  original en `save_roundtrip`.
- Se reportan `N` operaciones, entidades activas, proyectiles en vuelo,
  órdenes/tick, `avg`, `p50`, `p95`, `p99`, `max` (en µs por tick; en
  `save_roundtrip`, µs por roundtrip) y `digest`.
- **CI no mide tiempos**: `ci.yml` solo compila el example en release
  (`cargo build --release --locked -p motor-reloj --example benchmarks`).
  El runner no falla por milisegundos; solo falla por digest no
  determinista o por el digest divergente del roundtrip.

## Uso

```bash
# Suite rápida (N=60, warmup=50; ~14 s ya compilado en este equipo)
cargo run --release --example benchmarks

# Suite larga (N=180, warmup=100)
cargo run --release --example benchmarks -- --completo

# Filtrar por nombre (subcadena)
cargo run --release --example benchmarks -- navegacion_anclados
cargo run --release --example benchmarks -- proyectiles

# Smoke de CI / iteración rápida
cargo run --release --example benchmarks -- --ticks 5 navegacion_anclados
```

## Escenarios

| Escenario | Qué construye | Qué regresión caza |
|---|---|---|
| `navegacion_anclados` | Mapa 128×64 con pilares, 256 móviles persiguiendo una meta lejana y 256 obstáculos anclados chicos (radio 220). | Índices `AncladosNav` (cubos 4×4), anti-atasco de navegación, steering con colisiones y obstáculos. |
| `navegacion_anclado_gigante` | El mismo mundo más una estructura anclada gigante (radio 3000) en el centro. | Coste global del `max_radio` de anclados: un gigante no debe degradar a todos los cuerpos. |
| `pathfinding_plano` | Mapa 100×64 abierto, 96 móviles con `MoverA` reemitido cada tick a destinos lejanos distintos. | Atajo de recta, coste uniforme y ruta en zona sin obstáculos. |
| `pathfinding_laberinto` | Laberinto serpenteante 65×65, 4 móviles con `MoverA` cada tick a metas distintas; cada ruta recorre el laberinto completo. | Expansión A*, caché local/portales y coste por búsqueda en el peor caso de corredores. |
| `pathfinding_pocos_obstaculos` | Mapa 100×64 con paredes rectangulares escasas y esquinas; 16 móviles con `MoverA` a metas variadas. | Atajos por bordes, esquinas, disco de radio, rectas que rozan sólidos y rutas casi despejadas. |
| `pathfinding_variable` | Mapa 128×64: tercio plano, centro con pilares densos y cola con pocos muros; 16 móviles con `MoverA` a metas variadas. | Transiciones entre zonas y cachés (bloques, campos, segmentos) al cambiar la densidad de obstáculos. |
| `combate_masivo` | Arena 120×72, 128 vs 128 cuerpos (256) con 512 torretas activas, proyectiles rápidos (4096), área al expirar con `falloff`, daño inmediato de área, cura directa (`EfectoDef`/`EfectoOp::Cura`), locks dinámicos y `concentrar_fuego`. | Adquisición de blanco por torreta, reparto/concentración de fuego, colisiones de proyectiles, áreas/efectos, separación de cuerpos y mortalidad. |
| `proyectiles_masivos` | 512 tiradores contra 32 blancos; 4 plantillas: recto rápido, guiado con rozamiento/dispersión y cura, acelerado con rampa y dispersión, y portador `colision: ninguna` con área al expirar. Cadencia 2. | Miles de proyectiles en vuelo con trayectorias distintas: guiado, aceleración, rozamiento, dispersión, áreas y efectos de impacto. |
| `proyectiles_nacimiento` | 64 tiradores con 4 torretas cada uno disparando cada tick (256 nacimientos/tick) contra 16 blancos, con las 4 plantillas anteriores. | Coste de nacimiento y cola de proyectiles a ritmo alto, cooldowns, TTL y reutilización de plantillas. |
| `percepcion_sin_los` | Mapa 96×48 partido por un muro; 192 exploradores azules con `bando:rojo` en percepción/selector/torreta y `radio_sin_los` condicionado a la var global `alerta=1`, contra 64 blancos rojos. | Evaluación de `radio_sin_los` activo con `cuando`, whitelist `bando:<nombre>`, adquisición y reacciones; comparar contra el inactivo. |
| `percepcion_sin_los_inactivo` | El mismo mundo con `alerta=0` (la condición de `radio_sin_los` es falsa). | Línea base del coste de percepción/adquisición sin el bypass; la diferencia con el activo debe ser explicable. |
| `mapa_cache_hits` | Mapa binario 640×640 (400 chunks de 32×32, más que los 256 de `CAPACIDAD_CACHE_DEFECTO`), 512 cuerpos moviéndose dentro de unas pocas celdas centrales. | Acceso local repetido a chunks: el caché debe reutilizar sin misses sistemáticos. |
| `mapa_cache_miss` | El mismo mapa y 512 cuerpos distribuidos por todo el mapa moviéndose en diagonal. | Thrashing de la caché de chunks: el conjunto de trabajo supera 256 chunks; debe verse el coste de misses/evicción frente a `mapa_cache_hits`. |
| `save_roundtrip` | Mundo poblado de 128 cuerpos (64 vs 64), 256 torretas y ~160 proyectiles en vuelo tras 12 ticks de setup; cada iteración serializa `SaveMvsr` y lo vuelve a cargar. | Regresiones de esquema/serialización, tamaño del save, parseo/carga y conservación del digest (v72 actual). |

## Línea base

- **Commit:** `43fad04` (suite de benchmarks; sobre `d56b524`).
- **Fecha:** 2026-12-30 (UTC).
- **OS:** Linux Mint 22.3 (Zena), kernel `6.8.0-163-generic` x86_64.
- **CPU:** AMD Athlon Silver 3050U with Radeon Graphics, 2 núcleos,
  hasta 2.3 GHz.
- **Toolchain:** `rustc 1.97.1`, `cargo 1.97.1`.
- **Comando exacto:** `cargo run --release --example benchmarks`
  (N=60, warmup=50; el tiempo real de la corrida sin compilación fue
  ~14 s).
- Los digests son estables entre las dos corridas internas de cada
  escenario; el runner no falla por tiempos.

| Escenario | N | ent | proy | ord/tick | avg µs | p50 µs | p95 µs | p99 µs | max µs | digest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `navegacion_anclados` | 60 | 513 | 0 | 0 | 377.6 | 313.4 | 825.4 | 899.6 | 933.9 | `3821441adfbcffbd` |
| `navegacion_anclado_gigante` | 60 | 514 | 0 | 0 | 1282.8 | 801.3 | 2886.7 | 4237.4 | 4749.2 | `bbd19eb375cab464` |
| `pathfinding_plano` | 60 | 97 | 0 | 96 | 443.3 | 437.8 | 828.4 | 860.1 | 877.9 | `07c900f88cd5fbbc` |
| `pathfinding_laberinto` | 60 | 5 | 0 | 4 | 19051.5 | 19967.7 | 22270.6 | 22445.0 | 22554.4 | `d6ef360ad41b39e2` |
| `pathfinding_pocos_obstaculos` | 60 | 17 | 0 | 16 | 2516.0 | 1567.0 | 6556.0 | 6964.1 | 7151.2 | `993b37d43ce96841` |
| `pathfinding_variable` | 60 | 17 | 0 | 16 | 5951.0 | 5766.9 | 9810.0 | 9966.6 | 10000.4 | `b436d4e3738b566b` |
| `combate_masivo` | 60 | 256 | 512 | 0 | 5462.7 | 4992.4 | 8728.0 | 10040.6 | 10692.3 | `6f7631313145e7a7` |
| `proyectiles_masivos` | 60 | 544 | 3097 | 0 | 10949.7 | 10931.6 | 11660.9 | 11753.1 | 11915.1 | `eaaa7c60bbd46e45` |
| `proyectiles_nacimiento` | 60 | 80 | 2224 | 0 | 7763.4 | 9060.6 | 9464.0 | 9507.3 | 9553.4 | `ba0f7abad46b994c` |
| `percepcion_sin_los` | 60 | 256 | 0 | 0 | 234.3 | 232.3 | 300.2 | 309.9 | 325.2 | `fed1a4c8c3745408` |
| `percepcion_sin_los_inactivo` | 60 | 256 | 0 | 0 | 112.7 | 110.1 | 123.9 | 127.3 | 199.2 | `d879cd379aabd58e` |
| `mapa_cache_hits` | 60 | 512 | 0 | 512 | 269.0 | 236.0 | 462.6 | 467.9 | 468.1 | `16636759a21f1a75` |
| `mapa_cache_miss` | 60 | 512 | 0 | 512 | 361.4 | 257.2 | 990.1 | 1086.0 | 1234.9 | `61679ec0630b2ae8` |
| `save_roundtrip` | 60 | 128 | 160 | 0 | 3850.3 | 3777.0 | 4589.2 | 4802.2 | 4816.6 | `e850a6fff7b30333` |

Los números son de una sola máquina; úsalos para comparar antes/después
del mismo entorno, no como umbral absoluto de CI. El peor promedio actual
es `pathfinding_laberinto` (~19.05 ms/tick) con solo 4 rutas completas
recalculadas cada tick en un laberinto de 65×65; el presupuesto de
20 Hz (50 ms/tick) sigue holgado, pero cualquier cambio en A* o en la
caché de bloques debería mirarse ahí primero.
