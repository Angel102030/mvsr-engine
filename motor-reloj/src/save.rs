//! Save del motor (`mvsr-save`): sobre JSON versionado con posiciones en punto
//! fijo, semilla, tick, siguiente id y el estado crudo del RNG.
//!
//! Cualquier cambio de esquema sube `VERSION` (nunca migra en silencio); los
//! campos aditivos ausentes en versiones viejas se rehidratan o migran al
//! cargar sobre un manifiesto. El schema público vive en
//! `docs/schemas/mvsr-save.schema.json`.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Deserializer, Serialize};

use crate::efectos::FinEstado;
use crate::mundo::{
    CasillaRuntime, Entidad, Id, ItemStack, Mundo, Objetivo, Proyectil, ProyectilDef, Torreta,
    VarDef,
};
use crate::pos::Pos;

/// Versión vigente del sobre; una sola fuente para guardar y tests.
pub const VERSION: u32 = 77; // v77 (2026-12-31): `intencion: mantener` en la memoria del agente (`de`, `min`, `max`, `retrocede`; aditivo, ausente en v≤76 = sin intención mantener); v76 (2026-12-30): `predecir` (booleano opt-in de apuntado de intercepto cuadrático) por torreta guardada (aditivo; ausente en v≤75 = false, conserva la predicción lineal histórica); v75 (2026-12-30): `detona_al_impactar` en proyectiles en vuelo y `al_expirar` de plantillas legacy (aditivo; ausente en v≤74 = false, sin detonación al impacto); v74 (2026-12-30): `empuje_blanco` (impulso físico opt-in) viaja en proyectiles en vuelo, ataques y áreas guardadas (aditivo; ausente en v≤73 = 0, sin empuje); v73 (2026-12-30): `rebotes_restantes` en proyectiles en vuelo (aditivo; ausente en v≤72 = 0, sin rebotes); v72 (2026-12-30): `concentrar_fuego` por entidad (aditivo; ausente en v≤71 = false, las torretas hermanas siguen repartiéndose); v71 (2026-12-29): `engendra` y `sin_los` en el ataque guardado por torreta (aditivos; ausentes en v≤70 = no engendra / sin bypass de LOS; al cargar sobre manifiesto se rehidratan de la def), y `radio_sin_los` en los selectores `perseguir`/`objetivo` guardados (aditivo; ausente = sin detección sin LOS); v70 (2026-12-29): política única de blanco `politica_blanco` (`hostiles`/`aliados`/`todos`) en ataques, áreas y proyectiles en vuelo, y `efectos` de impacto directo por proyectil; los saves v≤69 con `admite_mismo_bando`/`solo_mismo_bando` migran al cargar; v69 (2026-12-29): sin estratos simultáneos — salen los campos de planta/altura de entidad, camino, drops, proyectiles y plantillas; los saves viejos cargan aplanados a 2D (se ignoran esos campos y se conserva `casillas.entrada` de la pila); v68 (2026-12-28): sale el orden HUD del escritor (solo presentación; ausente = sin HUD); v67 (2026-12-28): `bando_dueño` por proyectil en vuelo (aditivo; ausente en v≤66 = se resuelve por el dueño vivo al colisionar); v66 (2026-12-28): `bloqueo_ejes` por entidad (bits 1=x, 2=y del integrador bloqueado; default 0); aditivo, ausente en v≤65 = 0; v65 (2026-12-23): ejes separados por entidad `colision_proyectiles` (default true), `sin_blanco` y `sin_efectos` (default false); aditivo, ausentes = cuerpo normal; v64 (2026-12-23): `traspasable` y `campo` (radio/cada_ticks/efectos) por entidad (aditivo, ausentes = cuerpo normal sin campo); v63 (2026-12-23): `cuesta_item`/`cuesta_item_cantidad` en el ataque guardado por torreta (aditivo, ausentes = sin costo en ítem); v62 (2026-12-23): `efectos` y `solo_mismo_bando` en el ataque guardado por torreta (aditivo, ausente = sin efectos / política histórica); v61 (2026-12-22): `descanso.apertura` (ancho propio del barrido de descanso, ≤ arco de fuego; aditivo, ausente en v≤60 = hereda el arco de fuego); v60 (2026-12-22): `descanso` (velocidad/pausa_ticks), `descanso_dir` y `descanso_pausa` por torreta (reposo con giro/barrido; defaults = sin descanso); v59 (2026-12-22): `origen` de nacimiento por proyectil en vuelo (boca del cañón/centro para el fogonazo); v58: `designacion` por entidad (blanco manual del actor); v57 `lock_origen` sale del escritor y solo se lee para migrar el manual a `designacion`; v57: `lock_origen` (Manual|Auto) en torretas (defaults en saves viejos); v56: filtro de bando `admite_mismo_bando` en proyectiles, ataques y areas guardadas (defaults en saves viejos); v55: ubicacion/pasajeros/embarque del transporte viajan (defaults en saves viejos); v54: rumbo_manual por entidad y manual/retorno por torreta viajan (defaults en saves viejos); v53: manifiesto_hash viaja y se verifica en cargar_sobre; plantillas_proy sale del escritor (defs nunca dentro del save, solo lectura en saves viejos)


/// Sobre de un save. `version` lleva la versión vigente:
/// todo cambio de esquema sube `VERSION`, jamás migra en silencio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveMvsr {
    /// Tipo de archivo: `mvsr-save`.
    pub tipo: String,
    pub version: u32,
    #[serde(default)]
    pub manifiesto_hash: String,
    /// Revisión de agencia vigente al guardar (v17+). Ausente en v16
    /// → 0; la foto se re-ancla al cargar.
    #[serde(default)]
    pub revision: u64,
    /// Primer fin observado (v18+): una partida ganada no se reescribe
    /// al recargar. Ausente en v17 y anteriores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<FinEstado>,
    pub tick: u64,
    pub semilla: u64,
    pub siguiente_id: u32,
    pub rng_estado: u64,
    pub entidades: Vec<EntidadGuardada>,
    /// Proyectiles en vuelo. Ausente en v1/v2.
    #[serde(default)]
    pub proyectiles: Vec<ProyectilGuardado>,
    /// Plantillas de proyectil del manifiesto; viajan en el save para
    /// que un replay recargado dispare exactamente como antes.
    #[serde(default, skip_serializing)]
    pub plantillas_proy: Vec<DefinicionGuardada>,
    /// Nombre de spawn → id; el steering del mundo lo necesita vivo.
    #[serde(default)]
    pub nombres: HashMap<String, u32>,
    /// Defs de las vars globales (v7+): recorrido completo para
    /// regenerar el recorte en una recarga.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub vars_globales_def: HashMap<String, VarDef>,
    /// Estado de las vars globales (v7+).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub vars: HashMap<String, i64>,
    /// Defs de los stocks por bando (v13+).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub stocks_def: HashMap<String, HashMap<String, VarDef>>,
    /// Estado de los stocks por bando (v13+).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub stocks: HashMap<String, HashMap<String, i64>>,
    /// Casillas tocadas (v28): override de tile y vars sparse. El mapa
    /// binario sigue siendo terreno estático; esto solo guarda el delta.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub casillas: Vec<CasillaGuardada>,
    /// Drops por celda (v29): sparse; ya no son entidades.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drops: Vec<DropCeldaGuardada>,
    /// Anillo de noticias (v19): el `log` sobrevive a guardar/cargar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub noticias: Vec<NoticiaGuardada>,
    /// Secuencia global de noticias (v19).
    #[serde(default)]
    pub seq_noticias: u64,
}

/// Ficha sparse de una casilla tocada (v28). La entrada de la pila
/// (v31) es el índice de estrato; ausente = cima en saves v≤30.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CasillaGuardada {
    pub x: i32,
    pub y: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrada: Option<u16>,
    #[serde(
        default,
        deserialize_with = "tile_sin_null",
        skip_serializing_if = "Option::is_none"
    )]
    pub tile: Option<u16>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, i64>,
}

fn tile_sin_null<'de, D>(deserializer: D) -> Result<Option<u16>, D::Error>
where
    D: Deserializer<'de>,
{
    let tile = Option::<u16>::deserialize(deserializer)?;
    if tile.is_none() {
        return Err(serde::de::Error::custom(
            "casilla.tile: null no es válido; omite el campo",
        ));
    }
    Ok(tile)
}

/// Drops de una celda (v29): pilas ordenadas por ítem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DropCeldaGuardada {
    pub x: i32,
    pub y: i32,
    /// Campo legado de planta del drop en saves v48..=v68: solo se
    /// absorbe al leer saves viejos; se aplana a 2D y no se escribe.
    #[serde(default, rename = "capa", skip_serializing)]
    _capa_legado: Option<u16>,
    pub items: Vec<ItemStack>,
}

/// Noticia serializable del save v19. El sobre guarda el token tal
/// cual (los tipos los declara el contenido vía cron; no hay
/// re-validación de vocabulario al cargar).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticiaGuardada {
    pub seq: u64,
    pub tick: u64,
    pub tipo: String,
    pub id: u64,
    /// Dato del emisor; ausente en saves viejos = 0.
    #[serde(default)]
    pub valor: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntidadGuardada {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub vx: i32,
    pub vy: i32,
    #[serde(default)]
    pub vel_max: i32,
    /// Corrección de velocidad por tick (antes `giro`; renombrado en
    /// v4 para dejar `giro` a la orientación — la migración mueve la
    /// clave en `from_str`, jamás un alias silencioso).
    #[serde(default = "agilidad_por_defecto")]
    pub agilidad: i32,
    #[serde(default)]
    pub fric: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perseguir: Option<Objetivo>,
    /// Lock vigente del steering `cercano` (v6+; el `Fijo` no tiene
    /// estado; la retención viaja para que una recarga no olvide a la
    /// presa — suelta cuando la presa deja de existir).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perseguir_lock: Option<u32>,
    /// Memoria del agente (v21+): objetivo/amenaza/casa. En v20 y
    /// anteriores el objetivo viajaba en `perseguir_lock`; al cargar se
    /// migra a `memoria.objetivo` y la casa cae a la posición guardada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memoria: Option<MemoriaGuardada>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp: Option<i32>,
    /// Tope de HP (v23+); ausente en v22 y anteriores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp_max: Option<i32>,
    #[serde(default = "radio_por_defecto")]
    pub radio: i32,
    /// Facing y su deseado, en 1/1024 de vuelta (v4+; el estado del
    /// giro a medias viaja para reproducir el tick exacto).
    #[serde(default)]
    pub rumbo: i32,
    #[serde(default)]
    pub rumbo_deseado: i32,
    /// El facing lo fijó una orden `Rumbo` (manda sobre destino y
    /// arco); sin campo en saves viejos = falso, comportamiento previo.
    #[serde(default)]
    pub rumbo_manual: bool,
    /// Transporte: vehículo que lo contiene si va suspendido como
    /// pasajero; ausente en saves viejos = libre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dentro_de: Option<u32>,
    /// Pasajeros embarcados en orden de abordaje (vehículos).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pasajeros: Vec<u32>,
    /// Embarque pendiente y su límite en ticks; ausentes = sin
    /// persecución de abordaje al cargar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embarcando: Option<u32>,
    #[serde(default, skip_serializing_if = "is_cero_u64")]
    pub embarque_limite: u64,
    /// Orientación: `None` = cuerpo sin ella; `Some(c)` cadencia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub giro: Option<i32>,
    /// Solo avanza/retrocede sobre su rumbo.
    #[serde(default)]
    pub avanza: bool,
    /// Anclado: el solape lo empuja al otro cuerpo, no a él (v9+).
    #[serde(default)]
    pub anclado: bool,
    /// Traspasable: los demás cuerpos lo atraviesan (v64+).
    #[serde(default, skip_serializing_if = "is_false")]
    pub traspasable: bool,
    /// Los proyectiles chocan con el cuerpo (v65+, default true).
    #[serde(default = "verdadero", skip_serializing_if = "es_verdadero")]
    pub colision_proyectiles: bool,
    /// No es elegible como blanco (v65+).
    #[serde(default, skip_serializing_if = "is_false")]
    pub sin_blanco: bool,
    /// No recibe efectos temporales (v65+).
    #[serde(default, skip_serializing_if = "is_false")]
    pub sin_efectos: bool,
    /// Opt-in de fuego concentrado entre torretas hermanas (v72+).
    #[serde(default, skip_serializing_if = "is_false")]
    pub concentrar_fuego: bool,
    /// Bits de ejes bloqueados por el terreno en el tick anterior (v66+):
    /// 1 = x, 2 = y. Ausente en v≤65 = 0.
    #[serde(default, skip_serializing_if = "es_cero_u8")]
    pub bloqueo_ejes: u8,
    /// Campo de efecto móvil (v64+); ausente = sin campo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campo: Option<crate::mundo::CampoDef>,
    /// Camina el camino del manifiesto (v10+).
    #[serde(default)]
    pub seguir_ruta: bool,
    /// Waypoint vigente del camino (v10+).
    #[serde(default)]
    pub ruta_indice: u32,
    /// Camino de una orden `MoverA` (v14+): waypoints resueltos por A*
    /// como `[x, y]`. Los saves v47..=v68 traen `[x, y, capa]` y se
    /// aceptan ignorando el tercer elemento.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub camino: Vec<Vec<i32>>,
    /// Waypoint vigente de `camino` (v14+).
    #[serde(default)]
    pub camino_indice: u32,
    /// Id del spawn-def del que nació (v8+): la elección
    /// `Cercano` exige pertenencia de def, no nombre único.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub def: Option<String>,
    /// Bando del contenido (v13+); ausente = sin equipo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bando: Option<String>,
    /// Puntos de disparo con su estado (v5+; v4 carga vacío).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub torretas: Vec<TorretaGuardada>,
    /// Blanco manual del actor (v58+): la designación mandaba el
    /// apuntado y el destino de sus torretas; ausente = sin designación.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub designacion: Option<u32>,
    /// Estado de las vars de la entidad y sus recortes (v7+).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub vars: HashMap<String, i64>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub vars_def: HashMap<String, VarDef>,
    /// Bolsas nombradas (v12+): `principal` y contenedores del contenido.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub contenedores: HashMap<String, HashMap<String, u32>>,
    /// Solo migración v28: en v29 los drops van al mapa `drops` y el
    /// campo se omite (siempre false en runtime).
    #[serde(default, skip_serializing_if = "is_false")]
    pub es_drop: bool,
    /// Ticks en el estado FSM vigente (v40+, FSM v1); ausente = 0.
    #[serde(default, skip_serializing_if = "es_cero_u32")]
    pub fsm_ticks: u32,
    /// Acumulador de la generación pasiva (v41+); ausente = 0.
    #[serde(default, skip_serializing_if = "es_cero_u32")]
    pub gen_acum: u32,
    /// Escudo vigente (v44+); retirado en v52: solo lectura para
    /// migrar saves viejos, nunca se
    /// escribe (la absorcion viaja como var de la entidad).
    #[serde(default, skip_serializing)]
    pub escudo: Option<i32>,
    #[serde(default, skip_serializing)]
    pub escudo_acum: i32,
    /// Resto fraccionario de la autorregen de HP (v45+); retirado
    /// en v50: solo lectura para migrar saves
    /// viejos, nunca se escribe.
    #[serde(default, skip_serializing)]
    pub regen_hp_acum: i32,
}

fn es_cero_u32(valor: &u32) -> bool {
    *valor == 0
}

/// Memoria del agente (v21+): slots de referencia del mismo
/// lugar. Ausente en v20 y anteriores; al cargar, `perseguir_lock` se
/// migra a `objetivo` y la casa cae a la posición guardada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoriaGuardada {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objetivo: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amenaza: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub casa: Option<[i32; 2]>,
    /// Intención vigente (v22+); ausente = `Quieto`.
    #[serde(default, skip_serializing_if = "es_intencion_quieta")]
    pub intencion: crate::mundo::Intencion,
}

fn es_intencion_quieta(intencion: &crate::mundo::Intencion) -> bool {
    *intencion == crate::mundo::Intencion::Quieto
}

/// Punto de disparo guardado (v5): la def del contenido y el estado
/// vivo del cañón viajan juntos; un replay recargado apunta igual.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TorretaGuardada {
    #[serde(default, skip_serializing_if = "is_default_offset")]
    pub offset: [i32; 2],
    #[serde(default, skip_serializing_if = "is_cero")]
    pub giro: i32,
    /// Sector `(centro, apertura)` relativo al casco; ausente = 360°.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arco: Option<(i32, i32)>,
    #[serde(default, skip_serializing_if = "is_cero")]
    pub canon: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disparar: Option<DisparoAutoGuardada>,
    /// Ataque declarativo (v24+); el legacy `disparar` se migra
    /// al cargar. Ausente en v23 y anteriores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ataque: Option<crate::mundo::AtaqueDef>,
    /// Selector de objetivo del punto (v6+); ausente = dispara solo
    /// por orden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objetivo: Option<Objetivo>,
    #[serde(default, skip_serializing_if = "is_cero")]
    pub rumbo: i32,
    #[serde(default, skip_serializing_if = "is_cero_u32")]
    pub cooldown: u32,
    /// Carga acumulada 0..=1024 (v33+); el ataque dispara y la
    /// vuelve a 0. Ausente en saves <=32 = 0.
    #[serde(default, skip_serializing_if = "is_cero")]
    pub carga: i32,
    /// Lock vigente de la IA (v6+); viaja para que una recarga no
    /// olvide a la presa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<u32>,
    /// Legado v57: origen del lock (`manual`/`auto`). Solo se lee para
    /// migrar el manual a `EntidadGuardada.designacion`; nunca se escribe.
    #[serde(default, rename = "lock_origen", skip_serializing)]
    pub lock_origen_legado: Option<OrigenLockLegado>,
    /// Guarda de fuego (v26+): política de contenido; se rehidrata
    /// por def y también viaja para el replay/standalone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuando: Option<crate::vocabulario::events::Condition>,
    /// Fuego automático encendido (v27+); default true.
    #[serde(default = "verdadero")]
    pub auto: bool,
    /// Apuntado predictivo opt-in (v76+); ausente en v≤75 = false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub predecir: bool,
    /// Slot/ítem que materializó la torreta (v30+); ausente =
    /// torreta base del cuerpo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origen: Option<crate::mundo::OrigenTorreta>,
    /// Retorno al reposo declarado (contenido): viaja también para
    /// replay/standalone; al cargar sobre manifiesto manda la def.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retorno: Option<u32>,
    /// Apuntado manual vigente y su vigencia restante; ausentes =
    /// sin manual (saves viejos incluidos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_rumbo: Option<i32>,
    #[serde(default, skip_serializing_if = "is_cero_u32")]
    pub manual_ticks: u32,
    /// Ticks seguidos sin lock válido (cuenta para el retorno).
    #[serde(default, skip_serializing_if = "is_cero_u32")]
    pub ticks_sin_lock: u32,
    /// Descanso declarado (v60+; `apertura` v61+): gira/barre sin blanco;
    /// viaja también para replay/standalone; al cargar sobre manifiesto
    /// manda la def.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descanso: Option<crate::mundo::DescansoDef>,
    /// Estado de descanso (v60+): 0 = fuera/sin iniciar; ±1 = activo
    /// (sentido del barrido parcial o signo de velocidad en giro 360).
    #[serde(default, skip_serializing_if = "is_cero_i8")]
    pub descanso_dir: i8,
    /// Ticks de pausa restantes en un extremo del barrido (v60+).
    #[serde(default, skip_serializing_if = "is_cero_u32")]
    pub descanso_pausa: u32,
}

fn verdadero() -> bool {
    true
}

fn is_cero_i8(valor: &i8) -> bool {
    *valor == 0
}

/// Valor serializado de `TorretaGuardada.lock_origen` en saves v57
/// (campo retirado del contrato vigente, solo lectura de migración).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrigenLockLegado {
    Manual,
    Auto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisparoAutoGuardada {
    pub plantilla: String,
    pub rango: i32,
    pub cooldown: u32,
}

fn is_cero(valor: &i32) -> bool {
    *valor == 0
}

fn is_cero_u32(valor: &u32) -> bool {
    *valor == 0
}

fn is_cero_u64(valor: &u64) -> bool {
    *valor == 0
}

fn is_false(valor: &bool) -> bool {
    !*valor
}

fn es_verdadero(valor: &bool) -> bool {
    *valor
}

fn es_politica_hostiles(politica: &crate::mundo::PoliticaBlanco) -> bool {
    *politica == crate::mundo::PoliticaBlanco::Hostiles
}

fn is_default_offset(valor: &[i32; 2]) -> bool {
    *valor == [0, 0]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProyectilGuardado {
    pub def_id: String,
    pub x: i32,
    pub y: i32,
    pub vx: i32,
    pub vy: i32,
    pub danio: i32,
    /// Tipo del daño (v34+); ausente = sin tipo (neutro).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canal: Option<String>,
    pub ttl: u32,
    pub radio: i32,
    /// Entidad que lo disparó (v5+; v4 carga `None` y no excluye a
    /// nadie en el impacto).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dueño: Option<u32>,
    /// Bando del tirador al nacer (v67+); ausente en v≤66 = se
    /// resuelve por el dueño vivo al colisionar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bando_dueño: Option<String>,
    /// Víctima fijada por la IA al disparar (v6+; `None` = disparo por
    /// orden). El perseguidor la usa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<u32>,
    /// Máscara de dominios del arma (v39+); ausente = sin filtro.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dominios_ataque: Option<u64>,
    /// Punto fijo de llegada (v46+); ausente = sin tiro a punto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destino: Option<[i32; 2]>,
    /// Punto de nacimiento real [x, y] (v59+, 2026-12-22): boca del
    /// cañón o centro del cuerpo; ausente en saves viejos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origen: Option<[i32; 2]>,
    /// Política única de blanco copiada del ataque al nacer (v70+);
    /// ausente en saves viejos = `hostiles`.
    #[serde(default, skip_serializing_if = "es_politica_hostiles")]
    pub politica_blanco: crate::mundo::PoliticaBlanco,
    /// Efectos de impacto directo del proyectil (v70+); ausente = vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efectos: Vec<crate::mundo::EfectoDef>,
    /// Rebotes restantes del proyectil en vuelo (v73+); ausente = 0.
    #[serde(default, skip_serializing_if = "es_cero_u8")]
    pub rebotes_restantes: u8,
    /// Empuje al blanco del proyectil en vuelo (v74+); ausente = 0.
    #[serde(default, skip_serializing_if = "es_cero")]
    pub empuje_blanco: i32,
    /// Detonación al impactar del proyectil en vuelo (v75+); ausente = false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub detona_al_impactar: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinicionGuardada {
    pub id: String,
    pub vel: i32,
    pub ttl: u32,
    pub danio: i32,
    /// Tipo del daño (v34+); ausente = sin tipo (neutro).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canal: Option<String>,
    #[serde(default = "radio_proyectil_por_defecto")]
    pub radio: i32,
    /// Cadencia de viraje hacia el target (v8+: guiado);
    /// ausente = balístico.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guiado: Option<i32>,
    /// Colisión del proyectil (v11+): `todo` (default) ·
    /// `solo_objetivo` · `ninguna`.
    #[serde(default)]
    pub colision: crate::mundo::Colision,
    /// Rebotes declarados por la plantilla (v73+; solo lectura legacy
    /// de saves que aún traían plantillas): ausente = sin rebotes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebotes: Option<u8>,
    /// Empuje al blanco de la plantilla legacy (v74+); ausente = 0.
    #[serde(default, skip_serializing_if = "es_cero")]
    pub empuje_blanco: i32,
    /// Rozamiento del proyectil (v20+): el mismo eje de inercia
    /// del cuerpo; ausente en v19 y anteriores = 0.
    #[serde(default, skip_serializing_if = "es_cero")]
    pub fric: i32,
    /// Rampa de velocidad (v36+): magnitud al nacer y
    /// aceleración por tick hasta `vel`; ausentes = sin rampa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vel_inicial: Option<i32>,
    #[serde(default, skip_serializing_if = "es_cero")]
    pub acel: i32,
    /// Daño en área al expirar (v25+); ausente = sin área.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub al_expirar: Option<crate::mundo::ImpactoArea>,
    /// Tiro a punto fijo (v46+); ausente = explosión al TTL.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub punto_llegada: bool,
    /// Dispersión del punto (v46+); ausente = tiro exacto.
    #[serde(default, skip_serializing_if = "es_cero")]
    pub dispersion: i32,
    /// Dispersión de velocidad (v46+); ausente = sin variar.
    #[serde(default, skip_serializing_if = "es_cero")]
    pub dispersion_vel: i32,
    /// Medio-cono angular; ausente en saves viejos
    /// = tiro recto.
    #[serde(default, skip_serializing_if = "es_cero")]
    pub dispersion_angulo: i32,
    /// Var de escala de la dispersión; ausente = ×1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispersion_escala_var: Option<String>,
    /// Daño a la celda del muro que detiene el proyectil (v32).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub al_impactar: Option<crate::mundo::DanioCelda>,
    /// Efectos de impacto directo de la plantilla (lectura de saves
    /// viejos que aún traían plantillas embebidas).
    #[serde(default)]
    pub efectos: Vec<crate::mundo::EfectoDef>,
    #[serde(default, skip_serializing)]
    pub spawn_al_morir: Option<String>,
    /// Hijos al morir el proyectil (v43+); ausente = sin split.
    #[serde(default, skip_serializing)]
    pub al_morir_proyectiles: Vec<serde_json::Value>,
}



fn es_cero(valor: &i32) -> bool {
    *valor == 0
}

fn es_cero_u8(valor: &u8) -> bool {
    *valor == 0
}

fn agilidad_por_defecto() -> i32 {
    1024
}

fn radio_por_defecto() -> i32 {
    409
}

fn radio_proyectil_por_defecto() -> i32 {
    128
}

/// Partes del save una vez validado; `SaveMvsr::partes` las entrega
/// a los dos caminos de carga (crudo y manifiesto+save).
struct Partes {
    entidades: Vec<Entidad>,
    proyectiles: Vec<Proyectil>,
    nombres: HashMap<String, Id>,
    plantillas_proy: Vec<ProyectilDef>,
    drops: BTreeMap<(i32, i32), Vec<ItemStack>>,
}

impl SaveMvsr {
    pub fn guardar(mundo: &Mundo) -> Self {
        let (semilla, rng_estado, tick, siguiente_id) = mundo.vientre();
        let (vars_globales_def, vars) = mundo.vars_globales_guardados();
        let (stocks_def, stocks) = mundo.stocks_guardados();
        let nombres = mundo
            .nombres()
            .into_iter()
            .map(|(nombre, id)| (nombre, id.0))
            .collect();
        Self {
            tipo: "mvsr-save".into(),
            version: VERSION,
            manifiesto_hash: mundo.manifiesto_hash.clone(),
            revision: mundo.revision(),
            fin: mundo.ultimo_fin.clone(),
            tick,
            semilla,
            siguiente_id,
            rng_estado,
            entidades: mundo
                .entidades()
                .iter()
                .map(|entidad| EntidadGuardada {
                    id: entidad.id.0,
                    x: entidad.pos.x,
                    y: entidad.pos.y,
                    vx: entidad.vel.0,
                    vy: entidad.vel.1,
                    vel_max: entidad.vel_max,
                    agilidad: entidad.agilidad,
                    fric: entidad.fric,
                    perseguir: entidad.perseguir.clone(),
                    perseguir_lock: None,
                    memoria: Some(MemoriaGuardada {
                        objetivo: entidad.memoria.objetivo.map(|id| id.0),
                        amenaza: entidad.memoria.amenaza.map(|id| id.0),
                        casa: entidad.memoria.casa.map(|pos| [pos.x, pos.y]),
                        intencion: entidad.memoria.intencion,
                    }),
                    def: entidad.def.clone(),
                    bando: entidad.bando.clone(),
                    hp: entidad.hp,
                    hp_max: entidad.hp_max,
                    radio: entidad.radio,
                    rumbo: entidad.rumbo,
                    rumbo_deseado: entidad.rumbo_deseado,
                    rumbo_manual: entidad.rumbo_manual,
                    dentro_de: match entidad.ubicacion {
                        crate::mundo::Ubicacion::Libre => None,
                        crate::mundo::Ubicacion::DentroDe(v) => Some(v.0),
                    },
                    pasajeros: entidad.pasajeros.iter().map(|id| id.0).collect(),
                    embarcando: entidad.embarcando.map(|id| id.0),
                    embarque_limite: entidad.embarque_limite,
                    giro: entidad.giro,
                    avanza: entidad.avanza,
                    anclado: entidad.anclado,
                    traspasable: entidad.traspasable,
                    colision_proyectiles: entidad.colision_proyectiles,
                    sin_blanco: entidad.sin_blanco,
                    sin_efectos: entidad.sin_efectos,
                    concentrar_fuego: entidad.concentrar_fuego,
                    bloqueo_ejes: entidad.bloqueo_ejes & 3,
                    campo: entidad.campo.clone(),
                    seguir_ruta: entidad.seguir_ruta,
                    ruta_indice: entidad.ruta_indice,
                    camino: entidad
                        .camino
                        .iter()
                        .map(|pos| vec![pos.x, pos.y])
                        .collect(),
                    camino_indice: entidad.camino_indice,
                    vars: entidad.vars.clone(),
                    vars_def: entidad.vars_def.clone(),
                    contenedores: entidad.contenedores.clone(),
                    es_drop: false,
                    fsm_ticks: entidad.fsm_ticks,
                    gen_acum: entidad.gen_acum,
                    escudo: None,
                    escudo_acum: 0,
                    regen_hp_acum: 0,
                    torretas: entidad
                        .torretas
                        .iter()
                        .map(|punto| TorretaGuardada {
                            offset: [punto.offset.0, punto.offset.1],
                            giro: punto.giro,
                            arco: punto.arco,
                            canon: punto.canon,
                            ataque: punto.ataque.clone(),
                            // v24 no escribe el legacy; solo lo lee de
                            // saves v23 para migrarlo.
                            disparar: None,
                            objetivo: punto.objetivo.clone(),
                            rumbo: punto.rumbo,
                            cooldown: punto.cooldown,
                            carga: punto.carga,
                            lock: punto.lock.map(|id| id.0),
                            lock_origen_legado: None,
                            cuando: punto.cuando.clone(),
                            auto: punto.auto,
                            predecir: punto.predecir,
                            origen: punto.origen.clone(),
                            retorno: punto.retorno,
                            manual_rumbo: punto.manual_rumbo,
                            manual_ticks: punto.manual_ticks,
                            ticks_sin_lock: punto.ticks_sin_lock,
                            descanso: punto.descanso,
                            descanso_dir: punto.descanso_dir,
                            descanso_pausa: punto.descanso_pausa,
                        })
                        .collect(),
                    designacion: entidad.designacion.map(|id| id.0),
                })
                .collect(),
            proyectiles: mundo
                .proyectiles()
                .iter()
                .map(|proyectil| ProyectilGuardado {
                    def_id: proyectil.def_id.clone(),
                    x: proyectil.pos.x,
                    y: proyectil.pos.y,
                    vx: proyectil.vel.0,
                    vy: proyectil.vel.1,
                    danio: proyectil.danio,
                    canal: proyectil.canal.clone(),
                    ttl: proyectil.ttl,
                    radio: proyectil.radio,
                    dueño: proyectil.dueño.map(|id| id.0),
                    bando_dueño: proyectil.bando_dueño.clone(),
                    target: proyectil.target.map(|id| id.0),
                    dominios_ataque: proyectil.dominios_ataque,
                    destino: proyectil.destino.map(|pos| [pos.x, pos.y]),
                    origen: proyectil.origen.map(|pos| [pos.x, pos.y]),
                    politica_blanco: proyectil.politica_blanco,
                    efectos: proyectil.efectos.clone(),
                    rebotes_restantes: proyectil.rebotes_restantes,
                    empuje_blanco: proyectil.empuje_blanco,
                    detona_al_impactar: proyectil.detona_al_impactar,
                })
                .collect(),
            plantillas_proy: Vec::new(),
            nombres,
            vars_globales_def,
            vars,
            stocks_def,
            stocks,
            casillas: mundo
                .casillas_guardadas()
                .into_iter()
                .map(|((x, y, entrada), casilla)| CasillaGuardada {
                    x,
                    y,
                    entrada: Some(entrada),
                    tile: casilla.tile,
                    vars: casilla.vars,
                })
                .collect(),
            drops: mundo
                .drops
                .iter()
                .map(|((x, y), items)| DropCeldaGuardada {
                    x: *x,
                    y: *y,
                    _capa_legado: None,
                    items: items.clone(),
                })
                .collect(),
            noticias: mundo
                .noticias()
                .map(|noticia| NoticiaGuardada {
                    seq: noticia.seq,
                    tick: noticia.tick,
                    tipo: noticia.tipo.clone(),
                    id: noticia.id,
                    valor: noticia.valor,
                })
                .collect(),
            seq_noticias: mundo.ultima_seq_noticia(),
        }
    }

    /// Unsave ya validado, con las entidades y el estado serializados
    /// una vez; lo consumen el camino crudo (`cargar`, tests) y el
    /// camino manifiesto+save (`cargar_sobre`, ciclo CLI).
    fn partes(&self) -> anyhow::Result<Partes> {
        anyhow::ensure!(self.tipo == "mvsr-save", "no es un save de MVS-R");
        anyhow::ensure!(
            (1..=VERSION).contains(&self.version),
            "versión {} no soportada (solo 1 a {VERSION})",
            self.version
        );
        // Camino por waypoint: largo 2 ([x, y]) o 3 ([x, y, capa] de
        // saves v47..=v68, se ignora la capa). Todo lo demás es save
        // corrupto: error duro aquí, jamás un panic al indexar.
        for entidad in &self.entidades {
            for punto in &entidad.camino {
                anyhow::ensure!(
                    (2..=3).contains(&punto.len()),
                    "save v{}: waypoint de camino de la entidad {} con largo {} (esperado [x, y] o [x, y, capa])",
                    self.version,
                    entidad.id,
                    punto.len()
                );
                if let Some(capa) = punto.get(2) {
                    anyhow::ensure!(
                        *capa >= 0,
                        "save v{}: capa de waypoint negativa ({capa}) en la entidad {}",
                        self.version,
                        entidad.id
                    );
                }
            }
        }
        let nombres: HashMap<String, Id> = self
            .nombres
            .iter()
            .map(|(nombre, id)| (nombre.clone(), Id(*id)))
            .collect();
        for plantilla in &self.plantillas_proy {
            if let Some(rebotes) = plantilla.rebotes {
                anyhow::ensure!(
                    (1..=8).contains(&rebotes),
                    "save v{}: plantilla '{}' con `rebotes` fuera de 1..=8",
                    self.version,
                    plantilla.id
                );
            }
        }
        let plantillas_proy: Vec<ProyectilDef> = self
            .plantillas_proy
            .iter()
            .map(|plantilla| ProyectilDef {
                hereda_velocidad: 0,
                id: plantilla.id.clone(),
                vel: plantilla.vel,
                ttl: plantilla.ttl,
                danio: plantilla.danio,
                canal: plantilla.canal.clone(),
                radio: plantilla.radio,
                guiado: plantilla.guiado,
                colision: plantilla.colision,
                rebotes: plantilla.rebotes.unwrap_or(0),
                fric: plantilla.fric,
                vel_inicial: plantilla.vel_inicial,
                acel: plantilla.acel,
                al_expirar: plantilla.al_expirar.clone(),
                punto_llegada: plantilla.punto_llegada,
                dispersion: plantilla.dispersion,
                dispersion_vel: plantilla.dispersion_vel,
                dispersion_angulo: plantilla.dispersion_angulo,
                dispersion_escala_var: plantilla.dispersion_escala_var.clone(),
                al_impactar: plantilla.al_impactar.clone(),
                efectos: plantilla.efectos.clone(),
                empuje_blanco: plantilla.empuje_blanco,
            })
            .collect();
        let mut drops: BTreeMap<(i32, i32), Vec<ItemStack>> = BTreeMap::new();
        for celda in &self.drops {
            for stack in &celda.items {
                crate::mundo::agregar_stack(&mut drops, celda.x, celda.y, &stack.item, stack.count);
            }
        }
        let entidades = self
            .entidades
            .iter()
            .filter(|entidad| {
                if !entidad.es_drop {
                    return true;
                }
                for bolsa in entidad.contenedores.values() {
                    for (item, count) in bolsa {
                        crate::mundo::agregar_stack(
                            &mut drops,
                            entidad.x.div_euclid(1024),
                            entidad.y.div_euclid(1024),
                            item,
                            *count,
                        );
                    }
                }
                false
            })
            .map(|entidad| {
                // Migración v57→v58: el primer lock manual con
                // blanco de una torreta se vuelve designación del actor.
                // Varios manuales viejos colapsan al primero (un solo
                // blanco por actor a partir de v58).
                let designacion = entidad.designacion.or_else(|| {
                    (self.version < 58)
                        .then(|| {
                            entidad
                                .torretas
                                .iter()
                                .find(|t| {
                                    matches!(t.lock_origen_legado, Some(OrigenLockLegado::Manual))
                                })
                                .and_then(|t| t.lock)
                        })
                        .flatten()
                });
                Entidad {
                id: Id(entidad.id),
                banda: crate::Banda::Dormido, // la banda se re-deriva de distancia al ancla al cargar
                pos: Pos::new(entidad.x, entidad.y),
                vel: (entidad.vx, entidad.vy),
                efectos: Vec::new(), // transitorio: no viaja en el save
                vel_max: entidad.vel_max,
                vel_min: 0, // contenido por def: se rehidrata abajo al cargar
                enfocar: None,
                enfocando: false,
                agilidad: entidad.agilidad,
                fric: entidad.fric,
                perseguir: entidad.perseguir.clone(),
                memoria: match &entidad.memoria {
                    Some(memoria) => crate::mundo::Memoria {
                        objetivo: memoria.objetivo.map(Id),
                        amenaza: memoria.amenaza.map(Id),
                        casa: memoria.casa.map(|[x, y]| Pos::new(x, y)),
                        intencion: memoria.intencion,
                        ticks_sin_ver: 0,
                        atasco: crate::mundo::Atasco::default(),
                    },
                    None => crate::mundo::Memoria {
                        objetivo: entidad.perseguir_lock.map(Id),
                        amenaza: None,
                        casa: Some(Pos::new(entidad.x, entidad.y)),
                        intencion: crate::mundo::Intencion::Quieto,
                        ticks_sin_ver: 0,
                        atasco: crate::mundo::Atasco::default(),
                    },
                },
                percepcion: None,
                reacciones: Vec::new(),
                utilidad: None,
                drops: Vec::new(),
                recetas: Vec::new(),
                engendrables: Vec::new(),
                def: entidad.def.clone(),
                bando: entidad.bando.clone(),
                hp: entidad.hp,
                hp_max: entidad.hp_max,
                radio: entidad.radio,
                masa: 1, // contenido por def: se rehidrata abajo al cargar
                rumbo: entidad.rumbo,
                rumbo_deseado: entidad.rumbo_deseado,
                rumbo_manual: entidad.rumbo_manual,
                ubicacion: match entidad.dentro_de {
                    Some(v) => crate::mundo::Ubicacion::DentroDe(crate::mundo::Id(v)),
                    None => crate::mundo::Ubicacion::Libre,
                },
                pasajeros: entidad.pasajeros.iter().map(|id| crate::mundo::Id(*id)).collect(),
                volumen: 1,
                capacidad_volumen: 0,
                radio_embarque: 2048,
                transporte_al_morir: crate::mundo::TransporteAlMorir::Eyectar,
                exposicion_pasajeros: 0,
                embarcando: entidad.embarcando.map(crate::mundo::Id),
                embarque_limite: entidad.embarque_limite,
                embarque_ultima_dist2: i64::MAX,
                embarque_sin_progreso: 0,
                bloqueo_ejes: entidad.bloqueo_ejes & 3,
                desviacion_max: 0, // contenido por def: se rehidrata abajo al cargar
                giro_en_sitio: true, // contenido por def: se rehidrata abajo al cargar
                vel_giro: None, // contenido por def: se rehidrata abajo al cargar
                giro_por_velocidad: Vec::new(), // contenido por def: se rehidrata abajo al cargar
                giro: entidad.giro,
                avanza: entidad.avanza,
                anclado: entidad.anclado,
                traspasable: entidad.traspasable,
                colision_proyectiles: entidad.colision_proyectiles,
                sin_blanco: entidad.sin_blanco,
                sin_efectos: entidad.sin_efectos,
                concentrar_fuego: entidad.concentrar_fuego,
                campo: entidad.campo.clone(),
                seguir_ruta: entidad.seguir_ruta,
                dominios: 0,
                vista: 0,
                vista_presupuesto: None,
                resistencias: HashMap::new(),
                blindaje_direccional: crate::mundo::BlindajeDireccional::default(),
                ruta_indice: entidad.ruta_indice,
                camino: entidad
                    .camino
                    .iter()
                    .map(|pos| Pos::new(pos[0], pos[1]))
                    .collect(),
                camino_indice: entidad.camino_indice,
                vars: entidad.vars.clone(),
                vars_def: entidad.vars_def.clone(),
                fsm_ticks: entidad.fsm_ticks,
                gen_acum: entidad.gen_acum,
                contenedores: entidad.contenedores.clone(),
                contenedores_def: HashMap::new(),
                designacion: designacion.map(Id),
                torretas: entidad
                    .torretas
                    .iter()
                    .map(|punto| Torreta {
                        offset: (punto.offset[0], punto.offset[1]),
                        giro: punto.giro,
                        arco: punto.arco,
                        canon: punto.canon,
                        ataque: punto.ataque.clone().or_else(|| {
                            punto.disparar.as_ref().map(|d| crate::mundo::AtaqueDef {
                                id: d.plantilla.clone(),
                                tipo: crate::mundo::TipoAtaque::Proyectil,
                                alcance: d.rango,
                                cadencia: d.cooldown,
                                danio: 0,
                                canal: None,
                                colision: crate::mundo::Colision::Todo,
                                proyectil: Some(d.plantilla.clone()),
                                area: None,
                                centro: None,
                                carga: None,
                                dominios_ataque: None,
                                politica_blanco: Default::default(),
                                efectos: Vec::new(),
                                empuje_tirador: 0,
                                cuesta_var: None,
                                cuesta_cantidad: 0,
                                cuesta_item: None,
                                cuesta_item_cantidad: 0,
                                engendra: None,
                                sin_los: false,
                                empuje_blanco: 0,
                            })
                        }),
                        objetivo: punto.objetivo.clone(),
                        origen: punto.origen.clone(),
                        retorno: punto.retorno,
                        manual_rumbo: punto.manual_rumbo,
                        manual_ticks: punto.manual_ticks,
                        ticks_sin_lock: punto.ticks_sin_lock,
                        descanso: punto.descanso,
                        descanso_dir: punto.descanso_dir,
                        descanso_pausa: punto.descanso_pausa,
                        rumbo: punto.rumbo,
                        cooldown: punto.cooldown,
                        // Un save manipulado no rompe el invariante 0..=1024.
                        carga: punto.carga.clamp(0, 1024),
                        cargando: false,
                        lock: punto.lock.map(Id),
                        cuando: punto.cuando.clone(),
                        auto: punto.auto,
                        predecir: punto.predecir,
                    })
                    .collect(),
                }
            })
            .collect();
        let proyectiles = self
            .proyectiles
            .iter()
            .map(|proyectil| Proyectil {
                def_id: proyectil.def_id.clone(),
                pos: Pos::new(proyectil.x, proyectil.y),
                origen: proyectil.origen.map(|[x, y]| Pos::new(x, y)),
                vel: (proyectil.vx, proyectil.vy),
                danio: proyectil.danio,
                canal: proyectil.canal.clone(),
                ttl: proyectil.ttl,
                radio: proyectil.radio,
                dueño: proyectil.dueño.map(Id),
                bando_dueño: proyectil.bando_dueño.clone(),
                target: proyectil.target.map(Id),
                dominios_ataque: proyectil.dominios_ataque,
                destino: proyectil.destino.map(|[x, y]| Pos::new(x, y)),
                politica_blanco: proyectil.politica_blanco,
                efectos: proyectil.efectos.clone(),
                rebotes_restantes: proyectil.rebotes_restantes.min(8),
                empuje_blanco: proyectil.empuje_blanco.clamp(-8192, 8192),
                detona_al_impactar: proyectil.detona_al_impactar,
            })
            .collect();
        Ok(Partes {
            entidades,
            proyectiles,
            nombres,
            plantillas_proy,
            drops,
        })
    }

    pub fn cargar(&self) -> anyhow::Result<Mundo> {
        let partes = self.partes()?;
        let mut mundo = Mundo::desde_guardado(
            self.semilla,
            self.tick,
            self.siguiente_id,
            self.rng_estado,
            partes.entidades,
            partes.proyectiles,
            partes.nombres,
            partes.plantillas_proy,
            self.vars_globales_def.clone(),
            self.vars.clone(),
            self.stocks_def.clone(),
            self.stocks.clone(),
        );
        mundo.restaurar_drops(partes.drops);
        mundo.restaurar_casillas(self.casillas_como_mapa()?)?;
        mundo.restaurar_noticias(
            self.noticias
                .iter()
                .map(|noticia| {
                    (
                        noticia.seq,
                        noticia.tick,
                        noticia.tipo.clone(),
                        noticia.id,
                        noticia.valor,
                    )
                })
                .collect(),
            self.seq_noticias,
        );
        mundo.restaurar_revision(self.revision);
        mundo.ultimo_fin = self.fin.clone();
        // En standalone no hay spawn_defs; una
        // entidad con estado FSM/genera vivo no puede avanzar sin
        // su def. Error duro nombrándola en vez de inercia silenciosa
        // (las entidades sin ese estado cargan con sus campos
        // serializados, como hasta ahora).
        for entidad in mundo.entidades() {
            if (entidad.fsm_ticks > 0 || entidad.gen_acum > 0)
                && let Some(def) = &entidad.def
                && !mundo.spawn_defs.contains_key(def)
            {
                return Err(anyhow::anyhow!(
                    "save standalone: la entidad {:?} trae la def '{def}' con estado FSM/genera que no puede avanzar sin manifiesto (spawn_defs ausente); cargar sobre el manifiesto",
                    entidad.id
                ));
            }
        }
        Ok(mundo)
    }

    /// Carga el save **sobre un mundo fresco del manifiesto**:
    /// el manifiesto manda en mapa, camino, defs de spawn y
    /// cron; el save manda en estado (tick, rng, entidades). Un `tick`
    /// de cron igual al del save queda pendiente y dispara en el
    /// siguiente paso; uno pasado no se repite (sus spawns ya viajan en
    /// las entidades guardadas).
    pub fn cargar_sobre(&self, manifiesto: Mundo) -> anyhow::Result<Mundo> {
        // El save es relativo al manifiesto; si trae
        // huella y no coincide con el destino, error duro.
        if !self.manifiesto_hash.is_empty()
            && self.manifiesto_hash != manifiesto.manifiesto_hash
        {
            return Err(anyhow::anyhow!(
                "save sobre manifiesto: la huella del save ({}) no coincide con el manifiesto destino ({}); contenido distinto, carga abortada",
                self.manifiesto_hash,
                if manifiesto.manifiesto_hash.is_empty() {
                    "<sin huella>".to_string()
                } else {
                    manifiesto.manifiesto_hash.clone()
                }
            ));
        }
        let partes = self.partes()?;
        let mut mundo = manifiesto;
        // Mundo reciclado: ninguna caché de navegación sobrevive al cambio.
        mundo.invalidar_campos();
        mundo.tick = self.tick;
        mundo.semilla = self.semilla;
        mundo.siguiente_id = self.siguiente_id;
        mundo.restaurar_estado_rng(self.rng_estado);
        mundo.entidades = partes.entidades;
        mundo.ordenar_objetivos_guardados();
        mundo.restaurar_drops(partes.drops);
        // Las políticas reactivas son contenido: no viajan en el save;
        // se rehidratan por `def` desde los spawn defs del manifiesto.
        let spawn_defs = &mundo.spawn_defs;
        let plantillas_ids: Vec<String> = mundo
            .plantillas_proy
            .iter()
            .map(|plantilla| plantilla.id.clone())
            .collect();
        for entidad in &mut mundo.entidades {
            let Some(cuerpo) = entidad.def.as_ref().and_then(|def| spawn_defs.get(def)) else {
                // Sin la def en el manifiesto, el
                // estado FSM/genera de la entidad no puede avanzar
                // (quedaria inerte en silencio). Error duro con el
                // nombre de la def, no no-op. Sin ese estado, la
                // carga sigue con los campos serializados, como
                // antes (el alcance es FSM/genera, no toda
                // politica rehidratable).
                if let Some(def) = &entidad.def {
                    if entidad.fsm_ticks > 0 || entidad.gen_acum > 0 {
                        return Err(anyhow::anyhow!(
                            "save sobre manifiesto: la entidad {:?} trae la def '{def}' con estado FSM/genera que no existe en el manifiesto; ese estado no puede avanzar",
                            entidad.id
                        ));
                    }
                    continue;
                }
                continue;
            };
            entidad.percepcion = cuerpo.percepcion.clone();
            entidad.reacciones = cuerpo.reacciones.clone();
            entidad.utilidad = cuerpo.utilidad.clone();
            entidad.drops = cuerpo.drops.clone();
            entidad.recetas = cuerpo.recetas.clone();
            entidad.engendrables = cuerpo.engendrables.clone();
            entidad.enfocar = cuerpo.enfocar.clone();
            entidad.enfocando = false;
            entidad.dominios = cuerpo.dominios;
            entidad.vel_min = cuerpo.vel_min.max(0);
            entidad.desviacion_max = cuerpo.desviacion_max.clamp(0, 512);
            entidad.giro_en_sitio = cuerpo.giro_en_sitio;
            entidad.vel_giro = cuerpo.vel_giro;
            entidad.giro_por_velocidad = cuerpo.giro_por_velocidad.clone();
            entidad.volumen = cuerpo.volumen.max(0);
            entidad.capacidad_volumen = cuerpo.capacidad_volumen.max(0);
            entidad.radio_embarque = cuerpo.radio_embarque.max(0);
            entidad.masa = cuerpo.masa.max(1);
            entidad.transporte_al_morir = cuerpo.transporte_al_morir;
            entidad.exposicion_pasajeros = cuerpo
                .exposicion_pasajeros
                .min(crate::mundo::EXPOSICION_PASAJEROS_MAX);
            entidad.traspasable = cuerpo.traspasable;
            entidad.colision_proyectiles = cuerpo.colision_proyectiles;
            entidad.sin_blanco = cuerpo.sin_blanco;
            entidad.sin_efectos = cuerpo.sin_efectos;
            entidad.concentrar_fuego = cuerpo.concentrar_fuego;
            entidad.campo = cuerpo.campo.clone();
            entidad.vista = cuerpo.vista;
            entidad.vista_presupuesto = cuerpo.vista_presupuesto;
            entidad.resistencias = cuerpo.resistencias.clone();
            entidad.blindaje_direccional = cuerpo.blindaje_direccional.acotado();
            // La config de contenedores es contenido; el estado (ítems)
            // manda desde el save.
            entidad.contenedores_def = cuerpo.contenedores_def.clone();
            // El ataque es def del contenido; el save manda en el
            // estado (rumbo/cooldown/lock). Un save v23 sin `ataque`
            // hereda el ataque nuevo del manifiesto (p. ej. el puño
            // instantáneo de un cuerpo)) en vez de perderlo. La migración de
            // v23 apunta a la plantilla vieja; si el manifiesto ya no
            // la declara, el ataque migrado queda muerto y manda la def.
            for (torreta, def_torreta) in
                entidad.torretas.iter_mut().zip(cuerpo.torretas.iter())
            {
                // El retorno es def del contenido: manda el manifiesto.
                torreta.retorno = def_torreta.retorno;
                torreta.descanso = def_torreta.descanso;
                torreta.predecir = def_torreta.predecir;
                let migrado_muerto = torreta.ataque.as_ref().is_some_and(|ataque| {
                    ataque.tipo == crate::mundo::TipoAtaque::Proyectil
                        && ataque
                            .proyectil
                            .as_ref()
                            .is_some_and(|id| !plantillas_ids.contains(id))
                });
                if torreta.ataque.is_none() || migrado_muerto {
                    torreta.ataque = def_torreta.ataque.clone();
                } else if let (Some(ataque), Some(def_ataque)) =
                    (torreta.ataque.as_mut(), def_torreta.ataque.as_ref())
                {
                    // La máscara, la política de blanco, los efectos y el
                    // `engendra`/`sin_los` (v71) son def del contenido: un
                    // save anterior a declararlos no debe conservar la
                    // ausencia.
                    ataque.dominios_ataque = def_ataque.dominios_ataque;
                    ataque.politica_blanco = def_ataque.politica_blanco;
                    ataque.efectos = def_ataque.efectos.clone();
                    ataque.engendra = def_ataque.engendra.clone();
                    ataque.sin_los = def_ataque.sin_los;
                    ataque.empuje_blanco = def_ataque.empuje_blanco;
                    ataque.cuesta_var = def_ataque.cuesta_var.clone();
                    ataque.cuesta_cantidad = def_ataque.cuesta_cantidad;
                    ataque.cuesta_item = def_ataque.cuesta_item.clone();
                    ataque.cuesta_item_cantidad = def_ataque.cuesta_item_cantidad;
                    if let (Some(area), Some(def_area)) =
                        (ataque.area.as_mut(), def_ataque.area.as_ref())
                    {
                        area.dominios_ataque = def_area.dominios_ataque;
                        area.politica_blanco = def_area.politica_blanco;
                        area.empuje_blanco = def_area.empuje_blanco;
                    }
                }
            }
            // v22 no trae `hp_max`: el tope del def no puede recortar la
            // vida actual (el QA cargó hp 14 con tope 10 y el vendaje le
            // bajó 4). Un save con `hp_max` explícito conserva esa base:
            // la vida puede superarla por un modificador de equipo y el
            // efectivo lo explica.
            let base = entidad.hp_max.or(cuerpo.hp_max.or(cuerpo.hp));
            entidad.hp_max = base.map(|max| {
                if entidad.hp_max.is_some() {
                    max
                } else {
                    entidad.hp.map_or(max, |hp| max.max(hp))
                }
            });
        }
        // La percepción rehidratada del manifiesto también debe quedar
        // ordenada para la búsqueda binaria de `EvalCercano`.
        mundo.ordenar_objetivos_guardados();
        // Las torretas de arma son estado derivado del equipo: se
        // reconstruyen con la config fresca del manifiesto.
        let ids: Vec<Id> = mundo.entidades.iter().map(|entidad| entidad.id).collect();
        for id in ids {
            mundo.reconciliar_torretas(id);
        }
        mundo.proyectiles = partes.proyectiles;
        mundo.nombres = partes.nombres;
        // El save manda en el estado de las vars; el manifiesto sigue
        // mandando en sus defs si el save trae algunas (vía v7+).
        if !self.vars_globales_def.is_empty() {
            mundo.vars_globales_def = self.vars_globales_def.clone();
        }
        mundo.vars = self.vars.clone();
        if !self.stocks_def.is_empty() {
            mundo.stocks_def = self.stocks_def.clone();
        }
        if !self.stocks.is_empty() {
            mundo.stocks = self.stocks.clone();
        }
        // El cron es del manifiesto y no viaja; el save solo fija el
        // tick. Un `tick` igual al del save queda pendiente y dispara
        // en el siguiente paso; uno pasado no se repite.
        mundo.cron_aplicado = None;
        mundo.globales_activas.set(None);
        mundo.recalcular_bandas();
        mundo.restaurar_casillas_sobre_mapa(self.casillas_como_mapa()?)?;
        mundo.restaurar_noticias(
            self.noticias
                .iter()
                .map(|noticia| {
                    (
                        noticia.seq,
                        noticia.tick,
                        noticia.tipo.clone(),
                        noticia.id,
                        noticia.valor,
                    )
                })
                .collect(),
            self.seq_noticias,
        );
        mundo.restaurar_revision(self.revision);
        mundo.ultimo_fin = self.fin.clone();
        Ok(mundo)
    }

    /// Fichas por celda y entrada. `None` = cima (v≤30), que resuelve
    /// cada camino de carga: el crudo no tiene mapa y cae al fondo.
    fn casillas_como_mapa(
        &self,
    ) -> anyhow::Result<BTreeMap<(i32, i32, Option<u16>), CasillaRuntime>> {
        let mut casillas = BTreeMap::new();
        for guardada in &self.casillas {
            anyhow::ensure!(
                casillas
                    .insert(
                        (guardada.x, guardada.y, guardada.entrada),
                        CasillaRuntime {
                            tile: guardada.tile,
                            vars: guardada.vars.clone(),
                        },
                    )
                    .is_none(),
                "casilla duplicada en el save: ({}, {}, {:?})",
                guardada.x,
                guardada.y,
                guardada.entrada
            );
        }
        Ok(casillas)
    }

    pub fn to_string(&self) -> anyhow::Result<String> {
        serde_json::to_string(self).map_err(|error| anyhow::anyhow!("save JSON: {error}"))
    }

    pub fn from_str(texto: &str) -> anyhow::Result<Self> {
        let mut valor: serde_json::Value =
            serde_json::from_str(texto).map_err(|error| anyhow::anyhow!("save JSON inválido: {error}"))?;
        // Migración explícita v1–v3 → v4: en esos formatos la clave
        // `giro` de cada entidad era la agilidad; v4 la renombra y
        // `giro` pasa a ser la orientación. La clave se mueve a mano —
        // un alias silencioso dejaría el campo con dos significados.
        let version = valor["version"].as_u64().unwrap_or(0);
        if (1..=3).contains(&version)
            && let Some(entidades) = valor.get_mut("entidades").and_then(serde_json::Value::as_array_mut)
        {
            for entidad in entidades {
                if let Some(objeto) = entidad.as_object_mut()
                    && let Some(vieja) = objeto.remove("giro")
                {
                    objeto.insert("agilidad".to_string(), vieja);
                }
            }
        }
        // Migración explícita v≤69 → v70: los dos flags sueltos de bando
        // (`solo_mismo_bando`/`admite_mismo_bando`) se pliegan en la
        // política única `politica_blanco`; el campo viejo no se acepta
        // en el esquema actual ni en manifiestos nuevos.
        if version < 70 {
            migrar_politicas_v70(&mut valor);
        }
        serde_json::from_value(valor).map_err(|error| anyhow::anyhow!("save JSON inválido: {error}"))
    }
}

fn migrar_politica_ataque_v70(ataque: &mut serde_json::Value) {
    let Some(objeto) = ataque.as_object_mut() else {
        return;
    };
    let solo = objeto
        .remove("solo_mismo_bando")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let admite = objeto
        .remove("admite_mismo_bando")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !objeto.contains_key("politica_blanco") {
        let politica = if solo {
            "aliados"
        } else if admite {
            "todos"
        } else {
            "hostiles"
        };
        objeto.insert(
            "politica_blanco".to_string(),
            serde_json::Value::from(politica),
        );
    }
    if let Some(area) = objeto.get_mut("area") {
        migrar_politica_area_v70(area);
    }
}

fn migrar_politica_area_v70(area: &mut serde_json::Value) {
    let Some(objeto) = area.as_object_mut() else {
        return;
    };
    let Some(admite) = objeto.remove("admite_mismo_bando") else {
        return;
    };
    if objeto.contains_key("politica_blanco") {
        return;
    }
    if let Some(admite) = admite.as_bool() {
        objeto.insert(
            "politica_blanco".to_string(),
            serde_json::Value::from(if admite { "todos" } else { "hostiles" }),
        );
    }
}

fn migrar_politicas_v70(valor: &mut serde_json::Value) {
    if let Some(entidades) = valor
        .get_mut("entidades")
        .and_then(serde_json::Value::as_array_mut)
    {
        for entidad in entidades {
            let Some(torretas) = entidad
                .get_mut("torretas")
                .and_then(serde_json::Value::as_array_mut)
            else {
                continue;
            };
            for torreta in torretas {
                if let Some(ataque) = torreta.get_mut("ataque") {
                    migrar_politica_ataque_v70(ataque);
                }
            }
        }
    }
    if let Some(proyectiles) = valor
        .get_mut("proyectiles")
        .and_then(serde_json::Value::as_array_mut)
    {
        for proyectil in proyectiles {
            let Some(objeto) = proyectil.as_object_mut() else {
                continue;
            };
            let admite = objeto
                .remove("admite_mismo_bando")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !objeto.contains_key("politica_blanco") {
                objeto.insert(
                    "politica_blanco".to_string(),
                    serde_json::Value::from(if admite { "todos" } else { "hostiles" }),
                );
            }
        }
    }
    if let Some(plantillas) = valor
        .get_mut("plantillas_proy")
        .and_then(serde_json::Value::as_array_mut)
    {
        for plantilla in plantillas {
            if let Some(area) = plantilla.get_mut("al_expirar") {
                migrar_politica_area_v70(area);
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    use crate::mundo::{Colision, Cuerpo};

    #[test]
    fn la_carga_de_la_torreta_sobrevive_al_save() {
        let mut mundo = mundo_de_prueba();
        mundo.entidades[1].torretas[0].carga = 640;
        let save = SaveMvsr::guardar(&mundo);
        assert_eq!(save.entidades[1].torretas[0].carga, 640);
        let cargado = SaveMvsr::from_str(&save.to_string().unwrap())
            .unwrap()
            .cargar()
            .unwrap();
        assert_eq!(
            cargado.entidades()[1].torretas[0].carga, 640,
            "la carga a media arma viaja en v33"
        );
    }

    #[test]
    fn un_save_v32_sin_carga_lee_cero() {
        let mut mundo = mundo_de_prueba();
        mundo.entidades[1].torretas[0].carga = 410;
        let save = SaveMvsr::guardar(&mundo);
        let mut valor: serde_json::Value =
            serde_json::from_str(&save.to_string().unwrap()).unwrap();
        valor["version"] = serde_json::json!(32);
        for entidad in valor["entidades"].as_array_mut().unwrap() {
            let Some(torretas) = entidad
                .get_mut("torretas")
                .and_then(serde_json::Value::as_array_mut)
            else {
                continue;
            };
            for torreta in torretas {
                torreta.as_object_mut().unwrap().remove("carga");
            }
        }
        let cargado = SaveMvsr::from_str(&valor.to_string())
            .unwrap()
            .cargar()
            .unwrap();
        assert_eq!(
            cargado.entidades()[1].torretas[0].carga, 0,
            "v32 no tenía carga; el default es 0"
        );
    }

    #[test]
    fn la_carga_se_recorta_al_cargar_un_save_manipulado() {
        let mut mundo = mundo_de_prueba();
        mundo.entidades[1].torretas[0].carga = 5000;
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert_eq!(
            cargado.entidades()[1].torretas[0].carga, 1024,
            "el runtime recorta la carga a 0..=1024"
        );
    }

    fn mundo_de_prueba() -> Mundo {
        let mut mundo = Mundo::nuevo(7);
        let id = mundo.engendrar_def(
            Pos::desde_celda(2, 3),
            (1024, -512),
            "raton",
            Cuerpo {
                vel_max: 2560,
                agilidad: 512,
                fric: 64,
                hp: Some(3),
                radio: 500,
                giro: Some(64),
                avanza: true,
                bando: Some("azul".into()),
                perseguir: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["monturo".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                // Var de entidad (v7): estado y recorte viajan en el save.
                vars: std::collections::HashMap::from([(
                    "rondas".to_string(),
                    crate::mundo::VarDef { cuenta_regresiva: false, al_cero_entidad: None, init: 0, min: Some(0), max: Some(99) },
                )]),
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("pocion".to_string(), 2)]),
                )]),
                ..Cuerpo::nuevo()
            },
        );
        let _ = id;
        // Entidad con punto de disparo (v5): la def y el estado viajan.
        mundo.engendrar_def(
            Pos::desde_celda(10, 4),
            (0, 0),
            "monturo",
            Cuerpo {
                torretas: vec![Torreta {
                    offset: (512, 0),
                    giro: 64,
                    arco: Some((256, 512)),
                    canon: 128,
                    ataque: Some(crate::mundo::AtaqueDef {
                            id: "piedra".into(),
                            tipo: crate::mundo::TipoAtaque::Proyectil,
                            alcance: 8192,
                            cadencia: 10,
                            danio: 0,
                            canal: None,
                            colision: crate::mundo::Colision::Todo,
                            proyectil: Some("piedra".into()),
                            area: None,
                            centro: None,

                            carga: None,
                            dominios_ataque: None,
                            politica_blanco: crate::mundo::PoliticaBlanco::Todos,
                            empuje_tirador: 0,
                            cuesta_var: None,
                            cuesta_cantidad: 0,
                            cuesta_item: None,
                            cuesta_item_cantidad: 0,
                            efectos: Vec::new(),
                            engendra: None,
                            sin_los: false,
                            empuje_blanco: 0,
                        }),
                    objetivo: Some(crate::mundo::Objetivo::Cercano {
                        cercano: true,
                        en: vec!["raton".into()],
                        radio: None,
                        memoria: None,
                        radio_sin_los: Vec::new(),
                    }),
                    rumbo: 300,
                    cooldown: 6,
                    lock: Some(Id(0)),
                    cuando: Some(crate::vocabulario::events::Condition::Var {
                        var: "creditos".into(),
                        gte: Some(0),
                        lte: None,
                        scope: None,
                    }),
                    auto: false,
                    origen: None,
                    retorno: Some(9),
                    manual_rumbo: Some(300),
                    manual_ticks: 7,
                    ticks_sin_lock: 3,

                    cargando: false,

                    carga: 0,

                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    predecir: false,
                }],
                ..Cuerpo::nuevo()
            },
        );
        mundo.entidades[1].designacion = Some(Id(0));
        let plantillas = vec![ProyectilDef {
            efectos: Vec::new(),
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 4096,
            vel_inicial: None,
            acel: 0,
            ttl: 120,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: Some(crate::mundo::ImpactoArea { radio: 1024, danio: 2, celdas: None, falloff: None, dominios_ataque: None , efectos: vec![] , bloquea: false, politica_blanco: None, empuje_blanco: 0, detona_al_impactar: false }),
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
                    rebotes: 0,
            empuje_blanco: 0,
        }];
        let mut mundo = mundo
            .con_proyectiles(plantillas)
            .con_vars_globales(vec![(
                    "creditos".to_string(),
                    crate::mundo::VarDef { cuenta_regresiva: false, al_cero_entidad: None, init: 20, min: Some(0), max: Some(99) },
                )])
            .con_stocks(HashMap::from([(
                "azul".to_string(),
                HashMap::from([(
                    "chatarra".to_string(),
                    crate::mundo::VarDef { cuenta_regresiva: false, al_cero_entidad: None, init: 10, min: Some(0), max: Some(50) },
                )]),
            )]));
        // El giro a medias y el acelerador viajan en el save (v4).
        mundo.paso(&[
            crate::mundo::Orden::Rumbo { id: crate::mundo::Id(0), angulo: 300 },
            crate::mundo::Orden::Avance { id: crate::mundo::Id(0), nivel: 2560 },
            crate::mundo::Orden::Var {
                destino: crate::mundo::VarDestino::Global,
                nombre: "creditos".to_string(),
                op: crate::mundo::VarOp::Add,
                valor: 7,
            },
            crate::mundo::Orden::Var {
                destino: crate::mundo::VarDestino::Entidad(crate::mundo::Id(0)),
                nombre: "rondas".to_string(),
                op: crate::mundo::VarOp::Add,
                valor: 2,
            },
            crate::mundo::Orden::Var {
                destino: crate::mundo::VarDestino::Bando("azul".to_string()),
                nombre: "chatarra".to_string(),
                op: crate::mundo::VarOp::Add,
                valor: 7,
            },
            crate::mundo::Orden::MoverA {
                id: crate::mundo::Id(0),
                destino: Pos::desde_celda(6, 3).into(),
            },
        ]);
        mundo.paso(&[crate::mundo::Orden::Disparo {
            id: crate::mundo::Id(0),
            def: "piedra".to_string(),
            rumbo: (1024, 1024),
            torreta: 0,
        }]);
        if let Some(proyectil) = mundo.proyectiles.first_mut() {
            proyectil.politica_blanco = crate::mundo::PoliticaBlanco::Todos;
            proyectil.bando_dueño = Some("azul".into());
        }
        // Pasajero suspendido del monturo: el roundtrip lo conserva.
        mundo.entidades[0].ubicacion =
            crate::mundo::Ubicacion::DentroDe(crate::mundo::Id(1));
        mundo.entidades[1].pasajeros.push(crate::mundo::Id(0));
        mundo
    }

    #[test]
    fn guardar_y_cargar_roundtrip_bit_exacto() {
        let mundo = mundo_de_prueba();
        assert_ne!(mundo.entidades()[0].rumbo, 0, "el test debe ejercitar el facing");
        assert_ne!(mundo.entidades()[0].rumbo_deseado, 0, "el test debe ejercitar el deseado");
        assert!(
            mundo.entidades()[1].torretas[0].ataque.is_some(),
            "el test debe ejercitar el ataque declarado"
        );
        assert_eq!(mundo.vars().get("creditos"), Some(&27), "la var global ejercita el clip floor de la prueba");
        assert_eq!(mundo.entidades()[0].vars.get("rondas"), Some(&2), "la var de entidad ejercita su save propio");
        assert_eq!(
            mundo.stock_de("azul").and_then(|stock| stock.get("chatarra")),
            Some(&17),
            "el stock por bando ejercita su save propio"
        );
        assert!(
            !mundo.entidades()[0].camino.is_empty(),
            "la orden MoverA ejercita el camino en el save"
        );
        assert_eq!(
            mundo.entidades()[0]
                .contenedores
                .get("principal")
                .and_then(|bolsa| bolsa.get("pocion")),
            Some(&2),
            "la bolsa principal ejercita su save propio"
        );
        assert_eq!(
            mundo.entidades()[1].torretas[0].lock,
            Some(crate::mundo::Id(0)),
            "el test debe ejercitar el lock de punto"
        );
        assert_eq!(
            mundo.entidades()[1].designacion,
            Some(crate::mundo::Id(0)),
            "el test debe ejercitar la designación del actor (v58)"
        );
        assert_eq!(
            mundo.entidades()[1].torretas[0]
                .ataque
                .as_ref()
                .expect("ataque")
                .politica_blanco,
            crate::mundo::PoliticaBlanco::Todos,
            "el test debe ejercitar la política de blanco `todos` (v70)"
        );
        assert!(
            mundo
                .proyectiles
                .iter()
                .any(|p| p.politica_blanco == crate::mundo::PoliticaBlanco::Todos),
            "el test debe ejercitar la política de blanco `todos` en proyectil (v70)"
        );
        assert!(
            mundo.proyectiles.iter().any(|p| p.bando_dueño.is_some()),
            "el test debe ejercitar el bando del tirador en proyectil (v67)"
        );
        assert!(
            mundo.proyectiles.iter().all(|p| p.origen.is_some()),
            "el proyectil guarda su punto de nacimiento real (v59)"
        );
        assert_eq!(
            mundo.entidades()[0].memoria.objetivo,
            Some(crate::mundo::Id(1)),
            "el test debe ejercitar el lock de steering cercano"
        );
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        // `spawn_defs`/`cron` son registries runtime del faro — no
        // viajan en save (una recarga no puede producir más spawns);
        // el resto de la superficie persistible es bit-exacto.
        assert_eq!(cargado.spawn_defs.len(), 0);
        assert_eq!(cargado.cron.len(), 0);
        assert_eq!(cargado.tick, mundo.tick);
        assert_eq!(cargado.semilla, mundo.semilla);
        assert_eq!(cargado.siguiente_id, mundo.siguiente_id);
        assert_eq!(cargado.entidades, mundo.entidades);
        assert_eq!(cargado.proyectiles, mundo.proyectiles);
        assert_eq!(cargado.plantillas_proy, Vec::new(), "Las defs nunca viajan en el save");
        assert_eq!(cargado.nombres, mundo.nombres);
        assert_eq!(cargado.vars_globales_def, mundo.vars_globales_def);
        assert_eq!(cargado.vars, mundo.vars);
        assert_eq!(cargado.stocks_def, mundo.stocks_def);
        assert_eq!(cargado.stocks, mundo.stocks);
        assert_eq!(
            cargado.casillas_guardadas(),
            mundo.casillas_guardadas(),
            "las casillas sparse también sobreviven al roundtrip"
        );
        assert_eq!(cargado.revision(), mundo.revision());
    }

    #[test]
    fn save_v57_migra_lock_manual_a_designacion() {
        let mundo = mundo_de_prueba();
        let base: serde_json::Value =
            serde_json::from_str(&SaveMvsr::guardar(&mundo).to_string().unwrap()).unwrap();
        let cargar_con = |origen: &str| {
            let mut valor = base.clone();
            valor["version"] = serde_json::json!(57);
            for entidad in valor["entidades"].as_array_mut().unwrap() {
                let id = entidad["id"].as_u64();
                entidad.as_object_mut().unwrap().remove("designacion");
                if let Some(torretas) = entidad
                    .get_mut("torretas")
                    .and_then(serde_json::Value::as_array_mut)
                {
                    for torreta in torretas {
                        if id == Some(1) {
                            torreta
                                .as_object_mut()
                                .unwrap()
                                .insert("lock_origen".into(), serde_json::json!(origen));
                        }
                    }
                }
            }
            SaveMvsr::from_str(&valor.to_string())
                .unwrap()
                .cargar()
                .unwrap()
        };
        let manual = cargar_con("manual");
        assert_eq!(
            manual.entidades()[1].designacion,
            Some(Id(0)),
            "v57 manual migra al blanco de su lock como designación"
        );
        let auto = cargar_con("auto");
        assert_eq!(
            auto.entidades()[1].designacion, None,
            "v57 auto no crea designación manual"
        );
        let texto = SaveMvsr::guardar(&manual).to_string().unwrap();
        let valor: serde_json::Value = serde_json::from_str(&texto).unwrap();
        let entidad = valor["entidades"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == 1)
            .expect("monturo");
        assert_eq!(entidad["designacion"], 0);
        assert!(
            entidad["torretas"]
                .as_array()
                .unwrap()
                .iter()
                .all(|t| t.get("lock_origen").is_none()),
            "el escritor v58 no emite lock_origen"
        );
    }

    #[test]
    fn save_viejo_sin_politica_de_bando_ni_origen_lee_defaults() {
        let mundo = mundo_de_prueba();
        let mut valor: serde_json::Value =
            serde_json::from_str(&SaveMvsr::guardar(&mundo).to_string().unwrap()).unwrap();
        valor["version"] = serde_json::json!(55);
        for entidad in valor["entidades"].as_array_mut().unwrap() {
            entidad.as_object_mut().unwrap().remove("designacion");
            let Some(torretas) = entidad
                .get_mut("torretas")
                .and_then(serde_json::Value::as_array_mut)
            else {
                continue;
            };
            for torreta in torretas {
                if let Some(ataque) = torreta
                    .get_mut("ataque")
                    .and_then(serde_json::Value::as_object_mut)
                {
                    ataque.remove("politica_blanco");
                }
            }
        }
        if let Some(proyectiles) = valor["proyectiles"].as_array_mut() {
            for proyectil in proyectiles {
                proyectil.as_object_mut().unwrap().remove("politica_blanco");
            }
        }
        let cargado = SaveMvsr::from_str(&valor.to_string())
            .unwrap()
            .cargar()
            .unwrap();
        assert_eq!(
            cargado.entidades()[1].torretas[0]
                .ataque
                .as_ref()
                .expect("ataque")
                .politica_blanco,
            crate::mundo::PoliticaBlanco::Hostiles,
            "v55 sin campo = solo hostiles"
        );
        assert_eq!(
            cargado.entidades()[1].designacion, None,
            "v55 sin `designacion` ni `lock_origen` manual = sin designación"
        );
        assert!(
            cargado
                .proyectiles
                .iter()
                .all(|p| p.politica_blanco == crate::mundo::PoliticaBlanco::Hostiles),
            "v55 sin campo en proyectil = solo hostiles"
        );
    }

    #[test]
    fn la_revision_sobrevive_a_cargar_y_no_sube_por_cargar() {
        let mut mundo = Mundo::nuevo(7);
        mundo.engendrar_def(
            Pos::new(1024, 1024),
            (256, 0),
            "mueve",
            crate::Cuerpo::nuevo(),
        );
        let mut mundo = mundo.con_foto_inicial();
        mundo.paso(&[]);
        let antes = mundo.revision();
        assert!(antes > 0, "el paso con velocidad mueve la revisión");
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();

        let mut cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert_eq!(cargado.revision(), antes, "cargar conserva la revisión");
        cargado.paso(&[]);
        assert_eq!(
            cargado.revision(),
            antes + 1,
            "el primer paso tras cargar cuenta una mutación, no el baseline"
        );

        let sobre = SaveMvsr::from_str(&texto).unwrap();
        let mut sobre_manifiesto = sobre.cargar_sobre(Mundo::nuevo(7)).unwrap();
        assert_eq!(sobre_manifiesto.revision(), antes, "cargar_sobre conserva la revisión");
        sobre_manifiesto.paso(&[]);
        assert_eq!(sobre_manifiesto.revision(), antes + 1);
    }

    #[test]
    fn el_catalogo_de_tiles_es_contenido_y_sobrevive_al_cargar_sobre() {
        let catalogo = std::collections::BTreeMap::from([(
            1,
            crate::TileDef {
                id: "piso".into(),
                blocks: false,
                casilla: None,
                efecto: None,
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        )]);
        let base = Mundo::nuevo(7).con_tiles(catalogo.clone());
        let texto = SaveMvsr::guardar(&base).to_string().unwrap();
        assert!(
            !texto.contains("\"tiles\""),
            "el catálogo no viaja en el save"
        );
        let crudo = SaveMvsr::from_str(&texto).unwrap();
        assert!(crudo.cargar().unwrap().tiles().is_empty());
        let recargado = crudo.cargar_sobre(base).unwrap();
        assert_eq!(recargado.tiles(), &catalogo);
    }

    #[test]
    fn casilla_guardada_rechaza_tile_null() {
        let texto = r#"{"tipo":"mvsr-save","version":28,"tick":0,"semilla":7,"siguiente_id":0,"rng_estado":1,"entidades":[],"casillas":[{"x":1,"y":2,"tile":null}]}"#;
        assert!(SaveMvsr::from_str(texto).is_err(), "el schema no admite null");
    }

    fn mundo_de_dos_estratos() -> Mundo {
        use crate::mapa::Mapa;
        let mut tiles = crate::TileCatalog::new();
        tiles.insert(
            1,
            crate::TileDef {
                id: "piso".into(),
                ..Default::default()
            },
        );
        tiles.insert(
            2,
            crate::TileDef {
                id: "techo".into(),
                ..Default::default()
            },
        );
        tiles.insert(
            3,
            crate::TileDef {
                id: "bloque".into(),
                blocks: true,
                ..Default::default()
            },
        );
        let mapa = Mapa::desde_planos(2, 1, vec![vec![1, 1], vec![2, 2]], vec![false, false]);
        Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles)
    }

    #[test]
    fn el_save_conserva_la_entrada_de_la_pila() {
        let mut mundo = mundo_de_dos_estratos();
        mundo.set_tile_en(0, 0, 0, 3).unwrap();
        assert_eq!(mundo.tile_en(0, 0, 0), Some(3));
        assert_eq!(mundo.tile_actual(0, 0), Some(2));

        let save = SaveMvsr::guardar(&mundo);
        assert_eq!(save.version, VERSION);

        assert_eq!(save.casillas.len(), 1);
        assert_eq!(save.casillas[0].entrada, Some(0));
        let texto = save.to_string().unwrap();
        assert!(texto.contains("\"entrada\":0"), "la entrada viaja explícita");

        // Camino crudo: la ficha conserva su entrada aunque no haya mapa.
        let crudo = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert_eq!(crudo.casillas_guardadas()[0].0, (0, 0, 0));

        // Sobre el manifiesto: el override vuelve a su capa.
        let recargado = save.cargar_sobre(mundo_de_dos_estratos()).unwrap();
        assert_eq!(recargado.tile_en(0, 0, 0), Some(3));
        assert_eq!(recargado.tile_actual(0, 0), Some(2), "la cima sigue intacta");
    }

    #[test]
    fn el_save_conserva_el_danio_a_celdas() {
        use crate::mundo::{DanioCelda, FalloffArea, ImpactoArea};
        let plantilla = crate::mundo::ProyectilDef {
            efectos: Vec::new(),
            hereda_velocidad: 0,
            id: "carga".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 10,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: crate::mundo::Colision::Todo,
            al_expirar: Some(ImpactoArea {
                radio: 1024,
                danio: 0,
                celdas: Some(DanioCelda {
                    var: "vida".into(),
                    danio: 2,
                    canal: None,
                }),
                falloff: Some(FalloffArea { piso: 50 }),
                dominios_ataque: None,

                efectos: vec![],

                bloquea: false,
                politica_blanco: None,
                empuje_blanco: 0,
                detona_al_impactar: false,
            }),
            al_impactar: Some(DanioCelda {
                var: "vida".into(),
                danio: 1,
                canal: None,
            }),
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
                    rebotes: 0,
            empuje_blanco: 0,
        };
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla.clone()]);
        mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "tirador",
            crate::Cuerpo {
                torretas: vec![crate::mundo::Torreta {
                    offset: (0, 0),
                    giro: 1024,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "golpe".into(),
                        tipo: crate::mundo::TipoAtaque::Instantaneo,
                        alcance: 1024,
                        cadencia: 10,
                        danio: 1,
                        canal: None,
                        colision: crate::mundo::Colision::Todo,
                        proyectil: None,
                        area: Some(ImpactoArea {
                            radio: 1024,
                            danio: 0,
                            celdas: Some(DanioCelda {
                                var: "vida".into(),
                                danio: 1,
                                canal: None,
                            }),
                            falloff: None,
                            dominios_ataque: None,

                            efectos: vec![],

                            bloquea: false,
                            politica_blanco: None,
                            empuje_blanco: 0,
                            detona_al_impactar: false,
                        }),
                        centro: Some(crate::mundo::CentroArea::Objetivo),

                        carga: None,
                        dominios_ataque: Some(2),

                        empuje_tirador: 0,
                        cuesta_var: None,
                        cuesta_cantidad: 0,
                        cuesta_item: None,
                        cuesta_item_cantidad: 0,
                        politica_blanco: Default::default(),
            efectos: Vec::new(),
                        engendra: None,
                        sin_los: false,
            empuje_blanco: 0,
        }),
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                    auto: true,
                    origen: None,
                    retorno: None,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,

                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    predecir: false,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let save = SaveMvsr::guardar(&mundo);
        assert_eq!(save.version, VERSION);

        let texto = save.to_string().unwrap();
        let cargado = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(Mundo::nuevo(7).con_proyectiles(vec![plantilla.clone()]))
            .unwrap();
        let recuperada = &cargado.plantillas_proy()[0];
        assert_eq!(recuperada.al_impactar, plantilla.al_impactar);
        assert_eq!(
            recuperada
                .al_expirar
                .as_ref()
                .and_then(|area| area.celdas.as_ref()),
            plantilla
                .al_expirar
                .as_ref()
                .and_then(|area| area.celdas.as_ref())
        );
        assert_eq!(
            recuperada.al_expirar, plantilla.al_expirar,
            "el falloff viaja en el save (v37) y vuelve intacto"
        );
        let ataque = cargado.entidades()[0]
            .torretas[0]
            .ataque
            .as_ref()
            .expect("la torreta viaja en el save");
        assert_eq!(
            ataque
                .area
                .as_ref()
                .and_then(|area| area.celdas.as_ref())
                .map(|celdas| (celdas.var.as_str(), celdas.danio)),
            Some(("vida", 1)),
            "el área de celdas de un ataque viaja en el save"
        );
        assert_eq!(
            ataque.dominios_ataque,
            Some(2),
            "la máscara de dominios del ataque viaja en el save (v38+)"
        );
    }

    #[test]
    fn cargar_sobre_rehidrata_la_mascara_desde_el_manifiesto() {
        // Regresión: un save anterior
        // a declarar `dominios_ataque` no debe conservar la ausencia al
        // cargar sobre un manifiesto que sí la declara.
        let ataque_con = |mascara: Option<u64>| crate::mundo::AtaqueDef {
            id: "aa".into(),
            tipo: crate::mundo::TipoAtaque::Instantaneo,
            alcance: 8192,
            cadencia: 5,
            danio: 1,
            canal: None,
            colision: crate::mundo::Colision::SoloObjetivo,
            proyectil: None,
            area: None,
            centro: None,
            carga: None,
            dominios_ataque: mascara,

            empuje_tirador: 0,
            cuesta_var: None,
            cuesta_cantidad: 0,
            cuesta_item: None,
            cuesta_item_cantidad: 0,
            politica_blanco: Default::default(),
            efectos: Vec::new(),
            engendra: None,
            sin_los: false,
            empuje_blanco: 0,
        };
        let cuerpo_con = |mascara: Option<u64>| crate::Cuerpo {
            hp: Some(10),
            torretas: vec![crate::mundo::Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(ataque_con(mascara)),
                objetivo: None,
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                cargando: false,
                carga: 0,

                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                predecir: false,
            }],
            ..crate::Cuerpo::nuevo()
        };
        let mut viejo = Mundo::nuevo(7);
        viejo.engendrar_def(Pos::new(1024, 1024), (0, 0), "canon", cuerpo_con(None));
        let save = SaveMvsr::guardar(&viejo);
        let mut fresco = Mundo::nuevo(7);
        fresco.spawn_defs.insert("canon".into(), cuerpo_con(Some(2)));
        let cargado = save.cargar_sobre(fresco).expect("carga sobre manifiesto nuevo");
        assert_eq!(
            cargado.entidades()[0].torretas[0]
                .ataque
                .as_ref()
                .expect("el ataque viaja")
                .dominios_ataque,
            Some(2),
            "la máscara se rehidrata desde la def fresca"
        );
    }

    #[test]
    fn cargar_sobre_rehidrata_campos_de_giro_desde_la_def() {
        let mut viejo = Mundo::nuevo(7);
        viejo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "nave",
            crate::Cuerpo {
                giro: Some(5),
                avanza: true,
                vel_max: 512,
                ..crate::Cuerpo::nuevo()
            },
        );
        let save = SaveMvsr::guardar(&viejo);
        let mut fresco = Mundo::nuevo(7);
        fresco.spawn_defs.insert(
            "nave".into(),
            crate::Cuerpo {
                giro: Some(9),
                avanza: true,
                vel_max: 512,
                giro_en_sitio: false,
                vel_giro: Some(123),
                giro_por_velocidad: vec![(0, 1024), (512, 512)],
                desviacion_max: 200,
                masa: 50,
                exposicion_pasajeros: 75,
                blindaje_direccional: crate::mundo::BlindajeDireccional {
                    frente: 40,
                    costado: 110,
                    espalda: 200,
                },
                ..crate::Cuerpo::nuevo()
            },
        );
        let cargado = save.cargar_sobre(fresco).expect("carga sobre manifiesto nuevo");
        let e = &cargado.entidades()[0];
        assert!(!e.giro_en_sitio);
        assert_eq!(e.vel_giro, Some(123));
        assert_eq!(e.giro_por_velocidad, vec![(0, 1024), (512, 512)]);
        assert_eq!(e.desviacion_max, 200);
        assert_eq!(e.masa, 50);
        assert_eq!(e.exposicion_pasajeros, 75);
        assert_eq!(
            e.blindaje_direccional,
            crate::mundo::BlindajeDireccional {
                frente: 40,
                costado: 110,
                espalda: 200,
            }
        );
    }

    #[test]
    fn el_save_v30_sin_entrada_cae_en_la_cima() {
        let texto = r#"{"tipo":"mvsr-save","version":30,"tick":0,"semilla":7,"siguiente_id":0,"rng_estado":1,"entidades":[],"casillas":[{"x":0,"y":0,"tile":3}]}"#;
        let save = SaveMvsr::from_str(texto).unwrap();
        let mundo = save.cargar_sobre(mundo_de_dos_estratos()).unwrap();
        assert_eq!(mundo.tile_en(0, 0, 1), Some(3), "sin entrada = cima");
        assert_eq!(mundo.tile_en(0, 0, 0), Some(1), "la base queda virgen");
        assert!(
            mundo.mapa().unwrap().es_solida(0, 0),
            "el tile bloqueante de la cima sí cuenta"
        );
    }

    #[test]
    fn una_ficha_sin_entrada_y_otra_en_la_cima_es_duplicada() {
        let texto = r#"{"tipo":"mvsr-save","version":31,"tick":0,"semilla":7,"siguiente_id":0,"rng_estado":1,"entidades":[],"casillas":[{"x":0,"y":0,"tile":1},{"x":0,"y":0,"entrada":1,"tile":2}]}"#;
        let save = SaveMvsr::from_str(texto).unwrap();
        assert!(
            save.cargar_sobre(mundo_de_dos_estratos()).is_err(),
            "ausente y cima explícita son la misma ficha"
        );
    }

    #[test]
    fn la_version_del_save_y_sus_campos_estan_en_el_schema() {
        let ruta = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/schemas/mvsr-save.schema.json");
        let texto = std::fs::read_to_string(ruta).expect("schema legible");
        let schema: serde_json::Value = serde_json::from_str(&texto).expect("schema JSON");
        let versiones = schema["properties"]["version"]["enum"]
            .as_array()
            .expect("enum de versiones");
        let save = SaveMvsr::guardar(&mundo_de_prueba());
        assert!(
            versiones
                .iter()
                .any(|version| version.as_u64() == Some(save.version as u64)),
            "la versión {} debe estar en el schema",
            save.version
        );
        assert!(
            schema["properties"]["revision"].is_object(),
            "el schema declara revision (v17)"
        );
        assert!(
            schema["properties"]["fin"].is_object(),
            "el schema declara fin (v18)"
        );
        assert!(
            schema["properties"]["plantillas_proy"]["items"]["properties"]["al_expirar"]
                .is_object(),
            "el schema declara al_expirar (v25)"
        );
        assert_eq!(
            schema["properties"]["plantillas_proy"]["items"]["properties"]["al_expirar"]
                ["properties"]["danio"]["minimum"],
            0,
            "`al_expirar` acepta danio 0 con celdas"
        );
        assert!(
            schema["properties"]["plantillas_proy"]["items"]["properties"]["al_expirar"]
                ["anyOf"]
                .is_array(),
            "`al_expirar` exige danio > 0 o celdas"
        );
        assert!(
            schema["properties"]["plantillas_proy"]["items"]["properties"]["al_impactar"]
                .is_object(),
            "el schema declara al_impactar (v32)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["carga"].is_object(),
            "el schema declara carga (v33)"
        );
        assert_eq!(
            schema["$defs"]["torretaGuardada"]["properties"]["carga"]["maximum"],
            1024,
            "la carga va de 0 a 1024"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"]["carga"]
                .is_object(),
            "el schema declara la curva de carga del ataque"
        );
        assert!(
            schema["properties"]["plantillas_proy"]["items"]["properties"]["al_expirar"]
                ["properties"]["celdas"]
                .is_object(),
            "el schema declara las celdas del área (v32)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["cuando"].is_object(),
            "el schema declara la guarda de torreta (v26)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["auto"].is_object(),
            "el schema declara el auto de torreta (v27)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["predecir"].is_object(),
            "el schema declara el apuntado predictivo opt-in de torreta (v76)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["origen"].is_object(),
            "el schema declara el origen del arma (v30)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["descanso"].is_object(),
            "el schema declara el descanso de torreta (v60)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["descanso"]["properties"]["apertura"]
                .is_object(),
            "el schema declara la apertura propia del descanso (v61)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["descanso_dir"].is_object(),
            "el schema declara el sentido del barrido de descanso (v60)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["descanso_pausa"].is_object(),
            "el schema declara la pausa del barrido de descanso (v60)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"]["area"]
                .is_object(),
            "el schema declara el área instantánea (v30)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"]["centro"]
                .is_object(),
            "el schema declara el centro del área (v30)"
        );
        assert_eq!(
            schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"]
                ["danio"]["minimum"],
            0,
            "el schema acepta el `danio: 0` que guarda un ataque de proyectil"
        );
        assert!(
            schema["properties"]["casillas"]["items"]["properties"]["vars"].is_object(),
            "el schema declara las vars sparse de casilla (v28)"
        );
        assert!(
            schema["properties"]["casillas"]["items"]["properties"]["entrada"].is_object(),
            "el schema declara la entrada de la pila (v31)"
        );
        assert!(
            schema["properties"]["drops"]["items"]["properties"]["items"].is_object(),
            "el schema declara los drops por celda (v29)"
        );
        assert!(
            schema["properties"]["proyectiles"]["items"]["properties"]["origen"].is_object(),
            "el schema declara el origen de nacimiento del proyectil (v59)"
        );
        assert!(
            schema["properties"]["proyectiles"]["items"]["properties"]["rebotes_restantes"].is_object(),
            "el schema declara los rebotes restantes del proyectil (v73)"
        );
        assert!(
            schema["properties"]["plantillas_proy"]["items"]["properties"]["rebotes"].is_object(),
            "el schema declara rebotes en plantillas legacy (v73)"
        );
        assert!(
            schema["properties"]["proyectiles"]["items"]["properties"]["empuje_blanco"]
                .is_object(),
            "el schema declara empuje_blanco en el proyectil en vuelo (v74)"
        );
        assert_eq!(
            schema["properties"]["proyectiles"]["items"]["properties"]["empuje_blanco"]
                ["maximum"],
            8192,
            "el empuje del proyectil se acota a ±8192"
        );
        assert!(
            schema["properties"]["plantillas_proy"]["items"]["properties"]["empuje_blanco"]
                .is_object(),
            "el schema declara empuje_blanco en plantillas legacy (v74)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"]
                ["empuje_blanco"]
                .is_object(),
            "el schema declara empuje_blanco en el ataque guardado (v74)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"]["area"]
                ["properties"]["empuje_blanco"]
                .is_object(),
            "el schema declara empuje_blanco en el área guardada (v74)"
        );
        assert!(
            schema["properties"]["proyectiles"]["items"]["properties"]["detona_al_impactar"]
                .is_object(),
            "el schema declara detona_al_impactar en el proyectil en vuelo (v75)"
        );
        assert!(
            schema["properties"]["plantillas_proy"]["items"]["properties"]["al_expirar"]
                ["properties"]["detona_al_impactar"]
                .is_object(),
            "el schema declara detona_al_impactar en al_expirar legacy (v75)"
        );
        assert!(
            schema["properties"]["proyectiles"]["items"]["properties"]["bando_dueño"].is_object(),
            "el schema declara el bando del tirador del proyectil (v67)"
        );
        assert_eq!(
            schema["properties"]["proyectiles"]["items"]["properties"]["politica_blanco"]["enum"],
            serde_json::json!(["hostiles", "aliados", "todos"]),
            "el schema declara la política única del proyectil (v70)"
        );
        assert!(
            schema["properties"]["proyectiles"]["items"]["properties"]["efectos"].is_object(),
            "el schema declara los efectos de impacto del proyectil (v70)"
        );
        assert!(
            schema["$defs"]["efecto"]["properties"]["inmediato"].is_object(),
            "el schema declara `inmediato` en el EfectoDef canónico"
        );
        assert_eq!(
            schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"]
                ["politica_blanco"]["enum"],
            serde_json::json!(["hostiles", "aliados", "todos"]),
            "el schema declara la política única del ataque guardado (v70)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"]["engendra"]
                .is_object(),
            "el schema declara `engendra` en el ataque guardado (v71)"
        );
        assert!(
            schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"]["sin_los"]
                .is_object(),
            "el schema declara `sin_los` en el ataque guardado (v71)"
        );
        assert!(
            schema["$defs"]["objetivo"]["anyOf"][1]["properties"]["radio_sin_los"].is_object(),
            "el schema declara `radio_sin_los` en el selector guardado (v71)"
        );
        let intencion = &schema["properties"]["entidades"]["items"]["properties"]["memoria"]
            ["properties"]["intencion"];
        assert_eq!(
            intencion["properties"]["intencion"]["enum"],
            serde_json::json!(["quieto", "perseguir", "huir", "volver", "mantener"]),
            "el schema declara la intención mantener (v77)"
        );
        assert!(
            intencion["properties"]["min"].is_object()
                && intencion["properties"]["max"].is_object()
                && intencion["properties"]["retrocede"].is_object(),
            "el schema declara min/max/retrocede de mantener (v77)"
        );
    }

    #[test]
    fn el_log_sobrevive_al_save_y_cargar_sobre() {
        let mut mundo = Mundo::nuevo(7);
        mundo.encolar_noticia("muerte", 42);
        mundo.encolar_noticia("aparicion", 43);
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        let noticias: Vec<_> = cargado.noticias().cloned().collect();
        assert_eq!(noticias.len(), 2);
        assert_eq!(noticias[0].tipo, "muerte");
        assert_eq!(noticias[1].id, 43);
        assert_eq!(cargado.ultima_seq_noticia(), 2);

        let sobre = SaveMvsr::from_str(&texto).unwrap();
        let sobre_manifiesto = sobre.cargar_sobre(Mundo::nuevo(7)).unwrap();
        assert_eq!(sobre_manifiesto.ultima_seq_noticia(), 2);
        assert_eq!(sobre_manifiesto.noticias().count(), 2);
    }

    #[test]
    fn el_primer_fin_sobrevive_al_save_y_cargar_sobre() {
        let mut mundo = mundo_de_prueba();
        mundo.ultimo_fin = Some(FinEstado {
            victoria: true,
            mensaje: "victoria".into(),
        });
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert_eq!(cargado.ultimo_fin, mundo.ultimo_fin);
        let fin = crate::faro::FinJuego::default();
        assert!(
            cargado.fin_declarado(&fin).expect("fin guardado").victoria,
            "el latch devuelve el fin del sobre, no reevalúa"
        );

        let sobre = SaveMvsr::from_str(&texto).unwrap();
        let sobre_manifiesto = sobre.cargar_sobre(Mundo::nuevo(7)).unwrap();
        assert_eq!(sobre_manifiesto.ultimo_fin, mundo.ultimo_fin);
    }

    #[test]
    fn el_save_v3_restaura_proyectiles_y_plantillas() {
        let mundo = mundo_de_prueba();
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert_eq!(cargado.proyectiles().len(), 1);
        assert_eq!(cargado.proyectiles()[0].def_id, "piedra");
        assert!(cargado.plantillas_proy().is_empty(), "Las defs nunca viajan en el save");
        assert_eq!(cargado.entidades()[0].hp, Some(3));
        assert_eq!(cargado.entidades()[0].radio, 500);
    }

    #[test]
    fn cargar_rechaza_version_y_tipo_ajenos() {
        let mut save = SaveMvsr::guardar(&mundo_de_prueba());
        save.version = 99;
        assert!(save.cargar().is_err());
        save = SaveMvsr::guardar(&mundo_de_prueba());
        save.tipo = "save".into();
        assert!(save.cargar().is_err());
    }

    #[test]
    fn el_drop_del_suelo_migra_al_mapa_y_el_v29_no_escribe_es_drop() {
        let texto = r#"{"tipo":"mvsr-save","version":28,"tick":0,"semilla":7,"siguiente_id":1,"rng_estado":9,"entidades":[{"id":0,"x":0,"y":0,"vx":0,"vy":0,"es_drop":true,"contenedores":{"principal":{"rama":1}}}]}"#;
        let mundo = SaveMvsr::from_str(texto).unwrap().cargar().unwrap();
        assert!(mundo.entidades().is_empty(), "el drop no queda en el censo");
        assert_eq!(mundo.drops_en(0, 0).len(), 1);
        assert_eq!(mundo.drops_en(0, 0)[0].item, "rama");
        assert_eq!(mundo.drops_en(0, 0)[0].count, 1);
        let guardado = SaveMvsr::guardar(&mundo).to_string().unwrap();
        assert!(!guardado.contains("\"es_drop\""), "{guardado}");
        assert!(guardado.contains("\"drops\""), "{guardado}");
        let viejo = r#"{"tipo":"mvsr-save","version":1,"tick":0,"semilla":7,"siguiente_id":1,"rng_estado":9,"entidades":[{"id":0,"x":0,"y":0,"vx":0,"vy":0}]}"#;
        let mundo = SaveMvsr::from_str(viejo).unwrap().cargar().unwrap();
        assert!(mundo.drops_en(0, 0).is_empty());
    }

    #[test]
    fn carga_de_save_v1_acepta_y_reproduce() {
        // Un save v1 real (sin campos nuevos) se acepta con defaults.
        let texto = r#"{"tipo":"mvsr-save","version":1,"tick":3,"semilla":7,"siguiente_id":2,"rng_estado":12345,"entidades":[{"id":0,"x":2048,"y":3072,"vx":1024,"vy":512},{"id":1,"x":10240,"y":4096,"vx":0,"vy":0}]}"#;
        let save = SaveMvsr::from_str(texto).unwrap();
        let mundo = save.cargar().unwrap();
        assert_eq!(mundo.tick(), 3);
        assert_eq!(mundo.entidades().len(), 2);
        assert_eq!(mundo.entidades()[0].agilidad, 1024);
        assert_eq!(mundo.entidades()[0].giro, None);
        assert_eq!(mundo.entidades()[0].avanza, false);
        assert_eq!(mundo.entidades()[0].vel_max, 0);
        assert_eq!(mundo.entidades()[0].hp, None);
        assert_eq!(mundo.entidades()[0].radio, 409);
    }

    #[test]
    fn el_save_v3_migra_la_clave_giro_a_agilidad() {
        // En v1–v3 la clave `giro` era la agilidad: la migración la
        // mueve a mano (sin alias silencioso) y la orientación no existía.
        let texto = r#"{"tipo":"mvsr-save","version":3,"tick":1,"semilla":7,"siguiente_id":1,"rng_estado":9,"entidades":[{"id":0,"x":2048,"y":3072,"vx":0,"vy":0,"giro":128}]}"#;
        let save = SaveMvsr::from_str(texto).unwrap();
        let mundo = save.cargar().unwrap();
        assert_eq!(mundo.entidades()[0].agilidad, 128);
        assert_eq!(mundo.entidades()[0].giro, None);
        assert_eq!(mundo.entidades()[0].rumbo, 0);
        assert_eq!(mundo.entidades()[0].avanza, false);
    }

    #[test]
    fn carga_de_save_v5_acepta_perseguir_el_string_como_fijo() {
        // v5 guarda `perseguir` como string plano: v6 lo carga como
        // Objetivo::Fijo (untagged), sin migración — misma forma en disco.
        let texto = r#"{"tipo":"mvsr-save","version":5,"tick":1,"semilla":7,"siguiente_id":2,"rng_estado":9,"entidades":[{"id":0,"x":2048,"y":3072,"vx":0,"vy":0,"perseguir":"raton"}]}"#;
        let save = SaveMvsr::from_str(texto).unwrap();
        let mundo = save.cargar().unwrap();
        assert_eq!(
            mundo.entidades()[0].perseguir,
            Some(crate::mundo::Objetivo::Fijo("raton".into()))
        );
        assert_eq!(mundo.entidades()[0].memoria.objetivo, None);

        // y el v4 with defaults de v6: objetivo ausente, locks None, target None.
        let texto = r#"{"tipo":"mvsr-save","version":4,"tick":1,"semilla":7,"siguiente_id":1,"rng_estado":9,"entidades":[{"id":0,"x":2048,"y":3072,"vx":0,"vy":0,"agilidad":128}],"proyectiles":[{"def_id":"piedra","x":2048,"y":3072,"vx":1024,"vy":0,"danio":1,"ttl":10,"radio":128}]}"#;
        let save = SaveMvsr::from_str(texto).unwrap();
        let mundo = save.cargar().unwrap();
        assert_eq!(mundo.entidades()[0].torretas.len(), 0);
        assert_eq!(mundo.proyectiles()[0].dueño, None);
        assert_eq!(mundo.proyectiles()[0].origen, None, "save viejo sin origen de nacimiento");
        assert_eq!(mundo.proyectiles()[0].target, None);
    }

    #[test]
    fn el_save_v20_migra_el_lock_a_la_memoria() {
        // v20 no tiene `memoria`: el `perseguir_lock` viaja en el sobre y
        // al cargar se mueve a `memoria.objetivo`; la casa cae a la
        // posición guardada (el origen real no está en el save viejo).
        let texto = r#"{"tipo":"mvsr-save","version":20,"tick":1,"semilla":7,"siguiente_id":2,"rng_estado":9,"entidades":[{"id":0,"x":0,"y":0,"vx":0,"vy":0,"perseguir_lock":1},{"id":1,"x":1024,"y":0,"vx":0,"vy":0}]}"#;
        let mundo = SaveMvsr::from_str(texto).unwrap().cargar().unwrap();
        assert_eq!(mundo.entidades()[0].memoria.objetivo, Some(Id(1)));
        assert_eq!(mundo.entidades()[0].memoria.amenaza, None);
        assert_eq!(mundo.entidades()[0].memoria.casa, Some(Pos::new(0, 0)));
    }

    #[test]
    fn el_save_v22_con_hp_sobre_el_max_no_pierde_vida() {
        // El QA guardó hp 14 con un manifiesto anterior; al cargar con el
        // hp_max 10 del def no se le puede recortar la vida (el vendaje
        // le bajaba 4). El tope se eleva a la vida guardada.
        let mut base = Mundo::nuevo(7);
        base.registrar_spawn_def(
            "x".into(),
            crate::mundo::Cuerpo {
                hp: Some(10),
                hp_max: Some(10),
                ..crate::mundo::Cuerpo::nuevo()
            },
        );
        let texto = r#"{"tipo":"mvsr-save","version":22,"tick":1,"semilla":7,"siguiente_id":1,"rng_estado":9,"entidades":[{"id":0,"x":0,"y":0,"vx":0,"vy":0,"hp":14,"def":"x"}]}"#;
        let save = SaveMvsr::from_str(texto).unwrap();
        let mut mundo = save.cargar_sobre(base).unwrap();
        let entidad = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == Id(0))
            .expect("la entidad vive");
        assert_eq!(entidad.hp, Some(14));
        assert_eq!(entidad.hp_max, Some(14), "el tope no recorta la vida");
        mundo.curar(Id(0), 1);
        let entidad = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == Id(0))
            .expect("la entidad vive");
        assert_eq!(entidad.hp, Some(14), "curar no la baja");
    }

    #[test]
    fn el_save_v21_carga_memoria_sin_intencion() {
        // v21 tiene `memoria` pero no `intencion`: el default es
        // `Quieto`; el resto de los slots se conserva.
        let texto = r#"{"tipo":"mvsr-save","version":21,"tick":1,"semilla":7,"siguiente_id":2,"rng_estado":9,"entidades":[{"id":0,"x":0,"y":0,"vx":0,"vy":0,"memoria":{"objetivo":1,"casa":[0,0]}},{"id":1,"x":1024,"y":0,"vx":0,"vy":0}]}"#;
        let mundo = SaveMvsr::from_str(texto).unwrap().cargar().unwrap();
        assert_eq!(mundo.entidades()[0].memoria.objetivo, Some(Id(1)));
        assert_eq!(
            mundo.entidades()[0].memoria.intencion,
            crate::mundo::Intencion::Quieto
        );
    }

    #[test]
    fn save_v23_con_plantilla_muerta_hereda_el_ataque_del_def() {
        // Un juego perdió sus plantillas en un save v23 que migra
        // `disparar` a `Proyectil("mordida")` apunta a un id que el
        // manifiesto ya no declara. Debe caer al ataque nuevo del def,
        // no quedarse con un ataque que no resuelve.
        let mut manifiesto = Mundo::nuevo(1);
        manifiesto.spawn_defs.insert(
            "lobo".into(),
            Cuerpo {
                torretas: vec![Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "mordida".into(),
                        tipo: crate::mundo::TipoAtaque::Instantaneo,
                        alcance: 1024,
                        cadencia: 20,
                        danio: 1,
                        canal: None,
                        colision: crate::mundo::Colision::Todo,
                        proyectil: None,
                        area: None,
                        centro: None,

                        carga: None,
                        dominios_ataque: None,

                        empuje_tirador: 0,
                        cuesta_var: None,
                        cuesta_cantidad: 0,
                        cuesta_item: None,
                        cuesta_item_cantidad: 0,
                        politica_blanco: Default::default(),
            efectos: Vec::new(),
                        engendra: None,
                        sin_los: false,
            empuje_blanco: 0,
        }),
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                                auto: true,
    origen: None,
    retorno: None,
    manual_rumbo: None,
    manual_ticks: 0,
    ticks_sin_lock: 0,

    cargando: false,

    carga: 0,

    descanso: None,
    descanso_dir: 0,
    descanso_pausa: 0,
                    predecir: false,
}],
                ..Cuerpo::nuevo()
            },
        );
        let texto = r#"{"tipo":"mvsr-save","version":23,"tick":0,"semilla":1,"siguiente_id":1,"rng_estado":1,"entidades":[{"id":0,"x":1024,"y":1024,"vx":0,"vy":0,"def":"lobo","torretas":[{"offset":[0,0],"giro":0,"canon":0,"disparar":{"plantilla":"mordida","rango":2048,"cooldown":20},"rumbo":0,"cooldown":0}]}]}"#;
        let mundo = SaveMvsr::from_str(texto)
            .unwrap()
            .cargar_sobre(manifiesto)
            .unwrap();
        let ataque = mundo.entidades()[0].torretas[0]
            .ataque
            .clone()
            .expect("el def presta su ataque");
        assert_eq!(ataque.tipo, crate::mundo::TipoAtaque::Instantaneo);
        assert_eq!(ataque.danio, 1);
        assert_eq!(ataque.proyectil, None);
    }

    #[test]
    fn cargar_sobre_rehidrata_las_obras_del_def() {
        let obras = vec![crate::mundo::Engendrable {
            def: "bloque".into(),
            var: "creditos".into(),
            costo: 30,
        }];
        let mut mundo = Mundo::nuevo(1);
        mundo.spawn_defs.insert(
            "obrero".into(),
            Cuerpo {
                engendrables: obras.clone(),
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "obrero",
            Cuerpo { ..Cuerpo::nuevo() },
        );
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let mut manifiesto = Mundo::nuevo(1);
        manifiesto.spawn_defs.insert(
            "obrero".into(),
            Cuerpo {
                engendrables: obras.clone(),
                ..Cuerpo::nuevo()
            },
        );
        let cargado = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(manifiesto)
            .unwrap();
        assert_eq!(cargado.entidades()[0].engendrables, obras);
    }

    #[test]
    fn cargar_sobre_con_def_ausente_es_error_duro() {
        // Una entidad cuya def no existe en el
        // manifiesto aborta la carga nombrándola; nada de politicas
        // inertes en silencio.
        let cuerpo_obrero = Cuerpo {
            fsm: Some(crate::mundo::FsmDef {
                transiciones: vec![crate::mundo::TransicionFsm {
                    cuando: crate::mundo::CuandoFsm::Timer(9999),
                    a: "obrero".into(),
                }],
            }),
            ..Cuerpo::nuevo()
        };
        let mut mundo = Mundo::nuevo(1);
        mundo.spawn_defs.insert("obrero".into(), cuerpo_obrero.clone());
        mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "obrero",
            cuerpo_obrero,
        );
        mundo.paso(&[]);
        mundo.paso(&[]);
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let manifiesto = Mundo::nuevo(1);
        let err = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(manifiesto)
            .expect_err("sin la def en el manifiesto debe abortar");
        assert!(
            err.to_string().contains("'obrero'"),
            "el error nombra la def: {err}"
        );
    }

    #[test]
    fn cargar_standalone_con_estado_fsm_sin_def_es_error_duro() {
        // En standalone, una entidad con fsm_ticks
        // vivo y sin spawn_defs no puede avanzar su FSM: error duro
        // nombrando la def, en vez de quedarse inerte.
        let mut mundo = Mundo::nuevo(1);
        mundo.spawn_defs.insert(
            "obrero".into(),
            Cuerpo {
                fsm: Some(crate::mundo::FsmDef {
                    transiciones: vec![crate::mundo::TransicionFsm {
                        cuando: crate::mundo::CuandoFsm::Timer(9999),
                        a: "obrero".into(),
                    }],
                }),
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "obrero",
            Cuerpo {
                fsm: Some(crate::mundo::FsmDef {
                    transiciones: vec![crate::mundo::TransicionFsm {
                        cuando: crate::mundo::CuandoFsm::Timer(9999),
                        a: "obrero".into(),
                    }],
                }),
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[]);
        mundo.paso(&[]);
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let err = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar()
            .expect_err("con fsm_ticks vivo y sin manifiesto debe abortar");
        assert!(
            err.to_string().contains("'obrero'"),
            "el error nombra la def: {err}"
        );
    }

    #[test]
    fn cargar_sobre_con_hash_distinto_es_error_duro() {
        let cuerpo_obrero = || Cuerpo {
            ..Cuerpo::nuevo()
        };
        let mut mundo = Mundo::nuevo(1);
        mundo.manifiesto_hash = "aaaa".into();
        mundo.spawn_defs.insert("obrero".into(), cuerpo_obrero());
        mundo.engendrar_def(Pos::desde_celda(1, 1), (0, 0), "obrero", cuerpo_obrero());
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let mut manifiesto = Mundo::nuevo(1);
        manifiesto.manifiesto_hash = "bbbb".into();
        manifiesto.spawn_defs.insert("obrero".into(), cuerpo_obrero());
        let err = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(manifiesto)
            .expect_err("huella distinta debe abortar");
        assert!(err.to_string().contains("aaaa"), "el error nombra la huella: {err}");
    }

    #[test]
    fn cargar_sobre_con_hash_coincidente_carga() {
        let cuerpo_obrero = || Cuerpo {
            ..Cuerpo::nuevo()
        };
        let mut mundo = Mundo::nuevo(1);
        mundo.manifiesto_hash = "cafe".into();
        mundo.spawn_defs.insert("obrero".into(), cuerpo_obrero());
        mundo.engendrar_def(Pos::desde_celda(1, 1), (0, 0), "obrero", cuerpo_obrero());
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let mut manifiesto = Mundo::nuevo(1);
        manifiesto.manifiesto_hash = "cafe".into();
        manifiesto.spawn_defs.insert("obrero".into(), cuerpo_obrero());
        let cargado = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(manifiesto)
            .expect("huella coincidente carga");
        assert_eq!(cargado.entidades().len(), 1);
        assert_eq!(cargado.manifiesto_hash, "cafe");
    }

    #[test]
    fn cargar_sobre_rehidrata_la_config_de_contenedores() {
        let def = crate::mundo::ContenedorDef {
            comun: crate::vocabulario::ContenedorDef {
                acepta: vec!["herramienta".into()],
                max: Some(1),
                capacidad: HashMap::new(),
                equipo: true,
                ..crate::vocabulario::ContenedorDef::default()
            },
            emisor: None,
            ..crate::mundo::ContenedorDef::default()
        };
        let talisman = crate::mundo::ContenedorDef {
            comun: crate::vocabulario::ContenedorDef {
                acepta: vec!["talisman".into()],
                max: Some(1),
                capacidad: HashMap::new(),
                equipo: true,
                ..crate::vocabulario::ContenedorDef::default()
            },
            emisor: None,
            ..crate::mundo::ContenedorDef::default()
        };
        let cuerpo = Cuerpo {
            hp: Some(7),
            hp_max: Some(5),
            contenedores: HashMap::from([(
                "talisman".to_string(),
                HashMap::from([("amuleto".to_string(), 1)]),
            )]),
            contenedores_def: HashMap::from([
                ("mano".to_string(), def.clone()),
                ("talisman".to_string(), talisman),
            ]),
            ..Cuerpo::nuevo()
        };
        let item = |tags: Vec<&str>| crate::mundo::ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: tags.into_iter().map(String::from).collect(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        };
        let amuleto = || crate::mundo::ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["talisman".into()],
            dimensiones: HashMap::new(),
            modificadores: vec![crate::item::Modificador {
                stat: crate::item::Stat::HpMax,
                op: crate::item::Op::Add,
                valor: 2,
            }],
            ataque: None,
        };
        let mut mundo = Mundo::nuevo(1);
        mundo.items.insert("hacha".into(), item(vec!["herramienta"]));
        mundo.items.insert("pico".into(), item(vec!["herramienta"]));
        mundo.items.insert("amuleto".into(), amuleto());
        mundo.spawn_defs.insert("guarda".into(), cuerpo.clone());
        mundo.engendrar_def(Pos::desde_celda(1, 1), (0, 0), "guarda", cuerpo.clone());

        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let mut manifiesto = Mundo::nuevo(1);
        manifiesto.items.insert("hacha".into(), item(vec!["herramienta"]));
        manifiesto.items.insert("pico".into(), item(vec!["herramienta"]));
        manifiesto.items.insert("amuleto".into(), amuleto());
        manifiesto.spawn_defs.insert("guarda".into(), cuerpo);
        let mut cargado = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(manifiesto)
            .unwrap();

        let id = cargado.entidades()[0].id;
        assert_eq!(cargado.entidades()[0].contenedores_def["mano"], def);
        assert_eq!(
            cargado.estadisticas_de(id).and_then(|stats| stats.hp_max),
            Some(7),
            "el modificador equipado se recalcula tras cargar"
        );
        assert_eq!(
            cargado.entidades()[0].hp_max,
            Some(5),
            "la base del save no cambia aunque la vida la supere por el equipo"
        );
        assert_eq!(cargado.entidades()[0].hp, Some(7));
        assert!(cargado.puede_recibir(id, "mano", "hacha", 1).is_ok());
        cargado.entidades[0]
            .contenedores
            .insert("mano".into(), HashMap::from([("hacha".to_string(), 1)]));
        assert!(
            cargado.puede_recibir(id, "mano", "pico", 1).is_err(),
            "la config rehidratada sigue limitando tras cargar"
        );
    }

    #[test]
    fn cargar_sobre_rehidrata_las_torretas_de_arma() {
        use crate::mundo::{
            AtaqueDef, CargaDef, Colision, EmisorDef, OrigenTorreta, TipoAtaque, Torreta,
        };
        let ataque = |id: &str| AtaqueDef {
            id: id.into(),
            tipo: TipoAtaque::Instantaneo,
            alcance: 4096,
            cadencia: 5,
            danio: 1,
            canal: None,
            colision: Colision::Todo,
            proyectil: None,
            area: None,
            centro: None,

            carga: None,
            dominios_ataque: None,

            empuje_tirador: 0,
            cuesta_var: None,
            cuesta_cantidad: 0,
            cuesta_item: None,
            cuesta_item_cantidad: 0,
            politica_blanco: Default::default(),
            efectos: Vec::new(),
            engendra: None,
            sin_los: false,
            empuje_blanco: 0,
        };
        let item = || {
            let mut ataque = ataque("tiro");
            ataque.carga = Some(CargaDef {
                ticks_lleno: 4,
                minimo: 0,
                danio_max: Some(3),
            });
            crate::mundo::ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: vec!["arma".into()],
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: Some(ataque),
            }
        };
        let base = Torreta {
            offset: (0, 0),
            giro: 1024,
            arco: None,
            canon: 0,
            ataque: Some(ataque("puno")),
            objetivo: None,
            rumbo: 0,
            cooldown: 0,
            lock: None,
            cuando: None,
            auto: true,
            origen: None,
            retorno: None,
            manual_rumbo: None,
            manual_ticks: 0,
            ticks_sin_lock: 0,

            carga: 0,
            cargando: false,

            descanso: None,
            descanso_dir: 0,
            descanso_pausa: 0,
            predecir: false,
        };
        let cuerpo = Cuerpo {
            hp: Some(10),
            torretas: vec![base],
            contenedores: HashMap::from([(
                "mano".to_string(),
                HashMap::from([("pistola".to_string(), 1)]),
            )]),
            contenedores_def: HashMap::from([(
                "mano".to_string(),
                crate::mundo::ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        acepta: vec!["arma".into()],
                        max: Some(1),
                        equipo: true,
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    emisor: Some(EmisorDef::default()),
                    ..crate::mundo::ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        };
        let mut mundo = Mundo::nuevo(1);
        mundo.items.insert("pistola".into(), item());
        mundo.spawn_defs.insert("guarda".into(), cuerpo.clone());
        mundo.engendrar_def(Pos::desde_celda(1, 1), (0, 0), "guarda", cuerpo.clone());
        let indice = mundo.entidades()[0]
            .torretas
            .iter()
            .position(|torreta| torreta.origen.is_some())
            .expect("torreta del arma");
        mundo.entidades[0].torretas[indice].cooldown = 7;
        mundo.entidades[0].torretas[indice].rumbo = 300;
        mundo.entidades[0].torretas[indice].lock = Some(Id(9));
        mundo.entidades[0].designacion = Some(Id(9));
        mundo.entidades[0].torretas[indice].carga = 410;

        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let guardado = SaveMvsr::from_str(&texto).unwrap();
        assert!(guardado.entidades[0]
            .torretas
            .iter()
            .any(|torreta| torreta.origen.is_some()));
        let mut manifiesto = Mundo::nuevo(1);
        manifiesto.items.insert("pistola".into(), item());
        manifiesto.spawn_defs.insert("guarda".into(), cuerpo);
        let cargado = guardado.cargar_sobre(manifiesto).unwrap();

        let torretas = &cargado.entidades()[0].torretas;
        assert_eq!(torretas.len(), 2, "base + arma");
        assert_eq!(
            torretas[0].ataque.as_ref().map(|ataque| ataque.id.as_str()),
            Some("puno")
        );
        let arma = torretas
            .iter()
            .find(|torreta| torreta.origen.is_some())
            .expect("la torreta del arma se rehidrata");
        assert_eq!(
            arma.origen,
            Some(OrigenTorreta {
                contenedor: "mano".into(),
                item: "pistola".into(),
            })
        );
        assert_eq!(arma.ataque.as_ref().map(|ataque| ataque.id.as_str()), Some("tiro"));
        assert_eq!(arma.cooldown, 7);
        assert_eq!(arma.rumbo, 300);
        assert_eq!(arma.lock, Some(Id(9)));
        assert_eq!(
            cargado.entidades()[0].designacion,
            Some(Id(9)),
            "la designación del actor sobrevive al roundtrip"
        );
        assert_eq!(arma.carga, 410, "la carga del arma sobrevive al reconciliar");
    }

    #[test]
    fn save_conserva_override_de_bando_del_area() {
        let mut mundo = mundo_de_prueba();
        let ataque = mundo.entidades[1].torretas[0]
            .ataque
            .as_mut()
            .expect("ataque");
        ataque.tipo = crate::mundo::TipoAtaque::Instantaneo;
        ataque.area = Some(crate::mundo::ImpactoArea {
            radio: 1024,
            danio: 1,
            celdas: None,
            falloff: None,
            dominios_ataque: None,
            politica_blanco: Some(crate::mundo::PoliticaBlanco::Todos),
            efectos: vec![],
            bloquea: false,
            empuje_blanco: 0,
            detona_al_impactar: false,
        });
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        let area = cargado.entidades()[1].torretas[0]
            .ataque
            .as_ref()
            .and_then(|ataque| ataque.area.as_ref())
            .expect("área guardada");
        assert_eq!(
            area.politica_blanco,
            Some(crate::mundo::PoliticaBlanco::Todos)
        );
    }

    #[test]
    fn determinismo_tras_recargar() {
        let mundo = mundo_de_prueba();
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        let mut cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        cargado.paso(&[]);
        let mut directo = SaveMvsr::guardar(&mundo).cargar().unwrap();
        directo.paso(&[]);
        assert_eq!(cargado, directo);
    }
    #[test]
    fn save_v64_v65_conserva_ejes_y_campo() {
        use crate::mundo::{CampoDef, EfectoDef, EfectoOp};
        let mut mundo = Mundo::nuevo(7);
        let nube = mundo.engendrar_def(
            Pos::desde_celda(2, 2),
            (0, 0),
            "nube",
            Cuerpo {
                traspasable: true,
                colision_proyectiles: false,
                sin_blanco: true,
                sin_efectos: true,
                campo: Some(CampoDef {
                    radio: 2048,
                    cada_ticks: 5,
                    efectos: vec![EfectoDef {
                        inmediato: false,
                        id: "frio".into(),
                        grupo: None,
                        grupo_tope: None,
                        duracion_ticks: 20,
                        cada_ticks: 5,
                        ops: vec![EfectoOp::AddVar {
                            var: "frio".into(),
                            value: 1,
                        }],
                        modificadores: Vec::new(),
                    }],
                }),
                ..Cuerpo::nuevo()
            },
        );
        let save = SaveMvsr::guardar(&mundo);
        let texto = save.to_string().unwrap();
        assert!(texto.contains("\"traspasable\":true"), "traspasable viaja en el save");
        assert!(texto.contains("\"colision_proyectiles\":false"), "colision_proyectiles viaja");
        assert!(texto.contains("\"sin_blanco\":true"), "sin_blanco viaja");
        assert!(texto.contains("\"sin_efectos\":true"), "sin_efectos viaja");
        assert!(texto.contains("\"campo\""), "campo viaja en el save");
        let cargar_sin = |m: &Mundo| {
            let texto = SaveMvsr::guardar(m).to_string().unwrap();
            SaveMvsr::from_str(&texto).unwrap().cargar().unwrap()
        };
        let cargado = cargar_sin(&mundo);
        let assert_ejes = |e: &crate::mundo::Entidad| {
            assert!(e.traspasable);
            assert!(!e.colision_proyectiles);
            assert!(e.sin_blanco);
            assert!(e.sin_efectos);
            let campo = e.campo.as_ref().expect("campo recargado");
            assert_eq!(campo.radio, 2048);
            assert_eq!(campo.cada_ticks, 5);
            assert_eq!(campo.efectos.len(), 1);
            assert_eq!(campo.efectos[0].id, "frio");
        };
        assert_ejes(
            cargado
                .entidades()
                .iter()
                .find(|e| e.id == nube)
                .expect("nube recargada"),
        );
        // Carga sobre manifiesto con la def presente: ejecuta la
        // rehidratación de los ejes desde el contenido.
        let mut manifiesto = Mundo::nuevo(7);
        manifiesto.registrar_spawn_def(
            "nube".into(),
            Cuerpo {
                traspasable: true,
                colision_proyectiles: false,
                sin_blanco: true,
                sin_efectos: true,
                campo: Some(CampoDef {
                    radio: 2048,
                    cada_ticks: 5,
                    efectos: vec![EfectoDef {
                        inmediato: false,
                        id: "frio".into(),
                        grupo: None,
                        grupo_tope: None,
                        duracion_ticks: 20,
                        cada_ticks: 5,
                        ops: vec![EfectoOp::AddVar {
                            var: "frio".into(),
                            value: 1,
                        }],
                        modificadores: Vec::new(),
                    }],
                }),
                ..Cuerpo::nuevo()
            },
        );
        let sobre = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(manifiesto)
            .unwrap();
        assert_ejes(
            sobre
                .entidades()
                .iter()
                .find(|e| e.id == nube)
                .expect("nube sobre manifiesto"),
        );
    }

    #[test]
    fn save_v63_conserva_cuesta_item_y_el_schema_lo_declara() {
        let mut mundo = mundo_de_prueba();
        let ataque = mundo.entidades[1].torretas[0]
            .ataque
            .as_mut()
            .expect("ataque");
        ataque.cuesta_item = Some("flecha".into());
        ataque.cuesta_item_cantidad = 1;
        let save = SaveMvsr::guardar(&mundo);
        let texto = save.to_string().unwrap();
        assert!(texto.contains("\"cuesta_item\":\"flecha\""), "cuesta_item viaja");
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        let ataque = cargado.entidades()[1].torretas[0]
            .ataque
            .as_ref()
            .expect("ataque recargado");
        assert_eq!(ataque.cuesta_item.as_deref(), Some("flecha"));
        assert_eq!(ataque.cuesta_item_cantidad, 1);
        let mut manifiesto = mundo_de_prueba();
        if let Some(cuerpo) = manifiesto.spawn_defs.get_mut("monturo")
            && let Some(ataque) = cuerpo
                .torretas
                .get_mut(0)
                .and_then(|torreta| torreta.ataque.as_mut())
        {
            ataque.cuesta_item = Some("flecha".into());
            ataque.cuesta_item_cantidad = 1;
        }
        let sobre = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(manifiesto)
            .unwrap();
        let ataque = sobre.entidades()[1].torretas[0]
            .ataque
            .as_ref()
            .expect("ataque sobre manifiesto");
        assert_eq!(ataque.cuesta_item.as_deref(), Some("flecha"));
        assert_eq!(ataque.cuesta_item_cantidad, 1);

        let ruta = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/schemas/mvsr-save.schema.json");
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(ruta).expect("schema legible"))
                .expect("schema JSON");
        let props = &schema["$defs"]["torretaGuardada"]["properties"]["ataque"]["properties"];
        assert!(props["cuesta_item"].is_object(), "schema declara cuesta_item");
        assert!(
            props["cuesta_item_cantidad"].is_object(),
            "schema declara cuesta_item_cantidad"
        );
        let ent = &schema["properties"]["entidades"]["items"]["properties"];
        assert!(ent["colision_proyectiles"].is_object());
        assert!(ent["sin_blanco"].is_object());
        assert!(ent["sin_efectos"].is_object());
    }

    #[test]
    fn save_v66_conserva_bloqueo_ejes_y_no_diverge() {
        use crate::mapa::Mapa;
        use crate::mundo::Orden;

        fn mapa() -> Mapa {
            let mut texto = String::new();
            texto.push_str(&"....................\n".repeat(3));
            texto.push_str("....###########.....\n");
            texto.push_str(&"....................\n".repeat(4));
            Mapa::desde_texto(&texto, "#").unwrap()
        }

        let mut mundo = Mundo::nuevo(7).con_mapa(mapa());
        let id = mundo.engendrar_def(
            Pos::centro_celda(2, 3),
            (0, 0),
            "carro_ancho",
            Cuerpo {
                vel_max: 260,
                agilidad: 512,
                giro: Some(1024),
                radio: 512,
                avanza: true,
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[Orden::MoverA {
            id,
            destino: Pos::centro_celda(10, 4).into(),
        }]);
        let mut activos = 0usize;
        for _ in 0..400 {
            mundo.paso(&[]);
            let bits = mundo
                .entidades()
                .iter()
                .find(|e| e.id == id)
                .expect("vive")
                .bloqueo_ejes;
            if bits == 0 {
                continue;
            }
            activos += 1;
            let save = SaveMvsr::guardar(&mundo);
            assert_eq!(save.entidades[0].bloqueo_ejes, bits);
            let texto = save.to_string().unwrap();
            assert!(
                texto.contains("\"bloqueo_ejes\""),
                "bloqueo_ejes debe viajar en el save"
            );
            let mut cargado = SaveMvsr::from_str(&texto)
                .unwrap()
                .cargar_sobre(Mundo::nuevo(7).con_mapa(mapa()))
                .unwrap();
            let mut directo = mundo.clone();
            for _ in 0..120 {
                cargado.paso(&[]);
                directo.paso(&[]);
                assert_eq!(
                    cargado.entidades(),
                    directo.entidades(),
                    "guardar/cargar con bloqueo_ejes={bits} desvía las entidades"
                );
                assert_eq!(
                    crate::agencia::digest(&cargado),
                    crate::agencia::digest(&directo),
                    "guardar/cargar con bloqueo_ejes={bits} desvía el digest"
                );
            }
        }
        assert!(activos > 0, "el escenario debe bloquear algún eje");

        let ruta = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/schemas/mvsr-save.schema.json");
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(ruta).expect("schema legible"))
                .expect("schema JSON");
        let ent = &schema["properties"]["entidades"]["items"]["properties"];
        assert!(ent["bloqueo_ejes"].is_object(), "schema declara bloqueo_ejes");
    }

    #[test]
    fn equipos_se_rehidratan_desde_el_manifiesto_al_cargar_sobre() {
        let mundo = mundo_de_prueba();
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        assert!(
            !texto.contains("\"equipos\""),
            "los equipos son contenido y no viajan en el save"
        );
        let manifiesto = Mundo::nuevo(7).con_equipos(HashMap::from([
            ("azul".to_string(), "alianza".to_string()),
            ("azul-2".to_string(), "alianza".to_string()),
            ("rojo".to_string(), "rojo".to_string()),
        ]));
        let cargado = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(manifiesto)
            .unwrap();
        assert!(cargado.mismo_equipo(Some("azul"), Some("azul-2")));
        assert!(!cargado.mismo_equipo(Some("azul"), Some("rojo")));
        assert_eq!(cargado.equipos_por_bando()["azul-2"], "alianza");
    }

    #[test]
    fn save_v66_enmascara_bloqueo_ejes_alterado() {
        let mut mundo = mundo_de_prueba();
        mundo.entidades[0].bloqueo_ejes = 2;
        let mut valor: serde_json::Value =
            serde_json::from_str(&SaveMvsr::guardar(&mundo).to_string().unwrap()).unwrap();
        valor["entidades"][0]["bloqueo_ejes"] = serde_json::json!(255);
        let cargado = SaveMvsr::from_str(&valor.to_string())
            .unwrap()
            .cargar()
            .unwrap();
        assert_eq!(
            cargado.entidades()[0].bloqueo_ejes, 3,
            "un JSON alterado se enmascara a los bits válidos 0..=3"
        );
    }

    #[test]
    fn save_v66_sin_bando_dueño_carga_none_sin_migrar_en_silencio() {
        let mundo = mundo_de_prueba();
        let mut valor: serde_json::Value =
            serde_json::from_str(&SaveMvsr::guardar(&mundo).to_string().unwrap()).unwrap();
        valor["version"] = serde_json::json!(66);
        valor["proyectiles"][0]
            .as_object_mut()
            .unwrap()
            .remove("bando_dueño");
        let cargado = SaveMvsr::from_str(&valor.to_string())
            .unwrap()
            .cargar()
            .unwrap();
        assert_eq!(cargado.proyectiles()[0].bando_dueño, None);
    }


    #[test]
    fn save_v69_migra_flags_de_bando_a_politica_unica() {
        let base = SaveMvsr::guardar(&mundo_de_prueba()).to_string().unwrap();
        let casos = [
            (
                serde_json::json!({"admite_mismo_bando": false, "solo_mismo_bando": false}),
                crate::mundo::PoliticaBlanco::Hostiles,
            ),
            (
                serde_json::json!({"admite_mismo_bando": true}),
                crate::mundo::PoliticaBlanco::Todos,
            ),
            (
                serde_json::json!({"admite_mismo_bando": true, "solo_mismo_bando": true}),
                crate::mundo::PoliticaBlanco::Aliados,
            ),
        ];
        for (legacy, esperada) in casos {
            let mut valor: serde_json::Value = serde_json::from_str(&base).unwrap();
            valor["version"] = serde_json::json!(69);
            let ataque = valor["entidades"][1]["torretas"][0]["ataque"]
                .as_object_mut()
                .expect("ataque guardado");
            ataque.remove("politica_blanco");
            for (k, v) in legacy.as_object().unwrap() {
                ataque.insert(k.clone(), v.clone());
            }
            let cargado = SaveMvsr::from_str(&valor.to_string())
                .unwrap()
                .cargar()
                .unwrap();
            let ataque = cargado.entidades()[1].torretas[0]
                .ataque
                .as_ref()
                .expect("ataque");
            assert_eq!(
                ataque.politica_blanco, esperada,
                "v69 {legacy} migra a {esperada:?}"
            );
            let guardado = SaveMvsr::guardar(&cargado).to_string().unwrap();
            assert!(
                !guardado.contains("admite_mismo_bando") && !guardado.contains("solo_mismo_bando"),
                "el escritor v70 no emite flags viejos: {guardado}"
            );
        }
    }

    #[test]
    fn save_v69_migra_politica_de_area_proyectil_y_plantilla() {
        let mut valor: serde_json::Value =
            serde_json::from_str(&SaveMvsr::guardar(&mundo_de_prueba()).to_string().unwrap())
                .unwrap();
        valor["version"] = serde_json::json!(69);
        // Ataque instantáneo con área que sobrescribe la política vieja:
        // el ataque admite fuego amigo y el área lo excluye.
        let ataque = valor["entidades"][1]["torretas"][0]["ataque"]
            .as_object_mut()
            .expect("ataque");
        ataque.remove("politica_blanco");
        ataque.insert("admite_mismo_bando".into(), serde_json::json!(true));
        ataque.insert("tipo".into(), serde_json::json!("instantaneo"));
        ataque.remove("proyectil");
        ataque.insert("colision".into(), serde_json::json!("solo_objetivo"));
        ataque.insert("danio".into(), serde_json::json!(0));
        ataque.insert(
            "area".into(),
            serde_json::json!({
                "radio": 1024,
                "danio": 0,
                "admite_mismo_bando": false,
                "efectos": [{
                    "id": "aura",
                    "duracion_ticks": 4,
                    "cada_ticks": 2,
                    "ops": [{ "tipo": "cura", "cantidad": 1 }]
                }]
            }),
        );
        // Proyectil en vuelo con el flag viejo.
        let proyectil = valor["proyectiles"][0].as_object_mut().expect("proyectil");
        proyectil.remove("politica_blanco");
        proyectil.insert("admite_mismo_bando".into(), serde_json::json!(true));
        // Plantilla legada con área vieja (plantillas_proy ya no se escribe).
        valor["plantillas_proy"] = serde_json::json!([{
            "id": "piedra",
            "vel": 4096,
            "ttl": 120,
            "danio": 1,
            "al_expirar": {
                "radio": 1024,
                "danio": 2,
                "admite_mismo_bando": true
            }
        }]);
        let cargado = SaveMvsr::from_str(&valor.to_string())
            .unwrap()
            .cargar()
            .unwrap();
        let ataque = cargado.entidades()[1].torretas[0]
            .ataque
            .as_ref()
            .expect("ataque");
        assert_eq!(
            ataque.politica_blanco,
            crate::mundo::PoliticaBlanco::Todos,
            "admite_mismo_bando=true del ataque migra a todos"
        );
        assert_eq!(
            ataque
                .area
                .as_ref()
                .expect("área")
                .politica_blanco,
            Some(crate::mundo::PoliticaBlanco::Hostiles),
            "el override del área false migra a hostiles"
        );
        assert_eq!(
            cargado.proyectiles()[0].politica_blanco,
            crate::mundo::PoliticaBlanco::Todos,
            "admite_mismo_bando=true del proyectil migra a todos"
        );
        assert_eq!(
            cargado.plantillas_proy()[0]
                .al_expirar
                .as_ref()
                .expect("área de plantilla")
                .politica_blanco,
            Some(crate::mundo::PoliticaBlanco::Todos),
            "el área de plantilla legada también migra"
        );
        assert!(
            cargado.proyectiles()[0].efectos.is_empty(),
            "un save v69 no inventa efectos en el proyectil"
        );
    }

    #[test]
    fn save_v71_conserva_engendra_sin_los_y_radio_sin_los() {
        let mut mundo = mundo_de_prueba();
        let condicion = crate::vocabulario::events::Condition::Var {
            var: "alerta".into(),
            gte: Some(1),
            lte: None,
            scope: None,
        };
        if let Some(crate::mundo::Objetivo::Cercano {
            radio_sin_los, ..
        }) = &mut mundo.entidades[0].perseguir
        {
            *radio_sin_los = vec![crate::mundo::RadioSinLos {
                radio: 4096,
                cuando: Some(condicion),
            }];
        }
        let ataque = mundo.entidades[1].torretas[0]
            .ataque
            .as_mut()
            .expect("ataque");
        ataque.tipo = crate::mundo::TipoAtaque::Instantaneo;
        ataque.proyectil = None;
        ataque.colision = Colision::SoloObjetivo;
        ataque.danio = 0;
        ataque.engendra = Some("raton".into());
        ataque.sin_los = true;

        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        assert!(texto.contains("\"engendra\":\"raton\""), "{texto}");
        assert!(texto.contains("\"sin_los\":true"), "{texto}");
        assert!(texto.contains("\"radio_sin_los\""), "{texto}");

        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        match &cargado.entidades()[0].perseguir {
            Some(crate::mundo::Objetivo::Cercano { radio_sin_los, .. }) => {
                assert_eq!(radio_sin_los.len(), 1);
                assert_eq!(radio_sin_los[0].radio, 4096);
                assert!(radio_sin_los[0].cuando.is_some());
            }
            otro => panic!("selector perdido: {otro:?}"),
        }
        let ataque = cargado.entidades()[1].torretas[0]
            .ataque
            .as_ref()
            .expect("ataque");
        assert_eq!(ataque.engendra.as_deref(), Some("raton"));
        assert!(ataque.sin_los, "sin_los viaja en el save v71");
    }

    #[test]
    fn save_v70_sin_engendra_sin_los_ni_radio_sin_los_carga_con_defaults() {
        let mut mundo = mundo_de_prueba();
        let ataque = mundo.entidades[1].torretas[0]
            .ataque
            .as_mut()
            .expect("ataque");
        ataque.engendra = Some("raton".into());
        ataque.sin_los = true;
        if let Some(crate::mundo::Objetivo::Cercano {
            radio_sin_los, ..
        }) = &mut mundo.entidades[0].perseguir
        {
            *radio_sin_los = vec![crate::mundo::RadioSinLos {
                radio: 4096,
                cuando: None,
            }];
        }
        let mut valor: serde_json::Value =
            serde_json::from_str(&SaveMvsr::guardar(&mundo).to_string().unwrap()).unwrap();
        valor["version"] = serde_json::json!(70);
        for entidad in valor["entidades"].as_array_mut().unwrap() {
            if let Some(objetivo) = entidad.get_mut("perseguir") {
                objetivo.as_object_mut().unwrap().remove("radio_sin_los");
            }
            if let Some(torretas) = entidad
                .get_mut("torretas")
                .and_then(serde_json::Value::as_array_mut)
            {
                for torreta in torretas {
                    if let Some(objetivo) = torreta.get_mut("objetivo") {
                        objetivo.as_object_mut().unwrap().remove("radio_sin_los");
                    }
                    if let Some(ataque) = torreta
                        .get_mut("ataque")
                        .and_then(serde_json::Value::as_object_mut)
                    {
                        ataque.remove("engendra");
                        ataque.remove("sin_los");
                    }
                }
            }
        }
        let cargado = SaveMvsr::from_str(&valor.to_string())
            .unwrap()
            .cargar()
            .unwrap();
        match &cargado.entidades()[0].perseguir {
            Some(crate::mundo::Objetivo::Cercano { radio_sin_los, .. }) => {
                assert!(radio_sin_los.is_empty(), "v70 no inventa radio_sin_los")
            }
            otro => panic!("selector perdido: {otro:?}"),
        }
        let ataque = cargado.entidades()[1].torretas[0]
            .ataque
            .as_ref()
            .expect("ataque");
        assert_eq!(ataque.engendra, None);
        assert!(!ataque.sin_los);
    }

    #[test]
    fn cargar_sobre_rehidrata_engendra_sin_los_y_percepcion_desde_la_def() {
        let mut viejo = Mundo::nuevo(7);
        viejo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "canon",
            crate::Cuerpo {
                hp: Some(10),
                torretas: vec![crate::mundo::Torreta {
                    offset: (0, 0),
                    giro: 1024,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "asedio".into(),
                        tipo: crate::mundo::TipoAtaque::Instantaneo,
                        alcance: 8192,
                        cadencia: 5,
                        danio: 0,
                        canal: None,
                        colision: Colision::Ninguna,
                        proyectil: None,
                        area: None,
                        centro: None,
                        carga: None,
                        dominios_ataque: None,
                        empuje_tirador: 0,
                        cuesta_var: None,
                        cuesta_cantidad: 0,
                        cuesta_item: None,
                        cuesta_item_cantidad: 0,
                        politica_blanco: Default::default(),
                        efectos: Vec::new(),
                        engendra: None,
                        sin_los: false,
                        empuje_blanco: 0,
                    }),
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                    auto: false,
                    origen: None,
                    retorno: None,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,
                    cargando: false,
                    carga: 0,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    predecir: false,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let save = SaveMvsr::guardar(&viejo);

        let mut fresco = Mundo::nuevo(7);
        let mut cuerpo = crate::Cuerpo {
            hp: Some(10),
            percepcion: Some(crate::mundo::Percepcion {
                en: vec!["blanco".into()],
                radio: Some(4096),
                memoria: None,
                radio_sin_los: vec![crate::mundo::RadioSinLos {
                    radio: 8192,
                    cuando: None,
                }],
            }),
            ..crate::Cuerpo::nuevo()
        };
        // Replica la torreta fresca con `engendra`/`sin_los` declarados.
        let torreta = crate::mundo::Torreta {
            offset: (0, 0),
            giro: 1024,
            arco: None,
            canon: 0,
            ataque: Some(crate::mundo::AtaqueDef {
                id: "asedio".into(),
                tipo: crate::mundo::TipoAtaque::Instantaneo,
                alcance: 8192,
                cadencia: 5,
                danio: 0,
                canal: None,
                colision: Colision::Ninguna,
                proyectil: None,
                area: None,
                centro: None,
                carga: None,
                dominios_ataque: None,
                empuje_tirador: 0,
                cuesta_var: None,
                cuesta_cantidad: 0,
                cuesta_item: None,
                cuesta_item_cantidad: 0,
                politica_blanco: Default::default(),
                efectos: Vec::new(),
                engendra: Some("criatura".into()),
                sin_los: true,
                empuje_blanco: 0,
            }),
            objetivo: None,
            rumbo: 0,
            cooldown: 0,
            lock: None,
            cuando: None,
            auto: false,
            origen: None,
            retorno: None,
            manual_rumbo: None,
            manual_ticks: 0,
            ticks_sin_lock: 0,
            cargando: false,
            carga: 0,
            descanso: None,
            descanso_dir: 0,
            descanso_pausa: 0,
            predecir: false,
        };
        cuerpo.torretas.push(torreta);
        fresco.spawn_defs.insert("canon".into(), cuerpo);

        let cargado = save.cargar_sobre(fresco).expect("carga sobre manifiesto nuevo");
        let entidad = &cargado.entidades()[0];
        let ataque = entidad.torretas[0].ataque.as_ref().expect("ataque");
        assert_eq!(
            ataque.engendra.as_deref(),
            Some("criatura"),
            "engendra se rehidrata desde la def fresca"
        );
        assert!(ataque.sin_los, "sin_los se rehidrata desde la def fresca");
        let percepcion = entidad.percepcion.as_ref().expect("percepción fresca");
        assert_eq!(percepcion.radio_sin_los.len(), 1);
        assert_eq!(percepcion.radio_sin_los[0].radio, 8192);
    }

    #[test]
    fn atasco_es_runtime_y_no_viaja_en_el_save() {
        let mut mundo = mundo_de_prueba();
        let atasco = crate::mundo::Atasco {
            destino: Some((8192, 1024)),
            distancia_ancla: Some(4321),
            ticks_sin_progreso: 49,
            desvio_ticks: 12,
            lado: -1,
            intentos: 3,
        };
        mundo.entidades[0].memoria.atasco = atasco;
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        assert!(
            !texto.contains("atasco"),
            "el estado runtime `Atasco` no se serializa en el save: {texto}"
        );
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert_eq!(
            cargado.entidades()[0].memoria.atasco,
            crate::mundo::Atasco::default(),
            "al cargar el anti-atasco arranca limpio"
        );
    }

    #[test]
    fn save_v72_conserva_concentrar_fuego() {
        let mut mundo = mundo_de_prueba();
        mundo.entidades[0].concentrar_fuego = true;
        let texto = SaveMvsr::guardar(&mundo).to_string().unwrap();
        assert!(texto.contains("\"concentrar_fuego\":true"), "{texto}");
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert!(
            cargado.entidades()[0].concentrar_fuego,
            "el opt-in viaja en el save v72"
        );
    }

    #[test]
    fn save_v73_conserva_rebotes_restantes_en_vuelo() {
        let pelota = crate::mundo::ProyectilDef {
            id: "pelota".into(),
            vel: 1024,
            vel_inicial: None,
            hereda_velocidad: 0,
            acel: 0,
            ttl: 40,
            danio: 4,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: crate::mundo::Colision::Todo,
            rebotes: 2,
            al_expirar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            al_impactar: None,
            efectos: Vec::new(),
            empuje_blanco: 0,
        };
        let mapa = crate::Mapa::desde_texto("...#..\n...#..\n...#..", "#").unwrap();
        let mut mundo = Mundo::nuevo(7)
            .con_mapa(mapa)
            .con_proyectiles(vec![pelota.clone()]);
        let tirador = mundo.engendrar_def(
            Pos::new(512, 1536),
            (0, 0),
            "tirador",
            crate::Cuerpo {
                hp: Some(10),
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.paso(&[crate::mundo::Orden::Disparo {
            id: tirador,
            def: "pelota".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        for _ in 0..8 {
            if mundo
                .proyectiles()
                .first()
                .is_some_and(|p| p.rebotes_restantes == 1)
            {
                break;
            }
            mundo.paso(&[]);
        }
        let antes = mundo.proyectiles()[0].clone();
        assert_eq!(antes.rebotes_restantes, 1, "ya consumió un rebote");
        assert_eq!(antes.vel, (-768, 0));
        assert_eq!(antes.danio, 3);
        let save = SaveMvsr::guardar(&mundo);
        assert_eq!(save.version, VERSION);
        let texto = save.to_string().unwrap();
        assert!(texto.contains("\"rebotes_restantes\":1"), "{texto}");
        let fresco = Mundo::nuevo(7).con_proyectiles(vec![pelota]);
        let cargado = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(fresco)
            .unwrap();
        let p = &cargado.proyectiles()[0];
        assert_eq!(p.rebotes_restantes, 1, "el contador viaja en el save v73");
        assert_eq!(p.vel, (-768, 0));
        assert_eq!(p.danio, 3);
    }

    #[test]
    fn save_v74_conserva_empuje_blanco_en_proyectil_ataque_y_area() {
        let plantilla = crate::mundo::ProyectilDef {
            id: "empujon".into(),
            vel: 1024,
            vel_inicial: None,
            hereda_velocidad: 0,
            acel: 0,
            ttl: 20,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: crate::mundo::Colision::Todo,
            rebotes: 0,
            al_expirar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            al_impactar: None,
            efectos: Vec::new(),
            empuje_blanco: 777,
        };
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla]);
        let tirador = mundo.engendrar_def(
            Pos::new(512, 512),
            (0, 0),
            "tirador",
            crate::Cuerpo::nuevo(),
        );
        mundo.paso(&[crate::mundo::Orden::Disparo {
            id: tirador,
            def: "empujon".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        let ataque = crate::mundo::AtaqueDef {
            id: "golpe".into(),
            tipo: crate::mundo::TipoAtaque::Instantaneo,
            alcance: 2048,
            cadencia: 5,
            danio: 1,
            canal: None,
            colision: crate::mundo::Colision::Todo,
            proyectil: None,
            area: Some(crate::mundo::ImpactoArea {
                radio: 1024,
                danio: 0,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
                efectos: Vec::new(),
                bloquea: false,
                politica_blanco: None,
                empuje_blanco: -123,
                detona_al_impactar: false,
            }),
            centro: Some(crate::mundo::CentroArea::Objetivo),
            carga: None,
            dominios_ataque: None,
            empuje_tirador: 0,
            empuje_blanco: 321,
            cuesta_var: None,
            cuesta_cantidad: 0,
            cuesta_item: None,
            cuesta_item_cantidad: 0,
            politica_blanco: Default::default(),
            efectos: Vec::new(),
            engendra: None,
            sin_los: false,
        };
        let mut torreta = mundo_de_prueba().entidades[1].torretas[0].clone();
        torreta.ataque = Some(ataque);
        mundo.engendrar_def(
            Pos::new(0, 0),
            (0, 0),
            "torre",
            crate::Cuerpo {
                torretas: vec![torreta],
                ..crate::Cuerpo::nuevo()
            },
        );
        let save = SaveMvsr::guardar(&mundo);
        assert_eq!(save.version, VERSION);
        let texto = save.to_string().unwrap();
        assert!(texto.contains("\"empuje_blanco\":777"), "{texto}");
        assert!(texto.contains("\"empuje_blanco\":321"), "{texto}");
        assert!(texto.contains("\"empuje_blanco\":-123"), "{texto}");
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert_eq!(cargado.proyectiles()[0].empuje_blanco, 777);
        let ataque = cargado.entidades()[1].torretas[0]
            .ataque
            .as_ref()
            .expect("ataque guardado");
        assert_eq!(ataque.empuje_blanco, 321);
        assert_eq!(
            ataque.area.as_ref().expect("área guardada").empuje_blanco,
            -123
        );
    }

    #[test]
    fn save_v73_sin_empuje_blanco_carga_con_cero() {
        let texto = r#"{"tipo":"mvsr-save","version":73,"tick":0,"semilla":7,"siguiente_id":1,"rng_estado":9,"entidades":[],"proyectiles":[{"def_id":"p","x":1024,"y":1024,"vx":1024,"vy":0,"danio":1,"ttl":10,"radio":128}]}"#;
        let mundo = SaveMvsr::from_str(texto).unwrap().cargar().unwrap();
        assert_eq!(mundo.proyectiles()[0].empuje_blanco, 0);
    }

    #[test]
    fn save_v72_sin_rebotes_restantes_carga_con_cero() {
        let pelota = crate::mundo::ProyectilDef {
            id: "pelota".into(),
            vel: 1024,
            vel_inicial: None,
            hereda_velocidad: 0,
            acel: 0,
            ttl: 40,
            danio: 4,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: crate::mundo::Colision::Todo,
            rebotes: 2,
            al_expirar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            al_impactar: None,
            efectos: Vec::new(),
            empuje_blanco: 0,
        };
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![pelota.clone()]);
        let tirador = mundo.engendrar_def(
            Pos::new(512, 512),
            (0, 0),
            "tirador",
            crate::Cuerpo {
                hp: Some(10),
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.paso(&[crate::mundo::Orden::Disparo {
            id: tirador,
            def: "pelota".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        let mut valor: serde_json::Value =
            serde_json::from_str(&SaveMvsr::guardar(&mundo).to_string().unwrap()).unwrap();
        valor["version"] = serde_json::json!(72);
        for proyectil in valor["proyectiles"].as_array_mut().unwrap() {
            proyectil.as_object_mut().unwrap().remove("rebotes_restantes");
        }
        assert!(
            valor["proyectiles"][0].get("rebotes_restantes").is_none(),
            "el JSON v72 simulado no trae rebotes_restantes"
        );
        let fresco = Mundo::nuevo(7).con_proyectiles(vec![pelota]);
        let cargado = SaveMvsr::from_str(&valor.to_string())
            .unwrap()
            .cargar_sobre(fresco)
            .unwrap();
        assert_eq!(
            cargado.proyectiles()[0].rebotes_restantes, 0,
            "un save v72 sin rebotes_restantes carga con default 0"
        );
    }

    #[test]
    fn save_v75_conserva_detona_al_impactar_en_vuelo_y_plantilla_legacy() {
        let plantilla = crate::mundo::ProyectilDef {
            id: "detonante".into(),
            vel: 1024,
            vel_inicial: None,
            hereda_velocidad: 0,
            acel: 0,
            ttl: 20,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: crate::mundo::Colision::Todo,
            rebotes: 0,
            al_expirar: Some(crate::mundo::ImpactoArea {
                radio: 1024,
                danio: 5,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
                politica_blanco: None,
                efectos: Vec::new(),
                bloquea: false,
                empuje_blanco: 0,
                detona_al_impactar: true,
            }),
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            al_impactar: None,
            efectos: Vec::new(),
            empuje_blanco: 0,
        };
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla.clone()]);
        let tirador = mundo.engendrar_def(
            Pos::new(512, 512),
            (0, 0),
            "tirador",
            crate::Cuerpo::nuevo(),
        );
        mundo.paso(&[crate::mundo::Orden::Disparo {
            id: tirador,
            def: "detonante".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        assert!(mundo.proyectiles()[0].detona_al_impactar);
        let save = SaveMvsr::guardar(&mundo);
        assert_eq!(save.version, VERSION);
        let texto = save.to_string().unwrap();
        assert!(texto.contains("\"detona_al_impactar\":true"), "{texto}");
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert!(cargado.proyectiles()[0].detona_al_impactar);
        let fresco = Mundo::nuevo(7).con_proyectiles(vec![plantilla]);
        let sobre = SaveMvsr::from_str(&texto)
            .unwrap()
            .cargar_sobre(fresco)
            .unwrap();
        assert!(sobre.proyectiles()[0].detona_al_impactar);

        let mut valor: serde_json::Value = serde_json::from_str(&texto).unwrap();
        valor["version"] = serde_json::json!(74);
        let proyectil = valor["proyectiles"][0].as_object_mut().unwrap();
        proyectil.remove("detona_al_impactar");
        let v74 = SaveMvsr::from_str(&valor.to_string())
            .unwrap()
            .cargar_sobre(Mundo::nuevo(7))
            .unwrap();
        assert!(
            !v74.proyectiles()[0].detona_al_impactar,
            "un save v≤74 sin el campo carga con default false"
        );

        let legado = r#"{"tipo":"mvsr-save","version":75,"tick":0,"semilla":7,"siguiente_id":1,"rng_estado":9,"entidades":[],"plantillas_proy":[{"id":"detonante","vel":1024,"ttl":20,"danio":0,"al_expirar":{"radio":1024,"danio":5,"detona_al_impactar":true}}]}"#;
        let cargado = SaveMvsr::from_str(legado).unwrap().cargar().unwrap();
        assert!(
            cargado.plantillas_proy()[0]
                .al_expirar
                .as_ref()
                .expect("al_expirar")
                .detona_al_impactar
        );
    }

    #[test]
    fn save_v76_conserva_predecir_y_default_false() {
        let mut mundo = mundo_de_prueba();
        mundo.entidades[1].torretas[0].predecir = true;
        let save = SaveMvsr::guardar(&mundo);
        assert_eq!(save.version, VERSION);
        let texto = save.to_string().unwrap();
        assert!(texto.contains("\"predecir\":true"), "{texto}");
        let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
        assert!(cargado.entidades()[1].torretas[0].predecir);

        let mut valor: serde_json::Value = serde_json::from_str(&texto).unwrap();
        valor["version"] = serde_json::json!(75);
        valor["entidades"][1]["torretas"][0]
            .as_object_mut()
            .unwrap()
            .remove("predecir");
        let v75 = SaveMvsr::from_str(&valor.to_string())
            .unwrap()
            .cargar()
            .unwrap();
        assert!(
            !v75.entidades()[1].torretas[0].predecir,
            "un save v≤75 sin el campo carga con default false"
        );

        // Al cargar sobre manifiesto, la def fresca rehidrata el flag.
        let mut manifiesto = Mundo::nuevo(7);
        let mut def_torreta = mundo.entidades()[1].torretas[0].clone();
        def_torreta.predecir = true;
        manifiesto.spawn_defs.insert(
            "monturo".into(),
            Cuerpo {
                torretas: vec![def_torreta],
                ..Cuerpo::nuevo()
            },
        );
        let mut guardado = mundo_de_prueba();
        guardado.entidades[1].torretas[0].predecir = false;
        let sobre = SaveMvsr::guardar(&guardado)
            .cargar_sobre(manifiesto)
            .unwrap();
        assert!(
            sobre.entidades()[1].torretas[0].predecir,
            "el manifiesto rehidrata `predecir` desde su def"
        );
    }

    #[test]
    fn save_legacy_rechaza_rebotes_cero_en_plantilla() {
        let mut valor: serde_json::Value =
            serde_json::from_str(&SaveMvsr::guardar(&mundo_de_prueba()).to_string().unwrap())
                .unwrap();
        for rebotes in [0, 9] {
            valor["plantillas_proy"] = serde_json::json!([{
                "id": "pelota",
                "vel": 1024,
                "ttl": 10,
                "danio": 1,
                "rebotes": rebotes
            }]);
            let save = SaveMvsr::from_str(&valor.to_string()).unwrap();
            let error = save.cargar().expect_err("rebotes fuera de 1..=8");
            assert!(
                error.to_string().contains("rebotes"),
                "rebotes={rebotes}: {error}"
            );
        }
    }
}

#[test]
fn save_v77_conserva_intencion_mantener_y_lee_v76_legado() {
    let mut mundo = Mundo::nuevo(7);
    mundo.engendrar(Pos::new(0, 0), (0, 0));
    mundo.entidades[0].memoria.intencion = crate::mundo::Intencion::Mantener {
        de: crate::mundo::Ranura::Amenaza,
        min: 1024,
        max: 3072,
        retrocede: true,
    };
    let save = SaveMvsr::guardar(&mundo);
    assert_eq!(save.version, VERSION);
    let texto = save.to_string().unwrap();
    assert!(texto.contains("\"intencion\":\"mantener\""), "{texto}");
    assert!(texto.contains("\"retrocede\":true"), "{texto}");
    let cargado = SaveMvsr::from_str(&texto).unwrap().cargar().unwrap();
    assert_eq!(
        cargado.entidades()[0].memoria.intencion,
        crate::mundo::Intencion::Mantener {
            de: crate::mundo::Ranura::Amenaza,
            min: 1024,
            max: 3072,
            retrocede: true,
        }
    );
    assert_eq!(
        SaveMvsr::guardar(&cargado).to_string().unwrap(),
        texto,
        "roundtrip determinista de Mantener"
    );
    assert_eq!(
        serde_json::from_str::<crate::mundo::Intencion>(
            r#"{"intencion":"mantener","min":1,"max":2}"#
        )
        .unwrap(),
        crate::mundo::Intencion::Mantener {
            de: crate::mundo::Ranura::Objetivo,
            min: 1,
            max: 2,
            retrocede: false,
        },
        "de y retrocede usan sus defaults"
    );

    // Un save v76 (anterior a mantener) con una intención histórica carga igual.
    let mut legado: serde_json::Value = serde_json::from_str(&texto).unwrap();
    legado["version"] = serde_json::json!(76);
    legado["entidades"][0]["memoria"]["intencion"] =
        serde_json::json!({"intencion": "perseguir", "de": "objetivo"});
    let leido = SaveMvsr::from_str(&legado.to_string())
        .unwrap()
        .cargar()
        .unwrap();
    assert_eq!(
        leido.entidades()[0].memoria.intencion,
        crate::mundo::Intencion::Perseguir {
            de: crate::mundo::Ranura::Objetivo,
        }
    );
    legado["entidades"][0]["memoria"]
        .as_object_mut()
        .unwrap()
        .remove("intencion");
    let sin_intencion = SaveMvsr::from_str(&legado.to_string())
        .unwrap()
        .cargar()
        .unwrap();
    assert_eq!(
        sin_intencion.entidades()[0].memoria.intencion,
        crate::mundo::Intencion::Quieto,
        "v76 sin intencion ausente sigue siendo Quieto"
    );
}
