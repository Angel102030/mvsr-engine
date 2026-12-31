//! La superficie de agencia: ofertas publicadas por actor y ejecución atómica
//! por id. El mundo publica `estado()` y el catálogo de `ofertas()`; un
//! actuador (humano, IA o script) elige y ejecuta por id con revisión
//! monotónica.
//!
//! Solo **acciones discretas** son ofertas. Mover y apuntar son intenciones
//! continuas del driver, no ofertas. El utility (`mejor_oferta`) puntúa las
//! mismas ofertas que ve el resto de actuadores y las ejecuta por el mismo
//! `ejecutar_oferta`, no por un DSL paralelo.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::mundo::{Hecho, Id, Mundo, Orden};
use crate::pos::Pos;

// ---------- Foto: digest para la revisión monótona ----------

/// Foto del mundo observable: captura digerida de lo que
/// cambia una oferta o su aplicabilidad. `tick` NO cuenta: si contara,
/// cada tick subiría la revisión. Dos mundos iguales producen la misma
/// Foto (digest de 128 bits con colisión despreciable); la igualdad se
/// usa para detectar mutaciones observables, no como prueba criptográfica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Foto {
    /// `None` = foto de cortesía previa al primer paso; `Some` = digest
    /// de 128 bits del estado observable.
    digest: Option<[u64; 2]>,
}

/// Mezclador de palabras para la Foto: cada campo entra como palabra o
/// secuencia con longitud (sin buffer intermedio ni hashes por campo).
struct FotoHash {
    a: u64,
    b: u64,
}

impl FotoHash {
    #[inline]
    fn new() -> Self {
        Self {
            a: 0xcbf29ce484222325,
            b: 0x9e3779b97f4a7c15,
        }
    }

    #[inline]
    fn word(&mut self, w: u64) {
        self.a = (self.a ^ w).wrapping_mul(0x100000001b3);
        self.b = self.b.wrapping_add(self.a);
    }

    #[inline]
    fn u8(&mut self, v: u8) {
        self.word(v as u64);
    }

    #[inline]
    fn i32(&mut self, v: i32) {
        self.word(v as u32 as u64);
    }

    #[inline]
    fn u32(&mut self, v: u32) {
        self.word(v as u64);
    }

    #[inline]
    fn i64(&mut self, v: i64) {
        self.word(v as u64);
    }

    #[inline]
    fn u64(&mut self, v: u64) {
        self.word(v);
    }

    #[inline]
    fn bytes_cuerpo(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            self.word(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let rem = chunks.remainder();
        if !rem.is_empty() {
            let w = match rem {
                [a] => *a as u64,
                [a, b] => u16::from_le_bytes([*a, *b]) as u64,
                [a, b, c] => u32::from_le_bytes([*a, *b, *c, 0]) as u64,
                [a, b, c, d] => u32::from_le_bytes([*a, *b, *c, *d]) as u64,
                [a, b, c, d, e] => u64::from_le_bytes([*a, *b, *c, *d, *e, 0, 0, 0]),
                [a, b, c, d, e, f] => u64::from_le_bytes([*a, *b, *c, *d, *e, *f, 0, 0]),
                [a, b, c, d, e, f, g] => {
                    u64::from_le_bytes([*a, *b, *c, *d, *e, *f, *g, 0])
                }
                _ => 0,
            };
            self.word(w);
        }
    }

    #[inline]
    fn bytes(&mut self, bytes: &[u8]) {
        self.word(bytes.len() as u64);
        self.bytes_cuerpo(bytes);
    }

    /// `Option<&[u8]>` con el largo y el tag en una sola palabra:
    /// `None` = 0, `Some(len)` = `(len << 1) | 1` (el largo real de un
    /// slice cabe en 63 bits).
    #[inline]
    fn opt_bytes(&mut self, bytes: Option<&[u8]>) {
        match bytes {
            Some(b) => {
                self.word(((b.len() as u64) << 1) | 1);
                self.bytes_cuerpo(b);
            }
            None => self.word(0),
        }
    }
}

/// Foto del mundo tal cual está ahora. Dos fotos iguales ⇒ mundo igual
/// en lo observable.
pub(crate) fn foto(mundo: &Mundo) -> Foto {
    let mut h = FotoHash::new();
    for e in mundo.entidades() {
        h.word(((e.id.0 as u64) << 32) | (e.rumbo as u32 as u64));
        h.word(
            ((e.pos.x as u32 as u64) << 32) | (e.pos.y as u32 as u64),
        );
        h.word(
            ((e.vel.0 as u32 as u64) << 32) | (e.vel.1 as u32 as u64),
        );
        h.opt_bytes(e.def.as_deref().map(|d| d.as_bytes()));
        let hp_word = match e.hp {
            Some(hp) => ((hp as u32 as u64) << 1) | 1,
            None => 0,
        };
        h.u64(hp_word);
        h.u64(e.vars.len() as u64);
        // 0 o 1 var no necesitan Vec+sort: el digest es el mismo y
        // ahorra una asignación por entidad y tick en ejércitos densos.
        match e.vars.len() {
            0 => {}
            1 => {
                if let Some((k, val)) = e.vars.iter().next() {
                    h.bytes(k.as_bytes());
                    h.i64(*val);
                }
            }
            _ => {
                let mut vars_ent: Vec<_> = e.vars.iter().collect();
                vars_ent.sort_unstable_by(|a, b| a.0.cmp(b.0));
                for (k, val) in vars_ent {
                    h.bytes(k.as_bytes());
                    h.i64(*val);
                }
            }
        }
        // Las bolsas no entran si están vacías: los mundos viejos
        // conservan su digest; con contenido, cualquier transferencia
        // mueve la revisión.
        if !e.contenedores.is_empty() {
            let mut bolsas: Vec<_> = e
                .contenedores
                .iter()
                .filter(|(_, bolsa)| !bolsa.is_empty())
                .collect();
            if !bolsas.is_empty() {
                h.u8(1);
                bolsas.sort_unstable_by(|a, b| a.0.cmp(b.0));
                h.u64(bolsas.len() as u64);
                for (nombre, bolsa) in bolsas {
                    h.bytes(nombre.as_bytes());
                    let mut items: Vec<_> = bolsa.iter().collect();
                    items.sort_unstable_by(|a, b| a.0.cmp(b.0));
                    h.u64(items.len() as u64);
                    for (item, cantidad) in items {
                        h.bytes(item.as_bytes());
                        h.u32(*cantidad);
                    }
                }
            }
        }
        for t in &e.torretas {
            h.word(((t.rumbo as u32 as u64) << 32) | t.cooldown as u64);
            h.i32(t.carga);
            let lock_word = match t.lock {
                Some(id) => ((id.0 as u64) << 1) | 1,
                None => 0,
            };
            h.u64(lock_word);
        }
        // Estado: bando y camino.
        h.opt_bytes(e.bando.as_deref().map(|b| b.as_bytes()));
        h.u64(e.camino.len() as u64);
        for pos in &e.camino {
            h.word(((pos.x as u32 as u64) << 32) | pos.y as u32 as u64);
        }
        h.u32(e.camino_indice);
    }
    for p in mundo.proyectiles() {
        h.i32(p.pos.x);
        h.i32(p.pos.y);
        h.i32(p.vel.0);
        h.i32(p.vel.1);
        h.u32(p.ttl);
        h.bytes(p.def_id.as_bytes());
        match p.dueño {
            Some(id) => {
                h.u8(1);
                h.u32(id.0);
            }
            None => h.u8(0),
        }
    }
    let vars_globales = mundo.vars_ref();
    h.u64(vars_globales.len() as u64);
    let mut vars: Vec<(&String, &i64)> = vars_globales.iter().collect();
    vars.sort_unstable_by(|a, b| a.0.cmp(b.0));
    for (k, val) in &vars {
        h.bytes(k.as_bytes());
        h.i64(**val);
    }
    // Stocks por bando: `revision` también los ve.
    let stocks = mundo.stocks_ref();
    let mut bandos: Vec<_> = stocks.iter().collect();
    bandos.sort_unstable_by(|a, b| a.0.cmp(b.0));
    h.u64(bandos.len() as u64);
    for (bando, valores) in bandos {
        h.bytes(bando.as_bytes());
        let mut valores: Vec<_> = valores.iter().collect();
        valores.sort_unstable_by(|a, b| a.0.cmp(b.0));
        h.u64(valores.len() as u64);
        for (stock, cantidad) in valores {
            h.bytes(stock.as_bytes());
            h.i64(*cantidad);
        }
    }
    // Casillas sparse: el override de tile, su entrada y sus
    // vars son observables; dos entradas de la misma celda son dos fichas.
    for ((x, y, entrada), casilla) in mundo.casillas() {
        h.i32(x);
        h.i32(y);
        h.u32(entrada as u32);
        match casilla.tile {
            Some(id) => {
                h.u8(1);
                h.u32(id as u32);
            }
            None => h.u8(0),
        }
        h.u64(casilla.vars.len() as u64);
        let mut vars_casilla: Vec<_> = casilla.vars.iter().collect();
        vars_casilla.sort_unstable_by(|a, b| a.0.cmp(b.0));
        for (nombre, valor) in vars_casilla {
            h.bytes(nombre.as_bytes());
            h.i64(*valor);
        }
    }
    // Drops del suelo: observables para que soltar/tomar mueva la
    // revisión; un mundo sin drops conserva el digest histórico.
    let mut drops = mundo.drops().peekable();
    if drops.peek().is_some() {
        h.u8(2);
        for ((x, y), pila) in drops {
            h.i32(x);
            h.i32(y);
            h.u64(pila.len() as u64);
            for stack in pila {
                h.bytes(stack.item.as_bytes());
                h.u32(stack.count);
            }
        }
    }
    Foto {
        digest: Some([h.a, h.b]),
    }
}

// ---------- La oferta publicada ----------

/// Audiencia de la oferta: `avatar` solo para el cuerpo
/// declarado del humano; `cualquiera` todo el mundo. `autor` llega
/// cuando existan defs de contenido (fuera de este alcance).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Audiencia {
    Avatar,
    Cualquiera,
}

impl Audiencia {
    pub fn token(self) -> &'static str {
        match self {
            Self::Avatar => "avatar",
            Self::Cualquiera => "cualquiera",
        }
    }
}

/// Objetivo explícito de la oferta: el foco se resuelve al
/// publicar, nunca al ejecutar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetRef {
    /// El propio cuerpo dueño de la oferta.
    Mismo,
    /// Otro cuerpo del mundo.
    Entidad(u32),
    /// Una posición/celda del mundo (construcción).
    Pos(Pos),
}

impl TargetRef {
    pub fn token(&self) -> String {
        match self {
            Self::Mismo => "yo".into(),
            Self::Entidad(id) => format!("cuerpo:{id}"),
            Self::Pos(pos) => format!("pos:{}:{}", pos.x, pos.y),
        }
    }
}

/// La acción ya resuelta de una oferta. El cliente sigue usando el
/// OfferId; el motor ejecuta esto sin re-parsear el id (Content 3d).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accion {
    Atacar {
        objetivo: Id,
        /// Índice de la torreta que ejecuta el ataque.
        torreta: usize,
        /// Id del ataque declarado (presentación/oferta estable).
        ataque: String,
    },
    /// Disparo libre a un punto exacto en unidades 1024: el
    /// cliente FPS manda el cursor, no el centro de la celda; el
    /// comando de celda es un atajo que arma un punto en el centro. Sin
    /// lock.
    DispararEnPunto {
        torreta: usize,
        ataque: String,
        pos: Pos,
    },
    Usar { item: String },
    /// Usar un ítem sobre una celda elegida por el cliente: el
    /// target va en el id, como `Engendrar`; no se publica una
    /// oferta por celda.
    UsarEnCelda { item: String, x: i32, y: i32 },
    Tomar {
        de: Id,
        contenedor: String,
        item: String,
    },
    /// Tomar un stack del mapa de drops de una celda. La celda
    /// está a Chebyshev 1 del actor; el ejecutor revalida.
    TomarCelda {
        x: i32,
        y: i32,
        item: String,
    },
    Depositar {
        a: Id,
        contenedor: String,
        item: String,
    },
    /// Mover un ítem a un contenedor con `equipo: true`. El
    /// contenedor viene resuelto por el catálogo; el ejecutor revalida
    /// que siga siendo de equipo y que acepte.
    Equipar { contenedor: String, item: String },
    /// Sacar un ítem de un contenedor de equipo a la bolsa `principal`.
    Desequipar { contenedor: String, item: String },
    /// Elaborar una receta de una estación: consume la bolsa
    /// `principal` del actor y produce en ella; las `vars` de la receta
    /// se aplican a la pizarra global.
    Elaborar { estacion: Id, receta: String },
    /// Engendrar una obra declarada por el actor a cambio de su var
    /// global: la posición es el objetivo de la oferta.
    Engendrar { def: String, pos: Pos },
    /// Oferta declarada por el tile de una celda: `oferta` es el
    /// id estable dentro de ese tile y las acciones operan sobre (x,y).
    Celda { x: i32, y: i32, oferta: String },
}

impl Accion {
    /// El id estable que consume el cliente: el mismo contrato de
    /// siempre, derivado de la acción.
    pub fn id(&self) -> String {
        match self {
            Self::Atacar { objetivo, torreta, ataque } => {
                format!("atacar:{ataque}:{torreta}:cuerpo:{}", objetivo.0)
            }
            Self::DispararEnPunto {
                torreta,
                ataque,
                pos,
            } => format!("disparar:{ataque}:{torreta}:px:{}:{}", pos.x, pos.y),
            Self::Usar { item } => format!("usar:{item}"),
            Self::UsarEnCelda { item, x, y } => format!("usar:{item}:pos:{x}:{y}"),
            Self::Tomar {
                de,
                contenedor,
                item,
            } => format!("tomar:cuerpo:{}:{contenedor}:{item}", de.0),
            Self::TomarCelda { x, y, item } => format!("tomar:celda:{x}:{y}:{item}"),
            Self::Depositar {
                a,
                contenedor,
                item,
            } => format!("depositar:cuerpo:{}:{contenedor}:{item}", a.0),
            Self::Equipar { contenedor, item } => format!("equipar:{contenedor}:{item}"),
            Self::Desequipar { contenedor, item } => {
                format!("desequipar:{contenedor}:{item}")
            }
            Self::Elaborar { estacion, receta } => {
                format!("elaborar:cuerpo:{}:{receta}", estacion.0)
            }
            Self::Engendrar { def, pos } => {
                format!("engendrar:{def}:pos:{}:{}", pos.x, pos.y)
            }
            Self::Celda { x, y, oferta } => format!("celda:{x}:{y}:{oferta}"),
        }
    }

    pub fn verbo(&self) -> &'static str {
        match self {
            Self::Atacar { .. } => "atacar",
            Self::DispararEnPunto { .. } => "disparar",
            Self::Usar { .. } | Self::UsarEnCelda { .. } => "usar",
            Self::Tomar { .. } => "tomar",
            Self::TomarCelda { .. } => "tomar",
            Self::Depositar { .. } => "depositar",
            Self::Equipar { .. } => "equipar",
            Self::Desequipar { .. } => "desequipar",
            Self::Elaborar { .. } => "elaborar",
            Self::Engendrar { .. } => "engendrar",
            Self::Celda { .. } => "celda",
        }
    }

    /// La proyección que ve el cliente; una sola fuente, sin un campo
    /// paralelo que pueda divergir.
    pub fn target(&self) -> TargetRef {
        match self {
            Self::Atacar { objetivo, .. } => TargetRef::Entidad(objetivo.0),
            Self::DispararEnPunto { pos, .. } => TargetRef::Pos(*pos),
            Self::Usar { .. } => TargetRef::Mismo,
            Self::UsarEnCelda { x, y, .. } => TargetRef::Pos(Pos::centro_celda(*x, *y)),
            Self::Tomar { de, .. } => TargetRef::Entidad(de.0),
            Self::TomarCelda { x, y, .. } => TargetRef::Pos(Pos::centro_celda(*x, *y)),
            Self::Depositar { a, .. } => TargetRef::Entidad(a.0),
            Self::Equipar { .. } | Self::Desequipar { .. } => TargetRef::Mismo,
            Self::Elaborar { estacion, .. } => TargetRef::Entidad(estacion.0),
            Self::Engendrar { pos, .. } => TargetRef::Pos(*pos),
            Self::Celda { x, y, .. } => TargetRef::Pos(Pos::centro_celda(*x, *y)),
        }
    }
}

/// Por qué una acción válida no se publica como ejecutable. El
/// motor manda tokens; el cliente los traduce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    SinCapacidad,
    Lleno,
    NoAcepta,
    EnCooldown,
    SinGuarda,
    SinCarga,
    SinEfecto,
    SinVar,
    SinRequisito,
    SinCoste,
    FueraDeAlcance,
    NoDisponible,
}

impl Motivo {
    pub fn token(self) -> &'static str {
        match self {
            Self::SinCapacidad => "sin_capacidad",
            Self::Lleno => "lleno",
            Self::NoAcepta => "no_acepta",
            Self::EnCooldown => "en_cooldown",
            Self::SinGuarda => "sin_guarda",
            Self::SinCarga => "sin_carga",
            Self::SinEfecto => "sin_efecto",
            Self::SinVar => "sin_var",
            Self::SinRequisito => "sin_requisito",
            Self::SinCoste => "sin_coste",
            Self::FueraDeAlcance => "fuera_de_alcance",
            Self::NoDisponible => "no_disponible",
        }
    }

    /// Códigos de `puede_recibir`/`puede_transferir`/`validar_oferta_celda`.
    fn desde_codigo(codigo: &str) -> Self {
        match codigo {
            "sin_capacidad" => Self::SinCapacidad,
            "lleno" => Self::Lleno,
            "no_acepta" => Self::NoAcepta,
            "requisito" => Self::SinRequisito,
            "no_tiene" => Self::SinCoste,
            "fuera_de_alcance" => Self::FueraDeAlcance,
            "sin_items" => Self::SinCoste,
            "sin_var" => Self::SinVar,
            _ => Self::NoDisponible,
        }
    }
}

/// Acción válida que el catálogo no publica como ejecutable. No se
/// ejecuta: el cliente la pinta con su motivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfertaBloqueada {
    pub id: String,
    pub verbo: &'static str,
    pub accion: Accion,
    pub target: Option<TargetRef>,
    pub motivo: Motivo,
    pub revision: u64,
}

impl OfertaBloqueada {
    fn nueva(accion: Accion, motivo: Motivo, revision: u64) -> Self {
        Self {
            id: accion.id(),
            verbo: accion.verbo(),
            target: Some(accion.target()),
            accion,
            motivo,
            revision,
        }
    }
}

/// Catálogo de un actor: lo ejecutable y lo que el cliente necesita
/// entender. La IA/ejecución usan solo `ejecutables`.
#[derive(Debug, Clone, Default)]
pub struct Catalogo {
    pub ejecutables: Vec<Oferta>,
    pub bloqueadas: Vec<OfertaBloqueada>,
}

/// Una oferta publicada por el mundo: handy binario a
/// pedir, sin vista — las etiquetas son del cliente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Oferta {
    pub id: String,
    pub verbo: &'static str,
    pub accion: Accion,
    pub audiencia: Audiencia,
    pub target: Option<TargetRef>,
    /// Revisión del mundo al publicar.
    pub revision: u64,
}

impl Oferta {
    fn nueva(accion: Accion, audiencia: Audiencia, revision: u64) -> Self {
        Self {
            id: accion.id(),
            verbo: accion.verbo(),
            target: Some(accion.target()),
            accion,
            audiencia,
            revision,
        }
    }
}

// ---------- El catálogo por actor ----------

/// Radio de interacción de contenedores: 3 celdas (Content 3).
const RADIO_INTERACCION: i64 = 3 * 1024;

fn en_alcance(origen: &crate::mundo::Entidad, otro: &crate::mundo::Entidad) -> bool {
    let dx = origen.pos.x as i64 - otro.pos.x as i64;
    let dy = origen.pos.y as i64 - otro.pos.y as i64;
    dx * dx + dy * dy <= RADIO_INTERACCION * RADIO_INTERACCION
}

/// Alcance de una oferta de celda: la celda del avatar o una de
/// sus 8 vecinas. Es interacción, no un radio de percepción.
const ALCANCE_CELDA: i32 = 1;

fn celda_en_alcance(origen: &crate::mundo::Entidad, x: i32, y: i32) -> bool {
    let (ox, oy) = origen.pos.celda();
    (ox - x).abs() <= ALCANCE_CELDA && (oy - y).abs() <= ALCANCE_CELDA
}

/// Claves de una bolsa en orden estable: el catálogo no puede heredar el
/// orden aleatorio de `HashMap` (dos corridas idénticas deben publicar lo
/// mismo; QA).
fn claves_ordenadas<V>(bolsa: &HashMap<String, V>) -> Vec<&str> {
    let mut claves: Vec<&str> = bolsa.keys().map(String::as_str).collect();
    claves.sort_unstable();
    claves
}

fn tiene_item(origen: &crate::mundo::Entidad, item: &str, count: u32) -> bool {
    origen.tiene_item(item, count)
}

/// Requisito de una oferta: `has_item` contra la bolsa del
/// actor y las composiciones de var global que ya evalúa el mundo.
fn cumple_requisito(
    mundo: &Mundo,
    origen: &crate::mundo::Entidad,
    condicion: &crate::vocabulario::events::Condition,
) -> bool {
    use crate::vocabulario::events::Condition;
    match condicion {
        Condition::HasItem { item, count } => tiene_item(origen, item, *count),
        Condition::Var { .. } => mundo.cumple(condicion),
        Condition::All { list } => list
            .iter()
            .all(|hija| cumple_requisito(mundo, origen, hija)),
        Condition::Any { list } => list
            .iter()
            .any(|hija| cumple_requisito(mundo, origen, hija)),
        Condition::Not { inner } => !cumple_requisito(mundo, origen, inner),
        _ => false,
    }
}

fn bolsa_alcanza(
    origen: &crate::mundo::Entidad,
    consume: &std::collections::BTreeMap<String, u32>,
) -> bool {
    consume
        .iter()
        .all(|(item, cantidad)| tiene_item(origen, item, *cantidad))
}

/// Consume un coste del inventario del actor: suma todas las
/// bolsas en orden determinista (`principal` primero). Los llamadores
/// validan antes; el núcleo compartido es `Mundo::consumir_en_bolsas`.
fn consumir_bolsa(
    mundo: &mut Mundo,
    actor: Id,
    consume: &std::collections::BTreeMap<String, u32>,
) {
    if consume.is_empty() {
        return;
    }
    let Some(entidad) = mundo.entidades.iter_mut().find(|e| e.id == actor) else {
        return;
    };
    crate::mundo::consumir_en_bolsas(&mut entidad.contenedores, consume.iter());
    // El consumido pudo ser el arma del slot: la torreta materializada
    // no puede sobrevivir sin su ítem.
    mundo.reconciliar_torretas(actor);
}

/// Valida una oferta de celda sin mutar: alcance, oferta vigente,
/// requisito, coste y acciones. Devuelve la def y el tile actual.
pub fn validar_oferta_celda(
    mundo: &Mundo,
    actor: Id,
    x: i32,
    y: i32,
    oferta_id: &str,
) -> Result<(crate::OfertaCeldaDef, u16), &'static str> {
    let origen = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .ok_or("no_registrado")?;
    if !celda_en_alcance(origen, x, y) {
        return Err("fuera_de_alcance");
    }
    let tile_id = mundo.tile_actual(x, y).ok_or("sin_progreso")?;
    let tile = mundo.tile_def(tile_id).ok_or("no_registrado")?;
    let oferta = tile
        .ofertas
        .iter()
        .find(|candidata| candidata.id == oferta_id)
        .cloned()
        .ok_or("no_registrado")?;
    if let Some(requiere) = &oferta.requiere
        && !cumple_requisito(mundo, origen, requiere)
    {
        return Err("requisito");
    }
    if !bolsa_alcanza(origen, &oferta.consume) {
        return Err("sin_items");
    }
    match &oferta.accion {
        crate::AccionOferta::VarCelda { var, set, add, entrada } => {
            if set.is_some() == add.is_some() {
                return Err("no_registrado");
            }
            // Sin `entrada` la var es de la cima (la que declara la
            // oferta); con `entrada`, de esa entrada de la pila.
            let objetivo = match entrada {
                Some(entrada) => {
                    let id = mundo.tile_en(x, y, *entrada).ok_or("no_registrado")?;
                    mundo.tile_def(id).ok_or("no_registrado")?
                }
                None => tile,
            };
            let Some(casilla) = &objetivo.casilla else {
                return Err("sin_var");
            };
            if !casilla.vars.contains_key(var) {
                return Err("sin_var");
            }
        }
        crate::AccionOferta::SetTile { tile: destino, entrada } => {
            let id = mundo.tile_id(destino).ok_or("no_registrado")?;
            match entrada {
                Some(entrada) => mundo
                    .validar_set_tile_en(x, y, *entrada, id)
                    .map_err(|_| "sin_progreso")?,
                None => mundo
                    .validar_set_tile(x, y, id)
                    .map_err(|_| "sin_progreso")?,
            }
        }
    }
    Ok((oferta, tile_id))
}

/// Texto único de los motivos de una oferta de celda: el panel y el
/// estado no mantienen dos mapas que digan cosas distintas.
pub fn motivo_oferta_celda(motivo: &str) -> &'static str {
    match motivo {
        "fuera_de_alcance" => "fuera de alcance",
        "requisito" => "falta el requisito",
        "sin_items" => "faltan materiales",
        "sin_var" => "la capa ya no declara la variable",
        "sin_progreso" => "la celda no admite la acción",
        _ => "oferta no disponible",
    }
}

/// Oferta ejecutable de una celda, con el id dinámico `celda:x:y:oferta`.
pub fn oferta_celda(
    mundo: &Mundo,
    actor: Id,
    x: i32,
    y: i32,
    oferta_id: &str,
) -> Option<Oferta> {
    validar_oferta_celda(mundo, actor, x, y, oferta_id).ok()?;
    let audiencia = match mundo.asiento() {
        Some(asiento) if asiento == actor => Audiencia::Avatar,
        _ => Audiencia::Cualquiera,
    };
    Some(Oferta::nueva(
        Accion::Celda {
            x,
            y,
            oferta: oferta_id.to_string(),
        },
        audiencia,
        mundo.revision(),
    ))
}

/// Primer cuerpo que el proyectil de un ataque `todo` tocaría en el
/// segmento actor→blanco: si no es el blanco, la oferta es una
/// mentira (el tiro pega al de adelante). Los radios son los del
/// proyectil y del cuerpo, como en la colisión real.
fn primer_cuerpo_en_linea(
    mundo: &Mundo,
    actor: &crate::mundo::Entidad,
    objetivo: &crate::mundo::Entidad,
    radio_proyectil: i32,
    ataque: &crate::mundo::AtaqueDef,
) -> Option<Id> {
    let a = (actor.pos.x as i64, actor.pos.y as i64);
    let b = (objetivo.pos.x as i64, objetivo.pos.y as i64);
    let mut mejor: Option<(i64, Id)> = None;
    for entidad in mundo.entidades().iter() {
        if entidad.id == actor.id {
            continue;
        }
        // Mismo filtro que la colisión real: pasajero suspendido y cuerpo
        // que deja pasar proyectiles no se interponen.
        if matches!(entidad.ubicacion, crate::mundo::Ubicacion::DentroDe(_)) {
            continue;
        }
        if ataque.tipo == crate::mundo::TipoAtaque::Proyectil
            && !entidad.colision_proyectiles
        {
            continue;
        }
        if !mundo.admite_bando_ataque(
            ataque.politica_blanco,
            actor.bando.as_deref(),
            entidad.bando.as_deref(),
        ) {
            continue;
        }
        if !crate::mundo::admite_dominio_ataque(ataque.dominios_ataque, entidad.dominios) {
            continue;
        }
        let dist = crate::mundo::distancia_segmento_punto(
            a,
            b,
            (entidad.pos.x as i64, entidad.pos.y as i64),
        );
        let radio = radio_proyectil as i64 + entidad.radio as i64;
        if dist <= radio && mejor.is_none_or(|(mejor_dist, _)| dist < mejor_dist) {
            mejor = Some((dist, entidad.id));
        }
    }
    mejor.map(|(_, id)| id)
}

/// Catálogo del actor ahora: la fuente única de acciones
/// discretas — el estado lo publica tal cual y el ejecutor lo consulta
/// al validar. Mover/apuntar no entran: son intenciones del driver.
pub fn catalogo_con_motivos(mundo: &Mundo, actor: Id) -> Catalogo {
    let Some(origen) = mundo.entidades().iter().find(|e| e.id == actor) else {
        return Catalogo::default();
    };
    let audiencia = match mundo.asiento() {
        Some(asiento) if asiento == actor => Audiencia::Avatar,
        _ => Audiencia::Cualquiera,
    };
    let revision = mundo.revision();
    let mut ofertas = Vec::new();
    let mut bloqueadas = Vec::new();

    // Atacar se publica por torreta/ataque declarado. El
    // `disparar` legacy se retiró; los saves v23 migran al cargar.
    for (torreta_idx, torreta) in origen.torretas.iter().enumerate() {
        let Some(ataque) = torreta.ataque_efectivo() else {
            continue;
        };
        // El cooldown/guarda/carga/costo no publican ejecutable, pero
        // sí explican por qué no: la oferta bloqueada lleva el
        // blanco válido. Mismo predicado que la proyección de
        // capacidades y que el cobro del disparo manual.
        let motivo_ataque = motivo_disparo(mundo, origen, torreta_idx);
        // La oferta promete daño: contacto (si la colisión lo deja
        // pegar) o área al expirar. Un `ninguna` con área sí
        // es oferta; un `ninguna` sin área no.
        let (_, colision) = ataque.datos(mundo);
        if !ataque.dana_algo(mundo) {
            continue;
        }
        let alcance = ataque.alcance as i64;
        let sin_los_ataque = ataque.sin_los_efectivo();
        let mut fuera_alcance: Option<(Id, i64)> = None;
        let mut hay_en_rango = false;
        let radio_proyectil = if ataque.tipo == crate::mundo::TipoAtaque::Proyectil {
            ataque
                .proyectil
                .as_ref()
                .and_then(|id| mundo.plantillas_proy().iter().find(|p| &p.id == id))
                .map(|p| p.radio)
                .unwrap_or(128)
        } else {
            128
        };
        for otro in mundo.entidades().iter().filter(|e| e.id != actor) {
            // Un cuerpo `sin_blanco` no es objetivo de ofertas/ataque
            // automático ni de la oferta bloqueada `fuera_de_alcance`.
            if otro.sin_blanco {
                continue;
            }
            // La política única sobre `equipos` decide si el blanco
            // entra en la oferta (misma regla que impacto/área/selector).
            if !mundo.admite_bando_ataque(
                ataque.politica_blanco,
                origen.bando.as_deref(),
                otro.bando.as_deref(),
            ) {
                continue;
            }
            // Un cuerpo inmortal no recibe daño ni curación (`curar_por`
            // ignora `hp: None`): solo tiene sentido como blanco si el arma
            // aplica algún efecto que sí pueda cambiar su estado (ops no-Cura
            // o modificadores temporales).
            let efecto_util_en_inmortal = |efecto: &crate::mundo::EfectoDef| -> bool {
                !efecto.modificadores.is_empty()
                    || efecto
                        .ops
                        .iter()
                        .any(|op| !matches!(op, crate::mundo::EfectoOp::Cura { .. }))
            };
            if otro.hp.is_none()
                && !ataque
                    .efectos_impacto(mundo)
                    .into_iter()
                    .any(efecto_util_en_inmortal)
                && !ataque
                    .efectos_area(mundo)
                    .into_iter()
                    .any(efecto_util_en_inmortal)
            {
                continue;
            }
            // El arma no daña otros dominios: prometer ese blanco
            // sería una oferta que miente (mismo predicado que el
            // targeting de torretas).
            if !crate::mundo::admite_dominio_ataque(ataque.dominios_ataque, otro.dominios) {
                continue;
            }
            // Daño solo-área: el splash manda; si el área declara su
            // máscara (o hereda la del arma), el blanco debe pasarla.
            if ataque.tipo == crate::mundo::TipoAtaque::Instantaneo
                && ataque.danio_con_carga(torreta.carga, ataque.danio) <= 0
                && let Some(area) = &ataque.area
                && !crate::mundo::admite_dominio_ataque(
                    area.dominios_ataque.or(ataque.dominios_ataque),
                    otro.dominios,
                )
            {
                continue;
            }
            let dx = otro.pos.x as i64 - origen.pos.x as i64;
            let dy = otro.pos.y as i64 - origen.pos.y as i64;
            let distancia2 = dx * dx + dy * dy;
            if distancia2 > alcance * alcance {
                // Se guarda el visible más cercano para explicarlo solo
                // si no hay ningún blanco en rango; la FOV manda.
                if (sin_los_ataque
                    || mundo.linea_visible_presupuesto(
                        origen.vista,
                        origen.vista_presupuesto,
                        origen.pos.celda(),
                        otro.pos.celda(),
                    ))
                    && fuera_alcance.is_none_or(|(_, mejor)| distancia2 < mejor)
                {
                    fuera_alcance = Some((otro.id, distancia2));
                }
                continue;
            }
            // `todo` exige línea de tiro (vista + paso físico) y primer
            // cuerpo; el resto de colisiones es transparente. `sin_los`
            // explícito (con `engendra`) adquiere y retiene sin LOS.
            if colision == crate::mundo::Colision::Todo && !sin_los_ataque {
                if !mundo.linea_de_tiro_presupuesto(
                    origen.vista,
                    origen.vista_presupuesto,
                    origen.pos.celda(),
                    otro.pos.celda(),
                ) {
                    continue;
                }
                if primer_cuerpo_en_linea(mundo, origen, otro, radio_proyectil, &ataque)
                    != Some(otro.id)
                {
                    continue;
                }
            }
            hay_en_rango = true;
            let accion = Accion::Atacar {
                objetivo: otro.id,
                torreta: torreta_idx,
                ataque: ataque.id.clone(),
            };
            match motivo_ataque {
                Some(motivo) => bloqueadas.push(OfertaBloqueada::nueva(
                    accion, motivo, revision,
                )),
                None => ofertas.push(Oferta::nueva(accion, audiencia, revision)),
            }
        }
        if !hay_en_rango
            && let Some((objetivo, _)) = fuera_alcance
        {
            bloqueadas.push(OfertaBloqueada::nueva(
                Accion::Atacar {
                    objetivo,
                    torreta: torreta_idx,
                    ataque: ataque.id.clone(),
                },
                Motivo::FueraDeAlcance,
                revision,
            ));
        }
    }

    // Containers (Content 2): usar lo propio y tomar/depositar de otras
    // bolsas. Solo se publica lo que el runtime sabe ejecutar.
    // Usar desde cualquier contenedor: el ítem se ofrece una vez y el
    // ejecutor lo consume del primer contenedor determinista.
    let mut usables: BTreeSet<&str> = BTreeSet::new();
    for bolsa in origen.contenedores.values() {
        usables.extend(bolsa.keys().map(String::as_str));
    }
    for item in usables {
        if item_aplicable(mundo, actor, item) {
            ofertas.push(Oferta::nueva(
                Accion::Usar {
                    item: item.to_string(),
                },
                audiencia,
                revision,
            ));
        } else if mundo
            .items
            .get(item)
            .is_some_and(|def| def.heal > 0 || !def.da_var.is_empty())
        {
            bloqueadas.push(OfertaBloqueada::nueva(
                Accion::Usar {
                    item: item.to_string(),
                },
                Motivo::SinEfecto,
                revision,
            ));
        }
    }
    for otro in mundo.entidades().iter().filter(|e| e.id != actor) {
        if !en_alcance(origen, otro) {
            continue;
        }
        for contenedor in claves_ordenadas(&otro.contenedores) {
            let bolsa = &otro.contenedores[contenedor];
            for item in claves_ordenadas(bolsa) {
                // Solo se publica lo ejecutable: la principal del actor
                // debe aceptar el ítem.
                if let Err(codigo) = mundo.puede_transferir(
                    otro.id,
                    contenedor,
                    actor,
                    "principal",
                    item,
                    1,
                ) {
                    bloqueadas.push(OfertaBloqueada::nueva(
                        Accion::Tomar {
                            de: otro.id,
                            contenedor: contenedor.to_string(),
                            item: item.to_string(),
                        },
                        Motivo::desde_codigo(codigo),
                        revision,
                    ));
                    continue;
                }
                ofertas.push(Oferta::nueva(
                    Accion::Tomar {
                        de: otro.id,
                        contenedor: contenedor.to_string(),
                        item: item.to_string(),
                    },
                    audiencia,
                    revision,
                ));
            }
        }
    }
    // Drops del suelo: la celda del actor y sus 8 vecinas. El
    // mismo ítem ya viene agregado por el mapa; el id lleva la celda.
    let (ox, oy) = origen.pos.celda();
    for dx in -1..=1 {
        for dy in -1..=1 {
            let (x, y) = (ox + dx, oy + dy);
            for stack in mundo.drops_en(x, y) {
                if let Err(codigo) =
                    mundo.puede_recibir(actor, "principal", &stack.item, stack.count)
                {
                    bloqueadas.push(OfertaBloqueada::nueva(
                        Accion::TomarCelda {
                            x,
                            y,
                            item: stack.item.clone(),
                        },
                        Motivo::desde_codigo(codigo),
                        revision,
                    ));
                    continue;
                }
                ofertas.push(Oferta::nueva(
                    Accion::TomarCelda {
                        x,
                        y,
                        item: stack.item.clone(),
                    },
                    audiencia,
                    revision,
                ));
            }
        }
    }
    let mut depositables: BTreeSet<&str> = BTreeSet::new();
    for bolsa in origen.contenedores.values() {
        depositables.extend(bolsa.keys().map(String::as_str));
    }
    for otro in mundo.entidades().iter().filter(|e| e.id != actor) {
        if !en_alcance(origen, otro) {
            continue;
        }
        for item in &depositables {
            let Some(desde) = origen.contenedor_comun_con_item(item) else {
                continue;
            };
            for contenedor_destino in claves_ordenadas(&otro.contenedores) {
                let accion = Accion::Depositar {
                    a: otro.id,
                    contenedor: contenedor_destino.to_string(),
                    item: (*item).to_string(),
                };
                if let Err(codigo) = mundo.puede_transferir(
                    actor,
                    &desde,
                    otro.id,
                    contenedor_destino,
                    item,
                    1,
                ) {
                    bloqueadas.push(OfertaBloqueada::nueva(
                        accion,
                        Motivo::desde_codigo(codigo),
                        revision,
                    ));
                    continue;
                }
                ofertas.push(Oferta::nueva(accion, audiencia, revision));
            }
        }
    }
    // Mover entre bolsas propias: `Depositar` sobre el
    // propio actor. El equipo sigue siendo `Equipar`/`Desequipar`.
    for item in &depositables {
        let Some(desde) = origen.contenedor_comun_con_item(item) else {
            continue;
        };
        for destino in origen.contenedores_ordenados() {
            if destino == desde || origen.es_equipo(&destino) {
                continue;
            }
            let accion = Accion::Depositar {
                a: actor,
                contenedor: destino.clone(),
                item: (*item).to_string(),
            };
            if let Err(codigo) =
                mundo.puede_transferir(actor, &desde, actor, &destino, item, 1)
            {
                bloqueadas.push(OfertaBloqueada::nueva(
                    accion,
                    Motivo::desde_codigo(codigo),
                    revision,
                ));
                continue;
            }
            ofertas.push(Oferta::nueva(accion, audiencia, revision));
        }
    }
    // Equipo: las bolsas con `equipo: true` son slots. Se
    // ofrece equipar cada ítem que quepa en un slot y desequipar lo que
    // ya está puesto; el destino lo resuelve el catálogo (determinista)
    // y el ejecutor revalida.
    let mut equipables: BTreeSet<&str> = BTreeSet::new();
    for bolsa in origen.contenedores.values() {
        equipables.extend(bolsa.keys().map(String::as_str));
    }
    for item in equipables {
        if origen.contenedor_comun_con_item(item).is_none() {
            continue;
        }
        if let Some(contenedor) = mundo.equipo_para(actor, item) {
            ofertas.push(Oferta::nueva(
                Accion::Equipar {
                    contenedor,
                    item: item.to_string(),
                },
                audiencia,
                revision,
            ));
        } else {
            // El ítem no cabe en ningún slot que lo acepte: se explica
            // con el primer slot que lo acepta por tags.
            let mut bloqueo = None;
            for (nombre, def) in &origen.contenedores_def {
                if !def.equipo {
                    continue;
                }
                let acepta = def.acepta.is_empty()
                    || mundo.items.get(item).is_some_and(|item| {
                        item.tags.iter().any(|tag| def.acepta.contains(tag))
                    });
                if !acepta {
                    continue;
                }
                if let Err(codigo) = mundo.puede_recibir(actor, nombre, item, 1) {
                    bloqueo = Some((nombre.clone(), codigo));
                    break;
                }
            }
            if let Some((contenedor, codigo)) = bloqueo {
                bloqueadas.push(OfertaBloqueada::nueva(
                    Accion::Equipar {
                        contenedor,
                        item: item.to_string(),
                    },
                    Motivo::desde_codigo(codigo),
                    revision,
                ));
            } else if let Some(contenedor) = origen
                .contenedores_ordenados()
                .into_iter()
                .find(|nombre| origen.es_equipo(nombre))
            {
                // Ningún slot acepta el ítem por tags: se explica con el
                // primer slot de equipo (NoAcepta).
                bloqueadas.push(OfertaBloqueada::nueva(
                    Accion::Equipar {
                        contenedor,
                        item: item.to_string(),
                    },
                    Motivo::NoAcepta,
                    revision,
                ));
            }
        }
    }
    for nombre in origen.contenedores_ordenados() {
        if !origen.es_equipo(&nombre) {
            continue;
        }
        let Some(bolsa) = origen.contenedores.get(&nombre) else {
            continue;
        };
        for item in claves_ordenadas(bolsa) {
            let accion = Accion::Desequipar {
                contenedor: nombre.clone(),
                item: item.to_string(),
            };
            if let Err(codigo) = mundo.puede_transferir(
                actor,
                &nombre,
                actor,
                "principal",
                item,
                1,
            ) {
                bloqueadas.push(OfertaBloqueada::nueva(
                    accion,
                    Motivo::desde_codigo(codigo),
                    revision,
                ));
                continue;
            }
            ofertas.push(Oferta::nueva(accion, audiencia, revision));
        }
    }
    // Recetas de estación: solo se publica la que el actor puede
    // pagar con su inventario; el ejecutor re-valida y aplica.
    for otro in mundo.entidades().iter().filter(|e| e.id != actor) {
        if otro.recetas.is_empty() || !en_alcance(origen, otro) {
            continue;
        }
        for receta in &otro.recetas {
            let accion = Accion::Elaborar {
                estacion: otro.id,
                receta: receta.id.clone(),
            };
            // Guarda de la estación (p. ej. fogata encendida): sin
            // cumplirla la receta ni se publica como ejecutable.
            if let Some(cuando) = &receta.cuando
                && !crate::efectos::condicion_cumplida(cuando, &otro.vars)
            {
                bloqueadas.push(OfertaBloqueada::nueva(
                    accion,
                    Motivo::SinGuarda,
                    revision,
                ));
                continue;
            }
            match mundo.puede_elaborar(actor, &receta.consume, &receta.produce) {
                Ok(()) => ofertas.push(Oferta::nueva(accion, audiencia, revision)),
                Err(codigo) => bloqueadas.push(OfertaBloqueada::nueva(
                    accion,
                    Motivo::desde_codigo(codigo),
                    revision,
                )),
            }
        }
    }
    // Ofertas de celda al alcance: la celda del actor y sus 8
    // vecinas, como el catálogo por celda, pero visibles en `ofertas`.
    for dx in -1..=1 {
        for dy in -1..=1 {
            let (x, y) = (ox + dx, oy + dy);
            let Some(tile_id) = mundo.tile_actual(x, y) else {
                continue;
            };
            let Some(tile) = mundo.tile_def(tile_id) else {
                continue;
            };
            for oferta in &tile.ofertas {
                match validar_oferta_celda(mundo, actor, x, y, &oferta.id) {
                    Ok(_) => {
                        if let Some(ejecutable) = oferta_celda(mundo, actor, x, y, &oferta.id) {
                            ofertas.push(ejecutable);
                        }
                    }
                    Err(codigo) => {
                        bloqueadas.push(OfertaBloqueada::nueva(
                            Accion::Celda {
                                x,
                                y,
                                oferta: oferta.id.clone(),
                            },
                            Motivo::desde_codigo(codigo),
                            revision,
                        ));
                    }
                }
            }
        }
    }
    Catalogo {
        ejecutables: ofertas,
        bloqueadas,
    }
}

/// Compatibilidad: la IA y el ejecutor siguen viendo solo lo ejecutable.
pub fn catalogo_de_actor(mundo: &Mundo, actor: Id) -> Vec<Oferta> {
    catalogo_con_motivos(mundo, actor).ejecutables
}

/// Por qué una torreta no puede disparar ahora, sin blanco: cooldown,
/// guarda, carga y costo en ese orden. Es el predicado único que leen
/// el catálogo de ofertas, la proyección de capacidades (abajo) y —
/// vía `puede_pagar`/`carga_minima` — el cobro del disparo en el paso.
fn motivo_disparo(mundo: &Mundo, origen: &crate::mundo::Entidad, torreta_idx: usize) -> Option<Motivo> {
    let torreta = origen.torretas.get(torreta_idx)?;
    let ataque = torreta.ataque_efectivo()?;
    if torreta.cooldown > 0 {
        return Some(Motivo::EnCooldown);
    }
    if torreta
        .cuando
        .as_ref()
        .is_some_and(|cuando| !mundo.cumple_en(cuando, Some(origen.id)))
    {
        return Some(Motivo::SinGuarda);
    }
    if torreta.carga < ataque.carga_minima() {
        return Some(Motivo::SinCarga);
    }
    if !crate::mundo::puede_pagar_ataque(origen, &ataque) {
        return Some(Motivo::SinCoste);
    }
    None
}

// ---------- Capacidades propias: la superficie para humanos (R2) ----------
//
// Modelo adoptado: el motor proyecta `propio` — capacidades con
// estado del actor controlado — y el cliente pinta widgets finitos.
// El pack no contiene números de reglas: cadencia, costo, carga y
// radio de área viajan aquí. `slot` NO es un tipo del motor (en otros
// modelos significa ranura de equipo); la barra de casillas es del cliente.

/// Verbo de una capacidad. Enum cerrado a propósito: un verbo nuevo es
/// una primitiva y paga su costo de diseño, no un string libre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerboCapacidad {
    Disparar,
    Usar,
    Engendrar,
    Transformar,
    /// Elaborar una receta en una estación al alcance: se emite con
    /// la misma legalidad que la oferta de estación (alcance, guarda
    /// y pago con la bolsa) y se ejecuta por esa oferta.
    Elaborar,
}

/// Qué argumento pide la capacidad al activarse: eso decide el modo
/// del cliente (ejecutar ya, elegir objetivo, apuntar a punto/celda).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormaArgCapacidad {
    Ninguno,
    Objetivo,
    Punto,
    Celda,
}

/// Por qué una capacidad no está disponible ahora. Cinco códigos para
/// el cliente; el detalle fino sigue en `Motivo` (ofertas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RazonCapacidad {
    Enfriando,
    CargaInsuficiente,
    SinRecurso,
    Inactiva,
    Bloqueada,
}

impl RazonCapacidad {
    fn desde_motivo(motivo: Motivo) -> Self {
        match motivo {
            Motivo::EnCooldown => Self::Enfriando,
            Motivo::SinCarga => Self::CargaInsuficiente,
            Motivo::SinCoste | Motivo::SinVar => Self::SinRecurso,
            Motivo::SinGuarda | Motivo::NoDisponible => Self::Inactiva,
            _ => Self::Bloqueada,
        }
    }
}

/// Costo de una capacidad: una var de la entidad (torretas) o de la
/// pizarra global (obras), o un ítem. Exactamente uno presente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CostoCapacidad {
    pub var: Option<String>,
    pub item: Option<String>,
    pub n: i64,
}

/// Carga acumulable de una torreta: el cliente pinta progreso
/// con `actual/1024`; el ritmo de llenado es del motor, no del pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CargaCapacidad {
    pub actual: i32,
    pub minimo: i32,
    pub lleno_ticks: u32,
}

/// Una capacidad del actor con su estado autoritativo. `id` es la
/// llave estable que el pack usa para etiqueta/icono/tecla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacidadVista {
    pub id: String,
    pub verbo: VerboCapacidad,
    pub forma_arg: FormaArgCapacidad,
    /// Id del contenido: ataque, ítem, obra o def destino.
    pub def: String,
    /// Etiqueta de respaldo sin pack: hoy el motor no conserva el
    /// nombre de presentación de ítems/ataques, así que cae al `def`;
    /// el pack pone la etiqueta bonita por `id`/`def`.
    pub etiqueta: String,
    /// Índice de torreta ejecutora (solo `Disparar`): el handle que
    /// la orden de disparo necesita, sin parsear el `id`.
    pub torreta: Option<usize>,
    /// Plantilla de proyectil del ataque (solo `Disparar` con tipo
    /// proyectil): el `def` que viaja en la orden.
    pub proyectil: Option<String>,
    /// Política única de blanco del ataque sobre `equipos` (`hostiles`,
    /// `aliados` o `todos`); el cliente decide el modo de objetivo con
    /// esta misma regla.
    pub politica_blanco: crate::mundo::PoliticaBlanco,
    pub disponible: bool,
    pub razon: Option<RazonCapacidad>,
    /// Tick absoluto en que vuelve a estar lista (cooldown); el
    /// cliente lo compara con el tick que ya conoce.
    pub listo_en: Option<u64>,
    pub carga: Option<CargaCapacidad>,
    pub costo: Vec<CostoCapacidad>,
    /// Cantidad disponible (ítems en las bolsas).
    pub existencias: Option<u32>,
    /// Radio del área del ataque en unidades 1024 (preview); el
    /// radio ya no vive en el pack.
    pub area_radio: Option<i32>,
    /// Alcance autoritativo del ataque en unidades 1024; solo
    /// capacidades `disparar`. El FE capa el retículo con esto.
    pub alcance: Option<i32>,
    /// Punto central de caída sin dispersión de un proyectil de mecha
    /// fija (`al_expirar` sin `punto_llegada`), en unidades 1024. Con
    /// `colision: "todo"` y `detona_al_impactar: true` usa el punto de
    /// choque contra muro o cuerpo visible; un cuerpo oculto tras
    /// niebla/velo no recorta la mira, aunque el proyectil real sí pueda
    /// interceptarlo en vuelo. Si no, el punto final por tiempo. El FE lo
    /// usa como mira de puntería; `None` si el arma no aplica.
    pub previsualizacion: Option<PrevisualizacionVista>,
}

/// Previsualización de puntería derivada del modelo (sin RNG ni save):
/// el punto aproximado donde caería el área de un tiro de mecha fija.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrevisualizacionVista {
    pub punto: (i32, i32),
}

/// Contenedor del actor propio con sus stacks, en orden estable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContenedorVista {
    pub id: String,
    pub equipo: bool,
    pub stacks: Vec<(String, u32)>,
}

/// Recorte declarado de una var de la entidad (para medidores).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VarLimiteVista {
    pub min: Option<i64>,
    pub max: Option<i64>,
}

/// Designación manual del actor: blanco elegido, si alguna
/// torreta puede usarlo este tick, motivo estable cuando ninguna y
/// torretas válidas. El FE pinta anillo/chip y no recalcula reglas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignacionVista {
    pub objetivo: Id,
    pub valido: bool,
    pub razon: Option<&'static str>,
    pub torretas_validas: Vec<usize>,
}

/// Todo lo que la UI humana necesita saber del actor controlado.
/// Proyección pura: se deriva por tick, no se persiste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropioVista {
    pub actor: Id,
    pub tick: u64,
    pub revision: u64,
    pub capacidades: Vec<CapacidadVista>,
    pub contenedores: Vec<ContenedorVista>,
    pub vars_def: std::collections::BTreeMap<String, VarLimiteVista>,
    pub designacion: Option<DesignacionVista>,
}

/// Proyecta el bloque `propio` del actor: torretas que dañan (mismo
/// filtro que el catálogo), ítems usables aplicables, obras que
/// puede engendrar y transiciones de forma por evento. La legalidad
/// es la del catálogo (`motivo_disparo`, `item_aplicable`): lo
/// publicado como disponible ejecuta, y lo no disponible no.
pub fn propio_de(mundo: &Mundo, actor: Id) -> Option<PropioVista> {
    let origen = mundo.entidades().iter().find(|e| e.id == actor)?;
    let tick = mundo.tick();
    let mut capacidades: Vec<CapacidadVista> = Vec::new();

    for (idx, torreta) in origen.torretas.iter().enumerate() {
        let Some(ataque) = torreta.ataque_efectivo() else {
            continue;
        };
        if !ataque.dana_algo(mundo) {
            continue;
        }
        let motivo = motivo_disparo(mundo, origen, idx);
        let area_radio = ataque
            .area(mundo)
            .or_else(|| ataque.area_instantanea())
            .map(|area| area.radio);
        let previsualizacion = ataque
            .proyectil
            .as_ref()
            .and_then(|pid| {
                mundo
                    .plantillas_proy()
                    .iter()
                    .find(|plantilla| &plantilla.id == pid)
            })
            .and_then(|plantilla| {
                mundo
                    .previsualizar_mecha_fija(origen, idx, plantilla, torreta.rumbo)
                    .map(|punto| PrevisualizacionVista { punto })
            });
        capacidades.push(CapacidadVista {
            id: format!("torreta:{idx}"),
            verbo: VerboCapacidad::Disparar,
            forma_arg: if ataque.tipo == crate::mundo::TipoAtaque::Proyectil {
                FormaArgCapacidad::Punto
            } else {
                FormaArgCapacidad::Objetivo
            },
            def: ataque.id.clone(),
            etiqueta: ataque.id.clone(),
            torreta: Some(idx),
            proyectil: ataque.proyectil.clone(),
            politica_blanco: ataque.politica_blanco,
            disponible: motivo.is_none(),
            razon: motivo.map(RazonCapacidad::desde_motivo),
            listo_en: (torreta.cooldown > 0)
                .then(|| tick.saturating_add(torreta.cooldown as u64)),
            carga: ataque.carga.as_ref().map(|carga| CargaCapacidad {
                actual: torreta.carga,
                minimo: ataque.carga_minima(),
                lleno_ticks: carga.ticks_lleno,
            }),
            costo: {
                let mut costo = Vec::new();
                if let Some(var) = &ataque.cuesta_var {
                    costo.push(CostoCapacidad {
                        var: Some(var.clone()),
                        item: None,
                        n: ataque.cuesta_cantidad as i64,
                    });
                }
                if let Some(item) = &ataque.cuesta_item {
                    costo.push(CostoCapacidad {
                        var: None,
                        item: Some(item.clone()),
                        n: ataque.cuesta_item_cantidad as i64,
                    });
                }
                costo
            },
            existencias: None,
            area_radio,
            alcance: Some(ataque.alcance),
            previsualizacion,
        });
    }

    let mut items: BTreeSet<&str> = BTreeSet::new();
    for bolsa in origen.contenedores.values() {
        items.extend(bolsa.keys().map(String::as_str));
    }
    for item in items {
        let aplicable = item_aplicable(mundo, actor, item);
        let def = mundo.items.get(item);
        let con_efecto = def.is_some_and(|d| d.heal > 0 || !d.da_var.is_empty());
        if !aplicable && !con_efecto {
            continue;
        }
        let existencias: u32 = origen
            .contenedores
            .values()
            .map(|bolsa| bolsa.get(item).copied().unwrap_or(0))
            .sum();
        capacidades.push(CapacidadVista {
            id: format!("item:{item}"),
            verbo: VerboCapacidad::Usar,
            // Solo el uso sobre sí entra como capacidad; el uso
            // dirigido a celda sigue por su oferta dinámica (`usar:…:pos:`).
            forma_arg: FormaArgCapacidad::Ninguno,
            def: item.to_string(),
            etiqueta: item.to_string(),
            torreta: None,
            proyectil: None,
            disponible: aplicable,
            razon: (!aplicable).then_some(RazonCapacidad::Bloqueada),
            listo_en: None,
            carga: None,
            costo: Vec::new(),
            existencias: Some(existencias),
            area_radio: None,
            alcance: None,
            previsualizacion: None,
            politica_blanco: crate::mundo::PoliticaBlanco::Hostiles,
        });
    }

    let vars_globales = mundo.vars();
    for obra in &origen.engendrables {
        let saldo = vars_globales.get(&obra.var).copied().unwrap_or(0);
        let pagable = saldo >= obra.costo;
        capacidades.push(CapacidadVista {
            id: format!("obra:{}", obra.def),
            verbo: VerboCapacidad::Engendrar,
            forma_arg: FormaArgCapacidad::Celda,
            def: obra.def.clone(),
            etiqueta: obra.def.clone(),
            torreta: None,
            proyectil: None,
            disponible: pagable,
            razon: (!pagable).then_some(RazonCapacidad::SinRecurso),
            listo_en: None,
            carga: None,
            costo: (obra.costo > 0)
                .then(|| {
                    vec![CostoCapacidad {
                        var: Some(obra.var.clone()),
                        item: None,
                        n: obra.costo,
                    }]
                })
                .unwrap_or_default(),
            existencias: None,
            area_radio: None,
            alcance: None,
            previsualizacion: None,
            politica_blanco: crate::mundo::PoliticaBlanco::Hostiles,
        });
    }

    // Elaborar (R2 §1.2): una capacidad por receta de estación al
    // alcance, con la legalidad del catálogo (guarda de la estación y
    // pago con la bolsa principal). La ejecución va por la oferta
    // `elaborar:cuerpo:<estacion>:<receta>`, que revalida al abrir.
    let mut elaboradas: BTreeSet<&str> = BTreeSet::new();
    for otro in mundo.entidades().iter().filter(|e| e.id != actor) {
        if otro.recetas.is_empty() || !en_alcance(origen, otro) {
            continue;
        }
        for receta in &otro.recetas {
            if !elaboradas.insert(receta.id.as_str()) {
                continue;
            }
            let sin_guarda = receta
                .cuando
                .as_ref()
                .is_some_and(|cuando| !crate::efectos::condicion_cumplida(cuando, &otro.vars));
            let motivo = if sin_guarda {
                Some(Motivo::SinGuarda)
            } else {
                match mundo.puede_elaborar(actor, &receta.consume, &receta.produce) {
                    Ok(()) => None,
                    Err(codigo) => Some(Motivo::desde_codigo(codigo)),
                }
            };
            capacidades.push(CapacidadVista {
                id: format!("elaborar:{}", receta.id),
                verbo: VerboCapacidad::Elaborar,
                forma_arg: FormaArgCapacidad::Ninguno,
                def: receta.id.clone(),
                etiqueta: receta.id.clone(),
                torreta: None,
                proyectil: None,
                disponible: motivo.is_none(),
                razon: motivo.map(RazonCapacidad::desde_motivo),
                listo_en: None,
                carga: None,
                costo: receta
                    .consume
                    .iter()
                    .map(|(item, n)| CostoCapacidad {
                        var: None,
                        item: Some(item.clone()),
                        n: *n as i64,
                    })
                    .collect(),
                existencias: None,
                area_radio: None,
                alcance: None,
                previsualizacion: None,
                politica_blanco: crate::mundo::PoliticaBlanco::Hostiles,
            });
        }
    }

    if let Some(spec) = origen
        .def
        .as_ref()
        .and_then(|def| mundo.spawn_defs().get(def))
        .and_then(|cuerpo| cuerpo.fsm.as_ref())
    {
        for transicion in &spec.transiciones {
            // Solo la arista por evento es accionable por orden; las
            // automáticas (timer/dominio) se dan solas en el paso.
            if transicion.cuando != crate::mundo::CuandoFsm::Evento {
                continue;
            }
            capacidades.push(CapacidadVista {
                id: format!("forma:{}", transicion.a),
                verbo: VerboCapacidad::Transformar,
                forma_arg: FormaArgCapacidad::Ninguno,
                def: transicion.a.clone(),
                etiqueta: transicion.a.clone(),
                torreta: None,
                proyectil: None,
                disponible: true,
                razon: None,
                listo_en: None,
                carga: None,
                costo: Vec::new(),
                existencias: None,
                area_radio: None,
                alcance: None,
                previsualizacion: None,
                politica_blanco: crate::mundo::PoliticaBlanco::Hostiles,
            });
        }
    }

    let mut contenedores: Vec<ContenedorVista> = Vec::new();
    let mut nombres: Vec<&String> = origen.contenedores.keys().collect();
    nombres.sort_unstable();
    for nombre in nombres {
        let bolsa = &origen.contenedores[nombre];
        let mut stacks: Vec<(String, u32)> =
            bolsa.iter().map(|(item, n)| (item.clone(), *n)).collect();
        stacks.sort_unstable();
        contenedores.push(ContenedorVista {
            id: nombre.clone(),
            equipo: origen.es_equipo(nombre),
            stacks,
        });
    }

    let vars_def = origen
        .vars_def
        .iter()
        .map(|(nombre, def)| {
            (
                nombre.clone(),
                VarLimiteVista {
                    min: def.min,
                    max: def.max,
                },
            )
        })
        .collect();

    let designacion = origen.designacion.map(|objetivo| {
        let mut torretas_validas = Vec::new();
        let mut razon: Option<crate::mundo::MotivoDesignacion> = None;
        let mut hay_armas = false;
        for (idx, torreta) in origen.torretas.iter().enumerate() {
            if torreta.ataque_efectivo().is_none() {
                continue;
            }
            hay_armas = true;
            match mundo.elegibilidad_designada(actor, idx, objetivo) {
                Ok(_) => torretas_validas.push(idx),
                Err(motivo) => match razon {
                    Some(actual) if actual.precedencia() <= motivo.precedencia() => {}
                    _ => razon = Some(motivo),
                },
            }
        }
        if !hay_armas {
            razon = Some(crate::mundo::MotivoDesignacion::SinArmas);
        }
        let valido = !torretas_validas.is_empty();
        DesignacionVista {
            objetivo,
            valido,
            razon: if valido {
                None
            } else {
                Some(
                    razon
                        .unwrap_or(crate::mundo::MotivoDesignacion::SinArmas)
                        .token(),
                )
            },
            torretas_validas,
        }
    });

    Some(PropioVista {
        actor,
        tick,
        revision: mundo.revision(),
        capacidades,
        contenedores,
        vars_def,
        designacion,
    })
}

// ---------- Utility ----------

/// Escala fija de los rasgos del utility: 1024 = 1.0 (cero flotantes).
const ESCALA_RASGO_UTILIDAD: i64 = 1024;

/// Normaliza `valor / referencia` a la escala fija 0..=1024. Referencias
/// no positivas (p. ej. `vida_max == 0`) o valores no positivos valen 0;
/// valores >= referencia saturan en 1024.
fn rasgo_relativo(valor: i64, referencia: i64) -> i64 {
    if valor <= 0 || referencia <= 0 {
        return 0;
    }
    if valor >= referencia {
        return ESCALA_RASGO_UTILIDAD;
    }
    (valor as i128 * ESCALA_RASGO_UTILIDAD as i128 / referencia as i128) as i64
}

/// Cercanía normalizada `1 - distancia / alcance` en 0..=1024. Un
/// alcance no positivo (p. ej. `rango == 0`) vale 0; distancias fuera
/// del rango saturan en 0.
fn rasgo_cercania(distancia: i64, alcance: i64) -> i64 {
    if alcance <= 0 {
        return 0;
    }
    rasgo_relativo(alcance.saturating_sub(distancia.max(0)), alcance)
}

/// Oferta de construcción para una celda concreta: exige que el
/// actor declare la obra, que su var global alcance y que la def pueda
/// nacer fuera del camino. El catálogo no la publica porque la posición
/// la elige el cliente; el id lleva la celda.
pub fn validar_engendrar(
    mundo: &Mundo,
    actor: Id,
    def: &str,
    pos: Pos,
) -> Result<(), &'static str> {
    let Some(origen) = mundo.entidades().iter().find(|entidad| entidad.id == actor) else {
        return Err("no_registrado");
    };
    let Some(obra) = origen.engendrables.iter().find(|obra| obra.def == def) else {
        return Err("no_registrado");
    };
    if !mundo.puede_pagar_var_global(&obra.var, obra.costo) {
        return Err("sin_saldo");
    }
    let radio = mundo.radio_de_def(def).ok_or("no_registrado")? as i64;
    if mundo.ruta_toca(pos, radio) {
        return Err("camino");
    }
    if !mundo.puede_engendrar(def, pos) {
        return Err("celda_ocupada");
    }
    Ok(())
}

/// Oferta de uso dirigido para una celda concreta. El catálogo no
/// la publica porque la celda la elige el cliente; el id la lleva.
pub fn oferta_usar_en_celda(
    mundo: &Mundo,
    actor: Id,
    item: &str,
    x: i32,
    y: i32,
) -> Option<Oferta> {
    mundo.validar_uso_en_celda(actor, item, x, y).ok()?;
    let audiencia = match mundo.asiento() {
        Some(asiento) if asiento == actor => Audiencia::Avatar,
        _ => Audiencia::Cualquiera,
    };
    Some(Oferta::nueva(
        Accion::UsarEnCelda {
            item: item.to_string(),
            x,
            y,
        },
        audiencia,
        mundo.revision(),
    ))
}

/// Oferta de construcción para una celda concreta. El catálogo no
/// la publica porque la posición la elige el cliente; el id la lleva.
pub fn oferta_engendrar(mundo: &Mundo, actor: Id, def: &str, pos: Pos) -> Option<Oferta> {
    validar_engendrar(mundo, actor, def, pos).ok()?;
    let audiencia = match mundo.asiento() {
        Some(asiento) if asiento == actor => Audiencia::Avatar,
        _ => Audiencia::Cualquiera,
    };
    Some(Oferta::nueva(
        Accion::Engendrar {
            def: def.to_string(),
            pos,
        },
        audiencia,
        mundo.revision(),
    ))
}

/// Disparo libre contra una celda: el cliente elige el punto, como
/// `UsarEnCelda`; el catálogo no publica una oferta por celda. La
/// torreta y el ataque tienen que ser los frescos; el ejecutor revalida.
pub fn oferta_disparo_en_celda(
    mundo: &Mundo,
    actor: Id,
    torreta: usize,
    ataque: &str,
    x: i32,
    y: i32,
) -> Option<Oferta> {
    // Atajo de compatibilidad: la celda es un punto en su centro.
    oferta_disparo_en_punto(
        mundo,
        actor,
        torreta,
        ataque,
        Pos::centro_celda(x, y),
    )
}

/// Disparo libre contra un punto exacto en unidades 1024: el
/// driver FPS manda el cursor; el catálogo no publica una oferta por
/// punto. Es la única acción de disparo libre; la celda es el atajo.
pub fn oferta_disparo_en_punto(
    mundo: &Mundo,
    actor: Id,
    torreta: usize,
    ataque: &str,
    pos: Pos,
) -> Option<Oferta> {
    validar_disparo_en_punto(mundo, actor, torreta, ataque, pos).ok()?;
    let audiencia = match mundo.asiento() {
        Some(asiento) if asiento == actor => Audiencia::Avatar,
        _ => Audiencia::Cualquiera,
    };
    Some(Oferta::nueva(
        Accion::DispararEnPunto {
            torreta,
            ataque: ataque.to_string(),
            pos,
        },
        audiencia,
        mundo.revision(),
    ))
}

/// Motivo del último rechazo de un punto, para que el cliente/QA no
/// reciba un “no hay arma” genérico.
pub fn motivo_disparo_en_punto(
    mundo: &Mundo,
    actor: Id,
    torreta: usize,
    ataque: &str,
    pos: Pos,
) -> &'static str {
    validar_disparo_en_punto(mundo, actor, torreta, ataque, pos).err().unwrap_or("")
}

/// Contrato común del disparo libre: torreta/ataque frescos, proyectil,
/// sin cooldown ni guarda. Devuelve el origen y el alcance para la
/// comprobación de rumbo.
fn validar_disparo_torreta(
    mundo: &Mundo,
    actor: Id,
    torreta: usize,
    ataque_id: &str,
) -> Result<(Pos, i32), &'static str> {
    let entidad = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .ok_or("sin_arma")?;
    let punto = entidad.torretas.get(torreta).ok_or("sin_arma")?;
    let ataque = punto.ataque_efectivo().ok_or("sin_arma")?;
    if ataque.id != ataque_id || ataque.tipo != crate::mundo::TipoAtaque::Proyectil || ataque.proyectil.is_none() {
        return Err("sin_arma");
    }
    if punto.cooldown > 0 {
        return Err("en_cooldown");
    }
    if punto
        .cuando
        .as_ref()
        .is_some_and(|cuando| !mundo.cumple_en(cuando, Some(actor)))
    {
        return Err("sin_guarda");
    }
    if punto.carga < ataque.carga_minima() {
        return Err("sin_carga");
    }
    // El costo se valida aquí también: sin esto la oferta de disparo
    // en punto se resolvía y el paso la descartaba en silencio.
    if !crate::mundo::puede_pagar_ataque(entidad, &ataque) {
        return Err("sin_coste");
    }
    Ok((entidad.pos, ataque.alcance))
}

/// Punto exacto dentro del mapa y del alcance/rumbo.
fn validar_disparo_en_punto(
    mundo: &Mundo,
    actor: Id,
    torreta: usize,
    ataque_id: &str,
    pos: Pos,
) -> Result<(), &'static str> {
    let (origen, alcance) = validar_disparo_torreta(mundo, actor, torreta, ataque_id)?;
    if let Some(mapa) = mundo.mapa()
        && (pos.x < 0
            || pos.y < 0
            || pos.x as i64 >= mapa.ancho() as i64 * 1024
            || pos.y as i64 >= mapa.alto() as i64 * 1024)
    {
        return Err("fuera_del_mapa");
    }
    validar_rumbo(origen, alcance, pos)
}

fn validar_rumbo(origen: Pos, alcance: i32, destino: Pos) -> Result<(), &'static str> {
    // i128: las coordenadas i32 extremas (i32::MIN/MAX) desbordan i64 al
    // elevar al cuadrado; el chequeo de alcance no puede paniquear.
    let dx = destino.x as i128 - origen.x as i128;
    let dy = destino.y as i128 - origen.y as i128;
    let alcance = alcance as i128;
    if dx == 0 && dy == 0 {
        return Err("sin_rumbo");
    }
    if dx * dx + dy * dy > alcance * alcance {
        return Err("fuera_de_alcance");
    }
    Ok(())
}

/// Puntúa el catálogo del actor con sus `utilidad.pesos` y devuelve la
/// mejor oferta ejecutable; el consumidor (driver/IA) la ejecuta con
/// `ejecutar_oferta`, el mismo camino que el humano. Los rasgos se
/// normalizan en enteros de escala fija 1024 = 1.0 (cero flotantes):
/// `dano` (daño potencial / vida máxima del blanco), `cercania`
/// (`1 - distancia / alcance`), `vida` (curación efectiva limitada a la
/// vida faltante del receptor / su vida máxima) y `urgencia` (vida
/// faltante del actor / su vida máxima, solo en `Usar` con curación).
/// Sin oferta con score > 0, no hay acción (el no-op es implícito).
/// Empate: orden del catálogo (determinista).
pub fn mejor_oferta(mundo: &Mundo, actor: Id) -> Option<Oferta> {
    let entidad = mundo.entidades().iter().find(|e| e.id == actor)?;
    let utilidad = entidad.utilidad.as_ref()?;
    let mut mejor: Option<(i64, Oferta)> = None;
    for oferta in catalogo_de_actor(mundo, actor) {
        if utilidad
            .verbo
            .as_deref()
            .is_some_and(|verbo| verbo != oferta.verbo)
        {
            continue;
        }
        // Solo rasgos que el mundo puede calcular hoy: daño/cercanía
        // de `Atacar` y curación de `Usar`. Cualquier otra oferta puntúa
        // 0 y no se elige; no se inventan riesgos ni posiciones.
        let score = match &oferta.accion {
            Accion::Atacar {
                objetivo, torreta, ..
            } => {
                let Some(ataque) = entidad
                    .torretas
                    .get(*torreta)
                    .and_then(|torreta| torreta.ataque_efectivo())
                else {
                    continue;
                };
                let dano = ataque.danio_potencial(mundo) as i64;
                let alcance = ataque.alcance as i64;
                let Some(blanco) = mundo.entidades().iter().find(|e| e.id == *objetivo) else {
                    continue;
                };
                let dx = blanco.pos.x as i64 - entidad.pos.x as i64;
                let dy = blanco.pos.y as i64 - entidad.pos.y as i64;
                let distancia = crate::mundo::isqrt(dx * dx + dy * dy);
                if distancia > alcance {
                    continue;
                }
                let blanco_max = mundo
                    .estadisticas_de(*objetivo)
                    .and_then(|stats| stats.hp_max)
                    .map_or(0, i64::from);
                let dano_norm = rasgo_relativo(dano, blanco_max);
                let cercania_norm = rasgo_cercania(distancia, alcance);
                // Apoyo aliado: el ataque puede llevar efectos de cura
                // (`EfectoDef`) aunque su daño sea 0. Solo puntúa `vida`
                // si el blanco es del mismo equipo y le falta vida; un
                // aliado a tope no recibe valor de curación. La curación
                // efectiva se normaliza contra la vida máxima del aliado.
                let mut vida_norm = 0i64;
                if mundo.mismo_equipo(entidad.bando.as_deref(), blanco.bando.as_deref()) {
                    let potencial: i64 = ataque
                        .efectos_impacto(mundo)
                        .into_iter()
                        .chain(ataque.efectos_area(mundo))
                        .map(|efecto| {
                            let factor = i64::from(efecto.pulsos_totales());
                            efecto
                                .ops
                                .iter()
                                .filter_map(|op| match op {
                                    crate::mundo::EfectoOp::Cura { cantidad } => {
                                        Some(*cantidad as i64 * factor)
                                    }
                                    _ => None,
                                })
                                .sum::<i64>()
                        })
                        .sum();
                    let faltante = blanco
                        .hp
                        .map(|hp| (blanco_max - i64::from(hp)).max(0))
                        .unwrap_or(0);
                    let curacion = potencial.min(faltante);
                    vida_norm = rasgo_relativo(curacion, blanco_max);
                }
                utilidad.pesos.dano as i64 * dano_norm
                    + utilidad.pesos.cercania as i64 * cercania_norm
                    + utilidad.pesos.vida as i64 * vida_norm
            }
            Accion::Usar { item } => {
                let heal = mundo.items.get(item).map_or(0, |item| item.heal.max(0)) as i64;
                let actor_max = mundo
                    .estadisticas_de(actor)
                    .and_then(|stats| stats.hp_max)
                    .map_or(0, i64::from);
                let faltante = entidad
                    .hp
                    .map(|hp| (actor_max - i64::from(hp)).max(0))
                    .unwrap_or(0);
                let efectivo = heal.min(faltante);
                let vida_norm = rasgo_relativo(efectivo, actor_max);
                let urgencia_norm = if heal > 0 {
                    rasgo_relativo(faltante, actor_max)
                } else {
                    0
                };
                utilidad.pesos.vida as i64 * vida_norm
                    + utilidad.pesos.urgencia as i64 * urgencia_norm
            }
            _ => 0,
        };
        if score > 0 && mejor.as_ref().is_none_or(|(mejor_score, _)| score > *mejor_score) {
            mejor = Some((score, oferta));
        }
    }
    mejor.map(|(_, oferta)| oferta)
}

// ---------- Resolución, preparación y ejecución ----------

/// Resuelve el id estable de una oferta contra el catálogo y las
/// acciones dinámicas (engendrar/celda/usar/disparar). No muta.
pub fn resolver_oferta(mundo: &Mundo, actor: Id, id: &str) -> Result<Oferta, &'static str> {
    // Un solo punto de resolución: la oferta existe ANTES que el choque
    // entre vel_max del cuerpo y la fórmula del vector de dirección.
    let ofertas = catalogo_de_actor(mundo, actor);
    if let Some(oferta) = ofertas.iter().find(|o| o.id == id).cloned() {
        return Ok(oferta);
    }
    // La construcción no está en el catálogo (su target es una celda);
    // el id estable lleva el def y la posición. Se rearma la oferta
    // desde el contenido actual y se revalida.
    if let Some((def, pos)) = accion_engendrar_desde_id(id) {
        return oferta_engendrar(mundo, actor, &def, pos).ok_or("sin_progreso");
    }
    if let Some((x, y, oferta_id)) = accion_celda_desde_id(id) {
        // El motivo preciso (alcance/requisito/ítems) es la señal que
        // el cliente necesita; colapsarlo a sin_progreso lo volvía
        // indescifrable (QA ciego).
        validar_oferta_celda(mundo, actor, x, y, &oferta_id)?;
        return oferta_celda(mundo, actor, x, y, &oferta_id).ok_or("sin_progreso");
    }
    if let Some((item, x, y)) = accion_usar_desde_id(id) {
        return oferta_usar_en_celda(mundo, actor, &item, x, y).ok_or("sin_progreso");
    }
    if let Some((torreta, ataque, pos)) = accion_disparo_punto_desde_id(id) {
        return oferta_disparo_en_punto(mundo, actor, torreta, &ataque, pos)
            .ok_or("sin_progreso");
    }
    Err("no_registrado")
}

/// Prepara una oferta por su id, sin avanzar el tick. Es el punto de
/// entrada del server: el cliente manda el id, no una `Oferta`. Puede
/// dejar efectos inmediatos aplicados; no hay rollback interno, el
/// server restaura `Mundo` desde un snapshot si algo posterior falla.
pub fn preparar_oferta(
    mundo: &mut Mundo,
    actor: Id,
    id: &str,
    revision_guardada: u64,
) -> Result<Preparada, &'static str> {
    if revision_guardada != mundo.revision() {
        return Err("revision_obsoleta");
    }
    let oferta = resolver_oferta(mundo, actor, id)?;
    preparar_accion(mundo, actor, &oferta, revision_guardada)
}

/// Resuelve, valida y aplica una oferta. Si `preparar_oferta` falla,
/// puede haber dejado efectos inmediatos ya aplicados: no hay rollback
/// interno; el server restaura `Mundo` desde un snapshot. Devuelve la
/// revisión vigente del mundo al terminar (la de la acción si el mundo
/// cambió; la guardada si el mundo siguió idéntico).
pub fn ejecutar_oferta(
    mundo: &mut Mundo,
    actor: Id,
    id: &str,
    revision_guardada: u64,
) -> Result<u64, &'static str> {
    let preparada = preparar_oferta(mundo, actor, id, revision_guardada)?;
    ejecutar_preparada(mundo, actor, preparada)
}

/// `engendrar:<def>:pos:<x>:<y>` → (def, celda en unidades). El id es
/// el contrato del cliente; solo esta acción dinámica lo necesita.
fn accion_engendrar_desde_id(id: &str) -> Option<(String, Pos)> {
    let resto = id.strip_prefix("engendrar:")?;
    let (def, coords) = resto.rsplit_once(":pos:")?;
    let (x, y) = coords.split_once(':')?;
    let x = x.parse::<i32>().ok()?;
    let y = y.parse::<i32>().ok()?;
    Some((def.to_string(), Pos::new(x, y)))
}

/// `usar:<item>:pos:<x>:<y>` → (item, x, y). El target lo elige el
/// cliente; el motor lo revalida contra el ítem y el terreno.
fn accion_usar_desde_id(id: &str) -> Option<(String, i32, i32)> {
    let resto = id.strip_prefix("usar:")?;
    let (item, coords) = resto.rsplit_once(":pos:")?;
    let (x, y) = coords.split_once(':')?;
    let x = x.parse::<i32>().ok()?;
    let y = y.parse::<i32>().ok()?;
    Some((item.to_string(), x, y))
}

/// `disparar:<ataque>:<torreta>:px:<x>:<y>` → (torreta, ataque, punto).
fn accion_disparo_punto_desde_id(id: &str) -> Option<(usize, String, Pos)> {
    let resto = id.strip_prefix("disparar:")?;
    let (cabecera, coords) = resto.rsplit_once(":px:")?;
    let (ataque, torreta) = cabecera.rsplit_once(':')?;
    let torreta = torreta.parse::<usize>().ok()?;
    let (x, y) = coords.split_once(':')?;
    let x = x.parse::<i32>().ok()?;
    let y = y.parse::<i32>().ok()?;
    Some((torreta, ataque.to_string(), Pos::new(x, y)))
}

/// `celda:<x>:<y>:<oferta>` → (x, y, id de la oferta del tile). El id
/// dinámico lo arma el cliente con la celda que apuntó; el motor lo
/// revalida contra el tile vigente.
fn accion_celda_desde_id(id: &str) -> Option<(i32, i32, String)> {
    let resto = id.strip_prefix("celda:")?;
    let mut bits = resto.splitn(3, ':');
    let x = bits.next()?.parse::<i32>().ok()?;
    let y = bits.next()?.parse::<i32>().ok()?;
    let oferta = bits.next()?.to_string();
    Some((x, y, oferta))
}

/// Prepara el disparo libre de una torreta hacia un destino ya
/// validado: fija `lock = None`, cobra la cadencia, apunta y
/// devuelve la orden. **No avanza el tick**: el driver la encola en su
/// acumulador fijo; `ejecutar_accion` da el paso después.
pub fn preparar_disparo_en_punto(
    mundo: &mut Mundo,
    actor: Id,
    torreta: usize,
    ataque_id: &str,
    destino: Pos,
) -> Result<Orden, &'static str> {
    let actor_entidad = mundo
        .entidades()
        .iter()
        .find(|e| e.id == actor)
        .cloned()
        .ok_or("no_registrado")?;
    let Some(torreta_actual) = actor_entidad.torretas.get(torreta) else {
        return Err("no_registrado");
    };
    let Some(ataque_actual) = torreta_actual.ataque_efectivo() else {
        return Err("no_registrado");
    };
    if ataque_actual.id.as_str() != ataque_id
        || ataque_actual.tipo != crate::mundo::TipoAtaque::Proyectil
    {
        return Err("no_registrado");
    }
    if torreta_actual.carga < ataque_actual.carga_minima() {
        return Err("sin_carga");
    }
    if !crate::mundo::puede_pagar_ataque(&actor_entidad, &ataque_actual) {
        return Err("sin_coste");
    }
    let Some(def) = ataque_actual.proyectil.clone() else {
        return Err("no_registrado");
    };
    let dx = destino.x as i64 - actor_entidad.pos.x as i64;
    let dy = destino.y as i64 - actor_entidad.pos.y as i64;
    if let Some(entidad) = mundo.entidades.iter_mut().find(|e| e.id == actor) {
        // La cadencia la cobra el motor al ejecutar la orden (2026-12-12);
        // pre-cobrarla aqui la haria rebotar en la aceptacion manual.
        // Tiro libre a punto: suelta la designación manual
        // para que el disparo no se re-dirija al blanco designado.
        entidad.designacion = None;
        if let Some(torreta) = entidad.torretas.get_mut(torreta) {
            torreta.lock = None;
        }
    }
    mundo.apuntar_torreta(actor, torreta, crate::rumbo::angulo(dx, dy));
    Ok(Orden::DisparoDirigido {
        id: actor,
        def,
        rumbo: (dx as i32, dy as i32),
        torreta,
    })
}

/// Dispara una torreta hacia un destino ya validado y da el
/// paso: el camino de la oferta directa, que no encola.
/// Prepara un ataque manual contra `objetivo`: busca la
/// oferta fresca, cobra lock/cooldown, apunta la torreta y aplica el
/// golpe instantáneo o devuelve la orden de proyectil. **No avanza el
/// tick**: el driver la encola en su acumulador fijo y `ejecutar_oferta`
/// da el paso después. `None` = instantáneo ya aplicado.
pub fn preparar_ataque(
    mundo: &mut Mundo,
    actor: Id,
    objetivo: Id,
) -> Result<Option<Orden>, &'static str> {
    let catalogo = catalogo_con_motivos(mundo, actor);
    let Some(oferta) = catalogo.ejecutables.iter().find(|oferta| {
        matches!(
            &oferta.accion,
            Accion::Atacar { objetivo: id, .. } if *id == objetivo
        )
    }) else {
        if let Some(bloqueada) = catalogo.bloqueadas.iter().find(|bloqueada| {
            matches!(
                &bloqueada.accion,
                Accion::Atacar { objetivo: id, .. } if *id == objetivo
            )
        }) {
            return Err(bloqueada.motivo.token());
        }
        return Err("sin_progreso");
    };
    let Accion::Atacar {
        objetivo,
        torreta,
        ataque,
    } = &oferta.accion
    else {
        return Err("sin_progreso");
    };
    preparar_ataque_accion(mundo, actor, *objetivo, *torreta, ataque)
}

fn preparar_ataque_accion(
    mundo: &mut Mundo,
    actor: Id,
    objetivo: Id,
    torreta: usize,
    ataque_id: &str,
) -> Result<Option<Orden>, &'static str> {
    let actor_entidad = mundo
        .entidades()
        .iter()
        .find(|e| e.id == actor)
        .cloned()
        .ok_or("no_registrado")?;
    let objetivo_entidad = mundo
        .entidades()
        .iter()
        .find(|e| e.id == objetivo)
        .cloned()
        .ok_or("sin_progreso")?;
    if objetivo_entidad.sin_blanco {
        return Err("sin_progreso");
    }
    let Some(torreta_actual) = actor_entidad.torretas.get(torreta) else {
        return Err("no_registrado");
    };
    let Some(ataque_actual) = torreta_actual.ataque_efectivo() else {
        return Err("no_registrado");
    };
    if ataque_actual.id.as_str() != ataque_id {
        return Err("no_registrado");
    }
    if torreta_actual.cooldown > 0
        || torreta_actual
            .cuando
            .as_ref()
            .is_some_and(|cuando| !mundo.cumple_en(cuando, Some(actor)))
    {
        return Err("sin_progreso");
    }
    if torreta_actual.carga < ataque_actual.carga_minima() {
        return Err("sin_carga");
    }
    if !crate::mundo::puede_pagar_ataque(&actor_entidad, &ataque_actual) {
        return Err("sin_coste");
    }
    // Revalida la política de blanco en la ejecución manual: la oferta
    // es la fuente normal, pero un llamador directo no puede saltarla.
    if objetivo == actor
        || !mundo.admite_bando_ataque(
            ataque_actual.politica_blanco,
            actor_entidad.bando.as_deref(),
            objetivo_entidad.bando.as_deref(),
        )
    {
        return Err("sin_progreso");
    }
    let (dx, dy) = (
        objetivo_entidad.pos.x as i64 - actor_entidad.pos.x as i64,
        objetivo_entidad.pos.y as i64 - actor_entidad.pos.y as i64,
    );
    let cadencia = ataque_actual.cadencia;
    if let Some(entidad) = mundo.entidades.iter_mut().find(|e| e.id == actor) {
        // Atacar es un objetivo explícito: manda sobre la designación
        // manual persistente y la suelta.
        entidad.designacion = None;
        if let Some(torreta) = entidad.torretas.get_mut(torreta) {
            torreta.lock = Some(objetivo);
        }
    }
    mundo.apuntar_torreta(actor, torreta, crate::rumbo::angulo(dx, dy));
    match ataque_actual.tipo {
        crate::mundo::TipoAtaque::Instantaneo => {
            // Sin orden que ejecutar, la cadencia se cobra aqui (la
            // automatica la cobra el motor al resolver el pendiente).
            if let Some(punto) = mundo
                .entidades
                .iter_mut()
                .find(|e| e.id == actor)
                .and_then(|e| e.torretas.get_mut(torreta))
            {
                punto.cooldown = cadencia;
            }
            let danio = ataque_actual.danio_con_carga(torreta_actual.carga, ataque_actual.danio);
            mundo.emitir_hecho(crate::mundo::Hecho::Disparo { tirador: actor });
            if let Some(entidad) = mundo.entidades.iter_mut().find(|e| e.id == actor) {
                crate::mundo::cobrar_ataque(entidad, &ataque_actual);
            }
            mundo.golpe_instantaneo_con_area(
                actor,
                objetivo,
                danio,
                ataque_actual.canal.as_deref(),
                ataque_actual.area.map(|mut area| {
                    if area.dominios_ataque.is_none() {
                        area.dominios_ataque = ataque_actual.dominios_ataque;
                    }
                    if area.politica_blanco.is_none() {
                        area.politica_blanco = Some(ataque_actual.politica_blanco);
                    }
                    (area, ataque_actual.centro.unwrap_or_default())
                }),
                &ataque_actual.efectos,
                ataque_actual.empuje_blanco,
            );
            if let Some(def) = ataque_actual.engendra.as_deref() {
                mundo.engendrar_junto_a(actor, def);
            }
            if let Some(torreta) = mundo
                .entidades
                .iter_mut()
                .find(|e| e.id == actor)
                .and_then(|entidad| entidad.torretas.get_mut(torreta))
            {
                torreta.carga = 0;
            }
            Ok(None)
        }
        crate::mundo::TipoAtaque::Proyectil => {
            let Some(def) = ataque_actual.proyectil.clone() else {
                return Err("no_registrado");
            };
            Ok(Some(Orden::DisparoDirigido {
                id: actor,
                def,
                rumbo: (dx as i32, dy as i32),
                torreta,
            }))
        }
    }
}

/// Lo que deja preparado una oferta: órdenes para el próximo `paso`,
/// efectos inmediatos **ya aplicados** (`Inmediata`: ataque instantáneo,
/// `Elaborar`, `Celda`), o una acción que necesita su propio tick
/// (`UsarEnCelda`/`Engendrar`). `Mundo` no aprende sesiones; la
/// atribución queda en la capa que llama. El llamador debe tratar
/// `preparar` como **commit** y hacer el `paso` al final.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preparada {
    Ordenes(Vec<Orden>),
    /// Efectos inmediatos ya aplicados; no hay órdenes. El llamador
    /// debe tratar prepare como commit y hacer el `paso`.
    Inmediata,
    UsarEnCelda { item: String, x: i32, y: i32 },
    Engendrar { def: String, pos: Pos },
}

/// Resuelve y valida una oferta sin avanzar el tick, pero **puede
/// aplicar efectos inmediatos** (lock/cooldown/daño instantáneo,
/// consumo/producción de `Elaborar`/`Celda`). `Preparada::Inmediata`
/// marca esas ofertas: el llamador debe tratar prepare como **commit**
/// y hacer un `Mundo::paso` al final (o decidir un prepare puro).
/// La revisión no cambia entre prepares; `revision_obsoleta`
/// se chequea contra el mundo vigente.
pub fn preparar_accion(
    mundo: &mut Mundo,
    actor: Id,
    oferta: &Oferta,
    revision_guardada: u64,
) -> Result<Preparada, &'static str> {
    if revision_guardada != mundo.revision() {
        return Err("revision_obsoleta");
    }
    let actor_entidad = mundo
        .entidades()
        .iter()
        .find(|e| e.id == actor)
        .cloned()
        .ok_or("no_registrado")?;
    match &oferta.accion {
        Accion::Atacar {
            objetivo,
            torreta,
            ataque: ataque_id,
        } => {
            let orden = preparar_ataque_accion(mundo, actor, *objetivo, *torreta, ataque_id)?;
            Ok(match orden {
                Some(orden) => Preparada::Ordenes(vec![orden]),
                None => Preparada::Inmediata,
            })
        }
        Accion::DispararEnPunto {
            torreta,
            ataque,
            pos,
        } => {
            validar_disparo_en_punto(mundo, actor, *torreta, ataque, *pos)?;
            let orden = preparar_disparo_en_punto(mundo, actor, *torreta, ataque, *pos)?;
            Ok(Preparada::Ordenes(vec![orden]))
        }
        Accion::Usar { item } => {
            if !item_aplicable(mundo, actor, item) {
                return Err("sin_progreso");
            }
            Ok(Preparada::Ordenes(vec![Orden::UsarItem {
                id: actor,
                item: item.clone(),
            }]))
        }
        Accion::UsarEnCelda { item, x, y } => {
            mundo
                .validar_uso_en_celda(actor, item, *x, *y)
                .map_err(|motivo| match motivo {
                    "fuera_de_alcance" => "fuera_de_alcance",
                    "sin_coste" | "sin_item" => "sin_progreso",
                    _ => "sin_progreso",
                })?;
            Ok(Preparada::UsarEnCelda {
                item: item.clone(),
                x: *x,
                y: *y,
            })
        }
        Accion::Tomar {
            de,
            contenedor,
            item,
        } => {
            if !hay_item(mundo, *de, contenedor, item, 1)
                || mundo
                    .puede_transferir(*de, contenedor, actor, "principal", item, 1)
                    .is_err()
            {
                return Err("sin_progreso");
            }
            Ok(Preparada::Ordenes(vec![Orden::TransferirItem {
                desde: *de,
                desde_contenedor: contenedor.clone(),
                hacia: actor,
                hacia_contenedor: "principal".to_string(),
                item: item.clone(),
                cantidad: 1,
            }]))
        }
        Accion::TomarCelda { x, y, item } => {
            if !celda_en_alcance(&actor_entidad, *x, *y) {
                return Err("fuera_de_alcance");
            }
            let Some(cantidad) = mundo
                .drops_en(*x, *y)
                .iter()
                .find(|stack| stack.item == *item)
                .map(|stack| stack.count)
            else {
                return Err("sin_progreso");
            };
            if mundo
                .puede_recibir(actor, "principal", item, cantidad)
                .is_err()
            {
                return Err("sin_progreso");
            }
            Ok(Preparada::Ordenes(vec![Orden::TomarDrop {
                actor,
                x: *x,
                y: *y,
                item: item.clone(),
            }]))
        }
        Accion::Depositar {
            a,
            contenedor,
            item,
        } => {
            let Some(desde) = actor_entidad.contenedor_comun_con_item(item) else {
                return Err("sin_progreso");
            };
            if mundo
                .puede_transferir(actor, &desde, *a, contenedor, item, 1)
                .is_err()
            {
                return Err("sin_progreso");
            }
            Ok(Preparada::Ordenes(vec![Orden::TransferirItem {
                desde: actor,
                desde_contenedor: desde,
                hacia: *a,
                hacia_contenedor: contenedor.clone(),
                item: item.clone(),
                cantidad: 1,
            }]))
        }
        Accion::Equipar { contenedor, item } => {
            let Some(desde) = actor_entidad.contenedor_comun_con_item(item) else {
                return Err("sin_progreso");
            };
            if !actor_entidad.es_equipo(contenedor)
                || mundo
                    .puede_transferir(actor, &desde, actor, contenedor, item, 1)
                    .is_err()
            {
                return Err("sin_progreso");
            }
            Ok(Preparada::Ordenes(vec![Orden::TransferirItem {
                desde: actor,
                desde_contenedor: desde,
                hacia: actor,
                hacia_contenedor: contenedor.clone(),
                item: item.clone(),
                cantidad: 1,
            }]))
        }
        Accion::Desequipar { contenedor, item } => {
            if !actor_entidad.es_equipo(contenedor)
                || !actor_entidad
                    .contenedores
                    .get(contenedor)
                    .and_then(|bolsa| bolsa.get(item))
                    .is_some_and(|cantidad| *cantidad > 0)
                || mundo
                    .puede_transferir(actor, contenedor, actor, "principal", item, 1)
                    .is_err()
            {
                return Err("sin_progreso");
            }
            Ok(Preparada::Ordenes(vec![Orden::TransferirItem {
                desde: actor,
                desde_contenedor: contenedor.clone(),
                hacia: actor,
                hacia_contenedor: "principal".to_string(),
                item: item.clone(),
                cantidad: 1,
            }]))
        }
        Accion::Elaborar { estacion, receta } => {
            let Some(estacion_e) = mundo
                .entidades()
                .iter()
                .find(|entidad| entidad.id == *estacion)
                .cloned()
            else {
                return Err("sin_progreso");
            };
            if !en_alcance(&actor_entidad, &estacion_e) {
                return Err("sin_progreso");
            }
            let Some(receta) = estacion_e
                .recetas
                .iter()
                .find(|candidata| candidata.id == *receta)
                .cloned()
            else {
                return Err("sin_progreso");
            };
            if mundo
                .puede_elaborar(actor, &receta.consume, &receta.produce)
                .is_err()
            {
                return Err("sin_progreso");
            }
            if let Some(cuando) = &receta.cuando
                && !crate::efectos::condicion_cumplida(cuando, &estacion_e.vars)
            {
                return Err("sin_guarda");
            }
            let consume: std::collections::BTreeMap<String, u32> = receta
                .consume
                .iter()
                .map(|(item, cantidad)| (item.clone(), *cantidad))
                .collect();
            consumir_bolsa(mundo, actor, &consume);
            {
                let Some(entidad) = mundo
                    .entidades
                    .iter_mut()
                    .find(|entidad| entidad.id == actor)
                else {
                    return Err("sin_progreso");
                };
                let bolsa = entidad
                    .contenedores
                    .entry("principal".to_string())
                    .or_default();
                for (item, cantidad) in &receta.produce {
                    *bolsa.entry(item.clone()).or_default() += *cantidad;
                }
            }
            for cambio in &receta.vars {
                if cambio.entidad {
                    mundo.fijar_var_entidad(*estacion, &cambio.var, cambio.op, cambio.value);
                } else {
                    mundo.fijar_var_global(&cambio.var, cambio.op, cambio.value);
                }
            }
            // La mutación directa se aplica antes del único paso; el
            // llamador (ejecutar_accion/server) hará ese paso.
            Ok(Preparada::Inmediata)
        }
        Accion::Engendrar { def, pos } => {
            let Some(_obra) = actor_entidad
                .engendrables
                .iter()
                .find(|obra| obra.def == *def)
                .cloned()
            else {
                return Err("no_registrado");
            };
            validar_engendrar(mundo, actor, def, *pos).map_err(|motivo| match motivo {
                "sin_saldo" | "celda_ocupada" | "camino" => "sin_progreso",
                otro => otro,
            })?;
            // El spawn necesita su propio paso (el cron puede ocupar la
            // celda); el server lo serializa como excepción.
            Ok(Preparada::Engendrar {
                def: def.clone(),
                pos: *pos,
            })
        }
        Accion::Celda { x, y, oferta: oferta_id } => {
            let (oferta, _) = validar_oferta_celda(mundo, actor, *x, *y, oferta_id)
                .map_err(|motivo| match motivo {
                    "no_registrado" => "no_registrado",
                    "fuera_de_alcance" | "requisito" | "sin_items" | "sin_var" => motivo,
                    _ => "sin_progreso",
                })?;
            consumir_bolsa(mundo, actor, &oferta.consume);
            match &oferta.accion {
                crate::AccionOferta::VarCelda { var, set, add, entrada } => {
                    let (op, valor) = match (set, add) {
                        (Some(valor), None) => (crate::mundo::VarOp::Set, *valor),
                        (None, Some(valor)) => (crate::mundo::VarOp::Add, *valor),
                        _ => return Err("no_registrado"),
                    };
                    match entrada {
                        Some(entrada) => {
                            mundo.fijar_var_casilla_en(*x, *y, *entrada, var, op, valor);
                        }
                        None => {
                            mundo.fijar_var_casilla(*x, *y, var, op, valor);
                        }
                    }
                }
                crate::AccionOferta::SetTile { tile, entrada } => {
                    let id = mundo.tile_id(tile).ok_or("no_registrado")?;
                    match entrada {
                        Some(entrada) => mundo
                            .set_tile_en(*x, *y, *entrada, id)
                            .map_err(|_| "sin_progreso")?,
                        None => mundo
                            .set_tile(*x, *y, id)
                            .map_err(|_| "sin_progreso")?,
                    }
                }
            }
            Ok(Preparada::Inmediata)
        }
    }
}

/// Ejecuta una oferta con su tick (camino de 1 cliente). No hay
/// rollback interno; el server usa `preparar_oferta` para varias
/// ofertas, restaura `Mundo` ante cualquier `Err` y hace un solo
/// `paso`. Aquí se conserva el contrato de siempre.
pub fn ejecutar_accion(
    mundo: &mut Mundo,
    actor: Id,
    oferta: &Oferta,
    revision_guardada: u64,
) -> Result<u64, &'static str> {
    let preparada = preparar_accion(mundo, actor, oferta, revision_guardada)?;
    ejecutar_preparada(mundo, actor, preparada)
}

/// Aplica una `Preparada` con su tick. El server la usa para una
/// oferta suelta o para una excepción serializada; en un lote, junta
/// `Ordenes`/`Inmediata` y hace **un** `paso` él mismo.
pub fn ejecutar_preparada(
    mundo: &mut Mundo,
    actor: Id,
    preparada: Preparada,
) -> Result<u64, &'static str> {
    match preparada {
        Preparada::Ordenes(ordenes) => {
            mundo.paso(&ordenes);
            Ok(mundo.revision())
        }
        Preparada::Inmediata => {
            mundo.paso(&[]);
            Ok(mundo.revision())
        }
        Preparada::UsarEnCelda { item, x, y } => {
            mundo
                .paso_usar_en_celda(actor, &item, x, y)
                .map_err(|_| "sin_progreso")?;
            Ok(mundo.revision())
        }
        Preparada::Engendrar { def, pos } => {
            let Some(obra) = mundo
                .entidades()
                .iter()
                .find(|entidad| entidad.id == actor)
                .and_then(|entidad| {
                    entidad
                        .engendrables
                        .iter()
                        .find(|obra| obra.def == def)
                        .cloned()
                })
            else {
                return Err("no_registrado");
            };
            // El schedule del tick corre antes que el spawn: si una
            // oleada ocupa la celda, la obra no nace y no se cobra. El
            // spawn se resuelve después del `paso`; la revisión se
            // revalida porque la mutación ya no ocurre dentro de él.
            mundo.paso(&[]);
            let Some(id) = mundo.engendrar_por_def(&def, pos) else {
                return Err("sin_progreso");
            };
            mundo.emitir_hecho(Hecho::Aparicion { id });
            mundo.fijar_var_global(&obra.var, crate::mundo::VarOp::Add, -obra.costo);
            mundo.drenar_hechos();
            mundo.revalidar_revision();
            Ok(mundo.revision())
        }
    }
}

fn item_aplicable(mundo: &Mundo, actor: Id, item: &str) -> bool {
    mundo.item_utilizable(actor, item)
}

fn hay_item(mundo: &Mundo, id: Id, contenedor: &str, item: &str, cantidad: u32) -> bool {
    mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.contenedores.get(contenedor))
        .and_then(|b| b.get(item))
        .copied()
        .is_some_and(|tiene| tiene >= cantidad)
}

impl Foto {
    /// Foto de cortesía (mundo pre-inicialización). El primer `paso`
    /// computa la real; nunca se publica vacía.
    pub(crate) fn vacía() -> Self {
        Foto { digest: None }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pos;
    use crate::Colision;
    use std::collections::HashMap;

    fn torreta_prueba(rango: i32) -> crate::mundo::Torreta {
        crate::mundo::Torreta {
            offset: (0, 0),
            giro: 0,
            arco: None,
            canon: 0,
            ataque: Some(crate::mundo::AtaqueDef {
                id: "piedra".into(),
                tipo: crate::mundo::TipoAtaque::Proyectil,
                alcance: rango,
                cadencia: 20,
                danio: 0,
                canal: None,
                colision: crate::mundo::Colision::Todo,
                proyectil: Some("piedra".into()),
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
            descanso: None,
            descanso_dir: 0,
            descanso_pausa: 0,
            manual_rumbo: None,
            manual_ticks: 0,
            ticks_sin_lock: 0,

            cargando: false,

            carga: 0,
            predecir: false,
        }
}

    fn mundo_de_agencia(semilla: u64) -> (Mundo, Id, Id, Id) {
        let mut mundo = Mundo::nuevo(semilla).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let crudo_cuerpo = |hp: Option<i32>, vel_max: i32| crate::Cuerpo {
            hp,
            vel_max,
            giro: Some(1024),
            ..crate::Cuerpo::nuevo()
        };
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta_prueba(8192)],
                ..crudo_cuerpo(None, 1024)
            },
        );
        let a = mundo.engendrar_def(Pos::new(3072, 2048), (0, 0), "ogro", crudo_cuerpo(Some(2), 1024));
        let b = mundo.engendrar_def(Pos::new(5120, 1024), (0, 0), "jabali", crudo_cuerpo(Some(1), 1024));
        (mundo.con_asiento(Some(jugador)).con_foto_inicial(), jugador, a, b)
    }

    /// Mundo mínimo con dos bandos: el jugador (azul) persigue al
    /// aliado y al enemigo; el aliado está más cerca. Sirve para
    /// probar el filtro de bando en catálogo y steering.
    fn mundo_bandos() -> (Mundo, Id, Id, Id) {
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                bando: Some("azul".into()),
                torretas: vec![torreta_prueba(8192)],
                perseguir: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["aliado".into(), "enemigo".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                ..crate::Cuerpo::nuevo()
            },
        );
        let aliado = mundo.engendrar_def(
            Pos::new(2048, 1024),
            (0, 0),
            "aliado",
            crate::Cuerpo {
                bando: Some("azul".into()),
                hp: Some(1),
                ..crate::Cuerpo::nuevo()
            },
        );
        let enemigo = mundo.engendrar_def(
            Pos::new(4096, 1024),
            (0, 0),
            "enemigo",
            crate::Cuerpo {
                bando: Some("rojo".into()),
                hp: Some(1),
                ..crate::Cuerpo::nuevo()
            },
        );
        (
            mundo.con_asiento(Some(jugador)).con_foto_inicial(),
            jugador,
            aliado,
            enemigo,
        )
    }

    #[test]
    fn el_catalogo_no_ofrece_atacar_a_un_aliado() {
        let (mundo, jugador, aliado, enemigo) = mundo_bandos();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == enemigo)),
            "el enemigo sí se ofrece"
        );
        assert!(
            !ofertas.iter().any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == aliado)),
            "el aliado no se ofrece como blanco"
        );
    }

    #[test]
    fn el_catalogo_ofrece_aliado_si_el_ataque_es_para_todos() {
        let (mut mundo, jugador, aliado, _enemigo) = mundo_bandos();
        let idx = mundo
            .entidades
            .iter()
            .position(|e| e.id == jugador)
            .expect("jugador");
        mundo.entidades[idx].torretas[0]
            .ataque
            .as_mut()
            .expect("ataque")
            .politica_blanco = crate::mundo::PoliticaBlanco::Todos;
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == aliado)),
            "con `politica_blanco: todos` el aliado también se ofrece"
        );
    }

    #[test]
    fn el_catalogo_con_politica_aliados_ofrece_aliado_y_no_enemigo() {
        let (mut mundo, jugador, aliado, enemigo) = mundo_bandos();
        let idx = mundo
            .entidades
            .iter()
            .position(|e| e.id == jugador)
            .expect("jugador");
        let ataque = mundo.entidades[idx].torretas[0]
            .ataque
            .as_mut()
            .expect("ataque");
        ataque.danio = 0;
        ataque.politica_blanco = crate::mundo::PoliticaBlanco::Aliados;
        ataque.efectos = vec![crate::mundo::EfectoDef {
            inmediato: false,
            id: "reparacion".into(),
            grupo: None,
            grupo_tope: None,
            duracion_ticks: 20,
            cada_ticks: 2,
            ops: vec![crate::mundo::EfectoOp::Cura { cantidad: 1 }],
            modificadores: Vec::new(),
        }];
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == aliado)),
            "politica_blanco aliados ofrece al aliado como blanco de apoyo"
        );
        assert!(
            !ofertas.iter().any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == enemigo)),
            "politica_blanco aliados no ofrece al enemigo"
        );
    }

    #[test]
    fn disparo_en_punto_limpia_lock_y_designacion() {
        let (mut mundo, jugador, a, _b) = mundo_de_agencia(7);
        mundo.entidades[0].designacion = Some(a);
        mundo.entidades[0].torretas[0].lock = Some(a);
        let orden = preparar_disparo_en_punto(
            &mut mundo,
            jugador,
            0,
            "piedra",
            Pos::new(2048, 1024),
        )
        .expect("prepara el disparo a punto");
        assert!(matches!(orden, Orden::DisparoDirigido { .. }));
        assert_eq!(mundo.entidades()[0].designacion, None);
        let torreta = &mundo.entidades()[0].torretas[0];
        assert_eq!(torreta.lock, None);
    }

    #[test]
    fn atacar_limpia_designacion_manual_tras_fijar_blanco() {
        let (mut mundo, jugador, a, b) = mundo_de_agencia(7);
        mundo.paso(&[Orden::FijarBlanco {
            id: jugador,
            objetivo: Some(a),
        }]);
        assert_eq!(mundo.entidades()[0].designacion, Some(a));
        assert_eq!(mundo.entidades()[0].torretas[0].lock, Some(a));
        preparar_ataque(&mut mundo, jugador, b).expect("prepara Atacar a b");
        assert_eq!(
            mundo.entidades()[0].designacion, None,
            "Atacar manda sobre la designación manual y la suelta"
        );
        let torreta = &mundo.entidades()[0].torretas[0];
        assert_eq!(torreta.lock, Some(b));
        let propio = propio_de(&mundo, jugador).expect("propio");
        assert_eq!(propio.designacion, None);
    }

    /// Una oferta de ataque no puede prometer un blanco
    /// dentro de un muro o detrás de uno; el proyectil muere antes.
    #[test]
    fn atacar_no_ofrece_blancos_detras_de_muro_o_en_celda_solida() {
        let mapa = crate::Mapa::desde_texto(
            "########\n#..#...#\n#..#...#\n########",
            "#",
        )
        .unwrap();
        let mut mundo = Mundo::nuevo(1)
            .con_mapa(mapa)
            .con_proyectiles(vec![crate::ProyectilDef {
                hereda_velocidad: 0,
                id: "puno".into(),
                vel: 1024,
                vel_inicial: None,
                acel: 0,
                ttl: 20,
                danio: 1,
                canal: None,
                radio: 128,
                guiado: None,
                fric: 0,
                colision: Colision::Todo,
                al_expirar: None,
                al_impactar: None,
                punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
                efectos: Vec::new(),
                            rebotes: 0,
                empuje_blanco: 0,
            }]);
        let actor = mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "actor",
            crate::mundo::Cuerpo {
                torretas: vec![crate::mundo::Torreta {
                    offset: (0, 0),
                    giro: 1024,
                    arco: None,
                    canon: 0,
                    ataque: None,
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                                cuando: None,
                                auto: true,
    origen: None,
    retorno: None,
    descanso: None,
    descanso_dir: 0,
    descanso_pausa: 0,
    manual_rumbo: None,
    manual_ticks: 0,
    ticks_sin_lock: 0,

    carga: 0,
    cargando: false,
                    predecir: false,
}],
                ..crate::mundo::Cuerpo::nuevo()
            },
        );
        let detras = mundo.engendrar_def(
            Pos::desde_celda(5, 1),
            (0, 0),
            "detras",
            crate::mundo::Cuerpo { hp: Some(1), ..crate::mundo::Cuerpo::nuevo() },
        );
        let dentro = mundo.engendrar_def(
            Pos::desde_celda(3, 1),
            (0, 0),
            "dentro",
            crate::mundo::Cuerpo { hp: Some(1), ..crate::mundo::Cuerpo::nuevo() },
        );
        let ofertas = catalogo_de_actor(&mundo, actor);
        assert!(
            !ofertas
                .iter()
                .any(|oferta| oferta.id == format!("atacar:cuerpo:{}", detras.0)),
            "detrás del muro no se ofrece"
        );
        assert!(
            !ofertas
                .iter()
                .any(|oferta| oferta.id == format!("atacar:cuerpo:{}", dentro.0)),
            "dentro de un muro no se ofrece"
        );
    }

    /// (QA): atacar a quemarropa no puede devolver ok sin dañar.
    /// El fixture usa un proyectil corto (un ataque instantáneo ya pega en el tick);
    /// el blanco en la misma celda debe recibir el impacto por el
    /// barrido de colisión.
    #[test]
    fn atacar_a_quemarropa_dana_al_blanco() {
        let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "puno".into(),
            vel: 2048,
            vel_inicial: None,
            acel: 0,
            ttl: 2,
            danio: 1,
            canal: None,
            radio: 200,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let actor = mundo.engendrar_def(
            Pos::new(0, 0),
            (0, 0),
            "actor",
            crate::mundo::Cuerpo {
                torretas: vec![crate::mundo::Torreta {
                    offset: (0, 0),
                    giro: 1024,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "puno".into(),
                        tipo: crate::mundo::TipoAtaque::Proyectil,
                        alcance: 4096,
                        cadencia: 1,
                        danio: 0,
                        canal: None,
                        colision: Colision::Todo,
                        proyectil: Some("puno".into()),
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
    descanso: None,
    descanso_dir: 0,
    descanso_pausa: 0,
    manual_rumbo: None,
    manual_ticks: 0,
    ticks_sin_lock: 0,

    cargando: false,

    carga: 0,
                    predecir: false,
}],
                ..crate::mundo::Cuerpo::nuevo()
            },
        );
        let blanco = mundo.engendrar_def(
            Pos::new(0, 0),
            (0, 0),
            "blanco",
            crate::mundo::Cuerpo { hp: Some(5), ..crate::mundo::Cuerpo::nuevo() },
        );
        let oferta = catalogo_de_actor(&mundo, actor)
            .into_iter()
            .find(|oferta| {
                matches!(
                    &oferta.accion,
                    Accion::Atacar { objetivo, .. } if *objetivo == blanco
                )
            })
            .expect("el blanco a quemarropa se oferta");
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, actor, &oferta.id, revision).expect("el ataque se ejecuta");
        let hp = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == blanco)
            .and_then(|entidad| entidad.hp);
        assert_eq!(hp, Some(4), "el puño a quemarropa daña");
    }

    #[test]
    fn el_steering_cercano_no_elige_aliados() {
        let (mut mundo, jugador, _, enemigo) = mundo_bandos();
        mundo.paso(&[]);
        let lock = mundo
            .entidades()
            .iter()
            .find(|e| e.id == jugador)
            .and_then(|e| e.memoria.objetivo);
        assert_eq!(lock, Some(enemigo), "el lock salta al aliado y toma el enemigo");
    }

    #[test]
    fn el_verbo_del_utility_filtra_ofertas() {
        crate::faro::asegurar_mapas_prueba();
        let raiz = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
        let mut manifiesto =
            crate::faro::cargar(&raiz, "lab_utilidad_general_mvsr").expect("lab general");
        let agente = manifiesto.jugador_vivo().expect("agente");
        fn poner_verbo(mundo: &mut crate::Mundo, agente: Id, verbo: &str) {
            let utilidad = mundo
                .entidades
                .iter_mut()
                .find(|entidad| entidad.id == agente)
                .and_then(|entidad| entidad.utilidad.as_mut())
                .expect("el agente declara utility");
            utilidad.verbo = Some(verbo.to_string());
        }
        poner_verbo(&mut manifiesto.mundo, agente, "atacar");
        let oferta = mejor_oferta(&manifiesto.mundo, agente).expect("hay ataque");
        assert!(matches!(oferta.accion, Accion::Atacar { .. }));
        poner_verbo(&mut manifiesto.mundo, agente, "usar");
        let oferta = mejor_oferta(&manifiesto.mundo, agente).expect("hay uso");
        assert!(matches!(oferta.accion, Accion::Usar { .. }));
    }

    #[test]
    fn foto_es_determinista_y_cambia_cuando_cambia_el_mundo() {
        let (mundo1, _, _, _) = mundo_de_agencia(7);
        let (mundo2, _, _, _) = mundo_de_agencia(7);
        assert_eq!(foto(&mundo1), foto(&mundo2), "mismo mundo = misma foto");
        let mut mundo3 = mundo_de_agencia(7).0;
        let a = mundo3.entidades()[1].id;
        mundo3.paso(&[Orden::Velocidad { id: a, vel: (256, 0) }]);
        assert_ne!(foto(&mundo3), foto(&mundo2), "velocidad distinta = foto distinta");
    }

    #[test]
    fn catalogo_genera_solo_acciones_discretas() {
        let (mundo, jugador, a, b) = mundo_de_agencia(7);
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert_eq!(ofertas.iter().filter(|o| o.verbo == "atacar").count(), 2);
        assert!(!ofertas.iter().any(|o| o.verbo == "mover"));
        assert!(!ofertas.iter().any(|o| o.verbo == "apuntar"));
        assert!(ofertas.iter().any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == a)));
        assert!(ofertas.iter().any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == b)));
        // El catálogo es determinista: mismo mundo = mismo vector.
        let ofertas2 = catalogo_de_actor(&mundo, jugador);
        assert_eq!(ofertas, ofertas2);
        // La audiencia: el jugador declarado es avatar, el resto no.
        assert!(ofertas.iter().all(|o| o.audiencia == Audiencia::Avatar));
        assert!(catalogo_de_actor(&mundo, a).iter().all(|o| o.audiencia == Audiencia::Cualquiera));
        // La vista del camino es pública: la revisión de la oferta coincide.
        assert!(ofertas.iter().all(|o| o.revision == mundo.revision()));
    }

    #[test]
    fn id_verbo_y_target_se_derivan_de_la_accion() {
        let (mundo, jugador, a, _) = mundo_de_agencia(7);
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas
                .iter()
                .any(|o| matches!(&o.accion, Accion::Atacar { .. })),
            "el catálogo debe publicar atacar"
        );
        for oferta in &ofertas {
            assert_eq!(oferta.id, oferta.accion.id(), "id derivado");
            assert_eq!(oferta.verbo, oferta.accion.verbo(), "verbo derivado");
            assert_eq!(
                oferta.target,
                Some(oferta.accion.target()),
                "target derivado"
            );
        }
        let atacar = ofertas
            .iter()
            .find(|o| matches!(&o.accion, Accion::Atacar { .. }))
            .expect("hay atacar");
        assert_eq!(atacar.id, format!("atacar:piedra:0:cuerpo:{}", a.0));
    }

    #[test]
    fn atacar_exige_punto_de_disparo() {
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "nucleo",
            crate::Cuerpo::nuevo(),
        );
        mundo.engendrar_def(
            Pos::new(2048, 1024),
            (0, 0),
            "enemigo",
            crate::Cuerpo::nuevo(),
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            !ofertas.iter().any(|oferta| oferta.verbo == "atacar"),
            "sin torreta no se publica atacar: {ofertas:?}"
        );
    }

    #[test]
    fn portador_ninguna_con_area_si_publica_atacar() {
        let con_area = |area: Option<crate::mundo::ImpactoArea>| {
            let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
                hereda_velocidad: 0,
                id: "bomba".into(),
                vel: 1024,
                vel_inicial: None,
                acel: 0,
                ttl: 10,
                danio: 0,
                canal: None,
                radio: 128,
                guiado: None,
                fric: 0,
                colision: Colision::Ninguna,
                al_expirar: area,
                al_impactar: None,
                punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
                efectos: Vec::new(),
                            rebotes: 0,
                empuje_blanco: 0,
            }]);
            let jugador = mundo.engendrar_def(
                Pos::new(1024, 1024),
                (0, 0),
                "canon",
                crate::Cuerpo {
                    torretas: vec![crate::mundo::Torreta {
                        offset: (0, 0),
                        giro: 0,
                        arco: None,
                        canon: 0,
                        ataque: Some(crate::mundo::AtaqueDef {
                            id: "canon".into(),
                            tipo: crate::mundo::TipoAtaque::Proyectil,
                            alcance: 8192,
                            cadencia: 10,
                            danio: 0,
                            canal: None,
                            colision: Colision::Ninguna,
                            proyectil: Some("bomba".into()),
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
    descanso: None,
    descanso_dir: 0,
    descanso_pausa: 0,
    manual_rumbo: None,
    manual_ticks: 0,
    ticks_sin_lock: 0,

    cargando: false,

    carga: 0,
                        predecir: false,
}],
                    ..crate::Cuerpo::nuevo()
                },
            );
            mundo.engendrar_def(
                Pos::new(4096, 1024),
                (0, 0),
                "blanco",
                crate::Cuerpo { hp: Some(3), ..crate::Cuerpo::nuevo() },
            );
            let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
            (mundo, jugador)
        };

        let (mundo, jugador) = con_area(Some(crate::mundo::ImpactoArea { radio: 1024, danio: 2, celdas: None, falloff: None, dominios_ataque: None , efectos: vec![] , bloquea: false, politica_blanco: None, empuje_blanco: 0, detona_al_impactar: false }));
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|oferta| oferta.verbo == "atacar"),
            "un portador `ninguna` con área sí daña: {ofertas:?}"
        );
        let (mundo, jugador) = con_area(None);
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            !ofertas.iter().any(|oferta| oferta.verbo == "atacar"),
            "sin área, `ninguna` no promete daño: {ofertas:?}"
        );
    }

    #[test]
    fn atacar_no_publica_blancos_fuera_del_dominio() {
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let mut torreta = torreta_prueba(8192);
        torreta
            .ataque
            .as_mut()
            .expect("la torreta de prueba trae ataque")
            .dominios_ataque = Some(2);
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta],
                ..crate::Cuerpo::nuevo()
            },
        );
        let tanque = mundo.engendrar_def(
            Pos::new(3584, 1024),
            (0, 0),
            "tanque",
            crate::Cuerpo {
                hp: Some(10),
                bando: Some("rojo".into()),
                dominios: 1,
                ..crate::Cuerpo::nuevo()
            },
        );
        let volador = mundo.engendrar_def(
            Pos::new(7680, 1024),
            (0, 0),
            "volador",
            crate::Cuerpo {
                hp: Some(10),
                bando: Some("rojo".into()),
                dominios: 2,
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            !ofertas.iter().any(|oferta| matches!(
                &oferta.accion,
                Accion::Atacar { objetivo, .. } if *objetivo == tanque
            )),
            "sin oferta al tanque fuera del dominio: {ofertas:?}"
        );
        assert!(
            ofertas.iter().any(|oferta| matches!(
                &oferta.accion,
                Accion::Atacar { objetivo, .. } if *objetivo == volador
            )),
            "sí hay oferta al volador dentro del dominio: {ofertas:?}"
        );
    }

    #[test]
    fn atacar_solo_publica_blancos_dentro_del_alcance() {
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta_prueba(2048)],
                ..crate::Cuerpo::nuevo()
            },
        );
        let cerca = mundo.engendrar_def(
            Pos::new(2048, 1024),
            (0, 0),
            "cerca",
            crate::Cuerpo { hp: Some(1), ..crate::Cuerpo::nuevo() },
        );
        let lejos = mundo.engendrar_def(
            Pos::new(8192, 1024),
            (0, 0),
            "lejos",
            crate::Cuerpo { hp: Some(1), ..crate::Cuerpo::nuevo() },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|oferta| matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == cerca)),
            "el blanco cercano se ofrece"
        );
        assert!(
            !ofertas.iter().any(|oferta| matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == lejos)),
            "el blanco fuera de alcance no se ofrece"
        );
    }

    #[test]
    fn disparar_en_punto_usa_el_vector_exacto() {
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta_prueba(4096)],
                ..crate::Cuerpo::nuevo()
            },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let destino = Pos::new(2024, 1524);
        let oferta = oferta_disparo_en_punto(&mundo, jugador, 0, "piedra", destino)
            .expect("el punto exacto está en alcance");
        assert_eq!(
            oferta.id,
            "disparar:piedra:0:px:2024:1524",
            "el id lleva unidades 1024, no celdas"
        );
        ejecutar_oferta(&mut mundo, jugador, &oferta.id, oferta.revision)
            .expect("el disparo al punto se ejecuta");
        let bala = &mundo.proyectiles()[0];
        assert!(bala.vel.0 > 0 && bala.vel.1 > 0);
        let razon = bala.vel.1 as f64 / bala.vel.0 as f64;
        assert!(
            (razon - 0.5).abs() < 0.02,
            "la bala sigue el vector exacto (1000, 500): {razon}"
        );
    }

    #[test]
    fn disparar_a_coordenadas_extremas_no_paniquea() {
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta_prueba(4096)],
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        assert!(
            oferta_disparo_en_punto(
                &mundo,
                jugador,
                0,
                "piedra",
                Pos::new(i32::MIN, i32::MIN)
            )
            .is_none(),
            "el punto extremo se rechaza sin desbordar"
        );
        assert!(
            oferta_disparo_en_celda(&mundo, jugador, 0, "piedra", i32::MIN, i32::MAX)
                .is_none(),
            "la celda extrema se rechaza sin desbordar"
        );
    }

    #[test]
    fn el_ataque_de_solo_celdas_se_publica_como_atacar() {
        use crate::mundo::{AtaqueDef, CentroArea, DanioCelda, ImpactoArea, TipoAtaque};
        let mut mundo = Mundo::nuevo(7);
        let mut torreta = torreta_prueba(4096);
        torreta.ataque = Some(AtaqueDef {
            id: "golpe".into(),
            tipo: TipoAtaque::Instantaneo,
            alcance: 4096,
            cadencia: 10,
            danio: 0,
            canal: None,
            colision: Colision::Todo,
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
            centro: Some(CentroArea::Objetivo),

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
        });
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta],
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::new(2048, 1024),
            (0, 0),
            "blanco",
            crate::Cuerpo {
                hp: Some(3),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas
                .iter()
                .any(|oferta| matches!(&oferta.accion, Accion::Atacar { .. })),
            "un área de solo celdas sigue siendo una oferta útil: {ofertas:?}"
        );
    }

    #[test]
    fn disparar_en_celda_sale_sin_blanco_y_respeta_alcance_y_cooldown() {
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta_prueba(4096)],
                ..crate::Cuerpo::nuevo()
            },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let oferta =
            oferta_disparo_en_celda(&mundo, jugador, 0, "piedra", 3, 1).expect("celda en alcance");
        assert_eq!(oferta.id, "disparar:piedra:0:px:3584:1536");
        ejecutar_oferta(&mut mundo, jugador, &oferta.id, oferta.revision)
            .expect("el disparo libre se ejecuta");
        assert_eq!(mundo.proyectiles().len(), 1, "la bala sale sin blanco");
        let torreta = &mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == jugador)
            .unwrap()
            .torretas[0];
        assert!(torreta.cooldown > 0, "el disparo comparte el cooldown");
        assert!(
            oferta_disparo_en_celda(&mundo, jugador, 0, "piedra", 3, 1).is_none(),
            "el cooldown bloquea la siguiente"
        );
        assert!(
            oferta_disparo_en_celda(&mundo, jugador, 0, "piedra", 30, 1).is_none(),
            "fuera de alcance no se ofrece"
        );
    }

    #[test]
    fn atacar_instantaneo_con_area_dana_alrededor_del_objetivo() {
        use crate::mundo::{AtaqueDef, CentroArea, ImpactoArea, TipoAtaque};
        let mut mundo = Mundo::nuevo(7);
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                hp: Some(10),
                torretas: vec![crate::mundo::Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(AtaqueDef {
                        id: "onda".into(),
                        tipo: TipoAtaque::Instantaneo,
                        alcance: 4096,
                        cadencia: 20,
                        danio: 1,
                        canal: None,
                        colision: Colision::Todo,
                        proyectil: None,
                        area: Some(ImpactoArea { radio: 1024, danio: 2, celdas: None, falloff: None, dominios_ataque: None , efectos: vec![] , bloquea: false, politica_blanco: None, empuje_blanco: 0 , detona_al_impactar: false, }),
                        centro: Some(CentroArea::Objetivo),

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
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let objetivo = mundo.engendrar_def(
            Pos::desde_celda(3, 0),
            (0, 0),
            "objetivo",
            crate::Cuerpo { hp: Some(10), ..crate::Cuerpo::nuevo() },
        );
        let vecino = mundo.engendrar_def(
            Pos::desde_celda(4, 0),
            (0, 0),
            "vecino",
            crate::Cuerpo { hp: Some(10), ..crate::Cuerpo::nuevo() },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let oferta = catalogo_de_actor(&mundo, jugador)
            .into_iter()
            .find(|o| {
                matches!(&o.accion, Accion::Atacar { objetivo: id, .. } if *id == objetivo)
            })
            .expect("publica atacar");
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, &oferta.id, revision)
            .expect("el ataque instantáneo ejecuta");
        let hp = |id| mundo.entidades().iter().find(|e| e.id == id).and_then(|e| e.hp);
        assert_eq!(hp(objetivo), Some(7), "contacto 1 + área 2");
        assert_eq!(hp(vecino), Some(8), "el área alcanza la celda vecina");
    }

    #[test]
    fn atacar_exige_plantilla_de_proyectil() {
        let mut mundo = Mundo::nuevo(7);
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![crate::mundo::Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: None,
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                                cuando: None,
                                auto: true,
    origen: None,
    retorno: None,
    descanso: None,
    descanso_dir: 0,
    descanso_pausa: 0,
    manual_rumbo: None,
    manual_ticks: 0,
    ticks_sin_lock: 0,

    carga: 0,
    cargando: false,
                    predecir: false,
}],
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(Pos::new(3072, 2048), (0, 0), "ogro", crate::Cuerpo::nuevo());
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            !ofertas.iter().any(|o| o.verbo == "atacar"),
            "sin plantilla de proyectil no se publica atacar: {ofertas:?}"
        );
    }

    #[test]
    fn catalogo_publica_y_ejecuta_tomar_y_usar() {
        use crate::mundo::ItemRuntime;
        let mut mundo = Mundo::nuevo(7);
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("racion".to_string(), 1)]),
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let cofre = mundo.engendrar_def(
            Pos::new(2048, 2048),
            (0, 0),
            "cofre",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("pocion".to_string(), 1)]),
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.items.insert(
            "racion".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: vec![("energia".into(), 10)],
                heal: 0,
                tags: Vec::new(),
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        mundo.items.insert(
            "pocion".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: vec![("energia".into(), 5)],
                heal: 0,
                tags: Vec::new(),
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let mut mundo = mundo
            .con_vars_globales(vec![(
                    "energia".to_string(),
                    crate::mundo::VarDef {
                        cuenta_regresiva: false,
                        al_cero_entidad: None,
                        init: 50,
                        min: Some(0),
                        max: Some(100),
                    },
                )])
            .con_asiento(Some(jugador))
            .con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        let usar = ofertas
            .iter()
            .find(|o| o.id == "usar:racion")
            .expect("publica usar");
        let tomar = ofertas
            .iter()
            .find(|o| o.id.starts_with("tomar:cuerpo:"))
            .expect("publica tomar");
        let depositar = ofertas
            .iter()
            .find(|o| o.id.starts_with("depositar:cuerpo:"))
            .expect("publica depositar");
        assert_eq!(usar.target, Some(TargetRef::Mismo));
        assert_eq!(tomar.target, Some(TargetRef::Entidad(cofre.0)));
        assert_eq!(depositar.target, Some(TargetRef::Entidad(cofre.0)));

        let rev = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, &tomar.id, rev).expect("tomar ejecuta");
        assert_eq!(
            mundo.contenedores_de(cofre).and_then(|b| b.get("principal")).and_then(|b| b.get("pocion")),
            None
        );
        assert_eq!(
            mundo.contenedores_de(jugador).and_then(|b| b.get("principal")).and_then(|b| b.get("pocion")),
            Some(&1)
        );
        let rev = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, "usar:racion", rev).expect("usar ejecuta");
        assert_eq!(mundo.vars().get("energia"), Some(&60));
    }

    #[test]
    fn el_catalogo_mira_todas_las_bolsas_y_respeta_el_filtro() {
        use crate::mundo::{ContenedorDef, ItemRuntime};
        let mut mundo = Mundo::nuevo(7);
        mundo.items.insert(
            "baya".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 2,
                tags: vec!["comida".into()],
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        mundo.items.insert(
            "piedra".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: vec!["material".into()],
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                hp: Some(1),
                hp_max: Some(10),
                contenedores: HashMap::from([
                    (
                        "principal".to_string(),
                        HashMap::from([("piedra".to_string(), 1)]),
                    ),
                    (
                        "mochila".to_string(),
                        HashMap::from([("baya".to_string(), 1)]),
                    ),
                ]),
                contenedores_def: HashMap::from([(
                    "principal".to_string(),
                    ContenedorDef {
                        comun: crate::vocabulario::ContenedorDef {
                            acepta: vec!["material".into()],
                            max: Some(1),
                            ..crate::vocabulario::ContenedorDef::default()
                        },
                        ..ContenedorDef::default()
                    },
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::new(2048, 2048),
            (0, 0),
            "cofre",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("baya".to_string(), 1)]),
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|oferta| oferta.id == "usar:baya"),
            "la baya de la mochila se ofrece: {ofertas:?}"
        );
        assert!(
            !ofertas.iter().any(|oferta| oferta.verbo == "tomar"),
            "la principal llena/filtrada no publica tomar: {ofertas:?}"
        );
    }

    #[test]
    fn equipar_y_desequipar_mueven_por_los_slots() {
        use crate::mundo::{ContenedorDef, ItemRuntime};
        let mut mundo = Mundo::nuevo(7);
        mundo.items.insert(
            "hacha".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: vec!["herramienta".into()],
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("hacha".to_string(), 1)]),
                )]),
                contenedores_def: HashMap::from([(
                    "mano".to_string(),
                    ContenedorDef {
                        comun: crate::vocabulario::ContenedorDef {
                            acepta: vec!["herramienta".into()],
                            max: Some(1),
                            equipo: true,
                            ..crate::vocabulario::ContenedorDef::default()
                        },
                        ..ContenedorDef::default()
                    },
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        let equipar = ofertas
            .iter()
            .find(|oferta| oferta.id == "equipar:mano:hacha")
            .expect("publica equipar")
            .clone();
        assert_eq!(equipar.target, Some(TargetRef::Mismo));
        let revision = mundo.revision();
        let rev = ejecutar_oferta(&mut mundo, jugador, &equipar.id, revision)
            .expect("equipar ejecuta");
        assert_eq!(
            mundo.contenedores_de(jugador).and_then(|b| b.get("mano")).and_then(|b| b.get("hacha")),
            Some(&1)
        );
        assert!(
            mundo
                .contenedores_de(jugador)
                .and_then(|b| b.get("principal"))
                .is_none_or(|b| !b.contains_key("hacha")),
            "la principal queda sin el hacha equipada"
        );

        let ofertas = catalogo_de_actor(&mundo, jugador);
        let desequipar = ofertas
            .iter()
            .find(|oferta| oferta.id == "desequipar:mano:hacha")
            .expect("publica desequipar")
            .clone();
        ejecutar_oferta(&mut mundo, jugador, &desequipar.id, rev).expect("desequipar ejecuta");
        assert_eq!(
            mundo.contenedores_de(jugador).and_then(|b| b.get("principal")).and_then(|b| b.get("hacha")),
            Some(&1)
        );
        assert!(
            mundo
                .contenedores_de(jugador)
                .and_then(|b| b.get("mano"))
                .is_none_or(|b| !b.contains_key("hacha")),
            "el slot queda vacío"
        );
    }

    #[test]
    fn equipar_respeta_acepta_y_max() {
        use crate::mundo::{ContenedorDef, ItemRuntime};
        let mut mundo = Mundo::nuevo(7);
        for (item, tags) in [
            ("hacha", vec!["herramienta"]),
            ("pico", vec!["herramienta"]),
            ("baya", vec!["comida"]),
        ] {
            mundo.items.insert(
                item.into(),
                ItemRuntime {
                    capas: Vec::new(),
                    da_var: Vec::new(),
                    heal: 0,
                    tags: tags.into_iter().map(String::from).collect(),
                    dimensiones: HashMap::new(),
                    modificadores: Vec::new(),
                    ataque: None,
                },
            );
        }
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([
                        ("hacha".to_string(), 1),
                        ("pico".to_string(), 1),
                        ("baya".to_string(), 1),
                    ]),
                )]),
                contenedores_def: HashMap::from([(
                    "mano".to_string(),
                    ContenedorDef {
                        comun: crate::vocabulario::ContenedorDef {
                            acepta: vec!["herramienta".into()],
                            max: Some(1),
                            equipo: true,
                            ..crate::vocabulario::ContenedorDef::default()
                        },
                        ..ContenedorDef::default()
                    },
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|o| o.id == "equipar:mano:hacha"),
            "el hacha entra"
        );
        assert!(
            !ofertas.iter().any(|o| o.id == "equipar:mano:baya"),
            "la baya no es herramienta"
        );
        let revision = mundo.revision();
        let rev = ejecutar_oferta(&mut mundo, jugador, "equipar:mano:hacha", revision)
            .expect("equipar hacha");
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            !ofertas.iter().any(|o| o.id == "equipar:mano:pico"),
            "el slot `max: 1` ya está lleno"
        );
        assert_eq!(rev, mundo.revision());
    }

    #[test]
    fn desequipar_no_se_ofrece_si_la_principal_llena() {
        use crate::mundo::{ContenedorDef, ItemRuntime};
        let mut mundo = Mundo::nuevo(7);
        mundo.items.insert(
            "hacha".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: vec!["herramienta".into()],
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        mundo.items.insert(
            "piedra".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: vec!["material".into()],
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                contenedores: HashMap::from([
                    (
                        "principal".to_string(),
                        HashMap::from([("piedra".to_string(), 1)]),
                    ),
                    (
                        "mano".to_string(),
                        HashMap::from([("hacha".to_string(), 1)]),
                    ),
                ]),
                contenedores_def: HashMap::from([
                    (
                        "principal".to_string(),
                        ContenedorDef {
                            comun: crate::vocabulario::ContenedorDef {
                                acepta: vec!["material".into()],
                                max: Some(1),
                                ..crate::vocabulario::ContenedorDef::default()
                            },
                            ..ContenedorDef::default()
                        },
                    ),
                    (
                        "mano".to_string(),
                        ContenedorDef {
                            comun: crate::vocabulario::ContenedorDef {
                                acepta: vec!["herramienta".into()],
                                max: Some(1),
                                equipo: true,
                                ..crate::vocabulario::ContenedorDef::default()
                            },
                            ..ContenedorDef::default()
                        },
                    ),
                ]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            !ofertas.iter().any(|o| o.id == "desequipar:mano:hacha"),
            "la principal llena no admite el hacha: {ofertas:?}"
        );
    }

    #[test]
    fn equipar_un_arma_publica_su_ataque() {
        use crate::mundo::{AtaqueDef, EmisorDef, ItemRuntime, TipoAtaque};
        let mut mundo = Mundo::nuevo(7);
        mundo.items.insert(
            "pistola".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: vec!["arma".into()],
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: Some(AtaqueDef {
                    id: "tiro".into(),
                    tipo: TipoAtaque::Instantaneo,
                    alcance: 4096,
                    cadencia: 20,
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
        }),
            },
        );
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                hp: Some(10),
                contenedores: HashMap::from([(
                    "principal".to_string(),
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
                ..crate::Cuerpo::nuevo()
            },
        );
        let objetivo = mundo.engendrar_def(
            Pos::desde_celda(3, 0),
            (0, 0),
            "objetivo",
            crate::Cuerpo { hp: Some(10), ..crate::Cuerpo::nuevo() },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|oferta| oferta.id == "equipar:mano:pistola"),
            "el arma se puede equipar: {ofertas:?}"
        );
        assert!(
            !ofertas.iter().any(|oferta| oferta.verbo == "atacar"),
            "sin torreta no hay ataque"
        );

        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, "equipar:mano:pistola", revision)
            .expect("equipar ejecuta");
        let ofertas = catalogo_de_actor(&mundo, jugador);
        let atacar = ofertas
            .iter()
            .find(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo: id, ataque, .. }
                    if *id == objetivo && ataque == "tiro")
            })
            .expect("la torreta materializada publica atacar")
            .clone();
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, &atacar.id, revision)
            .expect("el arma dispara");
        assert_eq!(
            mundo
                .entidades()
                .iter()
                .find(|entidad| entidad.id == objetivo)
                .and_then(|entidad| entidad.hp),
            Some(9)
        );
    }

    #[test]
    fn la_receta_respeta_la_capacidad_del_destino() {
        use crate::mundo::{ContenedorDef, ItemRuntime, RecetaEstacion};
        let mut mundo = Mundo::nuevo(7);
        for (item, masa) in [("baya", 1), ("piedra", 2)] {
            mundo.items.insert(
                item.into(),
                ItemRuntime {
                    capas: Vec::new(),
                    da_var: Vec::new(),
                    heal: 0,
                    tags: Vec::new(),
                    dimensiones: HashMap::from([("masa".to_string(), masa)]),
                    modificadores: Vec::new(),
                    ataque: None,
                },
            );
        }
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("baya".to_string(), 1)]),
                )]),
                contenedores_def: HashMap::from([(
                    "principal".to_string(),
                    ContenedorDef {
                        comun: crate::vocabulario::ContenedorDef {
                            capacidad: HashMap::from([("masa".to_string(), 2)]),
                            ..crate::vocabulario::ContenedorDef::default()
                        },
                        ..ContenedorDef::default()
                    },
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let estacion = mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "mesa",
            crate::Cuerpo {
                recetas: vec![
                    RecetaEstacion {
                        cuando: None,
                        id: "ok".into(),
                        consume: HashMap::from([("baya".to_string(), 1)]),
                        produce: HashMap::from([("piedra".to_string(), 1)]),
                        vars: Vec::new(),
                    },
                    RecetaEstacion {
                        cuando: None,
                        id: "grande".into(),
                        consume: HashMap::from([("baya".to_string(), 1)]),
                        produce: HashMap::from([("piedra".to_string(), 2)]),
                        vars: Vec::new(),
                    },
                ],
                ..crate::Cuerpo::nuevo()
            },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        let ok = ofertas
            .iter()
            .find(|oferta| oferta.id == format!("elaborar:cuerpo:{}:ok", estacion.0))
            .expect("la receta que cabe tras consumir se ofrece")
            .clone();
        assert!(
            !ofertas.iter().any(|oferta| oferta.id.ends_with(":grande")),
            "4 de masa no caben en 2"
        );
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, &ok.id, revision).expect("elabora");
        let bolsa = mundo
            .contenedores_de(jugador)
            .and_then(|bolsas| bolsas.get("principal"))
            .expect("principal");
        assert_eq!(bolsa.get("piedra"), Some(&1));
        assert!(!bolsa.contains_key("baya"));
    }

    #[test]
    fn depositar_en_una_bolsa_propia_va_y_vuelve() {
        use crate::mundo::{ContenedorDef, ItemRuntime};
        let mut mundo = Mundo::nuevo(7);
        mundo.items.insert(
            "baya".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 1,
                tags: Vec::new(),
                dimensiones: HashMap::from([("masa".to_string(), 1)]),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                hp: Some(3),
                hp_max: Some(10),
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("baya".to_string(), 1)]),
                )]),
                contenedores_def: HashMap::from([
                    (
                        "principal".to_string(),
                        ContenedorDef {
                            comun: crate::vocabulario::ContenedorDef {
                                capacidad: HashMap::from([("masa".to_string(), 2)]),
                                ..crate::vocabulario::ContenedorDef::default()
                            },
                            ..ContenedorDef::default()
                        },
                    ),
                    (
                        "mochila".to_string(),
                        ContenedorDef {
                            comun: crate::vocabulario::ContenedorDef {
                                capacidad: HashMap::from([("masa".to_string(), 2)]),
                                ..crate::vocabulario::ContenedorDef::default()
                            },
                            ..ContenedorDef::default()
                        },
                    ),
                ]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let id = format!("depositar:cuerpo:{}:mochila:baya", jugador.0);
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|oferta| oferta.id == id),
            "publica mover a la mochila: {ofertas:?}"
        );
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, &id, revision).expect("mueve a la mochila");
        assert_eq!(
            mundo
                .contenedores_de(jugador)
                .and_then(|b| b.get("mochila"))
                .and_then(|b| b.get("baya")),
            Some(&1)
        );
        assert!(
            mundo
                .contenedores_de(jugador)
                .and_then(|b| b.get("principal"))
                .is_none_or(|b| !b.contains_key("baya"))
        );

        let id = format!("depositar:cuerpo:{}:principal:baya", jugador.0);
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            ofertas.iter().any(|oferta| oferta.id == id),
            "publica volver a la principal: {ofertas:?}"
        );
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, &id, revision).expect("vuelve a la principal");
        assert_eq!(
            mundo
                .contenedores_de(jugador)
                .and_then(|b| b.get("principal"))
                .and_then(|b| b.get("baya")),
            Some(&1)
        );
    }

    #[test]
    fn consumir_el_arma_equipada_retira_su_torreta() {
        use crate::mundo::{AtaqueDef, EmisorDef, ItemRuntime, RecetaEstacion, TipoAtaque};
        let mut mundo = Mundo::nuevo(7);
        mundo.items.insert(
            "hacha".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: vec!["arma".into()],
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: Some(AtaqueDef {
                    id: "tajo".into(),
                    tipo: TipoAtaque::Instantaneo,
                    alcance: 1024,
                    cadencia: 10,
                    danio: 2,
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
        }),
            },
        );
        mundo.items.insert(
            "racion".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 1,
                tags: Vec::new(),
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                hp: Some(10),
                contenedores: HashMap::from([(
                    "mano".to_string(),
                    HashMap::from([("hacha".to_string(), 1)]),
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
                ..crate::Cuerpo::nuevo()
            },
        );
        let estacion = mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "mesa",
            crate::Cuerpo {
                recetas: vec![RecetaEstacion {
                    cuando: None,
                    id: "fundir".into(),
                    consume: HashMap::from([("hacha".to_string(), 1)]),
                    produce: HashMap::from([("racion".to_string(), 1)]),
                    vars: Vec::new(),
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        assert_eq!(mundo.entidades()[0].torretas.len(), 1);
        let oferta = format!("elaborar:cuerpo:{}:fundir", estacion.0);
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, &oferta, revision).expect("elabora");
        assert!(mundo.entidades()[0].torretas.is_empty(), "el arma ya no existe");
        assert!(
            !mundo.entidades()[0]
                .contenedores
                .contains_key("mano"),
            "el slot quedó vacío"
        );
        assert!(
            !catalogo_de_actor(&mundo, jugador)
                .iter()
                .any(|oferta| oferta.verbo == "atacar"),
            "sin arma no se publica atacar"
        );
    }

    #[test]
    fn engendrar_no_cobra_si_el_cron_ocupa_la_celda() {
        use crate::mundo::{CadenciaCron, CronAccion, CronEntry, Engendrable, VarDef};
        let mut mundo = Mundo::nuevo(7)
            .con_vars_globales(vec![(
                    "creditos".into(),
                    VarDef {
                        cuenta_regresiva: false,
                        al_cero_entidad: None,
                        init: 100,
                        min: Some(0),
                        max: None,
                    },
                )])
            .con_cron(vec![CronEntry {
                cadencia: CadenciaCron::Tick(0),
                cuando: None,
                acciones: vec![CronAccion::Engendrar {
                    def: "bloque".into(),
                    pos: Pos::centro_celda(5, 5),
                }],
                destinatario: crate::mundo::DestinatarioCron::Asiento,
            }]);
        mundo.registrar_spawn_def("bloque".into(), crate::Cuerpo::nuevo());
        let jugador = mundo.engendrar_def(
            Pos::centro_celda(1, 1),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                engendrables: vec![Engendrable {
                    def: "bloque".into(),
                    var: "creditos".into(),
                    costo: 30,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let oferta = oferta_engendrar(&mundo, jugador, "bloque", Pos::centro_celda(5, 5))
            .expect("la celda está libre antes del tick");
        assert_eq!(
            ejecutar_oferta(&mut mundo, jugador, &oferta.id, oferta.revision),
            Err("sin_progreso"),
            "el cron ganó la celda y la obra no nace"
        );
        assert_eq!(
            mundo.vars().get("creditos").copied(),
            Some(100),
            "no se cobra una obra que no nació"
        );
        assert_eq!(
            mundo
                .entidades()
                .iter()
                .filter(|entidad| entidad.def.as_deref() == Some("bloque"))
                .count(),
            1,
            "solo vive el bloque de la oleada"
        );
    }

    #[test]
    fn el_motivo_desconocido_cae_en_no_disponible() {
        assert_eq!(Motivo::desde_codigo("otro"), Motivo::NoDisponible);
        assert_eq!(
            Motivo::desde_codigo("fuera_de_alcance"),
            Motivo::FueraDeAlcance
        );
        assert_eq!(Motivo::NoDisponible.token(), "no_disponible");
        assert_eq!(Motivo::SinVar.token(), "sin_var");
    }

    #[test]
    fn el_catalogo_explica_cooldown_y_falta_de_efecto() {
        use crate::mundo::{AtaqueDef, ItemRuntime, TipoAtaque, Torreta};
        let mut mundo = Mundo::nuevo(7);
        mundo.items.insert(
            "baya".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 1,
                tags: Vec::new(),
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                hp: Some(10),
                hp_max: Some(10),
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("baya".to_string(), 1)]),
                )]),
                torretas: vec![Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(AtaqueDef {
                        id: "tajo".into(),
                        tipo: TipoAtaque::Instantaneo,
                        alcance: 2048,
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
        }),
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 3,
                    lock: None,
                    cuando: None,
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "lobo",
            crate::Cuerpo { hp: Some(1), ..crate::Cuerpo::nuevo() },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        assert!(
            !catalogo
                .ejecutables
                .iter()
                .any(|oferta| oferta.verbo == "atacar" || oferta.id == "usar:baya"),
            "cooldown/sin efecto no se publican como ejecutables"
        );
        assert!(
            catalogo.bloqueadas.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { .. })
                    && oferta.motivo == Motivo::EnCooldown
            }),
            "el ataque en cooldown se explica"
        );
        assert!(
            catalogo.bloqueadas.iter().any(|oferta| {
                oferta.id == "usar:baya" && oferta.motivo == Motivo::SinEfecto
            }),
            "la baya a vida llena se explica"
        );
        assert!(
            !catalogo_de_actor(&mundo, jugador)
                .iter()
                .any(|oferta| oferta.id == "usar:baya"),
            "el catálogo ejecutable sigue sin la bloqueada"
        );
    }

    #[test]
    fn el_catalogo_explica_no_acepta_al_tomar() {
        use crate::mundo::{ContenedorDef, ItemRuntime};
        let mut mundo = Mundo::nuevo(7);
        mundo.items.insert(
            "piedra".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: vec!["material".into()],
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                contenedores_def: HashMap::from([(
                    "principal".to_string(),
                    ContenedorDef {
                        comun: crate::vocabulario::ContenedorDef {
                            acepta: vec!["comida".into()],
                            max: Some(4),
                            ..crate::vocabulario::ContenedorDef::default()
                        },
                        ..ContenedorDef::default()
                    },
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "cofre",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("piedra".to_string(), 1)]),
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        assert!(
            catalogo.bloqueadas.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Tomar { item, .. } if item == "piedra")
                    && oferta.motivo == Motivo::NoAcepta
            }),
            "la piedra no comestible se explica: {:?}",
            catalogo.bloqueadas
        );
    }

    #[test]
    fn el_catalogo_explica_la_guarda_de_fuego() {
        use crate::mundo::{AtaqueDef, Torreta, TipoAtaque, VarDef};
        let mut mundo = Mundo::nuevo(7).con_vars_globales(vec![(
                "energia".to_string(),
                VarDef { cuenta_regresiva: false, al_cero_entidad: None, init: 0, min: None, max: None },
            )]);
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(AtaqueDef {
                        id: "tiro".into(),
                        tipo: TipoAtaque::Instantaneo,
                        alcance: 2048,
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
        }),
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: Some(crate::vocabulario::events::Condition::Var {
                        var: "energia".into(),
                        gte: Some(1),
                        lte: None,
                        scope: None,
                    }),
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "lobo",
            crate::Cuerpo { hp: Some(1), ..crate::Cuerpo::nuevo() },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        assert!(
            catalogo.bloqueadas.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { .. })
                    && oferta.motivo == Motivo::SinGuarda
            }),
            "la guarda se explica: {:?}",
            catalogo.bloqueadas
        );
    }

    #[test]
    fn el_catalogo_explica_la_receta_sin_coste() {
        use crate::mundo::RecetaEstacion;
        let mut mundo = Mundo::nuevo(7);
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo::nuevo(),
        );
        let estacion = mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "mesa",
            crate::Cuerpo {
                recetas: vec![RecetaEstacion {
                    cuando: None,
                    id: "racion".into(),
                    consume: HashMap::from([("baya".to_string(), 1)]),
                    produce: HashMap::from([("racion".to_string(), 1)]),
                    vars: Vec::new(),
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        assert!(
            catalogo.bloqueadas.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Elaborar { estacion: id, .. } if *id == estacion)
                    && oferta.motivo == Motivo::SinCoste
            }),
            "la receta sin baya se explica: {:?}",
            catalogo.bloqueadas
        );
    }

    #[test]
    fn el_catalogo_explica_el_slot_lleno() {
        use crate::mundo::{ContenedorDef, EmisorDef, ItemRuntime};
        let mut mundo = Mundo::nuevo(7);
        for item in ["hacha", "pico"] {
            mundo.items.insert(
                item.into(),
                ItemRuntime {
                    capas: Vec::new(),
                    da_var: Vec::new(),
                    heal: 0,
                    tags: vec!["arma".into()],
                    dimensiones: HashMap::new(),
                    modificadores: Vec::new(),
                    ataque: None,
                },
            );
        }
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                contenedores: HashMap::from([
                    (
                        "principal".to_string(),
                        HashMap::from([("pico".to_string(), 1)]),
                    ),
                    (
                        "mano".to_string(),
                        HashMap::from([("hacha".to_string(), 1)]),
                    ),
                ]),
                contenedores_def: HashMap::from([(
                    "mano".to_string(),
                    ContenedorDef {
                        comun: crate::vocabulario::ContenedorDef {
                            acepta: vec!["arma".into()],
                            max: Some(1),
                            equipo: true,
                            ..crate::vocabulario::ContenedorDef::default()
                        },
                        emisor: Some(EmisorDef::default()),
                        ..ContenedorDef::default()
                    },
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        assert!(
            catalogo.bloqueadas.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Equipar { item, .. } if item == "pico")
                    && oferta.motivo == Motivo::Lleno
            }),
            "el slot ocupado se explica: {:?}",
            catalogo.bloqueadas
        );
    }

    #[test]
    fn el_catalogo_explica_el_blanco_fuera_de_alcance() {
        use crate::mundo::{AtaqueDef, Torreta, TipoAtaque};
        let mut mundo = Mundo::nuevo(7);
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(AtaqueDef {
                        id: "corto".into(),
                        tipo: TipoAtaque::Instantaneo,
                        alcance: 512,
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
        }),
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let lobo = mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "lobo",
            crate::Cuerpo { hp: Some(6), ..crate::Cuerpo::nuevo() },
        );
        let lobo_lejos = mundo.engendrar_def(
            Pos::desde_celda(3, 0),
            (0, 0),
            "lobo_lejos",
            crate::Cuerpo { hp: Some(6), ..crate::Cuerpo::nuevo() },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        let bloqueados: Vec<_> = catalogo
            .bloqueadas
            .iter()
            .filter(|oferta| oferta.motivo == Motivo::FueraDeAlcance)
            .collect();
        assert_eq!(bloqueados.len(), 1, "solo el más cercano se explica");
        assert!(
            matches!(&bloqueados[0].accion, Accion::Atacar { objetivo, .. } if *objetivo == lobo),
            "el explicado es el más cercano: {:?}",
            bloqueados[0].accion
        );
        assert!(
            !catalogo.bloqueadas.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == lobo_lejos)
            }),
            "el más lejano no se publica"
        );
        let torreta = &mundo.estado_torretas()[0].1[0];
        assert_eq!(torreta.alcance, 512);
    }

    #[test]
    fn el_blanco_tras_muro_no_se_ofrece() {
        let mapa = crate::Mapa::desde_planos(
            5,
            1,
            vec![vec![1, 1, 3, 1, 1]],
            vec![false, false, true, false, false],
        );
        let tiles = crate::TileCatalog::from([
            (
                1,
                crate::TileDef {
                    id: "floor".into(),
                    ..Default::default()
                },
            ),
            (
                3,
                crate::TileDef {
                    id: "wall".into(),
                    blocks: true,
                    ..Default::default()
                },
            ),
        ]);
        let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta_prueba(4096)],
                ..crate::Cuerpo::nuevo()
            },
        );
        let oculto = mundo.engendrar_def(
            Pos::desde_celda(4, 0),
            (0, 0),
            "oculto",
            crate::Cuerpo {
                hp: Some(3),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        assert!(
            !catalogo.ejecutables.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == oculto)
            }),
            "el muro esconde al blanco"
        );
        assert!(
            !catalogo.bloqueadas.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == oculto)
            }),
            "tampoco se explica como fuera de alcance: está oculto"
        );
    }

    #[test]
    fn el_blanco_en_rango_con_cooldown_se_explica() {
        let mut mundo = Mundo::nuevo(7);
        let mut torreta = torreta_prueba(4096);
        torreta.ataque = Some(crate::mundo::AtaqueDef {
            id: "golpe".into(),
            tipo: crate::mundo::TipoAtaque::Instantaneo,
            alcance: 4096,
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
        });
        torreta.cooldown = 10;
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta],
                ..crate::Cuerpo::nuevo()
            },
        );
        let blanco = mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "blanco",
            crate::Cuerpo {
                hp: Some(3),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        assert!(
            catalogo.bloqueadas.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == blanco)
                    && oferta.motivo == Motivo::EnCooldown
            }),
            "el blanco en rango con cooldown se explica: {:?}",
            catalogo.bloqueadas
        );
        assert!(
            !catalogo.ejecutables.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == blanco)
            }),
            "el cooldown no publica ejecutable"
        );
    }

    #[test]
    fn con_blanco_en_rango_no_se_agrega_fuera_de_alcance() {
        use crate::mundo::{AtaqueDef, Torreta, TipoAtaque};
        let mut mundo = Mundo::nuevo(7);
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(AtaqueDef {
                        id: "medio".into(),
                        tipo: TipoAtaque::Instantaneo,
                        alcance: 2048,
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
        }),
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let cerca = mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "cerca",
            crate::Cuerpo { hp: Some(6), ..crate::Cuerpo::nuevo() },
        );
        mundo.engendrar_def(
            Pos::desde_celda(3, 0),
            (0, 0),
            "lejos",
            crate::Cuerpo { hp: Some(6), ..crate::Cuerpo::nuevo() },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        assert!(
            catalogo.ejecutables.iter().any(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == cerca)
            })
        );
        assert!(
            !catalogo
                .bloqueadas
                .iter()
                .any(|oferta| oferta.motivo == Motivo::FueraDeAlcance),
            "con blanco en rango no se agrega el de fuera: {:?}",
            catalogo.bloqueadas
        );
    }

    #[test]
    fn la_guarda_no_suprime_el_fuera_de_alcance() {
        use crate::mundo::{AtaqueDef, Torreta, TipoAtaque, VarDef};
        let mut mundo = Mundo::nuevo(7).con_vars_globales(vec![(
                "energia".to_string(),
                VarDef { cuenta_regresiva: false, al_cero_entidad: None, init: 0, min: None, max: None },
            )]);
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(AtaqueDef {
                        id: "medio".into(),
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
        }),
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: Some(crate::vocabulario::events::Condition::Var {
                        var: "energia".into(),
                        gte: Some(1),
                        lte: None,
                        scope: None,
                    }),
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(3, 0),
            (0, 0),
            "lejos",
            crate::Cuerpo { hp: Some(6), ..crate::Cuerpo::nuevo() },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let catalogo = catalogo_con_motivos(&mundo, jugador);
        assert!(
            catalogo
                .bloqueadas
                .iter()
                .any(|oferta| oferta.motivo == Motivo::FueraDeAlcance),
            "la guarda no esconde el fuera de alcance: {:?}",
            catalogo.bloqueadas
        );
    }

    #[test]
    fn tomar_exige_alcance_de_tres_celdas() {
        let mut mundo = Mundo::nuevo(7);
        let jugador = mundo.engendrar_def(Pos::new(0, 0), (0, 0), "jugador", crate::Cuerpo::nuevo());
        mundo.engendrar_def(
            Pos::new(4 * 1024, 0),
            (0, 0),
            "cofre",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("pocion".to_string(), 1)]),
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            !ofertas.iter().any(|o| o.verbo == "tomar"),
            "un cofre a 4 celdas no publica tomar"
        );
    }

    #[test]
    fn tomar_del_mapa_se_publica_por_celda_y_cobra_una_vez() {
        let mut mundo = Mundo::nuevo(7);
        let jugador = mundo.engendrar_def(
            Pos::centro_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo::nuevo(),
        );
        crate::mundo::agregar_stack(&mut mundo.drops, 1, 1, "rama", 2);
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        let tomar = ofertas
            .iter()
            .find(|oferta| oferta.id == "tomar:celda:1:1:rama")
            .expect("publica el drop de la celda vecina");
        assert_eq!(tomar.target, Some(TargetRef::Pos(Pos::centro_celda(1, 1))));
        let tick = mundo.tick();
        let rev = mundo.revision();
        let rev = ejecutar_oferta(&mut mundo, jugador, &tomar.id, rev).expect("toma el drop");
        assert_eq!(
            mundo
                .contenedores_de(jugador)
                .and_then(|b| b.get("principal"))
                .and_then(|b| b.get("rama")),
            Some(&2)
        );
        assert!(mundo.drops_en(1, 1).is_empty());
        assert_eq!(mundo.revision(), rev);
        assert_eq!(mundo.tick(), tick + 1, "la recogida cuesta el tick del paso");
        let revision_quieta = mundo.revision();
        mundo.paso(&[]);
        assert_eq!(
            mundo.revision(),
            revision_quieta,
            "un tick quieto no duplica la revisión"
        );
        assert!(
            !catalogo_de_actor(&mundo, jugador)
                .iter()
                .any(|oferta| oferta.id == "tomar:celda:1:1:rama"),
            "el stack tomado ya no se publica"
        );
    }

    #[test]
    fn usar_al_tope_no_se_ofrece() {
        let mut mundo = Mundo::nuevo(7).con_vars_globales(vec![(
                "energia".to_string(),
                crate::mundo::VarDef { cuenta_regresiva: false, al_cero_entidad: None, init: 100, min: Some(0), max: Some(100) },
            )]);
        mundo.items.insert(
            "racion".into(),
            crate::mundo::ItemRuntime {
                capas: Vec::new(),
                da_var: vec![("energia".into(), 10)],
                heal: 0,
                tags: Vec::new(),
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("racion".to_string(), 1)]),
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let ofertas = catalogo_de_actor(&mundo, jugador);
        assert!(
            !ofertas.iter().any(|o| o.verbo == "usar"),
            "un consumible al tope no se ofrece: {ofertas:?}"
        );
    }

    #[test]
    fn ejecutar_obsoleto_no_muta_el_mundo() {
        let (mut mundo, jugador, a, _) = mundo_de_agencia(7);
        let r = mundo.revision();
        let resultado = ejecutar_oferta(
            &mut mundo,
            jugador,
            &format!("atacar:cuerpo:{}", a.0),
            r + 1,
        );
        assert_eq!(resultado, Err("revision_obsoleta"));
        // El mundo quedó idéntico: revisión y foto sin tocar.
        assert_eq!(mundo.revision(), r);
    }

    #[test]
    fn ejecutar_desconocido_no_registra_sombra_y_no_muta() {
        let (mut mundo, jugador, _, _) = mundo_de_agencia(7);
        let r = mundo.revision();
        let resultado = ejecutar_oferta(&mut mundo, jugador, "inexistente:xyz", r);
        assert_eq!(resultado, Err("no_registrado"));
        assert_eq!(mundo.revision(), r);
    }

    #[test]
    fn mover_y_apuntar_no_son_ofertas() {
        let (mut mundo, jugador, a, _) = mundo_de_agencia(7);
        let r = mundo.revision();
        assert_eq!(
            ejecutar_oferta(&mut mundo, jugador, "mover:e", r),
            Err("no_registrado")
        );
        assert_eq!(
            ejecutar_oferta(&mut mundo, jugador, &format!("apuntar:cuerpo:{}", a.0), r),
            Err("no_registrado")
        );
        assert_eq!(mundo.revision(), r, "una intención no muta por la puerta de ofertas");
    }

    #[test]
    fn ejecutar_atacar_dispara_y_revision_sube() {
        let (mut mundo, jugador, a, _) = mundo_de_agencia(7);
        let r = mundo.revision();
        let hp_antes = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == a)
            .and_then(|entidad| entidad.hp)
            .expect("el ogro tiene hp");
        let oferta = catalogo_de_actor(&mundo, jugador)
            .into_iter()
            .find(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == a)
            })
            .expect("hay atacar contra el ogro");
        let nueva = ejecutar_oferta(&mut mundo, jugador, &oferta.id, r)
            .expect("atacar es válida");
        assert!(nueva > r);
        for _ in 0..30 {
            mundo.paso(&[]);
        }
        let hp_despues = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == a)
            .and_then(|entidad| entidad.hp);
        assert!(
            hp_despues.is_none_or(|hp| hp < hp_antes),
            "la bala del atacar daña al blanco (hp {hp_antes} -> {hp_despues:?})"
        );
    }

    #[test]
    fn atacar_comparte_cooldown_y_deja_de_ofrecerse() {
        let (mut mundo, jugador, a, _) = mundo_de_agencia(7);
        let r = mundo.revision();
        let oferta = catalogo_de_actor(&mundo, jugador)
            .into_iter()
            .find(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == a)
            })
            .expect("hay atacar contra el ogro");
        ejecutar_oferta(&mut mundo, jugador, &oferta.id, r).expect("atacar es válida");
        let en_cooldown = catalogo_de_actor(&mundo, jugador);
        assert!(
            !en_cooldown.iter().any(|oferta| matches!(
                &oferta.accion,
                Accion::Atacar { objetivo, .. } if *objetivo == a
            )),
            "mientras corre la cadencia no hay oferta: {en_cooldown:?}"
        );
        for _ in 0..20 {
            mundo.paso(&[]);
        }
        let recuperado = catalogo_de_actor(&mundo, jugador);
        assert!(
            recuperado.iter().any(|oferta| matches!(
                &oferta.accion,
                Accion::Atacar { objetivo, .. } if *objetivo == a
            )),
            "al expirar la cadencia vuelve la oferta: {recuperado:?}"
        );
    }

    fn mundo_construir(saldo: i64) -> (Mundo, Id) {
        let mut mundo = Mundo::nuevo(1).con_vars_globales(vec![(
                "creditos".to_string(),
                crate::mundo::VarDef { cuenta_regresiva: false, al_cero_entidad: None, init: saldo, min: Some(0), max: Some(999) },
            )]);
        mundo.spawn_defs.insert(
            "bloque".to_string(),
            crate::Cuerpo { hp: Some(5), radio: 300, ..crate::Cuerpo::nuevo() },
        );
        let actor = mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "constructor",
            crate::Cuerpo {
                hp: Some(10),
                engendrables: vec![crate::mundo::Engendrable {
                    def: "bloque".into(),
                    var: "creditos".into(),
                    costo: 30,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        (mundo.con_asiento(Some(actor)).con_foto_inicial(), actor)
    }

    fn mundo_guarda(energia: i64) -> (Mundo, Id, Id) {
        let mut mundo = Mundo::nuevo(1).con_vars_globales(vec![(
                "energia".to_string(),
                crate::mundo::VarDef { cuenta_regresiva: false, al_cero_entidad: None, init: energia, min: Some(0), max: Some(10) },
            )]);
        let torre = mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "torre",
            crate::Cuerpo {
                hp: Some(10),
                torretas: vec![crate::mundo::Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "laser".into(),
                        tipo: crate::mundo::TipoAtaque::Instantaneo,
                        alcance: 4096,
                        cadencia: 10,
                        danio: 1,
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
                        politica_blanco: Default::default(),
            efectos: Vec::new(),
                        engendra: None,
                        sin_los: false,
            empuje_blanco: 0,
        }),
                    objetivo: Some(crate::mundo::Objetivo::Cercano {
                        cercano: true,
                        en: vec!["blanco".into()],
                        radio: None,
                        memoria: None,
                        radio_sin_los: Vec::new(),
                    }),
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: Some(crate::vocabulario::events::Condition::Var {
                        var: "energia".into(),
                        gte: Some(1),
                        lte: None,
                        scope: None,
                    }),
                                auto: true,
    origen: None,
    retorno: None,
    descanso: None,
    descanso_dir: 0,
    descanso_pausa: 0,
    manual_rumbo: None,
    manual_ticks: 0,
    ticks_sin_lock: 0,

    cargando: false,

    carga: 0,
                    predecir: false,
}],
                ..crate::Cuerpo::nuevo()
            },
        );
        let blanco = mundo.engendrar_def(
            Pos::desde_celda(3, 1),
            (0, 0),
            "blanco",
            crate::Cuerpo { hp: Some(5), ..crate::Cuerpo::nuevo() },
        );
        (mundo.con_asiento(Some(torre)).con_foto_inicial(), torre, blanco)
    }

    fn mundo_guarda_dos() -> (Mundo, Id, Id, Id) {
        let mut mundo = Mundo::nuevo(1);
        let torre = mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "torre",
            crate::Cuerpo {
                hp: Some(10),
                torretas: vec![crate::mundo::Torreta {
                    offset: (0, 0),
                    giro: 0,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "laser".into(),
                        tipo: crate::mundo::TipoAtaque::Instantaneo,
                        alcance: 8192,
                        cadencia: 10,
                        danio: 1,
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
                        politica_blanco: Default::default(),
            efectos: Vec::new(),
                        engendra: None,
                        sin_los: false,
            empuje_blanco: 0,
        }),
                    objetivo: Some(crate::mundo::Objetivo::Cercano {
                        cercano: true,
                        en: vec!["blanco_a".into(), "blanco_b".into()],
                        radio: None,
                        memoria: None,
                        radio_sin_los: Vec::new(),
                    }),
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let a = mundo.engendrar_def(
            Pos::desde_celda(3, 1),
            (0, 0),
            "blanco_a",
            crate::Cuerpo { hp: Some(5), ..crate::Cuerpo::nuevo() },
        );
        let b = mundo.engendrar_def(
            Pos::desde_celda(4, 3),
            (0, 0),
            "blanco_b",
            crate::Cuerpo { hp: Some(5), ..crate::Cuerpo::nuevo() },
        );
        (mundo.con_asiento(Some(torre)).con_foto_inicial(), torre, a, b)
    }

    #[test]
    fn el_manual_manda_sobre_el_auto() {
        let (mut mundo, torre, a, b) = mundo_guarda_dos();
        let oferta = catalogo_de_actor(&mundo, torre)
            .into_iter()
            .find(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == b)
            })
            .expect("hay atacar contra b");
        ejecutar_oferta(&mut mundo, torre, &oferta.id, oferta.revision).expect("manual");
        let hp_de = |mundo: &Mundo, id: Id| {
            mundo
                .entidades()
                .iter()
                .find(|entidad| entidad.id == id)
                .and_then(|entidad| entidad.hp)
        };
        assert_eq!(hp_de(&mundo, b), Some(4), "el manual pegó a b");
        mundo.paso(&[]);
        assert_eq!(
            mundo.entidades().iter().find(|e| e.id == torre).unwrap().torretas[0].lock,
            Some(b),
            "el auto no re-elige mientras el lock manual vive"
        );
        assert_eq!(
            hp_de(&mundo, a),
            Some(5),
            "el auto no disparó a a en el mismo tick"
        );
    }

    #[test]
    fn la_guarda_gatea_oferta_y_ejecucion_manual() {
        let (mut mundo, torre, blanco) = mundo_guarda(0);
        assert!(
            !catalogo_de_actor(&mundo, torre)
                .iter()
                .any(|oferta| oferta.verbo == "atacar"),
            "sin energía no hay oferta"
        );
        mundo.fijar_var_global("energia", crate::mundo::VarOp::Set, 1);
        let oferta = catalogo_de_actor(&mundo, torre)
            .into_iter()
            .find(|oferta| oferta.verbo == "atacar")
            .expect("con energía hay oferta");
        let revision = mundo.revision();
        mundo.fijar_var_global("energia", crate::mundo::VarOp::Set, 0);
        assert_eq!(
            ejecutar_accion(&mut mundo, torre, &oferta, revision),
            Err("sin_progreso"),
            "la guarda se revalida al ejecutar"
        );
        assert_eq!(
            mundo.entidades().iter().find(|e| e.id == blanco).and_then(|e| e.hp),
            Some(5)
        );
    }

    #[test]
    fn la_guarda_silencia_el_auto_pero_no_el_manual() {
        let (mut mundo, _, blanco) = mundo_guarda(0);
        for _ in 0..5 {
            mundo.paso(&[]);
        }
        assert_eq!(
            mundo.entidades().iter().find(|e| e.id == blanco).and_then(|e| e.hp),
            Some(5),
            "auto apagado por la guarda"
        );
        mundo.fijar_var_global("energia", crate::mundo::VarOp::Set, 5);
        let oferta = catalogo_de_actor(&mundo, Id(0))
            .into_iter()
            .find(|oferta| oferta.verbo == "atacar")
            .expect("con energía hay oferta");
        ejecutar_oferta(&mut mundo, Id(0), &oferta.id, oferta.revision).expect("manual pega");
        assert_eq!(
            mundo.entidades().iter().find(|e| e.id == blanco).and_then(|e| e.hp),
            Some(4),
            "el manual sí dispara con la guarda abierta"
        );
    }

    #[test]
    fn engendrar_cobra_y_rechaza_sin_mutar() {
        let (mut mundo, actor) = mundo_construir(100);
        let pos = Pos::centro_celda(5, 4);
        assert_eq!(validar_engendrar(&mundo, actor, "bloque", pos), Ok(()));
        let oferta = oferta_engendrar(&mundo, actor, "bloque", pos).expect("hay oferta");
        assert_eq!(
            oferta.id,
            format!("engendrar:bloque:pos:{}:{}", pos.x, pos.y)
        );
        ejecutar_oferta(&mut mundo, actor, &oferta.id, oferta.revision).expect("cobra y engendra");
        assert_eq!(mundo.vars().get("creditos"), Some(&70));
        assert!(mundo
            .entidades()
            .iter()
            .any(|entidad| entidad.def.as_deref() == Some("bloque") && entidad.pos == pos));
        let revision = mundo.revision();
        let error = ejecutar_oferta(&mut mundo, actor, &oferta.id, revision).unwrap_err();
        assert_eq!(error, "sin_progreso", "la celda ocupada no cobra");
        assert_eq!(mundo.vars().get("creditos"), Some(&70));

        let (sin_saldo, actor) = mundo_construir(10);
        assert_eq!(
            validar_engendrar(&sin_saldo, actor, "bloque", pos),
            Err("sin_saldo")
        );
        assert!(oferta_engendrar(&sin_saldo, actor, "bloque", pos).is_none());

        let (con_ruta, actor) = mundo_construir(100);
        let con_ruta = con_ruta.con_ruta(vec![
            Pos::desde_celda(4, 4),
            Pos::desde_celda(6, 4),
        ]);
        assert_eq!(
            validar_engendrar(&con_ruta, actor, "bloque", pos),
            Err("camino"),
            "sobre el camino no se construye"
        );
        assert_eq!(
            validar_engendrar(&con_ruta, actor, "muro", pos),
            Err("no_registrado")
        );
    }

    #[test]
    fn ejecutar_obsoleto_tras_una_ejecucion_falla_segun_la_foto_vieja() {
        let (mut mundo, jugador, a, b) = mundo_de_agencia(7);
        let r = mundo.revision();
        let oferta_a = catalogo_de_actor(&mundo, jugador)
            .into_iter()
            .find(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == a)
            })
            .expect("hay atacar contra a");
        let oferta_b = catalogo_de_actor(&mundo, jugador)
            .into_iter()
            .find(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo, .. } if *objetivo == b)
            })
            .expect("hay atacar contra b");
        let nueva = ejecutar_oferta(&mut mundo, jugador, &oferta_a.id, r)
            .expect("atacar es válida");
        assert_eq!(nueva, r + 1);
        // La foto r ya no existe:
        let resultado = ejecutar_oferta(&mut mundo, jugador, &oferta_b.id, r);
        assert_eq!(resultado, Err("revision_obsoleta"));
    }
    #[test]
    fn un_paso_aplica_dos_ofertas_de_actores_distintos() {
        let mut mundo = Mundo::nuevo(7);
        mundo.items.insert(
            "venda".into(),
            crate::mundo::ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 3,
                tags: Vec::new(),
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let crear = |mundo: &mut Mundo, pos| {
            mundo.engendrar_def(
                pos,
                (0, 0),
                "actor",
                crate::Cuerpo {
                    hp: Some(5),
                    hp_max: Some(10),
                    contenedores: HashMap::from([(
                        "principal".to_string(),
                        HashMap::from([("venda".to_string(), 1)]),
                    )]),
                    ..crate::Cuerpo::nuevo()
                },
            )
        };
        let a = crear(&mut mundo, Pos::new(1024, 1024));
        let b = crear(&mut mundo, Pos::new(3072, 1024));
        let mundo = mundo.con_foto_inicial();
        let oferta = |mundo: &Mundo, actor| {
            catalogo_de_actor(mundo, actor)
                .into_iter()
                .find(|oferta| oferta.verbo == "usar")
                .expect("venda usable")
        };
        let oferta_a = oferta(&mundo, a);
        let oferta_b = oferta(&mundo, b);
        let mut mundo = mundo;
        let revision = mundo.revision();
        let prep_a = preparar_accion(&mut mundo, a, &oferta_a, revision).expect("prep a");
        let prep_b = preparar_accion(&mut mundo, b, &oferta_b, revision).expect("prep b");
        assert_eq!(mundo.tick(), 0, "preparar no avanza el tick");
        let ordenes: Vec<Orden> = [prep_a, prep_b]
            .into_iter()
            .flat_map(|preparada| match preparada {
                Preparada::Ordenes(ordenes) => ordenes,
                otra => panic!("se esperaba Ordenes, no {otra:?}"),
            })
            .collect();
        assert_eq!(ordenes.len(), 2);
        mundo.paso(&ordenes);
        assert_eq!(mundo.tick(), 1, "un solo paso para dos ofertas");
        let hp = |mundo: &Mundo, id| {
            mundo
                .entidades()
                .iter()
                .find(|entidad| entidad.id == id)
                .and_then(|entidad| entidad.hp)
        };
        assert_eq!(hp(&mundo, a), Some(8), "la venda de A curó");
        assert_eq!(hp(&mundo, b), Some(8), "la venda de B curó");
    }

    fn mundo_con_dos_instantaneos() -> (Mundo, Id, Id, Id, Id) {
        let mut mundo = Mundo::nuevo(7);
        let crear = |mundo: &mut Mundo, pos, objetivo_pos| {
            let mut torreta = torreta_prueba(8192);
            if let Some(ataque) = torreta.ataque.as_mut() {
                ataque.tipo = crate::mundo::TipoAtaque::Instantaneo;
                ataque.proyectil = None;
                ataque.danio = 1;
            }
            let actor = mundo.engendrar_def(
                pos,
                (0, 0),
                "actor",
                crate::Cuerpo {
                    torretas: vec![torreta],
                    ..crate::Cuerpo::nuevo()
                },
            );
            let presa = mundo.engendrar_def(
                objetivo_pos,
                (0, 0),
                "presa",
                crate::Cuerpo {
                    hp: Some(5),
                    ..crate::Cuerpo::nuevo()
                },
            );
            (actor, presa)
        };
        let (a, presa_a) = crear(&mut mundo, Pos::new(1024, 1024), Pos::new(2048, 1024));
        let (b, presa_b) = crear(&mut mundo, Pos::new(3072, 1024), Pos::new(4096, 1024));
        (mundo.con_foto_inicial(), a, presa_a, b, presa_b)
    }

    fn oferta_atacar(mundo: &Mundo, actor: Id, presa: Id) -> Oferta {
        catalogo_de_actor(mundo, actor)
            .into_iter()
            .find(|oferta| {
                matches!(oferta.accion, Accion::Atacar { objetivo, .. } if objetivo == presa)
            })
            .expect("ataque")
    }

    #[test]
    fn un_paso_aplica_ataques_instantaneos_inmediatos() {
        let (mut mundo, a, presa_a, b, presa_b) = mundo_con_dos_instantaneos();
        let oferta_a = oferta_atacar(&mundo, a, presa_a);
        let oferta_b = oferta_atacar(&mundo, b, presa_b);
        let revision = mundo.revision();
        let prep_a = preparar_oferta(&mut mundo, a, &oferta_a.id, revision).expect("prep a");
        let prep_b = preparar_oferta(&mut mundo, b, &oferta_b.id, revision).expect("prep b");
        assert!(matches!(prep_a, Preparada::Inmediata));
        assert!(matches!(prep_b, Preparada::Inmediata));
        let hp = |mundo: &Mundo, id| {
            mundo
                .entidades()
                .iter()
                .find(|entidad| entidad.id == id)
                .and_then(|entidad| entidad.hp)
        };
        assert_eq!(hp(&mundo, presa_a), Some(4), "el prepare ya golpeó");
        assert_eq!(hp(&mundo, presa_b), Some(4), "el prepare ya golpeó");
        assert_eq!(mundo.tick(), 0, "el prepare no avanza tick");
        mundo.paso(&[]);
        assert_eq!(mundo.tick(), 1);
        assert_eq!(hp(&mundo, presa_a), Some(4), "un solo golpe");
        assert_eq!(hp(&mundo, presa_b), Some(4), "un solo golpe");
    }

    #[test]
    fn el_instantaneo_manual_tambien_suma_calor_al_tirador() {
        // el golpe instantáneo manual (vía agencia) emite
        // el mismo hecho de disparo que el automático.
        let mut torreta = torreta_prueba(8192);
        if let Some(ataque) = torreta.ataque.as_mut() {
            ataque.tipo = crate::mundo::TipoAtaque::Instantaneo;
            ataque.proyectil = None;
            ataque.danio = 1;
        }
        let mut mundo = Mundo::nuevo(7).con_eventos(vec![crate::mundo::ReglaEventoRuntime {
            cuando: crate::vocabulario::events::Evento::Disparo,
            acciones: vec![crate::mundo::AccionEvento::AddVarActor {
                var: "precision".into(),
                value: 256,
            }],
        }]);
        let actor = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "actor",
            crate::Cuerpo {
                torretas: vec![torreta],
                vars: HashMap::from([(
                    "precision".to_string(),
                    crate::mundo::VarDef {
                        init: 1024,
                        min: Some(1024),
                        max: Some(4096),
                        cuenta_regresiva: false,
                        al_cero_entidad: None,
                    },
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let presa = mundo.engendrar_def(
            Pos::new(2048, 1024),
            (0, 0),
            "presa",
            crate::Cuerpo {
                hp: Some(5),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mut mundo = mundo.con_foto_inicial();
        let oferta = oferta_atacar(&mundo, actor, presa);
        let revision = mundo.revision();
        let prep = preparar_oferta(&mut mundo, actor, &oferta.id, revision).expect("prep");
        assert!(matches!(prep, Preparada::Inmediata));
        mundo.paso(&[]);
        let precision = mundo
            .entidades()
            .iter()
            .find(|e| e.id == actor)
            .and_then(|e| e.vars.get("precision").copied())
            .expect("la var del actor");
        assert_eq!(precision, 1280, "el instantáneo manual suma calor (1024 + 256)");
    }

    #[test]
    fn un_batch_de_ofertas_reproduce_el_vivo() {
        let (mut vivo, a, presa_a, b, presa_b) = mundo_con_dos_instantaneos();
        let oferta_a = oferta_atacar(&vivo, a, presa_a);
        let oferta_b = oferta_atacar(&vivo, b, presa_b);
        let revision = vivo.revision();
        let mut ordenes = Vec::new();
        for (actor, oferta) in [(a, &oferta_a), (b, &oferta_b)] {
            match preparar_oferta(&mut vivo, actor, &oferta.id, revision).expect("prep") {
                Preparada::Ordenes(derivadas) => ordenes.extend(derivadas),
                Preparada::Inmediata => {}
                _ => panic!("una excepción no cabe en el lote"),
            }
        }
        vivo.paso(&ordenes);
        let digest_vivo = digest(&vivo);
        let tick_final = vivo.tick();

        let mut grabador = crate::replay::GrabadorReplay::nuevo_desde(0);
        grabador.registrar_batch(
            0,
            &[
                crate::replay::EntradaBatch::Oferta {
                    sesion: 0,
                    seq: 0,
                    actor: a,
                    oferta: oferta_a.id.clone(),
                    revision,
                },
                crate::replay::EntradaBatch::Oferta {
                    sesion: 0,
                    seq: 0,
                    actor: b,
                    oferta: oferta_b.id.clone(),
                    revision,
                },
            ],
        );
        let cinta = grabador.to_replay("lote".into(), 7, tick_final);
        let (mut replay, _, _, _, _) = mundo_con_dos_instantaneos();
        let aplicadas = crate::replay::reproducir(&mut replay, &cinta).expect("replay");
        assert_eq!(aplicadas, 1);
        assert_eq!(replay.tick(), tick_final);
        assert_eq!(digest(&replay), digest_vivo, "el lote reproduce el vivo");
    }

    #[test]
    fn un_batch_mixto_conserva_el_orden_y_reproduce_el_vivo() {
        let (mut vivo, jugador, ogro, _) = mundo_de_agencia(7);
        let oferta = oferta_atacar(&vivo, jugador, ogro);
        let revision = vivo.revision();
        let velocidad = Orden::Velocidad {
            id: jugador,
            vel: (256, 0),
        };
        let derivadas = match preparar_oferta(&mut vivo, jugador, &oferta.id, revision)
            .expect("prep")
        {
            Preparada::Ordenes(ordenes) => ordenes,
            _ => panic!("el ataque con proyectil produce una orden"),
        };
        let mut todas = derivadas;
        todas.push(velocidad.clone());
        vivo.paso(&todas);
        let digest_vivo = digest(&vivo);
        let tick_final = vivo.tick();

        let mut grabador = crate::replay::GrabadorReplay::nuevo_desde(0);
        grabador.registrar_batch(
            0,
            &[
                crate::replay::EntradaBatch::Oferta {
                    sesion: 0,
                    seq: 0,
                    actor: jugador,
                    oferta: oferta.id.clone(),
                    revision,
                },
                crate::replay::EntradaBatch::Ordenes {
                    sesion: 0,
                    seq: 0,
                    ordenes: vec![velocidad],
                },
            ],
        );
        let cinta = grabador.to_replay("mixto".into(), 7, tick_final);
        let (mut replay, _, _, _) = mundo_de_agencia(7);
        let aplicadas = crate::replay::reproducir(&mut replay, &cinta).expect("replay");
        assert_eq!(aplicadas, 1);
        assert_eq!(replay.tick(), tick_final);
        assert_eq!(digest(&replay), digest_vivo, "el batch mixto reproduce el vivo");
    }

    #[test]
    fn preparar_oferta_chequea_revision_antes_de_resolver() {
        let (mut mundo, a, _, _, _) = mundo_con_dos_instantaneos();
        let revision = mundo.revision();
        mundo.paso(&[Orden::Velocidad {
            id: a,
            vel: (1024, 0),
        }]);
        assert!(mundo.revision() > revision, "el paso movió la revisión");
        assert_eq!(
            preparar_oferta(&mut mundo, a, "inexistente:xyz", revision),
            Err("revision_obsoleta")
        );
    }

    #[test]
    fn un_prepare_fallido_no_deshace_lo_inmediato() {
        let mut mundo = Mundo::nuevo(7);
        let mut torreta = torreta_prueba(8192);
        if let Some(ataque) = torreta.ataque.as_mut() {
            ataque.tipo = crate::mundo::TipoAtaque::Instantaneo;
            ataque.proyectil = None;
            ataque.danio = 1;
        }
        let a = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "a",
            crate::Cuerpo {
                torretas: vec![torreta],
                ..crate::Cuerpo::nuevo()
            },
        );
        let presa = mundo.engendrar_def(
            Pos::new(2048, 1024),
            (0, 0),
            "presa",
            crate::Cuerpo {
                hp: Some(5),
                ..crate::Cuerpo::nuevo()
            },
        );
        let b = mundo.engendrar_def(
            Pos::new(3072, 1024),
            (0, 0),
            "b",
            crate::Cuerpo::nuevo(),
        );
        let mundo = mundo.con_foto_inicial();
        let oferta_a = catalogo_de_actor(&mundo, a)
            .into_iter()
            .find(|oferta| matches!(oferta.accion, Accion::Atacar { .. }))
            .expect("ataque");
        let revision = mundo.revision();
        let mut mundo = mundo;
        assert!(matches!(
            preparar_accion(&mut mundo, a, &oferta_a, revision).expect("prep a"),
            Preparada::Inmediata
        ));
        let invalida = Oferta::nueva(
            Accion::Usar {
                item: "no_existe".into(),
            },
            Audiencia::Cualquiera,
            revision,
        );
        assert_eq!(
            preparar_accion(&mut mundo, b, &invalida, revision),
            Err("sin_progreso")
        );
        let hp = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == presa)
            .and_then(|entidad| entidad.hp);
        assert_eq!(hp, Some(4), "el daño inmediato no se revierte");
        mundo.paso(&[]);
        assert_eq!(mundo.tick(), 1);
    }

    /// Paridad R2 §6: lo que `propio_de` publica como disponible debe
    /// ejecutar por la orden de disparo, y lo no disponible no debe
    /// disparar nada — en cooldown, sin recurso y sin carga.
    #[test]
    fn la_paridad_capacidad_publicada_es_ejecutable() {
        use crate::mundo::{CargaDef, VarDef};
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let mut torreta = torreta_prueba(8192);
        if let Some(ataque) = torreta.ataque.as_mut() {
            ataque.cuesta_var = Some("mana".into());
            ataque.cuesta_cantidad = 3;
            ataque.carga = Some(CargaDef {
                ticks_lleno: 10,
                minimo: 512,
                danio_max: None,
            });
        }
        torreta.carga = 1024;
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta],
                vars: HashMap::from([(
                    "mana".to_string(),
                    VarDef {
                        init: 10,
                        min: Some(0),
                        max: Some(10),
                        cuenta_regresiva: false,
                        al_cero_entidad: None,
                    },
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let blanco = mundo.engendrar_def(
            Pos::new(4096, 1024),
            (0, 0),
            "blanco",
            crate::Cuerpo {
                hp: Some(10),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();

        let orden = || Orden::DisparoDirigido {
            id: jugador,
            def: "piedra".into(),
            rumbo: (1024, 0),
            torreta: 0,
        };
        let capacidad = |m: &Mundo| {
            propio_de(m, jugador)
                .expect("propio")
                .capacidades
                .into_iter()
                .find(|c| c.id == "torreta:0")
                .expect("capacidad torreta:0")
        };
        let dispara = |m: &Mundo| {
            let mut clon = m.clone();
            clon.paso(&[orden()]);
            !clon.proyectiles().is_empty()
        };

        // Lista: publicada disponible y dispara por orden.
        let cap = capacidad(&mundo);
        assert!(cap.disponible, "lista: {cap:?}");
        assert_eq!(cap.costo.len(), 1);
        assert_eq!(cap.costo[0].var.as_deref(), Some("mana"));
        assert_eq!(cap.carga.map(|c| c.minimo), Some(512));
        assert!(dispara(&mundo), "disponible debe disparar");
        assert!(
            catalogo_de_actor(&mundo, jugador)
                .iter()
                .any(|o| matches!(&o.accion, Accion::Atacar { objetivo, torreta: 0, .. } if *objetivo == blanco)),
            "la oferta atacar también debe estar"
        );

        // En cooldown: no disponible, sin disparo, listo_en absoluto.
        let mut en_cooldown = mundo.clone();
        en_cooldown
            .entidades
            .iter_mut()
            .find(|e| e.id == jugador)
            .expect("jugador")
            .torretas[0]
            .cooldown = 5;
        let cap = capacidad(&en_cooldown);
        assert!(!cap.disponible);
        assert_eq!(cap.razon, Some(RazonCapacidad::Enfriando));
        assert_eq!(cap.listo_en, Some(en_cooldown.tick() + 5));
        assert!(!dispara(&en_cooldown), "en cooldown no dispara");

        // Sin recurso: no disponible y el paso no dispara ni cobra.
        let mut sin_mana = mundo.clone();
        sin_mana
            .entidades
            .iter_mut()
            .find(|e| e.id == jugador)
            .expect("jugador")
            .vars
            .insert("mana".into(), 2);
        let cap = capacidad(&sin_mana);
        assert!(!cap.disponible);
        assert_eq!(cap.razon, Some(RazonCapacidad::SinRecurso));
        assert!(!dispara(&sin_mana), "sin maná no dispara");
        let catalogo = catalogo_con_motivos(&sin_mana, jugador);
        assert!(
            catalogo.bloqueadas.iter().any(|o| {
                matches!(&o.accion, Accion::Atacar { torreta: 0, .. }) && o.motivo == Motivo::SinCoste
            }),
            "el catálogo explica el costo: {:?}",
            catalogo.bloqueadas
        );
        // Y el disparo en punto tampoco se resuelve sin saldo
        // (validar_disparo_torreta cobra el costo, no solo el paso).
        assert_eq!(
            motivo_disparo_en_punto(&sin_mana, jugador, 0, "piedra", Pos::new(4096, 1024)),
            "sin_coste"
        );
        assert!(
            oferta_disparo_en_punto(&sin_mana, jugador, 0, "piedra", Pos::new(4096, 1024)).is_none(),
            "sin maná no hay oferta de disparo en punto"
        );

        // Carga insuficiente: no disponible y no dispara.
        let mut sin_carga = mundo.clone();
        sin_carga
            .entidades
            .iter_mut()
            .find(|e| e.id == jugador)
            .expect("jugador")
            .torretas[0]
            .carga = 100;
        let cap = capacidad(&sin_carga);
        assert!(!cap.disponible);
        assert_eq!(cap.razon, Some(RazonCapacidad::CargaInsuficiente));
        assert!(!dispara(&sin_carga), "sin carga no dispara");

        // Guarda falsa: publicado inactivo y la orden manual tampoco
        // sale (el paso cobra la guarda igual que el catálogo).
        let mut con_guarda = mundo.clone();
        con_guarda
            .entidades
            .iter_mut()
            .find(|e| e.id == jugador)
            .expect("jugador")
            .torretas[0]
            .cuando = Some(crate::vocabulario::events::Condition::Var {
            var: "puerta_abierta".into(),
            gte: Some(1),
            lte: None,
            scope: None,
        });
        let cap = capacidad(&con_guarda);
        assert!(!cap.disponible);
        assert_eq!(cap.razon, Some(RazonCapacidad::Inactiva));
        assert!(!dispara(&con_guarda), "con guarda falsa no dispara");
    }

    /// Paridad R2 extendida: las capacidades no-torreta también
    /// cumplen publicado ⟺ ejecutable (ítem usable, obra pagable,
    /// forma por evento y receta de estación al alcance).
    #[test]
    fn la_paridad_cubre_item_obra_forma_y_elaborar() {
        use crate::mundo::{FsmDef, ItemRuntime, RecetaEstacion, TransicionFsm};
        let mut mundo = Mundo::nuevo(1).con_vars_globales(vec![(
                "creditos".to_string(),
                crate::mundo::VarDef {
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                    init: 100,
                    min: Some(0),
                    max: Some(999),
                },
            )]);
        mundo.spawn_defs.insert(
            "bloque".to_string(),
            crate::Cuerpo {
                hp: Some(5),
                radio: 300,
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.spawn_defs.insert(
            "dragon".to_string(),
            crate::Cuerpo {
                hp: Some(20),
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.items.insert(
            "venda".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 5,
                tags: Vec::new(),
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        mundo.items.insert(
            "baya".into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: Vec::new(),
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
        let actor = mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                hp: Some(5),
                hp_max: Some(10),
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("venda".to_string(), 1), ("baya".to_string(), 1)]),
                )]),
                engendrables: vec![crate::mundo::Engendrable {
                    def: "bloque".into(),
                    var: "creditos".into(),
                    costo: 30,
                }],
                fsm: Some(FsmDef {
                    transiciones: vec![TransicionFsm {
                        cuando: crate::mundo::CuandoFsm::Evento,
                        a: "dragon".into(),
                    }],
                }),
                ..crate::Cuerpo::nuevo()
            },
        );
        let estacion = mundo.engendrar_def(
            Pos::desde_celda(2, 1),
            (0, 0),
            "mesa",
            crate::Cuerpo {
                recetas: vec![RecetaEstacion {
                    cuando: None,
                    id: "pan".into(),
                    consume: HashMap::from([("baya".to_string(), 1)]),
                    produce: HashMap::from([("pan".to_string(), 1)]),
                    vars: Vec::new(),
                }],
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(actor)).con_foto_inicial();
        let cap = |m: &Mundo, id: &str| {
            propio_de(m, actor)
                .expect("propio")
                .capacidades
                .into_iter()
                .find(|c| c.id == id)
                .unwrap_or_else(|| panic!("capacidad {id}"))
        };
        let tiene = |m: &Mundo, item: &str| {
            m.entidades()
                .iter()
                .find(|e| e.id == actor)
                .map(|e| e.tiene_item(item, 1))
                .unwrap_or(false)
        };

        // Ítem: disponible y ejecutar por oferta cura y consume.
        assert!(cap(&mundo, "item:venda").disponible);
        let mut clon = mundo.clone();
        let rev = clon.revision();
        ejecutar_oferta(&mut clon, actor, "usar:venda", rev).expect("usar ejecuta");
        assert!(!tiene(&clon, "venda"), "la venda se consumió");
        // Ítem bloqueado (HP lleno): publicado no disponible.
        let mut lleno = mundo.clone();
        lleno
            .entidades
            .iter_mut()
            .find(|e| e.id == actor)
            .expect("actor")
            .hp = Some(10);
        let c = cap(&lleno, "item:venda");
        assert!(!c.disponible && c.razon == Some(RazonCapacidad::Bloqueada), "{c:?}");

        // Obra: pagable y ejecuta; sin saldo, ni publicada ni oferta.
        assert!(cap(&mundo, "obra:bloque").disponible);
        let mut clon = mundo.clone();
        let pos = Pos::centro_celda(5, 4);
        let oferta = oferta_engendrar(&clon, actor, "bloque", pos).expect("hay oferta");
        ejecutar_oferta(&mut clon, actor, &oferta.id, oferta.revision).expect("engendra");
        assert_eq!(clon.vars().get("creditos"), Some(&70));
        let mut sin_saldo = mundo.clone();
        sin_saldo.fijar_var_global("creditos", crate::mundo::VarOp::Set, 0);
        let c = cap(&sin_saldo, "obra:bloque");
        assert!(!c.disponible && c.razon == Some(RazonCapacidad::SinRecurso), "{c:?}");
        assert!(oferta_engendrar(&sin_saldo, actor, "bloque", pos).is_none());

        // Forma: la arista por evento ejecuta por orden Transicion.
        let c = cap(&mundo, "forma:dragon");
        assert!(c.disponible && c.verbo == VerboCapacidad::Transformar, "{c:?}");
        let mut clon = mundo.clone();
        clon.paso(&[Orden::Transicion {
            id: actor,
            a: "dragon".into(),
        }]);
        assert_eq!(
            clon.entidades().iter().find(|e| e.id == actor).and_then(|e| e.def.as_deref()),
            Some("dragon")
        );

        // Elaborar: al alcance y pagable ejecuta por su oferta;
        // sin el ingrediente se publica no disponible.
        let c = cap(&mundo, "elaborar:pan");
        assert!(c.disponible && c.verbo == VerboCapacidad::Elaborar, "{c:?}");
        assert!(c.costo.iter().any(|c0| c0.item.as_deref() == Some("baya") && c0.n == 1));
        let mut clon = mundo.clone();
        let rev = clon.revision();
        ejecutar_oferta(
            &mut clon,
            actor,
            &format!("elaborar:cuerpo:{}:pan", estacion.0),
            rev,
        )
        .expect("elaborar ejecuta");
        assert!(tiene(&clon, "pan") && !tiene(&clon, "baya"));
        let mut sin_baya = mundo.clone();
        sin_baya
            .entidades
            .iter_mut()
            .find(|e| e.id == actor)
            .expect("actor")
            .contenedores
            .get_mut("principal")
            .expect("principal")
            .remove("baya");
        let c = cap(&sin_baya, "elaborar:pan");
        assert!(!c.disponible && c.razon == Some(RazonCapacidad::SinRecurso), "{c:?}");
    }
    /// `cuesta_item`: el disparo exige munición en las bolsas del
    /// tirador, la consume al salir y la bloquea con `SinCoste` si falta.
    #[test]
    fn cuesta_item_bloquea_sin_municion_y_la_consume_al_disparar() {
        use crate::mundo::ContenedorDef;
        use crate::Colision;
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        let mut torreta = torreta_prueba(8192);
        if let Some(ataque) = torreta.ataque.as_mut() {
            ataque.cuesta_item = Some("flecha".into());
            ataque.cuesta_item_cantidad = 1;
        }
        let jugador = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                torretas: vec![torreta],
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("flecha".to_string(), 2)]),
                )]),
                contenedores_def: HashMap::from([(
                    "principal".to_string(),
                    ContenedorDef::default(),
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let blanco = mundo.engendrar_def(
            Pos::new(4096, 1024),
            (0, 0),
            "blanco",
            crate::Cuerpo {
                hp: Some(10),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();
        let orden = || Orden::DisparoDirigido {
            id: jugador,
            def: "piedra".into(),
            rumbo: (1024, 0),
            torreta: 0,
        };
        let flechas = |m: &Mundo| {
            m.entidades()
                .iter()
                .find(|e| e.id == jugador)
                .and_then(|e| e.contenedores.get("principal"))
                .and_then(|b| b.get("flecha"))
                .copied()
                .unwrap_or(0)
        };
        let cap = propio_de(&mundo, jugador)
            .expect("propio")
            .capacidades
            .into_iter()
            .find(|c| c.id == "torreta:0")
            .expect("capacidad");
        assert!(cap.disponible, "con munición dispara: {cap:?}");
        assert!(
            cap.costo.iter().any(|c| c.item.as_deref() == Some("flecha") && c.n == 1),
            "el costo en ítem viaja en la capacidad: {:?}",
            cap.costo
        );
        let mut disparado = mundo.clone();
        disparado.paso(&[orden()]);
        assert_eq!(flechas(&disparado), 1, "el disparo consume una flecha");
        assert!(
            !disparado.proyectiles().is_empty(),
            "el disparo sale con munición"
        );

        let mut sin = mundo.clone();
        sin.entidades
            .iter_mut()
            .find(|e| e.id == jugador)
            .expect("jugador")
            .contenedores
            .clear();
        let cap = propio_de(&sin, jugador)
            .expect("propio")
            .capacidades
            .into_iter()
            .find(|c| c.id == "torreta:0")
            .expect("capacidad");
        assert!(!cap.disponible, "sin munición no dispara");
        assert_eq!(cap.razon, Some(RazonCapacidad::SinRecurso));
        let catalogo = catalogo_con_motivos(&sin, jugador);
        assert!(
            catalogo.bloqueadas.iter().any(|o| {
                matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == blanco)
                    && o.motivo == Motivo::SinCoste
            }),
            "el catálogo explica la falta de munición: {:?}",
            catalogo.bloqueadas
        );
        let mut sin_disparo = sin.clone();
        sin_disparo.paso(&[orden()]);
        assert!(sin_disparo.proyectiles().is_empty(), "sin flechas no sale");
    }
    fn torreta_apoyo_aliados(instantaneo: bool, proyectil: Option<&str>) -> crate::mundo::Torreta {
        let mut torreta = torreta_prueba(8192);
        let ataque = torreta.ataque.as_mut().expect("ataque");
        ataque.id = "apoyo".into();
        ataque.danio = 0;
        ataque.politica_blanco = crate::mundo::PoliticaBlanco::Aliados;
        ataque.efectos = vec![crate::mundo::EfectoDef {
            id: "curacion".into(),
            grupo: None,
            grupo_tope: None,
            duracion_ticks: 1,
            cada_ticks: 1,
            inmediato: true,
            ops: vec![crate::mundo::EfectoOp::Cura { cantidad: 4 }],
            modificadores: Vec::new(),
        }];
        if instantaneo {
            ataque.tipo = crate::mundo::TipoAtaque::Instantaneo;
            ataque.proyectil = None;
            ataque.colision = crate::mundo::Colision::SoloObjetivo;
        } else {
            ataque.tipo = crate::mundo::TipoAtaque::Proyectil;
            ataque.proyectil = proyectil.map(str::to_string);
            ataque.colision = crate::mundo::Colision::Todo;
        }
        torreta
    }

    #[test]
    fn catalogo_y_preparar_ataque_de_apoyo_usan_politica_aliados() {
        let mut mundo = Mundo::nuevo(7);
        let actor = mundo.engendrar_def(
            Pos::centro_celda(0, 0),
            (0, 0),
            "sanador",
            crate::Cuerpo {
                bando: Some("azul".into()),
                hp: Some(10),
                hp_max: Some(10),
                torretas: vec![torreta_apoyo_aliados(true, None)],
                ..crate::Cuerpo::nuevo()
            },
        );
        let aliado = mundo.engendrar_def(
            Pos::centro_celda(2, 0),
            (0, 0),
            "aliado",
            crate::Cuerpo {
                bando: Some("azul".into()),
                hp: Some(5),
                hp_max: Some(10),
                ..crate::Cuerpo::nuevo()
            },
        );
        let enemigo = mundo.engendrar_def(
            Pos::centro_celda(4, 0),
            (0, 0),
            "enemigo",
            crate::Cuerpo {
                bando: Some("rojo".into()),
                hp: Some(5),
                hp_max: Some(10),
                ..crate::Cuerpo::nuevo()
            },
        );
        let ofertas = catalogo_de_actor(&mundo, actor);
        assert!(
            ofertas
                .iter()
                .any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == aliado)),
            "la política aliados ofrece al aliado aunque el ataque no dañe: {ofertas:?}"
        );
        assert!(
            !ofertas
                .iter()
                .any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == enemigo)),
            "la política aliados no ofrece al enemigo"
        );
        assert!(
            !ofertas
                .iter()
                .any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == actor)),
            "el actor no se ofrece como blanco de sí mismo"
        );
        let cap = propio_de(&mundo, actor)
            .expect("propio")
            .capacidades
            .into_iter()
            .find(|c| c.id == "torreta:0")
            .expect("capacidad");
        assert_eq!(cap.politica_blanco, crate::mundo::PoliticaBlanco::Aliados);

        assert_eq!(
            preparar_ataque(&mut mundo, actor, enemigo),
            Err("sin_progreso"),
            "preparar ataque directo revalida la política"
        );
        assert_eq!(
            preparar_ataque(&mut mundo, actor, aliado),
            Ok(None),
            "el ataque instantáneo de apoyo cura y no devuelve orden"
        );
        let hp = |id| {
            mundo
                .entidades()
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.hp)
        };
        assert_eq!(hp(aliado), Some(9), "el ataque manual de apoyo cura 4");
        assert_eq!(hp(actor), Some(10), "el dueño queda excluido");
        assert_eq!(hp(enemigo), Some(5), "el enemigo queda intacto");
    }

    #[test]
    fn catalogo_no_ofrece_inmortal_para_apoyo_solo_de_curacion() {
        let mut mundo = Mundo::nuevo(7);
        let actor = mundo.engendrar_def(
            Pos::centro_celda(0, 0),
            (0, 0),
            "sanador",
            crate::Cuerpo {
                bando: Some("azul".into()),
                hp: Some(10),
                hp_max: Some(10),
                torretas: vec![torreta_apoyo_aliados(true, None)],
                ..crate::Cuerpo::nuevo()
            },
        );
        let inmortal = mundo.engendrar_def(
            Pos::centro_celda(2, 0),
            (0, 0),
            "aliado_inmortal",
            crate::Cuerpo {
                bando: Some("azul".into()),
                hp: None,
                ..crate::Cuerpo::nuevo()
            },
        );
        let ofertas = catalogo_de_actor(&mundo, actor);
        assert!(
            !ofertas.iter().any(|o| {
                matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == inmortal)
            }),
            "un ataque de solo curación no ofrece a un cuerpo sin hp: {ofertas:?}"
        );
        // Con un op o modificador aplicable sí puede ser blanco.
        let mut torreta_util = torreta_apoyo_aliados(true, None);
        if let Some(ataque) = torreta_util.ataque.as_mut() {
            ataque.efectos[0].ops.push(crate::mundo::EfectoOp::AddVar {
                var: "marca".into(),
                value: 1,
            });
        }
        let idx = mundo
            .entidades
            .iter()
            .position(|e| e.id == actor)
            .expect("actor");
        mundo.entidades[idx].torretas[0] = torreta_util;
        let ofertas = catalogo_de_actor(&mundo, actor);
        assert!(
            ofertas.iter().any(|o| {
                matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == inmortal)
            }),
            "un efecto con AddVar sí justifica ofrecer al inmortal: {ofertas:?}"
        );
    }

    #[test]
    fn catalogo_ofrece_proyectil_de_apoyo_con_efectos_y_sin_danio() {
        let plantilla = crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "dardo_cura".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 0,
            canal: None,
            radio: 64,
            guiado: None,
            fric: 0,
            colision: crate::mundo::Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: vec![crate::mundo::EfectoDef {
                id: "curacion".into(),
                grupo: None,
                grupo_tope: None,
                duracion_ticks: 1,
                cada_ticks: 1,
                inmediato: true,
                ops: vec![crate::mundo::EfectoOp::Cura { cantidad: 4 }],
                modificadores: Vec::new(),
            }],
                    rebotes: 0,
            empuje_blanco: 0,
        };
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla]);
        let actor = mundo.engendrar_def(
            Pos::centro_celda(0, 0),
            (0, 0),
            "sanador",
            crate::Cuerpo {
                bando: Some("azul".into()),
                hp: Some(10),
                hp_max: Some(10),
                torretas: vec![torreta_apoyo_aliados(false, Some("dardo_cura"))],
                ..crate::Cuerpo::nuevo()
            },
        );
        let aliado = mundo.engendrar_def(
            Pos::centro_celda(2, 0),
            (0, 0),
            "aliado",
            crate::Cuerpo {
                bando: Some("azul".into()),
                hp: Some(5),
                hp_max: Some(10),
                ..crate::Cuerpo::nuevo()
            },
        );
        let _enemigo = mundo.engendrar_def(
            Pos::centro_celda(4, 1),
            (0, 0),
            "enemigo",
            crate::Cuerpo {
                bando: Some("rojo".into()),
                hp: Some(5),
                hp_max: Some(10),
                ..crate::Cuerpo::nuevo()
            },
        );
        let ofertas = catalogo_de_actor(&mundo, actor);
        assert!(
            ofertas
                .iter()
                .any(|o| matches!(&o.accion, Accion::Atacar { objetivo, .. } if *objetivo == aliado)),
            "un proyectil de solo efectos sigue siendo oferta de apoyo: {ofertas:?}"
        );
        assert!(
            matches!(
                preparar_ataque(&mut mundo, actor, aliado),
                Ok(Some(Orden::DisparoDirigido { .. }))
            ),
            "preparar el proyectil de apoyo devuelve la orden de disparo"
        );
    }

    #[test]
    fn mejor_oferta_puntua_curacion_de_apoyo_por_vida_faltante() {
        let soporte = |mundo: &mut Mundo, hp_herido: i32| {
            let actor = mundo.engendrar_def(
                Pos::centro_celda(0, 0),
                (0, 0),
                "sanador",
                crate::Cuerpo {
                    bando: Some("azul".into()),
                    hp: Some(10),
                    hp_max: Some(10),
                    torretas: vec![torreta_apoyo_aliados(true, None)],
                    utilidad: Some(crate::mundo::Utilidad {
                        pesos: crate::mundo::Pesos {
                            dano: 0,
                            cercania: 0,
                            vida: 1,
                            urgencia: 0,
                        },
                        verbo: Some("atacar".into()),
                    }),
                    ..crate::Cuerpo::nuevo()
                },
            );
            let herido = mundo.engendrar_def(
                Pos::centro_celda(3, 0),
                (0, 0),
                "aliado_herido",
                crate::Cuerpo {
                    bando: Some("azul".into()),
                    hp: Some(hp_herido),
                    hp_max: Some(10),
                    ..crate::Cuerpo::nuevo()
                },
            );
            let lleno = mundo.engendrar_def(
                Pos::centro_celda(1, 0),
                (0, 0),
                "aliado_lleno",
                crate::Cuerpo {
                    bando: Some("azul".into()),
                    hp: Some(10),
                    hp_max: Some(10),
                    ..crate::Cuerpo::nuevo()
                },
            );
            (actor, herido, lleno)
        };
        let mut mundo = Mundo::nuevo(7);
        let (actor, herido, lleno) = soporte(&mut mundo, 5);
        let oferta = mejor_oferta(&mundo, actor).expect("hay oferta de apoyo");
        assert!(
            matches!(oferta.accion, Accion::Atacar { objetivo, .. } if objetivo == herido),
            "vida premia al aliado herido sobre el lleno: {oferta:?}"
        );
        assert_ne!(herido, lleno);

        let mut mundo = Mundo::nuevo(7);
        let (actor, _herido, _lleno) = soporte(&mut mundo, 10);
        assert!(
            mejor_oferta(&mundo, actor).is_none(),
            "sin vida faltante la curación vale 0 y no elige ataque de apoyo"
        );
    }

    fn mundo_lobo_utility(hp: i32) -> (Mundo, Id, Id) {
        let plantilla = crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 25,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
            rebotes: 0,
            empuje_blanco: 0,
        };
        let mut mundo = Mundo::nuevo(7)
            .con_proyectiles(vec![plantilla])
            .con_vars_globales(vec![(
                "hambre".into(),
                crate::mundo::VarDef {
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                    init: 1,
                    min: Some(0),
                    max: Some(1),
                },
            )]);
        mundo.items.insert(
            "comida".into(),
            crate::mundo::ItemRuntime {
                da_var: vec![("hambre".into(), -1)],
                heal: 40,
                tags: Vec::new(),
                dimensiones: HashMap::new(),
                modificadores: Vec::new(),
                ataque: None,
                capas: Vec::new(),
            },
        );
        let lobo = mundo.engendrar_def(
            Pos::new(512, 512),
            (0, 0),
            "lobo",
            crate::Cuerpo {
                bando: Some("azul".into()),
                hp: Some(hp),
                hp_max: Some(100),
                radio: 300,
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("comida".to_string(), 1)]),
                )]),
                torretas: vec![torreta_prueba(8192)],
                utilidad: Some(crate::mundo::Utilidad {
                    pesos: crate::mundo::Pesos {
                        dano: 3,
                        cercania: 3,
                        vida: 6,
                        urgencia: 4,
                    },
                    verbo: None,
                }),
                ..crate::Cuerpo::nuevo()
            },
        );
        let presa = mundo.engendrar_def(
            Pos::new(512 + 2048, 512),
            (0, 0),
            "presa",
            crate::Cuerpo {
                bando: Some("rojo".into()),
                hp: Some(100),
                hp_max: Some(100),
                radio: 64,
                ..crate::Cuerpo::nuevo()
            },
        );
        (mundo, lobo, presa)
    }

    #[test]
    fn utility_rasgos_normalizados_cubren_bordes() {
        assert_eq!(rasgo_relativo(0, 10), 0);
        assert_eq!(rasgo_relativo(5, 10), 512);
        assert_eq!(rasgo_relativo(4, 10), 409);
        assert_eq!(rasgo_relativo(10, 10), 1024);
        assert_eq!(rasgo_relativo(15, 10), 1024, "satura en 1.0");
        assert_eq!(rasgo_relativo(-5, 10), 0);
        assert_eq!(rasgo_relativo(5, 0), 0, "vida_max == 0 no divide");
        assert_eq!(rasgo_cercania(0, 100), 1024);
        assert_eq!(rasgo_cercania(50, 100), 512);
        assert_eq!(rasgo_cercania(100, 100), 0);
        assert_eq!(rasgo_cercania(150, 100), 0, "fuera de rango satura en 0");
        assert_eq!(rasgo_cercania(10, 0), 0, "rango == 0 no divide");
    }

    #[test]
    fn utility_lobo_sano_muerde_herido_come_y_vuelve_a_morder() {
        let (mut mundo, lobo, presa) = mundo_lobo_utility(100);
        assert!(
            catalogo_de_actor(&mundo, lobo)
                .iter()
                .any(|o| matches!(o.accion, Accion::Usar { .. })),
            "la comida sigue ofertada a vida llena; la decisión es del scoring"
        );
        let sano = mejor_oferta(&mundo, lobo).expect("sano tiene oferta");
        assert!(
            matches!(sano.accion, Accion::Atacar { objetivo, .. } if objetivo == presa),
            "sano muerde: {sano:?}"
        );

        mundo
            .entidades
            .iter_mut()
            .find(|e| e.id == lobo)
            .expect("lobo")
            .hp = Some(30);
        let herido = mejor_oferta(&mundo, lobo).expect("herido tiene oferta");
        assert!(
            matches!(&herido.accion, Accion::Usar { item } if item == "comida"),
            "herido come: {herido:?}"
        );
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, lobo, &herido.id, revision).expect("la comida se usa");
        let hp = mundo
            .entidades
            .iter()
            .find(|e| e.id == lobo)
            .and_then(|e| e.hp);
        assert_eq!(hp, Some(70), "la comida cura sin pasar de vida_max");

        let vuelve = mejor_oferta(&mundo, lobo).expect("sin comida hay ataque");
        assert!(
            matches!(vuelve.accion, Accion::Atacar { objetivo, .. } if objetivo == presa),
            "vuelve a morder: {vuelve:?}"
        );
    }

    #[test]
    fn utility_normalizado_es_determinista() {
        let (mundo_a, lobo_a, _) = mundo_lobo_utility(30);
        let (mundo_b, lobo_b, _) = mundo_lobo_utility(30);
        let mut ganadores_a = Vec::new();
        let mut ganadores_b = Vec::new();
        for _ in 0..8 {
            ganadores_a.push(mejor_oferta(&mundo_a, lobo_a).map(|o| o.id));
            ganadores_b.push(mejor_oferta(&mundo_b, lobo_b).map(|o| o.id));
        }
        assert_eq!(
            ganadores_a, ganadores_b,
            "misma semilla y mismas ofertas deben dar el mismo ganador"
        );
        assert!(
            ganadores_a
                .iter()
                .all(|id| id.as_deref() == Some("usar:comida")),
            "el ganador repetido es estable: {ganadores_a:?}"
        );
    }

}
#[cfg(test)]
mod tests_debug {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn el_requisito_has_item_se_compone() {
        let mut mundo = Mundo::nuevo(7);
        let id = mundo.engendrar_def(
            crate::Pos::new(0, 0),
            (0, 0),
            "x",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("hacha".to_string(), 1)]),
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let origen = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == id)
            .expect("el cuerpo existe");
        let hacha = crate::vocabulario::events::Condition::HasItem {
            item: "hacha".into(),
            count: 1,
        };
        let pico = crate::vocabulario::events::Condition::HasItem {
            item: "pico".into(),
            count: 1,
        };
        assert!(cumple_requisito(&mundo, origen, &hacha));
        assert!(!cumple_requisito(&mundo, origen, &pico));
        let compuesta = crate::vocabulario::events::Condition::All {
            list: vec![hacha, crate::vocabulario::events::Condition::Not {
                inner: Box::new(pico),
            }],
        };
        assert!(cumple_requisito(&mundo, origen, &compuesta));
    }

    #[test]
    fn el_requisito_has_item_mira_bolsas_no_principales() {
        let mut mundo = Mundo::nuevo(7);
        let id = mundo.engendrar_def(
            crate::Pos::new(0, 0),
            (0, 0),
            "x",
            crate::Cuerpo {
                contenedores: HashMap::from([
                    (
                        "mano".to_string(),
                        HashMap::from([("hacha".to_string(), 1)]),
                    ),
                    (
                        "mochila".to_string(),
                        HashMap::from([("pico".to_string(), 1)]),
                    ),
                ]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let origen = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == id)
            .expect("el cuerpo existe");
        for (item, count, esperado) in [
            ("hacha", 1, true),
            ("pico", 1, true),
            ("hacha", 2, false),
            ("pico", 2, false),
        ] {
            let condicion = crate::vocabulario::events::Condition::HasItem {
                item: item.into(),
                count,
            };
            assert_eq!(
                cumple_requisito(&mundo, origen, &condicion),
                esperado,
                "has_item {item} x{count}"
            );
        }
    }

    fn mundo_con_bolsas() -> Mundo {
        let mut mundo = Mundo::nuevo(7);
        mundo.engendrar_def(
            crate::Pos::new(0, 0),
            (0, 0),
            "actor",
            crate::Cuerpo {
                contenedores: HashMap::from([(
                    "principal".to_string(),
                    HashMap::from([("b".to_string(), 1), ("a".to_string(), 1)]),
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            crate::Pos::new(1024, 0),
            (0, 0),
            "cofre",
            crate::Cuerpo {
                contenedores: HashMap::from([
                    (
                        "principal".to_string(),
                        HashMap::from([("d".to_string(), 1), ("c".to_string(), 1)]),
                    ),
                    (
                        "otro".to_string(),
                        HashMap::from([("f".to_string(), 1), ("e".to_string(), 1)]),
                    ),
                ]),
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo
    }

    #[test]
    fn el_catalogo_no_hereda_el_orden_de_hashmap() {
        let a = mundo_con_bolsas();
        let b = mundo_con_bolsas();
        let ids_a: Vec<String> = catalogo_de_actor(&a, Id(0))
            .into_iter()
            .map(|oferta| oferta.id)
            .collect();
        let ids_b: Vec<String> = catalogo_de_actor(&b, Id(0))
            .into_iter()
            .map(|oferta| oferta.id)
            .collect();
        assert_eq!(
            ids_a, ids_b,
            "dos mundos iguales publican el mismo orden de ofertas"
        );
        let tomar: Vec<&str> = ids_a
            .iter()
            .map(String::as_str)
            .filter(|id| id.starts_with("tomar:"))
            .collect();
        let mut ordenado = tomar.clone();
        ordenado.sort_unstable();
        assert_eq!(tomar, ordenado, "las bolsas se recorren en orden");
    }

    #[test]
    fn las_ofertas_por_entrada_operan_la_capa_inferior() {
        use crate::mapa::Mapa;
        use crate::tile::{AccionOferta, OfertaCeldaDef};
        use crate::{CasillaDef, TileCatalog, TileDef};

        let base = TileDef {
            id: "base".into(),
            casilla: Some(CasillaDef {
                vars: BTreeMap::from([(
                    "vida".into(),
                    crate::vocabulario::VarDef {
                        init: 2,
                        limite: crate::vocabulario::VarLimite {
                            min: Some(0),
                            max: Some(9),
                        },
                    },
                )]),
                al_cero: None,
            }),
            ..TileDef::default()
        };
        let cima = TileDef {
            id: "cima".into(),
            ofertas: vec![
                OfertaCeldaDef {
                    id: "golpear".into(),
                    label: "Golpear la base".into(),
                    requiere: None,
                    consume: BTreeMap::new(),
                    accion: AccionOferta::VarCelda {
                        var: "vida".into(),
                        set: Some(1),
                        add: None,
                        entrada: Some(0),
                    },
                },
                OfertaCeldaDef {
                    id: "cambiar".into(),
                    label: "Cambiar la base".into(),
                    requiere: None,
                    consume: BTreeMap::new(),
                    accion: AccionOferta::SetTile {
                        tile: "nueva".into(),
                        entrada: Some(0),
                    },
                },
            ],
            ..TileDef::default()
        };
        let nueva = TileDef {
            id: "nueva".into(),
            ..TileDef::default()
        };
        let mapa = Mapa::desde_planos(1, 1, vec![vec![1], vec![2]], vec![false]);
        let catalogo: TileCatalog =
            [(1, base), (2, cima), (3, nueva)].into_iter().collect();
        let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(catalogo);
        let jugador = mundo.engendrar_def(
            Pos::centro_celda(0, 0),
            (0, 0),
            "jugador",
            crate::Cuerpo::nuevo(),
        );
        let mut mundo = mundo.con_asiento(Some(jugador)).con_foto_inicial();

        let oferta = catalogo_de_actor(&mundo, jugador)
            .into_iter()
            .find(|oferta| oferta.id == "celda:0:0:golpear")
            .expect("la oferta por entrada se publica");
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, &oferta.id, revision)
            .expect("la oferta escribe la base");
        assert_eq!(mundo.casilla_var_en(0, 0, 0, "vida"), Some(1));
        assert_eq!(mundo.casilla_var(0, 0, "vida"), None, "la cima no declara vida");

        let oferta = catalogo_de_actor(&mundo, jugador)
            .into_iter()
            .find(|oferta| oferta.id == "celda:0:0:cambiar")
            .expect("la oferta de set_tile por entrada se publica");
        let revision = mundo.revision();
        ejecutar_oferta(&mut mundo, jugador, &oferta.id, revision)
            .expect("la oferta cambia la base");
        assert_eq!(mundo.tile_en(0, 0, 0), Some(3));
        assert_eq!(mundo.tile_actual(0, 0), Some(2), "la cima no se toca");
    }

    #[test]
    fn foto_estable_con_vel_identica() {
        let mut mundo = Mundo::nuevo(7);
        mundo = mundo.con_proyectiles(vec![crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: crate::Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        // Genera el cuerpo ANTES de adoptar baseline.
        let jugador = mundo.engendrar_def(crate::Pos::new(1000, 1000), (0, 0), "jugador", crate::Cuerpo {
            vel_max: 0,
            giro: Some(1024),
            ..crate::Cuerpo::nuevo()
        });
        mundo = mundo.con_foto_inicial();
        let antes = foto(&mundo);
        mundo.paso(&[Orden::Velocidad { id: jugador, vel: (0, 0) }]);
        let despues = foto(&mundo);
        assert_eq!(antes, despues, "vel idéntica = foto idéntica");
    }

}

/// Hash digest de la Foto del mundo (FNV-1a): comparación byte a
/// byte para tests de replay y e2e. Solo para diagnóstico.
pub fn digest(mundo: &Mundo) -> u64 {
    let foto = foto(mundo);
    let Some([a, b]) = foto.digest else {
        return 0;
    };
    let mut h: u64 = 0xcbf29ce484222325;
    for byte in a.to_le_bytes().into_iter().chain(b.to_le_bytes()) {
        h ^= byte as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[cfg(test)]
mod tests_ejes_bloqueo {
    use super::*;
    use crate::Pos;
    use crate::mundo::{AtaqueDef, Colision, Torreta, TipoAtaque};

    fn plantilla_piedra() -> crate::ProyectilDef {
        crate::ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 60,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,

            efectos: Vec::new(),
            rebotes: 0,
            empuje_blanco: 0,
        }
    }

    fn torreta_piedra(rango: i32) -> Torreta {
        Torreta {
            offset: (0, 0),
            giro: 0,
            arco: None,
            canon: 0,
            ataque: Some(AtaqueDef {
                id: "piedra".into(),
                tipo: TipoAtaque::Proyectil,
                alcance: rango,
                cadencia: 20,
                danio: 1,
                canal: None,
                colision: Colision::Todo,
                proyectil: Some("piedra".into()),
                area: None,
                centro: None,
                carga: None,
                dominios_ataque: None,
                empuje_tirador: 0,
                cuesta_var: None,
                cuesta_cantidad: 0,
                cuesta_item: None,
                cuesta_item_cantidad: 0,
                politica_blanco: Default::default(), efectos: Vec::new(),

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
            descanso: None,
            descanso_dir: 0,
            descanso_pausa: 0,
            manual_rumbo: None,
            manual_ticks: 0,
            ticks_sin_lock: 0,
            cargando: false,
            carga: 0,
            predecir: false,
        }
    }

    fn mundo_con_tirador() -> (Mundo, Id) {
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla_piedra()]);
        let tirador = mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "tirador",
            crate::Cuerpo {
                torretas: vec![torreta_piedra(8192)],
                ..crate::Cuerpo::nuevo()
            },
        );
        mundo = mundo.con_asiento(Some(tirador));
        (mundo, tirador)
    }

    fn oferta_contra(mundo: &Mundo, actor: Id, objetivo: Id) -> bool {
        let catalogo = catalogo_con_motivos(mundo, actor);
        catalogo
            .ejecutables
            .iter()
            .any(|oferta| {
                matches!(&oferta.accion, Accion::Atacar { objetivo: id, .. } if *id == objetivo)
            })
            || catalogo
                .bloqueadas
                .iter()
                .any(|bloqueada| {
                    matches!(&bloqueada.accion, Accion::Atacar { objetivo: id, .. } if *id == objetivo)
                })
    }

    #[test]
    fn sin_blanco_no_publica_oferta_ni_prepara_ataque() {
        let (mut mundo, tirador) = mundo_con_tirador();
        let blanco = mundo.engendrar_def(
            Pos::desde_celda(6, 1),
            (0, 0),
            "blanco",
            crate::Cuerpo {
                hp: Some(10),
                sin_blanco: true,
                ..crate::Cuerpo::nuevo()
            },
        );
        assert!(
            !oferta_contra(&mundo, tirador, blanco),
            "sin_blanco no se publica ni como oferta ni como bloqueada"
        );
        assert_eq!(
            preparar_ataque(&mut mundo, tirador, blanco),
            Err("sin_progreso"),
            "preparar ataque directo rechaza sin_blanco"
        );
    }

    #[test]
    fn primer_cuerpo_en_linea_respeta_colision_proyectiles_y_filtros() {
        let con_interpuesto = |colision_proyectiles: bool| -> bool {
            let (mut mundo, tirador) = mundo_con_tirador();
            let _interpuesto = mundo.engendrar_def(
                Pos::desde_celda(4, 1),
                (0, 0),
                "nube",
                crate::Cuerpo {
                    traspasable: true,
                    colision_proyectiles,
                    sin_blanco: true,
                    ..crate::Cuerpo::nuevo()
                },
            );
            let blanco = mundo.engendrar_def(
                Pos::desde_celda(7, 1),
                (0, 0),
                "blanco",
                crate::Cuerpo {
                    hp: Some(10),
                    ..crate::Cuerpo::nuevo()
                },
            );
            oferta_contra(&mundo, tirador, blanco)
        };
        assert!(
            con_interpuesto(false),
            "un interpuesto que deja pasar proyectiles no oprime la oferta"
        );
        assert!(
            !con_interpuesto(true),
            "un interpuesto que choca con proyectiles sí oculta la oferta"
        );
    }
}
