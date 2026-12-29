//! El modelo de datos del contenido (eventos.json / triggers): los
//! enums que el autor escribe y que el motor evalúa.
//! La evaluación vive en el motor; aquí no hay un solo tipo de simulación.

use serde::{Deserialize, Serialize};

use super::def::{Blanco, RutaSpec};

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
        destinatario: Option<super::EntityId>,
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
        origen: Option<super::EntityId>,
    },
    TakeAll {
        #[serde(default)]
        de: Option<Dueno>,
        #[serde(default)]
        en: Option<String>,
        /// Ver `Take::origen`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origen: Option<super::EntityId>,
    },
    /// Castigo/descarte: el actor pierde TODO lo del contenedor
    /// principal salvo las claves de `excepto` — lo de adentro se
    /// pierde, no baja al suelo (los drops son otra deuda). Existe
    /// para el pipeline de muerte, no como oferta.
    #[serde(rename = "lose_all")]
    LoseAll {
        #[serde(default)]
        excepto: Vec<String>,
    },
    /// Vuelca la mochila del actor en un contenedor. El id destino
    /// se congela al publicar la oferta; no lo escribas a mano.
    Depositar {
        en: super::EntityId,
    },
    #[serde(rename = "order_move")]
    OrdenMover {
        x: i32,
        y: i32,
        #[serde(skip)]
        destinatario: Option<super::EntityId>,
    },
    #[serde(rename = "order_here")]
    OrdenAqui {
        x: i32,
        y: i32,
        #[serde(skip)]
        destinatario: Option<super::EntityId>,
    },
    #[serde(rename = "order_follow")]
    OrdenSeguir {
        #[serde(skip)]
        destinatario: Option<super::EntityId>,
    },
    #[serde(rename = "order_stay")]
    OrdenQuieto {
        #[serde(skip)]
        destinatario: Option<super::EntityId>,
    },
    #[serde(rename = "order_free")]
    OrdenLibre {
        #[serde(skip)]
        destinatario: Option<super::EntityId>,
    },
    #[serde(rename = "order_aggressive")]
    OrdenAgresivo {
        #[serde(skip)]
        destinatario: Option<super::EntityId>,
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
    /// Elegir una opción del tile declarado `offers`. Es agencia de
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
