//! El modelo de datos del contenido (eventos.json / triggers): los
//! enums que el autor escribe y que los motores evalúan (`Ruta A`).
//! La evaluación vive en cada motor; aquí no hay un solo tipo de simulación.

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::def::{Blanco, RutaSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Dueno {
    Foco,
    Jugador,
}


/// Dueño de un contador: sin `scope` es el alcance mundo (la var global);
/// con `scope` el contador pertenece a un bando (un stock declarado) o a la
/// propia entidad (`"propio"`, que vale donde hay actor: una reacción o
/// una regla de evento, cuyo actor es el sujeto del hecho). Se escribe
/// como objeto con una sola clave:
/// `{"bando": "horda"}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Bando(String),
    Propio,
}

/// Donde la geometría repetida se escribe una vez por mapa y se
/// referencia por nombre: inline `[x, y, w, h]` vale hoy y para siempre;
/// el nombre se resuelve al cargar contra `zonas` del sidecar del mapa.
/// Sin anidación (una zona es un rect) y sin sustantivo nuevo: es un
/// valor del campo `area`, no un tipo de condición.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Area {
    Rect([i32; 4]),
    Zona(String),
}

/// Sustituye `Zona(nombre)` por el rect declarado en `zonas` del sidecar;
/// un nombre inexistente es error duro de carga, nunca un (0,0) silencioso
/// (la misma regla que `distance`/`count.radius` sin origen).
pub fn resolver_area(area: &Area, zonas: &std::collections::HashMap<String, [i32; 4]>) -> anyhow::Result<Area> {
    match area {
        Area::Rect(r) => Ok(Area::Rect(*r)),
        Area::Zona(nombre) => zonas
            .get(nombre)
            .map(|rect| Area::Rect(*rect))
            .with_context(|| format!("zona '{nombre}' no declarada en 'zonas' del mapa")),
    }
}

impl Condition {
    /// Sustituye las zonas de esta condición por los rects del mapa; se
    /// llama al cargar el nivel (el mob vive en el mismo sidecar).
    pub fn resolver_area(&mut self, zonas: &std::collections::HashMap<String, [i32; 4]>) -> anyhow::Result<()> {
        match self {
            Condition::Count { area: Some(area), .. } => {
                *area = resolver_area(area, zonas)?;
                Ok(())
            }
            Condition::All { list } | Condition::Any { list } => {
                for cond in list {
                    cond.resolver_area(zonas)?;
                }
                Ok(())
            }
            Condition::Not { inner } => inner.resolver_area(zonas),
            _ => Ok(()),
        }
    }
}

impl GameAction {
    pub fn resolver_area(&mut self, zonas: &std::collections::HashMap<String, [i32; 4]>) -> anyhow::Result<()> {
        match self {
            GameAction::SpawnEntity { area, route, .. } => {
                if let Some(area) = area {
                    *area = resolver_area(area, zonas)?;
                }
                if let Some(route) = route {
                    route.resolver_area(zonas)?;
                }
                Ok(())
            }
            GameAction::Convert { route, .. } => {
                if let Some(route) = route {
                    route.resolver_area(zonas)?;
                }
                Ok(())
            }
            GameAction::RemoveEntity {
                x,
                y,
                item,
                mob,
                bando,
                area,
            } => {
                // Forma legado exigía x,y obligatorios; se generalizó a
                // selectores conjuntivos (fila 31 Bloque G). Las reglas se
                // comprueban aquí —se invoca al cargar el nivel, con el
                // contexto del mapa— para que el contenido equivocado sea
                // error duro de carga, no una trampa de runtime.
                if x.is_some() != y.is_some() {
                    anyhow::bail!("remove_entity: 'x' e 'y' van juntos — declara los dos o ninguno (la otra forma es 'area')");
                }
                if (x.is_some() || y.is_some()) && area.is_some() {
                    anyhow::bail!("remove_entity: 'x'/'y' y 'area' son excluyentes — elige una");
                }
                let keys = [item.is_some(), mob.is_some()]
                    .into_iter()
                    .filter(|activo| *activo)
                    .count();
                if keys > 1 {
                    anyhow::bail!("remove_entity: declara a lo sumo una key ('item' o 'mob')");
                }
                let ninguno = x.is_none()
                    && area.is_none()
                    && keys == 0
                    && bando.is_none();
                if ninguno {
                    anyhow::bail!("remove_entity: declara al menos 'x'+'y', 'area' o un filtro ('item'|'mob'|'faction')");
                }
                if let Some(area) = area {
                    *area = resolver_area(area, zonas)?;
                }
                Ok(())
            }
            GameAction::If {
                cond,
                then,
                otherwise,
            } => {
                cond.resolver_area(zonas)?;
                for action in then {
                    action.resolver_area(zonas)?;
                }
                for action in otherwise {
                    action.resolver_area(zonas)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LugarSpawn {
    #[serde(rename = "edge")]
    Borde,
    #[serde(rename = "unseen")]
    Ciego,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OrdenSpawn {
    #[default]
    #[serde(rename = "sweep")]
    Barrido,
    #[serde(rename = "random")]
    Azar,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Tono {    #[default]
    #[serde(rename = "info")]
    Info,
    #[serde(rename = "bien")]
    Bien,
    #[serde(rename = "mal")]
    Mal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Noticia {
    pub texto: String,
    pub tono: Tono,
    pub bando: Option<String>,
    pub x: i32,
    pub y: i32,
}

/// Una noticia con su secuencia. La secuencia se asigna solo a lo que el
/// jugador puede ver: es la identidad del evento para `log {desde}`, y
/// una noticia invisible no debe gastar un número.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntradaBitacora {
    pub seq: u64,
    pub noticia: Noticia,
}

/// Las acciones del motor. Los ids de sesión (el destinatario de una
/// orden) no son vocabulario del autor: los fija el cliente al publicar
/// y no viajan por serde, así que el contenido no puede nombrarlos.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum GameAction {
    #[serde(rename = "mover")]
    Mover {
        dx: i32,
        dy: i32,
    },
    #[serde(rename = "atacar")]
    Atacar {
        x: i32,
        y: i32,
    },
    /// La interacción de la celda: lo que el humano hace con `E` frente a
    /// ella (hablar, abrir el contenedor de un mob, disparar un trigger).
    /// Sin esto el agente no tiene forma de abrir un diálogo: `nav:` es
    /// vista y el ejecutor no la corre.
    #[serde(rename = "interactuar")]
    Interactuar {
        x: i32,
        y: i32,
    },
    /// El actor camina solo hacia una celda. Es la generalización de
    /// `GameAction::IrA`: el rumbo y los pasos son de la política del actor.
    #[serde(rename = "ir_a")]
    IrA {
        x: i32,
        y: i32,
    },
    /// El actor sigue a un blanco (jugador, mob o bando).
    #[serde(rename = "seguir")]
    Seguir {
        /// El blanco del contenido. Vacío cuando el objetivo lo congeló
        /// el catálogo: la entidad a la que se sigue va en `destinatario`.
        blanco: Option<Blanco>,
        /// La entidad a la que se sigue, congelada al publicar la oferta.
        /// No viaja por serde: lo fija el catálogo, no el autor.
        #[serde(skip)]
        destinatario: Option<crate::EntityId>,
    },
    /// El actor huye de una celda durante un número de ticks.
    #[serde(rename = "huir")]
    Huir {
        x: i32,
        y: i32,
        durante: u32,
    },
    /// El actor se coloca en una celda libre del anillo del blanco.
    #[serde(rename = "reubicar")]
    Reubicar {
        blanco: Blanco,
    },
    #[serde(rename = "pasar")]
    Pasar,
    Message {
        text: String,
        #[serde(default)]
        tono: Option<Tono>,
    },
    Sfx {
        id: String,
    },
    SetFlag {
        flag: String,
    },
    ClearFlag {
        flag: String,
    },
    SetVar {
        var: String,
        value: i32,
        #[serde(default)]
        scope: Option<Scope>,
    },
    AddVar {
        var: String,
        value: i32,
        #[serde(default)]
        scope: Option<Scope>,
    },
    ClearVar {
        var: String,
        #[serde(default)]
        scope: Option<Scope>,
    },
    GiveItem {
        item: String,
        #[serde(default)]
        count: u32,
        #[serde(default)]
        a: Option<String>,
    },
    Heal {
        amount: u32,
    },
    #[serde(rename = "damage")]
    Dano {
        #[serde(rename = "amount")]
        cantidad: u32,
        /// Canal del daño; ausente = neutro.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        canal: Option<String>,
    },
    #[serde(rename = "effect")]
    Efecto {
        id: String,
        #[serde(default = "un_tick_accion")]
        ticks: Option<u32>,
        #[serde(default = "mult_base_efecto", rename = "step_mult")]
        mult_pasos: u32,
        #[serde(default, rename = "sight_bonus")]
        suma_vision: i32,
        #[serde(default, rename = "on_tick")]
        al_latir: Vec<GameAction>,
        #[serde(default, rename = "atk_bonus")]
        atk_bonus: i32,
        #[serde(default, rename = "def_bonus")]
        def_bonus: i32,
        #[serde(default, rename = "max_hp_bonus")]
        max_hp_bonus: i32,
        #[serde(default, rename = "capacidad_extra")]
        capacidad_extra: i32,
        #[serde(default, rename = "group")]
        grupo: Option<String>,
        #[serde(default, rename = "group_cap")]
        grupo_tope: Option<u32>,
    },
    #[serde(rename = "clear_effect")]
    LimpiarEfecto {
        #[serde(default)]
        id: Option<String>,
        #[serde(default, rename = "group")]
        grupo: Option<String>,
    },
    TakeItem {
        item: String,
        #[serde(default)]
        count: u32,
        #[serde(default)]
        de: Option<String>,
        #[serde(default)]
        a: Option<String>,
    },
    Equip {
        item: String,
    },
    Unequip {
        slot: String,
    },
    Usar {
        item: String,
        /// El objetivo que la oferta congeló al publicar. El ejecutor no
        /// vuelve a leer el cursor del cliente: si falta, un ítem de zona
        /// no tiene a dónde disparar.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        objetivo: Option<(i32, i32)>,
    },
    Take {
        item: String,
        #[serde(default = "uno")]
        cantidad: u32,
        #[serde(default)]
        de: Option<Dueno>,
        #[serde(default)]
        en: Option<String>,
        /// El contenedor resuelto al publicar. Sin esto el ejecutor
        /// resolvía `foco` leyendo la puntería del cliente.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origen: Option<crate::EntityId>,
    },
    TakeAll {
        #[serde(default)]
        de: Option<Dueno>,
        #[serde(default)]
        en: Option<String>,
        /// Ver `Take::origen`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origen: Option<crate::EntityId>,
    },
    /// Castigo/descarte: el actor pierde TODO lo del contenedor
    /// principal salvo las claves de `excepto` — lo de adentro se
    /// pierde, no baja al suelo (los drops son otra deuda). Existe
    /// para el pipeline de muerte (M65), no como oferta.
    #[serde(rename = "lose_all")]
    LoseAll {
        #[serde(default)]
        excepto: Vec<String>,
    },
    /// Vuelca la mochila del actor en un contenedor. El id destino
    /// se congela al publicar la oferta; no lo escribas a mano.
    Depositar {
        en: crate::EntityId,
    },
    #[serde(rename = "order_move")]
    OrdenMover {
        x: i32,
        y: i32,
        #[serde(skip)]
        destinatario: Option<crate::EntityId>,
    },
    #[serde(rename = "order_here")]
    OrdenAqui {
        x: i32,
        y: i32,
        #[serde(skip)]
        destinatario: Option<crate::EntityId>,
    },
    #[serde(rename = "order_follow")]
    OrdenSeguir {
        #[serde(skip)]
        destinatario: Option<crate::EntityId>,
    },
    #[serde(rename = "order_stay")]
    OrdenQuieto {
        #[serde(skip)]
        destinatario: Option<crate::EntityId>,
    },
    #[serde(rename = "order_free")]
    OrdenLibre {
        #[serde(skip)]
        destinatario: Option<crate::EntityId>,
    },
    #[serde(rename = "order_aggressive")]
    OrdenAgresivo {
        #[serde(skip)]
        destinatario: Option<crate::EntityId>,
    },
    Craft {
        #[serde(default)]
        consume: std::collections::HashMap<String, u32>,
        #[serde(default)]
        produce: std::collections::HashMap<String, u32>,
        #[serde(default)]
        de: Option<String>,
        #[serde(default)]
        a: Option<String>,
    },
    Trade {
        #[serde(default)]
        give: std::collections::HashMap<String, u32>,
        #[serde(default)]
        take: std::collections::HashMap<String, u32>,
    },
    Teleport {
        map: String,
        #[serde(default)]
        spawn: Option<String>,
    },
    OpenDialogue {
        dialogue: String,
    },
    /// Elegir una opción del diálogo abierto. Es agencia de sesión: el
    /// nodo vive en el `Game` (no en el `Mundo`), así que el ejecutor la
    /// intercepta antes de tocar la simulación.
    #[serde(rename = "elegir_dialogo")]
    ElegirDialogo {
        arbol: String,
        nodo: String,
        opcion: String,
    },
    /// Elegir una opción del tile declarado `offers` (M67). Es agencia de
    /// sesión igual que `ElegirDialogo`: la ruta de ofertas vive en el
    /// `Game`, no en el `Mundo`, y el ejecutor la intercepta antes de
    /// tocar la simulación.
    #[serde(rename = "elegir_celda")]
    ElegirCelda {
        x: i32,
        y: i32,
        /// Índice de contenido en `offers` del tile.
        opcion: usize,
    },
    Velocidad {
        #[serde(default = "uno")]
        mult: u32,
        #[serde(default)]
        paso: i32,
    },
    Pausa {
        activa: bool,
    },
    RemoveEntity {
        /// Forma legado: celda exacta. Excluyente con `area`.
        #[serde(default)]
        x: Option<i32>,
        #[serde(default)]
        y: Option<i32>,
        #[serde(default)]
        item: Option<String>,
        #[serde(default)]
        mob: Option<String>,
        /// Bando *actual* del actor (no la declaración del def); mismo
        /// nombre de clave que `set_faction` en el JSON. Util para limpiar
        /// hordas al alba o escoltas que vuelcan.
        #[serde(default, rename = "faction", alias = "bando")]
        bando: Option<String>,
        /// Elimina solo lo que cae dentro (AND con los filtros).
        #[serde(default)]
        area: Option<Area>,
    },
    #[serde(rename = "affect_area")]
    AfectarZona {
        #[serde(default)]
        dx: i32,
        #[serde(default)]
        dy: i32,
        #[serde(rename = "radius")]
        radio: u32,
        #[serde(default, rename = "effects")]
        efectos: Vec<EfectoZona>,
    },
    SpawnEntity {
        #[serde(default)]
        item: Option<String>,
        #[serde(default)]
        mob: Option<String>,
        #[serde(default)]
        at: Option<Lugar>,
        #[serde(default, rename = "where")]
        donde: Option<LugarSpawn>,
        #[serde(default)]
        area: Option<Area>,
        #[serde(default)]
        count: Option<u32>,
        #[serde(default)]
        order: OrdenSpawn,
        /// Ruta de la entidad que nace. La ruta se declara donde nace la
        /// entidad: aquí o en su placement (`entities[]`).
        #[serde(default)]
        route: Option<RutaSpec>,
    },
    #[serde(rename = "set_faction")]
    SetBando {
        x: i32,
        y: i32,
        #[serde(rename = "faction", alias = "bando")]
        bando: String,
    },
    Convert {
        x: i32,
        y: i32,
        mob: String,
        /// Ruta de la forma nueva. La ruta se declara donde nace la entidad:
        /// aquí, en `spawn_entity` o en el placement (`entities[]`).
        #[serde(default)]
        route: Option<RutaSpec>,
    },
    SetTile {
        x: i32,
        y: i32,
        tile: char,
    },
    #[serde(rename = "var_celdas")]
    VarCeldas {
        var: String,
        #[serde(default)]
        reset: bool,
        #[serde(default)]
        set: Option<i32>,
        #[serde(default)]
        add: Option<i32>,
        #[serde(default)]
        gte: Option<i32>,
        #[serde(default)]
        lte: Option<i32>,
        #[serde(default)]
        si_tile: Option<char>,
        #[serde(default)]
        tile: Option<char>,
        /// Dónde se escriben los contadores: una celda literal `[x,y]`,
        /// un ancla (`{"marker":"A"}`, `{"mob":"rata"}`, `{"self": true}`),
        /// o sin `at`/`marker` itera el registro sparse completo (nunca
        /// el mapa). `{"self": true}` exige una celda de origen en la
        /// acción: la que abrió la oferta, la del trigger con `at`, o
        /// la del actor que evalúa una reacción.
        #[serde(default)]
        at: Option<Lugar>,
        #[serde(default)]
        marker: Option<char>,
    },
    If {
        cond: Condition,
        #[serde(default)]
        then: Vec<GameAction>,
        #[serde(rename = "else", default)]
        otherwise: Vec<GameAction>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "effect", rename_all = "snake_case")]
pub enum EfectoZona {
    #[serde(rename = "damage")]
    Dano {
        #[serde(rename = "amount")]
        cantidad: u32,
        /// Canal del daño; ausente = neutro.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        canal: Option<String>,
    },
    #[serde(rename = "stimulus")]
    Estimulo {
        #[serde(default = "default_estimulo", rename = "stimulus")]
        estimulo: String,
    },
    #[serde(rename = "set_tile")]
    PonerTile {
        #[serde(rename = "tile")]
        tile: char,
    },
}

pub const ESTIMULO_RUIDO: &str = "ruido";

fn default_estimulo() -> String {
    ESTIMULO_RUIDO.to_string()
}

/// Lugar con nombre: el ancla de una condición. Se resuelve en absoluto
/// (sin observador): el sitio, no la identidad.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ancla {
    /// La entidad con esa clave de mob (la primera en orden de entidad).
    Mob(String),
    /// La celda del marcador pintado en el mapa (A-Z o @).
    Marker(String),
    /// La zona con nombre declarada en el sidecar del mapa que esté en
    /// juego (`zonas: {nombre: [x,y,w,h]}`). No es un punto: es un rect.
    Zona(String),
    /// La casa del mob que evalúa (su `home`, la celda de nacimiento).
    /// Único con observador: en reacciones de mob se resuelve al `home`
    /// de esa instancia; fuera de reacciones no es un lugar y el cargador
    /// lo rechaza. La clave exige `true` para que el par `home`/`marker`
    /// se lea igual: {"home": true} / {"marker": "A"}.
    Home(bool),
    /// La celda que abrió la interacción (o la celda del trigger de la
    /// acción, o la celda del actor que evalúa una reacción). Contexto
    /// fijo: sin origen, no es un lugar y no resuelve. La clave exige
    /// `true` como `home`: {"self": true}.
    #[serde(rename = "self")]
    EnSi(bool),
}

/// Dónde nace una entidad: la celda exacta de siempre o un ancla (lugar
/// con nombre). Se acepta el punto para no romper lo escrito.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Lugar {
    Celda((i32, i32)),
    Ancla(Ancla),
}

/// Suceso del mundo que puede disparar acciones declaradas. MVS-R
/// evalúa `fin_ruta`, `dano`, `muerte`, `aparicion` y `disparo`;
/// implementa y los rechaza como capability no soportada si aparecen
/// en su contenido. Son hechos del motor, no ficción: el `dano` lleva
/// víctima/agresor/cantidad en el bus interno; la regla global solo
/// necesita el tipo.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "evento", rename_all = "snake_case")]
pub enum Evento {
    FinRuta,
    Dano,
    Muerte,
    Aparicion,
    /// Una torreta (o un cuerpo sin torretas) acaba de disparar; el
    /// actor del hecho es el tirador. El bloom de un arma vive aquí:
    /// `add_var` con `scope: "propio"` suma calor a la entidad que
    /// disparó.
    Disparo,
}

/// Una regla de contenido: cuando ocurre el suceso, ejecuta acciones.
/// El descriptor es compartido; cada motor decide qué eventos/acciones
/// sabe evaluar y falla al cargar lo que no.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ReglaEvento {
    pub cuando: Evento,
    #[serde(default)]
    pub hacer: Vec<GameAction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "cond", rename_all = "snake_case")]
pub enum Condition {
    Flag {
        flag: String,
    },
    HasItem {
        item: String,
        #[serde(default = "uno")]
        count: u32,
    },
    #[serde(rename = "brings")]
    Trae {
        #[serde(rename = "in")]
        en: String,
        #[serde(default)]
        item: Option<String>,
        #[serde(default)]
        slot: Option<String>,
        #[serde(default = "uno")]
        count: u32,
    },
    Var {
        var: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gte: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lte: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<Scope>,
    },
    Count {
        #[serde(default)]
        mob: Option<String>,
        #[serde(default, rename = "faction", alias = "bando")]
        bando: Option<String>,
        #[serde(default)]
        gte: Option<i32>,
        #[serde(default)]
        lte: Option<i32>,
        #[serde(default)]
        radius: Option<u32>,
        #[serde(default)]
        area: Option<Area>,
        /// Ancla: el radio se mide desde ese lugar, no desde quien evalúa.
        #[serde(default)]
        de: Option<Ancla>,
        /// Bisectriz: cuenta lo que está más cerca de este lugar que del otro.
        #[serde(default)]
        mas_cerca_de: Option<Ancla>,
        /// La otra punta de la bisectriz (con `mas_cerca_de`, van juntos).
        #[serde(default)]
        que_de: Option<Ancla>,
    },
    Distance {
        #[serde(rename = "target")]
        blanco: Blanco,
        #[serde(default)]
        gte: Option<i32>,
        #[serde(default)]
        lte: Option<i32>,
        /// Ancla: la distancia se mide desde ese lugar, no desde quien evalúa.
        #[serde(default)]
        de: Option<Ancla>,
    },
    Random {
        chance: u8,
    },
    TimeBetween {
        start: u64,
        end: u64,
        // La clave del contrato es `ciclo` (schema y FORMATO-DATOS); `cycle`
        // sobrevive como alias porque dos labs lo escribieron así y sin él
        // caerían al default 0 en silencio, que es justo el bug que esto cierra.
        #[serde(default, alias = "cycle")]
        ciclo: u64,
    },
    All {
        list: Vec<Condition>,
    },
    Any {
        list: Vec<Condition>,
    },
    Not {
        inner: Box<Condition>,
    },
}

fn un_tick_accion() -> Option<u32> {
    Some(1)
}

fn mult_base_efecto() -> u32 {
    1
}

fn uno() -> u32 {
    1
}

pub fn distancia_rect_punto(rect: [i32; 4], x: i32, y: i32) -> i32 {
    let [rx, ry, w, h] = rect;
    let x2 = rx + w - 1;
    let y2 = ry + h - 1;
    let dx = (rx - x).max(0).max(x - x2);
    let dy = (ry - y).max(0).max(y - y2);
    dx + dy
}

/// La celda del rect más cercana a (x, y): el `go_to` a una zona apunta
/// por donde la entidad puede reingresar (o la que ya ocupa, dentro).
pub fn celda_mas_cerca(rect: [i32; 4], x: i32, y: i32) -> (i32, i32) {
    let [rx, ry, w, h] = rect;
    (x.clamp(rx, rx + w - 1), y.clamp(ry, ry + h - 1))
}


#[cfg_attr(not(test), allow(dead_code))]
/// Acción que necesita una celda para resolverse (no vale en un `on_cada`
/// global). `on_kill` y `on_enter` siempre tienen una celda en runtime.
pub fn accion_requiere_origen(action: &GameAction) -> Option<&'static str> {
    match action {
        GameAction::AfectarZona { .. } => Some("affect_area"),
        GameAction::If {
            cond,
            then,
            otherwise,
        } => condicion_requiere_origen(cond)
            .or_else(|| then.iter().find_map(accion_requiere_origen))
            .or_else(|| otherwise.iter().find_map(accion_requiere_origen)),
        _ => None,
    }
}

/// Condición que necesita una celda para resolverse (radio o distancia).
pub fn condicion_requiere_origen(condition: &Condition) -> Option<&'static str> {
    match condition {
        Condition::Distance { de, .. } => {
            if de.is_none() { Some("distance") } else { None }
        }
        Condition::Count {
            radius: Some(_),
            de: None,
            mas_cerca_de: None,
            ..
        } => Some("count.radius"),
        Condition::All { list } | Condition::Any { list } => {
            list.iter().find_map(condicion_requiere_origen)
        }
        Condition::Not { inner } => condicion_requiere_origen(inner),
        _ => None,
    }
}

pub enum Ref<'a> {
    Item(&'a str),
    Dialogue(&'a str),
    Map(&'a str),
    Mob(&'a str),
    Tile(char),
    Sonido(&'a str),
}

impl Condition {
    pub fn references(&self) -> Vec<Ref<'_>> {
        let mut refs = Vec::new();
        collect_cond_refs(self, &mut refs);
        refs
    }

    /// Forma de la condición: campos que se excluyen y rects bien escritos.
    /// Una forma mal escrita no debe contar 0 en silencio.
    pub fn validar_forma(&self, ancho: i32, alto: i32, zonas: &std::collections::HashMap<String, [i32; 4]>) -> Result<(), String> {
        match self {
            Condition::Count {
                radius,
                area,
                de,
                mas_cerca_de,
                que_de,
                ..
            } => {
                if radius.is_some() && area.is_some() {
                    return Err("count: 'radius' y 'area' son excluyentes".into());
                }
                if de.is_some() && area.is_some() {
                    return Err("count: 'de' y 'area' son excluyentes".into());
                }
                if let Some(Ancla::Zona(_)) = &de {
                    return Err("count.de: una zona no tiene punto; para censo dentro de una zona usa 'area: {\"zona\": \"nombre\"}'".into());
                }
                if de.is_some() && radius.is_none() {
                    return Err("count: 'de' exige 'radius'".into());
                }
                if mas_cerca_de.is_some() != que_de.is_some() {
                    return Err("count: 'mas_cerca_de' y 'que_de' van juntos".into());
                }
                if mas_cerca_de.is_some() {
                    if radius.is_some() || area.is_some() || de.is_some() {
                        return Err(
                            "count: 'mas_cerca_de'/'que_de' son excluyentes con 'radius', 'area' y 'de'"
                                .into(),
                        );
                    }
                    if mas_cerca_de == que_de {
                        return Err(
                            "count: 'mas_cerca_de' y 'que_de' no pueden ser el mismo ancla".into(),
                        );
                    }
                }
                if let Some(Area::Rect([x, y, w, h])) = area {
                    if *w < 1 || *h < 1 {
                        return Err("count.area: ancho y alto deben ser >= 1".into());
                    }
                    let (x, y, w, h) = (*x as i64, *y as i64, *w as i64, *h as i64);
                    if x < 0
                        || y < 0
                        || x + w > ancho as i64
                        || y + h > alto as i64
                    {
                        return Err(format!(
                            "count.area [{x},{y},{w},{h}] fuera del mapa {ancho}x{alto}"
                        ));
                    }
                } else if let Some(Area::Zona(nombre)) = area {
                    if !zonas.contains_key(nombre) {
                        return Err(format!("count.area: zona '{nombre}' no declarada en 'zonas' del mapa"));
                    }
                }
                Ok(())
            }
            Condition::Distance { blanco, de, .. } => {
                if de
                    .as_ref()
                    .is_some_and(|ancla| mismo_lugar(blanco, ancla))
                {
                    return Err("distance: 'de' y 'target' no pueden ser el mismo ancla".into());
                }
                Ok(())
            }
            Condition::All { list } | Condition::Any { list } => {
                for cond in list {
                    cond.validar_forma(ancho, alto, zonas)?;
                }
                Ok(())
            }
            Condition::Not { inner } => inner.validar_forma(ancho, alto, zonas),
            _ => Ok(()),
        }
    }

    /// Anclas que nombra la condición (para auditarlas contra el mapa).
    pub fn anclas(&self) -> Vec<&Ancla> {
        let mut out = Vec::new();
        match self {
            Condition::Count { de: Some(ancla), .. }
            | Condition::Distance { de: Some(ancla), .. } => out.push(ancla),
            Condition::Count {
                mas_cerca_de: Some(una),
                que_de: Some(otra),
                ..
            } => {
                out.push(una);
                out.push(otra);
            }
            Condition::All { list } | Condition::Any { list } => {
                for cond in list {
                    out.extend(cond.anclas());
                }
            }
            Condition::Not { inner } => out.extend(inner.anclas()),
            _ => {}
        }
        out
    }
}

/// ¿El blanco y el ancla apuntan al mismo lugar? Medir un lugar contra sí
/// mismo siempre da 0: es un error de forma, no una distancia.
pub fn mismo_lugar(blanco: &Blanco, ancla: &Ancla) -> bool {
    match (blanco, ancla) {
        (Blanco::Mob(clave), Ancla::Mob(otra)) => clave == otra,
        _ => false,
    }
}

impl GameAction {
    /// El objetivo congelado en la oferta entra a la acción: el verbo lo
    /// consume sin volver a mirar el cursor del cliente.
    pub fn con_objetivo(mut self, x: i32, y: i32) -> Self {
        if let GameAction::Usar { objetivo, .. } = &mut self {
            *objetivo = Some((x, y));
        }
        self
    }

    /// A quién se ordena. Sin destinatario, la orden es del adaptador de
    /// contenido: lo resuelve el foco del cliente (`companero_en_foco`).
    ///
    /// El campo no viaja por serde: lo fija el cliente (el catálogo al
    /// publicar), no el autor. Plumbing: no se publica en `args`.
    pub fn destinatario(&self) -> Option<crate::EntityId> {
        match self {
            GameAction::OrdenMover { destinatario, .. }
            | GameAction::OrdenAqui { destinatario, .. }
            | GameAction::OrdenSeguir { destinatario }
            | GameAction::OrdenQuieto { destinatario }
            | GameAction::OrdenLibre { destinatario }
            | GameAction::OrdenAgresivo { destinatario } => *destinatario,
            GameAction::Seguir { destinatario, .. } => *destinatario,
            _ => None,
        }
    }

    /// La orden con su destinatario: lo congela el catálogo al publicar
    /// (o lo deja vacío si no hay a quién ordenar), para que el ejecutor
    /// no vuelva a preguntar al cliente.
    pub fn con_destinatario(
        mut self,
        id: Option<crate::EntityId>,
    ) -> Self {
        match &mut self {
            GameAction::OrdenMover { destinatario, .. }
            | GameAction::OrdenAqui { destinatario, .. }
            | GameAction::OrdenSeguir { destinatario }
            | GameAction::OrdenQuieto { destinatario }
            | GameAction::OrdenLibre { destinatario }
            | GameAction::OrdenAgresivo { destinatario } => *destinatario = id,
            GameAction::Seguir { destinatario, .. } => *destinatario = id,
            _ => {}
        }
        self
    }

    pub fn references(&self) -> Vec<Ref<'_>> {
        let mut refs = Vec::new();
        self.collect_refs(&mut refs);
        refs
    }

    /// Anclas que nombra la acción, incluidas las de acciones anidadas.
    pub fn anclas(&self) -> Vec<&Ancla> {
        let mut out = Vec::new();
        match self {
            GameAction::If {
                cond,
                then,
                otherwise,
            } => {
                out.extend(cond.anclas());
                for action in then.iter().chain(otherwise.iter()) {
                    out.extend(action.anclas());
                }
            }
            GameAction::Efecto { al_latir, .. } => {
                for action in al_latir {
                    out.extend(action.anclas());
                }
            }
            GameAction::SpawnEntity {
                at: Some(Lugar::Ancla(ancla)),
                ..
            }
            | GameAction::VarCeldas {
                at: Some(Lugar::Ancla(ancla)),
                ..
            } => out.push(ancla),
            _ => {}
        }
        out
    }

    pub fn validar_condiciones(&self, ancho: i32, alto: i32, zonas: &std::collections::HashMap<String, [i32; 4]>) -> Result<(), String> {
        match self {
            GameAction::If {
                cond,
                then,
                otherwise,
            } => {
                cond.validar_forma(ancho, alto, zonas)?;
                for action in then.iter().chain(otherwise) {
                    action.validar_condiciones(ancho, alto, zonas)?;
                }
                Ok(())
            }
            GameAction::SpawnEntity { area: Some(Area::Zona(nombre)), .. } => {
                if !zonas.contains_key(nombre) {
                    return Err(format!("spawn_entity.area: zona '{nombre}' no declarada en 'zonas' del mapa"));
                }
                Ok(())
            }
            GameAction::SpawnEntity {
                at: Some(crate::events::Lugar::Ancla(crate::events::Ancla::Zona(_))),
                ..
            } => Err("spawn_entity.at: una zona no tiene punto; usa 'area: {\"zona\": \"nombre\"}' para spawnear dentro".into()),
            _ => Ok(()),
        }
    }

    fn collect_refs<'a>(&'a self, refs: &mut Vec<Ref<'a>>) {
        match self {
            GameAction::Message { .. }
            | GameAction::Mover { .. }
            | GameAction::Atacar { .. }
            | GameAction::Interactuar { .. }
            | GameAction::Pasar
            | GameAction::SetFlag { .. }
            | GameAction::ClearFlag { .. }
            | GameAction::SetVar { .. }
            | GameAction::AddVar { .. }
            | GameAction::ClearVar { .. }
            | GameAction::Dano { .. }
            | GameAction::LimpiarEfecto { .. }
            | GameAction::RemoveEntity { .. }
            | GameAction::SetBando { .. }
            | GameAction::Unequip { .. }
            | GameAction::Heal { .. }
            | GameAction::Velocidad { .. }
            | GameAction::Pausa { .. }
            | GameAction::TakeAll { .. }
            | GameAction::LoseAll { .. }
            | GameAction::Depositar { .. }
            | GameAction::OrdenMover { .. }
            | GameAction::OrdenAqui { .. }
            | GameAction::OrdenSeguir { .. }
            | GameAction::OrdenQuieto { .. }
            | GameAction::OrdenLibre { .. }
            | GameAction::OrdenAgresivo { .. }
            | GameAction::IrA { .. }
            | GameAction::Huir { .. }
            | GameAction::AfectarZona { .. } => {}
            GameAction::Seguir { blanco: Some(blanco), .. }
            | GameAction::Reubicar { blanco } => {
                match blanco {
                    Blanco::Mob(mob) => refs.push(Ref::Mob(mob)),
                    Blanco::Item(item) => refs.push(Ref::Item(item)),
                    _ => {}
                }
            }
            GameAction::Seguir { blanco: None, .. } => {}
            GameAction::GiveItem { item, .. }
            | GameAction::Equip { item }
            | GameAction::Usar { item, .. }
            | GameAction::Take { item, .. } => {
                refs.push(Ref::Item(item));
            }
            GameAction::TakeItem { item, de, .. } => {
                refs.push(Ref::Item(item));
                if let Some(origen) = de {
                    refs.push(Ref::Mob(origen));
                }
            }
            GameAction::Sfx { id } => {
                refs.push(Ref::Sonido(id));
            }
            GameAction::Craft {
                consume,
                produce,
                de,
                a,
            } => {
                for item in consume.keys().chain(produce.keys()) {
                    refs.push(Ref::Item(item));
                }
                if let Some(origen) = de {
                    refs.push(Ref::Mob(origen));
                }
                if let Some(destino) = a {
                    refs.push(Ref::Mob(destino));
                }
            }
            GameAction::Trade { give, take } => {
                for item in give.keys().chain(take.keys()) {
                    refs.push(Ref::Item(item));
                }
            }
            GameAction::OpenDialogue { dialogue } => refs.push(Ref::Dialogue(dialogue)),
            GameAction::ElegirDialogo { arbol, .. } => refs.push(Ref::Dialogue(arbol)),
            GameAction::ElegirCelda { .. } => {}
            GameAction::Efecto { al_latir, .. } => {
                for action in al_latir {
                    action.collect_refs(refs);
                }
            }
            GameAction::Convert { mob, .. } => refs.push(Ref::Mob(mob)),
            GameAction::SetTile { tile, .. } => refs.push(Ref::Tile(*tile)),
            GameAction::VarCeldas { si_tile, tile, .. } => {
                if let Some(tile) = tile {
                    refs.push(Ref::Tile(*tile));
                }
                if let Some(si_tile) = si_tile {
                    refs.push(Ref::Tile(*si_tile));
                }
            }
            GameAction::Teleport { map, .. } => refs.push(Ref::Map(map)),
            GameAction::SpawnEntity { item, mob, .. } => {
                if let Some(item) = item {
                    refs.push(Ref::Item(item));
                }
                if let Some(mob) = mob {
                    refs.push(Ref::Mob(mob));
                }
            }
            GameAction::If {
                cond,
                then,
                otherwise,
            } => {
                collect_cond_refs(cond, refs);
                for action in then.iter().chain(otherwise.iter()) {
                    action.collect_refs(refs);
                }
            }
        }
    }
}

fn collect_cond_refs<'a>(cond: &'a Condition, refs: &mut Vec<Ref<'a>>) {
    match cond {
        Condition::Flag { .. }
        | Condition::Var { .. }
        | Condition::Random { .. }
        | Condition::TimeBetween { .. } => {}
        Condition::HasItem { item, .. } => refs.push(Ref::Item(item)),
        Condition::Trae { item, .. } => {
            if let Some(item) = item {
                refs.push(Ref::Item(item));
            }
        }
        Condition::Count { mob, .. } => {
            if let Some(mob) = mob {
                refs.push(Ref::Mob(mob));
            }
        }
        Condition::Distance { blanco, .. } => match blanco {
            Blanco::Mob(mob) => refs.push(Ref::Mob(mob)),
            Blanco::Item(item) => refs.push(Ref::Item(item)),
            _ => {}
        },
        Condition::All { list } | Condition::Any { list } => {
            for c in list {
                collect_cond_refs(c, refs);
            }
        }
        Condition::Not { inner } => collect_cond_refs(inner, refs),
    }
}
