# MVS-R — Diseño

Motor 2D top-down **realtime-first, determinista y basado en datos**: entidades
en punto fijo sobre una rejilla de terreno, con un vocabulario declarativo de
contenido. El motor no conoce juegos: el contenido declara entidades, ataques,
reglas, ofertas y mapas; el motor los valida y los ejecuta tick a tick.

## Principios

- **Determinismo como activo.** Misma semilla + mismas entradas = mismo mundo,
  bit a bit. Entradas por orden, RNG con presupuesto (la presentación jamás
  consume el RNG del mundo), saves reproducibles y replays por input.
- **Punto fijo, nunca flotantes en el núcleo.** 1024 unidades enteras por
  celda (`i32`): 1024 = 1 celda, 512 = media, las diádicas son exactas. Se ve
  continuo; por debajo es discreto y sin deriva entre plataformas.
- **Rejilla y terreno.** Tiles con flags y dominios de paso/vista, mapas con
  estratos (pilas de celdas), chunks y mapa binario compilado; LOS y percepción acotados
  por el contenido.
- **Vocabulario declarativo y cerrado.** Los tipos que el autor escribe en JSON
  viven en el módulo `vocabulario` de `motor-reloj` (condiciones, acciones,
  definiciones); el faro
  (`motor-reloj/src/faro.rs`) valida duro al cargar: contenido inválido no
  carga. Un campo o typo desconocido en la raíz o en un cuerpo del spawn es
  error duro, no ruido silencioso.
- **Contrato del driver.** `Mundo -> Marco -> driver`: el mundo es puro (sin
  E/S, sin reloj de pared, sin estado de presentación); el driver decide
  cuándo avanzar y cómo pintar. Lo visual (HUD, panel, cámara) vive del otro
  lado de la frontera.
- **Economía de primitivas.** Generalizar el verbo, jamás la ficción; componer
  con el vocabulario existente antes de codear (`docs/DOCTRINA-INFRAESTRUCTURA.md`).

## Diseño del núcleo

- **Movimiento:** vector de velocidad + radio de cuerpo + empuje/colisión +
  steering (acercamiento asintótico a la velocidad deseada con `agilidad`, y
  `fric` para la inercia). Pathfinding A* determinista sobre la rejilla para
  `MoverA`. Nada de paso a celda bloqueada ni de celdas ocupadas.
- **Tiempo:** `tick_hz` por manifiesto (default 20), paso determinista; el
  driver/harness decide cuántos ticks correr. Sin `Idle` que mute o limpie
  estado.
- **Bandas de IA:** dormido / ambiente / activo / crítico, promoción por
  distancia o estímulo, con histéresis; el contenido declara costos/pesos.
- **Percepción, reacciones y ofertas:** el mundo publica un catálogo de
  ofertas discretas por actor (mover, atacar, usar, tomar, depositar, recetas,
  ofertas de celda); un actuador elige con utilidad o políticas del contenido.
  Moverse y apuntar son intenciones continuas; atacar/usar/construir son
  ofertas con revisión.
- **Proyectiles por ejes, no un sistema:** objetivo (fijo o con lock),
  trayectoria (fija o guiada) y colisión (todo / solo objetivo / ninguna) son
  tres ejes ortogonales que el contenido combina; el área al expirar (`al_expirar`)
  y el tiro a punto (`punto_llegada`) son composición de datos.
- **Plano 2D:** movimiento, vista y combate viven en dos dimensiones; los
  estratos del mapa son una pila de celdas (`entrada`), no niveles simultáneos
  ni altura continua.
- **Items y contenedores:** objetos portables con definición validada
  (`items`), bolsas nombradas con filtros y capacidad (`contenedores`,
  `capacidades`), drops por celda, recetas y equipo. Es un dominio acotado del
  vocabulario; se compone con el resto (ofertas, eventos, celdas).
- **Save y replay:** save versionado con el estado crudo (posiciones en
  unidades, tick, RNG y entidades); replay por cinta de entradas y digest.
- **Rendimiento pragmático, no DOD religioso:** partición espacial, bandas,
  estructuras planas y buffers de scratch reutilizados entre ticks; quedan
  algunas asignaciones transitorias acotadas. Sin hilos en la simulación (un
  hilo = orden total).

## Qué no es

- No es un framework de render, red ni UI: eso son drivers/clientes que
  consumen `Marco`/`Vista` y publican sus entradas.
- No es un multijugador ni un netcode: el núcleo es determinista y
  single-world; un cliente multijugador queda fuera de este repo.
- No es un intérprete de scripting: dominios acotados y declarativos, no un
  lenguaje general. Si una necesidad no se compone con el vocabulario, se
  decide si nace una primitiva general (ver la doctrina).

## Corpus

`contenido/labs/` es el corpus interno de pruebas del motor (`docs/CORPUS.md`):
un lab por capacidad o regresión, sin juegos de producto. El contrato de
autoría de contenido y saves está en `docs/FORMATO-DATOS.md`.
