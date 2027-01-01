//! Cargador del contenido: lee el manifiesto, lo valida duro y arma el
//! mundo. El reloj y el proceso son del driver, nunca del núcleo.

use crate::vocabulario::events::{Condition, EfectoZona, Evento, GameAction};
use crate::item::ItemDef;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{Context, bail, ensure};
use serde::Deserialize;

use crate::mundo::{
    AccionArea, AccionCelda, AccionEvento, AlCeroEntidad, CadenciaCron, CapaDef, Cuerpo,
    CronAccion, CronEntry, ModificadorGlobal, Objetivo, ReglaEventoRuntime, Torreta, VarDef,
};
use crate::rumbo;
use crate::{
    AccionOferta, BandasConfig, Id, Mapa, Mundo, Orden, Pos, ProyectilDef, TileCatalog,
    TileDef, VarOp,
};

/// Respawn declarado por el contenido (solo servidor): al morir el
/// actor de una sesión con esta def, el servidor lo re-engendra en su
/// punto de spawn tras `ticks` y re-enlaza la sesión al Id nuevo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RespawnDef {
    pub def: String,
    pub ticks: u64,
}

/// Los cuerpos declarados en `objetivo` que mueren pagan `valor` al
/// contador `var`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjetivoDef {
    pub defs: Vec<String>,
    pub var: String,
    pub valor: i64,
}

/// Condición de fin de partida: `cuando` es una `Condition` del
/// vocabulario del motor. MVS-R solo
/// evalúa var/all/any/not; el faro rechaza cualquier otra capability.
#[derive(Debug, Clone)]
pub struct FinCondicion {
    pub cuando: Condition,
    pub mensaje: String,
}

/// Lo declarado en el manifiesto sobre cómo termina el juego.
/// Sin bloques, el juego no declara fin.
#[derive(Debug, Clone, Default)]
pub struct FinJuego {
    pub victoria: Option<FinCondicion>,
    pub derrota: Option<FinCondicion>,
}

pub struct Manifiesto {
    pub hz: u64,
    pub mundo: Mundo,
    /// El cuerpo que maneja el humano. El manifiesto lo
    /// declara por nombre (`"jugador": "<spawn-id>"`); sin declaración
    /// el juego no tiene jugador y los drivers no mandan input a nadie.
    pub jugador: Option<Id>,
    /// Pago por cuerpos muertos del manifiesto.
    pub objetivo: Option<ObjetivoDef>,
    /// Respawns declarados (`"respawns"`): los atiende el servidor,
    /// no el Mundo (ver RespawnDef).
    pub respawns: Vec<RespawnDef>,
    /// Condiciones de fin de partida declaradas.
    pub fin: Option<FinJuego>,
    /// Texto que el juego enseña al jugador: el cliente lo muestra como
    /// ayuda y el estado lo publica.
    pub ayuda: Option<String>,
    /// Ítems posicionales declarados por el contenido: modelo propio y
    /// cerrado (`motor-reloj/src/item.rs`).
    pub items: HashMap<String, ItemDef>,
    /// Directorio del manifiesto: base para resolver rutas relativas.
    /// Vacío cuando se cargó desde memoria (`cargar_desde_memoria`).
    pub dir: PathBuf,
    /// Recetas de producción declaradas (`produce:`), por def de
    /// productor. Dato público para que los clientes (driver,
    /// clientes) compongan la producción con primitivas
    /// (Var de bando + Engendrar): el Mundo ya no cola ni cobra
    /// (limpia de macros).
    pub produccion: HashMap<String, Vec<RecetaProduccion>>,
}

impl Manifiesto {
    /// El jugador declarado, si sigue vivo en el mundo.
    pub fn jugador_vivo(&self) -> Option<Id> {
        let id = self.jugador?;
        self.mundo
            .entidades()
            .iter()
            .any(|entidad| entidad.id == id)
            .then_some(id)
    }

    /// Aplica el cron del tick actual. El `Mundo` es el
    /// dueño de las reglas y marca el tick; el envoltorio se conserva
    /// para los drivers que ya lo llaman antes del paso. Las vars se
    /// devuelven como órdenes y el daño/cura/celda/spawn se aplica ya.
    pub fn aplicar_cron(&mut self) -> Vec<Orden> {
        self.mundo.aplicar_cron()
    }
}

/// Sector de fuego del punto, relativo al casco.
#[derive(Deserialize)]
struct ArcoJson {
    centro: i32,
    apertura: i32,
}

/// Definición de var del manifiesto/spawn.
#[derive(Deserialize)]
struct VarDefJson {
    init: Option<i64>,
    min: Option<i64>,
    max: Option<i64>,
    #[serde(default)]
    cuenta_regresiva: bool,
    #[serde(default)]
    al_cero_entidad: Option<crate::mundo::AlCeroEntidad>,
}

/// El bloque `bandas` del manifiesto: cadencia de think en
/// ticks, rangos y anclas. Valores por defecto a [4, 2, 16384, 8192, 2048].
#[derive(Deserialize)]
struct BandasDefJson {
    #[serde(default = "def_ambiente")]
    ambiente: u32,
    #[serde(default = "def_activo")]
    activo: u32,
    #[serde(default = "def_rango_ambiente")]
    rango_ambiente: i64,
    #[serde(default = "def_rango_activo")]
    rango_activo: i64,
    #[serde(default = "def_histeresis")]
    histeresis: i64,
    #[serde(default)]
    anclas: Option<Vec<String>>,
}

fn def_ambiente() -> u32 {
    4
}
fn def_activo() -> u32 {
    2
}
fn def_rango_ambiente() -> i64 {
    16384
}
fn def_rango_activo() -> i64 {
    8192
}
fn def_histeresis() -> i64 {
    2048
}
fn volumen_por_defecto() -> i32 {
    1
}
fn radio_embarque_por_defecto() -> i32 {
    2048
}
fn masa_por_defecto() -> i32 {
    1
}

#[derive(Deserialize)]
struct TorretaJson {
    offset: [i32; 2],
    /// Cadencia de rotación del cañón (0..=1024; 0 = fijo al casco).
    #[serde(default)]
    giro: i32,
    /// Selector de objetivo del punto; ausente = el
    /// punto no apunta por sí solo (dispara solo por orden).
    #[serde(default)]
    objetivo: Option<Objetivo>,
    #[serde(default)]
    arco: Option<ArcoJson>,
    /// Distancia de nacimiento sobre el rumbo del cañón (>= 0).
    #[serde(default)]
    canon: i32,
    /// Ataque declarativo; el camino único.
    #[serde(default)]
    ataque: Option<crate::mundo::AtaqueDef>,
    /// Guarda de fuego: si no se cumple, no auto-dispara ni se
    /// publica `Atacar`; mismo subconjunto que cron (vars globales).
    #[serde(default)]
    cuando: Option<crate::vocabulario::events::Condition>,
    /// Fuego automático encendido; default true.
    #[serde(default = "auto_por_defecto")]
    auto: bool,
    /// Apuntado predictivo opt-in (solo ataque de proyectil); default false.
    #[serde(default)]
    predecir: bool,
    /// Retorno al reposo tras perder el lock (opcional, apagado por
    /// defecto): `{ "tras_ticks": N }` — al superar N ticks seguidos
    /// sin lock válido (el primero sin lock cuenta 1; `0` retorna en
    /// el primer tick sin lock) el cañón vuelve al frente relativo
    /// al casco. Solo aplica a torretas con `objetivo` y auto activo:
    /// sin lock que perder, no hay nada que retornar.
    #[serde(default)]
    retorno: Option<RetornoJson>,
    /// Descanso sin blanco: gira 360° si el arco es completo o barre el
    /// arco parcial a `velocidad` (1/1024 vuelta/tick, con signo).
    #[serde(default)]
    descanso: Option<DescansoJson>,
}

#[derive(Deserialize)]
struct RetornoJson {
    tras_ticks: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DescansoJson {
    velocidad: i32,
    #[serde(default)]
    pausa_ticks: u32,
    #[serde(default)]
    apertura: Option<i32>,
}

fn colision_proyectiles_por_defecto() -> bool {
    true
}

fn auto_por_defecto() -> bool {
    true
}

fn giro_en_sitio_por_defecto() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entrada {
    id: String,
    pos: [i32; 2],
    #[serde(default)]
    vel: [i32; 2],
    /// Velocidad máxima (magnitud, unidades 1024). 0 = sin límite.
    #[serde(default)]
    vel_max: i32,
    /// Piso de velocidad sobre el rumbo (combate aéreo): solo con
    /// `avanza`; 0 = el cuerpo puede frenar a cero (legacy).
    #[serde(default)]
    vel_min: i32,
    /// Modo de puntería: multiplicador de `vel_max` mientras se
    /// mantiene `Enfocar`. 1024 = neutro (rechazo); 0 = penalización
    /// máxima (el clamp deja 1 unidad/tick).
    #[serde(default)]
    enfocar: Option<crate::mundo::EnfocarDef>,
    /// Unidades 1024 de corrección de velocidad por tick (1024 = instantánea).
    /// Antes `giro` — renombrado para dejar `giro` a la orientación.
    #[serde(default)]
    agilidad: Option<i32>,
    /// Presencia = cuerpo orientado; el valor es la cadencia de
    /// rotación del facing (unidades de ángulo/tick, 1024 = instantánea).
    #[serde(default)]
    giro: Option<i32>,
    /// Solo avanza/retrocede sobre su rumbo (carro, caza). Requiere
    /// `giro` y `vel_max > 0` (validado abajo, error duro).
    #[serde(default)]
    avanza: bool,
    /// Cono de desviación casco-vs-avance en 1/1024 de vuelta
    /// (0..=512; 0 = sin cono). Solo con `avanza: true`
    /// (validado abajo, error duro como `vel_min`).
    #[serde(default)]
    desviacion_max: i32,
    /// Puede girar sin avanzar (pivote parado) cuando el steering
    /// `avanza` lo pide. Default true; false = no pivota y gira en
    /// marcha (con tope de radio).
    #[serde(default = "giro_en_sitio_por_defecto")]
    giro_en_sitio: bool,
    /// Umbral de velocidad (unidades 1024/tick) por encima del cual el
    /// cuerpo prefiere conservar velocidad y girar en marcha aunque el
    /// destino quede fuera del cono frontal, en vez de frenar y
    /// pivotar. Ausente = sin preferencia. Requiere `avanza: true`.
    #[serde(default)]
    vel_giro: Option<i32>,
    /// Curva opt-in de autoridad de giro por velocidad: puntos
    /// `[vel_mag, factor 0..=1024]` con velocidades estrictamente
    /// crecientes. Ausente = factor 1024 constante (histórico).
    /// Requiere `avanza: true`.
    #[serde(default)]
    giro_por_velocidad: Option<Vec<[i32; 2]>>,
    /// Volumen que consume al embarcar (default 1).
    #[serde(default = "volumen_por_defecto")]
    volumen: i32,
    /// Capacidad de volumen para pasajeros (default 0 = no transporta).
    #[serde(default)]
    capacidad_volumen: i32,
    /// Radio de consumación del embarque (default 2048).
    #[serde(default = "radio_embarque_por_defecto")]
    radio_embarque: i32,
    /// Masa para el reparto del empuje por solape (default 1).
    #[serde(default = "masa_por_defecto")]
    masa: i32,
    /// Política con los pasajeros al morir este vehículo:
    /// `"eyectar"` (default) o `"matar"`.
    #[serde(default)]
    transporte_al_morir: Option<crate::mundo::TransporteAlMorir>,
    /// Fracción entera 0..=100 del daño entrante del vehículo que se
    /// replica a sus pasajeros; 0 = protegidos como antes.
    #[serde(default)]
    exposicion_pasajeros: u8,
    /// Multiplicadores por cara (frente/costado/espalda) respecto al
    /// rumbo; cada cara 0..=500, default 100.
    #[serde(default)]
    blindaje_direccional: Option<crate::mundo::BlindajeDireccional>,
    /// Camina el camino declarado en el manifiesto.
    #[serde(default)]
    seguir_ruta: bool,
    /// Anclado: el solape lo empuja al otro cuerpo, no a él (base fija
    /// del TD).
    #[serde(default)]
    anclado: bool,
    /// Traspasable: los demás cuerpos lo atraviesan (física cuerpo-cuerpo).
    #[serde(default)]
    traspasable: bool,
    /// Los proyectiles chocan con el cuerpo (default true); false = lo atraviesan.
    #[serde(default = "colision_proyectiles_por_defecto")]
    colision_proyectiles: bool,
    /// No es elegible como blanco de búsquedas/ataques/designación.
    #[serde(default)]
    sin_blanco: bool,
    /// No recibe efectos temporales (`EfectoDef`).
    #[serde(default)]
    sin_efectos: bool,
    /// Campo de efecto móvil (radio/cadencia/efectos).
    #[serde(default)]
    campo: Option<crate::mundo::CampoDef>,
    /// Rozamiento por tick, fracción 1024.
    #[serde(default)]
    fric: i32,
    /// Nombre de spawn o whitelist dinámica.
    #[serde(default)]
    perseguir: Option<Objetivo>,
    /// Dominios de paso del cuerpo: debe compartir alguno con la
    /// celda; ausente = 0, el cuerpo legacy solo pisa celdas sin máscara.
    #[serde(default)]
    dominios: Option<Vec<String>>,
    /// Dominios de vista del cuerpo; ausente = hereda `dominios`.
    #[serde(default)]
    vista: Option<Vec<String>>,
    /// Presupuesto de vista atenuada (visión con coste): puntos
    /// totales que sus líneas de visión pueden gastar en celdas con
    /// `costo_vista`. Ausente = sin presupuesto (binario actual).
    #[serde(default)]
    vista_presupuesto: Option<i32>,
    /// Resistencias por tipo de daño: porcentaje entero,
    /// 100 = neutro, 0 = inmune. Ausente = neutro a todo.
    #[serde(default)]
    resistencias: Option<HashMap<String, i32>>,
    /// Percepción por radio; llena la memoria del agente.
    #[serde(default)]
    percibe: Option<crate::mundo::Percepcion>,
    /// Tabla de reacciones: la política del agente.
    #[serde(default)]
    reacciones: Option<Vec<crate::mundo::Reaccion>>,
    /// Utility sobre ofertas.
    #[serde(default)]
    utilidad: Option<crate::mundo::Utilidad>,
    /// Botín de la muerte.
    #[serde(default)]
    drops: Option<Vec<crate::mundo::Drop>>,
    /// Recetas de la estación.
    #[serde(default)]
    recetas: Option<Vec<crate::mundo::RecetaEstacion>>,
    /// HP del cuerpo. Ausente = inmortal.
    #[serde(default)]
    hp: Option<i32>,
    /// Tope de HP; ausente = el `hp` inicial.
    #[serde(default)]
    hp_max: Option<i32>,
    /// Capas de absorción ordenadas; cada `var` debe existir en `vars`.
    #[serde(default)]
    capas: Vec<CapaDef>,
    /// Radio físico (unidades 1024); default 409 si falta, y el 0
    /// explícito se respeta (la poza es terreno, no bloquea).
    #[serde(default = "radio_de_def", deserialize_with = "radio_desde_json")]
    radio: i32,
    /// Puntos de disparo anclados al casco.
    #[serde(default)]
    torretas: Vec<TorretaJson>,
    /// Opt-in de fuego concentrado entre torretas hermanas: con true,
    /// las torretas cercano del cuerpo no se excluyen entre sí.
    #[serde(default)]
    concentrar_fuego: bool,
    /// Vars declaradas del cuerpo con su recorte `min`/`max`.
    #[serde(default)]
    vars: Option<HashMap<String, VarDefJson>>,
    /// Ítem declarado en `items` que este spawn representa;
    /// vínculo validado, el motor aún no lo interpreta.
    #[serde(default)]
    item: Option<String>,
    /// Tags del spawn/def: material crudo para anclas
    /// (`#tag`) y elección/señuelo. Deben ser strings no vacíos.
    #[serde(default)]
    tags: Option<Vec<String>>,
    /// Ítems iniciales de la bolsa `principal`. Es el
    /// atajo legacy de `contenedores.principal.contents`; declarar los
    /// dos es error.
    #[serde(default)]
    contents: Option<HashMap<String, u32>>,
    /// Configuración de contenedores: `acepta`, `max`,
    /// `capacidad`, `equipo` y los ítems iniciales de cada uno.
    #[serde(default)]
    contenedores: Option<HashMap<String, ContenedorJson>>,
    /// Bando declarado; debe existir en `stocks`.
    #[serde(default)]
    bando: Option<String>,
    /// Recetas de producción: qué puede producir este def.
    #[serde(default)]
    produce: Option<Vec<RecetaJson>>,
    /// Obras que el cuerpo puede engendrar a cambio de una var global
    /// El def debe existir en spawn/plantillas.
    #[serde(default)]
    engendrables: Vec<crate::mundo::Engendrable>,
    /// Máquina de estados acotada (FSM v1): transiciones entre defs
    /// por triggers cerrados (evento de cliente, timer, dominio).
    #[serde(default)]
    fsm: Option<FsmJson>,
    /// Generación pasiva de stock por bando: abono cada
    /// `cada` ticks. Validado duro (cantidad/cada > 0).
    #[serde(default)]
    genera: Option<GeneraJson>,
    /// HP al transformarse en el sitio hacia esta def.
    #[serde(default)]
    hp_al_transformar: crate::mundo::HpAlTransformar,
}

/// Generación pasiva declarada en la plantilla.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GeneraJson {
    stock: String,
    cantidad: i32,
    cada: u32,
    /// Tile (por id de autoría) bajo el que sí genera; fuera de él
    /// produce cero. Nombre desconocido = error duro.
    #[serde(default)]
    sobre_tile: Option<String>,
}

/// FSM declarada en la plantilla (FSM v1): lista cerrada de
/// transiciones; el estado del cuerpo es su def vigente.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FsmJson {
    transiciones: Vec<TransicionJson>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TransicionJson {
    cuando: CuandoJson,
    a: String,
}

/// Trigger cerrado de una transición (sin expresiones libres):
/// `{"evento": true}` | `{"timer": ticks}` | `{"dominio": nombre}`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum CuandoJson {
    Evento { evento: bool },
    Timer { timer: u32 },
    Dominio { dominio: String },
}

/// Contenedor declarado por una entrada. `contents` es el
/// estado inicial; el resto es config del def.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContenedorJson {
    #[serde(default)]
    acepta: Vec<String>,
    #[serde(default)]
    max: Option<u32>,
    #[serde(default)]
    capacidad: HashMap<String, u32>,
    #[serde(default)]
    equipo: bool,
    #[serde(default)]
    contents: HashMap<String, u32>,
    /// Config de emisor del slot; exige `equipo` y `max: 1`.
    #[serde(default)]
    emisor: Option<EmisorJson>,
}

/// Emisor de un slot de arma: los ejes de una torreta sin
/// `ataque` ni estado.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmisorJson {
    #[serde(default)]
    offset: [i32; 2],
    #[serde(default)]
    giro: i32,
    #[serde(default)]
    arco: Option<ArcoJson>,
    #[serde(default)]
    canon: i32,
    #[serde(default)]
    objetivo: Option<Objetivo>,
    #[serde(default = "auto_por_defecto")]
    auto: bool,
    #[serde(default)]
    cuando: Option<crate::vocabulario::events::Condition>,
    #[serde(default)]
    retorno: Option<RetornoJson>,
    #[serde(default)]
    descanso: Option<DescansoJson>,
}

/// Valida los ítems iniciales contra la config de su contenedor
/// (stacks, tags y capacidad). Los ítems ya existen en `items`.
fn validar_contenido_inicial(
    id_juego: &str,
    entrada_id: &str,
    nombre: &str,
    def: &crate::mundo::ContenedorDef,
    contents: &HashMap<String, u32>,
    items: &HashMap<String, ItemDef>,
) -> anyhow::Result<()> {
    if let Some(max) = def.max {
        ensure!(
            contents.len() as u32 <= max,
            "{id_juego}: spawn '{entrada_id}' contenedor '{nombre}' nace con {} stacks y `max: {max}`",
            contents.len()
        );
    }
    if !def.acepta.is_empty() {
        for item in contents.keys() {
            let acepta = items
                .get(item)
                .is_some_and(|item_def| item_def.tags.iter().any(|tag| def.acepta.contains(tag)));
            ensure!(
                acepta,
                "{id_juego}: spawn '{entrada_id}' contenedor '{nombre}' nace con '{item}', que no lleva ningún tag de `acepta`"
            );
        }
    }
    for (dimension, tope) in &def.capacidad {
        let usado: u64 = contents
            .iter()
            .map(|(item, cantidad)| {
                items
                    .get(item)
                    .and_then(|def| def.dimensiones.get(dimension))
                    .map_or(0, |dimension| u64::from(*dimension) * u64::from(*cantidad))
            })
            .sum();
        ensure!(
            usado <= u64::from(*tope),
            "{id_juego}: spawn '{entrada_id}' contenedor '{nombre}' nace con {usado} de '{dimension}' y capacidad {tope}"
        );
    }
    Ok(())
}




fn radio_de_def() -> i32 {
    409
}

/// Lee el radio declarado tal cual (0 explícito incluido). El
/// default cuando falta viene de `radio_de_def` en el atributo.
fn radio_desde_json<'de, D>(des: D) -> Result<i32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    i32::deserialize(des)
}

/// Receta de producción declarada por el contenido: dato para
/// el cliente componer (sin lógica en el Mundo).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RecetaProduccion {
    pub def: String,
    pub costo: HashMap<String, i64>,
    pub ticks: u32,
    pub reunion: (i32, i32),
}

#[derive(Deserialize)]
struct RecetaJson {
    def: String,
    #[serde(default)]
    costo: HashMap<String, i64>,
    ticks: u32,
    #[serde(default)]
    reunion: Option<[i32; 2]>,
}

#[derive(Clone, Deserialize)]
struct ProyectilJson {
    id: String,
    vel: i32,
    ttl: u32,
    danio: i32,
    /// Tipo del daño; ausente = sin tipo (neutro).
    #[serde(default)]
    canal: Option<String>,
    #[serde(default = "radio_proy_de_def")]
    radio: i32,
    /// Cadencia de viraje hacia el target (rumbo/tick) — guiado; ausente
    /// = balístico.
    #[serde(default)]
    guiado: Option<i32>,
    /// Rozamiento por tick, fracción 1024; ausente = 0.
    #[serde(default)]
    fric: i32,
    /// Magnitud al nacer (opt-in): ausente = `vel` plena.
    #[serde(default)]
    vel_inicial: Option<i32>,
    /// Herencia de velocidad del lanzador: fracción 0..=1024
    /// proyectada sobre el rumbo del disparo; ausente = 0.
    #[serde(default)]
    hereda_velocidad: i32,
    /// Aceleración por tick hasta `vel` (opt-in); ausente = 0.
    #[serde(default)]
    acel: i32,
    /// Colisión declarada: `todo` (default) ·
    /// `solo_objetivo` · `ninguna`.
    #[serde(default)]
    colision: crate::mundo::Colision,
    /// Rebotes opt-in en muro (1..=8); ausente = 0 (histórico).
    #[serde(default)]
    rebotes: Option<u8>,
    /// Daño en área al expirar.
    #[serde(default)]
    al_expirar: Option<crate::mundo::ImpactoArea>,
    /// Tiro a punto fijo: el área revienta al cruzar el punto congelado
    /// al disparar. Ausente = explosión al TTL.
    #[serde(default)]
    punto_llegada: bool,
    /// Dispersión del punto por disparo (radio 1024); ausente
    /// = tiro exacto.
    #[serde(default)]
    dispersion: i32,
    /// Dispersión de la magnitud inicial (fracción 1024);
    /// ausente = sin variar.
    #[serde(default)]
    dispersion_vel: i32,
    /// Medio-cono angular al nacer, 1/1024 de
    /// vuelta; ausente = tiro recto. Incompatible con punto_llegada.
    #[serde(default)]
    dispersion_angulo: i32,
    /// Var de escala de la puntería: nombre de una var de la
    /// entidad que dispara; ausente = ×1.
    #[serde(default)]
    dispersion_escala_var: Option<String>,
    /// Daño a la celda que detiene el proyectil.
    #[serde(default)]
    al_impactar: Option<crate::mundo::DanioCelda>,
    /// Efectos aplicados al cuerpo impactado (curación/daño/buffs).
    #[serde(default)]
    efectos: Vec<crate::mundo::EfectoDef>,
    /// Impulso físico al blanco al impactar (unidades 1024; 0 = no-op).
    #[serde(default)]
    empuje_blanco: i32,
}

fn radio_proy_de_def() -> i32 {
    128
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spawn {
    entities: Vec<Entrada>,
}

/// Busca el manifiesto de un juego MVS-R en su casa propia
/// (`contenido/labs/<id>` o `contenido/juegos/<id>`).
fn buscar_manifiesto(raiz: &PathBuf, id_juego: &str) -> Option<PathBuf> {
    ["labs", "juegos"]
        .iter()
        .map(|sub| raiz.join(sub).join(id_juego).join("manifest.json"))
        .find(|ruta| ruta.is_file())
}


/// Huella estable del texto del manifiesto:
/// FNV-1a de 64 bits sobre los bytes tal cual están en disco. El
/// save la viaja y `cargar_sobre` exige que coincida con la del
/// manifiesto destino (defs nunca dentro del save).
fn huella_manifiesto(texto: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in texto.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Claves que el manifiesto acepta en la raíz. Es el contrato cerrado
/// del schema (`docs/schemas/mvsr-manifest.schema.json`); cualquier otra
/// es error duro (un typo no puede caer en un default silencioso).
const CLAVES_RAIZ: &[&str] = &[
    "id",
    "name",
    "version",
    "description",
    "_comentario",
    "engine",
    "tick_hz",
    "seed",
    "dominios",
    "capacidades",
    "jugador",
    "mapa",
    "tiles",
    "tile_ids",
    "items",
    "proyectiles",
    "solidos",
    "spawn",
    "vars",
    "stocks",
    "equipos",
    "modificadores_globales",
    "ruta",
    "plantillas",
    "recompensa_kill",
    "recompensa_oleada",
    "ayuda",
    "cron",
    "objetivo",
    "fin",
    "eventos",
    "respawns",
    "bandas",
    "ambiente",
    "feed",
];

fn cargar_manifiesto_id(
    raiz: &PathBuf,
    id_juego: &str,
    semilla_forzada: Option<u64>,
) -> anyhow::Result<Manifiesto> {
    // El contenido vive en `contenido/labs/<id>/` o
    // `contenido/juegos/<id>/`; el directorio sigue el id pedido.
    let ruta_manifest = buscar_manifiesto(raiz, id_juego)
        .with_context(|| {
            format!("el faro no encuentra '{id_juego}' bajo {}/(labs|juegos)/", raiz.display())
        })?;
    let base = ruta_manifest.parent().expect("manifest.json tiene dir").to_path_buf();
    let texto = std::fs::read_to_string(&ruta_manifest)
        .with_context(|| format!("no se lee {}", ruta_manifest.display()))?;
    cargar_manifiesto_texto(id_juego, base, &texto, None, semilla_forzada)
}

/// Carga un juego desde memoria, sin filesystem: el driver WASM embebe
/// el `manifest.json` y el `.map.bin` y los pasa tal cual. Misma
/// validación que `cargar`; `mapa_bin` es obligatorio si el manifiesto
/// declara `mapa`. El `dir` resultante queda vacío (no hay rutas
/// relativas que resolver).
pub fn cargar_desde_memoria(
    id_juego: &str,
    texto_manifest: &str,
    mapa_bin: Option<&[u8]>,
) -> anyhow::Result<Manifiesto> {
    cargar_manifiesto_texto(
        id_juego,
        PathBuf::new(),
        texto_manifest,
        mapa_bin,
        None,
    )
}

fn cargar_manifiesto_texto(
    id_juego: &str,
    base: PathBuf,
    texto: &str,
    mapa_bin: Option<&[u8]>,
    semilla_forzada: Option<u64>,
) -> anyhow::Result<Manifiesto> {
    let manifiesto_hash = huella_manifiesto(texto);
    let mut valor: serde_json::Value = serde_json::from_str(texto)?;
    // `_comentario` (convencion de documentacion
    // en todo el contenido) se retira recursivamente antes de
    // deserializar para que nunca se confunda con una clave; las
    // claves retiradas se rechazan abajo con error duro.
    fn quitar_comentarios(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(mapa) => {
                mapa.remove("_comentario");
                for hijo in mapa.values_mut() {
                    quitar_comentarios(hijo);
                }
            }
            serde_json::Value::Array(lista) => {
                for hijo in lista.iter_mut() {
                    quitar_comentarios(hijo);
                }
            }
            _ => {}
        }
    }
    quitar_comentarios(&mut valor);
    {
        let mapa = valor.as_object().with_context(|| {
            format!("{id_juego}: el manifiesto raíz debe ser un objeto JSON")
        })?;
        for clave in mapa.keys() {
            ensure!(
                CLAVES_RAIZ.contains(&clave.as_str()),
                "{id_juego}: clave desconocida en la raíz del manifiesto: '{clave}'"
            );
        }
    }
    // Las claves retiradas son error
    // duro de carga en cualquier seccion (no aviso del pase crudo):
    // el contrato ya no las acepta y fingir que cargan es la deriva
    // que el candado existe para cortar. `_comentario` ya salio
    // arriba.
    fn rechazar_claves_retiradas(v: &serde_json::Value, ruta: &str, id_juego: &str) -> anyhow::Result<()> {
        const RETIRADAS: &[&str] = &[
            "regenera_hp", "escudo_max", "escudo_regen", "escudo_lleno_al_nacer",
            "escudo_mult", "muere_al_atacar", "al_morir", "al_morir_area",
            "spawn_al_morir", "al_morir_proyectiles",
        ];
        match v {
            serde_json::Value::Object(mapa) => {
                for clave in RETIRADAS {
                    if mapa.contains_key(*clave) {
                        anyhow::bail!(
                            "{id_juego}: clave retirada '{clave}' en {ruta}"
                        );
                    }
                }
                for (clave, hijo) in mapa {
                    rechazar_claves_retiradas(hijo, &format!("{ruta}.{clave}"), id_juego)?;
                }
                Ok(())
            }
            serde_json::Value::Array(lista) => {
                for hijo in lista {
                    rechazar_claves_retiradas(hijo, ruta, id_juego)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    rechazar_claves_retiradas(&valor, "$", id_juego)?;
    // (correccion B): las vars de casilla comparten el `VarDef`
    // permisivo del vocabulario; sin este escaneo, claves de entidad
    // (`cuenta_regresiva`, `al_cero_entidad`) se ignorarian en
    // silencio. Antes el tipo propio de casilla las rechazaba.
    fn rechazar_claves_en_vars_de_casilla(
        v: &serde_json::Value,
        ruta: &str,
        id_juego: &str,
    ) -> anyhow::Result<()> {
        match v {
            serde_json::Value::Object(mapa) => {
                if let Some(serde_json::Value::Object(casilla)) = mapa.get("casilla") {
                    if let Some(serde_json::Value::Object(vars)) = casilla.get("vars") {
                        for (nombre, decl) in vars {
                            if let serde_json::Value::Object(decl) = decl {
                                for clave in decl.keys() {
                                    if !matches!(clave.as_str(), "init" | "min" | "max") {
                                        anyhow::bail!(
                                            "{id_juego}: clave '{clave}' en {ruta}.casilla.vars.{nombre} — las vars de casilla solo declaran init/min/max (cuenta_regresiva y al_cero_entidad son de entidad)"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                for (clave, hijo) in mapa {
                    rechazar_claves_en_vars_de_casilla(hijo, &format!("{ruta}.{clave}"), id_juego)?;
                }
                Ok(())
            }
            serde_json::Value::Array(lista) => {
                for hijo in lista {
                    rechazar_claves_en_vars_de_casilla(hijo, ruta, id_juego)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    rechazar_claves_en_vars_de_casilla(&valor, "$", id_juego)?;
    match valor["engine"].as_str() {
        Some("mvsr") => {}
        Some(otro) => bail!(
            "el juego '{id_juego}' declara `engine: \"{otro}\"` — el faro espera `engine: \"mvsr\"`"
        ),
        None => bail!(
            "el juego '{id_juego}' no declara `engine: \"mvsr\"`"
        ),
    }
    ensure!(
        valor["id"] == serde_json::Value::String(id_juego.into()),
        "el manifiesto declara id '{}' pero se pidió '{id_juego}'",
        valor["id"].as_str().unwrap_or("<sin id>")
    );
    ensure!(
        valor.get("oleadas").is_none(),
        "{id_juego}: 'oleadas' se retiró; el contenido declara `cron` con `tick` y `spawn_entity`"
    );
    revisar_ataques_proyectil(&valor, id_juego)?;
    // Registro cerrado de dominios, compilado antes de deserializar
    // ítems/spawn porque `dominios_ataque` viaja como nombres en el
    // manifiesto y como máscara en el runtime/save.
    let dominios = crate::dominios::RegistroDominios::desde_manifest(&valor, id_juego)?;
    compilar_dominios_ataque(&mut valor, &dominios, id_juego)?;
    let hz = match valor.get("tick_hz") {
        None => 20,
        Some(crudo) => crudo.as_u64().with_context(|| {
            format!("{id_juego}: `tick_hz` debe ser un entero >= 1 (no {crudo})")
        })?,
    };
    ensure!(hz > 0, "{id_juego}: `tick_hz` debe ser mayor a 0");
    // Capacidades: registro cerrado de dimensiones de ítem
    // (`masa`/`volumen`/…); un nombre usado y no declarado es error.
    let capacidades = crate::item::RegistroCapacidades::desde_manifest(&valor, id_juego)?;
    // Ítems: modelo propio y cerrado del motor; un campo desconocido
    // (slot/capacidad/efectos de otros modelos) es error, no un no-op.
    // Opcional, ausente = cero.
    let items: HashMap<String, ItemDef> = match valor.pointer("/items") {
        None | Some(serde_json::Value::Null) => HashMap::new(),
        Some(crudo_items) => {
            let tabla: HashMap<String, ItemDef> = serde_json::from_value(crudo_items.clone())
                .with_context(|| format!("{id_juego}: 'items' inválido"))?;
            ensure!(
                tabla.values().all(|i| !i.name.trim().is_empty()),
                "{id_juego}: un ítem declara `name` vacío"
            );
            tabla
        }
    };
    for (id, def) in &items {
        validar_capas(id_juego, &format!("item '{id}'"), &def.capas)?;
        if let Some(efecto) = &def.efecto {
            validar_efectos(
                id_juego,
                &format!("item '{id}'"),
                std::slice::from_ref(efecto),
            )?;
            ensure!(
                !efecto.ops.is_empty() || !efecto.modificadores.is_empty(),
                "{id_juego}: item '{id}' `efecto` sin `ops` ni `modificadores` (no hace nada)"
            );
        }
        ensure!(
            def.usar_cerca_radio >= 1,
            "{id_juego}: item '{id}' `usar_cerca_radio` 0 (nunca estaría cerca)"
        );
        if let Some(defs) = &def.usar_cerca_defs {
            ensure!(
                !defs.is_empty(),
                "{id_juego}: item '{id}' `usar_cerca_defs` no puede ser una lista vacía"
            );
            for cerca_def in defs {
                ensure!(
                    !cerca_def.trim().is_empty(),
                    "{id_juego}: item '{id}' `usar_cerca_defs` contiene una def vacía"
                );
            }
        }
        for dimension in def.dimensiones.keys() {
            ensure!(
                capacidades.contiene(dimension),
                "{id_juego}: item '{id}' `dimensiones['{dimension}']` no está declarado en `capacidades`"
            );
        }
        if let Some(uso) = &def.uso {
            ensure!(
                uso.efectos.len() == 1,
                "{id_juego}: item '{id}' `uso` exige exactamente un efecto"
            );
            for (coste, cantidad) in &uso.coste {
                ensure!(
                    items.contains_key(coste),
                    "{id_juego}: item '{id}' `uso.coste` apunta al ítem inexistente '{coste}'"
                );
                ensure!(
                    *cantidad >= 1,
                    "{id_juego}: item '{id}' `uso.coste['{coste}']` debe ser >= 1"
                );
            }
            if let Some(sobre) = &uso.sobre {
                ensure!(
                    !sobre.is_empty(),
                    "{id_juego}: item '{id}' `uso.sobre` no puede ser una lista vacía"
                );
                for tile in sobre {
                    ensure!(
                        !tile.trim().is_empty(),
                        "{id_juego}: item '{id}' `uso.sobre` con tile vacío"
                    );
                }
            }
            ensure!(
                uso.sobre.is_none()
                    || matches!(
                        uso.efectos.first(),
                        Some(crate::item::EfectoUso::SetTile { .. })
                    ),
                "{id_juego}: item '{id}' `uso.sobre` solo vale con efecto `set_tile`"
            );
            for efecto in &uso.efectos {
                match efecto {
                    crate::item::EfectoUso::SetTile { tile } => ensure!(
                        !tile.trim().is_empty(),
                        "{id_juego}: item '{id}' `uso` con `set_tile` vacío"
                    ),
                    crate::item::EfectoUso::Engendrar { def } => ensure!(
                        !def.trim().is_empty(),
                        "{id_juego}: item '{id}' `uso` con `engendrar` vacío"
                    ),
                }
            }
        }
    }
    let items_nombres: HashSet<String> = items.keys().cloned().collect();
    let semilla_manifiesto = match valor.get("seed") {
        None => 0,
        Some(crudo) => crudo.as_u64().with_context(|| {
            format!("{id_juego}: `seed` debe ser un entero >= 0 (no {crudo})")
        })?,
    };
    let semilla = semilla_forzada.unwrap_or(semilla_manifiesto);
    // Override por --seed para sesiones rápidas; el manifiesto manda
    // cuando no se pasa el flag.
    // La igualación schema↔loader: el schema exige id/name/version/
    // description/engine/spawn; el loader también (el schema no pide
    // nada que el loader tolere en silencio).
    for clave in ["name", "version", "description"] {
        ensure!(
            valor.get(clave).and_then(serde_json::Value::as_str).is_some_and(|s| !s.is_empty()),
            "{id_juego}: el manifiesto debe declarar '{clave}' (string no vacío)"
        );
    }
    // Los nombres de vars globales se conocen antes de armar tiles y
    // cuerpos: las ofertas de celda pueden condicionar por var.
    let vars_nombres: HashSet<String> = valor
        .pointer("/vars")
        .and_then(serde_json::Value::as_object)
        .map(|v| v.keys().cloned().collect())
        .unwrap_or_default();
    // El registro de dominios ya se compiló arriba (antes de ítems,
    // para traducir `dominios_ataque`); tiles y cuerpos solo llevan
    // máscaras.
    // El runtime de ítems existe antes de engendrar: un arma que nace
    // equipada materializa su torreta.
    let mut mundo = Mundo::nuevo(semilla)
        .con_items(&items)
        .con_tiles(cargar_tiles(&valor, id_juego, &items_nombres, &vars_nombres, &dominios)?);
    // Vars de casilla declaradas: un daño a celda que no exista en
    // ninguna casilla no puede tocar nada; es contenido muerto.
    let vars_casilla: HashSet<String> = mundo
        .tiles()
        .values()
        .filter_map(|tile| tile.casilla.as_ref())
        .flat_map(|casilla| casilla.vars.keys().cloned())
        .collect();
    // Los `uso.efectos.set_tile` se cruzan contra el catálogo ya cargado;
    // un tile inexistente es error de autor, no un no-op al ejecutar.
    for (id, def) in &items {
        if let Some(uso) = &def.uso {
            if let Some(sobre) = &uso.sobre {
                for tile in sobre {
                    ensure!(
                        mundo.tile_id(tile).is_some(),
                        "{id_juego}: item '{id}' `uso.sobre` apunta al tile inexistente '{tile}'"
                    );
                }
            }
            for efecto in &uso.efectos {
                match efecto {
                    crate::item::EfectoUso::SetTile { tile } => ensure!(
                        mundo.tile_id(tile).is_some(),
                        "{id_juego}: item '{id}' `uso` apunta al tile inexistente '{tile}'"
                    ),
                    crate::item::EfectoUso::Engendrar { .. } => {}
                }
            }
        }
    }
    // Mapa binario: el manifiesto conserva la ruta de autoría
    // `.map`, pero el runtime lee solo el artefacto binario `.map.bin`.
    // No hay fallback de texto en producción.
    if let Some(ruta_mapa) = valor.pointer("/mapa").and_then(serde_json::Value::as_str) {
        if !mundo.tiles().is_empty() {
            ensure!(
                valor
                    .get("tile_ids")
                    .and_then(serde_json::Value::as_object)
                    .is_some_and(|tabla| !tabla.is_empty()),
                "{id_juego}: un mapa con `tiles` exige `tile_ids` no vacío"
            );
        }
        let mapa = if let Some(bytes) = mapa_bin {
            Mapa::desde_binario_bytes(bytes).with_context(|| {
                format!("{id_juego}: el .map.bin embebido no se puede leer")
            })?
        } else {
            ensure!(
                !base.as_os_str().is_empty(),
                "{id_juego}: el manifiesto declara `mapa` pero no se pasaron bytes del .map.bin embebido"
            );
            let fuente = base.join(ruta_mapa);
            let mut nombre_bin = fuente.as_os_str().to_os_string();
            nombre_bin.push(".bin");
            let ruta_bin = PathBuf::from(nombre_bin);
            Mapa::desde_binario(&ruta_bin).with_context(|| {
                format!(
                    "{id_juego}: falta {}; compila los mapas (.map a .map.bin) antes de cargar",
                    ruta_bin.display()
                )
            })?
        };
        if !mundo.tiles().is_empty() {
            for id in mapa.ids() {
                ensure!(
                    mundo.tile_def(id).is_some(),
                    "{id_juego}: el binario usa el tile ID {id}, ausente de `tiles`; recompila el mapa"
                );
            }
            // Por chunks: validar cada celda no debe materializar el
            // mapa (en archivo, cada chunk se lee una vez y sale de
            // la caché; la memoria queda acotada a cualquier escala).
            mapa.recorrer_cima(|cx, cy, id, solida| {
                let blocks = mundo
                    .tile_def(id)
                    .expect("el ID se validó arriba")
                    .blocks;
                ensure!(
                    solida == blocks,
                    "{id_juego}: el flag SOLIDO de ({cx}, {cy}) no coincide con `blocks` del tile '{}'; recompila el mapa",
                    mundo.tile_def(id).expect("el ID se validó arriba").id
                );
                Ok(())
            })?;
        }
        mundo = mundo.con_mapa(mapa);
    }
    // Una oferta que apunta a una capa exige mapa y una entrada dentro de
    // la pila. Vive fuera del bloque del mapa para que `validate`
    // también rechace el contenido muerto de un juego sin mapa.
    let estratos = mundo.mapa().map_or(0, |mapa| mapa.estratos());
    for tile in mundo.tiles().values() {
        for oferta in &tile.ofertas {
            let entrada = match &oferta.accion {
                AccionOferta::VarCelda { entrada, .. }
                | AccionOferta::SetTile { entrada, .. } => *entrada,
            };
            if let Some(entrada) = entrada {
                ensure!(
                    estratos > 0,
                    "{id_juego}: tile '{}' oferta '{}' usa `entrada` pero el juego no declara mapa",
                    tile.id,
                    oferta.id
                );
                ensure!(
                    (entrada as usize) < estratos,
                    "{id_juego}: tile '{}' oferta '{}' apunta a la entrada {entrada}, fuera de la pila ({estratos} estratos)",
                    tile.id,
                    oferta.id
                );
            }
        }
    }
    // El camino del manifiesto: un solo camino por juego;
    // los puntos deben estar dentro del mapa y fuera de las celdas
    // sólidas (el juego no puede querer un camino imposible).
    let ruta: Vec<Pos> = match valor.get("ruta") {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(crudo_ruta) => {
            let puntos: Vec<[i32; 2]> = serde_json::from_value(crudo_ruta.clone())
                .with_context(|| format!("{id_juego}: 'ruta' debe ser una lista de puntos [x, y]"))?;
            ensure!(!puntos.is_empty(), "{id_juego}: 'ruta' vacía");
            let mapa_para_ruta = mundo.mapa().cloned();
            for (i, p) in puntos.iter().enumerate() {
                let (px, py) = (p[0], p[1]);
                if let Some(mapa) = mapa_para_ruta.as_ref() {
                    let max_x = mapa.ancho() as i64 * 1024;
                    let max_y = mapa.alto() as i64 * 1024;
                    ensure!(
                        px as i64 >= 0 && py as i64 >= 0 && (px as i64) < max_x && (py as i64) < max_y,
                        "{id_juego}: 'ruta' punto #{i} ({px}, {py}) fuera del mapa"
                    );
                    let (cx, cy) = (px.div_euclid(1024), py.div_euclid(1024));
                    ensure!(
                        !mapa.es_solida(cx, cy),
                        "{id_juego}: 'ruta' punto #{i} ({px}, {py}) cae en celda sólida"
                    );
                }
            }
            puntos.into_iter().map(|p| Pos::new(p[0], p[1])).collect()
        }
    };
    let hay_ruta = !ruta.is_empty();
    mundo = mundo.con_ruta(ruta);
    // Plantillas de proyectil del manifiesto; los ids
    // quedan a mano para validar el `ataque.proyectil` de las torretas.
    let mut plantillas_ids: HashSet<String> = HashSet::new();
    if let Some(crudo_defs) = valor.pointer("/proyectiles") {
        let defs_json: Vec<ProyectilJson> = serde_json::from_value(crudo_defs.clone())
            .with_context(|| format!("{id_juego}: 'proyectiles' inválido"))?;
        let mut defs = Vec::with_capacity(defs_json.len());
        for d in defs_json {
            let def = armar_proyectil(id_juego, d, &vars_casilla)?;
            plantillas_ids.insert(def.id.clone());
            defs.push(def);
        }
        mundo = mundo.con_proyectiles(defs);
    }
    let crudo = valor
        .pointer("/spawn")
        .with_context(|| format!("{id_juego}: el manifiesto debe traer 'spawn'"))?;
    let spawn: Spawn = serde_json::from_value(crudo.clone())
        .with_context(|| format!("{id_juego}: 'spawn' inválido"))?;
    // Plantillas: defs engendrables solo por cron o
    // `Orden::Engendrar`. Mismo formato que spawn; se registran en el
    // mundo PERO no se engenderan al cargar.
    let plantillas_json: Vec<Entrada> = valor
        .pointer("/plantillas")
        .map(|crudo| serde_json::from_value(crudo.clone()))
        .transpose()
        .with_context(|| format!("{id_juego}: 'plantillas' inválido"))?
        .unwrap_or_default();
    // Tags por def: registro temprano — se fijan antes de
    // crear spawns y registrarse queda igual post-clonado.
    let mut tags_spawn: HashMap<String, Vec<String>> = HashMap::new();
    for plantilla_entrada in plantillas_json.iter() {
        if let Some(tags) = &plantilla_entrada.tags {
            if !tags.is_empty() {
                tags_spawn.insert(plantilla_entrada.id.clone(), tags.clone());
            }
        }
    }
    for spawn_entrada in spawn.entities.iter() {
        if let Some(tags) = &spawn_entrada.tags {
            if !tags.is_empty() {
                tags_spawn.insert(spawn_entrada.id.clone(), tags.clone());
            }
        }
    }
    // El pool conocido es la unión de ambas listas: los spawn
    // engenderados al cargar más estas plantillas — ambos nombres
    // pueden ser target del `en` de `Cercano` o del cron.
    let mut spawn_names: HashSet<String> = spawn
        .entities
        .iter()
        .map(|e| e.id.clone())
        .collect();
    spawn_names.extend(plantillas_json.iter().map(|e| e.id.clone()));
    for (id, def) in &items {
        if let Some(uso) = &def.uso {
            for efecto in &uso.efectos {
                if let crate::item::EfectoUso::Engendrar { def } = efecto {
                    ensure!(
                        spawn_names.contains(def),
                        "{id_juego}: item '{id}' `uso` engendra el spawn inexistente '{def}'"
                    );
                }
            }
        }
        if let Some(defs) = &def.usar_cerca_defs {
            for cerca_def in defs {
                ensure!(
                    spawn_names.contains(cerca_def),
                    "{id_juego}: item '{id}' `usar_cerca_defs` '{cerca_def}' no está en spawn/plantillas"
                );
            }
        }
        if let Some(ataque) = &def.ataque {
            validar_ataque(
                id_juego,
                &format!("item '{id}'"),
                ataque,
                &plantillas_ids,
                &spawn_names,
                &vars_casilla,
            )?;
            if let Some(item) = &ataque.cuesta_item {
                ensure!(
                    items.contains_key(item),
                    "item '{id}': `cuesta_item` '{item}' no está declarado en `items`"
                );
            }
        }
    }
    // Stocks y recetas antes de consumir las entradas: el coste de una
    // receta se valida contra los stocks declarados.
    let mut mundo = cargar_stocks(id_juego, mundo, &valor)?;
    mundo = cargar_equipos(id_juego, mundo, &valor)?;
    let recetas = armar_recetas(
        id_juego,
        &spawn.entities,
        &plantillas_json,
        &spawn_names,
        &mundo.stocks_def,
    )?;
    // Defs de cuerpo conocidas (spawn + plantillas): `plantillas_ids`
    // a secas serían los ids de proyectiles, que no convierten nada.
    let defs_conocidas = spawn_names.clone();
    for entrada in plantillas_json {
        let id = entrada.id.clone();
        let cuerpo = armar_cuerpo(id_juego, entrada, &plantillas_ids, &spawn_names, hay_ruta, &items, &items_nombres, &capacidades, &vars_nombres, &vars_casilla, &dominios, mundo.tiles())?;
        validar_al_cero_entidades(id_juego, &id, &cuerpo, &mundo, &defs_conocidas)?;
        mundo.registrar_spawn_def(id, cuerpo);
    }
    for entrada in spawn.entities {
        let id = entrada.id.clone();
        let (px, py) = (entrada.pos[0], entrada.pos[1]);
        let (vx, vy) = (entrada.vel[0], entrada.vel[1]);
        let cuerpo = armar_cuerpo(id_juego, entrada, &plantillas_ids, &spawn_names, hay_ruta, &items, &items_nombres, &capacidades, &vars_nombres, &vars_casilla, &dominios, mundo.tiles())?;
        validar_al_cero_entidades(id_juego, &id, &cuerpo, &mundo, &defs_conocidas)?;
        mundo.engendrar_def(Pos::new(px, py), (vx, vy), &id, cuerpo);
    }
    // El jugador declarado: el manifiesto lo nombra y el
    // driver no adivina. Un nombre que no existe = error duro de
    // carga; sin declaración el juego no tiene jugador.
    let jugador = match valor.get("jugador") {
        None | Some(serde_json::Value::Null) => None,
        Some(bruto) => {
            let nombre = bruto
                .as_str()
                .with_context(|| format!("{id_juego}: `jugador` debe ser el nombre de un spawn"))?;
            let id = mundo
                .nombres()
                .get(nombre)
                .copied()
                .with_context(|| {
                    format!(
                        "{id_juego}: `jugador` '{nombre}' no es el nombre de ningún spawn del manifiesto"
                    )
                })?;
            Some(id)
        }
    };
    // Bandas por def: distancia viva al ancla decide
    // cadencia de think; ausente o `false` → sin bandas (think cada tick).
    let jugador_nombre = valor
        .get("jugador")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    if let Some(crudo_bandas) = valor.pointer("/bandas") {
        let sin_bandas = crudo_bandas.is_boolean() && crudo_bandas.as_bool() == Some(false);
        if !sin_bandas {
            if crudo_bandas.is_boolean() {
                bail!("{id_juego}: 'bandas' debe ser `false` o un objeto");
            }
            let b: BandasDefJson = serde_json::from_value(crudo_bandas.clone())
                .with_context(|| format!("{id_juego}: 'bandas' inválido"))?;
            ensure!(b.ambiente >= 1, "{id_juego}: `bandas.ambiente` debe ser ≥ 1");
            ensure!(b.activo >= 1, "{id_juego}: `bandas.activo` debe ser ≥ 1");
            ensure!(
                b.rango_activo < b.rango_ambiente,
                "{id_juego}: `bandas.rango_activo` debe ser menor que `bandas.rango_ambiente`"
            );
            ensure!(b.histeresis >= 0, "{id_juego}: `bandas.histeresis` no puede ser negativa");
            let anclas = match b.anclas {
                Some(a) => {
                    ensure!(!a.is_empty(), "{id_juego}: `bandas.anclas` vacío");
                    for ancla in &a {
                        match ancla.strip_prefix('#') {
                            Some(tag) => ensure!(
                                tags_spawn.values().any(|v| v.iter().any(|t| t == tag)),
                                "{id_juego}: `bandas.anclas` apunta a '#{tag}' pero ningún def lo declara"
                            ),
                            None => ensure!(
                                spawn_names.contains(ancla),
                                "{id_juego}: `bandas.anclas` apunta a '{ancla}', que no es spawn/def conocido"
                            ),
                        }
                    }
                    a
                }
                None => {
                    vec![jugador_nombre
                        .clone()
                        .expect("{id_juego}: `bandas` sin `anclas`: el manifiesto no declara `jugador`")]
                }
            };
            mundo = mundo.con_bandas(BandasConfig {
                ambiente: b.ambiente,
                activo: b.activo,
                rango_ambiente: b.rango_ambiente,
                rango_activo: b.rango_activo,
                histeresis: b.histeresis,
                anclas,
            });
        }
    }
    let mundo = cargar_vars_globales(id_juego, mundo, &valor)?;
    let vars_entidad_todas = vars_de_entidades(&mundo);
    for (item_id, def) in &items {
        for var in def.da_var.keys() {
            ensure!(
                vars_nombres.contains(var) || vars_entidad_todas.contains(var),
                "{id_juego}: item '{item_id}' `give_vars` usa la var '{var}' no declarada en 'vars' ni en las `vars` de ninguna entidad"
            );
        }
    }
    validar_bandos(id_juego, &mundo)?;
    // El cron/objetivo/fin del manifiesto: acciones por
    // tick, muertes que pagan y condiciones de fin — cada entrada se
    // valida duro y las vars nombradas deben estar declaradas.
    let cron = armar_cron(id_juego, &valor, &vars_nombres, &mundo, &spawn_names)?;
    let mundo = mundo.con_cron(cron);
    // Ambiente global: reglas de stats por condición de vars globales;
    // los bandos nombrados deben existir en `stocks`.
    let modificadores_globales =
        armar_modificadores_globales(id_juego, &valor, &vars_nombres, &mundo)?;
    let mundo = mundo.con_modificadores_globales(modificadores_globales);
    let objetivo = armar_objetivo(id_juego, &valor, &vars_nombres, &spawn_names)?;
    let respawns = armar_respawns(id_juego, &valor, &spawn_names)?;
    let fin = armar_fin(id_juego, &valor, &vars_nombres, &mundo)?;
    validar_censos(id_juego, &mundo, fin.as_ref(), &defs_conocidas)?;
    // `dispersion_escala_var`: la plantilla nombra una var
    // del tirador; si el cuerpo no la declara, la escala nacería en
    // ×1 en silencio. Error duro por def, como `capas`. El
    // cruce incluye torretas de ítem: cada cuerpo con slot
    // emisor se cruza contra los ítems que el slot acepta. El disparo
    // 6a (plantilla por nombre, sin torreta) no es decidible en
    // estático: ahí la ausencia de la var nace en ×1 por convención
    // documentada.
    for (nombre_def, cuerpo) in mundo.spawn_defs() {
        for torreta in &cuerpo.torretas {
            if let Some(ataque) = &torreta.ataque
                && let Some(pid) = &ataque.proyectil
                && let Some(plantilla) = mundo
                    .plantillas_proy()
                    .iter()
                    .find(|p| &p.id == pid)
                && let Some(var) = &plantilla.dispersion_escala_var
            {
                ensure!(
                    cuerpo.vars.contains_key(var),
                    "{id_juego}: el spawn '{nombre_def}' dispara '{pid}' con `dispersion_escala_var: {var}` que no está en sus `vars`"
                );
            }
        }
    }
    for (nombre_def, cuerpo) in mundo.spawn_defs() {
        for (nombre_slot, cdef) in &cuerpo.contenedores_def {
            if cdef.emisor.is_none() {
                continue;
            }
            for (item_id, item) in &items {
                let aceptado = cdef.acepta.is_empty()
                    || item.tags.iter().any(|tag| cdef.acepta.contains(tag));
                if !aceptado {
                    continue;
                }
                if let Some(ataque) = &item.ataque
                    && let Some(pid) = &ataque.proyectil
                    && let Some(plantilla) = mundo
                        .plantillas_proy()
                        .iter()
                        .find(|p| &p.id == pid)
                    && let Some(var) = &plantilla.dispersion_escala_var
                {
                    ensure!(
                        cuerpo.vars.contains_key(var),
                        "{id_juego}: el spawn '{nombre_def}' equipa el ítem '{item_id}' en el slot '{nombre_slot}' cuyo ataque dispara '{pid}' con `dispersion_escala_var: {var}` que no está en sus `vars`"
                    );
                }
            }
        }
    }
    let eventos = armar_eventos(id_juego, &valor, &vars_nombres, &mundo)?;
    // El texto de ayuda: opcional; el cliente lo muestra y el estado lo
    // publica. Un typo (clave vacía) = error duro, no una barra en blanco.
    let ayuda = match valor.pointer("/ayuda") {
        None | Some(serde_json::Value::Null) => None,
        Some(bruto) => {
            let s = bruto.as_str().with_context(|| format!("{id_juego}: 'ayuda' debe ser un string"))?;
            ensure!(!s.is_empty(), "{id_juego}: 'ayuda' está vacío");
            Some(s.to_string())
        }
    };
    Ok(Manifiesto {
        hz,
        mundo: mundo
            .con_manifiesto_hash(manifiesto_hash)
            .con_asiento(jugador)
            .con_foto_inicial()
            .con_tags_spawn(tags_spawn)
            .con_eventos(eventos),
        jugador,
        objetivo,
        respawns,
        fin,
        ayuda,
        items,
        dir: base,
        produccion: recetas,
    })
}

/// Valida la forma de una lista de capas (defs de cuerpo e ítems):
/// var no vacía, cada regla `[drena, pasa]` con ambos enteros >= 0.
fn validar_capas(id_juego: &str, contexto: &str, capas: &[CapaDef]) -> anyhow::Result<()> {
    for (i, capa) in capas.iter().enumerate() {
        ensure!(
            !capa.var.trim().is_empty(),
            "{id_juego}: {contexto} capa #{i} declara `var` vacía"
        );
        for (canal, [drena, pasa]) in &capa.canales {
            ensure!(
                !canal.trim().is_empty(),
                "{id_juego}: {contexto} capa #{i} declara un canal vacío"
            );
            ensure!(
                *drena >= 0 && *pasa >= 0,
                "{id_juego}: {contexto} capa #{i} canal '{canal}' tiene [drena, pasa] negativo ({drena}, {pasa})"
            );
        }
    }
    Ok(())
}

/// Arma el cuerpo de un spawn def (compartido por `spawn` y
/// `plantillas`): valida `avanza` (exige `giro` y
/// `vel_max > 0`), objetivos de steering y vars; construye el
/// `Cuerpo` del mundo.
fn armar_cuerpo(
    id_juego: &str,
    entrada: Entrada,
    plantillas_proy: &HashSet<String>,
    spawn_names: &HashSet<String>,
    hay_ruta: bool,
    items: &HashMap<String, crate::item::ItemDef>,
    items_nombres: &HashSet<String>,
    capacidades: &crate::item::RegistroCapacidades,
    vars_nombres: &HashSet<String>,
    vars_casilla: &HashSet<String>,
    registro: &crate::dominios::RegistroDominios,
    tiles: &crate::TileCatalog,
) -> anyhow::Result<Cuerpo> {
    let vars_propias: HashSet<String> = entrada
        .vars
        .as_ref()
        .map(|vars| vars.keys().cloned().collect())
        .unwrap_or_default();
    if let Some(item) = &entrada.item {
        ensure!(
            items_nombres.contains(item),
            "{id_juego}: el spawn '{}' referencia `item: {item}` que no está declarado en `items`",
            entrada.id
        );
    }
    validar_capas(id_juego, &format!("spawn '{}'", entrada.id), &entrada.capas)?;
    for capa in &entrada.capas {
        ensure!(
            vars_propias.contains(&capa.var),
            "{id_juego}: el spawn '{}' declara una capa con var '{}' que no está en sus `vars`",
            entrada.id,
            capa.var
        );
    }
    if let Some(campo) = &entrada.campo {
        ensure!(
            campo.radio > 0,
            "{id_juego}: el spawn '{}' declara `campo.radio` <= 0",
            entrada.id
        );
        ensure!(
            campo.cada_ticks >= 1,
            "{id_juego}: el spawn '{}' declara `campo.cada_ticks` 0",
            entrada.id
        );
        ensure!(
            !campo.efectos.is_empty(),
            "{id_juego}: el spawn '{}' declara `campo` sin `efectos`",
            entrada.id
        );
        validar_efectos(
            id_juego,
            &format!("spawn '{}' `campo`", entrada.id),
            &campo.efectos,
        )?;
    }
    if entrada.avanza && (entrada.giro.is_none() || entrada.vel_max <= 0) {
        bail!(
            "{id_juego}: el spawn '{}' con `avanza: true` requiere `giro` (rumbo que girar) y `vel_max > 0` (magnitud del acelerador)",
            entrada.id
        );
    }
    if let Some(cadencia) = entrada.giro
        && !(0..=1024).contains(&cadencia)
    {
        bail!(
            "{id_juego}: el spawn '{}' declara `giro: {cadencia}` fuera de 0..=1024",
            entrada.id
        );
    }
    if let Some(agilidad) = entrada.agilidad
        && !(0..=1024).contains(&agilidad)
    {
        bail!(
            "{id_juego}: el spawn '{}' declara `agilidad: {agilidad}` fuera de 0..=1024",
            entrada.id
        );
    }
    if !(0..=512).contains(&entrada.desviacion_max) {
        bail!(
            "{id_juego}: el spawn '{}' declara `desviacion_max: {}` fuera de 0..=512 (1/1024 de vuelta)",
            entrada.id,
            entrada.desviacion_max
        );
    }
    if entrada.desviacion_max != 0 && !entrada.avanza {
        bail!(
            "{id_juego}: el spawn '{}' declara `desviacion_max` sin `avanza: true`: el cono de desviación solo aplica sobre el rumbo de un cuerpo que avanza",
            entrada.id
        );
    }
    if !entrada.giro_en_sitio && !entrada.avanza {
        bail!(
            "{id_juego}: el spawn '{}' declara `giro_en_sitio: false` sin `avanza: true`: el pivote solo aplica a un cuerpo que avanza",
            entrada.id
        );
    }
    if let Some(umbral) = entrada.vel_giro {
        if !entrada.avanza {
            bail!(
                "{id_juego}: el spawn '{}' declara `vel_giro` sin `avanza: true`: el umbral de giro en marcha solo aplica a un cuerpo que avanza",
                entrada.id
            );
        }
        if umbral < 0 || umbral > entrada.vel_max {
            bail!(
                "{id_juego}: el spawn '{}' declara `vel_giro: {umbral}` fuera de 0..=vel_max ({})",
                entrada.id,
                entrada.vel_max
            );
        }
    }
    if let Some(curva) = &entrada.giro_por_velocidad {
        if !entrada.avanza {
            bail!(
                "{id_juego}: el spawn '{}' declara `giro_por_velocidad` sin `avanza: true`: la autoridad de giro por velocidad solo aplica a un cuerpo que avanza",
                entrada.id
            );
        }
        if curva.len() < 2 {
            bail!(
                "{id_juego}: el spawn '{}' declara `giro_por_velocidad` con {} punto(s): requiere al menos 2 `[velocidad, factor]`",
                entrada.id,
                curva.len()
            );
        }
        let mut anterior: Option<i32> = None;
        for (i, punto) in curva.iter().enumerate() {
            let [vel, factor] = *punto;
            if vel < 0 || vel > entrada.vel_max {
                bail!(
                    "{id_juego}: el spawn '{}' declara `giro_por_velocidad[{i}]` con velocidad {vel} fuera de 0..=vel_max ({})",
                    entrada.id,
                    entrada.vel_max
                );
            }
            if !(0..=1024).contains(&factor) {
                bail!(
                    "{id_juego}: el spawn '{}' declara `giro_por_velocidad[{i}]` con factor {factor} fuera de 0..=1024",
                    entrada.id
                );
            }
            if let Some(prev) = anterior {
                if vel <= prev {
                    bail!(
                        "{id_juego}: el spawn '{}' declara `giro_por_velocidad` con velocidades no crecientes ({prev} → {vel}): deben ser estrictamente crecientes",
                        entrada.id
                    );
                }
            }
            anterior = Some(vel);
        }
    }
    if entrada.volumen < 0 || entrada.capacidad_volumen < 0 || entrada.radio_embarque < 0 {
        bail!(
            "{id_juego}: el spawn '{}' declara volumen/capacidad_volumen/radio_embarque negativos",
            entrada.id
        );
    }
    if entrada.exposicion_pasajeros > crate::mundo::EXPOSICION_PASAJEROS_MAX {
        bail!(
            "{id_juego}: el spawn '{}' declara `exposicion_pasajeros: {}` fuera de 0..=100",
            entrada.id,
            entrada.exposicion_pasajeros
        );
    }
    if let Some(blindaje) = entrada.blindaje_direccional {
        for (cara, valor) in [
            ("frente", blindaje.frente),
            ("costado", blindaje.costado),
            ("espalda", blindaje.espalda),
        ] {
            if valor > crate::mundo::BLINDAJE_DIRECCIONAL_MAX {
                bail!(
                    "{id_juego}: el spawn '{}' declara `blindaje_direccional.{cara}: {valor}` fuera de 0..=500",
                    entrada.id
                );
            }
        }
    }
    if entrada.masa <= 0 {
        bail!(
            "{id_juego}: el spawn '{}' declara `masa: {}`: debe ser >= 1",
            entrada.id,
            entrada.masa
        );
    }
    if entrada.vel_min != 0 && !entrada.avanza {
        bail!(
            "{id_juego}: el spawn '{}' declara `vel_min` sin `avanza: true`: el piso solo aplica sobre el rumbo de un cuerpo que avanza",
            entrada.id
        );
    }
    if entrada.vel_min < 0 || entrada.vel_min > entrada.vel_max {
        bail!(
            "{id_juego}: el spawn '{}' declara `vel_min: {}` fuera de 0..=vel_max ({})",
            entrada.id,
            entrada.vel_min,
            entrada.vel_max
        );
    }
    if let Some(enfocar) = &entrada.enfocar {
        ensure!(
            !enfocar.es_neutro(),
            "{id_juego}: el spawn '{}' declara `enfocar.vel_max` neutro (1024): no hace nada",
            entrada.id
        );
        ensure!(
            (0..=1024).contains(&enfocar.vel_max),
            "{id_juego}: el spawn '{}' `enfocar.vel_max` fuera de 0..=1024",
            entrada.id
        );
        ensure!(
            entrada.vel_max > 0,
            "{id_juego}: el spawn '{}' declara `enfocar` sin `vel_max` base > 0 (el multiplicador no tendría tope)",
            entrada.id
        );
    }
    if entrada.seguir_ruta && !hay_ruta {
        bail!(
            "{id_juego}: el spawn '{}' declara `seguir_ruta: true` pero el manifiesto no declara `ruta`",
            entrada.id
        );
    }
    if let Some(objetivo) = &entrada.perseguir {
        validar_objetivo(
            id_juego,
            &format!("spawn '{}' `perseguir`", entrada.id),
            objetivo,
            spawn_names,
            vars_nombres,
        )?;
    }
    if let Some(hp_max) = entrada.hp_max {
        ensure!(
            entrada.hp.is_some(),
            "{id_juego}: el spawn '{}' declara `hp_max` sin `hp` (inmortal)",
            entrada.id
        );
        ensure!(
            hp_max >= 0,
            "{id_juego}: el spawn '{}' `hp_max` negativo",
            entrada.id
        );
        ensure!(
            entrada.hp.is_some_and(|hp| hp <= hp_max),
            "{id_juego}: el spawn '{}' `hp` inicial supera `hp_max`",
            entrada.id
        );
    }
    if let Some(percibe) = &entrada.percibe {
        ensure!(
            entrada
                .reacciones
                .as_ref()
                .is_some_and(|reacciones| !reacciones.is_empty()),
            "{id_juego}: el spawn '{}' declara `percibe` sin `reacciones` (percepción muerta)",
            entrada.id
        );
        validar_percepcion(
            id_juego,
            &format!("spawn '{}' `percibe`", entrada.id),
            percibe,
            spawn_names,
            vars_nombres,
        )?;
    }
    if let Some(reacciones) = &entrada.reacciones {
        ensure!(
            !reacciones.is_empty(),
            "{id_juego}: el spawn '{}' declara `reacciones` vacío",
            entrada.id
        );
        ensure!(
            entrada.perseguir.is_none(),
            "{id_juego}: el spawn '{}' declara `reacciones` y `perseguir`: elige una política",
            entrada.id
        );
        for (i, reaccion) in reacciones.iter().enumerate() {
            match &reaccion.cuando {
                crate::mundo::CondicionReaccion::Lejos { radio } => ensure!(
                    *radio >= 0,
                    "{id_juego}: spawn '{}' reacciones[{i}] `lejos.radio` negativo",
                    entrada.id
                ),
                crate::mundo::CondicionReaccion::HpBajo { lte } => ensure!(
                    *lte >= 0,
                    "{id_juego}: spawn '{}' reacciones[{i}] `hp_bajo.lte` negativo",
                    entrada.id
                ),
                crate::mundo::CondicionReaccion::ObjetivoCerca { radio } => ensure!(
                    *radio >= 0,
                    "{id_juego}: spawn '{}' reacciones[{i}] `objetivo_cerca.radio` negativo",
                    entrada.id
                ),
                crate::mundo::CondicionReaccion::Amenaza { radio } => ensure!(
                    radio.is_none_or(|radio| radio >= 0),
                    "{id_juego}: spawn '{}' reacciones[{i}] `amenaza.radio` negativo",
                    entrada.id
                ),
                _ => {}
            }
            if let crate::mundo::Intencion::Mantener { min, max, .. } = reaccion.hacer {
                ensure!(
                    min >= 0,
                    "{id_juego}: spawn '{}' reacciones[{i}] `mantener.min` negativo",
                    entrada.id
                );
                ensure!(
                    min <= max,
                    "{id_juego}: spawn '{}' reacciones[{i}] `mantener.max` ({max}) menor que `min` ({min})",
                    entrada.id
                );
            }
        }
    }
    if let Some(drops) = &entrada.drops {
        ensure!(
            !drops.is_empty(),
            "{id_juego}: el spawn '{}' declara `drops` vacío",
            entrada.id
        );
        for (i, drop) in drops.iter().enumerate() {
            ensure!(
                items_nombres.contains(&drop.item),
                "{id_juego}: spawn '{}' drops[{i}] referencia `item: {}` que no está declarado en 'items'",
                entrada.id,
                drop.item
            );
            ensure!(
                drop.chance <= 100,
                "{id_juego}: spawn '{}' drops[{i}] `chance` fuera de 0..=100",
                entrada.id
            );
            ensure!(
                drop.count >= 1,
                "{id_juego}: spawn '{}' drops[{i}] `count` debe ser >= 1",
                entrada.id
            );
        }
    }
    if let Some(recetas) = &entrada.recetas {
        ensure!(
            !recetas.is_empty(),
            "{id_juego}: el spawn '{}' declara `recetas` vacío",
            entrada.id
        );
        let mut ids = HashSet::new();
        for (i, receta) in recetas.iter().enumerate() {
            ensure!(
                !receta.id.trim().is_empty(),
                "{id_juego}: spawn '{}' recetas[{i}] sin `id`",
                entrada.id
            );
            ensure!(
                ids.insert(receta.id.clone()),
                "{id_juego}: spawn '{}' receta '{}' repetida",
                entrada.id,
                receta.id
            );
            ensure!(
                !receta.consume.is_empty() || !receta.produce.is_empty(),
                "{id_juego}: spawn '{}' receta '{}' sin consume ni produce",
                entrada.id,
                receta.id
            );
            for item in receta.consume.keys().chain(receta.produce.keys()) {
                ensure!(
                    items_nombres.contains(item),
                    "{id_juego}: spawn '{}' receta '{}' referencia `item: {item}` que no está declarado en 'items'",
                    entrada.id,
                    receta.id
                );
            }
            for (item, cantidad) in &receta.consume {
                ensure!(
                    *cantidad >= 1,
                    "{id_juego}: spawn '{}' receta '{}' consume '{item}' con cantidad 0",
                    entrada.id,
                    receta.id
                );
            }
            for (item, cantidad) in &receta.produce {
                ensure!(
                    *cantidad >= 1,
                    "{id_juego}: spawn '{}' receta '{}' produce '{item}' con cantidad 0",
                    entrada.id,
                    receta.id
                );
            }
            let vars_estacion: HashSet<String> = entrada
                .vars
                .as_ref()
                .map(|v| v.keys().cloned().collect())
                .unwrap_or_default();
            for (j, cambio) in receta.vars.iter().enumerate() {
                if cambio.entidad {
                    ensure!(
                        vars_estacion.contains(&cambio.var),
                        "{id_juego}: spawn '{}' receta '{}' vars[{j}] de estación nombra '{}', que no está declarada en sus 'vars'",
                        entrada.id,
                        receta.id,
                        cambio.var
                    );
                } else {
                    ensure!(
                        vars_nombres.contains(&cambio.var),
                        "{id_juego}: spawn '{}' receta '{}' vars[{j}] nombra '{}', que no está declarada en 'vars'",
                        entrada.id,
                        receta.id,
                        cambio.var
                    );
                }
            }
            if let Some(cuando) = &receta.cuando {
                ensure!(
                    !contiene_count(cuando),
                    "{id_juego}: spawn '{}' receta '{}' `cuando` no admite count (se evalúa contra vars de la estación, sin mundo que censar)",
                    entrada.id,
                    receta.id
                );
                validar_condicion_vars(
                    id_juego,
                    &format!("spawn '{}' receta '{}'.cuando", entrada.id, receta.id),
                    cuando,
                    &vars_estacion,
                    None,
                )?;
            }
        }
    }
    if let Some(utilidad) = &entrada.utilidad {
        let pesos = utilidad.pesos;
        ensure!(
            (-100..=100).contains(&pesos.dano)
                && (-100..=100).contains(&pesos.cercania)
                && (-100..=100).contains(&pesos.vida)
                && (-100..=100).contains(&pesos.urgencia),
            "{id_juego}: spawn '{}' `utilidad.pesos` fuera de -100..=100",
            entrada.id
        );
        ensure!(
            pesos.dano != 0
                || pesos.cercania != 0
                || pesos.vida != 0
                || pesos.urgencia != 0,
            "{id_juego}: spawn '{}' `utilidad` sin pesos (config muerta)",
            entrada.id
        );
        ensure!(
            utilidad.verbo.as_deref().is_none_or(|verbo| !verbo.trim().is_empty()),
            "{id_juego}: spawn '{}' `utilidad.verbo` vacío",
            entrada.id
        );
    }
    let bando = match entrada.bando {
        None => None,
        Some(bando) => {
            let bando = bando.trim().to_string();
            ensure!(
                !bando.is_empty(),
                "{id_juego}: el spawn '{}' declara `bando` vacío",
                entrada.id
            );
            Some(bando)
        }
    };
    let tags = match entrada.tags {
        None => Vec::new(),
        Some(tags) => {
            ensure!(
                tags.iter().all(|t| !t.trim().is_empty()),
                "{id_juego}: el spawn '{}' declara un tag vacío",
                entrada.id
            );
            let mut seen = std::collections::HashSet::new();
            let tags: Vec<String> = tags.into_iter().map(|t| t.trim().to_string()).collect();
            for tag in &tags {
                ensure!(
                    seen.insert(tag.clone()),
                    "{id_juego}: el spawn '{}' declara el tag '{tag}' repetido",
                    entrada.id
                );
            }
            tags
        }
    };
    let mut contenedores_def: HashMap<String, crate::mundo::ContenedorDef> = HashMap::new();
    let mut contenedores: HashMap<String, HashMap<String, u32>> = HashMap::new();
    if let Some(declarados) = entrada.contenedores {
        for (nombre, config) in declarados {
            ensure!(
                crate::dominios::nombre_valido(&nombre),
                "{id_juego}: el spawn '{}' declara un contenedor inválido '{nombre}'",
                entrada.id
            );
            let mut vistos = HashSet::new();
            for tag in &config.acepta {
                ensure!(
                    !tag.trim().is_empty() && vistos.insert(tag.clone()),
                    "{id_juego}: spawn '{}' contenedor '{nombre}' declara `acepta` con tag vacío o repetido",
                    entrada.id
                );
            }
            if let Some(max) = config.max {
                ensure!(
                    max >= 1,
                    "{id_juego}: spawn '{}' contenedor '{nombre}' con `max: 0` (config muerta)",
                    entrada.id
                );
            }
            for (dimension, tope) in &config.capacidad {
                ensure!(
                    capacidades.contiene(dimension),
                    "{id_juego}: spawn '{}' contenedor '{nombre}' usa la capacidad '{dimension}', que no está en 'capacidades'",
                    entrada.id
                );
                ensure!(
                    *tope >= 1,
                    "{id_juego}: spawn '{}' contenedor '{nombre}' con capacidad '{dimension}' en 0",
                    entrada.id
                );
            }
            for (item, cantidad) in &config.contents {
                ensure!(
                    items_nombres.contains(item),
                    "{id_juego}: el spawn '{}' declara contenedores['{nombre}'].contents['{item}'] que no está en 'items'",
                    entrada.id
                );
                ensure!(
                    *cantidad > 0,
                    "{id_juego}: el spawn '{}' declara contenedores['{nombre}'].contents['{item}'] con cantidad 0",
                    entrada.id
                );
            }
            let emisor = match config.emisor {
                None => None,
                Some(emisor) => {
                    ensure!(
                        config.equipo,
                        "{id_juego}: spawn '{}' contenedor '{nombre}' declara `emisor` sin `equipo: true`",
                        entrada.id
                    );
                    ensure!(
                        config.max == Some(1),
                        "{id_juego}: spawn '{}' contenedor '{nombre}' con `emisor` exige `max: 1` (un arma por slot)",
                        entrada.id
                    );
                    let contexto =
                        format!("spawn '{}' contenedor '{nombre}' `emisor`", entrada.id);
                    Some(armar_emisor(
                        id_juego,
                        &contexto,
                        emisor,
                        spawn_names,
                        vars_nombres,
                        &vars_propias,
                    )?)
                }
            };
            let def = crate::mundo::ContenedorDef {
                comun: crate::vocabulario::ContenedorDef {
                    acepta: config.acepta,
                    max: config.max,
                    capacidad: config.capacidad,
                    equipo: config.equipo,
                },
                emisor,
            };
            validar_contenido_inicial(
                id_juego,
                &entrada.id,
                &nombre,
                &def,
                &config.contents,
                items,
            )?;
            contenedores_def.insert(nombre.clone(), def);
            if !config.contents.is_empty() {
                contenedores.insert(nombre, config.contents);
            }
        }
    }
    if let Some(contents) = entrada.contents {
        ensure!(
            !contenedores.contains_key("principal"),
            "{id_juego}: el spawn '{}' declara `contents` y también `contenedores.principal.contents`; usa uno",
            entrada.id
        );
        for (item, cantidad) in &contents {
            ensure!(
                items_nombres.contains(item),
                "{id_juego}: el spawn '{}' declara contents['{item}'] que no está en 'items'",
                entrada.id
            );
            ensure!(
                *cantidad > 0,
                "{id_juego}: el spawn '{}' declara contents['{item}'] con cantidad 0",
                entrada.id
            );
        }
        if let Some(def) = contenedores_def.get("principal") {
            validar_contenido_inicial(id_juego, &entrada.id, "principal", def, &contents, items)?;
        }
        if !contents.is_empty() {
            contenedores.insert("principal".to_string(), contents);
        }
    }
    let mut vistos = std::collections::HashSet::new();
    for obra in &entrada.engendrables {
        ensure!(
            !obra.def.trim().is_empty(),
            "{id_juego}: el spawn '{}' declara una obra con def vacío",
            entrada.id
        );
        ensure!(
            spawn_names.contains(&obra.def),
            "{id_juego}: el spawn '{}' declara la obra '{}', que no está en spawn/plantillas",
            entrada.id,
            obra.def
        );
        ensure!(
            vars_nombres.contains(&obra.var),
            "{id_juego}: el spawn '{}' declara la obra '{}' con var '{}', que no está en 'vars'",
            entrada.id,
            obra.def,
            obra.var
        );
        ensure!(
            obra.costo >= 0,
            "{id_juego}: el spawn '{}' declara la obra '{}' con costo negativo",
            entrada.id,
            obra.def
        );
        ensure!(
            vistos.insert(obra.def.clone()),
            "{id_juego}: el spawn '{}' declara la obra '{}' repetida",
            entrada.id,
            obra.def
        );
    }
    let dominios = match &entrada.dominios {
        None => 0,
        Some(nombres) => registro.mascara(
            nombres,
            &format!("{id_juego}: el spawn '{}' `dominios`", entrada.id),
        )?,
    };
    let vista = match &entrada.vista {
        None => dominios,
        Some(nombres) => registro.mascara(
            nombres,
            &format!("{id_juego}: el spawn '{}' `vista`", entrada.id),
        )?,
    };
    if let Some(presupuesto) = entrada.vista_presupuesto {
        ensure!(
            presupuesto >= 0,
            "{id_juego}: el spawn '{}' declara `vista_presupuesto` negativo: {presupuesto}",
            entrada.id
        );
    }
    let resistencias = entrada.resistencias.unwrap_or_default();
    for (tipo, pct) in &resistencias {
        ensure!(
            !tipo.is_empty() && *pct >= 0,
            "{id_juego}: el spawn '{}' declara resistencia inválida '{tipo}': {pct}",
            entrada.id
        );
    }
    let torretas = armar_torretas(
        id_juego,
        &entrada.id,
        entrada.torretas,
        plantillas_proy,
        spawn_names,
        vars_nombres,
        vars_casilla,
        &vars_propias,
    )?;
    for torreta in &torretas {
        if let Some(item) = torreta
            .ataque
            .as_ref()
            .and_then(|a| a.cuesta_item.as_ref())
        {
            ensure!(
                items_nombres.contains(item),
                "spawn '{}': `cuesta_item` '{item}' no está declarado en `items`",
                entrada.id
            );
        }
    }
    for punto in &torretas {
        if let Some(ataque) = &punto.ataque {
            if let Some(varn) = &ataque.cuesta_var {
                ensure!(
                    entrada
                        .vars
                        .as_ref()
                        .is_some_and(|vars| vars.contains_key(varn)),
                    "{id_juego}: el cuerpo '{}' paga con la var '{varn}' que no declara en sus `vars`",
                    entrada.id
                );
            }
        }
    }
    let cuerpo = Cuerpo {
        vel_max: entrada.vel_max,
        vel_min: entrada.vel_min,
        enfocar: entrada.enfocar,
        agilidad: entrada.agilidad.unwrap_or(1024),
        giro: entrada.giro,
        avanza: entrada.avanza,
        desviacion_max: entrada.desviacion_max,
        giro_en_sitio: entrada.giro_en_sitio,
        vel_giro: entrada.vel_giro,
        giro_por_velocidad: entrada
            .giro_por_velocidad
            .unwrap_or_default()
            .into_iter()
            .map(|[vel, factor]| (vel, factor))
            .collect(),
        volumen: entrada.volumen,
        capacidad_volumen: entrada.capacidad_volumen,
        radio_embarque: entrada.radio_embarque,
        masa: entrada.masa.max(1),
        transporte_al_morir: entrada.transporte_al_morir.unwrap_or_default(),
        exposicion_pasajeros: entrada
            .exposicion_pasajeros
            .min(crate::mundo::EXPOSICION_PASAJEROS_MAX),
        blindaje_direccional: entrada
            .blindaje_direccional
            .unwrap_or_default()
            .acotado(),
        anclado: entrada.anclado,
        traspasable: entrada.traspasable,
        colision_proyectiles: entrada.colision_proyectiles,
        sin_blanco: entrada.sin_blanco,
        sin_efectos: entrada.sin_efectos,
        campo: entrada.campo,
        seguir_ruta: entrada.seguir_ruta,
        dominios,
        vista,
        vista_presupuesto: entrada.vista_presupuesto,
        resistencias,
        tags,
        bando,
        contenedores,
        contenedores_def,
        torretas,
        concentrar_fuego: entrada.concentrar_fuego,
        fric: entrada.fric,
        perseguir: entrada.perseguir,
        percepcion: entrada.percibe,
        reacciones: entrada.reacciones.unwrap_or_default(),
        utilidad: entrada.utilidad,
        drops: entrada.drops.unwrap_or_default(),
        recetas: entrada.recetas.unwrap_or_default(),
        hp: entrada.hp,
        hp_max: entrada.hp_max,
        capas: entrada.capas,
        radio: entrada.radio,
        vars: armar_vars(
            id_juego,
            &format!("vars de spawn '{}'", entrada.id),
            entrada.vars,
        )?,
        engendrables: entrada.engendrables,
        fsm: armar_fsm(id_juego, &entrada.id, entrada.fsm, spawn_names, registro)?,
        genera: armar_genera(id_juego, &entrada.id, entrada.genera, tiles)?,
        hp_al_transformar: entrada.hp_al_transformar,
    };
    Ok(cuerpo)
}

/// Arma y valida la generación pasiva declarada: stock no
/// vacío, cantidad y período positivos (un abono de 0 o un período
/// de 0 ticks serían config muerta silenciosa).
fn armar_genera(
    id_juego: &str,
    id: &str,
    genera: Option<GeneraJson>,
    tiles: &crate::TileCatalog,
) -> anyhow::Result<Option<crate::mundo::GeneraDef>> {
    let Some(genera) = genera else {
        return Ok(None);
    };
    ensure!(
        !genera.stock.trim().is_empty(),
        "{id_juego}: el spawn '{id}' declara `genera.stock` vacío"
    );
    ensure!(
        genera.cantidad > 0,
        "{id_juego}: el spawn '{id}' declara `genera.cantidad` <= 0 (no genera nada)"
    );
    ensure!(
        genera.cada > 0,
        "{id_juego}: el spawn '{id}' declara `genera.cada` == 0 (período imposible)"
    );
    let sobre_tile = match &genera.sobre_tile {
        Some(nombre) => Some(
            tiles
                .iter()
                .find(|(_, def)| &def.id == nombre)
                .map(|(tile_id, _)| *tile_id)
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "{id_juego}: el spawn '{id}' declara `genera.sobre_tile` '{nombre}' que no es un tile del manifiesto"
                    )
                })?,
        ),
        None => None,
    };
    Ok(Some(crate::mundo::GeneraDef {
        stock: genera.stock,
        cantidad: genera.cantidad,
        cada: genera.cada,
        sobre_tile,
    }))
}

/// Arma y valida la FSM declarada (FSM v1): transiciones no vacías,
/// `desde`/`a` son defs del manifiesto (spawn_names los incluye a
/// todos: plantillas y spawns), timer > 0, dominio conocido. Un
/// trigger `evento: false` no existe: es error, no silencio.
fn armar_fsm(
    id_juego: &str,
    id: &str,
    fsm: Option<FsmJson>,
    spawn_names: &HashSet<String>,
    registro: &crate::dominios::RegistroDominios,
) -> anyhow::Result<Option<crate::mundo::FsmDef>> {
    let Some(fsm) = fsm else {
        return Ok(None);
    };
    ensure!(
        !fsm.transiciones.is_empty(),
        "{id_juego}: el spawn '{id}' declara `fsm` sin transiciones"
    );
    let mut transiciones = Vec::with_capacity(fsm.transiciones.len());
    for (i, t) in fsm.transiciones.into_iter().enumerate() {
        ensure!(
            spawn_names.contains(&t.a),
            "{id_juego}: el spawn '{id}' fsm.transiciones[{i}].a nombra '{a}', que no es ningún spawn/plantilla del manifiesto",
            a = t.a
        );
        let cuando = match t.cuando {
            CuandoJson::Evento { evento } => {
                ensure!(
                    evento,
                    "{id_juego}: el spawn '{id}' fsm.transiciones[{i}].cuando trae `evento: false` (trigger inexistente)"
                );
                crate::mundo::CuandoFsm::Evento
            }
            CuandoJson::Timer { timer } => {
                ensure!(
                    timer > 0,
                    "{id_juego}: el spawn '{id}' fsm.transiciones[{i}].cuando.timer debe ser > 0"
                );
                crate::mundo::CuandoFsm::Timer(timer)
            }
            CuandoJson::Dominio { dominio } => {
                let mascara = registro.mascara(
                    std::slice::from_ref(&dominio),
                    &format!(
                        "{id_juego}: el spawn '{id}' fsm.transiciones[{i}].cuando.dominio"
                    ),
                )?;
                crate::mundo::CuandoFsm::Dominio(mascara)
            }
        };
        transiciones.push(crate::mundo::TransicionFsm {
            cuando,
            a: t.a,
        });
    }
    Ok(Some(crate::mundo::FsmDef { transiciones }))
}

/// Percepción por radio: whitelist no vacía, nombres de spawn
/// conocidos y radio no negativo; la LOS se resuelve en el paso.
fn nombre_en_valido(nombre: &str, spawn_names: &HashSet<String>) -> bool {
    spawn_names.contains(nombre)
        || nombre
            .strip_prefix("bando:")
            .is_some_and(|bando| !bando.is_empty())
}

fn validar_radio_sin_los(
    id_juego: &str,
    contexto: &str,
    entradas: &[crate::mundo::RadioSinLos],
    vars_nombres: &HashSet<String>,
) -> anyhow::Result<()> {
    for (i, entrada) in entradas.iter().enumerate() {
        ensure!(
            entrada.radio >= 0,
            "{id_juego}: {contexto}: `radio_sin_los[{i}].radio` no puede ser negativo"
        );
        if let Some(cuando) = &entrada.cuando {
            ensure!(
                !contiene_count(cuando),
                "{id_juego}: {contexto}: `radio_sin_los[{i}].cuando` no admite count"
            );
            validar_condicion_vars(
                id_juego,
                &format!("{contexto}: `radio_sin_los[{i}].cuando`"),
                cuando,
                vars_nombres,
                None,
            )?;
        }
    }
    Ok(())
}

fn validar_percepcion(
    id_juego: &str,
    contexto: &str,
    percepcion: &crate::mundo::Percepcion,
    spawn_names: &HashSet<String>,
    vars_nombres: &HashSet<String>,
) -> anyhow::Result<()> {
    ensure!(
        !percepcion.en.is_empty(),
        "{id_juego}: {contexto}: `en` está vacío"
    );
    ensure!(
        percepcion.radio.is_none_or(|radio| radio >= 0),
        "{id_juego}: {contexto}: `radio` no puede ser negativo"
    );
    validar_radio_sin_los(
        id_juego,
        &format!("{contexto}: `radio_sin_los`"),
        &percepcion.radio_sin_los,
        vars_nombres,
    )?;
    for nombre in &percepcion.en {
        ensure!(
            nombre_en_valido(nombre, spawn_names),
            "{id_juego}: {contexto}: `en` nombra '{nombre}', que no es el nombre de ningún spawn del manifiesto ni `bando:<nombre>`"
        );
    }
    Ok(())
}

/// Reglas duras del selector de objetivo (6c-3): en `cercano`
/// `cercano` debe ser `true` y `en` es obligatoria y no vacía; los
/// nombres deben ser spawns del manifiesto (typo = error de carga).
/// Un Fijo que no es spawn conocido también es error de carga.
fn validar_objetivo(
    id_juego: &str,
    contexto: &str,
    objetivo: &Objetivo,
    spawn_names: &HashSet<String>,
    vars_nombres: &HashSet<String>,
) -> anyhow::Result<()> {
    match objetivo {
        Objetivo::Fijo(nombre) => {
            ensure!(
                spawn_names.contains(nombre),
                "{id_juego}: {contexto}: '{nombre}' no es el nombre de ningún spawn del manifiesto"
            );
        }
        Objetivo::Cercano {
            cercano,
            en,
            radio,
            radio_sin_los,
            ..
        } => {
            ensure!(*cercano, "{id_juego}: {contexto}: `cercano` debe ser `true`");
            ensure!(
                !en.is_empty(),
                "{id_juego}: {contexto}: `en` está vacío — el punto no sabe a quién choca"
            );
            ensure!(
                radio.is_none_or(|radio| radio >= 0),
                "{id_juego}: {contexto}: `radio` no puede ser negativo"
            );
            validar_radio_sin_los(
                id_juego,
                &format!("{contexto}: `radio_sin_los`"),
                radio_sin_los,
                vars_nombres,
            )?;
            for nombre in en {
                ensure!(
                    nombre_en_valido(nombre, spawn_names),
                    "{id_juego}: {contexto}: `en` nombra '{nombre}', que no es el nombre de ningún spawn del manifiesto ni `bando:<nombre>`"
                );
            }
        }
    }
    Ok(())
}

/// Convierte los puntos del manifiesto a estado del núcleo, con las
/// reglas duras del contrato (6c-2): giro y apertura en 0..=1024,
/// canon >= 0 y ataque/proyectil válido. El cañón inicia en
/// el centro del arco (o en 0 si no hay): estado inicial explícito,
/// el motor no adivina.
/// Un ataque de proyectil hereda `danio`/`colision` de su plantilla
/// (`AtaqueDef::datos`); declararlos en el ataque es un no-op silencioso.
/// El schema también los prohíbe, pero el faro es la puerta real.
fn revisar_ataques_proyectil(
    valor: &serde_json::Value,
    id_juego: &str,
) -> anyhow::Result<()> {
    for seccion in ["/spawn/entities", "/plantillas"] {
        let Some(entidades) = valor.pointer(seccion).and_then(serde_json::Value::as_array) else {
            continue;
        };
        for entidad in entidades {
            let Some(torretas) = entidad
                .get("torretas")
                .and_then(serde_json::Value::as_array)
            else {
                continue;
            };
            let id = entidad
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("<sin id>");
            for (indice, torreta) in torretas.iter().enumerate() {
                let Some(ataque) = torreta.get("ataque") else {
                    continue;
                };
                for campo in ["cuando", "auto"] {
                    ensure!(
                        ataque.get(campo).is_none(),
                        "{id_juego}: torreta #{indice} de '{id}': `{campo}` va en la torreta, no dentro de `ataque`"
                    );
                }
                if ataque.get("tipo").and_then(serde_json::Value::as_str) != Some("proyectil") {
                    continue;
                }
                for campo in ["danio", "colision", "empuje_blanco"] {
                    ensure!(
                        ataque.get(campo).is_none(),
                        "{id_juego}: torreta #{indice} de '{id}' (tipo proyectil): `{campo}` pertenece a la plantilla, no al ataque"
                    );
                }
            }
        }
    }
    Ok(())
}

/// Contrato de una plantilla de proyectil: rango de
/// `guiado`/`fric`, área y canal de celdas; el resto ya lo validó
/// serde.
fn armar_proyectil(
    id_juego: &str,
    d: ProyectilJson,
    vars_casilla: &HashSet<String>,
) -> anyhow::Result<ProyectilDef> {
    if let Some(g) = d.guiado {
        ensure!(
            (1..=rumbo::VUELTA).contains(&g),
            "{id_juego}: proyectil '{}' con `guiado` fuera de 1..=1024",
            d.id
        );
    }
    ensure!(
        (0..=1024).contains(&d.fric),
        "{id_juego}: proyectil '{}' con `fric` fuera de 0..=1024",
        d.id
    );
    if let Some(v) = d.vel_inicial {
        ensure!(
            (0..=d.vel).contains(&v),
            "{id_juego}: proyectil '{}' con `vel_inicial` fuera de 0..=vel",
            d.id
        );
        if v == 0 {
            ensure!(
                d.acel > 0,
                "{id_juego}: proyectil '{}' con `vel_inicial` 0 sin `acel` (no arrancaría)",
                d.id
            );
            ensure!(
                d.hereda_velocidad == 0,
                "{id_juego}: proyectil '{}' con `vel_inicial` 0 y `hereda_velocidad` (la rampa desde cero usa el rumbo del disparo)",
                d.id
            );
        }
    }
    ensure!(
        (0..=1024).contains(&d.hereda_velocidad),
        "{id_juego}: proyectil '{}' con `hereda_velocidad` fuera de 0..=1024",
        d.id
    );
    ensure!(
        d.acel >= 0,
        "{id_juego}: proyectil '{}' con `acel` negativa",
        d.id
    );
    ensure!(
        d.dispersion >= 0,
        "{id_juego}: proyectil '{}' con `dispersion` negativa",
        d.id
    );
    ensure!(
        d.empuje_blanco.unsigned_abs() <= 8192,
        "{id_juego}: proyectil '{}' con `empuje_blanco` fuera de ±8192",
        d.id
    );
    ensure!(
        (0..=1024).contains(&d.dispersion_vel),
        "{id_juego}: proyectil '{}' con `dispersion_vel` fuera de 0..=1024",
        d.id
    );
    if let Some(var) = &d.dispersion_escala_var {
        ensure!(
            !var.trim().is_empty(),
            "{id_juego}: proyectil '{}' con `dispersion_escala_var` vacío",
            d.id
        );
    }
    ensure!(
        (0..=512).contains(&d.dispersion_angulo),
        "{id_juego}: proyectil '{}' con `dispersion_angulo` fuera de 0..=512 (medio-cono en 1/1024 de vuelta)",
        d.id
    );
    ensure!(
        d.dispersion_angulo == 0 || !d.punto_llegada,
        "{id_juego}: proyectil '{}' con `dispersion_angulo` y `punto_llegada`: el cono es para tiro directo sin destino (con punto manda el disco de `dispersion`)",
        d.id
    );
    if d.punto_llegada {
        ensure!(
            d.al_expirar.is_some(),
            "{id_juego}: proyectil '{}' con `punto_llegada` sin `al_expirar` (sin área no hay fuse de punto)",
            d.id
        );
    } else {
        ensure!(
            d.dispersion == 0,
            "{id_juego}: proyectil '{}' con `dispersion` sin `punto_llegada`",
            d.id
        );
    }
    if let Some(rebotes) = d.rebotes {
        ensure!(
            (1..=8).contains(&rebotes),
            "{id_juego}: proyectil '{}' con `rebotes` fuera de 1..=8",
            d.id
        );
        ensure!(
            d.colision == crate::mundo::Colision::Todo,
            "{id_juego}: proyectil '{}' con `rebotes` y `colision` no `todo` (solo rebota en muros con colisión total)",
            d.id
        );
        ensure!(
            d.guiado.is_none(),
            "{id_juego}: proyectil '{}' con `rebotes` y `guiado` (el guiado no rebota)",
            d.id
        );
        ensure!(
            !d.punto_llegada,
            "{id_juego}: proyectil '{}' con `rebotes` y `punto_llegada` (el punto fijo no rebota)",
            d.id
        );
        ensure!(
            d.al_impactar.is_none(),
            "{id_juego}: proyectil '{}' con `rebotes` y `al_impactar` (el rebote no daña la celda del muro)",
            d.id
        );
        if d.al_expirar.is_some() {
            ensure!(
                d.danio == 0,
                "{id_juego}: proyectil '{}' con `rebotes` y `al_expirar` exige `danio: 0` (granada temporizada)",
                d.id
            );
        } else {
            ensure!(
                d.danio >= 1,
                "{id_juego}: proyectil '{}' con `rebotes` sin `al_expirar` exige `danio >= 1` (rebote clásico)",
                d.id
            );
        }
    }
    if let Some(area) = &d.al_expirar {
        if area.detona_al_impactar {
            ensure!(
                d.rebotes.is_none(),
                "{id_juego}: proyectil '{}' con `detona_al_impactar` y `rebotes` (detonación al impacto vs granada temporizada)",
                d.id
            );
            ensure!(
                d.colision == crate::mundo::Colision::Todo,
                "{id_juego}: proyectil '{}' con `detona_al_impactar` y `colision` no `todo` (exige choque con cuerpos y muros)",
                d.id
            );
        }
        validar_area_celdas(
            id_juego,
            &format!("proyectil '{}' `al_expirar`", d.id),
            area,
            vars_casilla,
        )?;
    }
    if let Some(danio) = &d.al_impactar {
        ensure!(
            d.colision == crate::mundo::Colision::Todo,
            "{id_juego}: proyectil '{}' con `al_impactar` y `colision` no `todo` (los demás son transparentes a muros)",
            d.id
        );
        validar_danio_celda(
            id_juego,
            &format!("proyectil '{}' `al_impactar`", d.id),
            danio,
            vars_casilla,
        )?;
    }
    validar_efectos(
        id_juego,
        &format!("proyectil '{}' `efectos`", d.id),
        &d.efectos,
    )?;
    Ok(ProyectilDef {
        id: d.id,
        vel: d.vel,
        ttl: d.ttl,
        danio: d.danio,
        canal: d.canal,
        radio: d.radio,
        guiado: d.guiado,
        fric: d.fric,
        vel_inicial: d.vel_inicial,
        hereda_velocidad: d.hereda_velocidad,
        acel: d.acel,
        colision: d.colision,
        rebotes: d.rebotes.unwrap_or(0),
        al_expirar: d.al_expirar,
        punto_llegada: d.punto_llegada,
        dispersion: d.dispersion,
        dispersion_vel: d.dispersion_vel,
        dispersion_angulo: d.dispersion_angulo,
        dispersion_escala_var: d.dispersion_escala_var,
        al_impactar: d.al_impactar,
        efectos: d.efectos,
        empuje_blanco: d.empuje_blanco,
    })
}

fn armar_descanso(
    id_juego: &str,
    contexto: &str,
    j: Option<DescansoJson>,
    arco: Option<(i32, i32)>,
) -> anyhow::Result<Option<crate::mundo::DescansoDef>> {
    let Some(d) = j else { return Ok(None); };
    ensure!(
        d.velocidad != 0 && (-rumbo::VUELTA..=rumbo::VUELTA).contains(&d.velocidad),
        "{id_juego}: {contexto}: `descanso.velocidad` debe estar en -1024..=1024 y ser distinta de 0"
    );
    if let Some(apertura) = d.apertura {
        ensure!(
            (2..=rumbo::VUELTA).contains(&apertura),
            "{id_juego}: {contexto}: `descanso.apertura` debe estar en 2..=1024"
        );
    }
    let apertura_fuego = arco.map_or(rumbo::VUELTA, |(_, apertura)| apertura);
    if let Some(apertura) = d.apertura {
        ensure!(
            apertura <= apertura_fuego,
            "{id_juego}: {contexto}: `descanso.apertura` ({apertura}) no puede exceder el `arco` de fuego ({apertura_fuego})"
        );
    }
    let apertura_efectiva = d.apertura.unwrap_or(apertura_fuego);
    let es_barrido = apertura_efectiva > 1 && apertura_efectiva < rumbo::VUELTA;
    ensure!(
        d.pausa_ticks == 0 || es_barrido,
        "{id_juego}: {contexto}: `descanso.pausa_ticks` solo aplica al barrido con apertura parcial (2..1023)"
    );
    Ok(Some(crate::mundo::DescansoDef {
        velocidad: d.velocidad,
        pausa_ticks: d.pausa_ticks,
        apertura: d.apertura,
    }))
}

fn armar_emisor(
    id_juego: &str,
    contexto: &str,
    j: EmisorJson,
    spawn_names: &HashSet<String>,
    vars_nombres: &HashSet<String>,
    vars_propias: &HashSet<String>,
) -> anyhow::Result<crate::mundo::EmisorDef> {
    ensure!(
        (0..=rumbo::VUELTA).contains(&j.giro),
        "{id_juego}: {contexto}: `giro` fuera de 0..=1024"
    );
    let arco = match j.arco {
        Some(a) => {
            ensure!(
                (0..=rumbo::VUELTA).contains(&a.apertura),
                "{id_juego}: {contexto}: `apertura` de `arco` fuera de 0..=1024"
            );
            Some((a.centro.rem_euclid(rumbo::VUELTA), a.apertura))
        }
        None => None,
    };
    ensure!(j.canon >= 0, "{id_juego}: {contexto}: `canon` negativo");
    if let Some(objetivo) = &j.objetivo {
        validar_objetivo(
            id_juego,
            &format!("{contexto}: `objetivo`"),
            objetivo,
            spawn_names,
            vars_nombres,
        )?;
    }
    if let Some(cuando) = &j.cuando {
        validar_condicion_vars(
            id_juego,
            &format!("{contexto}: `cuando`"),
            cuando,
            vars_nombres,
            Some(vars_propias),
        )?;
    }
    let descanso = armar_descanso(id_juego, contexto, j.descanso, arco)?;
    Ok(crate::mundo::EmisorDef {
        offset: (j.offset[0], j.offset[1]),
        giro: j.giro,
        arco,
        canon: j.canon,
        objetivo: j.objetivo,
        auto: j.auto,
        cuando: j.cuando,
        retorno: j.retorno.map(|r| r.tras_ticks),
        descanso,
    })
}

/// Daño a una celda: la var debe existir en alguna `casilla` y el
/// daño ser positivo; de otro modo el golpe no puede cambiar nada.
fn validar_danio_celda(
    id_juego: &str,
    qué: &str,
    danio: &crate::mundo::DanioCelda,
    vars_casilla: &HashSet<String>,
) -> anyhow::Result<()> {
    ensure!(
        !danio.var.trim().is_empty(),
        "{id_juego}: {qué} con `var` vacía"
    );
    ensure!(
        danio.danio > 0,
        "{id_juego}: {qué} con `danio` <= 0"
    );
    ensure!(
        vars_casilla.contains(&danio.var),
        "{id_juego}: {qué} apunta a la var '{}' que ninguna casilla de tile declara",
        danio.var
    );
    Ok(())
}

/// Compila cada `dominios_ataque` declarado por nombres (en ataques y
/// en áreas) a su máscara `u64`, antes de deserializar. El manifiesto
/// habla nombres del registro cerrado; el runtime y el save solo
/// llevan bits (misma regla que `dominios` de cuerpos/tiles).
fn compilar_dominios_ataque(
    valor: &mut serde_json::Value,
    registro: &crate::dominios::RegistroDominios,
    id_juego: &str,
) -> anyhow::Result<()> {
    compilar_dominios_ataque_en(valor, registro, id_juego, None)
}

/// Recorrido con contexto: solo compila `dominios_ataque` dentro de un
/// objeto `ataque`, `al_expirar` o `area`. Una var o un ítem homónimo
/// en otro contexto no es una declaración de arma y no se toca.
fn compilar_dominios_ataque_en(
    valor: &mut serde_json::Value,
    registro: &crate::dominios::RegistroDominios,
    id_juego: &str,
    clave_padre: Option<&str>,
) -> anyhow::Result<()> {
    match valor {
        serde_json::Value::Object(mapa) => {
            let es_contexto_ataque =
                matches!(clave_padre, Some("ataque" | "al_expirar" | "area"));
            let mascara = match es_contexto_ataque.then(|| mapa.get("dominios_ataque")).flatten() {
                None => None,
                Some(crudo) => {
                    let nombres: Vec<String> = serde_json::from_value(crudo.clone())
                        .map_err(|error| {
                            anyhow::anyhow!(
                                "{id_juego}: `dominios_ataque` debe ser una lista de nombres del registro `dominios`: {error}"
                            )
                        })?;
                    Some(registro.mascara(
                        &nombres,
                        &format!("{id_juego}: `dominios_ataque`"),
                    )?)
                }
            };
            if let Some(mascara) = mascara {
                mapa.insert(
                    "dominios_ataque".to_string(),
                    serde_json::Value::from(mascara),
                );
            }
            // Resolver único de dominios: el área de este ataque
            // hereda la máscara del ataque al compilar, no en runtime.
            if clave_padre == Some("ataque") {
                if let Some(mascara) = mascara {
                    if let Some(area) = mapa
                        .get_mut("area")
                        .and_then(serde_json::Value::as_object_mut)
                    {
                        area.entry("dominios_ataque".to_string())
                            .or_insert_with(|| serde_json::Value::from(mascara));
                    }
                }
            }
            for (clave, v) in mapa.iter_mut() {
                compilar_dominios_ataque_en(v, registro, id_juego, Some(clave.as_str()))?;
            }
            Ok(())
        }
        serde_json::Value::Array(arreglo) => {
            for v in arreglo.iter_mut() {
                compilar_dominios_ataque_en(v, registro, id_juego, clave_padre)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Contrato común de los efectos temporales declarados (área o ataque
/// instantáneo directo): id no vacío, duración/frecuencia >= 1 y
/// cantidades >= 0.
fn validar_efectos(
    id_juego: &str,
    qué: &str,
    efectos: &[crate::mundo::EfectoDef],
) -> anyhow::Result<()> {
    for efecto in efectos {
        ensure!(
            !efecto.id.trim().is_empty(),
            "{id_juego}: {qué} con efecto sin `id`"
        );
        ensure!(
            efecto.duracion_ticks >= 1,
            "{id_juego}: {qué} efecto `{}` con `duracion_ticks` 0",
            efecto.id
        );
        ensure!(
            efecto.cada_ticks >= 1,
            "{id_juego}: {qué} efecto `{}` con `cada_ticks` 0",
            efecto.id
        );
        if let Some(tope) = efecto.grupo_tope {
            ensure!(
                tope >= 1,
                "{id_juego}: {qué} efecto `{}` con `grupo_tope` 0",
                efecto.id
            );
        }
        if let Some(grupo) = &efecto.grupo {
            ensure!(
                !grupo.trim().is_empty(),
                "{id_juego}: {qué} efecto `{}` con `grupo` vacío",
                efecto.id
            );
        }
        if efecto.inmediato {
            ensure!(
                !efecto.ops.is_empty(),
                "{id_juego}: {qué} efecto `{}` `inmediato` sin `ops` (no hace nada)",
                efecto.id
            );
            ensure!(
                efecto.modificadores.is_empty(),
                "{id_juego}: {qué} efecto `{}` `inmediato` con `modificadores` (los modificadores son estado temporal)",
                efecto.id
            );
        }
        for op in &efecto.ops {
            match op {
                crate::mundo::EfectoOp::Dano { cantidad, canal } => {
                    ensure!(
                        *cantidad >= 0,
                        "{id_juego}: {qué} efecto `{}` con cantidad negativa",
                        efecto.id
                    );
                    if let Some(canal) = canal {
                        ensure!(
                            !canal.trim().is_empty(),
                            "{id_juego}: {qué} efecto `{}` con `canal` vacío",
                            efecto.id
                        );
                    }
                }
                crate::mundo::EfectoOp::Cura { cantidad } => ensure!(
                    *cantidad >= 0,
                    "{id_juego}: {qué} efecto `{}` con cantidad negativa",
                    efecto.id
                ),
                crate::mundo::EfectoOp::AddVar { var, .. } => ensure!(
                    !var.trim().is_empty(),
                    "{id_juego}: {qué} efecto `{}` con `add_var` sin nombre",
                    efecto.id
                ),
            }
        }
    }
    Ok(())
}

/// Un área: radio positivo y al menos un canal con daño; `celdas`
/// se valida contra el catálogo de casillas.
fn validar_area_celdas(
    id_juego: &str,
    qué: &str,
    area: &crate::mundo::ImpactoArea,
    vars_casilla: &HashSet<String>,
) -> anyhow::Result<()> {
    ensure!(area.radio > 0, "{id_juego}: {qué} sin `radio` positivo");
    ensure!(
        area.danio >= 0,
        "{id_juego}: {qué} con `danio` de cuerpos negativo"
    );
    ensure!(
        area.danio > 0 || area.celdas.is_some() || !area.efectos.is_empty() || area.empuje_blanco != 0,
        "{id_juego}: {qué} sin `danio` de cuerpos, `celdas`, `efectos` ni `empuje_blanco`"
    );
    if let Some(celdas) = &area.celdas {
        validar_danio_celda(id_juego, &format!("{qué} `celdas`"), celdas, vars_casilla)?;
    }
    if let Some(falloff) = &area.falloff {
        ensure!(
            (0..=100).contains(&falloff.piso),
            "{id_juego}: {qué} con `falloff.piso` fuera de 0..=100"
        );
    }
    validar_efectos(id_juego, qué, &area.efectos)?;
    ensure!(
        area.dominios_ataque != Some(0),
        "{id_juego}: {qué} con `dominios_ataque` vacío (omite el campo para dañar todo dominio)"
    );
    ensure!(
        area.empuje_blanco.unsigned_abs() <= 8192,
        "{id_juego}: {qué} con `empuje_blanco` fuera de ±8192"
    );
    Ok(())
}

/// Contrato de un ataque: alcance/cadencia positivos, id
/// con nombre, coherencia tipo↔campos y área con centro explícito.
fn validar_ataque(
    id_juego: &str,
    qué: &str,
    ataque: &crate::mundo::AtaqueDef,
    plantillas: &HashSet<String>,
    spawn_names: &HashSet<String>,
    vars_casilla: &HashSet<String>,
) -> anyhow::Result<()> {
    ensure!(
        !ataque.id.trim().is_empty(),
        "{qué}: `ataque.id` vacío"
    );
    ensure!(ataque.alcance > 0, "{qué}: `ataque.alcance` debe ser > 0");
    ensure!(ataque.cadencia > 0, "{qué}: `ataque.cadencia` debe ser > 0");
    ensure!(
        ataque.empuje_tirador.abs() <= 8192,
        "{qué}: `empuje_tirador` fuera de ±8192 (brincos de ≤8 celdas por tick)"
    );
    ensure!(
        ataque.empuje_blanco.unsigned_abs() <= 8192,
        "{qué}: `empuje_blanco` fuera de ±8192"
    );
    ensure!(
        ataque.cuesta_var.as_ref().is_none_or(|v| !v.trim().is_empty() && ataque.cuesta_cantidad > 0),
        "{qué}: `cuesta_var` presente exige nombre no vacío y `cuesta_cantidad` > 0"
    );
    ensure!(
        ataque.cuesta_var.is_some() || ataque.cuesta_cantidad == 0,
        "{qué}: `cuesta_cantidad` sin `cuesta_var` (costo huérfano)"
    );
    ensure!(
        ataque.cuesta_item.as_ref().is_none_or(|i| {
            !i.trim().is_empty() && ataque.cuesta_item_cantidad > 0
        }),
        "{qué}: `cuesta_item` presente exige nombre no vacío y `cuesta_item_cantidad` > 0"
    );
    ensure!(
        ataque.cuesta_item.is_some() || ataque.cuesta_item_cantidad == 0,
        "{qué}: `cuesta_item_cantidad` sin `cuesta_item` (costo huérfano)"
    );
    ensure!(
        ataque.dominios_ataque != Some(0),
        "{qué}: `dominios_ataque` vacío (omite el campo para dañar todo dominio)"
    );
    ensure!(
        ataque.engendra.as_ref().is_none_or(|def| !def.trim().is_empty()),
        "{qué}: `engendra` vacío"
    );
    ensure!(
        ataque.engendra.is_none() || ataque.tipo == crate::mundo::TipoAtaque::Instantaneo,
        "{qué}: `engendra` solo se admite en ataques instantáneos"
    );
    if let Some(def) = &ataque.engendra {
        ensure!(
            spawn_names.contains(def),
            "{qué}: `engendra` nombra '{def}', que no está en spawn/plantillas"
        );
    }
    ensure!(
        !ataque.sin_los || ataque.engendra.is_some(),
        "{qué}: `sin_los` solo se admite junto a `engendra` (bandera explícita)"
    );
    validar_efectos(id_juego, &format!("{qué}: `ataque`"), &ataque.efectos)?;
    if let Some(carga) = &ataque.carga {
        ensure!(
            carga.ticks_lleno >= 1,
            "{qué}: `carga.ticks_lleno` debe ser >= 1"
        );
        ensure!(
            (0..=1024).contains(&carga.minimo),
            "{qué}: `carga.minimo` debe estar en 0..=1024"
        );
        if let Some(max) = carga.danio_max {
            ensure!(max >= 0, "{qué}: `carga.danio_max` negativo");
        }
    }
    if let Some(area) = &ataque.area {
        ensure!(
            ataque.tipo == crate::mundo::TipoAtaque::Instantaneo,
            "{qué}: `area` solo se admite en un ataque instantáneo (el proyectil lleva `al_expirar`)"
        );
        ensure!(
            ataque.centro.is_some(),
            "{qué}: `area` requiere `centro` (`objetivo` o `cuerpo`)"
        );
        ensure!(
            !area.detona_al_impactar,
            "{qué}: `detona_al_impactar` solo se admite en el `al_expirar` de un proyectil"
        );
        validar_area_celdas(
            id_juego,
            &format!("{qué}: `area`"),
            area,
            vars_casilla,
        )?;
    } else {
        ensure!(
            ataque.centro.is_none(),
            "{qué}: `centro` sin `area` (config muerta)"
        );
    }
    match ataque.tipo {
        crate::mundo::TipoAtaque::Instantaneo => {
            ensure!(
                ataque.proyectil.is_none(),
                "{qué}: un ataque instantáneo no lleva `proyectil`"
            );
            ensure!(
                ataque.danio > 0
                    || ataque.area.is_some()
                    || ataque.engendra.is_some()
                    || ataque.empuje_blanco != 0
                    || !ataque.efectos.is_empty()
                    || ataque
                        .carga
                        .as_ref()
                        .and_then(|carga| carga.danio_max)
                        .unwrap_or(0)
                        > 0,
                "{qué}: `ataque.danio` debe ser > 0 (o declarar `area`/`efectos`/`engendra`/`carga.danio_max`)"
            );
            if ataque.area.is_none()
                && ataque.efectos.is_empty()
                && ataque.engendra.is_none()
                && ataque.empuje_blanco == 0
            {
                ensure!(
                    ataque.colision != crate::mundo::Colision::Ninguna,
                    "{qué}: un ataque instantáneo con `colision: ninguna` no daña"
                );
            }
        }
        crate::mundo::TipoAtaque::Proyectil => {
            ensure!(
                ataque.efectos.is_empty(),
                "{qué}: `ataque.efectos` es del golpe instantáneo directo; el proyectil declara sus efectos de impacto en `proyectiles[].efectos` y los de área en `al_expirar.efectos`"
            );
            let Some(proyectil) = &ataque.proyectil else {
                bail!("{qué}: `ataque` de tipo proyectil requiere `proyectil`");
            };
            ensure!(
                plantillas.contains(proyectil),
                "{qué}: `ataque.proyectil` '{proyectil}' no está en `proyectiles` del manifiesto"
            );
        }
    }
    Ok(())
}

fn armar_torretas(
    id_juego: &str,
    spawn_id: &str,
    jsons: Vec<TorretaJson>,
    plantillas: &HashSet<String>,
    spawn_names: &HashSet<String>,
    vars_nombres: &HashSet<String>,
    vars_casilla: &HashSet<String>,
    vars_propias: &HashSet<String>,
) -> anyhow::Result<Vec<Torreta>> {
    let mut torretas = Vec::with_capacity(jsons.len());
    for (i, j) in jsons.into_iter().enumerate() {
        let qué = format!("{id_juego}: spawn '{spawn_id}' torreta #{i}");
        ensure!(
            (0..=rumbo::VUELTA).contains(&j.giro),
            "{qué}: `giro` fuera de 0..=1024"
        );
        let arco = match j.arco {
            Some(a) => {
                ensure!(
                    (0..=rumbo::VUELTA).contains(&a.apertura),
                    "{qué}: `apertura` de `arco` fuera de 0..=1024"
                );
                Some((a.centro.rem_euclid(rumbo::VUELTA), a.apertura))
            }
            None => None,
        };
        ensure!(j.canon >= 0, "{qué}: `canon` negativo");
        if let Some(a) = &j.ataque {
            validar_ataque(id_juego, &qué, a, plantillas, spawn_names, vars_casilla)?;
        }
        if j.predecir {
            ensure!(
                j.ataque.as_ref().is_some_and(|a| {
                    a.tipo == crate::mundo::TipoAtaque::Proyectil
                }),
                "{qué}: `predecir: true` exige un `ataque` de tipo proyectil"
            );
        }
        if let Some(objetivo) = &j.objetivo {
            validar_objetivo(
                id_juego,
                &format!("`objetivo` de spawn '{spawn_id}' torreta #{i}"),
                objetivo,
                spawn_names,
                vars_nombres,
            )?;
        }
        if let Some(cuando) = &j.cuando {
            validar_condicion_vars(
                id_juego,
                &format!("`cuando` de spawn '{spawn_id}' torreta #{i}"),
                cuando,
                vars_nombres,
                Some(vars_propias),
            )?;
        }
        let rumbo_inicial = match arco {
            Some((centro, _)) => centro,
            None => 0,
        };
        let descanso = armar_descanso(
            id_juego,
            &format!("spawn '{spawn_id}' torreta #{i}"),
            j.descanso,
            arco,
        )?;
        torretas.push(Torreta {
            offset: (j.offset[0], j.offset[1]),
            giro: j.giro,
            arco,
            objetivo: j.objetivo,
            canon: j.canon,
            ataque: j.ataque,
            rumbo: rumbo_inicial,
            cooldown: 0,
            carga: 0,
            cargando: false,
            lock: None,
            cuando: j.cuando,
            auto: j.auto,
            predecir: j.predecir,
            origen: None,
            retorno: j.retorno.map(|r| r.tras_ticks),
            manual_rumbo: None,
            manual_ticks: 0,
            ticks_sin_lock: 0,
            descanso,
            descanso_dir: 0,
            descanso_pausa: 0,
        });
    }
    Ok(torretas)
}

/// Valida los destinos `al_cero_entidad` de las vars del cuerpo:
/// el tile y el def de conversión deben existir o la expiración
/// sería un no-op silencioso a mitad de partida.
fn validar_al_cero_entidades(
    id_juego: &str,
    contexto: &str,
    cuerpo: &Cuerpo,
    mundo: &Mundo,
    defs_conocidas: &HashSet<String>,
) -> anyhow::Result<()> {
    for (nombre, def) in &cuerpo.vars {
        match &def.al_cero_entidad {
            Some(AlCeroEntidad::Tile { tile }) => ensure!(
                mundo.tile_id(tile).is_some(),
                "{id_juego}: el cuerpo '{contexto}' var '{nombre}' al_cero tile '{tile}' no existe en `tiles`"
            ),
            Some(AlCeroEntidad::Convertir { def: destino }) => ensure!(
                defs_conocidas.contains(destino),
                "{id_juego}: el cuerpo '{contexto}' var '{nombre}' al_cero convertir a '{destino}' que no es def conocida"
            ),
            Some(AlCeroEntidad::Desaparecer) | None => {}
        }
    }
    Ok(())
}

/// Convierte las vars del manifiesto (globales o por cuerpo) al
/// formato del núcleo: recorte `min <= init <= max` y
/// `min <= max` — fuera de rango, la carga es error duro.
fn armar_vars(
    id_juego: &str,
    contexto: &str,
    jsons: Option<HashMap<String, VarDefJson>>,
) -> anyhow::Result<HashMap<String, VarDef>> {
    let mut defs = HashMap::new();
    let Some(jsons) = jsons else {
        return Ok(defs);
    };
    for (nombre, j) in jsons {
        let init = j.init.unwrap_or(0);
        if let (Some(min), Some(max)) = (j.min, j.max) {
            ensure!(min <= max, "{id_juego}: {contexto}: var '{nombre}' declara `min > max`");
        }
        if let Some(min) = j.min {
            ensure!(init >= min, "{id_juego}: {contexto}: var '{nombre}' con `init` por debajo de `min`");
        }
        if let Some(max) = j.max {
            ensure!(init <= max, "{id_juego}: {contexto}: var '{nombre}' con `init` por encima de `max`");
        }
        // Combinaciones inertes = error duro, no silencio: la cuenta
        // o el disparo al mínimo necesitan piso; ambos son de entidad.
        let cruza_minimo = j.cuenta_regresiva || j.al_cero_entidad.is_some();
        if cruza_minimo {
            ensure!(
                j.min.is_some(),
                "{id_juego}: {contexto}: var '{nombre}' con `cuenta_regresiva`/`al_cero_entidad` sin `min` (el piso es inalcanzable)"
            );
            ensure!(
                contexto.starts_with("vars de spawn"),
                "{id_juego}: '{contexto}': la var '{nombre}' usa `cuenta_regresiva`/`al_cero_entidad`; solo aplica a vars de entidad"
            );
        }
        defs.insert(
            nombre,
            VarDef {
                init,
                min: j.min,
                max: j.max,
                cuenta_regresiva: j.cuenta_regresiva,
                al_cero_entidad: j.al_cero_entidad,
            },
        );
    }
    Ok(defs)
}

/// Carga el catálogo por juego y asigna IDs por orden lexicográfico del
/// nombre declarado. El puente de caracteres queda en el compilador.
fn validar_requisito_oferta(
    id_juego: &str,
    contexto: &str,
    condicion: &Condition,
    vars_nombres: &HashSet<String>,
    items_nombres: &HashSet<String>,
) -> anyhow::Result<()> {
    match condicion {
        Condition::HasItem { item, count } => {
            ensure!(
                items_nombres.contains(item),
                "{id_juego}: {contexto} `requiere` apunta al ítem inexistente '{item}'"
            );
            ensure!(
                *count >= 1,
                "{id_juego}: {contexto} `requiere.count` debe ser >= 1"
            );
        }
        Condition::Var { var, scope, .. } => {
            ensure!(
                scope.is_none(),
                "{id_juego}: {contexto} `requiere` con scope; MVS-R solo evalúa vars globales"
            );
            ensure!(
                vars_nombres.contains(var),
                "{id_juego}: {contexto} `requiere` usa la var '{var}' no declarada en 'vars'"
            );
        }
        Condition::All { list } | Condition::Any { list } => {
            ensure!(
                !list.is_empty(),
                "{id_juego}: {contexto} `requiere` con lista vacía"
            );
            for (i, hija) in list.iter().enumerate() {
                validar_requisito_oferta(
                    id_juego,
                    &format!("{contexto}.list[{i}]"),
                    hija,
                    vars_nombres,
                    items_nombres,
                )?;
            }
        }
        Condition::Not { inner } => {
            validar_requisito_oferta(
                id_juego,
                &format!("{contexto}.inner"),
                inner,
                vars_nombres,
                items_nombres,
            )?;
        }
        otra => bail!(
            "{id_juego}: {contexto} `requiere` usa una condición no soportada ({otra:?}); MVS-R solo evalúa has_item/var/all/any/not"
        ),
    }
    Ok(())
}

fn cargar_tiles(
    valor: &serde_json::Value,
    id_juego: &str,
    items_nombres: &HashSet<String>,
    vars_nombres: &HashSet<String>,
    registro: &crate::dominios::RegistroDominios,
) -> anyhow::Result<TileCatalog> {
    let Some(crudo) = valor.get("tiles") else {
        ensure!(
            valor.get("tile_ids").is_none(),
            "{id_juego}: `tile_ids` exige declarar `tiles`"
        );
        return Ok(TileCatalog::new());
    };
    ensure!(
        valor.get("solidos").is_none(),
        "{id_juego}: `tiles` usa `blocks`; no mezcles `solidos`"
    );
    let defs: std::collections::BTreeMap<String, TileDef> =
        serde_json::from_value(crudo.clone())
            .with_context(|| format!("{id_juego}: 'tiles' inválido"))?;
    let crudos = crudo
        .as_object()
        .expect("`tiles` ya se deserializó como mapa");
    ensure!(!defs.is_empty(), "{id_juego}: `tiles` vacío");
    ensure!(
        defs.len() < u16::MAX as usize,
        "{id_juego}: demasiados tiles para IDs u16"
    );
    let mut catalogo = TileCatalog::new();
    for (indice, (id, def)) in defs.into_iter().enumerate() {
        ensure!(
            id_tile_valido(&id),
            "{id_juego}: id de tile inválido '{id}' (usa minúsculas, dígitos y _)"
        );
        let mut def = def;
        def.id = id.clone();
        def.efecto_mods = def
            .efecto
            .as_ref()
            .map(crate::tile::TileEfecto::modificadores)
            .unwrap_or_default();
        def.efecto_mods_avanza = def
            .efecto
            .as_ref()
            .map(crate::tile::TileEfecto::modificadores_avanza)
            .unwrap_or_default();
        if let Some(casilla) = &def.casilla {
            let contexto = format!("tile '{id}'");
            ensure!(
                !casilla.vars.is_empty(),
                "{id_juego}: {contexto} declara `casilla` sin vars"
            );
            for (nombre, var) in &casilla.vars {
                ensure!(
                    !nombre.trim().is_empty(),
                    "{id_juego}: {contexto} declara una var de casilla sin nombre"
                );
                ensure!(
                    var.limite.min.is_none_or(|min| var.limite.max.is_none_or(|max| min <= max)),
                    "{id_juego}: {contexto} var '{nombre}' declara `min > max`"
                );
                ensure!(
                    var.limite.min.is_none_or(|min| var.init >= min),
                    "{id_juego}: {contexto} var '{nombre}' nace debajo de `min`"
                );
                ensure!(
                    var.limite.max.is_none_or(|max| var.init <= max),
                    "{id_juego}: {contexto} var '{nombre}' nace encima de `max`"
                );
            }
            if let Some(al_cero) = &casilla.al_cero {
                let var = casilla.vars.get(&al_cero.var).ok_or_else(|| {
                    anyhow::anyhow!(
                        "{id_juego}: {contexto} `al_cero.var` '{}' no está declarada",
                        al_cero.var
                    )
                })?;
                ensure!(
                    var.init > 0,
                    "{id_juego}: {contexto} `al_cero.var` '{}' debe nacer positiva",
                    al_cero.var
                );
                ensure!(
                    var.limite.min.is_none_or(|min| min <= 0),
                    "{id_juego}: {contexto} `al_cero.var` '{}' no puede llegar a cero",
                    al_cero.var
                );
                ensure!(
                    al_cero.tile != id,
                    "{id_juego}: {contexto} `al_cero.tile` apunta al mismo tile"
                );
                for (indice, drop) in al_cero.drops.iter().enumerate() {
                    ensure!(
                        items_nombres.contains(&drop.item),
                        "{id_juego}: {contexto} al_cero.drops[{indice}] referencia ítem '{}' inexistente",
                        drop.item
                    );
                    ensure!(
                        drop.chance <= 100,
                        "{id_juego}: {contexto} al_cero.drops[{indice}] `chance` fuera de 0..=100"
                    );
                    ensure!(
                        match &drop.count {
                            crate::vocabulario::def::Count::Fixed(n) => *n >= 1,
                            crate::vocabulario::def::Count::Range { min, .. } => *min >= 1,
                        },
                        "{id_juego}: {contexto} al_cero.drops[{indice}] `count` debe ser >= 1"
                    );
                }
            }
        }
        if let Some(efecto) = &def.efecto {
            for (campo, valor) in [
                ("vel_max", efecto.vel_max),
                ("agilidad", efecto.agilidad),
                ("fric", efecto.fric),
            ] {
                ensure!(
                    (0..=2048).contains(&valor),
                    "{id_juego}: tile '{id}' `efecto.{campo}` fuera de 0..=2048 (1/1024; 1024 = neutro)"
                );
            }
            if let Some(valor) = efecto.vel_max_avanza {
                ensure!(
                    (0..=2048).contains(&valor),
                    "{id_juego}: tile '{id}' `efecto.vel_max_avanza` fuera de 0..=2048 (1/1024; 1024 = neutro)"
                );
                ensure!(
                    !efecto.solo_avanza,
                    "{id_juego}: tile '{id}' `efecto.vel_max_avanza` con `solo_avanza: true` es redundante: declara el multiplicador de ruedas en `vel_max`"
                );
            }
            ensure!(
                !efecto.es_neutro(),
                "{id_juego}: tile '{id}' `efecto` todo neutro (1024) no hace nada"
            );
            if let Some(nombres) = &efecto.dominios {
                def.efecto_dominios = Some(registro.mascara(
                    nombres,
                    &format!("{id_juego}: tile '{id}' `efecto.dominios`"),
                )?);
            }
        }
        let mut ids_oferta = HashSet::new();
        for (i, oferta) in def.ofertas.iter().enumerate() {
            let contexto = format!("tile '{id}' ofertas[{i}]");
            ensure!(
                id_tile_valido(&oferta.id),
                "{id_juego}: {contexto} id inválido '{}' (usa minúsculas, dígitos y _)",
                oferta.id
            );
            ensure!(
                ids_oferta.insert(oferta.id.clone()),
                "{id_juego}: {contexto} id repetido '{}'",
                oferta.id
            );
            ensure!(
                !oferta.label.trim().is_empty(),
                "{id_juego}: {contexto} `label` vacío"
            );
            if let Some(requiere) = &oferta.requiere {
                validar_requisito_oferta(
                    id_juego,
                    &contexto,
                    requiere,
                    vars_nombres,
                    items_nombres,
                )?;
            }
            for (item, cantidad) in &oferta.consume {
                ensure!(
                    items_nombres.contains(item),
                    "{id_juego}: {contexto} `consume` apunta al ítem inexistente '{item}'"
                );
                ensure!(
                    *cantidad >= 1,
                    "{id_juego}: {contexto} `consume['{item}']` debe ser >= 1"
                );
            }
            match &oferta.accion {
                AccionOferta::VarCelda { var, set, add, entrada } => {
                    ensure!(
                        set.is_some() != add.is_some(),
                        "{id_juego}: {contexto}.accion `var_celda` exige exactamente uno de `set`/`add`"
                    );
                    // Sin `entrada` la var es de este tile. Con `entrada`
                    // la declara el tile de esa capa, que se valida al
                    // ejecutar: aquí solo se exige que exista en alguno
                    // (el chequeo global espera al catálogo completo).
                    if entrada.is_none() {
                        let Some(casilla) = &def.casilla else {
                            bail!(
                                "{id_juego}: {contexto}.accion usa `var_celda` pero el tile no declara `casilla`"
                            );
                        };
                        ensure!(
                            casilla.vars.contains_key(var),
                            "{id_juego}: {contexto}.accion la var '{var}' no está declarada por el tile"
                        );
                    }
                }
                AccionOferta::SetTile { tile: destino, entrada: _ } => {
                    ensure!(
                        !destino.trim().is_empty(),
                        "{id_juego}: {contexto}.accion `set_tile` sin tile"
                    );
                }
            }
        }
        let crudo_tile = crudos
            .get(&id)
            .and_then(serde_json::Value::as_object)
            .expect("la def vino del mismo objeto `tiles`");
        ensure!(
            !(crudo_tile.contains_key("blocks") && crudo_tile.contains_key("dominios")),
            "{id_juego}: tile '{id}' declara `blocks` y `dominios`; elige uno"
        );
        if let Some(nombres) = &def.dominios {
            let mascara = registro.mascara(
                nombres,
                &format!("{id_juego}: tile '{id}' `dominios`"),
            )?;
            def.pasa = Some(mascara);
            def.ve = Some(mascara);
        }
        if let Some(nombres) = &def.vista {
            def.ve = Some(registro.mascara(
                nombres,
                &format!("{id_juego}: tile '{id}' `vista`"),
            )?);
        }
        for (canal, pct) in &def.resistencias {
            ensure!(
                !canal.is_empty() && *pct >= 0,
                "{id_juego}: tile '{id}' declara resistencia inválida '{canal}': {pct}"
            );
        }
        if let Some(costo) = def.costo_vista {
            ensure!(
                costo >= 0,
                "{id_juego}: tile '{id}' declara `costo_vista` negativo: {costo}"
            );
        }
        catalogo.insert(indice as u16 + 1, def);
    }
    for (_, tile) in &catalogo {
        if let Some(al_cero) = tile.casilla.as_ref().and_then(|casilla| casilla.al_cero.as_ref()) {
            ensure!(
                catalogo.values().any(|destino| destino.id == al_cero.tile),
                "{id_juego}: tile '{}' `al_cero.tile` '{}' no existe",
                tile.id,
                al_cero.tile
            );
        }
    }
    // Ofertas de celda: los destinos de `set_tile` se cruzan una
    // vez que el catálogo completo está armado. La `entrada` de una
    // oferta que apunta a otra capa también se valida aquí.
    for tile in catalogo.values() {
        for oferta in &tile.ofertas {
            match &oferta.accion {
                AccionOferta::SetTile { tile: destino, .. } => {
                    ensure!(
                        catalogo.values().any(|candidato| &candidato.id == destino),
                        "{id_juego}: tile '{}' oferta '{}' `set_tile` apunta al tile inexistente '{}'",
                        tile.id,
                        oferta.id,
                        destino
                    );
                }
                AccionOferta::VarCelda { var, entrada: Some(_), .. } => {
                    ensure!(
                        catalogo.values().any(|candidato| candidato
                            .casilla
                            .as_ref()
                            .is_some_and(|casilla| casilla.vars.contains_key(var))),
                        "{id_juego}: tile '{}' oferta '{}' apunta a la var '{var}', que ningún tile declara",
                        tile.id,
                        oferta.id
                    );
                }
                AccionOferta::VarCelda { .. } => {}
            }
        }
    }
    // El puente de autoría se cruza contra el catálogo;
    // el compilador ya lo hacía, pero la validación del faro no.
    if let Some(crudo_ids) = valor.get("tile_ids") {
        let ids: std::collections::BTreeMap<String, String> =
            serde_json::from_value(crudo_ids.clone())
                .with_context(|| format!("{id_juego}: 'tile_ids' inválido"))?;
        ensure!(!ids.is_empty(), "{id_juego}: `tile_ids` vacío");
        for (caracter, id) in &ids {
            let mut chars = caracter.chars();
            let Some(simbolo) = chars.next() else {
                bail!("{id_juego}: `tile_ids` trae un símbolo vacío");
            };
            ensure!(
                chars.next().is_none() && simbolo != '\r' && simbolo != '\n',
                "{id_juego}: cada clave de `tile_ids` debe ser un carácter: '{caracter}'"
            );
            ensure!(
                catalogo.values().any(|tile| tile.id == *id),
                "{id_juego}: `tile_ids` apunta al tile inexistente '{id}'"
            );
        }
    }
    Ok(catalogo)
}

fn id_tile_valido(id: &str) -> bool {
    let mut chars = id.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Carga las vars globales del manifiesto (definiciones + init).
fn cargar_vars_globales(
    id_juego: &str,
    mundo: crate::Mundo,
    valor: &serde_json::Value,
) -> anyhow::Result<crate::Mundo> {
    let crudo = valor.pointer("/vars");
    let defs = match crudo {
        Some(crudo) => {
            let jsons: HashMap<String, VarDefJson> = serde_json::from_value(crudo.clone())
                .with_context(|| format!("{id_juego}: 'vars' inválido"))?;
            armar_vars(id_juego, "vars globales", Some(jsons))?
        }
        None => HashMap::new(),
    };
    Ok(mundo.con_vars_globales(defs.into_iter().collect()))
}

/// Carga los stocks por bando: `stocks: {bando: {var: {init,min,max}}}`.
/// Los bandos son los que el contenido puede usar; un `bando` de spawn
/// que no exista aquí es error duro de carga.
fn cargar_stocks(
    id_juego: &str,
    mundo: crate::Mundo,
    valor: &serde_json::Value,
) -> anyhow::Result<crate::Mundo> {
    let Some(crudo) = valor.pointer("/stocks") else {
        return Ok(mundo);
    };
    let jsons: HashMap<String, HashMap<String, VarDefJson>> = serde_json::from_value(crudo.clone())
        .with_context(|| format!("{id_juego}: 'stocks' inválido"))?;
    ensure!(!jsons.is_empty(), "{id_juego}: 'stocks' está vacío");
    let mut defs = HashMap::new();
    for (bando, vars) in jsons {
        let bando = bando.trim().to_string();
        ensure!(!bando.is_empty(), "{id_juego}: 'stocks' con bando vacío");
        let armadas = armar_vars(
            id_juego,
            &format!("stocks del bando '{bando}'"),
            Some(vars),
        )?;
        defs.insert(bando, armadas);
    }
    Ok(mundo.con_stocks(defs))
}

/// Carga el mapa explícito `equipos` (equipo -> lista de bandos). Es la
/// única fuente de alianzas de combate/percepción; ausente = cada bando
/// es su propio equipo. Valida contra los bandos declarados en `stocks`,
/// sin duplicados ni equipos vacíos ni nombres de equipo que pisen un
/// bando ajeno a su propia lista.
fn cargar_equipos(
    id_juego: &str,
    mundo: crate::Mundo,
    valor: &serde_json::Value,
) -> anyhow::Result<crate::Mundo> {
    let Some(crudo) = valor.pointer("/equipos") else {
        return Ok(mundo);
    };
    let jsons: std::collections::BTreeMap<String, Vec<String>> =
        serde_json::from_value(crudo.clone())
            .with_context(|| format!("{id_juego}: 'equipos' inválido"))?;
    ensure!(!jsons.is_empty(), "{id_juego}: 'equipos' está vacío");
    let mut por_bando: HashMap<String, String> = HashMap::new();
    for (equipo, bandos) in jsons {
        ensure!(!equipo.is_empty(), "{id_juego}: 'equipos' con equipo vacío");
        ensure!(
            !bandos.is_empty(),
            "{id_juego}: el equipo '{equipo}' no declara bandos"
        );
        if mundo.stocks_def.contains_key(&equipo)
            && !bandos.iter().any(|bando| bando == &equipo)
        {
            bail!(
                "{id_juego}: el equipo '{equipo}' coincide con un bando de `stocks` y no lo incluye en su lista"
            );
        }
        for bando in bandos {
            ensure!(
                !bando.is_empty(),
                "{id_juego}: el equipo '{equipo}' lista un bando vacío"
            );
            ensure!(
                mundo.stocks_def.contains_key(&bando),
                "{id_juego}: el equipo '{equipo}' lista el bando '{bando}', que no está en `stocks`"
            );
            ensure!(
                por_bando.insert(bando.clone(), equipo.clone()).is_none(),
                "{id_juego}: el bando '{bando}' aparece en más de un equipo"
            );
        }
    }
    Ok(mundo.con_equipos(por_bando))
}

/// Recetas de producción: cada def productor declara qué
/// unidades puede producir, con coste en stocks, ticks y punto de
/// reunión. Def producida desconocida o coste sin stock = error duro.
fn armar_recetas(
    id_juego: &str,
    spawn: &[Entrada],
    plantillas: &[Entrada],
    spawn_names: &HashSet<String>,
    stocks_def: &HashMap<String, HashMap<String, VarDef>>,
) -> anyhow::Result<HashMap<String, Vec<RecetaProduccion>>> {
    let mut recetas = HashMap::new();
    for entrada in spawn.iter().chain(plantillas) {
        let Some(crudas) = &entrada.produce else {
            continue;
        };
        ensure!(
            !crudas.is_empty(),
            "{id_juego}: el def '{}' declara `produce` vacío",
            entrada.id
        );
        let mut lista = Vec::with_capacity(crudas.len());
        for (i, cruda) in crudas.iter().enumerate() {
            ensure!(
                spawn_names.contains(&cruda.def),
                "{id_juego}: 'produce[{i}]' del def '{}' nombra '{}', que no es spawn/plantilla conocida",
                entrada.id,
                cruda.def
            );
            ensure!(
                cruda.ticks >= 1,
                "{id_juego}: 'produce[{i}]' del def '{}' tiene `ticks` 0",
                entrada.id
            );
            let mut costo = HashMap::new();
            for (stock, cantidad) in &cruda.costo {
                ensure!(
                    *cantidad > 0,
                    "{id_juego}: 'produce[{i}]' del def '{}' cobra '{stock}' con cantidad no positiva",
                    entrada.id
                );
                ensure!(
                    stocks_def.values().any(|vars| vars.contains_key(stock)),
                    "{id_juego}: 'produce[{i}]' del def '{}' cobra '{stock}', que no está declarado en `stocks`",
                    entrada.id
                );
                costo.insert(stock.clone(), *cantidad);
            }
            let reunion = cruda.reunion.unwrap_or([1024, 0]);
            lista.push(RecetaProduccion {
                def: cruda.def.clone(),
                costo,
                ticks: cruda.ticks,
                reunion: (reunion[0], reunion[1]),
            });
        }
        recetas.insert(entrada.id.clone(), lista);
    }
    Ok(recetas)
}

/// Un spawn/entidad con `bando` exige que el bando esté declarado en
/// `stocks`; el contenido no inventa equipos en el vacío.
fn validar_bandos(id_juego: &str, mundo: &crate::Mundo) -> anyhow::Result<()> {
    for (nombre, cuerpo) in &mundo.spawn_defs {
        if let Some(bando) = &cuerpo.bando {
            ensure!(
                mundo.stocks_def.contains_key(bando),
                "{id_juego}: el spawn '{nombre}' declara `bando: {bando}`, que no está en `stocks`"
            );
        }
    }
    for entidad in mundo.entidades() {
        if let Some(bando) = &entidad.bando {
            ensure!(
                mundo.stocks_def.contains_key(bando),
                "{id_juego}: la entidad {} declara `bando: {bando}`, que no está en `stocks`",
                entidad.id.0
            );
        }
    }
    // Entradas `bando:<nombre>` en whitelists `en` (perseguir, torretas,
    // percepción, emisores): el bando nombrado debe existir en `stocks`.
    let revisar_en = |contexto: &str, en: &[String]| -> anyhow::Result<()> {
        for nombre in en {
            if let Some(bando) = nombre.strip_prefix("bando:") {
                ensure!(
                    mundo.stocks_def.contains_key(bando),
                    "{id_juego}: {contexto} nombra `bando:{bando}`, que no está en `stocks`"
                );
            }
        }
        Ok(())
    };
    for (nombre, cuerpo) in &mundo.spawn_defs {
        if let Some(Objetivo::Cercano { en, .. }) = &cuerpo.perseguir {
            revisar_en(&format!("el spawn '{nombre}' `perseguir`"), en)?;
        }
        if let Some(percepcion) = &cuerpo.percepcion {
            revisar_en(&format!("el spawn '{nombre}' `percibe`"), &percepcion.en)?;
        }
        for (i, torreta) in cuerpo.torretas.iter().enumerate() {
            if let Some(Objetivo::Cercano { en, .. }) = &torreta.objetivo {
                revisar_en(
                    &format!("el spawn '{nombre}' torreta #{i} `objetivo`"),
                    en,
                )?;
            }
        }
        for (slot, contenedor) in &cuerpo.contenedores_def {
            if let Some(emisor) = &contenedor.emisor
                && let Some(Objetivo::Cercano { en, .. }) = &emisor.objetivo
            {
                revisar_en(
                    &format!("el spawn '{nombre}' contenedor '{slot}' emisor `objetivo`"),
                    en,
                )?;
            }
        }
    }
    Ok(())
}

/// Compila la acción `noticia` declarada por el contenido: encola un hecho
/// del feed con tipo (y valor) propios. Se intercepta aquí, en crudo, antes
/// de deserializar `GameAction`. Devuelve `None` para cualquier otra acción.
fn compilar_accion_noticia(
    id_juego: &str,
    contexto: &str,
    crudo: &serde_json::Value,
) -> anyhow::Result<Option<CronAccion>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct NoticiaJson {
        action: String,
        tipo: String,
        #[serde(default)]
        valor: i64,
    }
    if crudo.get("action").and_then(serde_json::Value::as_str) != Some("noticia") {
        return Ok(None);
    }
    let json: NoticiaJson = serde_json::from_value(crudo.clone())
        .with_context(|| format!("{id_juego}: '{contexto}' inválida"))?;
    ensure!(
        json.action == "noticia",
        "{id_juego}: '{contexto}' se coló como noticia sin serlo"
    );
    let tipo = json.tipo.trim();
    ensure!(
        !tipo.is_empty(),
        "{id_juego}: '{contexto}' noticia sin `tipo`"
    );
    Ok(Some(CronAccion::Noticia {
        tipo: tipo.to_string(),
        valor: json.valor,
    }))
}

/// Compila una acción de celda declarada. Devuelve `None` para
/// las acciones del vocabulario compartido (`set_var`, `add_var`, …).
/// Los ids son canónicos: el carácter de `tile_ids` es solo del mapa.
fn compilar_accion_celda(
    id_juego: &str,
    contexto: &str,
    crudo: &serde_json::Value,
    mundo: &Mundo,
) -> anyhow::Result<Option<AccionCelda>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct VarCeldaJson {
        action: String,
        x: i32,
        y: i32,
        var: String,
        #[serde(default)]
        set: Option<i64>,
        #[serde(default)]
        add: Option<i64>,
        #[serde(default)]
        entrada: Option<u16>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SetTileJson {
        action: String,
        #[serde(default)]
        x: Option<i32>,
        #[serde(default)]
        y: Option<i32>,
        #[serde(default)]
        si_tile: Option<String>,
        tile: String,
        #[serde(default)]
        entrada: Option<u16>,
    }
    match crudo.get("action").and_then(serde_json::Value::as_str) {
        Some("var_celda") => {
            let json: VarCeldaJson = serde_json::from_value(crudo.clone())
                .with_context(|| format!("{id_juego}: '{contexto}' inválida"))?;
            ensure!(
                json.action == "var_celda",
                "{id_juego}: '{contexto}' `action` incoherente"
            );
            let (op, valor) = match (json.set, json.add) {
                (Some(valor), None) => (VarOp::Set, valor),
                (None, Some(valor)) => (VarOp::Add, valor),
                _ => bail!(
                    "{id_juego}: '{contexto}' `var_celda` exige exactamente uno de `set`/`add`"
                ),
            };
            validar_celda_en_mapa(id_juego, contexto, mundo, json.x, json.y)?;
            validar_entrada(id_juego, contexto, mundo, json.entrada)?;
            ensure!(
                !mundo.tiles().is_empty(),
                "{id_juego}: '{contexto}' usa `var_celda` pero el juego no declara `tiles`"
            );
            ensure!(
                mundo.tiles().values().any(|tile| tile
                    .casilla
                    .as_ref()
                    .is_some_and(|casilla| casilla.vars.contains_key(&json.var))),
                "{id_juego}: '{contexto}' la var '{}' no está declarada por ninguna casilla de tile",
                json.var
            );
            Ok(Some(AccionCelda::VarCelda {
                x: json.x,
                y: json.y,
                var: json.var,
                op,
                valor,
                entrada: json.entrada,
            }))
        }
        Some("set_tile") => {
            let json: SetTileJson = serde_json::from_value(crudo.clone())
                .with_context(|| format!("{id_juego}: '{contexto}' inválida"))?;
            ensure!(
                json.action == "set_tile",
                "{id_juego}: '{contexto}' `action` incoherente"
            );
            let tile = resolver_tile(id_juego, contexto, "tile", &json.tile, mundo)?;
            validar_entrada(id_juego, contexto, mundo, json.entrada)?;
            match (json.x, json.y, json.si_tile) {
                (Some(x), Some(y), None) => {
                    validar_celda_en_mapa(id_juego, contexto, mundo, x, y)?;
                    Ok(Some(AccionCelda::SetTile {
                        x,
                        y,
                        tile,
                        entrada: json.entrada,
                    }))
                }
                (None, None, Some(si_tile)) => {
                    let si_tile =
                        resolver_tile(id_juego, contexto, "si_tile", &si_tile, mundo)?;
                    Ok(Some(AccionCelda::SetTiles {
                        si_tile,
                        tile,
                        entrada: json.entrada,
                    }))
                }
                _ => bail!(
                    "{id_juego}: '{contexto}' `set_tile` usa `x`/`y` de una celda o `si_tile` de barrido (no ambos)"
                ),
            }
        }
        _ => Ok(None),
    }
}

fn resolver_tile(
    id_juego: &str,
    contexto: &str,
    campo: &str,
    id: &str,
    mundo: &Mundo,
) -> anyhow::Result<u16> {
    mundo.tile_id(id).ok_or_else(|| {
        anyhow::anyhow!("{id_juego}: '{contexto}' `{campo}` apunta al tile inexistente '{id}'")
    })
}

/// La `entrada` de la pila debe existir en el mapa; ausente no
/// valida nada (al ejecutar se resuelve la cima).
fn validar_entrada(
    id_juego: &str,
    contexto: &str,
    mundo: &Mundo,
    entrada: Option<u16>,
) -> anyhow::Result<()> {
    let Some(entrada) = entrada else {
        return Ok(());
    };
    let mapa = mundo.mapa().ok_or_else(|| {
        anyhow::anyhow!("{id_juego}: '{contexto}' usa `entrada` pero el juego no declara mapa")
    })?;
    ensure!(
        (entrada as usize) < mapa.estratos(),
        "{id_juego}: '{contexto}' apunta a la entrada {entrada}, fuera de la pila ({} estratos)",
        mapa.estratos()
    );
    Ok(())
}

fn validar_celda_en_mapa(
    id_juego: &str,
    contexto: &str,
    mundo: &Mundo,
    x: i32,
    y: i32,
) -> anyhow::Result<()> {
    let mapa = mundo.mapa().ok_or_else(|| {
        anyhow::anyhow!("{id_juego}: '{contexto}' usa una celda pero el juego no declara mapa")
    })?;
    ensure!(
        x >= 0 && y >= 0 && x < mapa.ancho() as i32 && y < mapa.alto() as i32,
        "{id_juego}: '{contexto}' apunta a la celda ({x}, {y}), fuera del mapa {}x{}",
        mapa.ancho(),
        mapa.alto()
    );
    Ok(())
}

/// Arma las reglas periódicas del manifiesto:
/// forma corta `{cada_ticks, var, delta}` o regla con `cuando` y
/// `hacer`. Las vars deben estar declaradas; `damage`/`heal` exigen
/// `jugador` (el asiento). Capability no soportada = error duro.
/// Compila `affect_area` al runtime: daño circular con offsets
/// y radio en celdas del vocabulario compartido; el runtime usa unidades
/// 1024 y el centro es el asiento declarado.
fn compilar_area(
    id_juego: &str,
    contexto: &str,
    dx: i32,
    dy: i32,
    radio: u32,
    efectos: &[EfectoZona],
) -> anyhow::Result<AccionArea> {
    ensure!(
        radio >= 1,
        "{id_juego}: '{contexto}' affect_area con `radius` 0"
    );
    ensure!(
        radio <= (i32::MAX / 1024) as u32,
        "{id_juego}: '{contexto}' affect_area con `radius` fuera de rango"
    );
    ensure!(
        efectos.len() == 1,
        "{id_juego}: '{contexto}' affect_area debe declarar exactamente un efecto (damage)"
    );
    let EfectoZona::Dano { cantidad, canal } = &efectos[0] else {
        bail!("{id_juego}: '{contexto}' affect_area solo evalúa el efecto damage");
    };
    ensure!(
        *cantidad >= 1 && *cantidad <= i32::MAX as u32,
        "{id_juego}: '{contexto}' affect_area con `amount` fuera de rango"
    );
    Ok(AccionArea {
        dx: dx.saturating_mul(1024),
        dy: dy.saturating_mul(1024),
        radio: radio as i32 * 1024,
        danio: *cantidad as i32,
        canal: canal.clone(),
    })
}

/// Ambiente global del manifiesto (`modificadores_globales`): lista de
/// reglas `{cuando, aplica?, bandos?, modificadores}`. La condición
/// solo admite vars globales (sin count: se evalúa en las stats de
/// cada cuerpo, no es un censo) y cada bando nombrado debe existir en
/// `stocks`. Sin la sección: lista vacía, histórico.
fn armar_modificadores_globales(
    id_juego: &str,
    valor: &serde_json::Value,
    vars_nombres: &HashSet<String>,
    mundo: &Mundo,
) -> anyhow::Result<Vec<ModificadorGlobal>> {
    let Some(crudo) = valor.get("modificadores_globales") else {
        return Ok(Vec::new());
    };
    let reglas: Vec<ModificadorGlobal> = serde_json::from_value(crudo.clone())
        .with_context(|| format!("{id_juego}: 'modificadores_globales' inválido"))?;
    ensure!(
        !reglas.is_empty(),
        "{id_juego}: 'modificadores_globales' vacío (declara reglas o quita la sección)"
    );
    ensure!(
        reglas.len() <= 64,
        "{id_juego}: 'modificadores_globales' con más de 64 reglas"
    );
    for (i, regla) in reglas.iter().enumerate() {
        ensure!(
            !regla.modificadores.is_empty(),
            "{id_juego}: 'modificadores_globales[{i}]' sin modificadores"
        );
        ensure!(
            !contiene_count(&regla.cuando),
            "{id_juego}: 'modificadores_globales[{i}].cuando' no admite count"
        );
        validar_condicion_vars(
            id_juego,
            &format!("modificadores_globales[{i}].cuando"),
            &regla.cuando,
            vars_nombres,
            None,
        )?;
        if let Some(bandos) = &regla.bandos {
            ensure!(
                !bandos.is_empty(),
                "{id_juego}: 'modificadores_globales[{i}].bandos' no puede ser una lista vacía"
            );
            for bando in bandos {
                ensure!(
                    mundo.stocks_def.contains_key(bando),
                    "{id_juego}: 'modificadores_globales[{i}]' nombra el bando '{bando}', que no está en `stocks`"
                );
            }
        }
    }
    Ok(reglas)
}

/// Nombres de vars que declara alguna entidad (spawn o plantilla): el
/// conjunto donde `scope: propio` tiene destino.
fn vars_de_entidades(mundo: &Mundo) -> HashSet<String> {
    mundo
        .spawn_defs()
        .values()
        .flat_map(|cuerpo| cuerpo.vars.keys().cloned())
        .collect()
}

fn armar_cron(
    id_juego: &str,
    valor: &serde_json::Value,
    vars_nombres: &HashSet<String>,
    mundo: &Mundo,
    spawn_names: &HashSet<String>,
) -> anyhow::Result<Vec<CronEntry>> {
    let Some(crudo) = valor.pointer("/cron") else {
        return Ok(Vec::new());
    };
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum CronJson {
        Simple {
            cada_ticks: u64,
            var: String,
            delta: i64,
        },
        Regla {
            #[serde(default)]
            cada_ticks: Option<u64>,
            #[serde(default)]
            tick: Option<u64>,
            #[serde(default)]
            cuando: Option<Condition>,
            #[serde(default)]
            destinatario: Option<String>,
            hacer: Vec<serde_json::Value>,
        },
    }
    let jsons: Vec<CronJson> = serde_json::from_value(crudo.clone())
        .with_context(|| format!("{id_juego}: 'cron' inválido"))?;
    let hay_asiento = valor.get("jugador").is_some_and(|valor| !valor.is_null());
    let vars_entidad = vars_de_entidades(mundo);
    let mut cron = Vec::with_capacity(jsons.len());
    for (i, j) in jsons.into_iter().enumerate() {
        let (cadencia, cuando, destinatario, acciones) = match j {
            CronJson::Simple {
                cada_ticks,
                var,
                delta,
            } => {
                ensure!(
                    vars_nombres.contains(&var),
                    "{id_juego}: 'cron[{i}]' la var '{var}' no está declarada en 'vars'"
                );
                ensure!(
                    cada_ticks >= 1,
                    "{id_juego}: 'cron[{i}]' `cada_ticks` debe ser >= 1"
                );
                (
                    CadenciaCron::Cada(cada_ticks),
                    None,
                    crate::mundo::DestinatarioCron::Asiento,
                    vec![CronAccion::AddVar { var, value: delta }],
                )
            }
            CronJson::Regla {
                cada_ticks,
                tick,
                cuando,
                destinatario,
                hacer,
            } => {
                let cadencia = match (cada_ticks, tick) {
                    (Some(n), None) => {
                        ensure!(
                            n >= 1,
                            "{id_juego}: 'cron[{i}]' `cada_ticks` debe ser >= 1"
                        );
                        CadenciaCron::Cada(n)
                    }
                    (None, Some(t)) => CadenciaCron::Tick(t),
                    (Some(_), Some(_)) => bail!(
                        "{id_juego}: 'cron[{i}]' declara `cada_ticks` y `tick`; elegí uno"
                    ),
                    (None, None) => bail!(
                        "{id_juego}: 'cron[{i}]' necesita `cada_ticks` o `tick`"
                    ),
                };
                let destinatario = match destinatario.as_deref() {
                    None | Some("asiento") => crate::mundo::DestinatarioCron::Asiento,
                    Some("") => bail!(
                        "{id_juego}: 'cron[{i}]' `destinatario` vacío"
                    ),
                    Some(def) => {
                        ensure!(
                            spawn_names.contains(def),
                            "{id_juego}: 'cron[{i}]' `destinatario` nombra '{def}', que no es 'asiento' ni un spawn/plantilla del manifiesto"
                        );
                        crate::mundo::DestinatarioCron::Def(def.to_string())
                    }
                };
                let hay_objetivo = hay_asiento
                    || matches!(destinatario, crate::mundo::DestinatarioCron::Def(_));
                let vars_propias = hay_asiento.then_some(&vars_entidad);
                if let Some(condicion) = &cuando {
                    validar_condicion_vars(
                        id_juego,
                        &format!("cron[{i}].cuando"),
                        condicion,
                        vars_nombres,
                        vars_propias,
                    )?;
                    ensure!(
                        !count_radio_sin_origen(condicion),
                        "{id_juego}: 'cron[{i}].cuando' count con `radius` sin `de` (el cron no tiene observador desde el que medir)"
                    );
                }
                ensure!(
                    !hacer.is_empty(),
                    "{id_juego}: 'cron[{i}]' no declara acciones"
                );
                let mut acciones = Vec::with_capacity(hacer.len());
                for (j, accion) in hacer.iter().enumerate() {
                    let contexto = format!("cron[{i}].hacer[{j}]");
                    if let Some(celda) =
                        compilar_accion_celda(id_juego, &contexto, accion, mundo)?
                    {
                        acciones.push(CronAccion::Celda(celda));
                        continue;
                    }
                    if let Some(noticia) =
                        compilar_accion_noticia(id_juego, &contexto, accion)?
                    {
                        acciones.push(noticia);
                        continue;
                    }
                    let accion: GameAction = serde_json::from_value(accion.clone())
                        .with_context(|| format!("{id_juego}: '{contexto}' inválida"))?;
                    match accion {
                        GameAction::SpawnEntity {
                            item,
                            mob,
                            at,
                            donde,
                            area,
                            count,
                            order,
                            route,
                        } => {
                            ensure!(
                                item.is_none(),
                                "{id_juego}: '{contexto}' spawn_entity con `item`; MVS-R solo engendra defs"
                            );
                            ensure!(
                                donde.is_none(),
                                "{id_juego}: '{contexto}' spawn_entity con `where`; MVS-R exige `at`"
                            );
                            ensure!(
                                area.is_none(),
                                "{id_juego}: '{contexto}' spawn_entity con `area`; MVS-R exige `at`"
                            );
                            ensure!(
                                count.is_none(),
                                "{id_juego}: '{contexto}' spawn_entity con `count`; una acción es un spawn"
                            );
                            ensure!(
                                matches!(order, crate::vocabulario::events::OrdenSpawn::Barrido),
                                "{id_juego}: '{contexto}' spawn_entity con `order`; MVS-R solo `sweep`"
                            );
                            ensure!(
                                route.is_none(),
                                "{id_juego}: '{contexto}' spawn_entity con `route`; la ruta va en el def"
                            );
                            let def = mob.with_context(|| {
                                format!("{id_juego}: '{contexto}' spawn_entity sin `mob`")
                            })?;
                            ensure!(
                                spawn_names.contains(&def),
                                "{id_juego}: '{contexto}' spawn_entity con def '{def}' desconocida"
                            );
                            let lugar = at.with_context(|| {
                                format!("{id_juego}: '{contexto}' spawn_entity sin `at`")
                            })?;
                            let crate::vocabulario::events::Lugar::Celda((x, y)) = lugar else {
                                bail!(
                                    "{id_juego}: '{contexto}' spawn_entity `at` debe ser una celda [x,y]; las anclas no están soportadas"
                                );
                            };
                            if let Some(mapa) = mundo.mapa() {
                                ensure!(
                                    x >= 0
                                        && y >= 0
                                        && (x as i64) < mapa.ancho() as i64
                                        && (y as i64) < mapa.alto() as i64,
                                    "{id_juego}: '{contexto}' spawn_entity en celda ({x},{y}) fuera del mapa"
                                );
                                ensure!(
                                    !mapa.es_solida(x, y),
                                    "{id_juego}: '{contexto}' spawn_entity en celda sólida ({x},{y})"
                                );
                            }
                            acciones.push(CronAccion::Engendrar {
                                def,
                                pos: Pos::centro_celda(x, y),
                            });
                        }
                        GameAction::SetVar { var, value, scope } => match scope {
                            None => {
                                ensure!(
                                    vars_nombres.contains(&var),
                                    "{id_juego}: '{contexto}' la var '{var}' no está declarada en 'vars'"
                                );
                                acciones.push(CronAccion::SetVar {
                                    var,
                                    value: value as i64,
                                });
                            }
                            Some(crate::vocabulario::events::Scope::Propio) => {
                                ensure!(
                                    hay_objetivo,
                                    "{id_juego}: '{contexto}' set_var propio sin destinatario (declara `jugador`/asiento o `destinatario` def)"
                                );
                                ensure!(
                                    vars_entidad.contains(&var),
                                    "{id_juego}: '{contexto}' set_var propio a '{var}': ninguna entidad la declara en sus `vars`"
                                );
                                acciones.push(CronAccion::SetVarEntidad {
                                    var,
                                    value: value as i64,
                                });
                            }
                            Some(otro_scope) => bail!(
                                "{id_juego}: '{contexto}' set_var con scope {otro_scope:?}; MVS-R solo evalúa alcance global y propio"
                            ),
                        },
                        GameAction::AddVar { var, value, scope } => match scope {
                            None => {
                                ensure!(
                                    vars_nombres.contains(&var),
                                    "{id_juego}: '{contexto}' la var '{var}' no está declarada en 'vars'"
                                );
                                acciones.push(CronAccion::AddVar {
                                    var,
                                    value: value as i64,
                                });
                            }
                            Some(crate::vocabulario::events::Scope::Propio) => {
                                ensure!(
                                    hay_objetivo,
                                    "{id_juego}: '{contexto}' add_var propio sin destinatario (declara `jugador`/asiento o `destinatario` def)"
                                );
                                ensure!(
                                    vars_entidad.contains(&var),
                                    "{id_juego}: '{contexto}' add_var propio a '{var}': ninguna entidad la declara en sus `vars`"
                                );
                                acciones.push(CronAccion::AddVarAsiento {
                                    var,
                                    value: value as i64,
                                });
                            }
                            Some(otro_scope) => bail!(
                                "{id_juego}: '{contexto}' add_var con scope {otro_scope:?}; MVS-R solo evalúa alcance global y propio"
                            ),
                        },
                        GameAction::Dano { cantidad, canal } => {
                            ensure!(
                                hay_objetivo,
                                "{id_juego}: '{contexto}' usa damage sin destinatario (declara `jugador`/asiento o `destinatario` def)"
                            );
                            ensure!(
                                cantidad >= 1,
                                "{id_juego}: '{contexto}' damage con cantidad 0"
                            );
                            acciones.push(CronAccion::Dano { cantidad, canal });
                        }
                        GameAction::AfectarZona {
                            dx,
                            dy,
                            radio,
                            efectos,
                        } => {
                            ensure!(
                                hay_objetivo,
                                "{id_juego}: '{contexto}' usa affect_area sin destinatario (declara `jugador`/asiento o `destinatario` def)"
                            );
                            acciones.push(CronAccion::Area(compilar_area(
                                id_juego,
                                &contexto,
                                dx,
                                dy,
                                radio,
                                &efectos,
                            )?));
                        }
                        GameAction::Heal { amount } => {
                            ensure!(
                                hay_objetivo,
                                "{id_juego}: '{contexto}' usa heal sin destinatario (declara `jugador`/asiento o `destinatario` def)"
                            );
                            ensure!(
                                amount >= 1,
                                "{id_juego}: '{contexto}' heal con cantidad 0"
                            );
                            acciones.push(CronAccion::Curar { cantidad: amount });
                        }
                        otra => bail!(
                            "{id_juego}: '{contexto}' usa la acción {otra:?}; MVS-R solo evalúa set_var/add_var/damage/heal/var_celda/set_tile/spawn_entity/noticia"
                        ),
                    }
                }
                (cadencia, cuando, destinatario, acciones)
            }
        };
        cron.push(CronEntry {
            cadencia,
            cuando,
            destinatario,
            acciones,
        });
    }
    Ok(cron)
}

/// Condición de vars globales del vocabulario: var/all/any/not;
/// el resto es capability no soportada.
/// Forma de un `Count` (compartida por cron/fin/torretas): cotas,
/// modos excluyentes (área, bisectriz y radio no se mezclan, como
/// `validar_forma` del vocabulario) y anclas soportadas en MVS-R.
/// La existencia de mob/bando la valida el post-pass `validar_censos`.
/// ¿Trae el árbol un `Count` con radio sin `de`? Sin observador
/// (cron/fin) ese radio no tiene desde dónde medir: falso siempre.
fn count_radio_sin_origen(condicion: &Condition) -> bool {
    match condicion {
        Condition::Count {
            radius: Some(_),
            de: None,
            ..
        } => true,
        Condition::All { list } | Condition::Any { list } => {
            list.iter().any(count_radio_sin_origen)
        }
        Condition::Not { inner } => count_radio_sin_origen(inner),
        _ => false,
    }
}

fn validar_forma_count(
    id_juego: &str,
    contexto: &str,
    gte: &Option<i32>,
    lte: &Option<i32>,
    radius: &Option<u32>,
    area: &Option<crate::vocabulario::events::Area>,
    de: &Option<crate::vocabulario::events::Ancla>,
    mas_cerca_de: &Option<crate::vocabulario::events::Ancla>,
    que_de: &Option<crate::vocabulario::events::Ancla>,
) -> anyhow::Result<()> {
    ensure!(
        gte.is_some() || lte.is_some(),
        "{id_juego}: '{contexto}' count sin cotas sería siempre verdadera"
    );
    ensure!(
        area.is_none()
            || (radius.is_none() && de.is_none() && mas_cerca_de.is_none() && que_de.is_none()),
        "{id_juego}: '{contexto}' count mezcla área con radio/de/bisectriz"
    );
    match (mas_cerca_de, que_de) {
        (Some(_), Some(_)) | (None, None) => {}
        _ => bail!(
            "{id_juego}: '{contexto}' bisectriz incompleta: `mas_cerca_de` y `que_de` van juntos"
        ),
    }
    ensure!(
        mas_cerca_de.is_none() || radius.is_none(),
        "{id_juego}: '{contexto}' bisectriz excluye radio"
    );
    ensure!(
        de.is_none() || radius.is_some(),
        "{id_juego}: '{contexto}' `de` sin `radius` no mide nada"
    );
    if let (Some(una), Some(otra)) = (mas_cerca_de, que_de) {
        ensure!(
            format!("{una:?}") != format!("{otra:?}"),
            "{id_juego}: '{contexto}' bisectriz contra sí misma"
        );
    }
    for ancla in [de.as_ref(), mas_cerca_de.as_ref(), que_de.as_ref()]
        .into_iter()
        .flatten()
    {
        match ancla {
            crate::vocabulario::events::Ancla::Mob(_) => {}
            crate::vocabulario::events::Ancla::EnSi(true) => {}
            crate::vocabulario::events::Ancla::EnSi(false) => bail!(
                "{id_juego}: '{contexto}' ancla self exige `true` (`self: false` no resuelve a ningún lugar)"
            ),
            otro => bail!(
                "{id_juego}: '{contexto}' ancla {otro:?} no soportada en MVS-R (solo mob/self)"
            ),
        }
    }
    if let Some(area) = area {
        match area {
            crate::vocabulario::events::Area::Rect([_, _, w, h]) => ensure!(
                *w > 0 && *h > 0,
                "{id_juego}: '{contexto}' área con ancho/alto no positivo"
            ),
            crate::vocabulario::events::Area::Zona(_) => bail!(
                "{id_juego}: '{contexto}' zona con nombre no soportada en MVS-R (sin sidecar de zonas)"
            ),
        }
    }
    Ok(())
}

fn validar_condicion_vars(
    id_juego: &str,
    contexto: &str,
    condicion: &Condition,
    vars_nombres: &HashSet<String>,
    vars_propias: Option<&HashSet<String>>,
) -> anyhow::Result<()> {
    match condicion {
        Condition::Var {
            var,
            gte,
            lte,
            scope,
        } => {
            match scope {
                None => ensure!(
                    vars_nombres.contains(var),
                    "{id_juego}: '{contexto}' la var '{var}' no está declarada en 'vars'"
                ),
                Some(crate::vocabulario::events::Scope::Propio) => {
                    let Some(propias) = vars_propias else {
                        bail!(
                            "{id_juego}: '{contexto}' usa `scope: propio` sin entidad origen (el `jugador` en cron/fin o el cuerpo en la guarda de su torreta/emisor)"
                        );
                    };
                    ensure!(
                        propias.contains(var),
                        "{id_juego}: '{contexto}' `scope: propio` usa la var '{var}' que no declara la entidad en sus `vars`"
                    );
                }
                Some(otro) => bail!(
                    "{id_juego}: '{contexto}' usa scope {otro:?}; MVS-R solo evalúa alcance global y propio"
                ),
            }
            ensure!(
                gte.is_some() || lte.is_some(),
                "{id_juego}: '{contexto}' var '{var}' sin gte/lte sería siempre verdadera"
            );
        }
        Condition::All { list } | Condition::Any { list } => {
            ensure!(!list.is_empty(), "{id_juego}: '{contexto}' usa all/any vacío");
            for hija in list {
                validar_condicion_vars(id_juego, contexto, hija, vars_nombres, vars_propias)?;
            }
        }
        Condition::Not { inner } => {
            validar_condicion_vars(id_juego, contexto, inner, vars_nombres, vars_propias)?;
        }
        Condition::Count {
            gte,
            lte,
            radius,
            area,
            de,
            mas_cerca_de,
            que_de,
            ..
        } => {
            // La forma se valida aquí; la existencia de mob/bando se
            // valida con el mundo armado (`validar_censos`).
            validar_forma_count(
                id_juego,
                contexto,
                gte,
                lte,
                radius,
                area,
                de,
                mas_cerca_de,
                que_de,
            )?;
        }
        otra => bail!(
            "{id_juego}: '{contexto}' usa la condición {otra:?}; MVS-R solo evalúa var/all/any/not/count"
        ),
    }
    Ok(())
}

/// ¿La condición trae algún `Count` en el árbol? (Las recetas lo
/// rechazan: su `cuando` se evalúa contra las vars de la estación,
/// sin mundo que censar.)
fn contiene_count(condicion: &Condition) -> bool {
    match condicion {
        Condition::Count { .. } => true,
        Condition::All { list } | Condition::Any { list } => list.iter().any(contiene_count),
        Condition::Not { inner } => contiene_count(inner),
        _ => false,
    }
}

/// Post-pass de censos con el mundo armado (cron, fin, guardas de
/// torreta): el mob y el bando de cada `Count` deben existir o el
/// conteo sería cero en silencio para siempre.
fn validar_censos(
    id_juego: &str,
    mundo: &Mundo,
    fin: Option<&FinJuego>,
    defs_conocidas: &HashSet<String>,
) -> anyhow::Result<()> {
    fn revisar(
        id_juego: &str,
        mundo: &Mundo,
        defs_conocidas: &HashSet<String>,
        condicion: &Condition,
    ) -> anyhow::Result<()> {
        match condicion {
            Condition::Count {
                mob,
                bando,
                area,
                de,
                mas_cerca_de,
                que_de,
                ..
            } => {
                if let Some(mob) = mob {
                    ensure!(
                        defs_conocidas.contains(mob),
                        "{id_juego}: count con mob '{mob}' que no es def conocida"
                    );
                }
                if let Some(bando) = bando {
                    ensure!(
                        mundo.stocks_def.contains_key(bando),
                        "{id_juego}: count con bando '{bando}' no declarado en `stocks`"
                    );
                }
                if let Some(crate::vocabulario::events::Area::Rect([x, y, w, h])) = area
                    && let Some(mapa) = mundo.mapa()
                {
                    ensure!(
                        *x >= 0
                            && *y >= 0
                            && *x as i64 + *w as i64 <= mapa.ancho() as i64
                            && *y as i64 + *h as i64 <= mapa.alto() as i64,
                        "{id_juego}: count con área [{x},{y},{w},{h}] fuera del mapa"
                    );
                }
                for ancla in [de.as_ref(), mas_cerca_de.as_ref(), que_de.as_ref()].into_iter().flatten() {
                    if let crate::vocabulario::events::Ancla::Mob(def) = ancla {
                        ensure!(
                            defs_conocidas.contains(def),
                            "{id_juego}: count con ancla mob '{def}' que no es def conocida"
                        );
                    }
                }
                Ok(())
            }
            Condition::All { list } | Condition::Any { list } => {
                for hija in list {
                    revisar(id_juego, mundo, defs_conocidas, hija)?;
                }
                Ok(())
            }
            Condition::Not { inner } => revisar(id_juego, mundo, defs_conocidas, inner),
            _ => Ok(()),
        }
    }
    for entrada in mundo.cron() {
        if let Some(cuando) = &entrada.cuando {
            revisar(id_juego, mundo, defs_conocidas, cuando)?;
        }
    }
    for cuerpo in mundo.spawn_defs.values() {
        for torreta in &cuerpo.torretas {
            if let Some(cuando) = &torreta.cuando {
                revisar(id_juego, mundo, defs_conocidas, cuando)?;
            }
        }
        // Emisores de slot: su `cuando` se copia a la torreta al
        // equipar (`reconciliar_torretas`) y también se censó aquí
        // para que un mob fantasma no pase por esa puerta.
        for contenedor in cuerpo.contenedores_def.values() {
            if let Some(emisor) = &contenedor.emisor
                && let Some(cuando) = &emisor.cuando
            {
                revisar(id_juego, mundo, defs_conocidas, cuando)?;
            }
        }
    }
    if let Some(fin) = fin {
        for fc in [&fin.victoria, &fin.derrota].into_iter().flatten() {
            revisar(id_juego, mundo, defs_conocidas, &fc.cuando)?;
        }
    }
    Ok(())
}

/// Arma el pago por cuerpos muertos del manifiesto:
/// defs conocidas (spawn o plantilla), `var` declarada en `vars` y
/// `valor >= 0`.
fn armar_objetivo(
    id_juego: &str,
    valor: &serde_json::Value,
    vars_nombres: &HashSet<String>,
    spawn_names: &HashSet<String>,
) -> anyhow::Result<Option<ObjetivoDef>> {
    let Some(crudo) = valor.pointer("/objetivo") else {
        return Ok(None);
    };
    #[derive(Deserialize)]
    struct ObjetivoJson {
        defs: Vec<String>,
        var: String,
        #[serde(default = "uno")]
        valor: i64,
    }
    fn uno() -> i64 {
        1
    }
    let j: ObjetivoJson = serde_json::from_value(crudo.clone())
        .with_context(|| format!("{id_juego}: 'objetivo' inválido"))?;
    ensure!(!j.defs.is_empty(), "{id_juego}: 'objetivo' trae `defs` vacío");
    for nombre in &j.defs {
        ensure!(
            spawn_names.contains(nombre),
            "{id_juego}: 'objetivo' nombra '{nombre}', que no es el nombre de ningún spawn del manifiesto"
        );
    }
    ensure!(
        vars_nombres.contains(&j.var),
        "{id_juego}: 'objetivo' la var '{}' no está declarada en 'vars'",
        j.var
    );
    ensure!(j.valor >= 0, "{id_juego}: 'objetivo' `valor` debe ser >= 0");
    Ok(Some(ObjetivoDef { defs: j.defs, var: j.var, valor: j.valor }))
}

fn armar_respawns(
    id_juego: &str,
    valor: &serde_json::Value,
    spawn_names: &HashSet<String>,
) -> anyhow::Result<Vec<RespawnDef>> {
    let Some(crudo) = valor.pointer("/respawns") else {
        return Ok(Vec::new());
    };
    #[derive(serde::Deserialize)]
    struct RespawnJson {
        id: String,
        ticks: u64,
    }
    let j: Vec<RespawnJson> = serde_json::from_value(crudo.clone())
        .with_context(|| format!("{id_juego}: 'respawns' inválido"))?;
    for r in &j {
        ensure!(
            spawn_names.contains(&r.id),
            "{id_juego}: 'respawns' nombra '{id}', que no es el nombre de ningún spawn del manifiesto",
            id = r.id
        );
        ensure!(r.ticks > 0, "{id_juego}: 'respawns' ticks de '{}' debe ser > 0", r.id);
    }
    Ok(j.into_iter().map(|r| RespawnDef { def: r.id, ticks: r.ticks }).collect())
}

/// Arma las condiciones de fin de partida del manifiesto:
/// cada condición nombra una var declarada en `vars`.
fn armar_fin(
    id_juego: &str,
    valor: &serde_json::Value,
    vars_nombres: &HashSet<String>,
    mundo: &Mundo,
) -> anyhow::Result<Option<FinJuego>> {
    let Some(crudo) = valor.pointer("/fin") else {
        return Ok(None);
    };
    let hay_asiento = valor.get("jugador").is_some_and(|valor| !valor.is_null());
    let vars_entidad = vars_de_entidades(mundo);
    let vars_propias = hay_asiento.then_some(&vars_entidad);
    #[derive(Deserialize)]
    struct FinCondicionJson {
        cuando: Condition,
        mensaje: Option<String>,
    }
    let leer = |clave: &str| -> anyhow::Result<Option<FinCondicion>> {
        let Some(crudo_cond) = crudo.pointer(&format!("/{clave}")) else {
            return Ok(None);
        };
        let j: FinCondicionJson = serde_json::from_value(crudo_cond.clone())
            .with_context(|| format!("{id_juego}: 'fin.{clave}' inválido"))?;
        validar_condicion_fin(id_juego, clave, &j.cuando, vars_nombres, vars_propias)?;
        Ok(Some(FinCondicion {
            cuando: j.cuando,
            mensaje: j.mensaje.unwrap_or_else(|| "partida terminada".to_string()),
        }))
    };
    let fin = FinJuego { victoria: leer("victoria")?, derrota: leer("derrota")? };
    if fin.victoria.is_none() && fin.derrota.is_none() {
        bail!("{id_juego}: 'fin' trae ni 'victoria' ni 'derrota'");
    }
    Ok(Some(fin))
}

/// El motor evalúa hechos (`fin_ruta`, `dano`, `muerte`, `aparicion`) con
/// `add_var` global y acciones de celda. Cualquier otro evento/acción es
/// error duro: capability declarada, no fallback silencioso.
fn armar_eventos(
    id_juego: &str,
    valor: &serde_json::Value,
    vars_nombres: &HashSet<String>,
    mundo: &Mundo,
) -> anyhow::Result<Vec<ReglaEventoRuntime>> {
    let Some(crudo) = valor.get("eventos") else {
        return Ok(Vec::new());
    };
    #[derive(Deserialize)]
    struct ReglaJson {
        cuando: Evento,
        hacer: Vec<serde_json::Value>,
    }
    let reglas: Vec<ReglaJson> = serde_json::from_value(crudo.clone())
        .with_context(|| format!("{id_juego}: 'eventos' inválido"))?;
    let hay_asiento = valor.get("jugador").is_some_and(|valor| !valor.is_null());
    let vars_entidad = vars_de_entidades(mundo);
    let mut compiladas = Vec::with_capacity(reglas.len());
    for (i, regla) in reglas.into_iter().enumerate() {
        ensure!(
            !regla.hacer.is_empty(),
            "{id_juego}: 'eventos[{i}]' no declara acciones"
        );
        match regla.cuando {
            Evento::FinRuta
            | Evento::Dano
            | Evento::Muerte
            | Evento::Aparicion
            | Evento::Disparo => {}
        }
        let mut acciones = Vec::with_capacity(regla.hacer.len());
        for (j, accion) in regla.hacer.iter().enumerate() {
            let contexto = format!("eventos[{i}].hacer[{j}]");
            if let Some(celda) = compilar_accion_celda(id_juego, &contexto, accion, mundo)? {
                acciones.push(AccionEvento::Celda(celda));
                continue;
            }
            let accion: GameAction = serde_json::from_value(accion.clone())
                .with_context(|| format!("{id_juego}: '{contexto}' inválida"))?;
            match accion {
                GameAction::AddVar { var, value, scope } => match scope {
                    None => {
                        ensure!(
                            vars_nombres.contains(&var),
                            "{id_juego}: '{contexto}' la var '{var}' no está declarada en 'vars'"
                        );
                        acciones.push(AccionEvento::AddVar {
                            var,
                            value: value as i64,
                        });
                    }
                    Some(crate::vocabulario::events::Scope::Propio) => {
                        ensure!(
                            vars_entidad.contains(&var),
                            "{id_juego}: '{contexto}' add_var propio a '{var}': ninguna entidad la declara en sus `vars`"
                        );
                        acciones.push(AccionEvento::AddVarActor {
                            var,
                            value: value as i64,
                        });
                    }
                    Some(crate::vocabulario::events::Scope::Bando(_)) => bail!(
                        "{id_juego}: '{contexto}' add_var con scope de bando; MVS-R solo evalúa alcance global y propio"
                    ),
                }
                GameAction::AfectarZona {
                    dx,
                    dy,
                    radio,
                    efectos,
                } => {
                    ensure!(
                        hay_asiento,
                        "{id_juego}: '{contexto}' usa affect_area sin `jugador` (el asiento)"
                    );
                    acciones.push(AccionEvento::Area(compilar_area(
                        id_juego,
                        &contexto,
                        dx,
                        dy,
                        radio,
                        &efectos,
                    )?));
                }
                otra => bail!(
                    "{id_juego}: '{contexto}' usa la acción {otra:?}; MVS-R solo evalúa add_var/var_celda/set_tile/affect_area"
                ),
            }
        }
        compiladas.push(ReglaEventoRuntime {
            cuando: regla.cuando,
            acciones,
        });
    }
    Ok(compiladas)
}

/// El motor declara su subset de la gramática compartida: vars globales y
/// composición booleana. Una capability no evaluada falla al cargar, nunca
/// se ignora en silencio.
fn validar_condicion_fin(
    id_juego: &str,
    clave: &str,
    condicion: &Condition,
    vars_nombres: &HashSet<String>,
    vars_propias: Option<&HashSet<String>>,
) -> anyhow::Result<()> {
    match condicion {
        Condition::Var {
            var,
            gte,
            lte,
            scope,
        } => {
            match scope {
                None => ensure!(
                    vars_nombres.contains(var),
                    "{id_juego}: 'fin.{clave}' la var '{var}' no está declarada en 'vars'"
                ),
                Some(crate::vocabulario::events::Scope::Propio) => {
                    let Some(propias) = vars_propias else {
                        bail!(
                            "{id_juego}: 'fin.{clave}' usa `scope: propio` sin `jugador` (el asiento)"
                        );
                    };
                    ensure!(
                        propias.contains(var),
                        "{id_juego}: 'fin.{clave}' `scope: propio` usa la var '{var}' que no declara la entidad en sus `vars`"
                    );
                }
                Some(otro) => bail!(
                    "{id_juego}: 'fin.{clave}' usa scope {otro:?}; MVS-R solo evalúa alcance global y propio"
                ),
            }
            ensure!(
                gte.is_some() || lte.is_some(),
                "{id_juego}: 'fin.{clave}' var '{var}' sin gte/lte sería siempre verdadera"
            );
        }
        Condition::All { list } | Condition::Any { list } => {
            ensure!(
                !list.is_empty(),
                "{id_juego}: 'fin.{clave}' usa all/any vacío"
            );
            for hija in list {
                validar_condicion_fin(id_juego, clave, hija, vars_nombres, vars_propias)?;
            }
        }
        Condition::Not { inner } => {
            validar_condicion_fin(id_juego, clave, inner, vars_nombres, vars_propias)?;
        }
        Condition::Count {
            gte,
            lte,
            radius,
            area,
            de,
            mas_cerca_de,
            que_de,
            ..
        } => {
            validar_forma_count(
                id_juego,
                &format!("fin.{clave}"),
                gte,
                lte,
                radius,
                area,
                de,
                mas_cerca_de,
                que_de,
            )?;
            ensure!(
                radius.is_none() || de.is_some(),
                "{id_juego}: 'fin.{clave}' count con `radius` sin `de` (el fin no tiene observador desde el que medir)"
            );
        }
        otra => bail!(
            "{id_juego}: 'fin.{clave}' usa la condición {otra:?}; MVS-R solo evalúa var/all/any/not/count"
        ),
    }
    Ok(())
}

pub fn cargar(raiz: &PathBuf, id_juego: &str) -> anyhow::Result<Manifiesto> {
    cargar_manifiesto(raiz, id_juego, None)
}

/// Igual que `cargar` pero fuerza la semilla del manifiesto con una
/// cadena suministrada por el usuario (`--seed N`).
pub fn cargar_con_semilla(
    raiz: &PathBuf,
    id_juego: &str,
    semilla: u64,
) -> anyhow::Result<Manifiesto> {
    cargar_manifiesto(raiz, id_juego, Some(semilla))
}

fn cargar_manifiesto(
    raiz: &PathBuf,
    id_juego: &str,
    semilla_forzada: Option<u64>,
) -> anyhow::Result<Manifiesto> {
    cargar_manifiesto_id(raiz, id_juego, semilla_forzada)
}

#[cfg(test)]
pub(crate) fn asegurar_mapas_prueba() {
    static MAPAS: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    let raiz = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
    MAPAS.get_or_init(|| {
        mapa_mvsr::compilar_directorio(&raiz)
            .map(|_| ())
            .expect("los mapas se compilan antes del test");
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn asegurar_mapas() {
        super::asegurar_mapas_prueba();
    }

    fn plantillas(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    fn spawn_names() -> HashSet<String> {
        ["jugador", "ogro", "jabali"].iter().map(|id| (*id).to_string()).collect()
    }

    #[test]
    fn la_guarda_no_va_dentro_del_ataque() {
        let manifiesto = serde_json::json!({
            "spawn": {
                "entities": [{
                    "id": "torre",
                    "torretas": [{
                        "offset": [0, 0],
                        "ataque": {
                            "id": "laser",
                            "tipo": "instantaneo",
                            "alcance": 1024,
                            "cadencia": 5,
                            "danio": 1,
                            "colision": "todo",
                            "cuando": { "cond": "var", "var": "energia", "gte": 1 }
                        }
                    }]
                }]
            }
        });
        let error = revisar_ataques_proyectil(&manifiesto, "lab").unwrap_err();
        assert!(
            error.to_string().contains("va en la torreta"),
            "el schema miente: {error}"
        );
    }

    #[test]
    fn vel_min_exige_avanza_y_tope_vel_max() {
        let ruta = std::env::temp_dir().join("mvsr-vel-min");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |cuerpo: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"caza","pos":[0,0]{cuerpo}}}]}}}}"#
                ),
            )
            .unwrap();
        };
        // vel_min sin avanza: el piso no tiene rumbo donde aplicarse.
        escribir(r#","vel_max":2048,"vel_min":512,"giro":64"#);
        let error = cargar(&ruta, "x").err().expect("vel_min sin avanza es error");
        assert!(error.to_string().contains("sin `avanza: true`"), "{error}");
        // vel_min sobre vel_max: el piso no puede superar el tope.
        escribir(r#","vel_max":512,"vel_min":2048,"giro":64,"avanza":true"#);
        let error = cargar(&ruta, "x").err().expect("vel_min > vel_max es error");
        assert!(error.to_string().contains("fuera de 0..=vel_max"), "{error}");
        // vel_min negativo: fuera de rango igual que sobre el tope.
        escribir(r#","vel_max":2048,"vel_min":-5,"giro":64,"avanza":true"#);
        let error = cargar(&ruta, "x").err().expect("vel_min negativo es error");
        assert!(error.to_string().contains("fuera de 0..=vel_max"), "{error}");
        // vel_min == vel_max es velocidad fija: válido.
        escribir(r#","vel_max":1024,"vel_min":1024,"giro":64,"avanza":true"#);
        cargar(&ruta, "x").expect("velocidad fija es válida");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn masa_default_uno_y_rechaza_no_positiva() {
        let ruta = std::env::temp_dir().join(format!("mvsr-masa-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |cuerpo: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"x","pos":[0,0]{cuerpo}}}]}}}}"#
                ),
            )
            .unwrap();
        };
        escribir("");
        let por_defecto = cargar(&ruta, "x").expect("masa ausente carga");
        assert_eq!(
            por_defecto.mundo.spawn_defs().get("x").expect("def").masa,
            1
        );
        escribir(r#","masa":50"#);
        let explicita = cargar(&ruta, "x").expect("masa 50 carga");
        assert_eq!(
            explicita.mundo.spawn_defs().get("x").expect("def").masa,
            50
        );
        escribir(r#","masa":0"#);
        let error = cargar(&ruta, "x").err().expect("masa 0 es error");
        assert!(error.to_string().contains("`masa: 0`"), "{error}");
        escribir(r#","masa":-3"#);
        let error = cargar(&ruta, "x").err().expect("masa negativa es error");
        assert!(error.to_string().contains("`masa: -3`"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn exposicion_pasajeros_default_rango_y_paridad_schema() {
        let ruta = std::env::temp_dir().join(format!(
            "mvsr-exposicion-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |cuerpo: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"x","pos":[0,0]{cuerpo}}}]}}}}"#
                ),
            )
            .unwrap();
        };
        escribir("");
        let por_defecto = cargar(&ruta, "x").expect("exposicion ausente carga");
        assert_eq!(
            por_defecto
                .mundo
                .spawn_defs()
                .get("x")
                .expect("def")
                .exposicion_pasajeros,
            0,
            "exposicion_pasajeros ausente usa default 0"
        );
        escribir(r#","exposicion_pasajeros":100"#);
        let al_maximo = cargar(&ruta, "x").expect("exposicion 100 carga");
        assert_eq!(
            al_maximo
                .mundo
                .spawn_defs()
                .get("x")
                .expect("def")
                .exposicion_pasajeros,
            100
        );
        escribir(r#","exposicion_pasajeros":101"#);
        let error = cargar(&ruta, "x")
            .err()
            .expect("exposicion 101 es error");
        assert!(
            error.to_string().contains("exposicion_pasajeros")
                && error.to_string().contains("101"),
            "{error}"
        );
        let schema: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../docs/schemas/mvsr-manifest.schema.json"),
            )
            .expect("schema"),
        )
        .expect("json");
        let exposicion = &schema["properties"]["spawn"]["properties"]["entities"]["items"]
            ["properties"]["exposicion_pasajeros"];
        assert_eq!(exposicion["type"], "integer");
        assert_eq!(exposicion["minimum"], 0);
        assert_eq!(exposicion["maximum"], 100);
        assert_eq!(exposicion["default"], 0);
        assert!(
            exposicion["description"]
                .as_str()
                .is_some_and(|d| !d.is_empty()),
            "el schema describe exposicion_pasajeros"
        );
        let en_plantillas = &schema["properties"]["plantillas"]["items"]["properties"]
            ["exposicion_pasajeros"];
        assert_eq!(
            en_plantillas, exposicion,
            "plantillas declara la misma propiedad de exposicion_pasajeros"
        );
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn blindaje_direccional_default_rango_schema_y_paridad() {
        let ruta = std::env::temp_dir().join(format!(
            "mvsr-blindaje-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |cuerpo: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"x","pos":[0,0]{cuerpo}}}]}}}}"#
                ),
            )
            .unwrap();
        };
        let blindaje = |mundo: &crate::faro::Manifiesto| {
            mundo
                .mundo
                .spawn_defs()
                .get("x")
                .expect("def")
                .blindaje_direccional
        };
        escribir("");
        assert_eq!(
            blindaje(&cargar(&ruta, "x").expect("blindaje ausente carga")),
            crate::mundo::BlindajeDireccional {
                frente: 100,
                costado: 100,
                espalda: 100,
            },
            "blindaje_direccional ausente usa 100 en las tres caras"
        );
        escribir(r#","blindaje_direccional":{"frente":40,"espalda":500}"#);
        let parcial = cargar(&ruta, "x").expect("blindaje parcial carga");
        assert_eq!(
            blindaje(&parcial),
            crate::mundo::BlindajeDireccional {
                frente: 40,
                costado: 100,
                espalda: 500,
            },
            "las caras ausentes del objeto usan 100"
        );
        escribir(r#","blindaje_direccional":{"costado":501}"#);
        let error = cargar(&ruta, "x").err().expect("blindaje 501 es error");
        assert!(
            error.to_string().contains("blindaje_direccional.costado")
                && error.to_string().contains("501"),
            "{error}"
        );
        let schema: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../docs/schemas/mvsr-manifest.schema.json"),
            )
            .expect("schema"),
        )
        .expect("json");
        let propiedad = &schema["properties"]["spawn"]["properties"]["entities"]["items"]
            ["properties"]["blindaje_direccional"];
        assert_eq!(propiedad["type"], "object");
        assert_eq!(propiedad["additionalProperties"], false);
        for cara in ["frente", "costado", "espalda"] {
            let campo = &propiedad["properties"][cara];
            assert_eq!(campo["type"], "integer");
            assert_eq!(campo["minimum"], 0);
            assert_eq!(campo["maximum"], 500);
            assert_eq!(campo["default"], 100);
            assert!(
                campo["description"]
                    .as_str()
                    .is_some_and(|d| !d.is_empty()),
                "el schema describe blindaje_direccional.{cara}"
            );
        }
        assert!(
            propiedad["description"]
                .as_str()
                .is_some_and(|d| !d.is_empty()),
            "el schema describe blindaje_direccional"
        );
        // Carga real de una plantilla con blindaje direccional.
        std::fs::write(
            casa.join("manifest.json"),
            r#"{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{"entities":[{"id":"x","pos":[0,0]}]},"plantillas":[{"id":"plantilla_blindada","pos":[0,0],"giro":64,"blindaje_direccional":{"frente":60,"costado":110,"espalda":300}}]}"#,
        )
        .unwrap();
        let con_plantilla = cargar(&ruta, "x").expect("plantilla con blindaje carga");
        assert_eq!(
            con_plantilla
                .mundo
                .spawn_defs()
                .get("plantilla_blindada")
                .expect("plantilla registrada como def")
                .blindaje_direccional,
            crate::mundo::BlindajeDireccional {
                frente: 60,
                costado: 110,
                espalda: 300,
            }
        );
        let en_plantillas = &schema["properties"]["plantillas"]["items"]["properties"]
            ["blindaje_direccional"];
        assert_eq!(
            en_plantillas, propiedad,
            "plantillas declara la misma propiedad de blindaje_direccional"
        );
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn giro_en_sitio_y_vel_giro_validan_avanza() {
        let ruta = std::env::temp_dir().join("mvsr-giro-opcional");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |cuerpo: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"carro","pos":[0,0]{cuerpo}}}]}}}}"#
                ),
            )
            .unwrap();
        };
        escribir(r#","vel_max":512,"giro":64,"giro_en_sitio":false"#);
        let error = cargar(&ruta, "x").err().expect("giro_en_sitio sin avanza es error");
        assert!(error.to_string().contains("sin `avanza: true`"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"vel_giro":100"#);
        let error = cargar(&ruta, "x").err().expect("vel_giro sin avanza es error");
        assert!(error.to_string().contains("sin `avanza: true`"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"vel_giro":600"#);
        let error = cargar(&ruta, "x").err().expect("vel_giro > vel_max es error");
        assert!(error.to_string().contains("fuera de 0..=vel_max"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"vel_giro":-1"#);
        let error = cargar(&ruta, "x").err().expect("vel_giro negativo es error");
        assert!(error.to_string().contains("fuera de 0..=vel_max"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"giro_en_sitio":false,"vel_giro":200"#);
        cargar(&ruta, "x").expect("giro_en_sitio false y vel_giro válidos con avanza");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"vel_giro":0"#);
        cargar(&ruta, "x").expect("vel_giro 0 es válido");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"vel_giro":512"#);
        cargar(&ruta, "x").expect("vel_giro == vel_max es válido");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn giro_por_velocidad_valida_avanza_y_puntos() {
        let ruta = std::env::temp_dir().join("mvsr-giro-por-velocidad");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |cuerpo: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"carro","pos":[0,0]{cuerpo}}}]}}}}"#
                ),
            )
            .unwrap();
        };
        escribir(r#","vel_max":512,"giro":64,"giro_por_velocidad":[[0,1024],[512,512]]"#);
        let error = cargar(&ruta, "x").err().expect("curva sin avanza es error");
        assert!(error.to_string().contains("sin `avanza: true`"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"giro_por_velocidad":[[0,1024]]"#);
        let error = cargar(&ruta, "x").err().expect("curva de un punto es error");
        assert!(error.to_string().contains("al menos 2"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"giro_por_velocidad":[[0,1024],[600,512]]"#);
        let error = cargar(&ruta, "x").err().expect("velocidad sobre vel_max es error");
        assert!(error.to_string().contains("fuera de 0..=vel_max"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"giro_por_velocidad":[[0,1025],[512,512]]"#);
        let error = cargar(&ruta, "x").err().expect("factor sobre 1024 es error");
        assert!(error.to_string().contains("factor 1025 fuera de 0..=1024"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"giro_por_velocidad":[[256,1024],[256,512]]"#);
        let error = cargar(&ruta, "x").err().expect("velocidades repetidas son error");
        assert!(error.to_string().contains("estrictamente crecientes"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"giro_por_velocidad":[[0,1024],[512,512]]"#);
        let manifiesto = cargar(&ruta, "x").expect("curva válida con avanza");
        assert_eq!(
            manifiesto.mundo.spawn_defs().get("carro").expect("def").giro_por_velocidad,
            vec![(0, 1024), (512, 512)]
        );
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn giro_y_agilidad_validan_rango() {
        let ruta = std::env::temp_dir().join("mvsr-giro-rango");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |cuerpo: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"carro","pos":[0,0]{cuerpo}}}]}}}}"#
                ),
            )
            .unwrap();
        };
        escribir(r#","vel_max":512,"giro":-1,"avanza":true"#);
        let error = cargar(&ruta, "x").err().expect("giro negativo es error");
        assert!(error.to_string().contains("`giro: -1` fuera de 0..=1024"), "{error}");
        escribir(r#","vel_max":512,"giro":1025,"avanza":true"#);
        let error = cargar(&ruta, "x").err().expect("giro > 1024 es error");
        assert!(error.to_string().contains("`giro: 1025` fuera de 0..=1024"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"agilidad":-3"#);
        let error = cargar(&ruta, "x").err().expect("agilidad negativa es error");
        assert!(error.to_string().contains("`agilidad: -3` fuera de 0..=1024"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"agilidad":1025"#);
        let error = cargar(&ruta, "x").err().expect("agilidad > 1024 es error");
        assert!(error.to_string().contains("`agilidad: 1025` fuera de 0..=1024"), "{error}");
        escribir(r#","vel_max":512,"giro":0,"avanza":true,"agilidad":1024"#);
        cargar(&ruta, "x").expect("giro 0 y agilidad 1024 son válidos");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn desviacion_max_exige_avanza_y_rango() {
        let ruta = std::env::temp_dir().join("mvsr-desviacion-max");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |cuerpo: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"carro","pos":[0,0]{cuerpo}}}]}}}}"#
                ),
            )
            .unwrap();
        };
        escribir(r#","vel_max":512,"giro":64,"desviacion_max":128"#);
        let error = cargar(&ruta, "x").err().expect("desviacion sin avanza es error");
        assert!(error.to_string().contains("sin `avanza: true`"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"desviacion_max":513"#);
        let error = cargar(&ruta, "x").err().expect("desviacion 513 es error");
        assert!(error.to_string().contains("fuera de 0..=512"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"desviacion_max":-1"#);
        let error = cargar(&ruta, "x").err().expect("desviacion negativa es error");
        assert!(error.to_string().contains("fuera de 0..=512"), "{error}");
        escribir(r#","vel_max":512,"giro":64,"avanza":true,"desviacion_max":512"#);
        cargar(&ruta, "x").expect("desviacion 512 con avanza es válida");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn retorno_de_torreta_se_parsea_y_exige_tras_ticks() {
        let ruta = std::env::temp_dir().join("mvsr-retorno-torreta");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |retorno: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"torre","pos":[0,0],"torretas":[{{"offset":[0,0]{retorno},"ataque":{{"id":"laser","tipo":"instantaneo","alcance":1024,"cadencia":5,"danio":1,"colision":"todo"}}}}]}}]}}}}"#
                ),
            )
            .unwrap();
        };
        escribir(r#","retorno":{"tras_ticks":5}"#);
        let manifiesto = cargar(&ruta, "x").expect("retorno válido carga");
        let torre = manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some("torre"))
            .expect("la torre despliega");
        assert_eq!(torre.torretas[0].retorno, Some(5));
        escribir(r#","retorno":{}"#);
        let error = cargar(&ruta, "x").err().expect("retorno sin tras_ticks es error");
        assert!(error.to_string().contains("spawn"), "{error}");
        escribir("");
        let manifiesto = cargar(&ruta, "x").expect("sin retorno carga (apagado)");
        let torre = manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some("torre"))
            .expect("la torre despliega");
        assert_eq!(torre.torretas[0].retorno, None);
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn descanso_de_torreta_se_parsea_y_valida() {
        let ruta = std::env::temp_dir().join("mvsr-descanso-torreta");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |arco: &str, descanso: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"torre","pos":[0,0],"torretas":[{{"offset":[0,0]{arco}{descanso},"ataque":{{"id":"laser","tipo":"instantaneo","alcance":1024,"cadencia":5,"danio":1,"colision":"todo"}}}}]}}]}}}}"#
                ),
            )
            .unwrap();
        };
        escribir("", r#","descanso":{"velocidad":8}"#);
        let manifiesto = cargar(&ruta, "x").expect("descanso de giro carga");
        let torre = manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some("torre"))
            .expect("la torre despliega");
        assert_eq!(
            torre.torretas[0].descanso,
            Some(crate::mundo::DescansoDef {
                velocidad: 8,
                pausa_ticks: 0,
                apertura: None
            })
        );
        escribir(
            r#","arco":{"centro":0,"apertura":256}"#,
            r#","descanso":{"velocidad":-4,"pausa_ticks":3}"#,
        );
        let manifiesto = cargar(&ruta, "x").expect("descanso de barrido carga");
        let torre = manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some("torre"))
            .expect("la torre despliega");
        assert_eq!(
            torre.torretas[0].descanso,
            Some(crate::mundo::DescansoDef {
                velocidad: -4,
                pausa_ticks: 3,
                apertura: None
            })
        );
        escribir("", r#","descanso":{"velocidad":8,"pausa_ticks":2}"#);
        let error = cargar(&ruta, "x").err().expect("pausa sin barrido es error");
        assert!(error.to_string().contains("pausa_ticks"), "{error}");
        escribir(
            r#","arco":{"centro":0,"apertura":256}"#,
            r#","descanso":{"velocidad":-4,"pausa_ticks":3,"apertura":128}"#,
        );
        let manifiesto = cargar(&ruta, "x").expect("descanso con apertura propia carga");
        let torre = manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some("torre"))
            .expect("la torre despliega");
        assert_eq!(
            torre.torretas[0].descanso,
            Some(crate::mundo::DescansoDef {
                velocidad: -4,
                pausa_ticks: 3,
                apertura: Some(128)
            })
        );
        escribir(
            r#","arco":{"centro":0,"apertura":256}"#,
            r#","descanso":{"velocidad":-4,"apertura":512}"#,
        );
        let error = cargar(&ruta, "x")
            .err()
            .expect("apertura mayor que el arco de fuego es error");
        assert!(error.to_string().contains("no puede exceder"), "{error}");
        escribir("", r#","descanso":{"velocidad":8,"apertura":1}"#);
        let error = cargar(&ruta, "x")
            .err()
            .expect("apertura fuera de 2..=1024 es error");
        assert!(error.to_string().contains("descanso.apertura"), "{error}");
        escribir("", r#","descanso":{"velocidad":8,"apertura":1025}"#);
        assert!(cargar(&ruta, "x").is_err(), "apertura sobre 1024 es error");
        escribir(
            "",
            r#","descanso":{"velocidad":8,"pausa_ticks":2,"apertura":128}"#,
        );
        let manifiesto = cargar(&ruta, "x")
            .expect("arco completo con barrido parcial propio admite pausa");
        let torre = manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some("torre"))
            .expect("la torre despliega");
        assert_eq!(
            torre.torretas[0].descanso,
            Some(crate::mundo::DescansoDef {
                velocidad: 8,
                pausa_ticks: 2,
                apertura: Some(128)
            })
        );
        escribir("", r#","descanso":{"velocidad":8,"pausa_ticks":1,"apertura":1024}"#);
        let error = cargar(&ruta, "x")
            .err()
            .expect("pausa con barrido completo sigue siendo error");
        assert!(error.to_string().contains("pausa_ticks"), "{error}");
        escribir("", r#","descanso":{"velocidad":0}"#);
        let error = cargar(&ruta, "x").err().expect("velocidad cero es error");
        assert!(error.to_string().contains("descanso.velocidad"), "{error}");
        escribir("", r#","descanso":{"velocidad":1025}"#);
        assert!(cargar(&ruta, "x").is_err(), "velocidad sobre 1024 es error");
        escribir("", r#","descanso":{"velocidad":8,"otra":1}"#);
        assert!(cargar(&ruta, "x").is_err(), "campo desconocido es error");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn la_guarda_exige_var_declarada() {
        let ruta = std::env::temp_dir().join("mvsr-guarda-var");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{"entities":[{"id":"torre","pos":[0,0],"torretas":[{"offset":[0,0],"cuando":{"cond":"var","var":"no_existe","gte":1},"ataque":{"id":"laser","tipo":"instantaneo","alcance":1024,"cadencia":5,"danio":1,"colision":"todo"}}]}]}}"#,
        )
        .unwrap();
        let error = cargar(&ruta, "x").err().expect("var no declarada es error");
        assert!(error.to_string().contains("no_existe"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn un_ataque_de_proyectil_no_declara_danio_ni_colision() {
        let manifiesto = serde_json::json!({
            "spawn": {
                "entities": [{
                    "id": "arquero",
                    "torretas": [{
                        "offset": [0, 0],
                        "ataque": {
                            "id": "arco",
                            "tipo": "proyectil",
                            "alcance": 8192,
                            "cadencia": 10,
                            "proyectil": "flecha",
                            "danio": 99
                        }
                    }]
                }]
            }
        });
        let error = revisar_ataques_proyectil(&manifiesto, "lab").unwrap_err();
        assert!(
            error.to_string().contains("pertenece a la plantilla"),
            "el no-op se explica: {error}"
        );
    }

    #[test]
    fn el_cañon_inicia_en_el_centro_del_arco() {
        let torretas = armar_torretas(
            "lab",
            "tanque",
            vec![TorretaJson {
                offset: [0, 0],
                giro: 0,
                arco: Some(ArcoJson { centro: 1280, apertura: 512 }),
                canon: 0,
                ataque: None,
                objetivo: None,
                cuando: None,
                auto: true,
                retorno: None,
                descanso: None,
                predecir: false,
            }],
            &plantillas(&["piedra"]),
            &spawn_names(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
        )
        .unwrap();
        // 1280 % 1024 = 256: el centro se normaliza y el cañón no
        // adivina nada (el estado inicial queda explícito).
        assert_eq!(torretas[0].rumbo, 256);
        assert_eq!(torretas[0].arco, Some((256, 512)));
    }

    #[test]
    fn el_faro_rechaza_predecir_fuera_de_ataque_proyectil() {
        let base = || TorretaJson {
            offset: [0, 0],
            giro: 0,
            arco: None,
            canon: 0,
            ataque: None,
            objetivo: None,
            cuando: None,
            auto: true,
            predecir: true,
            retorno: None,
            descanso: None,
        };
        let mut sin_ataque = base();
        sin_ataque.ataque = None;
        let error = armar_torretas(
            "lab",
            "tanque",
            vec![sin_ataque],
            &plantillas(&["piedra"]),
            &spawn_names(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("predecir"), "{error}");

        let instantaneo: crate::mundo::AtaqueDef = serde_json::from_value(serde_json::json!({
            "id": "puno",
            "tipo": "instantaneo",
            "alcance": 1024,
            "cadencia": 5,
            "danio": 1,
            "colision": "todo"
        }))
        .unwrap();
        let mut con_instantaneo = base();
        con_instantaneo.ataque = Some(instantaneo.clone());
        let error = armar_torretas(
            "lab",
            "tanque",
            vec![con_instantaneo],
            &plantillas(&["piedra"]),
            &spawn_names(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("predecir"), "{error}");

        let mut instantaneo_sin_flag = base();
        instantaneo_sin_flag.predecir = false;
        instantaneo_sin_flag.ataque = Some(instantaneo);
        armar_torretas(
            "lab",
            "tanque",
            vec![instantaneo_sin_flag],
            &plantillas(&["piedra"]),
            &spawn_names(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
        )
        .expect("false conserva válido el ataque instantáneo");

        let proyectil: crate::mundo::AtaqueDef = serde_json::from_value(serde_json::json!({
            "id": "tiro",
            "tipo": "proyectil",
            "alcance": 1024,
            "cadencia": 5,
            "proyectil": "piedra"
        }))
        .unwrap();
        let mut con_proyectil = base();
        con_proyectil.ataque = Some(proyectil);
        let torretas = armar_torretas(
            "lab",
            "tanque",
            vec![con_proyectil],
            &plantillas(&["piedra"]),
            &spawn_names(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
        )
        .unwrap();
        assert!(torretas[0].predecir, "el flag viaja a la torreta armada");
    }

    #[test]
    fn el_faro_rechaza_def_dura_invalida() {
        let casos = [
            ("giro", TorretaJson { offset: [0, 0], giro: 2000, arco: None, canon: 0, ataque: None, objetivo: None, cuando: None, auto: true, retorno: None, descanso: None , predecir: false }),
            (
                "apertura",
                TorretaJson {
                    offset: [0, 0],
                    giro: 0,
                    arco: Some(ArcoJson { centro: 0, apertura: -1 }),
                    canon: 0,
                    ataque: None,
                    objetivo: None,
                    cuando: None,
                    auto: true,
                    retorno: None,
                    descanso: None,
                    predecir: false,
                },
            ),
            ("canon", TorretaJson { offset: [0, 0], giro: 0, arco: None, canon: -8, ataque: None, objetivo: None, cuando: None, auto: true, retorno: None, descanso: None , predecir: false }),
            (
                "plantilla",
                TorretaJson {
                    offset: [0, 0],
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "no_hay".into(),
                        tipo: crate::mundo::TipoAtaque::Proyectil,
                        alcance: 1024,
                        cadencia: 5,
                        danio: 0,
                        canal: None,
                        colision: crate::mundo::Colision::Todo,
                        proyectil: Some("no_hay".into()),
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
                    cuando: None,
                    auto: true,
                    retorno: None,
                    descanso: None,
                    predecir: false,
                },
            ),
        ];
        for (qué, json) in casos {
            assert!(
                armar_torretas("lab", "tanque", vec![json], &plantillas(&["piedra"]), &spawn_names(), &HashSet::new(), &HashSet::new(), &HashSet::new()).is_err(),
                "el faro debe rechazar {qué}"
            );
        }
    }

    #[test]
    fn el_faro_rechaza_vars_invalidas() {
        let casos = [
            ("min > max", HashMap::from([("cred".to_string(), VarDefJson { cuenta_regresiva: false, al_cero_entidad: None, init: None, min: Some(10), max: Some(5) })])),
            ("init bajo el mínimo", HashMap::from([("cred".to_string(), VarDefJson { cuenta_regresiva: false, al_cero_entidad: None, init: Some(0), min: Some(5), max: None })])),
            ("init sobre el máximo", HashMap::from([("cred".to_string(), VarDefJson { cuenta_regresiva: false, al_cero_entidad: None, init: Some(100), min: None, max: Some(50) })])),
        ];
        for (qué, jsons) in casos {
            assert!(armar_vars("lab", "`vars`", Some(jsons)).is_err(), "el faro debe rechazar {qué}");
        }
    }

    #[test]
    fn el_faro_acepta_al_cero_sin_cuenta_regresiva_pero_exige_piso_y_entidad() {
        use crate::mundo::AlCeroEntidad;
        let json = |contexto: &str, min: Option<i64>| {
            armar_vars(
                "lab",
                contexto,
                Some(HashMap::from([(
                    "obra".to_string(),
                    VarDefJson {
                        init: Some(3),
                        min,
                        max: None,
                        cuenta_regresiva: false,
                        al_cero_entidad: Some(AlCeroEntidad::Convertir { def: "x".into() }),
                    },
                )])),
            )
        };
        assert!(json("vars de spawn 'obra'", Some(0)).is_ok(), "sin cuenta regresiva vale");
        assert!(json("vars de spawn 'obra'", None).is_err(), "exige min");
        assert!(json("vars globales", Some(0)).is_err(), "solo vars de entidad");
    }

    #[test]
    fn el_faro_rechaza_spawns_invalidos_en_cron() {
        let spawn_names = ["jugador", "ogro", "jabali"]
            .iter()
            .map(|s| (*s).to_string())
            .collect::<HashSet<String>>();
        let vars = HashSet::new();
        let mundo = Mundo::nuevo(1);
        let casos = [
            (
                "def desconocida",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "mob": "fantasma", "at": [1, 1] }
                    ]}]
                }),
            ),
            (
                "sin at",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "mob": "ogro" }
                    ]}]
                }),
            ),
            (
                "ancla como at",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "mob": "ogro", "at": {"marker": "A"} }
                    ]}]
                }),
            ),
            (
                "item",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "item": "piedra", "at": [1, 1] }
                    ]}]
                }),
            ),
            (
                "cada_ticks y tick a la vez",
                serde_json::json!({
                    "cron": [{ "cada_ticks": 2, "tick": 10, "hacer": [
                        { "action": "add_var", "var": "hechas", "value": 1 }
                    ]}]
                }),
            ),
            (
                "sin cadencia",
                serde_json::json!({
                    "cron": [{ "hacer": [
                        { "action": "add_var", "var": "hechas", "value": 1 }
                    ]}]
                }),
            ),
            (
                "where",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "mob": "ogro", "where": "edge", "at": [1, 1] }
                    ]}]
                }),
            ),
            (
                "area",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "mob": "ogro", "area": {"zona": "x"}, "at": [1, 1] }
                    ]}]
                }),
            ),
            (
                "count",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "mob": "ogro", "count": 2, "at": [1, 1] }
                    ]}]
                }),
            ),
            (
                "order distinto de sweep",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "mob": "ogro", "order": "random", "at": [1, 1] }
                    ]}]
                }),
            ),
            (
                "route",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "mob": "ogro", "route": [], "at": [1, 1] }
                    ]}]
                }),
            ),
            (
                "sin mob",
                serde_json::json!({
                    "cron": [{ "tick": 10, "hacer": [
                        { "action": "spawn_entity", "at": [1, 1] }
                    ]}]
                }),
            ),
        ];
        for (qué, valor) in casos {
            assert!(
                armar_cron("lab", &valor, &vars, &mundo, &spawn_names).is_err(),
                "la validación debe rechazar {qué}"
            );
        }
        let valor = serde_json::json!({
            "cron": [{ "tick": 10, "hacer": [
                { "action": "spawn_entity", "mob": "ogro", "at": [1, 1] },
                { "action": "spawn_entity", "mob": "jabali", "at": [2, 1] }
            ]}]
        });
        let cron = armar_cron("lab", &valor, &vars, &mundo, &spawn_names)
            .expect("el caso feliz compila");
        assert_eq!(cron.len(), 1);
        assert_eq!(cron[0].cadencia, CadenciaCron::Tick(10));
        assert_eq!(cron[0].acciones.len(), 2);
    }

    #[test]
    fn el_faro_rechaza_la_clave_oleadas() {
        let raiz = std::env::temp_dir().join(format!("mvsr_m101_oleadas_{}", std::process::id()));
        let casa = raiz.join("labs/lab_oleadas_viejo");
        std::fs::create_dir_all(&casa).expect("crea contenido temporal");
        std::fs::write(
            casa.join("manifest.json"),
            r#"{"id":"lab_oleadas_viejo","engine":"mvsr","oleadas":[]}"#,
        )
        .expect("escribe manifiesto");
        let error = cargar_manifiesto_id(&raiz, "lab_oleadas_viejo", None)
            .err()
            .expect("la clave muerta se rechaza");
        assert!(
            error.to_string().contains("oleadas"),
            "el error debe nombrar la clave muerta: {error}"
        );
        std::fs::remove_dir_all(raiz).ok();
    }

    #[test]
    fn el_faro_valida_los_pesos_de_vida_del_utility() {
        let raiz = std::env::temp_dir().join(format!(
            "mvsr_m102_vida_{}",
            std::process::id()
        ));
        let casa = raiz.join("labs/lab_vida_sola");
        std::fs::create_dir_all(&casa).expect("crea contenido temporal");
        let manifiesto = |pesos: &str| {
            format!(
                r#"{{"id":"lab_vida_sola","engine":"mvsr","name":"Lab vida","version":"0.1.0","description":"d","spawn":{{"entities":[{{"id":"agente","pos":[1024,1024],"utilidad":{{"pesos":{pesos}}}}}]}}}}"#
            )
        };
        std::fs::write(casa.join("manifest.json"), manifiesto(r#"{"vida":1}"#))
            .expect("escribe manifiesto");
        cargar(&raiz, "lab_vida_sola").expect("vida sola es un peso válido");
        std::fs::write(
            casa.join("manifest.json"),
            manifiesto(r#"{"urgencia":1}"#),
        )
        .expect("escribe manifiesto");
        cargar(&raiz, "lab_vida_sola").expect("urgencia sola es un peso válido");
        std::fs::write(
            casa.join("manifest.json"),
            manifiesto(r#"{"dano":1,"vida":5000}"#),
        )
        .expect("escribe manifiesto");
        let error = cargar(&raiz, "lab_vida_sola")
            .err()
            .expect("vida fuera de rango");
        assert!(
            format!("{error:#}").contains("fuera de -100..=100"),
            "{error:#}"
        );
        std::fs::write(
            casa.join("manifest.json"),
            manifiesto(r#"{"urgencia":-101}"#),
        )
        .expect("escribe manifiesto");
        let error = cargar(&raiz, "lab_vida_sola")
            .err()
            .expect("urgencia fuera de rango");
        assert!(
            format!("{error:#}").contains("fuera de -100..=100"),
            "{error:#}"
        );
        std::fs::remove_dir_all(raiz).ok();
    }

    #[test]
    fn el_faro_rechaza_objetivo_invalido() {
        let casos = [
            (
                "cercano sin en",
                Objetivo::Cercano { cercano: true, en: vec![], radio: None, memoria: None , radio_sin_los: Vec::new(),},
            ),
            (
                "cercano falso",
                Objetivo::Cercano { cercano: false, en: vec!["ogro".into()], radio: None, memoria: None , radio_sin_los: Vec::new(),},
            ),
            (
                "en con spawn desconocido",
                Objetivo::Cercano { cercano: true, en: vec!["fantasma".into()], radio: None, memoria: None , radio_sin_los: Vec::new(),},
            ),
            ("fijo desconocido", Objetivo::Fijo("fantasma".into())),
        ];
        for (qué, objetivo) in casos {
            assert!(
                validar_objetivo("lab", "`objetivo`", &objetivo, &spawn_names(), &HashSet::new()).is_err(),
                "el faro debe rechazar {qué}"
            );
        }
        // …y el selector válido pasa.
        assert!(validar_objetivo(
            "lab",
            "`objetivo`",
            &Objetivo::Cercano { cercano: true, en: vec!["ogro".into()], radio: None, memoria: None , radio_sin_los: Vec::new(),},
            &spawn_names(),
            &HashSet::new(),
        )
        .is_ok());
    }

    #[test]
    fn cargar_desde_memoria_coincide_con_disco() {
        let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
        asegurar_mapas();
        let casa = raiz.join("labs/lab_td_mvsr");
        let texto = std::fs::read_to_string(casa.join("manifest.json")).unwrap();
        let mapa = std::fs::read(casa.join("maps/arena.map.bin")).unwrap();
        let memoria = cargar_desde_memoria("lab_td_mvsr", &texto, Some(&mapa))
            .expect("carga desde memoria");
        let disco = cargar(&raiz, "lab_td_mvsr").expect("carga desde disco");
        assert!(memoria.dir.as_os_str().is_empty(), "sin base de filesystem");
        assert_eq!(
            crate::agencia::digest(&memoria.mundo),
            crate::agencia::digest(&disco.mundo),
            "mismo mundo que cargar desde disco"
        );
        let error = cargar_desde_memoria("lab_td_mvsr", &texto, None)
            .err()
            .expect("el mapa declarado exige bytes embebidos");
        assert!(format!("{error:#}").contains("bytes del .map.bin"), "{error:#}");
    }

    #[test]
    fn el_td_declara_fin_y_evento_fin_ruta() {
        let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
        asegurar_mapas();
        let manifiesto = cargar(&raiz, "lab_td_mvsr").expect("carga el TD");
        let fin = manifiesto.fin.expect("el TD declara fin");
        match fin.derrota.expect("derrota").cuando {
            Condition::Var {
                var, gte, lte, ..
            } => {
                assert_eq!(var, "filtraciones");
                assert_eq!((gte, lte), (Some(1), Some(1)));
            }
            otra => panic!("la derrota del TD no es una var: {otra:?}"),
        }
        match fin.victoria.expect("victoria").cuando {
            Condition::Var {
                var, gte, lte, ..
            } => {
                assert_eq!(var, "oleadas_hechas");
                assert_eq!((gte, lte), (Some(8), Some(8)));
            }
            otra => panic!("la victoria del TD no es una var: {otra:?}"),
        }
        let regla = manifiesto
            .mundo
            .eventos
            .first()
            .expect("el TD declara un evento");
        assert_eq!(regla.cuando, Evento::FinRuta);
        assert!(matches!(
            regla.acciones.first(),
            Some(AccionEvento::AddVar { var, .. }) if var == "filtraciones"
        ));
    }

    #[test]
    fn el_td_publica_derrota_cuando_un_coso_llega_al_cristal() {
        let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
        asegurar_mapas();
        let mut manifiesto = cargar(&raiz, "lab_td_mvsr").expect("carga el TD");
        let reglas = manifiesto.fin.clone().expect("el TD declara fin");
        for _ in 0..800 {
            manifiesto.mundo.paso(&[]);
        }
        assert_eq!(manifiesto.mundo.vars().get("filtraciones"), Some(&1));
        let estado = manifiesto.mundo.fin_declarado(&reglas).expect("hay fin");
        assert!(!estado.victoria);
        assert_eq!(estado.mensaje, "Un coso llegó al cristal.");
    }

    #[test]
    fn fin_rechaza_una_condicion_que_mvsr_no_evalua() {
        let ruta = std::env::temp_dir().join("mvsr-fin-capability-invalida");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{"entities":[]},"fin":{"derrota":{"cuando":{"cond":"flag","flag":"x"},"mensaje":"x"}}}"#,
        )
        .unwrap();
        let error = cargar(&ruta, "x")
            .err()
            .expect("una capability no evaluada es error duro");
        assert!(
            error.to_string().contains("solo evalúa var/all/any/not"),
            "{error}"
        );
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn contents_del_spawn_llega_a_la_bolsa_principal() {
        let ruta = std::env::temp_dir().join("mvsr-containers-ok");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{
                "id":"x","engine":"mvsr","version":"0","name":"x","description":"x",
                "items":{"pocion":{"name":"Poción"}},
                "spawn":{"entities":[
                    {"id":"cofre","pos":[0,0],"contents":{"pocion":2}}
                ]}
            }"#,
        )
        .unwrap();
        let manifiesto = cargar(&ruta, "x").expect("carga contents declarados");
        let cofre = manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some("cofre"))
            .expect("el cofre existe");
        assert_eq!(
            cofre
                .contenedores
                .get("principal")
                .and_then(|bolsa| bolsa.get("pocion")),
            Some(&2)
        );
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn un_count_con_mob_fantasma_es_error_duro() {
        let ruta = std::env::temp_dir().join("mvsr-count-malo");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{
                "id":"x","engine":"mvsr","version":"0","name":"x","description":"x",
                "vars":{"creditos":{"init":0}},
                "cron":[{"cada_ticks":10,
                    "cuando":{"cond":"count","mob":"fantasma","gte":1},
                    "hacer":[{"action":"add_var","var":"creditos","value":1}]}],
                "spawn":{"entities":[]}
            }"#,
        )
        .unwrap();
        let error = cargar(&ruta, "x").err().expect("mob fantasma es error");
        assert!(error.to_string().contains("fantasma"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn un_count_con_bando_fantasma_es_error_duro() {
        // La clave serde canónica es `faction` (vocabulario); el
        // alias `bando` debe llegar al mismo campo o el filtro se
        // pierde en silencio.
        let ruta = std::env::temp_dir().join("mvsr-count-bando-malo");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{
                "id":"x","engine":"mvsr","version":"0","name":"x","description":"x",
                "vars":{"creditos":{"init":0}},
                "cron":[{"cada_ticks":10,
                    "cuando":{"cond":"count","bando":"fantasmas","gte":1},
                    "hacer":[{"action":"add_var","var":"creditos","value":1}]}],
                "spawn":{"entities":[]}
            }"#,
        )
        .unwrap();
        let error = cargar(&ruta, "x").err().expect("bando fantasma es error");
        assert!(error.to_string().contains("fantasmas"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn contents_con_item_fantasma_es_error_duro() {
        let ruta = std::env::temp_dir().join("mvsr-containers-malo");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{
                "id":"x","engine":"mvsr","version":"0","name":"x","description":"x",
                "spawn":{"entities":[
                    {"id":"cofre","pos":[0,0],"contents":{"fantasma":1}}
                ]}
            }"#,
        )
        .unwrap();
        let error = cargar(&ruta, "x").err().expect("item fantasma es error");
        assert!(error.to_string().contains("fantasma"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn el_faro_valida_los_efectos_de_terreno() {
        let ruta = std::env::temp_dir().join(format!(
            "mvsr-efecto-terreno-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(casa.join("maps")).unwrap();
        std::fs::write(casa.join("maps/x.map"), ".\n").unwrap();
        let base: serde_json::Value = serde_json::from_str(
            r#"{
                "id": "x", "engine": "mvsr", "version": "0", "name": "x",
                "description": "x", "mapa": "maps/x.map",
                "tiles": { "prado": { "efecto": { "vel_max": 512 } } },
                "tile_ids": { ".": "prado" },
                "spawn": { "entities": [] }
            }"#,
        )
        .unwrap();
        std::fs::write(casa.join("manifest.json"), base.to_string()).unwrap();
        mapa_mvsr::compilar_directorio(&ruta).expect("compila el mapa base");
        let cargar_mutado = |valor: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), valor.to_string()).unwrap();
            cargar(&ruta, "x")
        };
        let manifiesto = cargar_mutado(&base).expect("el efecto válido carga");
        let efecto = manifiesto
            .mundo
            .tile_def(1)
            .and_then(|tile| tile.efecto.as_ref())
            .expect("el efecto se conserva");
        assert_eq!(efecto.vel_max, 512);
        assert_eq!(efecto.agilidad, 1024);
        assert_eq!(efecto.fric, 1024);
        let tile = manifiesto.mundo.tile_def(1).expect("tile");
        assert_eq!(
            tile.efecto_mods,
            vec![crate::item::Modificador {
                stat: crate::item::Stat::VelMax,
                op: crate::item::Op::Mult,
                valor: 512,
            }],
            "el efecto se compila a `Modificador`"
        );

        let mut malo = base.clone();
        malo["tiles"]["prado"]["efecto"]["vel_max"] = serde_json::json!(3000);
        let error = cargar_mutado(&malo).err().expect("multiplicador fuera de rango");
        assert!(format!("{error:#}").contains("0..=2048"), "{error:#}");

        let mut malo = base.clone();
        malo["tiles"]["prado"]["efecto"] = serde_json::json!({});
        let error = cargar_mutado(&malo).err().expect("efecto vacío");
        assert!(format!("{error:#}").contains("todo neutro"), "{error:#}");

        let mut malo = base.clone();
        malo["tiles"]["prado"]["efecto"] = serde_json::json!({ "vel_max": 1024 });
        let error = cargar_mutado(&malo).err().expect("efecto neutro");
        assert!(format!("{error:#}").contains("todo neutro"), "{error:#}");

        let mut malo = base.clone();
        malo["tiles"]["prado"]["efecto"] = serde_json::json!({ "friz": 512 });
        let error = cargar_mutado(&malo).err().expect("clave desconocida");
        assert!(format!("{error:#}").contains("friz"), "{error:#}");

        let mut malo = base.clone();
        malo["tiles"]["prado"]["efecto"] = serde_json::json!(null);
        let error = cargar_mutado(&malo).err().expect("efecto null");
        assert!(
            format!("{error:#}").contains("null no es válido"),
            "{error:#}"
        );
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn el_faro_rechaza_fsm_invalidas() {
        // FSM v1: triggers cerrados y defs conocidas, o error
        // duro — nunca un campo que el motor ignora en silencio.
        let ruta = std::env::temp_dir().join(format!("mvsr-fsm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(casa.join("maps")).unwrap();
        std::fs::write(casa.join("maps/x.map"), ".\n").unwrap();
        let base: serde_json::Value = serde_json::from_str(
            r#"{
                "id": "x", "engine": "mvsr", "version": "0", "name": "x",
                "description": "x", "mapa": "maps/x.map",
                "dominios": ["tierra", "agua"],
                "tiles": { "prado": { "dominios": ["tierra"] } },
                "tile_ids": { ".": "prado" },
                "plantillas": [
                    { "id": "a", "pos": [0, 0] },
                    { "id": "b", "pos": [0, 0] }
                ],
                "spawn": { "entities": [ { "id": "uno", "pos": [512, 512] } ] }
            }"#,
        )
        .unwrap();
        std::fs::write(casa.join("manifest.json"), base.to_string()).unwrap();
        mapa_mvsr::compilar_directorio(&ruta).expect("compila el mapa base");
        let cargar_mutado = |valor: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), valor.to_string()).unwrap();
            cargar(&ruta, "x")
        };
        // Válida: evento entre defs conocidas carga y arma la FSM.
        let mut bueno = base.clone();
        bueno["plantillas"][0]["fsm"] = serde_json::json!({
            "transiciones": [
                { "cuando": { "evento": true }, "a": "b" },
                { "cuando": { "timer": 5 }, "a": "b" },
                { "cuando": { "dominio": "agua" }, "a": "b" }
            ]
        });
        let _manifiesto = cargar_mutado(&bueno).expect("la FSM válida carga");
        // evento: false no existe como trigger.
        let mut malo = bueno.clone();
        malo["plantillas"][0]["fsm"]["transiciones"][0]["cuando"] =
            serde_json::json!({ "evento": false });
        let error = cargar_mutado(&malo).err().expect("evento false es error");
        assert!(format!("{error:#}").contains("evento: false"), "{error:#}");
        // Def destino desconocida.
        let mut malo = bueno.clone();
        malo["plantillas"][0]["fsm"]["transiciones"][0]["a"] =
            serde_json::json!("fantasma");
        let error = cargar_mutado(&malo).err().expect("def desconocida es error");
        assert!(format!("{error:#}").contains("fantasma"), "{error:#}");
        // Dominio desconocido.
        let mut malo = bueno.clone();
        malo["plantillas"][0]["fsm"]["transiciones"][2]["cuando"] =
            serde_json::json!({ "dominio": "lava" });
        let error = cargar_mutado(&malo).err().expect("dominio desconocido es error");
        assert!(format!("{error:#}").contains("lava"), "{error:#}");
        // Timer 0 no vence nunca: error, no silencio.
        let mut malo = bueno.clone();
        malo["plantillas"][0]["fsm"]["transiciones"][1]["cuando"] =
            serde_json::json!({ "timer": 0 });
        let error = cargar_mutado(&malo).err().expect("timer 0 es error");
        assert!(format!("{error:#}").contains("timer"), "{error:#}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn el_faro_valida_las_ofertas_de_celda() {
        let ruta = std::env::temp_dir().join(format!(
            "mvsr-ofertas-celda-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let base: serde_json::Value = serde_json::from_str(
            r##"{
                "id": "x", "engine": "mvsr", "version": "0", "name": "x",
                "description": "x",
                "tiles": {
                    "prado": { "ofertas": [
                        { "id": "construir_muro", "label": "Construir",
                          "consume": { "madera": 1 },
                          "accion": { "action": "set_tile", "tile": "muro" } }
                    ] },
                    "arbol": {
                        "casilla": { "vars": { "vida": { "init": 1 } } },
                        "ofertas": [
                            { "id": "talar", "label": "Talar",
                              "requiere": { "cond": "has_item", "item": "hacha" },
                              "accion": { "action": "var_celda", "var": "vida", "add": -1 } }
                        ]
                    },
                    "muro": { "blocks": true }
                },
                "tile_ids": { ".": "prado", "T": "arbol", "#": "muro" },
                "items": { "hacha": { "name": "Hacha" }, "madera": { "name": "Madera" } },
                "vars": { "energia": { "init": 1 } },
                "spawn": { "entities": [] }
            }"##,
        )
        .unwrap();
        std::fs::write(casa.join("manifest.json"), base.to_string()).unwrap();
        let cargar_mutado = |valor: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), valor.to_string()).unwrap();
            cargar(&ruta, "x")
        };
        let manifiesto = cargar_mutado(&base).expect("las ofertas válidas cargan");
        let prado = manifiesto.mundo.tile_id("prado").expect("prado");
        let ofertas = &manifiesto.mundo.tile_def(prado).expect("prado").ofertas;
        assert_eq!(ofertas[0].id, "construir_muro");
        assert_eq!(ofertas[0].consume.get("madera"), Some(&1));

        let mut malo = base.clone();
        malo["tiles"]["arbol"]["ofertas"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": "talar", "label": "Otra",
                "accion": { "action": "set_tile", "tile": "muro" }
            }));
        let error = cargar_mutado(&malo).err().expect("id repetido");
        assert!(format!("{error:#}").contains("repetido"), "{error:#}");

        let mut malo = base.clone();
        malo["tiles"]["arbol"]["ofertas"][0]["requiere"] =
            serde_json::json!({ "cond": "has_item", "item": "pico" });
        let error = cargar_mutado(&malo).err().expect("ítem inexistente");
        assert!(format!("{error:#}").contains("pico"), "{error:#}");

        let mut malo = base.clone();
        malo["tiles"]["arbol"]["ofertas"][0]["requiere"] =
            serde_json::json!({ "cond": "flag", "flag": "x" });
        let error = cargar_mutado(&malo).err().expect("condición no soportada");
        assert!(format!("{error:#}").contains("no soportada"), "{error:#}");

        let mut malo = base.clone();
        malo["tiles"]["arbol"]["ofertas"][0]["accion"]["var"] =
            serde_json::json!("no_existe");
        let error = cargar_mutado(&malo).err().expect("var no declarada por el tile");
        assert!(format!("{error:#}").contains("no está declarada"), "{error:#}");

        let mut malo = base.clone();
        malo["tiles"]["prado"]["ofertas"][0]["accion"]["tile"] =
            serde_json::json!("fantasma");
        let error = cargar_mutado(&malo).err().expect("tile destino inexistente");
        assert!(format!("{error:#}").contains("fantasma"), "{error:#}");

        let mut malo = base.clone();
        malo["tiles"]["prado"]["ofertas"][0]["consume"] =
            serde_json::json!({ "madera": 0 });
        let error = cargar_mutado(&malo).err().expect("consume cero");
        assert!(format!("{error:#}").contains(">= 1"), "{error:#}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn acciones_de_celda_compilan_y_las_invalidas_son_error_duro() {
        let ruta = std::env::temp_dir().join(format!(
            "mvsr-acciones-celda-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(casa.join("maps")).unwrap();
        std::fs::write(casa.join("maps/x.map"), "T.\n..\n").unwrap();
        let base: serde_json::Value = serde_json::from_str(
            r##"{
                "id": "x", "engine": "mvsr", "version": "0", "name": "x",
                "description": "x", "mapa": "maps/x.map",
                "tiles": {
                    "arbol": { "blocks": true, "casilla": {
                        "vars": { "vida": { "init": 2, "min": 0 } },
                        "al_cero": { "var": "vida", "tile": "tocon" }
                    } },
                    "prado": {},
                    "tocon": {}
                },
                "tile_ids": { "T": "arbol", ".": "prado", "'": "tocon" },
                "spawn": { "entities": [] },
                "cron": [
                    { "cada_ticks": 2, "hacer": [
                        { "action": "var_celda", "x": 0, "y": 0, "var": "vida", "add": -1 }
                    ] },
                    { "cada_ticks": 3, "hacer": [
                        { "action": "set_tile", "si_tile": "tocon", "tile": "arbol" }
                    ] },
                    { "cada_ticks": 4, "hacer": [
                        { "action": "set_tile", "x": 1, "y": 1, "tile": "tocon" }
                    ] }
                ],
                "eventos": [
                    { "cuando": { "evento": "muerte" }, "hacer": [
                        { "action": "var_celda", "x": 0, "y": 0, "var": "vida", "set": 0 }
                    ] }
                ]
            }"##,
        )
        .unwrap();
        std::fs::write(casa.join("manifest.json"), base.to_string()).unwrap();
        mapa_mvsr::compilar_directorio(&ruta).expect("compila el mapa base");
        let cargar_mutado = |valor: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), valor.to_string()).unwrap();
            cargar(&ruta, "x")
        };
        let manifiesto = cargar_mutado(&base).expect("las acciones de celda cargan");
        let tocon = manifiesto.mundo.tile_id("tocon").expect("tocón");
        let arbol = manifiesto.mundo.tile_id("arbol").expect("árbol");
        assert!(matches!(
            &manifiesto.mundo.cron()[0].acciones[0],
            CronAccion::Celda(AccionCelda::VarCelda { op: VarOp::Add, valor: -1, .. })
        ));
        match &manifiesto.mundo.cron()[1].acciones[0] {
            CronAccion::Celda(AccionCelda::SetTiles { si_tile, tile, .. }) => {
                assert_eq!((*si_tile, *tile), (tocon, arbol));
            }
            otra => panic!("el barrido no compiló: {otra:?}"),
        }
        match &manifiesto.mundo.cron()[2].acciones[0] {
            CronAccion::Celda(AccionCelda::SetTile { x, y, tile, .. }) => {
                assert_eq!((*x, *y, *tile), (1, 1, tocon));
            }
            otra => panic!("el set_tile de una celda no compiló: {otra:?}"),
        }
        match &manifiesto.mundo.eventos[0].acciones[0] {
            AccionEvento::Celda(AccionCelda::VarCelda { op: VarOp::Set, valor: 0, .. }) => {}
            otra => panic!("la acción de evento no compiló: {otra:?}"),
        }

        let mut malo = base.clone();
        malo["cron"][1]["hacer"][0]["tile"] = serde_json::json!("fantasma");
        let error = cargar_mutado(&malo).err().expect("tile inexistente");
        assert!(error.to_string().contains("fantasma"), "{error}");

        let mut malo = base.clone();
        malo["cron"][2]["hacer"][0]["x"] = serde_json::json!(99);
        let error = cargar_mutado(&malo).err().expect("celda fuera del mapa");
        assert!(error.to_string().contains("fuera del mapa"), "{error}");

        let mut con_entrada = base.clone();
        con_entrada["cron"][0]["hacer"][0]["entrada"] = serde_json::json!(0);
        let manifiesto = cargar_mutado(&con_entrada).expect("entrada 0 carga");
        assert!(matches!(
            &manifiesto.mundo.cron()[0].acciones[0],
            CronAccion::Celda(AccionCelda::VarCelda { entrada: Some(0), .. })
        ));

        let mut malo = base.clone();
        malo["cron"][0]["hacer"][0]["entrada"] = serde_json::json!(1);
        let error = cargar_mutado(&malo).err().expect("entrada fuera de la pila");
        assert!(format!("{error:#}").contains("fuera de la pila"), "{error:#}");

        let mut malo = base.clone();
        malo["cron"][0]["hacer"][0]["var"] = serde_json::json!("fantasma");
        let error = cargar_mutado(&malo).err().expect("var no declarada");
        assert!(error.to_string().contains("ninguna casilla"), "{error}");

        let mut malo = base.clone();
        malo["cron"][0]["hacer"][0]["set"] = serde_json::json!(1);
        let error = cargar_mutado(&malo).err().expect("set y add juntos");
        assert!(error.to_string().contains("exactamente uno"), "{error}");

        let mut malo = base.clone();
        malo["cron"][2]["hacer"][0]["si_tile"] = serde_json::json!("tocon");
        let error = cargar_mutado(&malo).err().expect("celda y barrido juntos");
        assert!(error.to_string().contains("no ambos"), "{error}");

        let mut malo = base.clone();
        malo["cron"][1]["hacer"][0]
            .as_object_mut()
            .unwrap()
            .remove("si_tile");
        let error = cargar_mutado(&malo).err().expect("barrido sin filtro");
        assert!(error.to_string().contains("no ambos"), "{error}");

        let mut malo = base.clone();
        malo["tile_ids"]["T"] = serde_json::json!("fantasma");
        let error = cargar_mutado(&malo).err().expect("tile_ids huérfano");
        assert!(error.to_string().contains("fantasma"), "{error}");

        let mut malo = base.clone();
        malo["tile_ids"] = serde_json::json!({ "xx": "arbol" });
        let error = cargar_mutado(&malo).err().expect("clave multi-carácter");
        assert!(error.to_string().contains("un carácter"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn evento_fin_ruta_exige_var_declarada() {
        let ruta = std::env::temp_dir().join("mvsr-evento-invalido");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{"entities":[]},"eventos":[{"cuando":{"evento":"fin_ruta"},"hacer":[{"action":"add_var","var":"no_declarada","value":1}]}]}"#,
        )
        .unwrap();
        let error = cargar(&ruta, "x").err().expect("var inexistente es error duro");
        assert!(error.to_string().contains("no_declarada"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }
    #[test]
    fn el_td_carga_sus_engendrables() {
        let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
        asegurar_mapas();
        let manifiesto = cargar(&raiz, "lab_td_mvsr").expect("carga el TD");
        assert!(manifiesto.dir.ends_with("labs/lab_td_mvsr"));
        let jugador = manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == manifiesto.jugador.expect("hay jugador"))
            .expect("el jugador vive");
        let torre = jugador
            .engendrables
            .iter()
            .find(|obra| obra.def == "torre")
            .expect("la torre es engendrable");
        assert_eq!(torre.costo, 30);
        assert_eq!(torre.var, "creditos");
    }

    #[test]
    fn catalogo_de_tiles_carga_ids_y_defs() {
        let ruta = std::env::temp_dir().join("mvsr-tiles-catalogo");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(casa.join("maps")).unwrap();
        std::fs::write(casa.join("maps/x.map"), "#.T\n...\n").unwrap();
        let manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "mapa": "maps/x.map",
            "tiles": {
                "piso": { "blocks": false },
                "pared": { "blocks": true },
                "arbol": { "blocks": true }
            },
            "tile_ids": { "#": "pared", ".": "piso", "T": "arbol" },
            "spawn": { "entities": [] }
        });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        mapa_mvsr::compilar_directorio(&ruta).unwrap();
        let mundo = cargar(&ruta, "x").unwrap().mundo;
        assert_eq!(mundo.tiles().len(), 3);
        assert_eq!(
            mundo.tile_def(1).map(|def| def.id.as_str()),
            Some("arbol")
        );
        assert!(mundo.tile_def(2).is_some_and(|def| def.blocks));
        let mapa = mundo.mapa().unwrap();
        assert_eq!(mapa.tile_id(0, 0, 0), Some(2));
        assert_eq!(mapa.tile_id(1, 0, 0), Some(3));
        assert_eq!(mapa.tile_id(2, 0, 0), Some(1));
        assert!(mapa.es_solida(0, 0));
        assert!(!mapa.es_solida(1, 0));
        assert!(mapa.es_solida(2, 0));
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn oferta_con_entrada_exige_mapa_y_pila() {
        let ruta = std::env::temp_dir().join(format!(
            "mvsr-oferta-entrada-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(casa.join("maps")).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "jugador": "jugador",
            "tiles": {
                "piso": {
                    "casilla": { "vars": { "vida": { "init": 1 } } },
                    "ofertas": [{
                        "id": "tocar", "label": "Tocar",
                        "accion": { "action": "var_celda", "var": "vida", "add": -1, "entrada": 0 }
                    }]
                }
            },
            "tile_ids": { ".": "piso" },
            "spawn": { "entities": [{ "id": "jugador", "pos": [512, 512] }] }
        });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("entrada sin mapa");
        assert!(format!("{error:#}").contains("no declara mapa"), "{error:#}");

        manifiesto["mapa"] = serde_json::json!("maps/x.map");
        std::fs::write(casa.join("maps/x.map"), "..\n..\n---\n..\n..\n").unwrap();
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        mapa_mvsr::compilar_directorio(&ruta).unwrap();
        cargar(&ruta, "x").expect("entrada 0 sobre dos capas");

        manifiesto["tiles"]["piso"]["ofertas"][0]["accion"]["entrada"] = serde_json::json!(2);
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        mapa_mvsr::compilar_directorio(&ruta).unwrap();
        let error = cargar(&ruta, "x").err().expect("entrada fuera de la pila");
        assert!(format!("{error:#}").contains("fuera de la pila"), "{error:#}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn catalogo_rechaza_def_desconocida_y_binario_desalineado() {
        let ruta = std::env::temp_dir().join("mvsr-tiles-invalido");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(casa.join("maps")).unwrap();
        std::fs::write(casa.join("maps/x.map"), "#.T\n...\n").unwrap();
        let manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "mapa": "maps/x.map",
            "tiles": {
                "piso": { "blocks": false },
                "pared": { "blocks": true },
                "arbol": { "blocks": true }
            },
            "tile_ids": { "#": "pared", ".": "piso", "T": "arbol" },
            "spawn": { "entities": [] }
        });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        mapa_mvsr::compilar_directorio(&ruta).unwrap();

        let mut invalido = manifiesto.clone();
        invalido["tiles"]["piso"]["blcks"] = serde_json::json!(false);
        std::fs::write(casa.join("manifest.json"), invalido.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("def desconocida es error");
        assert!(format!("{error:#}").contains("blcks"), "{error:#}");

        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let mut flags = manifiesto.clone();
        flags["tiles"]["pared"]["blocks"] = serde_json::json!(false);
        std::fs::write(casa.join("manifest.json"), flags.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("flags stale es error");
        assert!(error.to_string().contains("flag SOLIDO"), "{error}");

        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let mut desalineado = manifiesto;
        desalineado["tiles"].as_object_mut().unwrap().remove("piso");
        desalineado["tile_ids"].as_object_mut().unwrap().remove(".");
        std::fs::write(casa.join("manifest.json"), desalineado.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("binario stale es error");
        assert!(error.to_string().contains("recompila el mapa"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn casilla_rechaza_transiciones_invalidas() {
        let base = serde_json::json!({
            "tiles": {
                "floor": {},
                "tree": {
                    "blocks": true,
                    "casilla": {
                        "vars": { "vida": { "init": 2, "min": 0, "max": 2 } },
                        "al_cero": { "var": "vida", "tile": "stump" }
                    }
                }
            }
        });
        let items = HashSet::new();
        let vars = HashSet::new();
        assert!(cargar_tiles(&base, "x", &items, &vars, &crate::dominios::RegistroDominios::default()).unwrap_err().to_string().contains("stump"));

        let mut sin_var = base.clone();
        sin_var["tiles"]["tree"]["casilla"]["al_cero"]["var"] = serde_json::json!("otra");
        assert!(cargar_tiles(&sin_var, "x", &items, &vars, &crate::dominios::RegistroDominios::default()).unwrap_err().to_string().contains("otra"));

        let mut nace_en_cero = base.clone();
        nace_en_cero["tiles"]["tree"]["casilla"]["vars"]["vida"]["init"] = serde_json::json!(0);
        assert!(cargar_tiles(&nace_en_cero, "x", &items, &vars, &crate::dominios::RegistroDominios::default()).is_err());

        let mut con_stump = base;
        con_stump["tiles"]["stump"] = serde_json::json!({});
        con_stump["tiles"]["tree"]["casilla"]["al_cero"]["drops"] =
            serde_json::json!([{ "item": "fantasma" }]);
        assert!(cargar_tiles(&con_stump, "x", &items, &vars, &crate::dominios::RegistroDominios::default()).unwrap_err().to_string().contains("fantasma"));
    }

    #[test]
    fn dominios_ataque_solo_compila_en_contextos_de_ataque() {
        let registro =
            crate::dominios::RegistroDominios::desde_lista(
                &["tierra".to_string(), "vuelo".to_string()],
                "x",
            )
            .unwrap();
        let mut valor = serde_json::json!({
            "vars": { "dominios_ataque": { "init": 3 } },
            "spawn": { "entities": [{ "torretas": [{ "ataque": { "dominios_ataque": ["vuelo"] } }] }] },
            "proyectiles": [{ "al_expirar": { "radio": 1, "danio": 1, "dominios_ataque": ["tierra"] } }]
        });
        compilar_dominios_ataque(&mut valor, &registro, "x").unwrap();
        assert_eq!(
            valor["vars"]["dominios_ataque"]["init"], 3,
            "una var homónima no es una declaración de arma y no se toca"
        );
        assert_eq!(
            valor["spawn"]["entities"][0]["torretas"][0]["ataque"]["dominios_ataque"], 2,
            "el ataque compila su máscara"
        );
        assert_eq!(
            valor["proyectiles"][0]["al_expirar"]["dominios_ataque"], 1,
            "el área al expirar compila la suya"
        );
    }

    #[test]
    fn dominios_compila_mascaras_y_rechaza_lo_ambiguo() {
        let registro = crate::dominios::RegistroDominios::desde_lista(
            &["piso".to_string(), "agua".to_string()],
            "x",
        )
        .unwrap();
        let items = HashSet::new();
        let vars = HashSet::new();
        let base = serde_json::json!({
            "tiles": {
                "piso": {},
                "agua": { "dominios": ["agua"] },
                "anfibio": { "dominios": ["piso", "agua"], "vista": ["piso"] }
            }
        });
        let catalogo = cargar_tiles(&base, "x", &items, &vars, &registro).unwrap();
        let por_id = |id: &str| {
            catalogo
                .values()
                .find(|tile| tile.id == id)
                .expect("el tile existe")
        };
        assert_eq!(por_id("piso").pasa, None, "sin dominios manda blocks");
        assert_eq!(por_id("agua").pasa, Some(0b10));
        assert_eq!(por_id("agua").ve, Some(0b10), "la vista hereda dominios");
        assert_eq!(por_id("anfibio").pasa, Some(0b11));
        assert_eq!(por_id("anfibio").ve, Some(0b01));

        let mut desconocido = base.clone();
        desconocido["tiles"]["agua"]["dominios"] = serde_json::json!(["fuego"]);
        let error = cargar_tiles(&desconocido, "x", &items, &vars, &registro).unwrap_err();
        assert!(error.to_string().contains("fuego"), "{error}");

        let mut ambos = base.clone();
        ambos["tiles"]["anfibio"]["blocks"] = serde_json::json!(false);
        let error = cargar_tiles(&ambos, "x", &items, &vars, &registro).unwrap_err();
        assert!(error.to_string().contains("blocks"), "{error}");

        let mut vacio = base;
        vacio["tiles"]["agua"]["dominios"] = serde_json::json!([]);
        assert!(cargar_tiles(&vacio, "x", &items, &vars, &registro).is_err());
    }

    #[test]
    fn terreno_efecto_dominios_compila_y_rechaza_nombres_invalidos() {
        let items = HashSet::new();
        let vars = HashSet::new();
        let registro = crate::dominios::RegistroDominios::desde_lista(
            &["piloto".to_string(), "mecha".to_string()],
            "x",
        )
        .expect("registro válido");
        let base = serde_json::json!({
            "tiles": {
                "calle": { "efecto": { "vel_max": 1280, "dominios": ["piloto"] } },
                "general": { "efecto": { "vel_max": 1280 } }
            }
        });
        let catalogo = cargar_tiles(&base, "x", &items, &vars, &registro).unwrap();
        let tile = |id: &str| catalogo.values().find(|t| t.id == id).unwrap();
        assert_eq!(tile("calle").efecto_dominios, Some(0b01));
        assert_eq!(
            tile("calle").efecto.as_ref().unwrap().dominios,
            Some(vec!["piloto".to_string()])
        );
        assert_eq!(tile("general").efecto_dominios, None);

        for dominios in [
            serde_json::json!(["fuego"]),
            serde_json::json!([]),
            serde_json::json!(["piloto", "piloto"]),
        ] {
            let mut malo = base.clone();
            malo["tiles"]["calle"]["efecto"]["dominios"] = dominios;
            assert!(
                cargar_tiles(&malo, "x", &items, &vars, &registro).is_err(),
                "el faro rechaza un filtro de efecto inválido"
            );
        }
    }

    #[test]
    fn terreno_valida_vel_max_avanza_y_solo_avanza() {
        use crate::{Modificador, Op, Stat};
        let items = HashSet::new();
        let vars = HashSet::new();
        let registro = crate::dominios::RegistroDominios::default();
        let base = serde_json::json!({
            "tiles": {
                "pradera": { "efecto": { "vel_max": 640, "vel_max_avanza": 260 } },
                "barro": { "efecto": { "vel_max": 512, "solo_avanza": true } },
                "solo_ruedas": { "efecto": { "vel_max_avanza": 260 } }
            }
        });
        let catalogo = cargar_tiles(&base, "x", &items, &vars, &registro).unwrap();
        let tile = |id: &str| catalogo.values().find(|t| t.id == id).unwrap();
        assert_eq!(tile("pradera").efecto_mods, vec![Modificador { stat: Stat::VelMax, op: Op::Mult, valor: 640 }]);
        assert_eq!(tile("pradera").efecto_mods_avanza, vec![Modificador { stat: Stat::VelMax, op: Op::Mult, valor: 260 }]);
        assert_eq!(
            tile("barro").efecto_mods,
            vec![Modificador { stat: Stat::VelMax, op: Op::Mult, valor: 512 }]
        );
        assert_eq!(tile("solo_ruedas").efecto_mods_avanza, vec![Modificador { stat: Stat::VelMax, op: Op::Mult, valor: 260 }]);
        let mut malo = base.clone();
        malo["tiles"]["barro"]["efecto"]["vel_max_avanza"] = serde_json::json!(260);
        let error = cargar_tiles(&malo, "x", &items, &vars, &registro).unwrap_err();
        assert!(error.to_string().contains("vel_max_avanza"), "{error}");
        let mut malo = base;
        malo["tiles"]["pradera"]["efecto"]["vel_max_avanza"] = serde_json::json!(3000);
        assert!(cargar_tiles(&malo, "x", &items, &vars, &registro).is_err());
    }

    #[test]
    fn el_cuerpo_rechaza_un_dominio_no_declarado() {
        let ruta = std::env::temp_dir().join("mvsr-dominio-cuerpo");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(casa.join("maps")).unwrap();
        std::fs::write(casa.join("maps/x.map"), "...\n").unwrap();
        let manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "mapa": "maps/x.map",
            "dominios": ["tierra"],
            "tiles": { "piso": {} },
            "tile_ids": { ".": "piso" },
            "spawn": { "entities": [
                { "id": "suelo", "pos": [512, 512], "dominios": ["tierra"] },
                { "id": "fantasma", "pos": [512, 512], "dominios": ["fuego"] }
            ] }
        });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        mapa_mvsr::compilar_directorio(&ruta).unwrap();
        let error = cargar(&ruta, "x")
            .err()
            .expect("el dominio desconocido del cuerpo es error");
        assert!(format!("{error:#}").contains("fuego"), "{error:#}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn el_item_exige_capacidades_declaradas() {
        let ruta = std::env::temp_dir().join("mvsr-capacidades-item");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "capacidades": ["masa"],
            "items": {
                "piedra": { "name": "Piedra", "dimensiones": { "masa": 1 } }
            },
            "spawn": { "entities": [] }
        });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let mundo = cargar(&ruta, "x").expect("la dimensión declarada carga").mundo;
        assert_eq!(
            mundo.items.len(),
            1,
            "el ítem entra al runtime (sin comportamiento de capacidad todavía)"
        );

        manifiesto["items"]["piedra"]["dimensiones"] = serde_json::json!({ "volumen": 1 });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x")
            .err()
            .expect("una dimensión no declarada es error");
        assert!(error.to_string().contains("volumen"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn los_contenedores_declaran_acepta_max_capacidad_y_equipo() {
        let ruta = std::env::temp_dir().join("mvsr-contenedores-def");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "capacidades": ["masa"],
            "items": {
                "hacha": { "name": "Hacha", "tags": ["herramienta"], "dimensiones": { "masa": 2 } },
                "baya": { "name": "Baya", "tags": ["comida"], "dimensiones": { "masa": 1 } }
            },
            "spawn": { "entities": [{
                "id": "guarda", "pos": [0, 0],
                "contenedores": {
                    "mano": { "max": 1, "acepta": ["herramienta"], "equipo": true, "contents": { "hacha": 1 } },
                    "mochila": { "capacidad": { "masa": 2 } }
                }
            }] }
        });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let mundo = cargar(&ruta, "x").expect("los contenedores válidos cargan").mundo;
        let entidad = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some("guarda"))
            .expect("el guarda existe");
        let mano = &entidad.contenedores_def["mano"];
        assert_eq!(mano.max, Some(1));
        assert!(mano.equipo, "el slot es de equipo");
        assert_eq!(mano.acepta, vec!["herramienta"]);
        assert_eq!(entidad.contenedores["mano"]["hacha"], 1);
        assert!(entidad.contenedores_def.contains_key("mochila"));

        // `max: 1` con dos stacks iniciales.
        manifiesto["spawn"]["entities"][0]["contenedores"]["mano"]["contents"] =
            serde_json::json!({ "hacha": 1, "baya": 1 });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("max no cabe");
        assert!(error.to_string().contains("max"), "{error}");

        // `acepta` no cubre el contenido inicial.
        manifiesto["spawn"]["entities"][0]["contenedores"]["mano"]["contents"] =
            serde_json::json!({ "baya": 1 });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("tag no aceptado");
        assert!(error.to_string().contains("acepta"), "{error}");

        // Capacidad inicial por encima del tope.
        manifiesto["spawn"]["entities"][0]["contenedores"]["mano"]["contents"] =
            serde_json::json!({ "hacha": 1 });
        manifiesto["spawn"]["entities"][0]["contenedores"]["mochila"] =
            serde_json::json!({ "capacidad": { "masa": 1 }, "contents": { "hacha": 2 } });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("capacidad excedida");
        assert!(error.to_string().contains("capacidad"), "{error}");

        // Dimensión no declarada en `capacidades`.
        manifiesto["spawn"]["entities"][0]["contenedores"]["mochila"] =
            serde_json::json!({ "capacidad": { "volumen": 1 } });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("dimensión no declarada");
        assert!(error.to_string().contains("volumen"), "{error}");

        // El atajo `contents` también respeta la config de `principal`.
        manifiesto["spawn"]["entities"][0]["contenedores"]["mochila"] =
            serde_json::json!({ "capacidad": { "masa": 2 } });
        manifiesto["spawn"]["entities"][0]["contenedores"]["principal"] =
            serde_json::json!({ "acepta": ["comida"] });
        manifiesto["spawn"]["entities"][0]["contents"] = serde_json::json!({ "hacha": 1 });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("contents top-level filtrado");
        assert!(error.to_string().contains("acepta"), "{error}");

        // Dos fuentes para la principal.
        manifiesto["spawn"]["entities"][0]["contenedores"]["principal"] =
            serde_json::json!({ "contents": { "baya": 1 } });
        manifiesto["spawn"]["entities"][0]["contents"] = serde_json::json!({ "baya": 1 });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("principal duplicada");
        assert!(error.to_string().contains("contents"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn la_cuesta_de_mana_y_la_regen_propia_compilan() {
        use crate::mundo::CronAccion;
        let ruta = std::env::temp_dir().join("mvsr-cuesta-mana");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x",
            "description": "x", "jugador": "jugador",
            "proyectiles": [{ "id": "fuego", "vel": 1024, "ttl": 10, "danio": 1, "radio": 128, "colision": "todo", "fric": 0 }],
            "spawn": { "entities": [{
                "id": "jugador", "pos": [0, 0], "hp": 100, "hp_max": 100,
                "vars": { "mana": { "init": 100, "min": 0, "max": 100 } },
                "torretas": [{ "offset": [0, 0], "giro": 1024, "canon": 0,
                    "ataque": { "id": "fuego", "tipo": "proyectil", "alcance": 12288, "cadencia": 6,
                        "proyectil": "fuego", "cuesta_var": "mana", "cuesta_cantidad": 20 } }]
            }] },
            "cron": [{ "cada_ticks": 4, "hacer": [{ "action": "add_var", "var": "mana", "value": 1, "scope": "propio" }] }]
        });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let cargado = cargar(&ruta, "x").expect("cuesta y regen propia cargan");
        assert_eq!(
            cargado.mundo.cron()[0].acciones[0],
            CronAccion::AddVarAsiento { var: "mana".into(), value: 1 }
        );
        manifiesto["spawn"]["entities"][0]["torretas"][0]["ataque"]["cuesta_var"] =
            serde_json::json!("noexiste");
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("cuesta sin var declarada se rechaza");
        assert!(error.to_string().contains("noexiste"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn cuesta_item_exige_item_declarado_y_cantidad_positiva() {
        let ruta = std::env::temp_dir().join("mvsr-cuesta-item");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "proyectiles": [{ "id": "fuego", "vel": 1024, "ttl": 10, "danio": 1, "radio": 128, "colision": "todo", "fric": 0 }],
            "items": {
                "flecha": { "name": "Flecha" },
                "arco": { "name": "Arco", "ataque": { "id": "tiro", "tipo": "proyectil", "alcance": 8192, "cadencia": 10, "proyectil": "fuego", "cuesta_item": "flecha", "cuesta_item_cantidad": 1 } }
            },
            "spawn": { "entities": [{ "id": "jugador", "pos": [0, 0] }] }
        });
        let escribir = |m: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), m.to_string()).unwrap();
        };
        escribir(&manifiesto);
        assert!(cargar(&ruta, "x").is_ok(), "cuesta_item válido carga");
        manifiesto["items"]["arco"]["ataque"]["cuesta_item"] = serde_json::json!("noexiste");
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("ítem inexistente");
        assert!(error.to_string().contains("noexiste"), "{error}");
        manifiesto["items"]["arco"]["ataque"]["cuesta_item"] = serde_json::json!("flecha");
        manifiesto["items"]["arco"]["ataque"]["cuesta_item_cantidad"] = serde_json::json!(0);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("cantidad 0");
        assert!(error.to_string().contains("cuesta_item_cantidad"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn affect_area_compila_en_cron_y_eventos() {
        use crate::mundo::{AccionArea, AccionEvento};
        let ruta = std::env::temp_dir().join("mvsr-affect-area");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut base = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x",
            "description": "x", "jugador": "jugador",
            "spawn": { "entities": [{ "id": "jugador", "pos": [0, 0] }] },
            "cron": [{ "cada_ticks": 2, "hacer": [{
                "action": "affect_area", "dx": 1, "dy": -1, "radius": 2,
                "effects": [{ "effect": "damage", "amount": 3 }]
            }] }],
            "eventos": [{ "cuando": { "evento": "muerte" }, "hacer": [{
                "action": "affect_area", "dx": 0, "dy": 0, "radius": 1,
                "effects": [{ "effect": "damage", "amount": 1 }]
            }] }]
        });
        std::fs::write(casa.join("manifest.json"), base.to_string()).unwrap();
        let manifiesto = cargar(&ruta, "x").expect("affect_area carga");
        assert_eq!(
            manifiesto.mundo.cron()[0].acciones[0],
            CronAccion::Area(AccionArea {
                dx: 1024,
                dy: -1024,
                radio: 2048,
                danio: 3,
                canal: None,
            })
        );
        assert!(matches!(
            &manifiesto.mundo.eventos[0].acciones[0],
            AccionEvento::Area(area) if area.radio == 1024 && area.danio == 1
        ));

        base.as_object_mut().unwrap().remove("jugador");
        std::fs::write(casa.join("manifest.json"), base.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("sin asiento no hay área");
        assert!(format!("{error:#}").contains("asiento"), "{error:#}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn el_ataque_con_area_exige_centro_y_tipo_instantaneo() {
        use crate::mundo::{AtaqueDef, CentroArea, Colision, ImpactoArea, TipoAtaque};
        let plantillas = HashSet::new();
        let base = AtaqueDef {
            id: "golpe".into(),
            tipo: TipoAtaque::Instantaneo,
            alcance: 1024,
            cadencia: 10,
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
        validar_ataque("x", "prueba", &base, &plantillas, &spawn_names(), &HashSet::new()).expect("instantáneo válido");
        let area = ImpactoArea { radio: 1024, danio: 2, celdas: None, falloff: None, dominios_ataque: None , efectos: vec![] , bloquea: false, politica_blanco: None, empuje_blanco: 0 , detona_al_impactar: false, };

        let sin_centro = AtaqueDef {
            area: Some(area.clone()),
            ..base.clone()
        };
        assert!(
            validar_ataque("x", "prueba", &sin_centro, &plantillas, &spawn_names(), &HashSet::new()).is_err(),
            "el área exige centro explícito"
        );
        let centro_sin_area = AtaqueDef {
            centro: Some(CentroArea::Cuerpo),
            ..base.clone()
        };
        assert!(validar_ataque("x", "prueba", &centro_sin_area, &plantillas, &spawn_names(), &HashSet::new()).is_err());
        let area_en_proyectil = AtaqueDef {
            tipo: TipoAtaque::Proyectil,
            proyectil: Some("bala".into()),
            area: Some(area.clone()),
            centro: Some(CentroArea::Objetivo),
            ..base.clone()
        };
        assert!(
            validar_ataque("x", "prueba", &area_en_proyectil, &plantillas, &spawn_names(), &HashSet::new()).is_err(),
            "el proyectil lleva su área en `al_expirar`"
        );
        let mut area_detona = area.clone();
        area_detona.detona_al_impactar = true;
        let ataque_con_detona = AtaqueDef {
            area: Some(area_detona),
            centro: Some(CentroArea::Cuerpo),
            ..base.clone()
        };
        let error = validar_ataque(
            "x",
            "prueba",
            &ataque_con_detona,
            &plantillas,
            &spawn_names(),
            &HashSet::new(),
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("detona_al_impactar"),
            "{error}"
        );
        let instantaneo_con_area = AtaqueDef {
            danio: 0,
            canal: None,
            colision: Colision::Ninguna,
            area: Some(area.clone()),
            centro: Some(CentroArea::Cuerpo),
            ..base
        };
        validar_ataque("x", "prueba", &instantaneo_con_area, &plantillas, &spawn_names(), &HashSet::new())
            .expect("un área sin contacto sigue dañando");
    }

    #[test]
    fn el_faro_valida_politica_de_bando_y_efectos_directos() {
        use crate::mundo::{AtaqueDef, CentroArea, Colision, EfectoDef, EfectoOp, ImpactoArea, TipoAtaque};
        let plantillas = HashSet::new();
        let base = AtaqueDef {
            id: "reparar".into(),
            tipo: TipoAtaque::Instantaneo,
            alcance: 2048,
            cadencia: 20,
            danio: 0,
            canal: None,
            colision: Colision::SoloObjetivo,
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
            politica_blanco: crate::mundo::PoliticaBlanco::Aliados,
            efectos: vec![EfectoDef {
                inmediato: false,
                id: "reparacion".into(),
                grupo: None,
                grupo_tope: None,
                duracion_ticks: 20,
                cada_ticks: 2,
                ops: vec![EfectoOp::Cura { cantidad: 1 }],
                modificadores: Vec::new(),
            }],
            engendra: None,
            sin_los: false,
            empuje_blanco: 0,
        };
        validar_ataque("x", "prueba", &base, &plantillas, &spawn_names(), &HashSet::new())
            .expect("ataque directo de apoyo válido");
        let mut en_proyectil = base.clone();
        en_proyectil.tipo = TipoAtaque::Proyectil;
        en_proyectil.proyectil = Some("bala".into());
        assert!(
            validar_ataque("x", "prueba", &en_proyectil, &plantillas, &spawn_names(), &HashSet::new()).is_err(),
            "un ataque de proyectil no lleva efectos directos"
        );
        let mut con_area = base.clone();
        con_area.area = Some(ImpactoArea {
            radio: 1024,
            danio: 0,
            celdas: None,
            falloff: None,
            dominios_ataque: None,
            politica_blanco: None,
            efectos: base.efectos.clone(),
            bloquea: false,
            empuje_blanco: 0,
            detona_al_impactar: false,
        });
        con_area.centro = Some(CentroArea::Objetivo);
        validar_ataque("x", "prueba", &con_area, &plantillas, &spawn_names(), &HashSet::new())
            .expect("efectos directos y área son ejes separados y coexisten");
    }

    #[test]
    fn validar_bandos_rechaza_bando_de_whitelist_inexistente() {
        use crate::mundo::{Cuerpo, Objetivo, Percepcion};
        let mut mundo = crate::Mundo::nuevo(7);
        mundo.stocks_def.insert("azul".into(), std::collections::HashMap::new());
        mundo.spawn_defs.insert(
            "cazador".into(),
            Cuerpo {
                perseguir: Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["bando:rojo".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                percepcion: Some(Percepcion {
                    en: vec!["bando:rojo".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                ..Cuerpo::nuevo()
            },
        );
        let error = validar_bandos("lab", &mundo).expect_err("bando inexistente se rechaza");
        let texto = error.to_string();
        assert!(
            texto.contains("bando:rojo"),
            "el error nombra el bando inexistente: {texto}"
        );
        assert!(
            texto.contains("stocks"),
            "el error señala la tabla `stocks`: {texto}"
        );
        mundo.stocks_def.insert("rojo".into(), std::collections::HashMap::new());
        validar_bandos("lab", &mundo).expect("con el bando declarado en stocks pasa");
    }

    #[test]
    fn el_faro_valida_bando_en_whitelist_y_radio_sin_los() {
        use crate::mundo::{Objetivo, Percepcion, RadioSinLos};
        use crate::vocabulario::events::Condition;
        let names = spawn_names();
        let vars = HashSet::from(["alerta".to_string()]);
        let condicion = Condition::Var {
            var: "alerta".into(),
            gte: Some(1),
            lte: None,
            scope: None,
        };
        let objetivo = Objetivo::Cercano {
            cercano: true,
            en: vec!["ogro".into(), "bando:rojo".into()],
            radio: Some(8192),
            memoria: None,
            radio_sin_los: vec![RadioSinLos {
                radio: 8192,
                cuando: Some(condicion.clone()),
            }],
        };
        validar_objetivo("lab", "`objetivo`", &objetivo, &names, &vars)
            .expect("bando:<nombre> y radio_sin_los válidos pasan");
        let percepcion = Percepcion {
            en: vec!["ogro".into(), "bando:rojo".into()],
            radio: Some(4096),
            memoria: None,
            radio_sin_los: vec![RadioSinLos {
                radio: 8192,
                cuando: None,
            }],
        };
        validar_percepcion("lab", "`percibe`", &percepcion, &names, &vars)
            .expect("percibe acepta bando y radio_sin_los");

        let malo_radio = Percepcion {
            radio_sin_los: vec![RadioSinLos {
                radio: -1,
                cuando: None,
            }],
            ..percepcion.clone()
        };
        assert!(validar_percepcion("lab", "`percibe`", &malo_radio, &names, &vars).is_err());
        let malo_var = Percepcion {
            radio_sin_los: vec![RadioSinLos {
                radio: 8192,
                cuando: Some(Condition::Var {
                    var: "no_existe".into(),
                    gte: Some(1),
                    lte: None,
                    scope: None,
                }),
            }],
            ..percepcion.clone()
        };
        assert!(validar_percepcion("lab", "`percibe`", &malo_var, &names, &vars).is_err());
        let malo_count = Percepcion {
            radio_sin_los: vec![RadioSinLos {
                radio: 8192,
                cuando: Some(Condition::Count {
                    mob: None,
                    bando: None,
                    gte: Some(1),
                    lte: None,
                    radius: Some(1024),
                    area: None,
                    de: None,
                    mas_cerca_de: None,
                    que_de: None,
                }),
            }],
            ..percepcion.clone()
        };
        assert!(validar_percepcion("lab", "`percibe`", &malo_count, &names, &vars).is_err());
    }

    #[test]
    fn el_faro_exige_engendra_instantaneo_y_sin_los_con_engendra() {
        use crate::mundo::{AtaqueDef, Colision, TipoAtaque};
        let base = AtaqueDef {
            id: "asedio".into(),
            tipo: TipoAtaque::Instantaneo,
            alcance: 4096,
            cadencia: 10,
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
            engendra: Some("ogro".into()),
            sin_los: true,
            empuje_blanco: 0,
        };
        validar_ataque(
            "x",
            "prueba",
            &base,
            &plantillas(&[]),
            &spawn_names(),
            &HashSet::new(),
        )
        .expect("engendra instantáneo con sin_los y danio 0 es válido");
        let mut sin_engendra = base.clone();
        sin_engendra.engendra = None;
        assert!(
            validar_ataque(
                "x",
                "prueba",
                &sin_engendra,
                &plantillas(&[]),
                &spawn_names(),
                &HashSet::new(),
            )
            .is_err(),
            "sin_los sin engendra se rechaza"
        );
        let mut desconocido = base.clone();
        desconocido.engendra = Some("fantasma".into());
        assert!(
            validar_ataque(
                "x",
                "prueba",
                &desconocido,
                &plantillas(&[]),
                &spawn_names(),
                &HashSet::new(),
            )
            .is_err(),
            "engendra debe nombrar una def conocida"
        );
        let mut proyectil = base.clone();
        proyectil.tipo = TipoAtaque::Proyectil;
        proyectil.proyectil = Some("bala".into());
        assert!(
            validar_ataque(
                "x",
                "prueba",
                &proyectil,
                &plantillas(&[]),
                &spawn_names(),
                &HashSet::new(),
            )
            .is_err(),
            "engendra solo vale en instantáneos"
        );
    }

    #[test]
    fn el_faro_valida_la_curva_de_carga() {
        use crate::mundo::{AtaqueDef, CargaDef, Colision, TipoAtaque};
        let plantillas = HashSet::new();
        let base = AtaqueDef {
            id: "carga".into(),
            tipo: TipoAtaque::Instantaneo,
            alcance: 1024,
            cadencia: 10,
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
        let mut ataque = base.clone();
        ataque.carga = Some(CargaDef {
            ticks_lleno: 0,
            minimo: 0,
            danio_max: None,
        });
        assert!(
            validar_ataque("x", "prueba", &ataque, &plantillas, &spawn_names(), &HashSet::new()).is_err(),
            "ticks_lleno 0 no llena nunca"
        );
        ataque.carga = Some(CargaDef {
            ticks_lleno: 1,
            minimo: 1025,
            danio_max: None,
        });
        assert!(
            validar_ataque("x", "prueba", &ataque, &plantillas, &spawn_names(), &HashSet::new()).is_err(),
            "minimo fuera de 0..=1024"
        );
        ataque.carga = Some(CargaDef {
            ticks_lleno: 1,
            minimo: 0,
            danio_max: Some(-1),
        });
        assert!(
            validar_ataque("x", "prueba", &ataque, &plantillas, &spawn_names(), &HashSet::new()).is_err(),
            "danio_max negativo"
        );
        ataque.carga = Some(CargaDef {
            ticks_lleno: 4,
            minimo: 512,
            danio_max: Some(5),
        });
        validar_ataque("x", "prueba", &ataque, &plantillas, &spawn_names(), &HashSet::new())
            .expect("curva válida");
    }

    #[test]
    fn la_escala_de_un_item_con_emisor_exige_la_var_en_el_cuerpo() {
        // la torreta materializada por ítem
        // cuyo ataque apunta a una plantilla con escala exige la var
        // en el cuerpo que equipa el slot, no solo en torretas base.
        let ruta = std::env::temp_dir().join("mvsr-dispersion-escala-item");
        let casa = ruta.join("labs/x");
        std::fs::create_dir_all(&casa).unwrap();
        let manifiesto = serde_json::json!({
            "id": "x",
            "engine": "mvsr",
            "version": "0",
            "name": "x",
            "description": "x",
            "proyectiles": [{
                "id": "perdigon",
                "vel": 2048,
                "ttl": 20,
                "danio": 1,
                "radio": 128,
                "colision": "todo",
                "dispersion_escala_var": "precision"
            }],
            "items": {
                "arma_prueba": {
                    "name": "Arma",
                    "tags": ["arma"],
                    "ataque": {
                        "id": "perdigon",
                        "tipo": "proyectil",
                        "alcance": 8192,
                        "cadencia": 5,
                        "proyectil": "perdigon"
                    }
                }
            },
            "spawn": {
                "entities": [{
                    "id": "tirador",
                    "pos": [0, 0],
                    "contenedores": {
                        "mano": {
                            "equipo": true,
                            "max": 1,
                            "acepta": ["arma"],
                            "emisor": { "offset": [0, 0], "giro": 1024, "canon": 0, "auto": false },
                            "contents": { "arma_prueba": 1 }
                        }
                    }
                }]
            }
        });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("escala de ítem sin var es error");
        let texto = error.to_string();
        assert!(texto.contains("dispersion_escala_var"), "{texto}");
        let _ = std::fs::remove_dir_all(&ruta);
    }


    #[test]
    fn la_escala_de_dispersion_exige_la_var_en_el_cuerpo() {
        // la plantilla nombra la var de escala del
        // tirador; si el cuerpo no la declara, nacería siempre en ×1
        // en silencio. Error duro en carga.
        let ruta = std::env::temp_dir().join("mvsr-dispersion-escala-sin-var");
        let casa = ruta.join("labs/x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","proyectiles":[{"id":"perdigon","vel":2048,"ttl":20,"danio":1,"radio":128,"colision":"todo","dispersion_angulo":32,"dispersion_escala_var":"precision"}],"spawn":{"entities":[{"id":"tirador","pos":[0,0],"torretas":[{"offset":[0,0],"ataque":{"id":"perdigon","tipo":"proyectil","alcance":8192,"cadencia":5,"proyectil":"perdigon"}}]}]}}"#,
        )
        .unwrap();
        let error = cargar(&ruta, "x").err().expect("escala sin var es error");
        let texto = error.to_string();
        assert!(texto.contains("dispersion_escala_var"), "{texto}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn el_faro_valida_la_dispersion_angular() {
        // el cono vive en 0..=512 (1/1024 de vuelta)
        // y muere mezclado con `punto_llegada` (manda el disco).
        use crate::mundo::Colision;
        let base = || ProyectilJson {
            efectos: Vec::new(),
            id: "perdigon".into(),
            vel: 2048,
            vel_inicial: None,
            hereda_velocidad: 0,
            acel: 0,
            ttl: 20,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            rebotes: None,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            empuje_blanco: 0,
        };
        let vars = HashSet::new();
        assert!(armar_proyectil("lab", base(), &vars).is_ok());
        let mut cono = base();
        cono.dispersion_angulo = 48;
        assert!(armar_proyectil("lab", cono, &vars).is_ok());
        let mut borde = base();
        borde.dispersion_angulo = 512;
        assert!(armar_proyectil("lab", borde, &vars).is_ok());
        let mut fuera = base();
        fuera.dispersion_angulo = 513;
        let error = armar_proyectil("lab", fuera, &vars).expect_err("513 sale del medio-cono");
        assert!(error.to_string().contains("dispersion_angulo"), "{error}");
        let mut negativa = base();
        negativa.dispersion_angulo = -1;
        assert!(armar_proyectil("lab", negativa, &vars).is_err());
        let mut mezcla = base();
        mezcla.dispersion_angulo = 48;
        mezcla.punto_llegada = true;
        let error = armar_proyectil("lab", mezcla, &vars).expect_err("cono con punto es ambiguo");
        assert!(error.to_string().contains("dispersion_angulo"), "{error}");
    }

    #[test]
    fn el_faro_valida_el_danio_a_celdas() {
        use crate::mundo::{Colision, DanioCelda, FalloffArea, ImpactoArea};
        let vars = HashSet::from(["vida".to_string()]);
        let base = || ProyectilJson {
            efectos: Vec::new(),
            id: "bala".into(),
            vel: 1024,
            vel_inicial: None,
            hereda_velocidad: 0,
            acel: 0,
            ttl: 10,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            rebotes: None,
            al_expirar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            al_impactar: Some(DanioCelda {
                var: "vida".into(),
                danio: 1,
                canal: None,
            }),
            empuje_blanco: 0,
        };
        assert!(armar_proyectil("lab", base(), &vars).is_ok());

        let mut solo_objetivo = base();
        solo_objetivo.colision = Colision::SoloObjetivo;
        assert!(
            armar_proyectil("lab", solo_objetivo, &vars).is_err(),
            "al_impactar exige colision todo"
        );

        let mut desconocida = base();
        desconocida.al_impactar = Some(DanioCelda {
            var: "otra".into(),
            danio: 1,
            canal: None,
        });
        assert!(
            armar_proyectil("lab", desconocida, &vars).is_err(),
            "la var debe estar declarada por alguna casilla"
        );

        let mut cero = base();
        cero.al_impactar = Some(DanioCelda {
            var: "vida".into(),
            danio: 0,
            canal: None,
        });
        assert!(armar_proyectil("lab", cero, &vars).is_err());

        let mut area = base();
        area.al_impactar = None;
        area.al_expirar = Some(ImpactoArea {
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
        });
        assert!(
            armar_proyectil("lab", area.clone(), &vars).is_ok(),
            "un área que solo daña celdas es válida"
        );
        area.al_expirar.as_mut().unwrap().celdas = Some(DanioCelda {
            var: "otra".into(),
            danio: 1,
            canal: None,
        });
        assert!(armar_proyectil("lab", area, &vars).is_err());

        let mut negativo = base();
        negativo.al_impactar = None;
        negativo.al_expirar = Some(ImpactoArea {
            radio: 1024,
            danio: -1,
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
        });
        assert!(
            armar_proyectil("lab", negativo, &vars).is_err(),
            "el danio de cuerpos negativo se rechaza aunque haya celdas"
        );

        let mut con_falloff = base();
        con_falloff.al_impactar = None;
        con_falloff.al_expirar = Some(ImpactoArea {
            radio: 1024,
            danio: 2,
            celdas: None,
            falloff: Some(FalloffArea { piso: 101 }),
            dominios_ataque: None,
        
            efectos: vec![],
        
            bloquea: false,
            politica_blanco: None,
            empuje_blanco: 0,
            detona_al_impactar: false,
        });
        assert!(
            armar_proyectil("lab", con_falloff.clone(), &vars).is_err(),
            "falloff.piso fuera de 0..=100 se rechaza al cargar"
        );
        con_falloff.al_expirar.as_mut().unwrap().falloff = Some(FalloffArea { piso: 50 });
        assert!(
            armar_proyectil("lab", con_falloff, &vars).is_ok(),
            "falloff.piso 50 es válido"
        );
    }

    #[test]
    fn affect_area_compila_celdas_a_unidades_1024() {
        use crate::mundo::AccionArea;
        let area = compilar_area(
            "x",
            "cron[0]",
            1,
            -1,
            2,
            &[EfectoZona::Dano {
                cantidad: 3,
                canal: Some("fuego".into()),
            }],
        )
        .expect("área válida");
        assert_eq!(
            area,
            AccionArea {
                dx: 1024,
                dy: -1024,
                radio: 2048,
                danio: 3,
                canal: Some("fuego".into()),
            }
        );
        assert!(
            compilar_area("x", "cron[0]", 0, 0, 1, &[]).is_err(),
            "sin efecto de daño no hay área"
        );
        assert!(
            compilar_area(
                "x",
                "cron[0]",
                0,
                0,
                1,
                &[EfectoZona::Estimulo { estimulo: "ruido".into() }]
            )
            .is_err(),
            "MVS-R solo evalúa damage"
        );
    }

    #[test]
    fn el_emisor_del_slot_exige_equipo_y_max_uno() {
        let ruta = std::env::temp_dir().join("mvsr-emisor-slot");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut base = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "spawn": { "entities": [{
                "id": "guarda", "pos": [0, 0],
                "contenedores": {
                    "mano": {
                        "equipo": true, "max": 1,
                        "emisor": {
                            "offset": [1, 2], "giro": 512,
                            "arco": { "centro": 100, "apertura": 200 },
                            "canon": 10, "auto": false
                        }
                    }
                }
            }] }
        });
        std::fs::write(casa.join("manifest.json"), base.to_string()).unwrap();
        let mundo = cargar(&ruta, "x").expect("el emisor válido carga").mundo;
        let emisor = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some("guarda"))
            .and_then(|entidad| entidad.contenedores_def.get("mano"))
            .and_then(|def| def.emisor.as_ref())
            .expect("emisor del slot");
        assert_eq!(emisor.offset, (1, 2));
        assert_eq!(emisor.giro, 512);
        assert_eq!(emisor.arco, Some((100, 200)));
        assert_eq!(emisor.canon, 10);
        assert!(!emisor.auto);

        base["spawn"]["entities"][0]["contenedores"]["mano"]["equipo"] =
            serde_json::json!(false);
        std::fs::write(casa.join("manifest.json"), base.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("emisor sin equipo");
        assert!(error.to_string().contains("equipo"), "{error}");

        base["spawn"]["entities"][0]["contenedores"]["mano"]["equipo"] =
            serde_json::json!(true);
        base["spawn"]["entities"][0]["contenedores"]["mano"]["max"] = serde_json::json!(2);
        std::fs::write(casa.join("manifest.json"), base.to_string()).unwrap();
        let error = cargar(&ruta, "x").err().expect("emisor sin max 1");
        assert!(error.to_string().contains("max: 1"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn un_arma_inicial_equipada_materializa_la_torreta() {
        let ruta = std::env::temp_dir().join("mvsr-arma-inicial");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "items": {
                "pistola": {
                    "name": "Pistola", "tags": ["arma"],
                    "ataque": {
                        "id": "tiro", "tipo": "instantaneo", "alcance": 4096,
                        "cadencia": 10, "danio": 1, "colision": "todo"
                    }
                }
            },
            "spawn": { "entities": [{
                "id": "guarda", "pos": [0, 0],
                "contenedores": {
                    "mano": {
                        "equipo": true, "max": 1, "acepta": ["arma"],
                        "emisor": {}, "contents": { "pistola": 1 }
                    }
                }
            }] }
        });
        std::fs::write(casa.join("manifest.json"), manifiesto.to_string()).unwrap();
        let mundo = cargar(&ruta, "x").expect("el arma inicial carga").mundo;
        let guarda = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some("guarda"))
            .expect("el guarda existe");
        assert_eq!(guarda.torretas.len(), 1, "el arma nace como torreta");
        let origen = guarda.torretas[0].origen.as_ref().expect("origen");
        assert_eq!(origen.contenedor, "mano");
        assert_eq!(origen.item, "pistola");
        assert_eq!(
            guarda.torretas[0].ataque.as_ref().map(|ataque| ataque.id.as_str()),
            Some("tiro")
        );
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn falta_el_binario_y_no_hay_fallback_de_texto() {
        let ruta = std::env::temp_dir().join("mvsr-mapa-bin-falta");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(casa.join("maps")).unwrap();
        std::fs::write(casa.join("maps/x.map"), "###\n#.#\n###\n").unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r##"{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{"entities":[]},"mapa":"maps/x.map","solidos":"#"}"##,
        )
        .unwrap();
        let error = cargar(&ruta, "x").err().expect("sin binario debe fallar");
        assert!(
            error.to_string().contains("compila los mapas"),
            "el error manda a compilar, no lee texto: {error}"
        );
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn un_lab_tambien_trae_su_directorio() {
        let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
        asegurar_mapas();
        let manifiesto = cargar(&raiz, "lab_td_mvsr").expect("carga lab_td_mvsr");
        assert!(manifiesto.dir.ends_with("labs/lab_td_mvsr"));
    }

    #[test]
    fn el_schema_del_manifiesto_ya_no_tiene_construible() {
        let ruta = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/schemas/mvsr-manifest.schema.json");
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(ruta).expect("schema")).expect("json");
        assert!(
            schema["properties"].get("construible").is_none(),
            "el modo construcción del driver murió"
        );
        assert!(
            schema["properties"]["tiles"]["additionalProperties"]["properties"]["blocks"]
                .is_object(),
            "el catálogo declara blocks"
        );
        assert!(
            schema["properties"]["tile_ids"]["additionalProperties"].is_object(),
            "el puente de autoría apunta a ids de tiles"
        );
        assert!(
            schema["properties"]["dominios"].is_object(),
            "el manifiesto declara el registro cerrado de dominios"
        );
        assert!(
            schema["properties"]["tiles"]["additionalProperties"]["properties"]["dominios"]
                .is_object(),
            "el catálogo declara dominios"
        );
        assert!(
            schema["properties"]["capacidades"].is_object(),
            "el manifiesto declara capacidades"
        );
        assert!(
            schema["properties"]["equipos"].is_object(),
            "el manifiesto declara equipos explícitos"
        );
        assert!(
            schema["properties"]["modificadores_globales"].is_object(),
            "el manifiesto declara reglas de ambiente global"
        );
        assert_eq!(
            schema["properties"]["modificadores_globales"]["items"]["properties"]["aplica"]["enum"],
            serde_json::json!(["todos", "avanza", "pies"])
        );
        assert_eq!(
            schema["properties"]["modificadores_globales"]["items"]["properties"]["bandos"]["minItems"],
            1
        );
        assert_eq!(
            schema["properties"]["modificadores_globales"]["items"]["properties"]["modificadores"]
                ["items"]["properties"]["stat"]["enum"],
            serde_json::json!(["vel_max", "agilidad", "fric", "hp_max", "radio"])
        );
        let item = &schema["properties"]["items"]["additionalProperties"]["properties"];
        for campo in ["tags", "modificadores", "ataque", "uso", "dimensiones"] {
            assert!(
                item[campo].is_object(),
                "el schema de ítem declara `{campo}`"
            );
        }
        assert!(
            item.get("usar_cerca_def").is_none(),
            "el schema solo declara la lista `usar_cerca_defs`"
        );
        assert_eq!(
            item["usar_cerca_defs"]["minItems"], 1,
            "`usar_cerca_defs` no admite lista vacía"
        );
        assert_eq!(
            item["uso"]["properties"]["sobre"]["minItems"], 1,
            "`sobre` no admite lista vacía"
        );
        let efecto = &item["efecto"];
        assert_eq!(
            efecto["allOf"][0]["$ref"],
            serde_json::json!("#/$defs/efecto"),
            "el efecto de ítem usa la definición canónica"
        );
        assert!(
            efecto["allOf"][1]["anyOf"].is_array(),
            "`efecto` exige al menos una op o modificador"
        );
        let efectos = revisar_efectos_de_schema(&schema);
        assert_eq!(
            efectos.0, 1,
            "el schema tiene un solo EfectoDef canónico ({efectos:?})"
        );
        assert!(
            efectos.1 >= 6,
            "las copias de EfectoDef usan la referencia canónica ({efectos:?})"
        );
        let save_schema: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../docs/schemas/mvsr-save.schema.json"),
            )
            .expect("schema de guardado"),
        )
        .expect("json de guardado");
        let efectos_save = revisar_efectos_de_schema(&save_schema);
        assert_eq!(
            efectos_save.0, 1,
            "el schema de guardado tiene un solo EfectoDef canónico ({efectos_save:?})"
        );
        assert!(
            efectos_save.1 >= 4,
            "las copias guardadas de EfectoDef usan la referencia canónica ({efectos_save:?})"
        );
        let area = &item["ataque"]["properties"]["area"];
        assert_eq!(
            area["properties"]["danio"]["minimum"], 0,
            "El área puede no dañar cuerpos si declara `celdas`"
        );
        assert!(
            area["anyOf"].is_array(),
            "El área exige `danio` > 0 o `celdas`"
        );
        let entrada = &schema["properties"]["spawn"]["properties"]["entities"]["items"]["properties"];
        assert!(
            entrada["enfocar"]["properties"]["vel_max"].is_object(),
            "El spawn declara el modo de puntería `enfocar.vel_max`"
        );
        let al_expirar = &schema["properties"]["proyectiles"]["items"]["properties"]["al_expirar"];
        assert_eq!(
            al_expirar["properties"]["danio"]["minimum"], 0,
            "`al_expirar` puede no dañar cuerpos si declara `celdas`"
        );
        assert!(
            al_expirar["anyOf"].is_array(),
            "`al_expirar` exige `danio` > 0 o `celdas`"
        );
        assert!(
            al_expirar["properties"]["celdas"].is_object(),
            "`al_expirar` declara el canal de celdas"
        );
        assert!(
            al_expirar["properties"]["detona_al_impactar"].is_object(),
            "`al_expirar` declara `detona_al_impactar`"
        );
        assert!(
            schema["properties"]["proyectiles"]["items"]["properties"]["rebotes"].is_object(),
            "`rebotes` está en el schema de proyectiles"
        );
        assert!(
            item["ataque"]["properties"]["area"].is_object()
                && item["ataque"]["properties"]["centro"].is_object(),
            "el ataque de ítem declara área/centro"
        );
        let entidad = &schema["properties"]["spawn"]["properties"]["entities"]["items"]["properties"];
        assert!(
            entidad["utilidad"]["properties"]["pesos"]["properties"]["urgencia"].is_object(),
            "la utilidad declara el peso de urgencia del actor"
        );
        assert!(
            schema["properties"]["spawn"]["properties"]["entities"]["items"]["properties"]
                ["giro_por_velocidad"]
                .is_object(),
            "el spawn declara la curva opt-in de giro por velocidad"
        );
        assert!(
            entidad["contenedores"]["additionalProperties"]["properties"]["emisor"].is_object(),
            "el contenedor declara emisor"
        );
        assert!(
            schema["properties"]["spawn"]["properties"]["entities"]["items"]["properties"]
                ["dominios"]
                .is_object(),
            "los cuerpos declaran dominios"
        );
        assert!(
            schema["properties"]["spawn"]["properties"]["entities"]["items"]["properties"]
                ["engendrables"]
                .is_object(),
            "el cuerpo declara sus obras"
        );
        let torreta = &schema["$defs"]["torreta"]["properties"];
        assert!(torreta["cuando"].is_object(), "la guarda es de la torreta");
        assert!(torreta["auto"].is_object(), "el auto es de la torreta");
        assert!(
            torreta["predecir"].is_object(),
            "el apuntado predictivo opt-in es de la torreta"
        );
        assert!(
            schema["$defs"]["torreta"]["allOf"].is_array(),
            "`predecir: true` queda acotado a ataques de proyectil en el schema"
        );
        assert!(
            torreta["ataque"]["properties"].get("cuando").is_none(),
            "la guarda no va dentro de `ataque`"
        );
        assert!(
            torreta["ataque"]["properties"].get("auto").is_none(),
            "el auto no va dentro de `ataque`"
        );
    }

    #[test]
    fn engendrable_sin_costo_carga_gratis() {
        let ruta = std::env::temp_dir().join("mvsr-engendrable-gratis");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{"entities":[{"id":"obrero","pos":[0,0],"engendrables":[{"def":"torre","var":"creditos"}]}]},"plantillas":[{"id":"torre","pos":[0,0]}],"vars":{"creditos":{"init":0}}}"#,
        )
        .unwrap();
        let manifiesto = cargar(&ruta, "x").expect("costo default 0");
        let obra = manifiesto.mundo.entidades()[0]
            .engendrables
            .first()
            .expect("obra");
        assert_eq!(obra.costo, 0);
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn engendrable_con_var_no_declarada_es_error_duro() {
        let ruta = std::env::temp_dir().join("mvsr-engendrable-var");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{"entities":[{"id":"obrero","pos":[0,0],"engendrables":[{"def":"torre","var":"no_existe","costo":30}]}]},"plantillas":[{"id":"torre","pos":[0,0],"radio":777}]}"#,
        )
        .unwrap();
        let error = cargar(&ruta, "x").err().expect("var no declarada es error");
        assert!(error.to_string().contains("no_existe"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn stocks_por_bando_cargan_y_validan() {
        let valor = serde_json::json!({
            "stocks": {"azul": {"chatarra": {"init": 10, "min": 0, "max": 50}}}
        });
        let mundo = cargar_stocks("lab", crate::Mundo::nuevo(7), &valor).unwrap();
        assert_eq!(
            mundo.stock_de("azul").and_then(|stock| stock.get("chatarra")),
            Some(&10)
        );
        let malo = serde_json::json!({
            "stocks": {"azul": {"chatarra": {"init": 10, "min": 60, "max": 50}}}
        });
        assert!(cargar_stocks("lab", crate::Mundo::nuevo(7), &malo).is_err());
    }

    #[test]
    fn equipos_explicitos_validan_contra_stocks_y_sus_bandos() {
        let valor = serde_json::json!({
            "stocks": {
                "azul": {"cash": {"init": 10, "min": 0, "max": 50}},
                "azul-2": {"cash": {"init": 10, "min": 0, "max": 50}},
                "rojo": {"cash": {"init": 10, "min": 0, "max": 50}}
            },
            "equipos": {"azul": ["azul", "azul-2"], "rojo": ["rojo"]}
        });
        let mundo = cargar_stocks("lab", crate::Mundo::nuevo(7), &valor)
            .and_then(|m| cargar_equipos("lab", m, &valor))
            .unwrap();
        assert_eq!(mundo.equipo_de_bando("azul-2"), "azul");
        assert!(mundo.mismo_equipo(Some("azul"), Some("azul-2")));
        assert!(!mundo.mismo_equipo(Some("azul"), Some("rojo")));
        assert_eq!(mundo.equipos_por_bando()["azul-2"], "azul");

        // El nombre de un equipo no puede coincidir con un bando de
        // `stocks` que quede fuera de su lista (sería aliado en silencio).
        let valor = serde_json::json!({
            "stocks": {"azul": {}, "rojo": {}, "verde": {}},
            "equipos": {"verde": ["azul", "rojo"]}
        });
        let mundo = cargar_stocks("lab", crate::Mundo::nuevo(7), &valor).unwrap();
        let error = cargar_equipos("lab", mundo, &valor)
            .err()
            .expect("equipo homónimo de un bando fuera de su lista");
        assert!(error.to_string().contains("verde"), "{error}");
        let valor = serde_json::json!({
            "stocks": {"azul": {}, "rojo": {}, "verde": {}},
            "equipos": {"verde": ["verde", "azul", "rojo"]}
        });
        let mundo = cargar_stocks("lab", crate::Mundo::nuevo(7), &valor).unwrap();
        assert!(cargar_equipos("lab", mundo, &valor).is_ok());

        // Bando inexistente, duplicado, equipo vacío y lista vacía: duros.
        for malo in [
            serde_json::json!({"azul": ["azul", "fantasma"]}),
            serde_json::json!({"azul": ["azul"], "otro": ["azul"]}),
            serde_json::json!({"azul": []}),
        ] {
            let valor = serde_json::json!({
                "stocks": {
                    "azul": {"cash": {"init": 10, "min": 0, "max": 50}},
                    "azul-2": {"cash": {"init": 10, "min": 0, "max": 50}}
                },
                "equipos": malo
            });
            let mundo = cargar_stocks("lab", crate::Mundo::nuevo(7), &valor).unwrap();
            assert!(cargar_equipos("lab", mundo, &valor).is_err());
        }

        // Sin `equipos`, cada bando es su propio equipo.
        let valor = serde_json::json!({
            "stocks": {"azul": {}, "azul-2": {}}
        });
        let mundo = cargar_stocks("lab", crate::Mundo::nuevo(7), &valor)
            .and_then(|m| cargar_equipos("lab", m, &valor))
            .unwrap();
        assert_eq!(mundo.equipo_de_bando("azul-2"), "azul-2");
        assert!(!mundo.mismo_equipo(Some("azul"), Some("azul-2")));
    }

    #[test]
    fn count_por_bando_es_identidad_exacta_aunque_haya_equipo() {
        let ruta = std::env::temp_dir().join(format!("mvsr-count-equipo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        std::fs::write(
            casa.join("manifest.json"),
            r#"{
                "id":"x","engine":"mvsr","version":"0","name":"x","description":"x",
                "stocks":{"azul":{},"azul-2":{},"rojo":{}},
                "equipos":{"alianza":["azul","azul-2"],"rojo":["rojo"]},
                "spawn":{"entities":[
                    {"id":"a","pos":[0,0],"bando":"azul"},
                    {"id":"a2","pos":[1024,0],"bando":"azul-2"},
                    {"id":"r","pos":[2048,0],"bando":"rojo"}
                ]}
            }"#,
        )
        .unwrap();
        let manifiesto = cargar(&ruta, "x").expect("carga equipos");
        let cuenta = |bando: &str, gte: i32| crate::vocabulario::events::Condition::Count {
            mob: None,
            bando: Some(bando.to_string()),
            gte: Some(gte),
            lte: None,
            radius: None,
            area: None,
            de: None,
            mas_cerca_de: None,
            que_de: None,
        };
        assert!(manifiesto.mundo.cumple(&cuenta("azul", 1)));
        assert!(!manifiesto.mundo.cumple(&cuenta("azul", 2)));
        assert!(manifiesto.mundo.cumple(&cuenta("azul-2", 1)));
        assert!(!manifiesto.mundo.cumple(&cuenta("azul-2", 2)));
        assert!(manifiesto.mundo.cumple(&cuenta("rojo", 1)));
        assert!(!manifiesto.mundo.cumple(&cuenta("rojo", 2)));
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn un_bando_no_declarado_es_error_duro() {
        let valor = serde_json::json!({"stocks": {"azul": {}}});
        let mut mundo = cargar_stocks("lab", crate::Mundo::nuevo(7), &valor).unwrap();
        mundo.engendrar_def(
            crate::Pos::new(0, 0),
            (0, 0),
            "x",
            crate::Cuerpo {
                bando: Some("rojo".into()),
                ..crate::Cuerpo::nuevo()
            },
        );
        assert!(validar_bandos("lab", &mundo).is_err());
    }

    #[test]
    fn el_faro_valida_hereda_velocidad() {
        use crate::mundo::Colision;
        let base = || ProyectilJson {
            efectos: Vec::new(),
            id: "bala".into(),
            vel: 1024,
            vel_inicial: None,
            hereda_velocidad: 0,
            acel: 0,
            ttl: 10,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            rebotes: None,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            empuje_blanco: 0,
        };
        let vars = HashSet::new();
        assert!(armar_proyectil("lab", base(), &vars).is_ok());
        let mut tope = base();
        tope.hereda_velocidad = 1024;
        assert!(armar_proyectil("lab", tope, &vars).is_ok());
        let mut fuera = base();
        fuera.hereda_velocidad = 1025;
        let error = armar_proyectil("lab", fuera, &vars).expect_err("herencia fuera de rango");
        assert!(error.to_string().contains("hereda_velocidad"), "{error}");
        let mut negativa = base();
        negativa.hereda_velocidad = -1;
        assert!(armar_proyectil("lab", negativa, &vars).is_err());
    }

    #[test]
    fn raiz_y_spawn_rechazan_claves_desconocidas_y_tipos_malos() {
        let ruta = std::env::temp_dir().join(format!("mvsr-manifiesto-cerrado-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let escribir = |extra_raiz: &str, campos_entidad: &str| {
            std::fs::write(
                casa.join("manifest.json"),
                format!(
                    r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x"{extra_raiz},"spawn":{{"entities":[{{"id":"a","pos":[0,0]{campos_entidad}}}]}}}}"#
                ),
            )
            .unwrap();
        };
        escribir(r#","clave_inventada":true"#, "");
        let error = cargar(&ruta, "x").err().expect("clave raíz desconocida");
        assert!(error.to_string().contains("clave desconocida"), "{error}");
        escribir(r#","tick_hz":"20""#, "");
        let error = cargar(&ruta, "x").err().expect("tick_hz texto");
        assert!(error.to_string().contains("tick_hz"), "{error}");
        escribir(r#","tick_hz":0"#, "");
        let error = cargar(&ruta, "x").err().expect("tick_hz cero");
        assert!(error.to_string().contains("tick_hz"), "{error}");
        escribir(r#","seed":"x""#, "");
        let error = cargar(&ruta, "x").err().expect("seed texto");
        assert!(error.to_string().contains("seed"), "{error}");
        escribir("", r#","velmax":3"#);
        let error = cargar(&ruta, "x").err().expect("campo desconocido en spawn");
        assert!(format!("{error:#}").contains("velmax"), "{error:#}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn el_faro_valida_efecto_de_item_sobre_y_cercania() {
        let ruta = std::env::temp_dir().join(format!(
            "mvsr-item-efecto-cercania-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(casa.join("maps")).unwrap();
        std::fs::write(casa.join("maps/x.map"), "..\n..\n").unwrap();
        let manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "mapa": "maps/x.map",
            "tiles": {
                "piso": {},
                "muro": { "blocks": true }
            },
            "tile_ids": { ".": "piso", "#": "muro" },
            "items": {
                "bebida": {
                    "name": "Bebida",
                    "efecto": {
                        "id": "prisa",
                        "duracion_ticks": 20,
                        "modificadores": [{ "stat": "vel_max", "op": "mult", "valor": 1200 }]
                    }
                },
                "barricada": {
                    "name": "Barricada",
                    "uso": {
                        "rango": 2,
                        "sobre": ["piso"],
                        "efectos": [{ "action": "set_tile", "tile": "muro" }]
                    }
                },
                "bidon": {
                    "name": "Bidón",
                    "usar_cerca_defs": ["carro", "moto"],
                    "usar_cerca_radio": 2
                },
                "portal": {
                    "name": "Portal",
                    "uso": {
                        "rango": 1,
                        "efectos": [{ "action": "engendrar", "def": "carro" }]
                    }
                }
            },
            "plantillas": [
                { "id": "carro", "pos": [512, 512] },
                { "id": "moto", "pos": [512, 512] }
            ],
            "spawn": { "entities": [] }
        });
        let escribir = |m: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), m.to_string()).unwrap();
        };
        escribir(&manifiesto);
        mapa_mvsr::compilar_directorio(&ruta).expect("compila el mapa base");
        let cargado = cargar(&ruta, "x").expect("ítems con efecto, sobre y cercanía cargan");
        assert!(cargado.mundo.efectos_item.contains_key("bebida"));
        assert!(cargado.mundo.cercania_item.contains_key("bidon"));

        let mut malo = manifiesto.clone();
        malo["items"]["bebida"]["efecto"] = serde_json::json!({
            "id": "vacio", "duracion_ticks": 20
        });
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("efecto vacío es error");
        assert!(
            format!("{error:#}").contains("sin `ops` ni `modificadores`"),
            "{error:#}"
        );

        let mut malo = manifiesto.clone();
        malo["items"]["bebida"]["efecto"]["duracion_ticks"] = serde_json::json!(0);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("duración cero es error");
        assert!(format!("{error:#}").contains("duracion_ticks"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["items"]["bebida"]["efecto"]["grupo"] = serde_json::json!(" ");
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("grupo vacío es error");
        assert!(format!("{error:#}").contains("grupo"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["items"]["bebida"]["efecto"]["ops"] = serde_json::json!([
            { "tipo": "dano", "cantidad": 1, "canal": " " }
        ]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("canal vacío es error");
        assert!(format!("{error:#}").contains("canal"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["items"]["portal"]["uso"]["sobre"] = serde_json::json!(["piso"]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("sobre con engendrar es error");
        assert!(format!("{error:#}").contains("solo vale"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["items"]["barricada"]["uso"]["sobre"] = serde_json::json!([" "]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("sobre vacío es error");
        assert!(format!("{error:#}").contains("tile vacío"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["items"]["barricada"]["uso"]["sobre"] = serde_json::json!([]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("sobre lista vacía es error");
        assert!(
            format!("{error:#}").contains("sobre") && format!("{error:#}").contains("vacía"),
            "{error:#}"
        );

        let mut malo = manifiesto.clone();
        malo["items"]["barricada"]["uso"]["sobre"] = serde_json::json!(["fantasma"]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("sobre inexistente es error");
        assert!(format!("{error:#}").contains("fantasma"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["items"]["bidon"]["usar_cerca_defs"] = serde_json::json!(["fantasma"]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("cerca defs inexistente es error");
        assert!(format!("{error:#}").contains("usar_cerca_defs"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["items"]["bidon"]["usar_cerca_defs"] = serde_json::json!([]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("cerca defs lista vacía es error");
        assert!(
            format!("{error:#}").contains("usar_cerca_defs")
                && format!("{error:#}").contains("vacía"),
            "{error:#}"
        );

        for vacia in ["", " "] {
            let mut malo = manifiesto.clone();
            malo["items"]["bidon"]["usar_cerca_defs"] = serde_json::json!([vacia]);
            escribir(&malo);
            let error = cargar(&ruta, "x").err().expect("cerca def vacía es error");
            assert!(
                format!("{error:#}").contains("usar_cerca_defs")
                    && format!("{error:#}").contains("def vacía"),
                "{error:#}"
            );
        }

        let mut malo = manifiesto.clone();
        malo["items"]["bidon"]
            .as_object_mut()
            .unwrap()
            .remove("usar_cerca_defs");
        malo["items"]["bidon"]["usar_cerca_radio"] = serde_json::json!(0);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("radio cero sin defs es error");
        assert!(format!("{error:#}").contains("usar_cerca_radio"), "{error:#}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    #[test]
    fn modificadores_globales_validan_y_cargan() {
        let ruta = std::env::temp_dir().join(format!(
            "mvsr-modificadores-globales-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "vars": { "clima": { "init": 0, "min": 0, "max": 2 } },
            "stocks": { "comun": {} },
            "modificadores_globales": [
                {
                    "cuando": { "cond": "var", "var": "clima", "gte": 1 },
                    "aplica": "avanza",
                    "modificadores": [
                        { "stat": "vel_max", "op": "mult", "valor": 870 }
                    ]
                },
                {
                    "cuando": { "cond": "var", "var": "clima", "gte": 2 },
                    "aplica": "pies",
                    "bandos": ["comun"],
                    "modificadores": [
                        { "stat": "agilidad", "op": "add", "valor": -100 }
                    ]
                },
                {
                    "cuando": { "cond": "var", "var": "clima", "gte": 2 },
                    "aplica": "todos",
                    "modificadores": [
                        { "stat": "hp_max", "op": "add", "valor": 5 }
                    ]
                }
            ],
            "spawn": { "entities": [{ "id": "jugador", "pos": [512, 512] }] }
        });
        let escribir = |m: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), m.to_string()).unwrap();
        };
        escribir(&manifiesto);
        let cargado = cargar(&ruta, "x").expect("modificadores globales válidos cargan");
        assert_eq!(cargado.mundo.modificadores_globales().len(), 3);

        let mut malo = manifiesto.clone();
        malo["modificadores_globales"] = serde_json::json!([]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("lista vacía es error");
        assert!(format!("{error:#}").contains("vacío"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["modificadores_globales"][0]["modificadores"] = serde_json::json!([]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("regla sin modificadores es error");
        assert!(format!("{error:#}").contains("sin modificadores"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["modificadores_globales"][0]["cuando"] =
            serde_json::json!({ "cond": "count", "mob": "jugador", "gte": 1 });
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("count en cuando es error");
        assert!(format!("{error:#}").contains("count"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["modificadores_globales"][0]["cuando"] =
            serde_json::json!({ "cond": "var", "var": "fantasma", "gte": 1 });
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("var desconocida es error");
        assert!(format!("{error:#}").contains("fantasma"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["modificadores_globales"][1]["bandos"] = serde_json::json!(["fantasma"]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("bando desconocido es error");
        assert!(format!("{error:#}").contains("fantasma"), "{error:#}");

        let mut malo = manifiesto.clone();
        malo["modificadores_globales"][1]["bandos"] = serde_json::json!([]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("bandos vacío es error");
        assert!(
            format!("{error:#}").contains("bandos") && format!("{error:#}").contains("vacía"),
            "{error:#}"
        );

        let mut malo = manifiesto.clone();
        let regla = manifiesto["modificadores_globales"][0].clone();
        malo["modificadores_globales"] = serde_json::json!(vec![regla; 65]);
        escribir(&malo);
        let error = cargar(&ruta, "x").err().expect("más de 64 reglas es error");
        assert!(format!("{error:#}").contains("64"), "{error:#}");
        let _ = std::fs::remove_dir_all(&ruta);
    }

    fn revisar_efectos_de_schema(schema: &serde_json::Value) -> (usize, usize) {
        let mut pendientes = vec![schema];
        let mut efectos = 0;
        let mut referencias = 0;
        while let Some(valor) = pendientes.pop() {
            match valor {
                serde_json::Value::Object(mapa) => {
                    if mapa.get("$ref").and_then(serde_json::Value::as_str)
                        == Some("#/$defs/efecto")
                    {
                        referencias += 1;
                    }
                    let tiene_duracion = mapa
                        .get("required")
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|requeridos| {
                            requeridos.iter().any(|valor| valor.as_str() == Some("duracion_ticks"))
                        });
                    let propiedades = mapa.get("properties");
                    let es_efecto = tiene_duracion
                        && propiedades.is_some_and(|props| {
                            props.get("ops").is_some() && props.get("modificadores").is_some()
                        });
                    if es_efecto {
                        efectos += 1;
                        let props = propiedades.expect("properties comprobadas");
                        assert_eq!(
                            props["grupo"]["minLength"],
                            serde_json::json!(1),
                            "todo efecto canónico rechaza `grupo` vacío"
                        );
                        assert_eq!(
                            props["inmediato"]["type"],
                            serde_json::json!("boolean"),
                            "todo efecto canónico declara `inmediato`"
                        );
                        let one_of = props["ops"]["items"]["oneOf"]
                            .as_array()
                            .expect("el efecto canónico condiciona `ops` por tipo");
                        assert_eq!(
                            one_of.len(),
                            3,
                            "oneOf debe tener las tres variantes de op"
                        );
                        let mut tipos = Vec::new();
                        for rama in one_of {
                            assert_eq!(rama["additionalProperties"], serde_json::json!(false));
                            let tipo = rama["properties"]["tipo"]["const"]
                                .as_str()
                                .expect("cada rama declara `tipo` const");
                            tipos.push(tipo);
                            if tipo == "dano" {
                                assert_eq!(
                                    rama["properties"]["canal"]["minLength"],
                                    serde_json::json!(1),
                                    "el canal de daño no puede ser vacío"
                                );
                            }
                            let mut props_rama: Vec<&str> = rama["properties"]
                                .as_object()
                                .expect("properties")
                                .keys()
                                .map(String::as_str)
                                .collect();
                            props_rama.sort_unstable();
                            let mut req_rama: Vec<&str> = rama["required"]
                                .as_array()
                                .expect("required")
                                .iter()
                                .filter_map(serde_json::Value::as_str)
                                .collect();
                            req_rama.sort_unstable();
                            match tipo {
                                "dano" => {
                                    assert_eq!(props_rama, vec!["canal", "cantidad", "tipo"]);
                                    assert_eq!(req_rama, vec!["cantidad", "tipo"]);
                                }
                                "cura" => {
                                    assert_eq!(props_rama, vec!["cantidad", "tipo"]);
                                    assert_eq!(req_rama, vec!["cantidad", "tipo"]);
                                }
                                "add_var" => {
                                    assert_eq!(props_rama, vec!["tipo", "value", "var"]);
                                    assert_eq!(req_rama, vec!["tipo", "value", "var"]);
                                }
                                otro => panic!("variante de op inesperada: {otro}"),
                            }
                        }
                        tipos.sort_unstable();
                        assert_eq!(tipos, vec!["add_var", "cura", "dano"]);
                        let mods = &props["modificadores"]["items"];
                        assert_eq!(mods["additionalProperties"], serde_json::json!(false));
                        let mods_props = &mods["properties"];
                        assert_eq!(
                            mods_props["stat"]["enum"],
                            serde_json::json!(["vel_max", "agilidad", "fric", "hp_max", "radio"]),
                            "el efecto canónico cierra `stat`"
                        );
                        assert_eq!(
                            mods_props["op"]["enum"],
                            serde_json::json!(["add", "mult"]),
                            "el efecto canónico cierra `op`"
                        );
                    }
                    pendientes.extend(mapa.values());
                }
                serde_json::Value::Array(arreglo) => pendientes.extend(arreglo.iter()),
                _ => {}
            }
        }
        (efectos, referencias)
    }

    #[test]
    fn schema_raiz_coincide_con_las_claves_del_faro() {
        let ruta = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/schemas/mvsr-manifest.schema.json");
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(ruta).expect("schema")).expect("json");
        assert_eq!(
            schema["additionalProperties"],
            serde_json::json!(false),
            "la raíz del schema es cerrada"
        );
        let propiedades: Vec<&str> = schema["properties"]
            .as_object()
            .expect("properties")
            .keys()
            .map(String::as_str)
            .collect();
        let mut esperadas = CLAVES_RAIZ.to_vec();
        esperadas.sort_unstable();
        let mut reales = propiedades;
        reales.sort_unstable();
        assert_eq!(esperadas, reales, "schema y CLAVES_RAIZ no divergen");
        assert!(
            schema["properties"]["_comentario"].is_object(),
            "el schema admite el comentario de autoría en la raíz"
        );

        assert!(
            schema["$defs"]["accionVarEvento"]["properties"]["scope"].is_object(),
            "eventos admite add_var con scope propio"
        );
        assert!(
            schema["$defs"]["efecto"]["properties"]["inmediato"].is_object(),
            "el EfectoDef canónico declara `inmediato`"
        );
        let ataque_torreta = &schema["$defs"]["torreta"]["properties"]["ataque"]["properties"];
        assert_eq!(
            ataque_torreta["politica_blanco"]["enum"],
            serde_json::json!(["hostiles", "aliados", "todos"]),
            "el ataque declara la política única de blanco"
        );
        assert!(ataque_torreta.get("admite_mismo_bando").is_none());
        assert!(ataque_torreta.get("solo_mismo_bando").is_none());
        assert_eq!(
            ataque_torreta["area"]["properties"]["politica_blanco"]["enum"],
            serde_json::json!(["hostiles", "aliados", "todos"]),
            "el override de área declara la política única"
        );
        assert!(
            schema["properties"]["proyectiles"]["items"]["properties"]["efectos"].is_object(),
            "las plantillas de proyectil declaran sus efectos de impacto"
        );
        assert!(
            ataque_torreta["engendra"].is_object(),
            "el ataque declara `engendra`"
        );
        assert!(
            ataque_torreta["sin_los"].is_object(),
            "el ataque declara `sin_los`"
        );
        assert!(
            schema["$defs"]["torreta"]["properties"]["ataque"]["allOf"]
                .as_array()
                .is_some_and(|reglas| !reglas.is_empty()),
            "el schema restringe `sin_los`/`engendra` al ataque instantáneo"
        );
        assert!(
            schema["properties"]["items"]["additionalProperties"]["properties"]["ataque"]
                ["allOf"]
                .as_array()
                .is_some_and(|reglas| !reglas.is_empty()),
            "el ataque de ítem también restringe `sin_los`/`engendra`"
        );
        assert!(
            schema["$defs"]["objetivo"]["anyOf"][1]["properties"]["radio_sin_los"].is_object(),
            "el selector declara `radio_sin_los`"
        );
        assert!(
            schema["properties"]["spawn"]["properties"]["entities"]["items"]["properties"]
                ["percibe"]["properties"]["radio_sin_los"]
                .is_object(),
            "la percepción declara `radio_sin_los`"
        );
    }

    #[test]
    fn efecto_inmediato_rechaza_ops_vacias_y_modificadores() {
        use crate::mundo::EfectoDef;
        let parsear = |valor: serde_json::Value| -> EfectoDef {
            serde_json::from_value(valor).expect("EfectoDef válido")
        };
        let valido = parsear(serde_json::json!({
            "id": "curar_ya",
            "duracion_ticks": 1,
            "inmediato": true,
            "ops": [{ "tipo": "cura", "cantidad": 2 }]
        }));
        validar_efectos("x", "prueba", &[valido]).expect("inmediato con ops es válido");

        let sin_ops = parsear(serde_json::json!({
            "id": "vacio",
            "duracion_ticks": 1,
            "inmediato": true
        }));
        let error = validar_efectos("x", "prueba", &[sin_ops]).unwrap_err();
        assert!(
            error.to_string().contains("inmediato") && error.to_string().contains("ops"),
            "{error}"
        );

        let con_mods = parsear(serde_json::json!({
            "id": "no_instantaneo",
            "duracion_ticks": 1,
            "inmediato": true,
            "ops": [{ "tipo": "cura", "cantidad": 2 }],
            "modificadores": [{ "stat": "vel_max", "op": "add", "valor": 10 }]
        }));
        let error = validar_efectos("x", "prueba", &[con_mods]).unwrap_err();
        assert!(
            error.to_string().contains("modificadores"),
            "un modificador exige estado temporal: {error}"
        );
    }

    #[test]
    fn armar_proyectil_valida_efectos_de_impacto_y_area_solo_efectos() {
        use crate::mundo::Colision;
        let base = || ProyectilJson {
            id: "dardo".into(),
            vel: 1024,
            vel_inicial: None,
            hereda_velocidad: 0,
            acel: 0,
            ttl: 20,
            danio: 0,
            canal: None,
            radio: 64,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            rebotes: None,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: vec![serde_json::from_value(serde_json::json!({
                "id": "curar",
                "duracion_ticks": 1,
                "inmediato": true,
                "ops": [{ "tipo": "cura", "cantidad": 3 }]
            })).unwrap()],
            empuje_blanco: 0,
        };
        let vars = HashSet::new();
        let def = armar_proyectil("lab", base(), &vars).expect("proyectil de curación válido");
        assert_eq!(def.danio, 0);
        assert_eq!(def.efectos.len(), 1);
        assert!(def.efectos[0].inmediato);

        let mut invalido = base();
        invalido.efectos[0].ops.clear();
        let error = armar_proyectil("lab", invalido, &vars).unwrap_err();
        assert!(error.to_string().contains("inmediato"), "{error}");

        let mut solo_area = base();
        solo_area.efectos.clear();
        solo_area.al_expirar = Some(serde_json::from_value(serde_json::json!({
            "radio": 1024,
            "danio": 0,
            "efectos": [{
                "id": "aura",
                "duracion_ticks": 4,
                "cada_ticks": 2,
                "ops": [{ "tipo": "cura", "cantidad": 1 }]
            }]
        })).unwrap());
        armar_proyectil("lab", solo_area, &vars)
            .expect("un área con danio 0 y solo efectos es válida");
    }

    #[test]
    fn el_faro_valida_rebotes_y_granada_temporizada() {
        use crate::mundo::{Colision, DanioCelda, FalloffArea, ImpactoArea};
        let vars = HashSet::from(["vida".to_string()]);
        let base = || ProyectilJson {
            efectos: Vec::new(),
            id: "granada".into(),
            vel: 1024,
            vel_inicial: None,
            hereda_velocidad: 0,
            acel: 0,
            ttl: 40,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 90,
            colision: Colision::Todo,
            rebotes: Some(4),
            al_expirar: Some(ImpactoArea {
                radio: 2048,
                danio: 10,
                celdas: None,
                falloff: Some(FalloffArea { piso: 40 }),
                dominios_ataque: None,
                politica_blanco: None,
                efectos: vec![],
                bloquea: false,
                empuje_blanco: 0,
                detona_al_impactar: false,
            }),
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            al_impactar: None,
            empuje_blanco: 0,
        };
        let def = armar_proyectil("lab", base(), &vars).expect("granada temporizada válida");
        assert_eq!(def.rebotes, 4);
        assert_eq!(def.danio, 0);

        let mut clasica = base();
        clasica.al_expirar = None;
        clasica.danio = 4;
        clasica.rebotes = Some(1);
        let def = armar_proyectil("lab", clasica, &vars).expect("rebote clásico válido");
        assert_eq!(def.rebotes, 1);
        assert_eq!(def.danio, 4);

        let mut cero = base();
        cero.rebotes = Some(0);
        let error = armar_proyectil("lab", cero, &vars).unwrap_err();
        assert!(error.to_string().contains("rebotes"), "{error}");

        let mut nueve = base();
        nueve.rebotes = Some(9);
        let error = armar_proyectil("lab", nueve, &vars).unwrap_err();
        assert!(error.to_string().contains("rebotes"), "{error}");

        let mut no_todo = base();
        no_todo.colision = Colision::SoloObjetivo;
        let error = armar_proyectil("lab", no_todo, &vars).unwrap_err();
        assert!(error.to_string().contains("rebotes"), "{error}");

        let mut guiado = base();
        guiado.guiado = Some(64);
        let error = armar_proyectil("lab", guiado, &vars).unwrap_err();
        assert!(error.to_string().contains("rebotes"), "{error}");

        let mut punto = base();
        punto.punto_llegada = true;
        let error = armar_proyectil("lab", punto, &vars).unwrap_err();
        assert!(error.to_string().contains("rebotes"), "{error}");

        let mut impactar = base();
        impactar.al_impactar = Some(DanioCelda {
            var: "vida".into(),
            danio: 1,
            canal: None,
        });
        let error = armar_proyectil("lab", impactar, &vars).unwrap_err();
        assert!(error.to_string().contains("rebotes"), "{error}");

        let mut con_danio = base();
        con_danio.danio = 1;
        let error = armar_proyectil("lab", con_danio, &vars).unwrap_err();
        assert!(error.to_string().contains("danio"), "{error}");

        let mut clasica_sin_danio = base();
        clasica_sin_danio.al_expirar = None;
        clasica_sin_danio.danio = 0;
        let error = armar_proyectil("lab", clasica_sin_danio, &vars).unwrap_err();
        assert!(error.to_string().contains("danio"), "{error}");

        let mut detona = base();
        detona.rebotes = None;
        detona.al_expirar.as_mut().unwrap().detona_al_impactar = true;
        let def = armar_proyectil("lab", detona, &vars)
            .expect("detonación al impacto con colisión total y sin rebotes");
        assert!(def.al_expirar.unwrap().detona_al_impactar);

        let mut detona_con_rebotes = base();
        detona_con_rebotes
            .al_expirar
            .as_mut()
            .unwrap()
            .detona_al_impactar = true;
        let error = armar_proyectil("lab", detona_con_rebotes, &vars).unwrap_err();
        assert!(
            error.to_string().contains("detona_al_impactar")
                && error.to_string().contains("rebotes"),
            "{error}"
        );

        let mut detona_sin_todo = base();
        detona_sin_todo.rebotes = None;
        detona_sin_todo.colision = Colision::SoloObjetivo;
        detona_sin_todo
            .al_expirar
            .as_mut()
            .unwrap()
            .detona_al_impactar = true;
        let error = armar_proyectil("lab", detona_sin_todo, &vars).unwrap_err();
        assert!(
            error.to_string().contains("detona_al_impactar"),
            "{error}"
        );
    }
}

#[cfg(test)]
mod pruebas_propio {
    use super::*;

    #[test]
    fn condicion_propia_en_cron_y_fin_exige_jugador_y_var_de_entidad() {
        let ruta = std::env::temp_dir().join("mvsr-propio-cond");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "spawn": {
                "entities": [{
                    "id": "jugador", "pos": [0, 0],
                    "vars": { "hambre": { "init": 50, "min": 0, "max": 100 } }
                }]
            },
            "jugador": "jugador",
            "cron": [{
                "cada_ticks": 1,
                "cuando": { "cond": "var", "var": "hambre", "lte": 20, "scope": "propio" },
                "hacer": [{ "action": "add_var", "var": "hambre", "value": -1, "scope": "propio" }]
            }],
            "fin": {
                "derrota": {
                    "cuando": { "cond": "var", "var": "hambre", "lte": 0, "scope": "propio" },
                    "mensaje": "te moriste de hambre"
                }
            }
        });
        let escribir = |m: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), m.to_string()).unwrap();
        };
        escribir(&manifiesto);
        assert!(cargar(&ruta, "x").is_ok(), "condición propia válida carga");

        manifiesto["cron"][0]["cuando"]["var"] = serde_json::json!("no_existe");
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("var propia inexistente");
        assert!(
            error.to_string().contains("no_existe") && error.to_string().contains("propio"),
            "{error}"
        );

        manifiesto["cron"][0]["cuando"]["var"] = serde_json::json!("hambre");
        manifiesto["fin"]["derrota"]["cuando"]["var"] = serde_json::json!("no_existe");
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("fin propio inexistente");
        assert!(error.to_string().contains("no_existe"), "{error}");

        manifiesto["fin"]["derrota"]["cuando"]["var"] = serde_json::json!("hambre");
        manifiesto.as_object_mut().unwrap().remove("jugador");
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("propia sin jugador");
        assert!(
            error.to_string().contains("jugador") || error.to_string().contains("propio"),
            "{error}"
        );
        let _ = std::fs::remove_dir_all(&ruta);
    }
}

#[cfg(test)]
mod pruebas_campo {
    use super::*;

    #[test]
    fn campo_exige_radio_cadencia_y_efectos_y_traspasable_carga() {
        let ruta = std::env::temp_dir().join("mvsr-campo-validacion");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "vars": { "frio": { "init": 0, "min": 0, "max": 100 } },
            "spawn": {
                "entities": [
                    {
                        "id": "nube", "pos": [102400, 102400],
                        "traspasable": true,
                        "campo": {
                            "radio": 2048, "cada_ticks": 5,
                            "efectos": [{
                                "id": "frio", "duracion_ticks": 20, "cada_ticks": 5,
                                "ops": [{ "tipo": "add_var", "var": "frio", "value": 1 }]
                            }]
                        }
                    },
                    { "id": "jugador", "pos": [0, 0] }
                ]
            },
            "jugador": "jugador"
        });
        let escribir = |m: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), m.to_string()).unwrap();
        };
        escribir(&manifiesto);
        assert!(cargar(&ruta, "x").is_ok(), "campo y traspasable válidos cargan");

        manifiesto["spawn"]["entities"][0]["campo"]["radio"] = serde_json::json!(0);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("radio 0");
        assert!(error.to_string().contains("radio"), "{error}");

        manifiesto["spawn"]["entities"][0]["campo"]["radio"] = serde_json::json!(2048);
        manifiesto["spawn"]["entities"][0]["campo"]["cada_ticks"] = serde_json::json!(0);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("cada_ticks 0");
        assert!(error.to_string().contains("cada_ticks"), "{error}");

        manifiesto["spawn"]["entities"][0]["campo"]["cada_ticks"] = serde_json::json!(5);
        manifiesto["spawn"]["entities"][0]["campo"]["efectos"] = serde_json::json!([]);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("sin efectos");
        assert!(error.to_string().contains("efectos"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }
}

#[cfg(test)]
mod pruebas_guardas_propias {
    use super::*;

    #[test]
    fn guardas_de_torreta_y_emisor_aceptan_scope_propio_de_su_cuerpo() {
        let ruta = std::env::temp_dir().join("mvsr-guardas-propias");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "spawn": {
                "entities": [{
                    "id": "torre", "pos": [1024, 1024],
                    "vars": { "energia": { "init": 5, "min": 0, "max": 10 } },
                    "torretas": [{
                        "offset": [0, 0],
                        "cuando": { "cond": "var", "var": "energia", "gte": 1, "scope": "propio" }
                    }],
                    "contenedores": {
                        "mano": {
                            "equipo": true,
                            "max": 1,
                            "emisor": {
                                "cuando": { "cond": "var", "var": "energia", "lte": 0, "scope": "propio" }
                            }
                        }
                    }
                }]
            }
        });
        let escribir = |m: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), m.to_string()).unwrap();
        };
        escribir(&manifiesto);
        if let Err(error) = cargar(&ruta, "x") {
            panic!("guardas propias de torreta/emisor no cargan: {error}");
        }

        manifiesto["spawn"]["entities"][0]["torretas"][0]["cuando"]["var"] =
            serde_json::json!("no_existe");
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("torreta var inexistente");
        assert!(
            error.to_string().contains("no_existe") && error.to_string().contains("propio"),
            "{error}"
        );

        manifiesto["spawn"]["entities"][0]["torretas"][0]["cuando"]["var"] =
            serde_json::json!("energia");
        manifiesto["spawn"]["entities"][0]["contenedores"]["mano"]["emisor"]["cuando"]["var"] =
            serde_json::json!("no_existe");
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("emisor var inexistente");
        assert!(error.to_string().contains("no_existe"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }
}

#[cfg(test)]
mod pruebas_capas {
    use super::*;

    #[test]
    fn capas_validan_forma_var_y_elementos_de_item() {
        let ruta = std::env::temp_dir().join("mvsr-capas-faro");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "items": {
                "coraza": {
                    "name": "Coraza",
                    "capas": [{ "var": "blindaje", "canales": { "perforante": [50, 50] } }]
                }
            },
            "spawn": {
                "entities": [{
                    "id": "jugador", "pos": [1024, 1024], "hp": 20,
                    "vars": {
                        "escudo": { "init": 10, "min": 0, "max": 10 },
                        "blindaje": { "init": 10, "min": 0, "max": 10 }
                    },
                    "capas": [
                        { "var": "escudo", "canales": { "plasma": [200, 0], "default": [100, 0] } }
                    ],
                    "contenedores": { "cuerpo": { "equipo": true, "max": 1, "contents": { "coraza": 1 } } }
                }]
            }
        });
        let escribir = |m: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), m.to_string()).unwrap();
        };
        escribir(&manifiesto);
        if let Err(error) = cargar(&ruta, "x") {
            panic!("capas válidas de cuerpo e ítem no cargan: {error}");
        }

        manifiesto["spawn"]["entities"][0]["capas"][0]["var"] =
            serde_json::json!("no_existe");
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("capa var inexistente");
        assert!(error.to_string().contains("no_existe"), "{error}");
        manifiesto["spawn"]["entities"][0]["capas"][0]["var"] = serde_json::json!("escudo");

        manifiesto["spawn"]["entities"][0]["capas"][0]["canales"]["plasma"] =
            serde_json::json!([-1, 0]);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("capa negativa");
        assert!(error.to_string().contains("negativo"), "{error}");
        manifiesto["spawn"]["entities"][0]["capas"][0]["canales"]["plasma"] =
            serde_json::json!([200, 0]);

        manifiesto["items"]["coraza"]["capas"][0]["canales"]["perforante"] =
            serde_json::json!([50, -2]);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("capa de ítem negativa");
        assert!(error.to_string().contains("negativo"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }
}

#[cfg(test)]
mod pruebas_empuje_y_cron_def {
    use super::*;

    #[test]
    fn faro_valida_empuje_blanco_y_destinatario_cron_por_def() {
        let ruta = std::env::temp_dir().join("mvsr-b5-b7-faro");
        let _ = std::fs::remove_dir_all(&ruta);
        let casa = ruta.join("labs").join("x");
        std::fs::create_dir_all(&casa).unwrap();
        let mut manifiesto = serde_json::json!({
            "id": "x", "engine": "mvsr", "version": "0", "name": "x", "description": "x",
            "jugador": "jugador",
            "vars": { "global": { "init": 0, "min": 0, "max": 10 } },
            "proyectiles": [{
                "id": "pelota", "vel": 2048, "ttl": 20, "danio": 1, "radio": 128,
                "colision": "todo", "empuje_blanco": 1024,
                "al_expirar": { "radio": 2048, "danio": 0, "empuje_blanco": -512 }
            }],
            "spawn": {
                "entities": [
                    { "id": "jugador", "pos": [0, 0], "hp": 10 },
                    {
                        "id": "soldado", "pos": [1, 1], "hp": 10,
                        "vars": { "mana": { "init": 0, "min": 0, "max": 10 } }
                    },
                    {
                        "id": "torre", "pos": [2, 1], "hp": 10,
                        "torretas": [{
                            "offset": [0, 0],
                            "ataque": {
                                "id": "golpe", "tipo": "instantaneo",
                                "alcance": 4096, "cadencia": 5, "danio": 1,
                                "empuje_blanco": 2048,
                                "area": { "radio": 1024, "danio": 0, "empuje_blanco": 512 },
                                "centro": "objetivo"
                            }
                        }]
                    }
                ]
            },
            "cron": [{
                "cada_ticks": 1,
                "destinatario": "soldado",
                "hacer": [
                    { "action": "heal", "amount": 2 },
                    { "action": "damage", "amount": 1 },
                    { "action": "affect_area", "dx": 1, "dy": 0, "radius": 2,
                      "effects": [{ "effect": "damage", "amount": 1 }] },
                    { "action": "add_var", "var": "mana", "value": 1, "scope": "propio" },
                    { "action": "set_var", "var": "mana", "value": 5, "scope": "propio" }
                ]
            }]
        });
        let escribir = |m: &serde_json::Value| {
            std::fs::write(casa.join("manifest.json"), m.to_string()).unwrap();
        };
        escribir(&manifiesto);
        let cargado = cargar(&ruta, "x").expect("manifiesto con empuje y cron por def carga");
        assert_eq!(cargado.mundo.plantillas_proy[0].empuje_blanco, 1024);
        assert_eq!(
            cargado.mundo.plantillas_proy[0]
                .al_expirar
                .as_ref()
                .unwrap()
                .empuje_blanco,
            -512
        );
        let ataque = cargado.mundo.spawn_defs()["torre"].torretas[0]
            .ataque
            .as_ref()
            .unwrap();
        assert_eq!(ataque.empuje_blanco, 2048);
        assert_eq!(
            ataque.area.as_ref().unwrap().empuje_blanco,
            512
        );
        assert_eq!(
            cargado.mundo.cron()[0].destinatario,
            crate::mundo::DestinatarioCron::Def("soldado".into())
        );
        // Sin `jugador`, el destinatario def alcanza para heal/damage/area/vars.
        manifiesto.as_object_mut().unwrap().remove("jugador");
        escribir(&manifiesto);
        cargar(&ruta, "x").expect("sin asiento pero con destinatario def carga");

        // Destinatario desconocido o vacío: error duro.
        manifiesto["cron"][0]["destinatario"] = serde_json::json!("no_existe");
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("destinatario desconocido");
        assert!(error.to_string().contains("destinatario"), "{error}");
        manifiesto["cron"][0]["destinatario"] = serde_json::json!("");
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("destinatario vacío");
        assert!(error.to_string().contains("destinatario"), "{error}");
        manifiesto["cron"][0]["destinatario"] = serde_json::json!("soldado");

        // Cotas ±8192 en proyectil, ataque y área.
        manifiesto["proyectiles"][0]["empuje_blanco"] = serde_json::json!(8193);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("proyectil fuera de cota");
        assert!(error.to_string().contains("empuje_blanco"), "{error}");
        manifiesto["proyectiles"][0]["empuje_blanco"] = serde_json::json!(1024);

        manifiesto["proyectiles"][0]["al_expirar"]["empuje_blanco"] = serde_json::json!(-8193);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("área fuera de cota");
        assert!(error.to_string().contains("empuje_blanco"), "{error}");
        manifiesto["proyectiles"][0]["al_expirar"]["empuje_blanco"] = serde_json::json!(-512);

        manifiesto["spawn"]["entities"][2]["torretas"][0]["ataque"]["empuje_blanco"] =
            serde_json::json!(8193);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("ataque fuera de cota");
        assert!(error.to_string().contains("empuje_blanco"), "{error}");
        manifiesto["spawn"]["entities"][2]["torretas"][0]["ataque"]["empuje_blanco"] =
            serde_json::json!(2048);

        // Un ataque de proyectil no admite empuje_blanco en el ataque.
        let ataque = &mut manifiesto["spawn"]["entities"][2]["torretas"][0]["ataque"];
        ataque.as_object_mut().unwrap().remove("danio");
        ataque.as_object_mut().unwrap().remove("area");
        ataque.as_object_mut().unwrap().remove("centro");
        ataque["tipo"] = serde_json::json!("proyectil");
        ataque["proyectil"] = serde_json::json!("pelota");
        ataque["empuje_blanco"] = serde_json::json!(512);
        escribir(&manifiesto);
        let error = cargar(&ruta, "x").err().expect("proyectil con empuje en ataque");
        assert!(error.to_string().contains("empuje_blanco"), "{error}");
        let _ = std::fs::remove_dir_all(&ruta);
    }
}

#[cfg(test)]
mod pruebas_mantener {
    use super::*;

    fn manifiesto_con_reaccion(hacer: &str) -> String {
        format!(
            r#"{{"id":"x","engine":"mvsr","version":"0","name":"x","description":"x","spawn":{{"entities":[{{"id":"x","pos":[0,0],"reacciones":[{{"cuando":{{"cond":"siempre"}},"hacer":{hacer}}}]}}]}}}}"#
        )
    }

    #[test]
    fn mantener_valida_min_max_y_defaults_en_el_faro() {
        let valido = manifiesto_con_reaccion(
            r#"{"intencion":"mantener","de":"objetivo","min":1024,"max":3072}"#,
        );
        let cargado = cargar_desde_memoria("x", &valido, None).expect("mantener válido carga");
        let reacciones = &cargado.mundo.spawn_defs()["x"].reacciones;
        assert_eq!(
            reacciones[0].hacer,
            crate::mundo::Intencion::Mantener {
                de: crate::mundo::Ranura::Objetivo,
                min: 1024,
                max: 3072,
                retrocede: false,
            },
            "retrocede ausente = false"
        );

        let con_retroceso = manifiesto_con_reaccion(
            r#"{"intencion":"mantener","de":"amenaza","min":0,"max":0,"retrocede":true}"#,
        );
        cargar_desde_memoria("x", &con_retroceso, None)
            .expect("mantener con min=max=0 y retroceso carga");

        let min_negativo = manifiesto_con_reaccion(
            r#"{"intencion":"mantener","min":-1,"max":10}"#,
        );
        let error = cargar_desde_memoria("x", &min_negativo, None)
            .err()
            .expect("min negativo es error duro");
        let texto = error.to_string();
        assert!(
            texto.contains("mantener.min") && texto.contains("negativo"),
            "{texto}"
        );

        let max_menor = manifiesto_con_reaccion(
            r#"{"intencion":"mantener","min":2048,"max":1024}"#,
        );
        let error = cargar_desde_memoria("x", &max_menor, None)
            .err()
            .expect("max < min es error duro");
        let texto = error.to_string();
        assert!(
            texto.contains("mantener.max") && texto.contains("min"),
            "{texto}"
        );

        let schema: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../docs/schemas/mvsr-manifest.schema.json"),
            )
            .expect("schema"),
        )
        .expect("json");
        let hacer = &schema["properties"]["spawn"]["properties"]["entities"]["items"]
            ["properties"]["reacciones"]["items"]["properties"]["hacer"];
        let enum_intenciones = hacer["properties"]["intencion"]["enum"].as_array().unwrap();
        assert!(
            enum_intenciones.contains(&serde_json::json!("mantener")),
            "el schema declara mantener: {enum_intenciones:?}"
        );
        assert!(hacer["properties"]["min"].is_object());
        assert!(hacer["properties"]["max"].is_object());
        assert_eq!(hacer["properties"]["retrocede"]["default"], false);
    }
}
