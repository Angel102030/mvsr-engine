# MVS-R — motor realtime 2D determinista

> **Nota de idioma:** el README principal está en inglés; esta es la puerta
> en español. La documentación canónica y los mensajes de error están en
> español por diseño; los identificadores del código y las claves JSON mezclan
> español con nombres heredados en inglés. Los documentos viven en
> [`docs/`](docs/).

MVS-R es un motor 2D top-down **realtime-first, determinista y basado en
datos**, escrito en Rust. Las entidades viven en una rejilla con posiciones en
punto fijo (1024 unidades por celda); el contenido es JSON declarativo
(manifiestos, mapas, condiciones, acciones, ofertas) y el motor lo valida duro
antes de cargarlo. La simulación (`Mundo`) es pura: no hace E/S ni lee el
reloj de pared; un driver decide cuándo avanzar ticks y cómo presentar el mundo
(`Mundo -> Marco -> driver`). Cargar contenido (`faro`) y compilar mapas
(`mapa-mvsr`) son llamadas explícitas fuera del bucle de tick.

Este repositorio contiene **solo el motor**: sin renderer, servidor, red, CLI
de juego ni contenido de juegos. Trae el corpus interno mínimo de pruebas en
`contenido/labs/` y un ejemplo headless.

## Aviso: aquí trabajan agentes

Casi todo este repositorio —código, tests y docs— lo escriben y mantienen
agentes de IA trabajando en paralelo, con una persona marcando el rumbo y
revisando lo que entra. Es joven y avanza rápido: el formato de datos y las
APIs todavía cambian entre commits, así que espera aristas, cambios que rompen
compatibilidad y algún que otro bug. Si te topas con algo roto, abre un issue;
y no construyas encima nada que no puedas migrar.

## Cómo compilar y correr

```bash
cargo build --workspace
cargo test --workspace
cargo run -p motor-reloj --example simular_lab -- lab_dominios_mvsr 20
```

Los tests compilan los mapas de `contenido/labs/**/maps/*.map` a `.map.bin`
(ignorados por git) antes de cargar los mundos.

## Documentación canónica

- [`docs/DISENO.md`](docs/DISENO.md) — qué es el motor y su diseño.
- [`docs/FORMATO-DATOS.md`](docs/FORMATO-DATOS.md) — manifiesto, mapas, tiles,
  reglas, items y save.
- [`docs/DOCTRINA-INFRAESTRUCTURA.md`](docs/DOCTRINA-INFRAESTRUCTURA.md) —
  doctrina de crecimiento: el motor es infraestructura, los juegos son pruebas.
- [`docs/CORPUS.md`](docs/CORPUS.md) — el corpus interno de labs.
- [`docs/schemas/`](docs/schemas/) — schemas JSON de manifiesto y save.

## Licencia

- **Código** (crates de Rust y herramientas): `Apache-2.0 OR MIT` —
  [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE).
- **Contenido y documentación** (`contenido/` y `docs/`): `CC-BY-4.0` —
  [`LICENSE-CC-BY-4.0`](LICENSE-CC-BY-4.0).
