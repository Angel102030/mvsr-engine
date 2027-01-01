# Formato de datos de MVS-R

Contrato de autoría de contenido del motor realtime: manifiesto
`engine: "mvsr"`, mapa binario, tiles/casillas, cron, bandas,
ambiente/feed, items y saves.

---

## El manifiesto

Manifiesto con discriminante. Nada del núcleo es opcional en contenido
MVS-R.

- `engine` — **obligatorio**: `"mvsr"`. Un manifiesto sin `engine` o
  con otro valor es error duro al cargar (es el discriminante).
- `_comentario` — comentario de autoría opcional en la raíz del manifiesto;
  el faro lo retira antes de validar y no es contrato de ejecución.
- `tick_hz` — Hz maestro por juego (default **20**; se mide, no se
  decreta). El motor tickea con esto: el driver o el harnés decide
  cuántos ticks avanzar; el motor jamás lee el reloj de pared.
- `seed` (u64, default 0) — semilla del mundo (RNG determinista del motor, `motor_reloj::rng::Rng`).
- `jugador` (opcional) — **el cuerpo que maneja el humano**: el nombre
  de un spawn de `spawn.entities`. Nombre que no existe = **error duro
  de carga**; clave ausente = el juego no tiene jugador y los drivers no
  mueven a nadie. El estado publica `"jugador": <id>` cuando está
  declarado.
- `spawn` — lista mínima de entidades para el faro:
  `{"spawn": {"entities": [{"id": string, "pos": [x, y], "vel": [vx, vy]}]}}`.
  **Unidades fijas enteras**: 1024 = 1 celda; velocidades en unidades
  fijas por tick. (`lab_wire` es el faro.)
- `mapa` (opcional) — ruta relativa a la carpeta del contenido
  hacia el `.map` ASCII (`### Mapa sólido`). Sin `mapa`, el mundo no
  tiene paredes. `solidos` (opcional, default "#") enumera los
  caracteres bloqueantes; fuera del mapa bloquea; filas con ancho
  desigual = error duro. El chase (`lab_chase`) usa esto. El compilador
  (`mapa-mvsr`) compila ese texto a un artefacto `maps/<nombre>.map.bin`
  (`compilar_directorio`); el `.bin` no se commitea. El runtime lee solo
  el binario y no tiene fallback de texto: si falta, el faro manda
  compilar. El binario guarda IDs `u16`, un plano de flags y RLE por
  chunks; `solidos` se compila como flag, no como `char` vivo.

  **Streaming de chunks (2026-12-25).** El runtime ya no expande el
  mapa a planos densos: `Mapa::desde_binario` valida todos los
  bloques RLE sin materializar celdas (costo O(archivo), no
  O(celdas); de paso junta los IDs presentes) y deja los tiles en
  disco tras una caché acotada de chunks (256 por defecto con
  chunk 32, ~512 KB; la capacidad baja con chunks grandes para
  conservar el presupuesto), con desalojo de reloj (segunda
  oportunidad) y fast-path de solo lectura para hits concurrentes. La caché de sólidos guarda `blocks` por ID (64 KB fijos), no un
  plano por celda, y las
  ediciones runtime son un overlay disperso sobre el chunk.
  La caché nunca cambia resultados, solo memoria y tiempo. Números:
  5000x5000 con 4 estratos pasaba de ~225 MB en RAM (~325 MB con tabla de
  sólidos) a ~1,6 MB (índice ~1 MB + caché + tabla de
  `blocks`). El único costo denso al abrir es el índice de offsets
  (8 bytes por bloque), con presupuesto de 128 MB: 100 000 de lado
  con 4 estratos se rechaza con chunk 32 (~390 MB de índice) y cabe
  con chunk 128 (~24 MB); 1 000 000 de lado sigue fuera de alcance
  incluso con chunk 256 (~610 MB de índice) y pediría un índice
  disperso/perezoso o generación procedural. Las validaciones de
  carga del faro que por semántica ven cada celda recorren por
  chunks (memoria acotada, tiempo O(celdas)). Lo que sí sigue denso
  es navegación: la tabla de paso por dominios (~28 MB a 5000x5000),
  el campo de flujo (4 bytes/celda) y las máscaras
  de disco/burbuja (1 byte/celda); en mapas gigantes esas rutas
  necesitan su propia estructura dispersa.

  **Carga desde memoria (WASM, 2026-12-28).** `Lector::desde_bytes`,
  `Mapa::desde_binario_bytes` y `faro::cargar_desde_memoria(id,
  texto_manifest, mapa_bin)` pasan por la misma validación y caché de
  chunks sin filesystem: el driver embebe el manifiesto y el
  `.map.bin`. La fuente en memoria conserva el artefacto codificado
  entero (la caché acota los chunks decodificados, no es streaming
  total); si el manifiesto declara `mapa`, `mapa_bin` es obligatorio.
  `Manifiesto.dir` queda vacío en esa carga.

  **Estratos.** El `.map` puede apilar estratos separados por una
  línea `---`, de abajo arriba. Todos los estratos deben tener el mismo
  ancho y alto; el flag `SOLIDO` y la física salen de la cima (estrato
  superior). Sin separador el mapa sigue siendo un solo estrato, igual
  que antes. El formato admite hasta 16 estratos; son una pila de celdas
  (el mismo `(x, y)` con distinto tile por entrada), no alturas
  simultáneas.

  **Tiles por juego.** `tiles` es un catálogo
  `{ "<id>": { "blocks" } }`; `blocks` default `false`.
  `tile_ids` es el puente de autoría `{ "<carácter>": "<id>" }`. El
  compilador asigna IDs `u16` por orden lexicográfico del id (empezando
  en 1) y materializa `blocks` como `FLAG_SOLIDO`. No es contrato de
  acciones ni del save. El catálogo se carga
  en `Mundo` como contenido; no viaja en el save. `tiles` y `tile_ids`
  van juntos y no se mezclan con `solidos`. Sin `tiles`, el mapeo global
  de caracteres y `solidos` conserva exactamente el comportamiento anterior.

  **Dominios de paso.** El manifiesto declara el vocabulario una
  vez: `dominios: ["tierra", "agua", "vuelo"]` (registro cerrado, tope
  64, nombres en minúsculas/dígitos/`_`). Un tile puede declarar
  `dominios` en vez de `blocks`: la celda solo pasa a un cuerpo que
  comparte alguno. Un cuerpo declara `dominios` en su spawn; sin el
  campo su máscara es 0 (legacy) y solo pisa celdas sin máscara. El
  loader compila las listas a máscaras `u64` en orden de declaración y
  el runtime nunca compara strings: un nombre no declarado, una lista
  vacía o un tile con `blocks` y `dominios` son error de carga. `blocks`
  queda como fallback de los tiles sin máscara y el `.map.bin` no
  cambia: lleva un solo `FLAG_SOLIDO`, nunca máscaras por dominio. El A*
  de `mover`/`MoverA`, la colisión por ejes y `puede_engendrar` usan el
  mismo predicado del cuerpo (`Mundo::pasa`). La máscara es contenido
  por def: no viaja en el save y se rehidrata al cargar.

  **Vista y LOS.** Un tile puede declarar `vista` (dominios que
  ven a través); ausente, hereda `dominios`, y sin máscara manda `blocks`
  (un sólido legacy no se ve a través). Un cuerpo declara `vista`;
  ausente, hereda `dominios`; con máscara 0 conserva la percepción legacy
  por radio. `Mundo::ve(mascara, x, y)` decide una celda y
  `Mundo::linea_visible` el Bresenham de celdas (el origen no cuenta).
  `Mundo::linea_de_tiro` exige vista y paso físico (nada sólido): la
  oferta `atacar` con `colision:"todo"` la consulta y no promete un tiro
  que el muro corta. La percepción de un cuerpo con máscara filtra
  candidatos y lock por LOS. El FOV que oscurece la pantalla es del
  driver (aparcado fuera de este repo); el save no cambia porque la máscara
  es contenido por def. **Vista atenuada:** un tile puede declarar
  `costo_vista` (entero ≥ 0) y un cuerpo `vista_presupuesto` (entero
  ≥ 0): la línea suma los costes de las celdas cruzadas (excluye el
  origen, incluye el destino) y vale si la suma no pasa el
  presupuesto y ninguna celda bloquea por `ve`. Sin
  `vista_presupuesto` el comportamiento es el
  binario actual bit a bit; el FOV del driver y la línea de tiro
  usan el mismo predicado. `Mundo::linea_vista(vista, desde, hasta,
  presupuesto)` es la consulta pública de solo lectura que devuelve
  `LineaVista { visible, costo, restante }`: recorre exactamente el
  mismo Bresenham y la misma puerta `ve` que `linea_visible_presupuesto`;
  `costo` suma los `costo_vista` de las celdas visibles muestreadas
  (excluye el origen, incluye el destino o la última celda visible antes
  de un bloqueo; la celda que bloquea por `!ve` **no** se cobra, mientras
  que la celda que agota o supera el presupuesto **sí** queda incluida en
  `costo`; el total satura a `i32`), y `restante` es el presupuesto
  restante acotado a `>= 0` (`None` si no se pasó presupuesto; queda en
  `0` cuando el coste agota o supera el saldo). El muestreo entero es el de siempre: `err = |dx| -
  |dy|`; cada paso avanza x si `2*err > -|dy|` y después y si `2*err <
  |dx|` (ambas condiciones pueden darse: paso diagonal). Los empates
  exactos usan comparaciones estrictas: `(0,0) -> (2,1)` muestrea
  `(1,0)`, no `(1,1)`, y una diagonal perfecta muestrea la celda
  diagonal. No sella esquinas: dos sólidos que flanquean una diagonal no
  bloquean si la celda diagonal muestreada pasa `ve`.

  **Casilla con estado.** Un tile puede declarar
  `casilla: { vars: {<var>: {init, min?, max?}}, al_cero?: {var, tile, drops?} }`.
  Las vars son las mismas `VarDef` del motor. La celda virgen se lee con
  su `init` y no ocupa registro; la primera escritura crea una ficha
  sparse. Cuando la var indicada llega a cero, el tile superior cambia a
  `al_cero.tile`, se recalcula `SOLIDO` y se suelta `drops` una sola vez.
  La transición usa la validación de `set_tile`: si el destino bloquea o
  declara dominios de paso y un cuerpo ocupa la celda (los drops del
  mapa no cuentan), o si el destino bloquea la ruta, no hay swap ni
  drops; la var queda en 0 y el estado pendiente viaja en el save v32
  (el campo nació en v28). Un destino no bloqueante sí cae bajo una
  entidad. No se reintenta solo al desocupar ni al cargar:
  un nuevo `set`/`add` que vuelva a dejar la var en cero lo intenta.
  El cambio no reescribe el `.map.bin`: viaja en `save.casillas` (v28; el sobre es v32)
  como `{x, y, entrada?, tile?, vars}`; `entrada` es el índice de estrato
  de la pila y su ausencia significa la cima. La acción general `SetTile {x,y,tile}`
  sustituye también la cima, recalcula `SOLIDO` y reinicia las vars del
  tile destino; rechaza celda fuera de mapa, tile desconocido, bloquear
  la ruta y la ocupación solo si el tile nuevo es bloqueante o declara
  dominios de paso (un tile no bloqueante puede caer bajo una entidad).
  La orden `set_tile <x> <y> <tile-id> [entrada]`
  es su atajo de driver. `entrada` elige la entrada de la pila
  (índice de estrato; ausente = cima); en una entrada inferior no toca
  `SOLIDO` ni espera a que se desocupe la celda, porque no es la cima
  que se pisa. En mapas multi-estrato, `SOLIDO` sigue a la cima: se
  recalcula con el tile que queda visible, no con “cualquier estrato
  sólido”.

  **Acciones de celda desde contenido.** `cron.hacer` y
  `eventos.hacer` aceptan `var_celda` y `set_tile` con el **id
  canónico** del catálogo (no el carácter de `tile_ids`):
  `{"action":"var_celda","x":1,"y":1,"var":"vida","add":-1}` (exactamente
  uno de `set`/`add`), `{"action":"set_tile","x":4,"y":1,"tile":"muro"}`
  y el barrido `{"action":"set_tile","si_tile":"tocon","tile":"arbol"}`.
  Los tres aceptan `entrada` opcional para operar una entrada
  concreta de la pila; ausente = cima, y una entrada fuera de la pila es error
  duro de carga.
  El barrido recorre solo las casillas tocadas, en orden de coordenada,
  y salta celdas con cuerpos cuando el tile destino bloquea o declara
  dominios de paso; los drops del mapa no cuentan como cuerpo. El
  rebrote se compone con ese barrido: no hay campo
  `rebrote`. Las coords deben caer dentro del mapa, la var debe estar
  declarada por alguna casilla y ambos tiles deben existir; el faro lo
  exige al cargar. El cron aplica estas acciones en orden de
  declaración al inicio del tick (el cron ve el terreno
  ya cambiado); los eventos las aplican cuando ocurre el hecho.

  **Efecto de terreno.** Un tile puede declarar
  `efecto: {vel_max?, agilidad?, fric?, vel_max_avanza?, solo_avanza?}`
  con multiplicadores en 1/1024 (1024 = neutro; rango 0..=2048). El
  cuerpo usa `efectivo = base × mult / 1024` mientras su centro ocupa
  la celda al inicio del tick; `agilidad` y `fric` se recortan a
  0..=1024 y la base declarada no se muta (el save la conserva). Sin
  efecto = neutro; un `efecto` todo en 1024 y `efecto: null` son error
  de carga. `vel_max_avanza` sustituye a `vel_max` solo para cuerpos
  `avanza` (ruedas/casco); los que caminan y el coste de A* siguen con
  `vel_max` (no hay coste por paso ni pesos de A* para el resto).
  `solo_avanza: true` hace que solo los cuerpos `avanza` sientan el
  efecto (los que caminan lo ignoran y A* no lo cobra); el faro rechaza
  combinar `solo_avanza` con `vel_max_avanza` (declara el multiplicador
  de ruedas en `vel_max`). `dominios: ["piloto"]` filtra el efecto por
  la máscara de dominios del cuerpo (lista no vacía del registro, sin
  repetidos): solo lo sienten los cuerpos que comparten algún bit; sin
  el campo aplica a todos, como antes, y A* cobra el coste solo a esos
  cuerpos. Solo cuenta la cima de la celda (un tile por
  celda) y cada tipo de cuerpo lee su juego compilado.
  `vars` por tick no entra: queda con trigger de un cliente
  que lo pida (evita un segundo reloj escondido).

  **Ofertas de celda y herramientas.** Un tile puede declarar
  `ofertas: [{ id, label, requiere?, consume?, accion }]`. Se
  publican al apuntar una celda al alcance (la celda del avatar o una
  vecina, Chebyshev ≤ 1); `requiere` es un `Condition`
  (`has_item`/`var`/`all`/`any`/`not`) y `consume` el coste de bolsa
  (`{item: cantidad}`). La acción es `var_celda` (sin `x`/`y`) o
  `set_tile` (sin `x`/`y`) sobre esa celda; una sola acción por oferta
  mantiene el cobro y el efecto atómicos. `entrada` opcional
  elige la entrada destino; ausente = cima. La herramienta es requisito
  y no se consume; los materiales de `consume` sí. El estado publica
  `ofertas celda <x> <y>` y el id ejecutable es
  `celda:<x>:<y>:<oferta>`; el panel muestra la sección de la celda
  cuando el driver pasa el cursor. `validate` cruza ítems, vars, tiles
  y condiciones.

  **Drops por celda.** `mirar celda` publica
  `drops: [{item, count}]`; el catálogo publica
  `tomar:celda:<x>:<y>:<item>` para la celda del actor y sus 8 vecinas.
  El ítem se agrega en el mapa por celda (ordenado por clave); el
  `Tomar`/`TomarCelda` validan la capacidad de `principal` y el stack
  que no cabe queda entero en el suelo. El save v32 guarda solo las
  celdas tocadas y migra las entidades `es_drop` de v28.

  **Respawns.** `respawns: [{id, ticks}]` declara qué defs de `spawn`
  re-engendra un cliente al morir el actor de una sesión con esa def:
  tras `ticks` la entidad renace en su punto de spawn. Es contrato de
  cliente, no del motor: el `Mundo` no conoce respawn y el save no
  guarda nada por esto. El faro exige que cada `id` nombre una def de
  `spawn` y `ticks > 0`.

### Ataques

Cada torreta declara **qué ataca** con `ataque`; el `disparar` viejo murió
y solo los saves v≤23 lo migran al cargar:

```json
"torretas": [
  { "offset": [0, 0], "giro": 1024,
    "ataque": { "id": "puno", "tipo": "instantaneo", "alcance": 1024,
                "cadencia": 20, "danio": 1, "colision": "todo" } },
  { "offset": [0, 0], "giro": 1024,
    "ataque": { "id": "arco", "tipo": "proyectil", "alcance": 8192,
                "cadencia": 10, "proyectil": "flecha" },
    "objetivo": { "cercano": true, "en": ["lobo"] } }
]
```

- `tipo: "instantaneo"` pega en el tick por un rayo/contacto: exige
  `danio` > 0 (o `efectos` para apoyo sin daño) y `colision` (`todo`
  bloquea con muros/cuerpos; `solo_objetivo` es transparente a todo lo
  que no sea la presa). `efectos` aplica efectos directamente al blanco
  del golpe instantáneo, sin necesidad de `area` (cada efecto puede ser
  inmediato o HoT/DoT; ver `efectos` más abajo). `politica_blanco`
  (`hostiles` por defecto · `aliados` para apoyo/reparación · `todos`)
  es la política única de blanco sobre `equipos`; gobierna ataque, área,
  proyectil, selector automático, catálogo `Atacar`, designación y
  utilidad. El dueño/tirador queda inmune aparte. `contacto` no es un
  tipo: es instantáneo con `alcance` de una celda.
- Un ítem equipado en un slot con `emisor` usa su
  `ItemDef.ataque` como torreta: el slot pone los ejes y el ítem el
  ataque. `Equipar` la materializa, `Desequipar` (o sacar el ítem) la
  retira; el estado rumbo/cooldown/lock viaja en el save v32.
- `area` + `centro` añaden un pulso instantáneo en el
  `objetivo` o en el `cuerpo` que golpea. Exige ambos, `radio` positivo
  y al menos un canal: `danio` de cuerpos > 0, `celdas` o `efectos`; solo
  vale en `instantaneo` (el proyectil lleva su área en
  `al_expirar`). El `danio` de contacto puede ser 0 y
  `colision: "ninguna"` deja un pulso sin contacto. Comparte
  `Mundo::aplicar_area` con `al_expirar`: el dueño queda fuera, la
  política sale del ataque/proyectil o del override `area.politica_blanco`,
  y el driver recibe `Effect::Explosion`. Los `efectos` del área se
  aplican a todo cuerpo elegible del radio aunque el daño sea 0 o el
  `falloff` redondee a cero.
- Coste de disparo: `cuesta_var`/`cuesta_cantidad` gasta una var de la
  entidad (maná y similares); `cuesta_item`/`cuesta_item_cantidad` gasta
  unidades de un ítem declarado en `items` presentes en las bolsas del
  tirador (orden determinista de `consumir_en_bolsas`, p. ej. flechas).
  Sin saldo el disparo no sale y la oferta/capacidad queda bloqueada
  (`sin_coste`); al salir se cobran ambos si están declarados. La
  capacidad publica cada costo como entrada `CostoDto` (`var` o `item`).
  Save v63 guarda ambos campos en el ataque por torreta.
- **`engendra` y `sin_los`** (ataque instantáneo): `"engendra": "<def>"`
  hace nacer una copia de esa def de spawn/plantilla junto al tirador al
  ejecutar el ataque con lock/impacto válido (primer centro de celda
  libre en espiral determinista, Chebyshev ≤3, alcanzable por pasos que
  la def puede pisar; sin sitio no nace). El faro exige que la def exista
  y que el ataque sea instantáneo; un ataque con solo `engendra` y
  `danio: 0` es válido aunque use `colision: "ninguna"`. `"sin_los":
  true` solo se admite junto a `engendra` y es una **bandera explícita**
  (no se infiere de `danio: 0` ni de la ausencia de área/efectos): el
  ataque adquiere/retiene su blanco y dispara sin línea de vista en
  ofertas, designación, torreta automática y ejecución manual
  instantánea. `engendra` y `sin_los` viajan en el ataque guardado por
  torreta desde el save v71 y se rehidratan de la def al cargar sobre
  manifiesto.
- `tipo: "proyectil"` exige `proyectil` y hereda de esa plantilla
  `danio`, `radio`, `colision`, `guiado` y `fric`; el `alcance` del
  ataque es el de la oferta/disparo (`engendra`/`sin_los` no valen en
  proyectiles).
- `cadencia` (entero >=1) es el cooldown compartido manual/auto; mientras
  corre, la torreta no publica `Atacar` ni la IA dispara. Contrato de
  cobro y disparo por tipo de ataque:
  - **torreta automática**: la IA cobra `cadencia` al disparar (el
    instantáneo en su fase de torretas; el proyectil al nacer en
    `pendientes`). El cooldown decrece 1 por tick aunque no haya blanco.
  - **instantáneo manual**: la orden `Disparo`/`DisparoDirigido` cobra
    `cadencia` al ejecutar el golpe; la ejecución directa de la oferta
    `Atacar` de agencia (`preparar_ataque`) la cobra en el prepare. Una
    orden en cooldown, sin guarda, sin carga o sin saldo no dispara ni
    cobra.
  - **proyectil manual**: la orden solo encola el nacimiento; el cobro
    ocurre en `pendientes` cuando la bala nace de verdad (ahí se
    revalidan coste, guarda y designación). Si el pendiente no nace, no
    cobra cadencia.
  Con `cadencia: N`, tras un disparo en el tick `t` la torreta queda
  bloqueada `N - 1` ticks y vuelve a disparar en `t + N`; tanto la
  torreta automática como un ataque manual emitido cada tick disparan
  exactamente cada `N` ticks (`N = 1` dispara todos los ticks). Un mismo
  tick solo resuelve un disparo por torreta: dos órdenes manuales
  instantáneas o una orden manual + la torreta automática no duplican el
  golpe; la primera reserva la cadencia y la otra se omite. Mientras
  `cooldown > 0` no hay oferta `Atacar` ni disparo auto/manual, y
  `listo_en` publica el tick de vuelta.
- **`carga`** es la curva opcional del arma:
  `"carga": {"ticks_lleno": 5, "minimo": 512, "danio_max": 5}`. El
  cliente sostiene `Cargar` (orden transitoria, como `Enfocar`): `carga`
  sube 0..=1024 en `ticks_lleno` ticks y soltar la retiene (sin
  decaimiento). `Atacar` y el disparo libre se bloquean con
  `sin_carga` mientras `carga < minimo`; al disparar, `carga` vuelve a
  0 y el daño escala `base + (danio_max - base) * carga / 1024`
  (instantáneo en el golpe, proyectil en la bala al nacer). `auto` no
  la inventa: sin `Cargar`, la torreta no sube carga. `estado.torretas`
  publica `carga`/`cargando`; el cliente pide cargar/soltar (`Cargar`). `cargando` es intención del
  tick y **no viaja en el save**: al cargar, la `carga` se conserva y el
  cliente vuelve a mandar `Cargar` si quiere seguir cargando.
- `cuando` es la guarda de la torreta: un subset de `Condition`
  (`var`/`all`/`any`/`not`/`count`, el mismo que `cron` y `fin`). Si no se cumple, el punto apunta pero no dispara y la agencia
  no publica `Atacar`; la ejecución manual revalida. Ausente = siempre.
  Ejemplo: `"cuando": { "cond": "var", "var": "energia", "gte": 1 }`.
  Con `"scope": "propio"` la `var` se lee de la propia entidad (el
  cuerpo de la torreta o el emisor que la materializa), declarada en
  sus `vars`; el faro lo exige.
- `count` (censo del mundo, mismo subset en cron/fin/torretas):
  `{ "cond": "count", "mob": "...", "bando": "...", "gte": N, "lte": N, "radius": R, "de": {...}, "area": [x,y,w,h], "mas_cerca_de": {...}, "que_de": {...} }`
  cuenta cuerpos vivos que pasan los filtros `mob`/`bando` y caen en
  el modo elegido (uno solo: área, bisectriz o radio). `radius` es
  **euclidiano en unidades de mundo** (1024 por celda). Anclas
  soportadas: `{"mob": "<def>"}` (primera entidad del def) y
  `{"self": true}` (el observador: en guardas de torreta, su dueño);
  sin ancla ni observador el radio no resuelve y la condición da
  falso. `de` sin `radius` y la bisectriz contra sí misma son error
  duro de carga, como el mob/bando inexistente. En el `cuando` de una
  receta de estación el `count` **no** está soportado (se evalúa
  contra las vars de la estación): error duro.
- `auto` es el fuego automático de la torreta; default `true`.
  Apagado no borra `objetivo`/`lock`/`cuando`, solo silencia el auto;
  el `Atacar` manual sigue disponible. El cliente lo alterna (por
  ejemplo con la orden `auto [<torreta>] [on|off]`); viaja en save v27.
- `predecir` (opcional, default `false`): apuntado predictivo exacto
  para ataques de proyectil. Con `true`, la torreta usa la función
  pública `predecir_impacto(origen, vel_proyectil, blanco_pos,
  blanco_vel) -> Option<Pos>` (reexportada por `motor_reloj`; cuadrática
  entera de intercepto, sin flotantes) desde la boca del cañón
  (descontando `canon` del recorrido) y cae a la posición actual del
  blanco si no hay solución; con `false` conserva la predicción lineal
  histórica (misma fórmula que antes, sin cambio de digest). El faro
  rechaza `predecir: true` si falta el ataque o si no es de tipo
  `proyectil`. La predicción asume velocidad constante del blanco y del
  proyectil: no modela `acel`, `fric` ni `hereda_velocidad`; las
  torretas emitidas desde ítems equipados usan `predecir: false` por
  ahora. En proyectiles con `punto_llegada`, `predecir: true` fija
  `destino` al punto devuelto por `predecir_impacto` (si devuelve
  `None`, a la posición actual del blanco). Viaja en save v76
  (`TorretaGuardada.predecir`) y se rehidrata de la def fresca al
  cargar sobre manifiesto.
- `retorno` (opcional, apagado por defecto): `{ "tras_ticks": N }` en
  la torreta — al superar N ticks seguidos sin lock válido (solo
  torretas con `objetivo` y auto; `N=0` retorna en el primer tick sin
  lock) el cañón vuelve al frente relativo al casco (clamp al arco) o
  entra a `descanso` si lo declara. Sin `retorno`, una torreta auto sin
  lock conserva su ángulo relativo al casco (gira con él).
  La orden `GirarTorreta { torreta, angulo, vigencia }` apunta a mano un
  punto: mientras dura la vigencia manda sobre lock, retorno y descanso,
  no autoadquiere ni dispara sola (el disparo es `Disparo`); `vigencia`
  0 = solo este tick. Manual y contador viajan en el save.
- `descanso` (opcional, apagado por defecto): `{ "velocidad": V }`,
  `{ "velocidad": V, "pausa_ticks": N }` o con `"apertura": A`
  (2..=1024; también en `emisor` de ítems con el mismo eje). `V` va en
  -1024..=1024, distinta de 0 y con signo = sentido (1/1024 de vuelta
  por tick). Sin blanco (sin lock, designación ni manual y con `auto`),
  la apertura efectiva del descanso es `apertura` si se declara, o la
  del `arco` de fuego si falta; sin `arco` es 1024. Nunca excede el arco
  de fuego: declarar `apertura` mayor que la del arco (o fuera de
  2..=1024) es error duro, y el barrido se centra en el `centro` del
  arco de fuego (en 0 si no hay `arco`). Con apertura completa (1024)
  gira 360° continuo a `V`; con apertura parcial (2..1023) barre de ida
  y vuelta entre los dos bordes `centro ± apertura/2` a `|V|`, con
  `pausa_ticks` ticks quieto en cada extremo (default 0). `pausa_ticks
  > 0` con apertura efectiva completa es error duro. `retorno.tras_ticks`
  retrasa la entrada a descanso; sin `retorno` entra en el primer tick
  sin blanco. Con `descanso`, el descanso sustituye al retorno al frente
  (empieza desde el ángulo actual, acotado al barrido si quedó fuera);
  sin `descanso`, `retorno` vuelve al frente como antes. En la entrada
  no se arrastra el Δ del casco del tick (el ángulo previo puede venir
  en marco absoluto); ya dentro del descanso, el barrido/giro sigue al
  casco. El descanso guarda estado activo y pausa restante
  (`descanso_dir`/`descanso_pausa` en save v60; en giro 360
  `descanso_dir` lleva el signo de `velocidad` como marca de activo;
  `apertura` viaja en save v61; `descanso` viaja para replay/standalone
  y al cargar sobre manifiesto manda la def). No es solo estético: el
  ángulo de descanso es el punto desde el que la torreta adquiere/alinea
  el siguiente blanco.
- Transporte: `Embarcar { vehiculo, vigencia }` persigue al vehículo
  hasta su radio y suspende a la unidad adentro (sin IA, movimiento,
  torretas, visión ni daño; conserva identidad/HP/vars) si cabe por
  volumen y mismo equipo; `Desembarcar { vehiculo, pasajero? }` baja a uno o
  a todos en espiral determinista junto al casco, sin importar la
  velocidad. Al morir el vehículo manda `transporte_al_morir`; sin
  sitio de desembarque, el pasajero muere. Anidado prohibido en v1.
  Con `exposicion_pasajeros: N` (0..=100, default 0), **todo daño
  entrante al vehículo** —proyectil, instantáneo, área, efectos/DoT,
  cron `Dano` y `Mundo::daniar`— replica a cada pasajero
  `floor(daño_entrante * N / 100)` usando el daño entrante antes del
  blindaje direccional/resistencias/capas del vehículo; cada pasajero aplica después sus
  propias resistencias/capas con el mismo agresor y canal. La única
  excepción es `Orden::Danar`, que no replica exposición; el cron
  directo sobre el pasajero tampoco usa esta vía. Un vehículo con
  `hp: None` (inmortal) no pierde HP pero **sí** replica exposición a
  sus pasajeros. `0` conserva la protección total de hoy. Es contenido
  por def: no viaja en el save, el morph en sitio la adopta de la def
  destino y se rehidrata al cargar sobre manifiesto.
- La oferta se llama `atacar:<ataque>:<torreta>:cuerpo:<id>` y lleva el
  ataque; el driver clic/F la ejecuta, no inventa un `Disparo`. El
  `Atacar` manual fija el `lock` de la presa y comparte el `cooldown`.
- El save v25 guarda `ataque` por torreta y el `al_expirar` de las
  plantillas; v24 migra el `disparar` de v≤23 al cargar; el contenido ya
  no lo acepta (`validate` lo marca).
- El `solo_objetivo` del proyectil ya es transparente a muros/cuerpos
  (visión); `ninguna` es portador/fantasma; con `al_expirar` daña en
  área al TTL con filtro de dueño/equipo.
- **Daño tipado (contra cuerpos):** un ataque o plantilla puede
  declarar `canal: "<tipo>"` (nombre libre; ausente = neutro) y un
  spawn declara `resistencias: {"<tipo>": pct}` en porcentaje entero
  (100 = neutro, 0 = inmune, >100 = débil; tipo no declarado o
  ausente cae a la llave `default` si existe, y si no, a neutro). El porcentaje se
  aplica una sola vez al montar el golpe,
  para instantáneo, proyectil y área; el hecho `Dano` lleva el canal
  ya resuelto. El save v34 guarda el `canal` del proyectil en vuelo.
  El mismo `canal` existe en el daño a celdas (`area.celdas`,
  `al_expirar.celdas`, `al_impactar`): un tile declara
  `resistencias: {"hacha": 100, "default": 0}` y solo el hacha lo
  talla; un canal no declarado —o ausente— cae a `default` si existe
  (el default legado de tala) y si no, a neutro. El
  `damage` directo de cron/eventos y el `damage` de `affect_area`
  aceptan el mismo `canal` opcional contra cuerpos. En un ataque
  `proyectil` manda el `canal` de la plantilla, no el del ataque
  (paralelo a `danio`). El utility puntúa el daño crudo
  (`danio_potencial`) sin resistencias, normalizado contra el `vida_max`
  del blanco: es el potencial del arma, no el daño contra una víctima
  concreta.

- **Capas de absorción (`capas`, reemplaza `absorcion_var`):** un spawn
  (o un ítem equipado) declara una lista ordenada de
  `{ "var": "<var>", "canales"?: { "<canal>": [drena, pasa] } }`. El
  saldo vive en la var de la entidad (debe declararla el spawn para las
  capas de cuerpo; una var ausente en la víctima = capa vacía). Se
  evalúan en orden y las resistencias se aplican una sola vez **antes**
  de la vida (`hp`), que queda siempre al final. Regla por canal: canal
  exacto, luego `"default"`, luego `[100, 0]` (escudo normal 1:1).
  `drena` y `pasa` son enteros >= 0. Con daño tipado `D`: si
  `drena == 0`, mientras haya saldo pasa `D*pasa/100` (y `D` si está
  vacía) sin consumir; si `drena > 0`, `pide = D*drena/100` y
  `gasta = min(saldo, pide)` (si `pide == 0`, no absorbe), y
  `sale = D*(pasa*gasta + 100*(pide-gasta)) / (100*pide)` truncado y
  saturado a i32. Un cuerpo sin `hp` no recibe daño ni drena capas; el
  único resolver es `Mundo::resolver_golpe` para instantáneo, área,
  efectos, cron y proyectiles. `pasa > 100` es una amplificación
  condicional de la capa mientras tenga saldo (p. ej. `[100, 130]`);
  las resistencias siguen siendo el multiplicador global por canal. Las
  capas efectivas son las de la def del cuerpo y luego las de los ítems
  en contenedores de equipo (orden determinista: contenedores
  ordenados, ítems ordenados; una vez por tipo presente). La forma
  vieja `absorcion_var: "<var>"` se migra a `capas: [{ "var": "<var>" }]`.

- **Blindaje direccional (`blindaje_direccional`):** un spawn o
  plantilla puede declarar `{"frente": N, "costado": N, "espalda": N}`
  con porcentajes enteros `0..=500` (default `100` en las tres caras; las
  caras omitidas usan `100` y el faro rechaza `> 500`). Solo aplica a
  cuerpos con rumbo (`giro`); sin `giro`, el golpe conserva `100%` y la
  cara es `None`. La cara se clasifica con producto punto entero (cero
  floats) contra el `rumbo` del defensor en tres zonas fijas de 120°:
  `Frente` si la procedencia cae a ±60° del rumbo, `Espalda` a ±60° de
  la popa, `Costado` el resto. La procedencia es la dirección contraria
  a la velocidad del proyectil en el momento del impacto (`-vel`,
  efectiva también tras rebotes), el vector del **blanco hacia el
  origen** en instantáneos (`desde_pos - hasta`) y el vector del
  **blanco hacia el centro del área** en áreas (`centro - pos_victima`).
  Un golpe sin dirección —`Orden::Danar`, cron `Dano`, `Mundo::daniar`,
  efectos/DoT, cuerpo sin `giro` o área centrada exactamente en el
  blanco— no aplica modificador (`100%`) y reporta cara `None`. El
  multiplicador se aplica una sola vez al daño entrante antes de
  resistencias y capas; `exposicion_pasajeros` sigue calculándose sobre
  el daño entrante crudo, antes del blindaje direccional, resistencias y
  capas. El hecho interno `Hecho::Dano` incluye `cara:
  Option<CaraImpacto>` (`Frente | Costado | Espalda`), y su proyección
  pública para los drivers es `Effect::Dano { victima, agresor,
  cantidad, canal, cara }`, que se drena con `Mundo::drenar_efectos()`;
  la cola de efectos está acotada a `EFECTOS_TOPE` (1024) y, si un driver
  no la drena, descarta los más viejos en vez de crecer sin límite.
  Es contenido por def: no viaja en el save, se rehidrata al cargar sobre
  manifiesto y el morph en sitio copia `blindaje_direccional` de la def
  destino.

**`empuje_blanco` del ataque instantáneo**: `ataque.empuje_blanco`
(unidades 1024, ±8192, default 0) aplica el impulso físico del golpe
directo al blanco (positivo aleja del tirador, negativo atrae sin
rebasarlo). No-op en `anclado`, origen coincidente o blanco muerto;
respeta muros y bordes. Es independiente de `danio`/`area`: un ataque
instantáneo solo-empuje es válido. En ataques de proyectil el campo se
rechaza en el ataque (va en la plantilla del proyectil) y las áreas
tienen el suyo en `area.empuje_blanco`; viaja en el save v74.

### Targeting/lock

Steering y puntos de disparo comparten **un solo selector**:
`"<nombre>"` (fijo por spawn, el de siempre) o
`{ "cercano": true, "en": ["<nombre>", ...], "radio"?: N,
"memoria"?: T, "radio_sin_los"?: [{"radio": R, "cuando"?: Cond}] }`
(dinámico: el más cercano de los elegibles; la whitelist `en` es
**obligatoria** — `cercano` sin `en` o con `en` vacío es error duro del
cargador, y todo nombre de whitelist que no sea spawn/plantilla del
manifiesto ni `bando:<nombre>` también). Una entrada `bando:<nombre>`
de `en` hace elegible a cualquier cuerpo de ese bando (el bando debe
existir en `stocks`; el faro lo valida) sin enumerar sus defs; comparte
la whitelist con los nombres de spawn. La whitelist es un todo: lo de
afuera es intocable (el cristal y el jugador nacen seguros). No hay
negrolist. **`radio`** (unidades 1024) es el alcance de percepción: el
candidato debe estar dentro; si se omite, no hay límite (comportamiento
previo).

**`radio_sin_los`** (detección sin línea de vista) es una lista de
entradas `{ "radio": R, "cuando"?: Cond }`, con `cuando` opcional sobre
vars globales (misma condición declarativa del vocabulario; sin `count`
—el faro lo rechaza—; ausente = siempre activa). En cada tick manda el
mayor `radio` de las entradas cuyo `cuando` se cumple: dentro de ese
radio el candidato es percibido/elegible aunque un muro corte la LOS, y
el radio activo también extiende el radio normal del selector si es
mayor. Sin ninguna entrada activa se conserva la regla histórica de LOS.
Vale igual para `perseguir`, `percibe`, torretas y emisores; los
selectores guardados viajan con `radio_sin_los` en el save v71.

**Lock** (estado del punto o del cuerpo, viaja en el save):
- El **punto** retiene a su presa mientras: la víctima **existe** y
  está **dentro del `ataque.alcance`** (medido desde el nacimiento
  del cañón). Mató o se marchó = mismo `else`; la torreta no sabe
  distinguir — suelta y re-evalúa.
- El **steering** retiene su lock mientras la presa exista; con
  `radio` declarado, además la suelta al salir del alcance y re-elige
  (la casa queda en `memoria.casa`). Sin `radio`, solo la
  muerte lo suelta (comportamiento previo).
- Dos torretas `cercano` del **mismo cuerpo** reparten fuego
  (la adquisición excluye candidatos en lock por puntos hermanos);
  entre cuerpos distintos hay pile-on. Desempate por índice de
  entidad. Un cuerpo puede declarar `concentrar_fuego: true` para
  desactivar esa exclusión y que todas sus torretas en arco fijen el
  mismo blanco; ausente/false conserva el reparto histórico.
- El proyectil mantiene el lock del punto que lo disparó
  (`target: u32?` en el save; `None` = disparo por orden) — la
  puerta del perseguidor de 6b; la trayectoria no lo usa hoy.

`perseguir` acepta las dos formas — `"ogro"` o `{"cercano":true,
"en":[...]}`; saves v5 la leen bit-idéntica con `Goal::Fijo` (untagged).

### Percepción, reacciones y utility

`percibe: { "en": ["<spawn>" | "bando:<nombre>", ...], "radio"?: N,
"memoria"?: T, "radio_sin_los"?: [{"radio": R, "cuando"?: Cond}] }` llena
`memoria.objetivo` con el más cercano de la whitelist dentro del radio
(unidades 1024; sin radio = sin límite). `en` acepta nombres de
spawn/plantilla y entradas `bando:<nombre>` (el bando debe existir en
`stocks`). Requiere `reacciones`; el lock se retiene mientras el blanco
siga dentro. `memoria` = ticks seguidos sin línea de vista (pero dentro
del radio) que el agente lo recuerda antes de soltarlo; default del
motor = 20 (~1 s a 20 Hz). `radio_sin_los` aplica la misma detección
sin LOS descrita en Targeting/lock (radio activo por condición global,
extiende el radio y salta la LOS dentro de él). Una especie con
`memoria` larga insiste más tras perder la vista; la memoria no
sustituye la navegación (abajo), pero decide cuánto insiste.

`reacciones: [{ "cuando": {...}, "hacer": {...} }]` es la política del
agente: se evalúa en el tick de think y **la primera que coincide gana**.
Condiciones: `{"cond":"amenaza"}` (hay un agresor vivo en memoria),
`{"cond":"objetivo"}`, `{"cond":"lejos","radio":N}` (distancia a la
casa), `{"cond":"hp_bajo","lte":N}` y `{"cond":"siempre"}`. Intenciones:
`{"intencion":"quieto"}`, `{"intencion":"perseguir","de":"objetivo" |
"amenaza"}`, `{"intencion":"huir","de":...}`, `{"intencion":"volver"}`
(a la casa) y
`{"intencion":"mantener","de":"objetivo"|"amenaza","min":M,"max":X,"retrocede"?:true|false}`
(`de` ausente = `objetivo`; `retrocede` ausente = `false`). `Dano` es
un **hecho** que escribe `memoria.amenaza`; la reacción lee la memoria
(`amenaza`), así la intención persiste. `Huir` es el signo del
steering, no un `withdraw`. Si la recta al destino de
`perseguir`/`volver` está cerrada para los dominios del cuerpo, el
steering sigue el primer paso del A* interno del motor (navegación sin
campo nuevo; los cuerpos `anclado` con radio > 0 bloquean su celda y
su burbuja inflada igual que en `camino_hacia`; `huir` no navega).

`mantener` impone una banda entera de distancia al blanco de la ranura
(unidades 1024, sin flotantes ni histéresis de estado oculta):

- `dist > max`: se acerca al blanco con la navegación y el steering
  existentes (misma ruta/A* que `perseguir`).
- `min <= dist <= max`: se planta y frena; no oscila entre acercarse y
  alejarse.
- `dist < min` con `retrocede: true`: retrocede en dirección opuesta al
  blanco con steering directo (sin campo A*), respetando la colisión
  del mapa: no atraviesa sólidos.
- `dist < min` con `retrocede: false` (default): también se planta.

El cargador exige `min >= 0` y `min <= max` (ambos enteros). Si el
blanco de `mantener` muere, se despawna o queda dentro de un transporte
(`DentroDe`, fuera del snapshot visible `pos_de`), la intención se
limpia a `quieto` sin referencias colgadas; la banda y el retroceso
viajan en el save v77 junto a `memoria.intencion`. Una
def con `reacciones` no
declara `perseguir` (el loader lo rechaza); sin reacciones, el
`perseguir` estático sigue igual.

`utilidad: { "pesos": {"dano": N, "cercania": N, "vida": N, "urgencia": N}, "verbo"?: "atacar" | "usar" }`
activa el utility: `agencia::mejor_oferta` puntúa el catálogo real y el
consumidor ejecuta la mejor por `ejecutar_oferta` (el mismo camino del
humano). Todos los pesos son enteros en `-100..=100` y todos los rasgos
se normalizan a una **escala fija entera `0..=1024`** (`1024 = 1.0`,
cero flotantes):

- `dano` (`Atacar`): `min(danio_potencial, vida_max_blanco) /
  vida_max_blanco`; satura en 1 y vale 0 si el blanco no declara
  `vida_max` positivo. Es daño potencial sin resistencias.
- `cercania` (`Atacar`): `1 - distancia / alcance`, acotado a `0..=1`;
  un `alcance <= 0` (p. ej. rango 0) vale 0.
- `vida`: curación efectiva limitada a la vida faltante del receptor,
  dividida por su `vida_max`: en `Usar` es `min(heal, faltante_actor) /
  vida_max_actor`; en un `Atacar` de apoyo al mismo equipo es
  `min(curación_potencial, faltante_aliado) / vida_max_aliado`. Un
  receptor sano o con `vida_max <= 0` suma 0.
- `urgencia`: vida faltante del actor `1 - hp / hp_max` normalizada
  (`0..=1`) en ofertas `Usar` de ítems con `heal > 0`; vale 0 en el
  resto y con `vida_max <= 0`. Permite que "comer/curarse solo si estoy
  herido" viva en los pesos/datos: sano el rasgo es 0, herido crece.

El score es la suma de `peso × rasgo` (enteros); una oferta sin rasgo
puntúa 0 y no se elige. `verbo` filtra de verdad: si está, solo se
puntúan ofertas de ese verbo; ausente = todas las discretas. Score ≤ 0
= no-op. **No corre dentro de `paso`**: lo llama el cliente/IA; los
labs son la prueba del consumidor. `utilidad` es contenido y se
rehidrata de la def del manifiesto: no cambia el save. **Migración:** la
escala de `utilidad.pesos` cambió de unidades crudas a la escala fija
`0..=1024` (`1024 = 1.0`); cualquier manifiesto existente con `utilidad`
debe recalibrar sus pesos.

`drops: [{ "item": "...", "chance"?: 0..100, "count"?: N }]`
suelta, al morir el cuerpo, un cuerpo-contenedor `anclado` por ítem
sorteado (bolsa `principal`, radio 120). El jugador lo toma con `Tomar`;
no hay recogida automática. El `melee` no es un verbo: es un ataque `instantaneo` con
`alcance` de una celda; el proyectil corto era el atajo del port. El arma automática de un agente con `reacciones` solo dispara
cuando su intención es `Perseguir`; una presa que huye o un cuerpo que
vuelve a casa no dispara.

`recetas: [{ "id": "...", "consume": {"item": N},
"produce": {"item": N}, "vars": [{"var": "...", "op": "set" | "add",
"value": N}] }]` convierte un cuerpo en estación de
elaboración. El catálogo publica `elaborar:cuerpo:<id>:<receta>` solo
si el actor está a 3 celdas y su bolsa `principal` puede pagar el
`consume`; el ejecutor re-valida, cobra, produce en la misma bolsa y
aplica las `vars` globales, todo atómico. Los ítems y vars deben estar
declarados; `consume`/`produce` con cantidad 0 o receta sin ninguno de
los dos son error duro. No hay cola/`ticks`: la elaboración es
instantánea; el build por tiles y el equipo quedan fuera del plan.

### Vars

La pizarra viva del mundo y de las entidades. **No decide, no
dispara, no reacciona**: el motor sólo guarda y opera sobre variables
planas con tope y operadores.

- **Globales en el manifiesto**:
  `"vars": { "creditos": { "init": 20, "min": 0, "max": 9999 } }` —
  `init` default 0; `min`/`max` tope opcional. **Escritura por orden**:
  al aplicar la orden se recorta a `[min, max]` declarado
  (`max` es tope, jamás anillo; `Add` satura). Var no declarada =
  orden ignorada; var declarada con `init` fuera de `min`/`max` =
  **error duro de carga**.
- **Por entidad en el spawn**:
  `"vars": { "muni": { "init": 12, "min": 0, "max": 12 } }` — estado de
  esa instancia; persiste en el save.
- **Cruza del mínimo de entidad**: `al_cero_entidad` declara qué
  pasa cuando una var de entidad cruza su `min` de arriba a abajo —
  `{"tipo":"desaparecer"}`, `{"tipo":"tile","tile":"ceniza"}` o
  `{"tipo":"convertir","def":"<def>"}` (el convertido nace en la misma
  posición **heredando el bando** del original; el resto de su estado
  es el de su def). Exige `min` y solo aplica a vars de entidad (en
  globales es error duro); los destinos deben existir (tile/def
  conocidos). Dispara por **cualquier mutación** que cruce el piso:
  cuenta regresiva automática (`cuenta_regresiva: true`, baja 1 por
  tick hasta `min`), efecto `add_var`, orden `Var`, `AddVarActor` de
  evento o `fijar_var_entidad` (con overshoot incluido: se evalúa antes
  del recorte). `al_cero_entidad` sin `cuenta_regresiva` es válido: la
  var solo cambia por efectos/órdenes/eventos — es el patrón de **obra
  activa** (un Constructor baja `obra` con `add_var` hasta 0 y
  convierte) y el de la fogata que se apaga y deja ceniza.
- **Operadores**: `set_var` (set) y `add_var` (delta negativo permitido),
  En la orden:
  `Orden::Var { destino: Global | Entidad(Id) | Bando(String), nombre, op: Set | Add, valor: i64 }`.
  Un único lugar recorta (`fijar_var`).
- **Feed del contenido**: la acción de cron `noticia`
  (`{"action": "noticia", "tipo": "clima", "valor": 1}`; `valor`
  default 0) encola una noticia del anillo del mundo (lo que
  publica `log`) con el tipo declarado por el juego. Los tipos del
  motor (`muerte`/`aparicion`/`fin_ruta`) conviven con los del
  contenido; sin acción declarada no hay noticia: el motor no
  inventa mensajes para el feed.
- **Ambiente global**: `modificadores_globales` en la raíz declara
  hasta 64 reglas `{cuando, aplica?, bandos?, modificadores}`. Si
  `cuando` (condición de vars globales, sin `count`) se cumple, los
  `modificadores` (`{stat, op, valor}`) se aplican a las stats
  efectivas de los cuerpos admitidos por `aplica` (`todos` default,
  `avanza` = ruedas/casco, `pies` = los que caminan) y la whitelist
  `bandos` (bandos de `stocks`; ausente = todos, si se declara no puede
  estar vacía), tras el efecto de tile y antes de los efectos vivos:
  `add` suma y `mult` escala en 1024 (1024 = neutro). Cada regla exige
  al menos un modificador y cada bando debe existir en `stocks`; la
  lista de reglas no puede estar vacía. `aplica` es una categoría
  cerrada de locomoción, separada a propósito de `dominios`
  (colisión/vista) y `tags` (contenedores): el clima no debe depender
  de la máscara de paso ni de etiquetas de inventario; si hiciera falta
  filtrar por dominio o tag, se añade un contrato explícito. Es
  contenido: se rehidrata del manifiesto y no viaja en el save.
- **Save (v7)**: vars globales viajan en el sobre (`vars` +
  `vars_globales_def`); vars de entidad viajan con cada
  entidad (`vars` + `vars_def`). Un save viejo (v6) las omite →
  estado vacío e `init`.

### FSM acotada por def (FSM v1)

Una plantilla puede declarar `"fsm": {"transiciones": [...]}`: lista
cerrada de aristas entre defs del mismo manifiesto. El estado del
cuerpo **es** su def vigente — al transicionar, el cuerpo se
transforma en el sitio a la def `a` (recopia física/torretas/dominios
de esa def; conserva identidad, posición, velocidad, bando, vars,
contenedores y camino; HP clampeado al nuevo tope, salvo que la def
destino declare `hp_al_transformar: lleno`, que restaura 100 % del
`hp_max` destino — las mejoras de edificio lo usan; las formas conservan
el daño por defecto). Sin lenguaje de
condiciones: triggers cerrados y exactos —

- `{"evento": true}`: la manda el cliente con la orden del motor
  `Transicion { id, a }`, que nombra el destino explícito; solo
  aplica si la def vigente declara una arista de evento hacia `a`.
  Sin esa arista, la orden no hace nada. Emisores: el cliente (botón o
  atajo que manda `Transicion { id, a }` por cada destino declarado).
  Las aristas se declaran solo con `cuando` y `a`: el origen es la def
  que declara la lista.
- `{"timer": N}`: N > 0, ticks desde la entrada al estado (el
  contador viaja en el save como `fsm_ticks`, v40).
- `{"dominio": "<nombre>"}`: la celda cima intersecta ese dominio
  del catálogo del manifiesto.

`a` debe ser spawn/plantilla del manifiesto (error duro si no);
el origen es la def que declara la lista, sin campo `desde`. Una transición por cuerpo por tick, en orden declarado; las
automáticas (timer/dominio) se evalúan al inicio del paso. Cliente
natural: unidades con formas: un avión que alterna vuelo ↔ submarino, aquí
dos defs con aristas de evento.

### Generación pasiva por cuerpo

Una plantilla puede declarar `"genera": {"stock": "creditos",
"cantidad": 8, "cada": 13}`: cada `cada` ticks el cuerpo abona
`cantidad` al stock `stock` de **su bando** (con el clip `min`/`max`
de ese stock), sin orden de cliente. `stock` no vacío, `cantidad`
y `cada` > 0 (error duro de carga si no). Un cuerpo sin bando —o
cuyo bando no declara ese stock— acumula los ticks pero no abona
a nadie. El acumulador viaja en el save como `gen_acum` (v41); al
transicionar por FSM se reinicia. Es un solo stock por def a
propósito: la cosecha activa (ir, cargar, entregar) sigue siendo
composición de cliente; esto cubre lo que ingresa solo (generación
pasiva por tick).

Opcional: `"sobre_tile": "<id de tile>"` — resolución blanda estilo
poza: el cuerpo solo acumula/abona parado sobre ese tile; fuera de
él produce cero (se puede construir en cualquier parte, simplemente
no rinde). Un tile inexistente es error duro de carga.

### Bandos y stocks por bando

Un manifiesto puede declarar stocks por bando y asignar `bando` a sus
entidades. No es una segunda pizarra: es la misma idea de `vars` con
ámbito de equipo.

```json
"stocks": {
  "azul": { "chatarra": { "init": 10, "min": 0, "max": 100 } },
  "rojo": { "chatarra": { "init": 5,  "min": 0, "max": 100 } }
},
"spawn": { "entities": [
  { "id": "jugador", "bando": "azul", "pos": [1024, 1024] }
] }
```

- `bando` es un string no vacío; sin él la entidad no pertenece a ningún
  bando ni equipo.
- `stocks` declara los bandos; un `bando` de spawn que no exista ahí es
  error duro de carga. Un bando con `{}` es válido (sin recursos). Las
  whitelists `en` de selectores/percepción pueden nombrar un bando con
  `bando:<nombre>` (debe existir en `stocks`); el cuerpo de ese bando es
  elegible sin enumerar sus defs.
- `init`/`min`/`max` siguen la regla de `vars`; el motor recorta al
  escribir con `VarDestino::Bando(String)`.
- El catálogo no ofrece `atacar` contra un aliado del mismo equipo; sin
  bando no hay filtro. El steering `Cercano` aplica la misma regla. Si el
  manifiesto declara `equipos`, "mismo bando" significa "mismo equipo"
  (ver abajo).
- La orden `var` sigue siendo global/entidad; los
  stocks se leen en `estado` y su escritura por comando entra con el
  RTS.
- Save v13: `stocks_def`/`stocks` viajan en el sobre y `bando` viaja
  con cada entidad. Un save v12 carga con defaults (sin equipos).

### Equipos explícitos (alianzas)

Por defecto cada bando de `stocks` es su propio equipo. El manifiesto puede
declarar `equipos` como mapa `equipo -> [bandos]` para agrupar bandos aliados
sin depender de sufijos del nombre:

```json
"stocks": { "azul": {}, "azul-2": {}, "rojo": {} },
"equipos": { "alianza-azul": ["azul", "azul-2"], "rojo": ["rojo"] }
```

- Cada bando listado debe existir en `stocks` y no puede aparecer en dos
  equipos; un equipo o su lista no pueden estar vacíos. Un bando no listado
  es su propio equipo. El nombre de un equipo no puede coincidir con un bando
  de `stocks` salvo que ese bando figure en su propia lista (si no, quedaría
  aliado en silencio); el faro lo rechaza.
- `Mundo::mismo_equipo` gobierna la política única `politica_blanco`
  (`hostiles`/`aliados`/`todos`) de ataque, área, proyectil, selector
  automático, catálogo `Atacar`, designación y utilidad: dos bandos del
  mismo equipo son aliados; sin `equipos`, el comportamiento es idéntico al
  histórico (mismo bando = mismo nombre). El transporte usa
  `Mundo::mismo_equipo_transporte`, que además conserva el caso histórico de
  dos cuerpos sin bando (`None == None` puede abordar).
- `Condition::Count` con filtro `bando` cuenta solo los cuerpos de ese bando
  exacto, no todo su equipo: los equipos agrupan hostilidad, percepción y
  transporte, pero `Count` conserva la identidad del bando para poder detectar
  que un jugador concreto quedó eliminado.
- El servidor publica `equipos_por_bando()` (mapa `bando -> equipo`, con todos
  los bandos de `stocks`, ordenado) en la bienvenida para que los clientes no
  adivinen aliados por el nombre.
- `equipos` es contenido estático: no viaja en el save; se rehidrata del
  manifiesto y el `manifiesto_hash` detecta cambios.

### Pathfinding y mover-a-punto

- `Orden::MoverA { id, destino }` resuelve A* 4-vecinos sobre el mapa
  (coste 1, desempate por `(f, índice)`) y sigue el camino con el
  steering normal. Sin mapa, va en línea recta.
- `camino`/`camino_indice` por entidad viajan en save v14; vacío = sin
  orden. La orden manda sobre `perseguir`/`seguir_ruta` y sobre la
  reacción `quieto` (que solo suprime el destino autónomo de la IA, no
  un camino explícito) mientras está activa; al llegar, frena y suelta
  el camino.
- Destino sólido/fuera del mapa o sin paso = orden ignorada; el mapa es
  estático, el recálculo por atasco queda como reserva.

### Producción

Un def productor declara sus recetas:

```json
"produce": [
  { "def": "soldado", "costo": { "chatarra": 10 }, "ticks": 5, "reunion": [1024, 0] }
]
```

- El motor **no** tiene orden de producción ni cola por entidad (la
  limpieza los retiró): cada cliente
  compone el patrón —cobra el coste del **stock del bando** con
  `Orden::Var` destino bando, espera sus `ticks` y engendra con
  `Orden::Engendrar` declarando el bando en el punto `reunion`
  (offset desde el productor). `produce:` queda como dato validado
  (`RecetaProduccion` en el faro), no como macro del motor.
- `ticks >= 1`; def producida conocida; coste en un stock declarado;
  violación = error duro de carga.
- La cola y el conteo viven en el cliente y **no** viajan en save:
  un save no restaura producción en curso del cliente (se re-encola
  emitiendo de nuevo). Sin población/tope todavía: se reevalúa cuando un
  cliente real lo pida.

### Recolección

- El motor **no** tiene orden de recolección (limpieza): los
  clientes componen el acarreo con primitivas —`MoverA` al nodo,
  mover el ítem al depósito (`TransferirItem`/`TomarDrop`) y
  `Orden::Var` destino bando para abonarlo al stock— y repiten hasta
  agotar/cancelar. El motor no conoce «obrero» ni «mina».
- El nodo es un contenedor con `contents`; el depósito es una entidad
  (su posición, no su bolsa); el stock debe existir en el bando.
- La fase del acarreo (`ir_nodo`/`ir_deposito`) es estado del
  cliente, no del motor ni del save; al agotarse el nodo, el cliente
  deja de componer. Cancelar = otra orden de movimiento basta.
- El comando `recolectar <id> <nodo> <deposito> <item> <stock>` es una
  macro **de cliente**, no una orden del motor;
  el estado no publica `recoleccion` por entidad.

### Oleadas, engendrados y construcción

La pizarra de vars se extiende con esqueleto de spawn dinámico:

- **Spawn determinista** — el `cron` del manifiesto (abajo) acepta
  `{"tick": N, "hacer": [...]}` como one-shot y la acción
  `{"action": "spawn_entity", "mob": "<def>", "at": [x, y]}` engendra
  un def del manifiesto en el centro de la celda `(x,y)`. Es el
  reemplazo de la vieja agenda `oleadas`: el contenido declara
  una regla por oleada; el runtime revalida la celda. `at` debe estar
  dentro del mapa y no ser sólida al cargar; una celda ocupada al
  disparar se ignora (sin sombras), como antes.
- **Engendrar runtime**: `Orden::Engendrar { def, pos }` toma una def
  del manifiesto y la engendra si la celda está libre (no sólida,
  dentro del mapa, sin solape). **Engendrado anónimo**: no entra en
  `nombres`; el steering por nombre no corre sobre él, pero su `def`
  viaja — `Objetivo::Cercano` ahora elige **por def-type** (la
  whitelist `en` nombra defs, no entidades). Save sigue en v8.
- **Búsqueda de nacimiento**: `Mundo::buscar_nacimiento(def, centro,
  radio_max) -> Option<Pos>` es una consulta pública de solo lectura que
  usa exactamente `puede_engendrar` (def conocida, límites del mapa,
  dominios/máscara y ocupación). Prueba primero el `centro` exacto; si no
  sirve recorre anillos de Chebyshev `d = 0..=radio_max` (en celdas) de
  centros de celda alrededor de `centro.celda()`, con desempate fijo
  dentro de cada anillo: `dy` ascendente y luego `dx` ascendente (fila
  superior de izquierda a derecha, laterales y fila inferior). Devuelve
  el primer candidato válido; `radio_max` negativo o una def desconocida
  devuelven `None`. El radio efectivo se acota para evitar bucles
  arbitrariamente caros: con mapa y centro dentro, al radio de Chebyshev
  que cubre todo el mapa desde la celda del centro; con mapa y centro
  fuera, a `max(ancho, alto)`; sin mapa, a 256 celdas. No muta el mundo,
  no usa RNG y su coste está acotado por ese radio efectivo.
- **`engendrables`** — la lista de obras del cuerpo. En el TD,
  el jugador declara `[{ "def": "torre", "var": "creditos", "costo":
  30 }, { "def": "tanque", "var": "creditos", "costo": 65 }]`; el panel
  las publica para la celda del cursor y `Enter` ejecuta la oferta
  `Engendrar` (cobra la var y engendra en el mismo paso). No hay modo
  construcción ni teclas `1..N` en el driver.
- **`oleadas_hechas`** — var global **de contenido** (típicamente
  `init: 0`); el motor ya no la incrementa. Cada regla de oleada
  termina con `{"action": "add_var", "var": "oleadas_hechas", "value":
  1}` y sirve de progreso en el HUD o como condición de `fin`.
- **`recompensa_kill` / `recompensa_oleada`** — créditos que el driver
  suelta según su propio criterio (cosos muertos, oleada limpiada). El
  motor NO las consume: son contenido de juego, no física.
- **Derrota/victoria** — el contenido declara `fin` con condiciones
  compartidas; el motor las evalúa (`Mundo::fin_declarado`) y publica el
  efecto/estado. El driver pinta la pantalla, no decide el resultado.
- **`ruta`** (opcional) — el camino del juego, como
  `[[x, y], ...]` en el manifiesto (unidades 1024). Un solo camino por
  juego. Los puntos deben estar dentro del mapa y fuera de celdas
  sólidas (**error duro de carga** si no); sin `ruta` no hay camino.
- **`seguir_ruta`** (opcional) — el cuerpo camina el camino
  del manifiesto (los waypoints se alcanzan por radio `radio + 512`);
  el índice del waypoint viaja en el save (v10). Sin `ruta` declarada,
  `seguir_ruta: true` es **error duro de carga**. Cuando el camino
  termina, el cuerpo se detiene **y se queda anclado**, y dispara el
  evento `fin_ruta` una sola vez (el TD: el último waypoint es el
  cristal; la acción declarada sube `filtraciones`).
- **`cron`** (opcional; regla general) — acciones por tick deterministas que el `Mundo` aplica al inicio de cada `paso` (el driver no necesita conocerlas). Dos formas: corta `"cron": [{"cada_ticks": 30, "var": "energia", "delta": -1}]` y regla `{"cada_ticks": N | "tick": T, "cuando"?: {"cond": ...}, "destinatario"?: "asiento" | "<def>", "hacer": [...]}`; exactamente una de `cada_ticks` (periódica, N >= 1, tick 0 no dispara) o `tick` (one-shot exacto, incluido 0). El **`destinatario`** de la regla (default `asiento`) es único y lo usan las acciones que apuntan a una entidad: `asiento` es el `jugador` declarado; un id de spawn/plantilla apunta a **todos los cuerpos vivos con esa `def`**, en orden de entidades, y sobrevive a muerte y respawn con id nuevo. Acciones: `set_var` (global declarada) y `add_var` (global o `"scope": "propio"` sobre la var homónima de cada entidad destinataria; exige `jugador` o `destinatario` def y var declarada por alguna entidad), `damage`/`heal`/`affect_area` (al destinatario; sin `jugador` ni `destinatario` def, error de carga), `var_celda`/`set_tile` (ver §Tiles) y `spawn_entity` (`mob` + `at` en celdas; el resto del vocabulario no está soportado). `cuando` acepta `var`/`all`/`any`/`not` con `gte`/`lte`; en `var`, `"scope": "propio"` lee la var homónima de la entidad asiento (exige `jugador`); el resto es error duro. `Manifiesto::aplicar_cron` sigue como envoltorio idempotente por tick; el `Mundo` también lo aplica si un paso ocurre sin llamada del driver. Sin `cada_ticks >= 1`, con `var`/def no declarada, `destinatario` desconocido o con un `at` fuera del mapa/sólido = **error duro de carga**.
- **`ayuda`** (opcional) — el texto que el juego enseña al
  jugador: el cliente lo muestra como ayuda y `estado` lo publica.
  Vacío = **error duro de carga**.
- **`objetivo`** (opcional) — pago por cuerpos derribados: `"objetivo": {"defs": ["ancla"], "var": "botin", "valor": 1}` — el driver cuenta muertes y abona `valor` al contador `var` en el tick siguiente. Def desconocida = **error duro**.
- **`fin`** (opcional) — fin de partida por `Condition` de `motor_reloj::vocabulario`: `"fin": {"victoria": {"cuando": {"cond": "var", "var": "botin", "gte": 3, "lte": 3}, "mensaje": "texto del juego"}, "derrota": {...}}`. MVS-R evalúa `var`/`all`/`any`/`not`/`count` (censo del mundo, ver la guarda de torreta); otra condición es error duro de carga. Var no declarada = **error duro**. Con `"scope": "propio"` la `var` se lee de la entidad asiento (exige `jugador` y var declarada por alguna entidad). El driver observa el fin del motor y pinta la pantalla.
- **`eventos`** (opcional, hechos) — reglas de suceso → acciones con el vocabulario compartido. MVS-R evalúa los hechos `fin_ruta`, `dano`, `muerte`, `aparicion` y `disparo` (el actor es el tirador) con la acción `add_var` global o propia (`"scope": "propio"` suma a la var homónima de la entidad sujeto del hecho) y con `var_celda`/`set_tile` (mismas reglas que §Tiles, incluida `entrada`): `"eventos": [{"cuando": {"evento": "muerte"}, "hacer": [{"action": "var_celda", "x": 1, "y": 1, "var": "vida", "set": 0}]}]`. El hecho interno lleva víctima/agresor/cantidad (el `dano` deja `amenaza` en la memoria del superviviente); la regla global solo ve el tipo. El faro valida la var y rechaza eventos/acciones no soportados; no hay fallback silencioso.
- **Mundo terminado**: el motor evalúa `fin` y entrega `Effect::Fin` / lo publica en `estado`; el driver solo pinta.
- **Determinismo**: `cron`/`objetivo`/`fin` corren sobre el tick, no sobre reloj de pared — misma seed, mismos inputs = mismo mundo.
- **`anclado`** (opcional) — cuerpo **anclado**: el empuje
  por solape lo carga el otro cuerpo, no él. Es la base fija del TD:
  sin esto, la oleada empujaba al cristal a mitades y la base "huía"
  del ataque (la derrota dependía de una celda que se movía sola). No
  frena por otros medios — su velocidad sigue siendo del contenido.
  Viaja en el save (v9).
- **`traspasable`** (opcional, v64) — eje **físico cuerpo-cuerpo**: los
  demás cuerpos lo atraviesan. Queda fuera de la separación por solape,
  de la ocupación de nacimientos y del bloqueo de navegación (aunque
  esté `anclado`). No decide el impacto de proyectiles, ni targeting,
  ni daño/efectos; para eso están los ejes siguientes. Viaja en el save.
- **`colision_proyectiles`** (opcional, v65, default `true`) — eje de
  **proyectiles**: con `true` chocan con el cuerpo; con `false` lo
  atraviesan sin impactarlo. Un fantasma que se atraviesa pero recibe
  flechas es `traspasable: true` + `colision_proyectiles: true`; una
  nube que las deja pasar es `traspasable: true` + `false`.
- **`sin_blanco`** (opcional, v65, default `false`) — eje de
  **targeting**: con `true` no es elegible en búsquedas, ofertas,
  `Objetivo::Fijo`, persecución ni designación manual (`FijarBlanco` /
  `elegibilidad_designada` en `sin_objetivo`). Un área o un daño
  explícito sí le puede pegar si es físico y tiene `hp`.
- **`sin_efectos`** (opcional, v65, default `false`) — eje de
  **estados temporales**: con `true`, `aplicar_efecto`, áreas y
  `campo` no le aplican `EfectoDef`. El daño sigue gobernado por `hp`
  (`hp: None` no recibe daño; `sin_efectos` no recibe estados).
- **`campo`** (opcional, v64) — `{"radio": R, "cada_ticks": N,
  "efectos": [...]}`: campo de efecto móvil pegado al cuerpo. Cada `N`
  ticks (`tick % N == 0`, determinista) aplica cada `EfectoDef` de
  `efectos` a los cuerpos sin `sin_efectos` dentro de `radio`
  (unidades 1024), excluido él mismo; el dueño del efecto es el cuerpo
  del campo. Reutiliza la gramática de `efectos` de área (ops
  `dano`/`cura`/`add_var` y `modificadores`); `radio > 0`,
  `cada_ticks >= 1` y al menos un efecto son error duro si faltan.
  El campo sigue al cuerpo (velocidad, ruta, `MoverA`) y viaja en el
  save; no requiere nada extra del cliente ni verbo nuevo. Una nube de clima se declara
  `traspasable: true`, `colision_proyectiles: false`, `sin_blanco: true`
  y `sin_efectos: true`.
- **No se construye sobre el camino**: `Orden::Engendrar` que toque el
  camino (círculo del def contra el segmento) es orden ignorada, y el
  cliente cobra ni engendra por su cuenta. Las spawns del cron SÍ
  nacen sobre el portal.

### Items posicionales

El motor declara objetos posicionales con un **modelo propio y
cerrado** (`motor-reloj/src/item.rs`): `ItemDef` con `tags`,
`modificadores`, `ataque`, `dimensiones`, `uso` y contenedores con
capacidad/equipo. Un campo desconocido es error de carga.

```json
"items": {
  "ancla": {
    "name": "Ancla vieja",
    "description": "Ancla de hierro oxidada."
  }
}
```

- Campos: `name` obligatorio (string no vacío; un ítem sin nombre es
  error duro de carga), `description` opcional, `heal` y `give_vars`
  (los efectos de uso),
  `_comentario` de autoría. El modelo suma:
  `tags` (array de strings de contenido; los contenedores de equipo filtran
  por ellas), `modificadores` (`{stat, op, valor}`),
  `capas` (capas de absorción que aporta el ítem mientras está equipado;
  mismo formato que `capas` de spawn, ver Daño tipado), `ataque`
  (`AtaqueDef` instantáneo/proyectil; el proyectil puede
  llevar `al_expirar` = AoE) y `dimensiones`
  (`{capacidad: cantidad}`). El comportamiento de esos campos
  entra por partes; solo se cargan y validan. Suma
  `uso`: `{rango, coste, consume_item?, sobre?, efectos: [{action:"set_tile",
  tile} | {action:"engendrar", def}]}` (un efecto por uso); el
  cliente arma
  `usar:<item>:pos:<x>:<y>` con la celda que
  apuntó (no se publica una oferta por celda) y el plano/herramienta
  queda salvo `consume_item: true`. `sobre` es la lista blanca de
  tiles de la celda actual sobre los que puede aplicarse el efecto
  `set_tile`: la celda elegida debe ser de uno de esos tiles antes de
  reemplazarla; ausente = cualquier celda que `validar_set_tile`
  acepte; solo vale con `set_tile`, no puede ser una lista vacía y
  cada tile debe existir.
- `efecto` aplica un `EfectoDef` temporal al actor al consumir con
  `UsarItem` (misma gramática de `ops`/`modificadores`, `grupo` y
  `grupo_tope` que ataques/áreas). El ítem se ofrece mientras el
  cuerpo no tenga `sin_efectos`: la oferta no comprueba si
  `heal`/`give_vars` están al tope ni si ya hay un efecto activo del
  mismo grupo; al consumir se aplica con `grupo`/`grupo_tope`
  (reemplaza o expulsa al más viejo según el tope). Exige al menos una
  op o modificador. La definición (`efecto` del ítem) es contenido y
  se rehidrata del manifiesto; los efectos activos por entidad son
  estado transitorio y no viajan en el save.
- `usar_cerca_defs` (lista no vacía de defs de spawn/plantilla)
  restringe la oferta y el uso a estar a `usar_cerca_radio` celdas
  (default 3, `>= 1`) de una entidad libre de alguna de esas defs, o
  embarcado (`DentroDe`) en una de ellas; lejos, la oferta no se
  publica ni el uso se gasta. El propio actor no cuenta aunque su def
  esté en la lista; a distancia solo cuentan entidades libres (no
  embarcadas) y el radio en celdas es euclídeo (1 celda = 1024
  unidades fijas). Ausente = usable en cualquier sitio; cada def debe
  existir en spawn/plantillas.
- El manifiesto declara el registro cerrado `capacidades` (array de
  nombres, p. ej. `["masa","volumen"]`) cuando usa `dimensiones`; un
  nombre usado y no declarado es error de carga.
- `icon`, `effect`, `trap`, `slot`, `damage_type`, `atk_bonus`,
  `def_bonus`, `capacidad_extra`, `zone` y `produce` **no se aceptan**:
  el `ItemDef` usa `deny_unknown_fields` y el faro falla. El
  comportamiento de `tags`/`modificadores`/`ataque`/`dimensiones`
  entra por partes; si un cliente pide otro campo, entra
  con su justificación, no como campo muerto.
- Un spawn puede **vincular** un ítem: `"item": "ancla"` en el spawn —
  la carga falla dura si el ítem no está declarado en `items`.
- Un spawn puede declarar `contenedores` para configurar sus bolsas
  nombradas:

  ```json
  "contenedores": {
    "mano": {
      "max": 1,
      "acepta": ["herramienta", "arma"],
      "equipo": true,
      "contents": { "hacha": 1 }
    },
    "mochila": { "capacidad": { "volumen": 8 } }
  }
  ```

  `acepta` filtra por `ItemDef.tags` (vacío = cualquiera); `max`
  limita stacks distintos; `capacidad` suma `dimensiones × cantidad`
  por cada dimensión del registro `capacidades`; `equipo` marca los
  contenedores de los que se lee el equipo. `emisor`
  convierte el slot en arma: el ítem con `ataque` que se equipa allí
  materializa una torreta con `offset`/`giro`/`arco`/`canon`/
  `objetivo`/`auto`/`cuando`; exige `equipo: true` y `max: 1` y sin
  `emisor` el arma guardada no dispara. Un contenedor sin config (o
  `principal` sin declarar) es libre/ilimitado legacy. El contenido
  inicial debe caber y ser aceptado por su propio `acepta`; el faro
  falla si no.
- Un spawn puede declarar `contents` para llenar su bolsa `principal`:
  `"contents": {"pocion": 2}`. Es el atajo de
  `contenedores.principal.contents`; declarar los dos es error. Cada
  clave debe existir en `items` y la cantidad debe ser > 0.
- Requisitos (`has_item`), `usar`, recetas y consumo del catálogo miran
  **todas** las bolsas del actor (`principal` primero, luego
  alfabético). `Tomar` deposita en `principal`; `TomarCelda` deja el
  stack entero en el suelo si no cabe (atómico). `transferir_item`
  valida `acepta`/`max`/`capacidad` sin mutar y falla con
  `no_acepta`/`lleno`/`sin_capacidad`; el panel solo publica ofertas
  ejecutables. `Depositar` sobre el propio actor mueve entre bolsas
  propias (p. ej. principal → mochila) sin verbo nuevo; el equipo sigue
  por `Equipar`/`Desequipar`. Las recetas validan la producción contra la capacidad
  **después** de consumir (proyección determinista): si no cabe no se
  ofrece ni se consume; el recolector lleno corta la macro.
  `Equipar`/`Desequipar` son transferencias
  filtradas: el catálogo resuelve el primer contenedor `equipo` que
  acepta (determinista) y desequipar vuelve a `principal`; no hay
  estado de equipo aparte.
- `modificadores` se aplican **solo** desde contenedores
  `equipo: true`; un stack aporta sus modificadores una vez, sin
  importar la cantidad. `add` suma y `mult` escala en 1024 (neutro);
  las sumas van antes que las multiplicaciones y el orden de
  contenedor/ítem es determinista. `hp_max` y `radio` tienen base y
  efectivo: la base viaja en el save y el tope de curación/colisión usa
  el efectivo; desequipar no recorta la vida actual. El `efecto` de un
  tile se compila a los mismos `Modificador` al cargar y se aplica al
  cuerpo que lo ocupa. El panel muestra el `hp_max` efectivo.
- El runtime usa los `give_vars` de un ítem consumido, con recorte por
  `VarDef`: si la entidad que lo usa declara esa var en sus `vars`,
  escribe la **propia de la entidad** (con su `al_cero_entidad`); si no,
  cae a la **global** homónima. El faro exige que cada var de
  `give_vars` esté declarada en `vars` o en las `vars` de alguna
  entidad. `usar` solo se publica si `heal` curaría, `give_vars`
  cambiaría alguna var o el `efecto` temporal es aplicable; consume 1
  del primer contenedor determinista. `effect`, `zone` y crafting no.
- `items` y la config de contenedores son contenido, no estado: viven
  en el manifiesto y se rehidratan por `def` al cargar. Los ítems de
  los contenedores (la `principal` se etiqueta «Bolsa» en el panel) son
  estado y viajan en el save (desde v12; hoy v77).
- El spawn def puede cargarse tanto en `spawn.entities[]` como en
  `plantillas[]` (cron/`Engendrar`) — jamás ambos con el mismo `item`.

### Bandas de IA

El mundo calcula la banda de cada cuerpo y con eso su frecuencia de
think do steering — **sin tocar la física**. Tres bandas:

| Banda | Think | Promoción |
|---|---|---|
| `dormido` | 0 Hz — inercia | si la distancia al ancla viva cae bajo `rango_activo` o `rango_ambiente` |
| `ambiente` | cada `ambiente` ticks | distancia ≤ `rango_ambiente` |
| `activo` | cada `activo` ticks | distancia ≤ `rango_activo` |

La promoción es por **distancia al ancla viva más cercana**, con **doble
histéresis**: subir no se castiga, pero bajar exige superar la banda +
`histeresis` (elimina el flapping en la frontera).

```json
"bandas": {
  "ambiente": 4,
  "activo": 2,
  "rango_ambiente": 16384,
  "rango_activo": 8192,
  "histeresis": 2048,
  "anclas": ["cristal", "jugador"]
}
```

- `ambiente`/`activo` ≥ 1 (integers); `rango_activo` < `rango_ambiente`;
  `histeresis` ≥ 0 — violación = error duro del faro.
- Las `anclas` son nombres de spawn/def conocidos **o** etiquetas con
  prefijo `#tag`:
  `"anclas": ["#enemigo"]` activa a todo cuerpo cuyo def lleva ese tag
  (spawn defs también lo aceptan: `"tags": ["enemigo"]`).
- `#tag` sin ningún def que lo declare = error duro del faro; nombre
  desconocido = error duro del faro.
- `bandas: false` o ausencia = sin bandas (think cada tick, comportamiento
  previo a las bandas).
- **Nada viaja en el save**: la banda se recalcula al cargar desde
  posiciones y anclas; el save v14 añade bando/stocks/camino, no la
  banda.
- El steering saltea `dormido` (conserva inercia); `physics`,muros,
  proyectiles e integración corren siempre.
- Un cuerpo con `perseguir` fijo por nombre no cae a `dormido`: su
  suelo es `ambiente`. Sin ese suelo, un perseguidor que nace lejos
  de su presa jamás despierta (la promoción es por distancia al
  ancla y el ancla no se acerca sola). El perseguidor `cercano` sí
  duerme lejos: es territorial por diseño.

### Ambiente visible declarado (driver gráfico)

Bloque opcional de primer nivel `ambiente` que el driver gráfico
lee directo del manifiesto (el faro no lo conoce; el contrato vive
en `pantalla::ambiente`):

```json
"ambiente": {
  "hora_var": "hora",
  "clima_var": "clima",
  "niveles": [
    { "valor": 0, "lluvia": 0, "oscurecer": 0 },
    { "valor": 2, "lluvia": 0.8, "oscurecer": 110 }
  ]
}
```

- `hora_var`/`clima_var` nombran vars globales ya declaradas en
  `vars`; `niveles` mapea el valor de la var de clima a lluvia
  (0..=1) y oscurecimiento extra del velo (0..=255).
- Parse estricto: campo desconocido, nivel duplicado o var no
  declarada = error duro al arrancar el driver. Un typo no deja
  la partida sin cielo en silencio.
- Sin bloque: default histórico (`hora`/`clima` por convención,
  sin niveles, curva de velo del driver). `velo_horas` (24 alfas)
  reemplaza la curva default si se declara.
- Es pintura: no cambia el modelo, el cron ni el save. La lluvia
  y el velo son cosméticos del driver.
- **Feed visible**: el bloque `feed` declara el color por
  tipo de noticia (`{"colores": {"clima": [140, 190, 240]}}`, RGB);
  lo declarado manda sobre los defaults del contrato para
  `muerte`/`aparicion` y el color general de respaldo. El driver
  lo pinta como panel flotante arriba a la izquierda sobre el
  mapa (espejo del feed de ELB), con lo nuevo primero. Mismo
  parse estricto que `ambiente`; sin bloque, defaults.

### Órdenes de ítems, curación/daño y retirada

- **`Orden::DarItem { id, contenedor, item, cantidad }`** da una
  cantidad de un ítem válido a una bolsa nombrada. Es todo-o-nada: usa
  las mismas reglas de capacidad, `acepta` y `max` que `TransferirItem`;
  ítem inválido, cantidad 0 o que no cabe entero = no-op sin mutar.
- **`Orden::QuitarItem { id, contenedor, item, cantidad }`** retira una
  cantidad de un ítem de una bolsa nombrada. Es todo-o-nada en ese
  contenedor: si falta cantidad no retira nada; si la bolsa queda vacía
  se elimina y nunca se crean contenedores vacíos.
- **`Orden::SoltarDrop { x, y, item, cantidad }`** es la simétrica de
  `TomarDrop`: suelta un ítem válido en el mapa de drops de la celda y
  fusiona el stack homónimo; ítem inválido, cantidad 0 o coordenada
  fuera del mapa = no-op.
- **`Orden::Curar { id, cantidad }`** cura HP de una entidad viva con
  tope en su `hp_max` efectivo (equipo, efectos y modificadores de
  celda incluidos); solo toca HP (no escudos ni capas de vars). No-op
  si el id no existe, ya murió o es inmortal (`hp: None`); `cantidad`
  negativa no resta. Publica `Hecho::Cura { victima, agresor, cantidad,
  hp, hp_max }` con el monto realmente curado (también 0 si estaba al
  tope). Es la vía replay-safe del cron `heal` y de los drivers, en
  lugar de mutar el mundo fuera de orden. `cantidad` debe ser positiva
  en el contenido.
- **`Orden::Danar { id, cantidad }`** es la simétrica de `Curar`: daña
  HP de una entidad viva pasando por resistencias y capas ordenadas;
  `cantidad <= 0` = no-op. Es la **única** puerta que atraviesa la
  suspensión (`DentroDe`) mediante una bandera interna explícita; el
  combate, el cron `Dano` (aunque no tenga agresor) y `Mundo::daniar`
  directo no atraviesan la suspensión. Publica los hechos de daño y
  muerte por el pipeline normal; si muere un pasajero, sus drops caen en
  la celda actual del vehículo.
- **`Orden::Despawn { id }`** retira una entidad sin muerte ni drops:
  no emite `Hecho::Muerte` y no llama a `soltar_drops`. No-op si el id
  no existe o ya fue retirado. Limpia de forma determinista y en orden
  estable las referencias del mundo a esa entidad: `designacion`,
  `lock` de torretas, `memoria.objetivo`/`amenaza`, `embarcando`,
  `pasajeros`, `ubicacion: DentroDe`, `nombres`, `asiento`, `externos`,
  `empuje_pendiente` y `dueño`/`target` de proyectiles en vuelo. Los
  pasajeros de un vehículo retirado siguen la política
  `transporte_al_morir` (eyectar/matar). El save no viaja órdenes: la
  retirada es determinista y replay-safe como cualquier otra orden.

- **Lecturas públicas puras.** `Mundo::casillas()` expone el registro
  sparse de celdas tocadas, ordenado por celda y entrada;
  `Mundo::vars_globales_def()` expone las definiciones
  (`init`/`min`/`max`) de las vars globales. Ninguna muta el mundo ni
  crea estado. Las órdenes nuevas no se persisten: el save y los
  schemas de manifiesto/save no cambian.

**Migración v0.3.0:** `SetTile` ahora permite tiles no bloqueantes bajo
entidades (incluidas las transiciones `al_cero`), lo que puede cambiar
replays viejos. `Orden` suma cuatro variantes (`DarItem`, `QuitarItem`,
`SoltarDrop`, `Danar`), por lo que los `match` exhaustivos externos
deben actualizarse.

**Migración v0.4.0:** no hay bump de save (sigue v76);
`exposicion_pasajeros` y `blindaje_direccional` son contenido por def
rehidratado del manifiesto. `Effect` suma la variante `Dano` y
`Cuerpo`/`Entidad` suman campos, por lo que los `match` exhaustivos y
literales externos deben actualizarse (o usar `..Cuerpo::nuevo()`). El
doble instantáneo en el mismo tick y el doble disparo manual+auto de
proyectil quedan bloqueados, y la selección determinista de portal de
navegación puede cambiar rutas respecto al orden de caché anterior.

**Migración v0.5.0:** el save sube a **v77** de forma aditiva (v1–v76
siguen cargando; el `memoria.intencion` viejo no cambia). `Intencion`
suma la variante `Mantener { de, min, max, retrocede }`, por lo que los
`match` exhaustivos externos sobre `Intencion` deben actualizarse. El
manifiesto gana `reacciones[].hacer.intencion = "mantener"` con
`min`/`max` enteros (`min >= 0`, `min <= max`) y `retrocede` opcional
(default false); no cambia el digest de manifiestos que no la usan.

### Proyectiles

Un manifiesto MVS-R puede declarar **plantillas de proyectil**:

```json
"proyectiles": [
  { "id": "piedra", "vel": 4096, "ttl": 120, "danio": 1, "radio": 128 }
]
```

**Unidades fijas enteras** (1024 = 1 celda); `vel` en unidades/tick,
`ttl` en ticks (al 0, el proyectil muere), `danio` por impacto, y
`radio` en las mismas unidades (default 128). Cada def de spawn puede
ser blanco: `"hp": int` (ausente = inmortal), `"hp_max": int` (tope de
`heal`/`curar`; ausente = el `hp` inicial; requiere `hp`),
`"radio": N`
(default 409) del golpe cuerpo-cuerpo. El proyectil no lo elige el
driver: lo referencia el `ataque` de la torreta; la oferta
`Atacar` lo ejecuta con `lock` y `cooldown` compartidos. `Orden::Disparo`
sigue siendo la primitiva de vuelo para el motor/IA.

**`guiado` (perseguidor)**: `"guiado": N` en un def
de proyectil (1..=1024) convierte la bala en **perseguidor**: vira hacia
el objetivo fijado por la torreta que la soltó (`target`) a la cadencia
N por tick (1024 = instantáneo). El guiado y la puntería de
torreta **anticipan** (predict): apuntan al intercepto predicho
(posición del blanco + su velocidad × distancia ÷ velocidad tope del
proyectil) en vez de a su posición actual — solo con proyectiles; un
ataque instantáneo apunta al centro, sin vuelo que anticipar. Con
`predecir: true` en la torreta el apuntado resuelve la misma cuadrática
entera de intercepto que `predecir_impacto` (sin flotantes) desde la
boca del cañón, descontando `canon`; el default `false` conserva la
aproximación lineal histórica. La predicción asume velocidad constante
(sin `acel`, `fric` ni `hereda_velocidad`), y las torretas de ítems
equipados usan `predecir: false` por ahora.

**Apuntado desde el pivote (2026-12-23):** la dirección al intercepto
(`rumbo_hacia_blanco`) se mide desde el centro del casco, no desde la
boca del cañón situada con el rumbo del tick anterior: con cañón largo
y vehículo moviéndose ese desfase sacaba el rumbo deseado del arco
(`apertura/2`) y bloqueaba el disparo aunque la torreta girase. El
alcance sigue midiéndose desde la boca; `cobertura_casco` apunta el
casco al centro del blanco en lugar de clavarlo en el borde del arco.

**Rampa de velocidad (opt-in)**: `"vel_inicial": N` (0..=`vel`) y
`"acel": K` hacen que el proyectil nazca a N y sume K de magnitud por
tick hasta topar en `vel` (tras el guiado, antes del rozamiento) — el
vuelo de un misil que sale lento de la torreta. Con `N: 0` (requiere
`acel > 0` y `hereda_velocidad: 0`) el proyectil nace en reposo: el tick
de nacimiento ya avanza su primer paso de `acel` en el rumbo del disparo
sin duplicarlo en la rampa, y los siguientes suman K por tick hasta
`vel`. Ausentes: salida plena a `vel`, sin rampa, como siempre.

**`hereda_velocidad` (opt-in — velocidad relativa del lanzador)**:
`"hereda_velocidad": K` (0..=1024, default 0) suma al nacer la fracción
K/1024 de la componente de la velocidad del lanzador **sobre el rumbo
del disparo**: `ini_ef = ini + K·(v_lanzador·u)/1024`. La dirección no
cambia, así que `punto_llegada` conserva la recta al destino y la
predicción de intercepto no se altera; solo cambia la rapidez inicial a
lo largo del tiro. Se aplica antes de `guiado`/`acel`/`fric`, en los dos
caminos de nacimiento (torreta y cuerpo sin torretas). Si la componente
heredada supera la magnitud propia y va contra el disparo, el proyectil
sale en sentido contrario (el contenido lo evita con `vel_inicial` o una
fracción menor). `vel` sigue siendo el tope de la rampa `acel`, no un
clamp duro: nacer por encima por herencia es válido y `fric` lo baja.
Sin el campo, el proyectil nace con velocidad absoluta (histórico). No
se agregan curvas de velocidad: `acel` (rampa) y `fric` (decaimiento
proporcional compartido con los cuerpos) ya expresan los perfiles
simples.

**`colision` (los ejes)**: `"colision": "todo" |
"solo_objetivo" | "ninguna"` — cómo interactúa al impacto, **ortogonal
a `guiado`**: `todo` (default) choca con todo cuerpo menos su dueño y
con los muros; `solo_objetivo` solo con su presa — sin presa (o sin
elegibles), el proyectil **es transparente a todos**, muros incluidos
(completo); `ninguna` no choca con nada: atraviesa cuerpos y
muros, y el daño por contacto no se aplica (portador de área al TTL).
Antes la exclusión
de impacto iba atada a `guiado`+`target`; ahora es declarada (el misil
del TD lo declara `solo_objetivo`). La exclusión del dueño sigue vigente
en `todo` y `solo_objetivo` (un cuerpo no se daña a sí mismo). Sin
`guiado` ni `colision`: balístico — trayectoria fija, impacto con
cualquiera (el default).

**`empuje_blanco` (opt-in, impulso físico)**: `"empuje_blanco": N`
(unidades 1024, rango ±8192, default 0) aplica un desplazamiento entero
y determinista al cuerpo impactado: positivo lo aleja del origen del
disparo, negativo lo atrae sin rebasarlo (si la magnitud supera la
distancia, queda en el origen). Es no-op si el cuerpo está `anclado`,
si coincide con el origen o si muere con el impacto; el desplazamiento
respeta la colisión contra muros y bordes del mapa por ejes. Se copia
al proyectil al nacer y viaja en el save (v74); las áreas usan su
propio `empuje_blanco`. En un ataque instantáneo directo se declara en
`ataque.empuje_blanco` con la misma semántica; un ataque de proyectil
no lo admite en el ataque (lo lleva la plantilla).

**`rebotes` (opt-in, 1..=8)**: `"rebotes": N` hace que el proyectil
rebote en muros en vez de morir en el primero. Exige `colision: "todo"`,
sin `guiado`, `punto_llegada` ni `al_impactar` (el faro lo rechaza). Cada
rebote refleja el eje de aproximación (en esquina diagonal, ambos ejes) y conserva 3/4 de la velocidad
(enteros deterministas); `rebotes_restantes` viaja en el proyectil en
vuelo (save v73) y se agota de uno en uno. Sin `al_expirar` es el rebote
clásico (`danio >= 1`): el daño de contacto se multiplica por 3/4 (piso 1)
por rebote y al agotarse el último la bala muere en el siguiente muro. Con
`al_expirar` el daño directo debe ser 0 y la plantilla es una **granada
temporizada**: atraviesa cuerpos sin detonar ni frenar, rebota en muros
con 3/4 de velocidad, y al agotar los rebotes se detiene en el muro y
espera el TTL; revienta solo al expirar. Ausente/0 = bala sin rebote,
comportamiento y digest históricos.

**`al_expirar` (área al TTL)**: `"al_expirar": { "radio": N,
"danio": M }` hace que el proyectil, al agotar su `ttl`, dañe a cada
cuerpo cuyo centro cae dentro de `radio` (unidades 1024); el dueño queda
fuera y la política de blanco hereda la del proyectil/ataque salvo el
override opcional `al_expirar.politica_blanco`. Es independiente de
`colision`: el portador típico es `"colision": "ninguna"` con `danio: 0`,
atraviesa muros y cuerpos y revienta donde se agota. El driver recibe
`Effect::Explosion { centro, radio }`; el radio de colisión del
proyectil no se confunde con el del área. El área admite además
`empuje_blanco` (mismo rango ±8192): empuja a cada cuerpo elegible del
radio alejándolo del centro si es positivo o atrayéndolo sin rebasarlo
si es negativo; no mueve `anclado`, respeta muros/bordes y por sí solo
justifica un área sin daño ni efectos. El mismo campo existe en
`AtaqueDef.area` y en `ImpactoArea`; viaja en el save v74.

**`detona_al_impactar` (en `al_expirar` del proyectil)**: booleano opt-in,
default `false`. Con `"al_expirar": { "radio": N, "danio": M,
"detona_al_impactar": true }` el proyectil detona su área cuando choca
contra un cuerpo o un muro en vez de destruirse en silencio: exige
`colision: "todo"` y el faro rechaza combinarlo con `rebotes` (granada
temporizada vs detonación al impacto); también rechaza el campo en
`ataque.area` (solo vive en `al_expirar`). El centro del estallido es el
punto de entrada del choque en el segmento recorrido en ese tick
(interpolado entre la posición previa y la final); en choques contra
muro es el último punto libre antes de la celda sólida (retrocediendo
hacia la posición previa si la entrada cae dentro del sólido, también
con proyectil `radio: 0`). El impacto directo de la plantilla
(daño/efectos/empuje) conserva su desenlace y el área usa la misma
política de blanco/canal que el resto de `al_expirar`.
Impacto y TTL/`punto_llegada` son excluyentes: si el proyectil impacta
el mismo tick en que agotaría el TTL o cruzaría el punto, solo detona
por impacto (ni doble splash ni `al_impactar` de celda). El flag se
copia al proyectil en vuelo al nacer y viaja en el save v75
(`ProyectilGuardado.detona_al_impactar`); en plantillas legacy de
lectura vive dentro de `al_expirar`. Ausente/false conserva el
comportamiento y el digest históricos. La previsualización de mecha fija
(`propio.previsualizacion`) usa ese mismo punto de choque contra muros y
cuerpos **visibles** cuando el proyectil tiene `colision: "todo"` y
`detona_al_impactar: true`; un cuerpo oculto tras niebla/velo no recorta
la mira, aunque el proyectil real sí pueda interceptarlo en vuelo. Con
`false` conserva el punto final por tiempo.

**`efectos` (carga de efecto en impacto/área)**: `EfectoDef` es
`{ "id": "...", "duracion_ticks": N, "cada_ticks": M (default 20),
"inmediato"?: bool (default false), "grupo"?: "...", "grupo_tope"?: K,
"ops": [...], "modificadores": [...] }`. Con `inmediato: false` (default)
aplica un estado HoT/DoT que dura `duracion_ticks` y late cada
`cada_ticks` con sus ops (`dano` con canal opcional, `cura`, `add_var`
sobre la víctima); los `modificadores` (los mismos de ítems) suman a las
stats efectivas mientras vive. Con `inmediato: true` paga sus `ops` una
sola vez al recibir el efecto (impacto/área/consumo) y no deja estado
temporal; el faro rechaza `inmediato` con `ops` vacías o con
`modificadores`. Los `modificadores` de un efecto temporal se apilan por
grupo (mismo grupo, o mismo id sin grupo): reemplaza por `grupo_tope`
(default 1) expulsando al más viejo y refresca duración y fase.

Los payloads `efectos` son los mismos en todos los canales, cada uno
referenciando la definición canónica `$defs/efecto`:
- `ataque.efectos`: golpe instantáneo directo al blanco;
- `proyectiles[].efectos`: impacto directo del proyectil contra un
  cuerpo (se copia a la bala al nacer y viaja en el save v70);
- `area.efectos` / `al_expirar.efectos`: a cada cuerpo elegible del
  radio, independientemente de si el daño de área es 0 o el `falloff`
  lo redondea a cero;
- `campo.efectos` y `items[].efecto`: campo móvil y consumo de ítem.

Un área o ataque con `danio: 0` y solo efectos aplica sin daño
instantáneo; `add_var` a una var no declarada en la víctima es no-op
silencioso; un golpe totalmente absorbido por una var aun así aplica el
efecto (el monto se mide antes de la absorción). El estado activo en una
entidad no viaja en el save (transitorio); las definiciones de
`AtaqueDef.efectos`/`ImpactoArea.efectos` sí viajan en el ataque guardado
(v62) y los efectos de impacto del proyectil en vuelo desde v70. El faro
exige duración/frecuencia >= 1 y cantidades >= 0. Cada curación publica
el hecho interno `Hecho::Cura { victima, agresor, cantidad, hp, hp_max }`
donde `cantidad` es lo curado realmente (0 si estaba al tope) y `hp_max`
el tope efectivo; se emite también con curación 0.

**`punto_llegada` (tiro a punto fijo)**: `"punto_llegada": true`
en la plantilla convierte el fuse de `al_expirar`: al nacer, el
proyectil guarda un **punto fijo de llegada** y el área revienta al
**cruzarlo**, una sola vez y en el punto; el `ttl` queda como
respaldo de vida, no como el gatillo. El punto es la posición del
blanco al disparar (ya predicha al intercepto cuando la torreta
apunta con lock); sin blanco fijado —disparo por orden a rumbo— es
el punto del rumbo a **alcance de la torreta**, y sin alcance
declarado a `vel × ttl` del nacimiento. El guiado hacia entidad no
corre en este modo (el punto no se mueve). Exige `al_expirar` (el
faro rechaza el modo sin área).

**`dispersion`**: radio en unidades 1024 del disco dentro
del cual el RNG determinista del World desplaza el punto de
llegada **por disparo** (misma semilla y ordenes = mismos puntos;
replay y save reproducibles). 0 (default) = tiro exacto al blanco
congelado. Solo con `punto_llegada`; el faro rechaza la dispersión
huérfana.

**`dispersion_vel`**: fracción 1024 de la magnitud inicial
que el mismo RNG varía **por disparo** (la magnitud efectiva al
nacer es `ini × (1024 ± azar)/1024`). 0 (default) = sin variar.
Aplica a cualquier plantilla, con o sin `punto_llegada`.

**`dispersion_angulo`**: medio-cono simétrico
en 1/1024 de vuelta que rota la dirección de salida **por disparo**
(el error lateral crece con la distancia). 0 (default) = tiro
recto sin consumir azar. Solo tiro directo: con `punto_llegada` el
faro lo rechaza (manda el disco de `dispersion`).

**`dispersion_escala_var`**: nombre de una var
de la entidad que dispara; al nacer, su valor/1024 multiplica el
medio-cono y el disco del punto (la familia de puntería), nunca
`dispersion_vel`. El faro exige la var en las `vars` del cuerpo
para torretas base y la cruza contra los ítems de los slots con
emisor; el disparo sin torreta —o desde una torreta sin ataque—
(6a, plantilla por nombre) nace en ×1 si la entidad no la
declara. El juego mueve la var
(apuntado, calor); el motor no sabe qué significa. Los sorteos
dependen de lo declarado en la plantilla, nunca del valor de
la var.

**`falloff` (caída con la distancia)**: `"falloff": { "piso": P }`
dentro de `al_expirar` o `AtaqueDef.area` escala el daño linealmente:
el centro recibe el daño pleno y el borde del `radio` recibe `P` por
ciento de él (`P` en 0..=100; el faro rechaza fuera de rango). Sin
`falloff`, el daño es plano como siempre. Aplica a cuerpos y a
`celdas`; el redondeo es hacia abajo. No hay flags de caída
adicionales (`NoFalloff`/`FromEdge`/`ExpandTime`): si un cliente los pide,
entran como extensión de esta misma forma, no como campos paralelos.

**`dominios_ataque` (permiso de blanco por dominio)**:
`"dominios_ataque": ["vuelo"]` dentro de un `ataque` (y, para el
splash, dentro de su `area`/`al_expirar`) declara qué dominios puede
dañar el arma. Los nombres pertenecen al registro `dominios` del
manifiesto (un nombre no declarado es error de carga) y el faro los
compila a máscara: el runtime nunca compara strings. Un blanco es
elegible si **su** máscara de dominios de cuerpo comparte un bit con
la declarada — la identidad de dominio del blanco es su propia
máscara. El mismo predicado gobierna
el targeting con lock, la oferta `Atacar` (nunca promete un blanco
que el arma no puede dañar) y el filtro del área. Sin el campo, el
ataque daña cualquier dominio, como siempre. No hay `canAttack*`
booleans ni eje de altura: aire/mar son dominios, no alturas. El área
instantánea sin máscara propia hereda la del arma; la bala lleva la
del arma al nacer y su colisión salta los cuerpos fuera de dominio
(los atraviesa sin dañarlos). Al cargar un save sobre un manifiesto
nuevo, la máscara se rehidrata desde la def fresca.

**Designación del actor y orden `FijarBlanco` (2026-12-20)**:
el blanco manual vive en la **entidad** (`Entidad.designacion:
Option<Id>`), no por torreta; la orden `FijarBlanco { id, objetivo?:
Id }` (soltar con `objetivo: null/ausente`) lo fija o suelta. Mientras
existe, todas las torretas con ataque lo validan cada tick (blanco vivo,
rango, arco, visión/LOS, bando y dominio) y apuntan a su intercepto;
las inválidas no adquieren otro blanco ni disparan solas. La designación
**persiste** si el blanco queda temporalmente fuera de rango/LOS; se
limpia si el blanco muere/desaparece, si el jugador la suelta, si
`marcar_controlador` toma el actor o si una orden explícita de ataque de
oferta la reemplaza. `Torreta.lock` sigue siendo el blanco runtime
(designado o auto) y viaja en save v58 junto con `designacion`; el
escritor v58 ya no emite `lock_origen`, que solo se lee de v57 para
migrar el primer lock manual a `designacion`. Con designación activa el
`Disparo` histórico apunta al blanco designado (el rumbo libre se ignora)
y se ignora si la torreta seleccionada no lo tiene válido; en cambio
`DisparoDirigido` sale **siempre** por el rumbo de la orden (el cañón y
la designación persistente no pisan la dirección de nacimiento, y una
designación inválida para esa torreta tampoco bloquea la orden): la
designación alimenta el `target` del guiado en vuelo (el misil sale por
el heading y luego curva) y, para `punto_llegada`, el destino es la
posición del blanco al disparar (con `dispersion`). Sin designación,
`DisparoDirigido` conserva el tiro libre por vector/distancia. El bloque
`propio` publica `designacion: {objetivo,
valido, razon?, torretas_validas}` (motivos en orden de precedencia:
`sin_armas`, `sin_objetivo`, `fuera_de_alcance`, `fuera_de_arco`,
`sin_vision`, `mismo_bando`, `fuera_de_dominio`; gana el primero que
aplique a alguna torreta con ataque) y cada capacidad de disparo publica `alcance`
(unidades 1024) para que el FE capa el retículo sin recalcular reglas.
La orden entra a la whitelist de `validar_ordenes`/
`validar_ordenes_bando` (`id_de_orden`). El misil es contenido sobre
`guiado` + `target` (colisión `solo_objetivo` o `todo`), sin campo de
misil en el motor.

**`politica_blanco` (2026-12-29 — política única de blanco)**: campo
`"politica_blanco": "hostiles" | "aliados" | "todos"` en cada `ataque`
(y opcional como override en `area` o `al_expirar`). Gobierna una sola
regla sobre el mapa `equipos`:
- `hostiles` (default): admite cuerpos de otro equipo y cuerpos sin
  bando; excluye los del mismo equipo (`equipos` o mismo bando).
- `aliados`: solo cuerpos del mismo equipo (apoyo/reparación); excluye
  hostiles y cuerpos sin bando.
- `todos`: cualquier cuerpo; el `dueño`/tirador sigue inmune aparte
  (también en área y en el impacto de su propio proyectil).

El mismo predicado `admite_bando_ataque` gobierna ataque instantáneo,
área, colisión directa de proyectil, selector automático de torreta,
catálogo `Atacar`, designación manual, capacidad publicada (`propiedad
politica_blanco`) y utilidad. En `ImpactoArea` el campo es opcional:
ausente hereda la política del ataque/proyectil que originó el área; un
valor explícito la sobrescribe. El proyectil copia la política del ataque
al nacer y el bando del tirador (save v67) para conservar la relación de
equipo aunque el dueño muera (save v70); el área al expirar usa su
override o la del proyectil. Al cargar un save sobre un manifiesto nuevo,
la política se rehidrata desde la def fresca. Los saves v≤69 con los
flags históricos de bando migran explícitamente al cargar a
`hostiles`/`aliados`/`todos` (ver versión v70).

**`celdas` (daño a casillas)**: `"celdas": { "var": "vida",
"danio": N }` dentro de `al_expirar` o `AtaqueDef.area` resta `N` a la
var de `casilla` de cada celda cuyo centro cae en el radio (la misma
geometría que los cuerpos; una celda sin esa var se salta). Al llegar a
cero manda el `al_cero` del tile: cambio de tile, `SOLIDO` y drops. No
hay `hp` de celda ni tipos de daño: es la var de casilla. El `danio` de
cuerpos puede ser 0 si el área solo golpea celdas.

**`al_impactar` (disparo directo al muro)**: `"al_impactar":
{ "var": "vida", "danio": N }` daña la celda sólida que detiene el
proyectil. Solo tiene sentido con `"colision": "todo"` (los otros ejes
son transparentes a muros) y no dispara cuando el impacto de un cuerpo o
el fuse del TTL ya resolvieron la bala en el mismo tick. Es el canal del
disparo directo; la explosión usa `al_expirar.celdas`.

**Disparo libre (cliente de `al_impactar`)**: el jugador
puede disparar a una **celda** o a un **punto exacto**, no solo a un
cuerpo. La acción es una sola, `DispararEnPunto`, con id
`disparar:<ataque>:<torreta>:px:<x>:<y>` en unidades 1024; el comando
`disparar <x> <y>` es un atajo que arma un punto en el centro de la
celda, y `disparar punto <x> <y>` manda el punto exacto (un cliente usa el cursor). La oferta se arma como `usar` dirigido
sin fila por celda ni por punto en el catálogo; el ejecutor
revalida torreta, ataque, cooldown, guarda, mapa y `alcance`. Solo
ataques de proyectil; el proyectil sale con el rumbo exacto al destino
y **sin lock**, así que puede impactar un muro, un árbol o lo primero
que encuentre.

**`affect_area` (pulso desde un destinatario)**: la acción
compartida `{"action":"affect_area","dx":D,"dy":D,"radius":R,
"effects":[{"effect":"damage","amount":N}]}` se compila para `cron` y
`eventos` como un pulso de daño centrado en la entidad destinataria
(el asiento `jugador`, o cada cuerpo vivo de la def indicada en
`cron[].destinatario`) más `(dx,dy)`. `dx`/`dy`/`radius` vienen en
celdas del vocabulario compartido y el faro los pasa a unidades 1024;
`effects` debe ser exactamente un `damage` positivo (estímulos/otras
fuentes quedan fuera). Sin `jugador` ni `destinatario` def es error de
carga; el dueño no se daña a sí mismo ni a su equipo y el driver recibe
`Effect::Explosion`. Es el mismo primitivo que `al_expirar` y
`AtaqueDef.area`, no un sistema aparte.

**`fric` (inercia compartida)**: `"fric": N` (0..=1024) aplica
al proyectil el **mismo rozamiento por tick que a un cuerpo**
(`aplicar_friccion`); el proyectil frena y puede quedarse corto.
Ausente = 0 y el vuelo previo no cambia. `guiado` es la agilidad del
proyectil (su cadencia de viraje): no hay un segundo eje `agilidad`.
La rotación de cuerpo (`rumbo`/`giro`) no está incluida:
su primer consumidor es el driver de proyectiles, diferido; la
trayectoria ya vira con `guiado`.

### Cuerpo del spawn

Cada entidad del `spawn` y de `plantillas` puede declarar además:

| campo | tipo | defecto | semántica |
|---|---|---|---|
| `vel_max` | int ≥ 0 | 0 (= sin límite) | magnitud máxima de velocidad en unidades 1024 |
| `vel_min` | int ≥ 0 | 0 (= puede frenar) | piso de la velocidad deseada **sobre el rumbo**, solo con `avanza` (combate aéreo); el faro rechaza `vel_min` sin `avanza`, negativo o `> vel_max`; `== vel_max` es velocidad fija |
| `giro` | int 0..1024 | ausente = sin orientación | cadencia de rotación del facing en unidades de ángulo/tick (1024 = instantánea); presencia = cuerpo orientado; el faro rechaza valores fuera de 0..=1024 |
| `agilidad` | int 0..1024 | 1024 | corrección de velocidad por tick hacia la deseada (1024 = instantánea; menos = rumbo suave con sobrepaso); el faro rechaza valores fuera de 0..=1024 |
| `avanza` | bool | false | solo avanza/retrocede sobre su rumbo (carro, caza); requiere `giro` y `vel_max > 0` |
| `desviacion_max` | int 0..512 | 0 | cono casco-vs-avance en 1/1024 de vuelta, solo con `avanza`: dentro del cono la velocidad es libre hacia el destino; fuera cae por proyección sobre el rumbo. 0 = sin cono (manda el steering `avanza`/giro); el faro lo rechaza sin `avanza` o fuera de rango |
| `giro_en_sitio` | bool | true | con `avanza`: puede girar sin avanzar (pivotar parado) cuando el steering lo pide; false = no pivota y gira en marcha con tope dinámico de radio; el faro rechaza `false` sin `avanza` |
| `vel_giro` | int 0..=vel_max, ausente | — | con `avanza`: umbral de velocidad (unidades 1024/tick) por encima del cual prefiere conservar la velocidad actual y girar en marcha fuera del cono frontal en vez de frenar y pivotar; ausente = sin preferencia; el faro lo rechaza sin `avanza` o fuera de rango |
| `giro_por_velocidad` | array de `[vel_mag, factor]`, ≥2 puntos, ausente | — | con `avanza`: curva opt-in que multiplica la cadencia `giro` según la magnitud actual de `vel` (`factor` 0..=1024; interpolación lineal entera entre puntos, clamp en extremos). Velocidades estrictamente crecientes en 0..=vel_max; el faro rechaza la curva sin `avanza`, con menos de 2 puntos, velocidades fuera de rango o no crecientes, o factor fuera de 0..=1024. Ausente = factor 1024 constante (comportamiento histórico) |
| `volumen` | int ≥ 0 | 1 | volumen que consume esta unidad al embarcar en un vehículo (transporte); el límite vive en el vehículo |
| `capacidad_volumen` | int ≥ 0 | 0 | capacidad de volumen para pasajeros suspendidos (0 = no transporta); un vehículo no puede embarcar (sin anidar en v1) |
| `radio_embarque` | int ≥ 0 | 2048 | radio en que se consuma un embarque pendiente (más ambos radios) |
| `masa` | int ≥ 1 | 1 | masa para el reparto del empuje por solape: en un par, la parte que mueve cada cuerpo es proporcional a la masa del otro (masas iguales = mitad/mitad; `anclado` recibe 0); el faro rechaza ≤ 0 |
| `traspasable` | bool | false | físico cuerpo-cuerpo: los demás cuerpos lo atraviesan (sin separación/empuje, ocupación de nacimientos ni bloqueo de navegación) |
| `colision_proyectiles` | bool | true | los proyectiles chocan con el cuerpo; false = lo atraviesan |
| `sin_blanco` | bool | false | no es elegible como objetivo (búsquedas, ofertas, `Fijo`, persecución, designación) |
| `sin_efectos` | bool | false | no recibe efectos temporales (`EfectoDef`); el daño lo decide `hp` |
| `campo` | object | — | campo de efecto móvil `{radio, cada_ticks, efectos}`; aplica a cuerpos sin `sin_efectos` dentro del radio |
| `hp_al_transformar` | `conservar` \| `lleno` | `conservar` | HP que toma el cuerpo al transformarse en el sitio a esta def: `conservar` clampa el HP actual al nuevo tope; `lleno` restaura el 100 % del `hp_max` destino. Ausente = conservar; sin `hp` (inmortal) sigue inmortal |
| `transporte_al_morir` | `eyectar` \| `matar` | `eyectar` | suerte de los pasajeros al morir el vehículo: salen vivos junto al casco o mueren adentro |
| `exposicion_pasajeros` | int 0..=100 | 0 | fracción entera del daño entrante al vehículo (proyectil, instantáneo, área, efectos/DoT, cron `Dano` y `Mundo::daniar`, antes del blindaje direccional, resistencias y capas del vehículo; **excepto** `Orden::Danar`) que se replica a cada pasajero con sus propias resistencias/capas y el mismo canal; un vehículo con `hp: None` sí replica; 0 = protegidos; el faro rechaza `> 100` |
| `blindaje_direccional` | object `{frente, costado, espalda}` 0..=500 | 100/100/100 | multiplicadores enteros (%) por cara respecto al `rumbo` del defensor; `frente`/`espalda` cubren ±60° y `costado` el resto; sin `rumbo` o sin dirección = 100%; se aplica antes de resistencias/capas; el faro rechaza `> 500` |
| `fric` | int 0..1024 | 0 | fricción por tick, fracción 1024 |
| `perseguir` | string o `objetivo` | — | objetivo del steering (ver sección abajo); Fijo por nombre de spawn o dinámico por whitelist |
| `enfocar` | object | — | modo de puntería: `{ "vel_max": 0..1024 }`, multiplicador en 1/1024 mientras el cliente mantiene `Enfocar`; 1024 = neutro (rechazo) y exige `vel_max` base > 0 |

`giro` significaba agilidad; el nombre lo toma la orientación. El JSON del contenido habla de `agilidad`.

**Facing persistente:** el casco conserva el último rumbo deseado al terminar una ruta (`MoverA`) o perder el destino/objetivo; no vuelve a un `rumbo_deseado` viejo (p. ej. el 0 del este). Mientras no haya `Rumbo` manual, el destino/cobertura actualiza `rumbo_deseado`; `Orden::Rumbo` sigue siendo el que lo fija a mano y `Velocidad` lo libera.

**`avanza` y giro:** un cuerpo `avanza` que puede frenar (`vel_min == 0`) y no tiene `Rumbo` manual:
- **Detenido** (magnitud de velocidad `<= 8`): si el destino queda a más de 16/1024 (~5.6°) del morro y `giro_en_sitio` es true, gira en el sitio (velocidad deseada 0) hasta alinearse y arranca.
- **En movimiento/inercia**: si el destino está dentro del cono frontal de 128/1024 (~45°), sigue avanzando sobre su rumbo mientras gira (arco) y frena la velocidad deseada de forma proporcional al error (100% alineado, 50% al borde del cono; nunca cero).
- **Fuera del cono:** si `vel_rapida` (`vel_giro` presente y `vel_mag > vel_giro`) o `giro_en_sitio: false`, no pivota: gira en marcha conservando su velocidad actual (en modo rápido) o con la velocidad proyectada (sin pivote). Con `giro_en_sitio: true` y sin `vel_rapida`, frena y gira en sitio hasta alinearse.
- **Tope dinámico de radio:** con `vel_min == 0` y sin `Rumbo` manual, mientras `error > 16/1024` (también dentro del cono) se aplica `v <= dist * giro_efectivo / 326` (radio de giro <= mitad de la distancia); evita que la inercia con `agilidad` baja y `giro` alto orbite un destino cercano. Con `giro <= 0` o cadencia efectiva 0 no hay tope ni pivote.
- **Autoridad de giro por velocidad (`giro_por_velocidad`):** la cadencia efectiva del casco es `giro * factor(vel_mag) / 1024`, donde `factor` sale de la curva opt-in (`[velocidad, factor]`, interpolación lineal entera, clamp en los extremos; ausente = 1024 constante). Se evalúa con la magnitud de `vel` vigente al entrar al tick (antes de la corrección asintótica de velocidad del mismo tick) y aplica al giro del casco por `Rumbo` manual y por steering/IA; la misma cadencia efectiva alimenta la decisión de pivote y el tope dinámico de radio. Si base y factor son positivos pero el redondeo da 0, se usa 1 para no congelar el giro; factor 0 por diseño apaga el giro a esa velocidad (con `giro_en_sitio: true` en reposo y factor 0 el cuerpo no pivota y avanza sobre su morro). Un caza puede declarar un pico en su velocidad de esquina (p. ej. `[[512, 512], [1280, 1024], [2048, 512]]`), un barco una rampa de 0 al crucero; un coche o tanque, una caída con la velocidad.
- Con `vel_min > 0` (aéreos) nunca puede parar y siempre gira en marcha.
- `Rumbo` manual manda sobre el destino (sin frenado proporcional ni tope) y `desviacion_max` conserva su cono de velocidad libre.
- `giro_en_sitio` (default true), `vel_giro` (ausente = sin umbral) y `giro_por_velocidad` (ausente = factor 1024) son campos de def rehidratados al cargar; no viajan en el save. Con `giro_en_sitio: false` tampoco vira parado (velocidad <= 8) cuando el facing llega por `Rumbo` manual: primero tiene que estar en marcha.
- `masa` (default 1) reparte el empuje por solape en proporcion inversa: masas iguales conservan mitad/mitad, `anclado` sigue recibiendo 0. Campo de def rehidratado al cargar; no viaja en el save.

**`vel_min` + `Avance` continuo (combate aéreo)**: con `vel_min > 0`
el cuerpo `avanza` **no puede frenar**: la velocidad deseada sobre el
rumbo nunca baja del piso (recortado a la `vel_max` vigente) — en la
rama de destino la IA pasa de largo sobre su objetivo en vez de
detenerse encima, con `Avance` el piso aplica a la magnitud en la
dirección pedida, y sin orden en el tick la deseada es `+vel_min`
(ralentí). `Orden::Avance { id, nivel }`: `nivel` es esa velocidad
deseada sobre el rumbo en unidades 1024/tick (negativo = reversa),
clampada a ±`vel_max` por el steering; es transitorio como el viejo
booleano (se re-manda cada tick). Sin `vel_min`, la ausencia de orden
frena a cero como siempre. Es campo de def rehidratado al cargar (como
`enfocar`): no cambia el save. Cliente ancla: `lab_aereo_mvsr`.

**`enfocar` (modo de puntería)**: el cuerpo declara el coste
(`{ "vel_max": 512 }` = 512/1024 de la velocidad máxima) y el cliente
manda `Enfocar { id, activo }` cada tick: sin la orden, el modo se
apaga (un cliente puede exponerlo como `enfocar on|off` o botón mantenido). La
intención `on` se conserva hasta `off`/`nuevo`/`cargar` (se re-manda en
cada `tick`, como `vel`); `estado`/`mirar cuerpo` publican `enfocando`
desde el `tick` que la aplica. No viaja en el save (el def se rehidrata
al cargar) y no es una oferta del catálogo: es una intención continua
como mover o apuntar.

`"engendrables": [{ "def": "torre", "var": "creditos", "costo": 30 }]`
 declara las **obras** que el cuerpo puede engendrar: la agencia
publica una oferta `Engendrar` con posición (`engendrar:<def>:pos:x:y`),
valida que la var global alcance, que la celda no sea sólida/ocupada y
que no caiga sobre el camino, y aplica `Var` (resta `costo`) +
`Engendrar` en el mismo paso. `def` debe existir en `spawn`/`plantillas`
y `var` en `vars` (el faro lo exige); `costo` default 0. El id estable y
el target `pos:x:y` permiten al panel/driver elegir la celda; un
cliente puede exponer `engendrar <def> <x> <y>` como atajo de ese mismo
camino.


El steering es un **cambio asintótico de velocidad**, no teletransporte de
rumbo: cada tick se acerca a la velocidad deseada con una fracción
`agilidad/1024` (y jamás queda congelada por el redondeo). Sin RNG ni
flotantes: dos corridas idénticas producen el mismo estado. No hay `acc`
separada: `agilidad` es el único knob de acercamiento a la velocidad
deseada (acelera y frena con la misma constante); sin `agilidad`, la
corrección es instantánea. En steering con destino, `Avance` o piso, un
feed-forward compensa la parte de `fric` que la corrección asintótica no
alcanza: el crucero recto converge al mismo valor que una orden
`Velocidad` directa reemitida cada tick (la `fric` sigue dejando el crucero
por debajo de `vel_max`), sin la caída extra por doble rozadura; la
rozadura se sigue aplicando cada tick, también en giros y cambios de
tile, y sin objetivo la inercia decae como antes.
`giro` es otro knob distinto: la cadencia
constante de giro del casco, no la aceleración. El contacto con paredes frena al eje (slide):
fuera del mapa bloquea; cruzar una celda sólida a cualquier velocidad
bloquea exactamente en el borde.

**Anti-atasco de navegación (runtime, no viaja en save)**: el destino
de IA lejano (`> 1536` unidades 1024) de un cuerpo sin `avanza` que pasa
`50` ticks sin acercarse al menos `128` (1/8 de celda) al destino activa
un desvío perpendicular de `25` ticks que conserva un tercio de avance
hacia el destino y alterna el lado por intento (determinista con el id
del cuerpo). El estado explícito `Atasco` vive en la memoria runtime de
la entidad, no se serializa, se reinicia al cambiar de destino (un
salto mayor que 128 unidades) y al cargar; un blanco móvil que avanza
poco entre ticks solo actualiza el seguimiento y no corta el desvío.
Un destino cercano no recibe el desvío para no interferir con cuerpos
que atacan parados.
- **Carga y raíz de contenido.** El faro lee `labs/<id>/manifest.json`
  bajo la raíz de contenido que recibe (`faro::cargar(raiz, id)`); el
  contenido del repo vive en `contenido/labs/`.
- **Schemas (contrato de autoría).**
  `docs/schemas/mvsr-manifest.schema.json` y
  `docs/schemas/mvsr-save.schema.json`. El cargador es la ley viva:
  exige `engine: "mvsr"`, `id` igual al pedido, `spawn` válido,
  `tick_hz > 0` (default 20), `name`/`version`/`description` no
  vacíos. Los tests del motor sujetan que el schema y el faro no
  divergan.

### Save MVS-R (v1–v77)

Documento JSON `mvsr-save` (schema: `docs/schemas/mvsr-save.schema.json`)
con posiciones fixed point enteras, `semilla`, `tick`, `siguiente_id` y el
**estado crudo del RNG**. Cualquier cambio de esquema sube `version` (v33 = `carga`
por torreta; v34 = `canal` de daño en vuelo; v35 =
`cuenta_regresiva`/`al_cero_entidad` en varDef; aditivo; v37 = `falloff`
en las áreas guardadas, lote 1; aditivo; v38 = `dominios_ataque`
(máscara) en ataques y áreas; aditivo; v39 = la máscara viaja en
los proyectiles en vuelo; aditivo; v40 = `fsm_ticks` por entidad
(FSM v1); aditivo; v41 = `gen_acum` por entidad
(acumulador de generación pasiva); aditivo; v42 = `spawn_al_morir` en las plantillas de proyectil; aditivo; v43 = `al_morir_proyectiles` (split al morir con rotación en grados); aditivo; v44 = `escudo`/`escudo_acum` por entidad (pool regenerante); aditivo; v45 = `regen_hp_acum` por entidad (resto de la autorregen de HP); aditivo; v46 = `destino` por proyectil en vuelo y `punto_llegada`/`dispersion`/`dispersion_vel` en plantillas de proyectil (tiro a punto); aditivo; v47–v49 = campos verticales (retirados en v69; los saves viejos con esos campos cargan aplanados a 2D); v50: `regen_hp_acum` sale del escritor (solo lectura en saves viejos); v56 (2026-12-20) = política de bando en ataques, áreas y proyectiles en vuelo (hoy unificada en `politica_blanco`); aditivo, ausente = solo hostiles; v57 (2026-12-20) = `lock_origen` por torreta (`manual`/`auto`), aditivo, ausente = auto/legado; v58 (2026-12-20) = `designacion` por entidad (blanco manual del actor); aditivo; `lock_origen` sale del escritor y se lee de v57 para migrar el manual a `designacion`; v59 (2026-12-22) = `origen` por proyectil en vuelo `[x,y]` (punto de nacimiento real —boca del cañón o centro— para anclar el fogonazo); aditivo, ausente en saves v≤58 = sin origen guardado; v60 (2026-12-22) = `descanso` (`velocidad`/`pausa_ticks`), `descanso_dir` y `descanso_pausa` por torreta (giro/barrido sin blanco); aditivo, ausente en v≤59 = sin descanso o sin iniciar; v61 (2026-12-22) = `descanso.apertura` (ancho propio del barrido de descanso, ≤ arco de fuego; aditivo, ausente en v≤60 = hereda el arco de fuego); v62 (2026-12-23) = `efectos` y política de apoyo aliado en el ataque guardado por torreta (aditivos, ausentes = sin efectos / política histórica; hoy política unificada); v63 (2026-12-23) = `cuesta_item`/`cuesta_item_cantidad` en el ataque guardado por torreta (aditivos, ausentes = sin costo en ítem); v64 (2026-12-23) = `traspasable` y `campo` (radio/cada_ticks/efectos) por entidad (aditivos, ausentes = cuerpo normal sin campo); v65 (2026-12-23) = `colision_proyectiles` (default true), `sin_blanco` y `sin_efectos` por entidad (aditivos, ausentes = cuerpo normal); v66 (2026-12-28) = `bloqueo_ejes` por entidad (bits 1=x, 2=y del integrador bloqueado; default 0; aditivo, ausente en saves v≤65 = 0); v67 (2026-12-28) = `bando_dueño` por proyectil en vuelo (bando del tirador al nacer; aditivo, ausente en v≤66 = se resuelve por el dueño vivo); v68 (2026-12-28) = el orden HUD sale del save (solo presentación; ausente en saves viejos = sin HUD); v69 (2026-12-29) = se retiran los campos verticales de entidad, camino, drops, proyectiles y plantillas; los saves viejos con esos campos cargan aplanados a 2D y conservan `casillas.entrada` de la pila; v70 (2026-12-29) = `politica_blanco` (`hostiles`/`aliados`/`todos`) sustituye los flags sueltos de bando en ataques, áreas y proyectiles en vuelo (migración explícita al cargar saves ≤69), y los proyectiles en vuelo llevan `efectos` de impacto directo y `efecto.inmediato` en el esquema; v71 (2026-12-29) = `engendra`/`sin_los` en el ataque guardado por torreta (aditivos; ausentes = no engendra / sin bypass de LOS; se rehidratan de la def al cargar sobre manifiesto) y `radio_sin_los` en los selectores `perseguir`/`objetivo` guardados (aditivo; ausente = sin detección sin LOS); v72 (2026-12-30) = `concentrar_fuego` por entidad (aditivo; ausente = false); v73 (2026-12-30) = `rebotes_restantes` por proyectil en vuelo (aditivo; ausente = 0, sin rebotes); v74 (2026-12-30) = `empuje_blanco` (impulso físico opt-in) en proyectiles en vuelo, ataques y áreas guardadas, y en plantillas legacy de lectura (aditivo; ausente en v≤73 = 0, sin empuje); v75 (2026-12-30) = `detona_al_impactar` en proyectiles en vuelo y `al_expirar` de plantillas legacy (aditivo; ausente en v≤74 = false, sin detonación al impacto); v76 (2026-12-30) = `predecir` en torretas guardadas (aditivo; ausente en v≤75 = false, conserva la predicción lineal histórica); v77 (2026-12-31) = `intencion: mantener` en la memoria del agente con `de`/`min`/`max`/`retrocede` (aditivo; ausente en v≤76 = sin intención mantener). El sobre serializa/deserializa el mundo completo (`SaveMvsr`), y al cargar
sobre un manifiesto fresco **el manifiesto manda en mapa/camino/defs/cron;
los ticks anteriores al save no se repiten y el save manda en estado**.

**Versiones del save:** **v1**: entidades
`{id,x,y,vx,vy}` + rng/tick/semilla. **v2**: entidades
ganan `vel_max`/`giro`/`fric`/`perseguir` y el save gana la tabla
`nombres` (nombre de spawn → id) que el steering necesita tras
recargar. **v3**: entidades ganan `hp`/`radio`; el save
gana `proyectiles` (los de vuelo). **v4**: `giro` se
renombra a `agilidad` (rumbo/facing en entidades); migración
explícita v1–v3 en `from_str`. **v5**: entidades
ganan `torretas`; proyectiles ganan `dueño`; esquema aditivo sin
migración. **v6**: entidades ganan `perseguir_lock`,
las torretas su `objetivo` y `lock`, proyectiles su `target`;
esquema aditivo sin migración. **v7**: vars de mundo
(`vars`, `vars_globales_def`) y vars de entidad (`vars`,
`vars_def`); esquema aditivo sin migración. **v8**:
`def` por entidad (id del spawn-def del que nació); la elección
Cercano usa pertenencia de def, no nombre único. **v9**: `anclado` por entidad (el solape no lo empuja); esquema aditivo
sin migración. **v10**: `ruta_indice` + `seguir_ruta`
por entidad (waypoint vigente del camino); esquema aditivo sin
migración. **v11**: `colision` en las plantillas de
proyectil (`todo` · `solo_objetivo` · `ninguna`); el estado de un
proyectil en vuelo viaja como se disparó. Esquema aditivo sin
migración. **v12**: `contenedores` por entidad
(bolsas nombradas; esquema aditivo). **v13**: `bando` por
entidad y `stocks_def`/`stocks` por bando; esquema aditivo. **v14**: `camino`/`camino_indice` por entidad (pathfinding); esquema
aditivo. **v15**: `produccion` por entidad (cola de
producción); esquema aditivo. **v16**: `recoleccion` por
entidad (fase nodo/depósito); esquema aditivo. **v17**:
`revision` de agencia en el sobre; al cargar se re-ancla la foto para
que la recarga no cuente como mutación; esquema aditivo.
**v18**: `fin` (el primer fin observado) viaja en el sobre — una partida
ganada no se reescribe al recargar; esquema aditivo. **v19**:
`noticias`/`seq_noticias` (el `log`); esquema aditivo. **v20**:
`fric` en las plantillas de proyectil (inercia compartida con el
cuerpo); esquema aditivo. **v21**: `memoria` por entidad
(`objetivo`/`amenaza`/`casa`); el `perseguir_lock` de v≤20 se migra a
`memoria.objetivo` y la casa cae a la posición guardada. **v22**:
`memoria.intencion`; aditivo. **v23**: `hp_max` por entidad
(tope de `heal`/`curar`; en viejos saves se rehidrata del def); aditivo.
**v24**: `ataque` por torreta (instantáneo/proyectil); el
`disparar` de v≤23 se migra al cargar/rehidrata del manifiesto; aditivo.
**v25**: `al_expirar` en las plantillas de proyectil
(radio/daño al agotar TTL); aditivo. **v26**: `cuando` en la
torreta (guarda de fuego). **v27**: `auto` en la torreta (fuego
automático conmutable); aditivo. **v28**: `casillas` sparse con
override de tile y vars de celda; el `.map.bin` sigue siendo estático.
`tile` se omite cuando no hay override y `tile:null` es rechazo duro (el
schema solo admite entero u omisión). **v29**: `drops` sparse por
celda (`{x, y, items: [{item, count}]}`); las entidades ya no llevan
`es_drop` (los saves v28 con `es_drop:true` migran al mapa al cargar y la
entidad se retira del censo). **v30**: `origen`
(`{contenedor, item}`) en las torretas de arma; ausente = torreta base.
**v31**: `casillas` gana `entrada` (índice de estrato de la
pila; 0 = fondo); `entrada` ausente en v≤30 se migra a la cima. Cada
entrada tiene su ficha y sus contadores; `set_tile`/`al_cero` de la cima
siguen mandando en `SOLIDO`, y una entrada inferior no espera a que la
celda se desocupe. **v32**: `al_impactar` en las plantillas de
proyectil y `celdas` dentro de los payloads de área (`al_expirar` y
`AtaqueDef.area`); ambos opcionales y aditivos. **v33**: `carga`
por torreta; aditivo. **v34**: `canal` de daño en vuelo y
plantillas; aditivo. **v35**: `cuenta_regresiva`/`al_cero_entidad` en
`varDef`; aditivo. **v36**: mueren `produccion`/`recoleccion`
(los saves viejos cargan ignorando esos campos) y las plantillas suman
la rampa `vel_inicial`/`acel`; aditivo. **v37**: `falloff` en
áreas guardadas; aditivo. **v38**: `dominios_ataque` compilada
en ataques/áreas; aditivo. **v39**: la máscara viaja en
proyectiles en vuelo; aditivo. **v40**: `fsm_ticks`; aditivo.
**v41**: `gen_acum`; aditivo. **v42**: `spawn_al_morir`;
aditivo. **v43**: `al_morir_proyectiles`; aditivo. **v44**:
`escudo`/`escudo_acum`; aditivo. **v45–v49**: campos verticales de entidad, camino, drops,
proyectiles y plantillas; retirados en v69 (los saves viejos con esos
campos cargan aplanados a 2D). **v53–v55**: `manifiesto_hash`,
transporte y rumbo manual; aditivos. **v56–v67**: filtros de bando,
`lock_origen`/`designacion`, `origen` de proyectil, `descanso`,
`efectos`/política aliada en el ataque, `cuesta_item`,
`traspasable`/`campo`, `colision_proyectiles`/`sin_blanco`/`sin_efectos`,
`bloqueo_ejes` y `bando_dueño` del tirador; todos aditivos con defaults al
leer saves viejos (detalle completo en `motor-reloj/src/save.rs` y en
`docs/schemas/mvsr-save.schema.json`).
**v68**: sale el orden HUD del escritor; aditivo al leer saves viejos.
**v69**: se retiran los campos verticales (entidad, camino, drops,
proyectiles y plantillas); los saves viejos con esos campos cargan
aplanados a 2D y conservan `casillas.entrada` de la pila.
**v70**: `politica_blanco` reemplaza los flags sueltos de bando en
ataques, áreas y proyectiles en vuelo; los saves ≤69 migran al cargar
(ataque de apoyo → `aliados`, fuego amigo → `todos`, sin flag →
`hostiles`; el override del área conserva su valor booleano). Los
proyectiles en vuelo ganan `efectos` (copia de la plantilla al nacer) y
el `EfectoDef` canónico gana `inmediato`.
**v71** (2026-12-29): `engendra` y `sin_los` en el ataque guardado por
torreta (aditivos; ausentes en v≤70 = no engendra / sin bypass de LOS;
al cargar sobre manifiesto se rehidratan de la def fresca) y
`radio_sin_los` en los selectores `perseguir`/`objetivo` guardados
(aditivo; ausente = sin detección sin LOS).
**v72** (2026-12-30): `concentrar_fuego` por entidad (aditivo; ausente
en v≤71 = false, las torretas hermanas se reparten las presas).
**v73** (2026-12-30): `rebotes_restantes` por proyectil en vuelo
(aditivo; ausente en v≤72 = 0, sin rebotes; es el contador que consume
el rebote en muro y que la granada temporizada agota antes de esperar el
TTL).
**v74** (2026-12-30): `empuje_blanco` en proyectiles en vuelo
(`ProyectilGuardado.empuje_blanco`), en el ataque guardado por torreta
(`AtaqueDef.empuje_blanco` y `ImpactoArea.empuje_blanco`) y en
plantillas legacy de lectura (aditivo; ausente en v≤73 = 0, sin
empuje). Al cargar sobre un manifiesto, el ataque y su área se
rehidratan de la def fresca.
**v75** (2026-12-30): `detona_al_impactar` en proyectiles en vuelo
(`ProyectilGuardado.detona_al_impactar`, copia de
`al_expirar.detona_al_impactar` al nacer) y en `al_expirar` de
plantillas legacy de lectura (aditivo; ausente en v≤74 = false, sin
detonación al impacto).
**v76** (2026-12-30): `predecir` en torretas guardadas
(`TorretaGuardada.predecir`, opt-in de apuntado predictivo exacto;
aditivo; ausente en v≤75 = false, conserva la predicción lineal
histórica; al cargar sobre manifiesto se rehidrata de la def).
**v77** (2026-12-31): `intencion: mantener` en `memoria.intencion`
(`de`, `min`, `max`, `retrocede`; aditivo; ausente en v≤76 = sin
intención mantener, el agente sigue con `quieto`/`perseguir`/`huir`/
`volver` como antes; el campo opcional `retrocede` ausente = false).
`cargar()` acepta 1–77 (con defaults; lo no declarado es inmortal/
radio 409/no anclado/sin camino/`colision: todo`/sin empuje/sin
detonación al impacto/sin apuntado predictivo exacto/sin intención
mantener); cualquier otra versión es error duro — nada migra en
silencio.

