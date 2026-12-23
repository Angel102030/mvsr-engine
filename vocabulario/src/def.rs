//! MobDef y todo lo que cuelga de ese def (M62): el modelo de actor
//! que el autor escribe. Puro datos y puros predicados sobre esos
//! datos; la evaluación vive en cada motor.

use std::collections::HashMap;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::ColorName;
use crate::events::{Condition, EfectoZona};
use crate::stats::Stats;

pub const BANDO_JUGADOR: &str = "jugador";

pub const TIPO_DANIO_DEFAULT: &str = "default";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormaAlcance {
    #[default]
    #[serde(rename = "cross")]
    Cruz,
    #[serde(rename = "diagonal")]
    Diagonal,
    #[serde(rename = "star")]
    Estrella,
    #[serde(rename = "diamond")]
    Diamante,
    #[serde(rename = "square")]
    Cuadrado,
    #[serde(rename = "circle")]
    Circulo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlcanceSpec {
    #[serde(default, rename = "shape")]
    pub forma: FormaAlcance,
    #[serde(default = "alcance_uno", rename = "range")]
    pub rango: u32,
    #[serde(default, rename = "targets")]
    pub objetivos: Option<Vec<String>>,
}

impl Default for AlcanceSpec {
    fn default() -> Self {
        Self {
            forma: FormaAlcance::Cruz,
            rango: alcance_uno(),
            objetivos: None,
        }
    }
}

fn alcance_uno() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
pub struct MobDef {
    pub name: String,
    #[serde(default = "default_symbol")]
    pub symbol: char,
    /// Alcance de visión del actor (chebyshev en celdas). Sin declarar =
    /// ilimitada (solo aplicable al avatar; los mobs usan `los`/`sight`).
    #[serde(default)]
    pub vista: Option<u32>,
    #[serde(default)]
    pub color: Option<ColorName>,
    /// Sin stats, la entidad es inercial (entidad interactiva sin combate:
    /// mobiliario hablante). `None` = inercial; `Some` = actor de siempre.
    /// Un inercial exige `dialogue` (el cargador lo rechaza si no lo trae).
    #[serde(default)]
    pub stats: Option<Stats>,
    /// Diálogo ligado a la entidad (la voz de un def; M64 unificó NPCs y
    /// mobs). Un def sin stats pero con diálogo es válido (mobiliario hablante).
    #[serde(default)]
    pub dialogue: Option<String>,
    #[serde(default)]
    pub damage_type: Option<String>,
    #[serde(default)]
    pub damage_types: HashMap<String, u32>,
    #[serde(default, rename = "faction")]
    pub bando: String,
    #[serde(default = "default_aggro_radius")]
    pub aggro_radius: u32,
    #[serde(default, rename = "reach")]
    pub alcance: AlcanceSpec,
    #[serde(default = "default_velocidad", rename = "speed")]
    pub velocidad: u32,
    #[serde(default = "default_pasos", rename = "steps")]
    pub pasos: u32,
    #[serde(default, rename = "anchored")]
    pub anclado: bool,
    #[serde(default, rename = "senses")]
    pub percibe: u32,
    #[serde(default, rename = "reactions")]
    pub reacciones: Vec<Reaccion>,
    /// Ids de filas de la **tabla heredada** que este def quita. Consume
    /// junto con `reactions` en la herencia (`reactions` propias añaden al
    /// final; sin esta clave el array propio pisa entero, como siempre).
    #[serde(default, rename = "reactions_remove")]
    pub reacciones_quitar: Vec<String>,
    #[serde(default)]
    pub drops: Vec<DropSpec>,
    #[serde(default, rename = "pass")]
    pub pasa: Vec<String>,
    #[serde(default, rename = "sight")]
    pub mira: Option<Vec<String>>,
    #[serde(default, rename = "los")]
    pub linea: Option<bool>,
    #[serde(default, rename = "domains")]
    pub dominios: Option<Vec<String>>,
    #[serde(default, rename = "container")]
    pub contenedor: bool,    #[serde(default, rename = "reclaimable")]
    pub reclamable: bool,
    #[serde(default, rename = "auto")]
    pub auto: bool,
    #[serde(default, rename = "commandable")]
    pub ordenable: bool,
    #[serde(default, rename = "passive")]
    pub pasivo: bool,
    #[serde(default, rename = "initial_order")]
    pub orden_inicial: Option<Orden>,
    #[serde(default, rename = "contents")]
    pub botin: HashMap<String, u32>,
    #[serde(default, rename = "containers")]
    pub contenedores: HashMap<String, HashMap<String, u32>>,
    /// Tope de carga por dimensión (mapa libre; ausencia = ilimitada
    /// en todas). La suma conteos × def vs este tope bloquea el pickup.
    #[serde(default, rename = "capacidad")]
    pub capacidad: HashMap<String, u32>,
    #[serde(default, rename = "slots")]
    pub ranuras: Vec<String>,
    #[serde(default, rename = "restock")]
    pub reponer: Option<ReponerSpec>,
    #[serde(default, rename = "footprint")]
    pub huella: Option<[i32; 2]>,
    /// Contadores propios del mob: los declara el catálogo y cada instancia
    /// lleva su valor (sus bajas, su hambre, su veteranía).
    #[serde(default, rename = "vars")]
    pub vars: HashMap<String, crate::vari::VarDef>,
    /// El interruptor del A/B: con `utility: true` este actor puntúa sus
    /// ofertas y elige, en vez de ejecutar el `do` de sus reacciones.
    #[serde(default, rename = "utility")]
    pub utility: bool,
    /// Los pesos del autor: uno por rasgo. Lo que no declara, el motor lo
    /// puntúa con su default global.
    #[serde(default, rename = "pesos")]
    pub pesos: crate::rasgo::Pesos,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReponerSpec {
    #[serde(rename = "every")]
    pub cada: u32,
    #[serde(rename = "batches")]
    pub lotes: Vec<HashMap<String, u32>>,
}

impl MobDef {
    pub fn mira_efectiva(&self) -> Vec<String> {
        self.mira.clone().unwrap_or_else(|| self.pasa.clone())
    }

    pub fn huella_efectiva(&self) -> (i32, i32) {
        match self.huella {
            Some([ancho, alto]) => (ancho.max(1), alto.max(1)),
            None => (1, 1),
        }
    }

    /// Contadores propios con su valor inicial, ya recortado con sus topes.
    pub fn vars_iniciales(&self) -> HashMap<String, i32> {
        self.vars
            .iter()
            .map(|(nombre, def)| (nombre.clone(), def.limite.aplica(def.init)))
            .collect()
    }

    /// Contadores propios con los valores guardados: manda la declaración
    /// (init y topes), el save solo aporta el valor.
    pub fn vars_con_valores(&self, guardados: &HashMap<String, i32>) -> HashMap<String, i32> {
        self.vars
            .iter()
            .map(|(nombre, def)| {
                let valor = guardados.get(nombre).copied().unwrap_or(def.init);
                (nombre.clone(), def.limite.aplica(valor))
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoRuta {
    #[default]
    Loop,
    Pingpong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RutaSpec {
    #[serde(rename = "points")]
    pub puntos: Vec<PuntoRuta>,
    #[serde(default, rename = "mode")]
    pub modo: ModoRuta,
    #[serde(default, rename = "wait")]
    pub espera: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PuntoRuta {
    XY([i32; 2]),
    Marcador(String),
    Azar {
        #[serde(rename = "random")]
        cantidad: u32,
        #[serde(rename = "area")]
        area: crate::events::Area,
    },
}

impl RutaSpec {
    /// Sustituye las zonas de la ruta por los rects del mapa; las rutas
    /// corren en carga, así que aquí es donde se resuelven.
    pub fn resolver_area(&mut self, zonas: &std::collections::HashMap<String, [i32; 4]>) -> Result<()> {
        for punto in &mut self.puntos {
            if let PuntoRuta::Azar { area, .. } = punto {
                let rect = crate::events::resolver_area(area, zonas)?;
                *area = rect;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Patrulla {
    #[serde(rename = "points")]
    pub puntos: Vec<(i32, i32)>,
    #[serde(rename = "mode")]
    pub modo: ModoRuta,
    #[serde(rename = "wait")]
    pub espera: u32,
    pub indice: usize,
    pub dir: i8,
    pub espera_restante: u32,
}

impl Patrulla {
    pub fn nueva(puntos: Vec<(i32, i32)>, modo: ModoRuta, espera: u32) -> Self {
        Self {
            puntos,
            modo,
            espera,
            indice: 0,
            dir: 1,
            espera_restante: 0,
        }
    }

    pub fn avanzar(&mut self) {
        let total = self.puntos.len();
        if total <= 1 {
            self.indice = 0;
            return;
        }
        match self.modo {
            ModoRuta::Loop => self.indice = (self.indice + 1) % total,
            ModoRuta::Pingpong => {
                let siguiente = self.indice as i32 + self.dir as i32;
                if siguiente >= total as i32 || siguiente < 0 {
                    self.dir = -self.dir;
                }
                self.indice =
                    (self.indice as i32 + self.dir as i32).clamp(0, total as i32 - 1) as usize;
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Reaccion {
    #[serde(flatten)]
    pub cuando: Disparador,
    #[serde(default, rename = "from")]
    pub de: Option<Origen>,
    #[serde(default)]
    pub cond: Option<Condition>,
    #[serde(rename = "do")]
    pub haz: Acciones,
    /// Id de fila opcional: solo `reactions_remove` lo referencia — una
    /// reacción sin `id` es eso, nada más (ejecuta o no, nadie la cita).
    #[serde(default, rename = "id")]
    pub id: Option<String>,
}

/// Lo que hace una reacción: una acción o una lista de acciones. La lista
/// es azúcar de "una acción": se ejecuta en orden y la reacción consume el
/// turno si alguna de sus acciones actúa.
#[derive(Debug, Clone)]
pub enum Acciones {
    Una(Haz),
    Varias(Vec<Haz>),
}

impl Acciones {
    pub fn lista(&self) -> Vec<&Haz> {
        match self {
            Acciones::Una(haz) => vec![haz],
            Acciones::Varias(lista) => lista.iter().collect(),
        }
    }

    pub fn lista_mut(&mut self) -> Vec<&mut Haz> {
        match self {
            Acciones::Una(haz) => vec![haz],
            Acciones::Varias(lista) => lista.iter_mut().collect(),
        }
    }

    /// Primera acción de la lista que cumple el predicado.
    pub fn primera(&self, pred: impl Fn(&Haz) -> bool) -> Option<&Haz> {
        self.lista().into_iter().find(|haz| pred(haz))
    }
}

impl<'de> Deserialize<'de> for Acciones {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Acciones;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("una acción de mob o una lista de acciones")
            }

            fn visit_map<A>(self, map: A) -> Result<Acciones, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                Haz::deserialize(serde::de::value::MapAccessDeserializer::new(map))
                    .map(Acciones::Una)
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Acciones, A::Error>
            where
                A: serde::de::SeqAccess<'de>,
            {
                let mut lista = Vec::new();
                while let Some(haz) = seq.next_element::<Haz>()? {
                    lista.push(haz);
                }
                Ok(Acciones::Varias(lista))
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "when", rename_all = "snake_case")]
pub enum Disparador {
    #[serde(rename = "always")]
    Siempre,
    #[serde(rename = "sees_player")]
    VeJugador,
    #[serde(rename = "sees_enemy")]
    VeEnemigo,
    #[serde(rename = "sees")]
    Ve {
        #[serde(rename = "target")]
        blanco: Blanco,
        #[serde(default, rename = "radius")]
        radio: Option<u32>,
    },
    #[serde(rename = "at")]
    En { x: i32, y: i32 },
    #[serde(rename = "low_hp")]
    HpBajo { pct: u8 },
    #[serde(rename = "full")]
    Lleno,
    #[serde(rename = "takes_damage")]
    RecibeDaño,
    #[serde(rename = "takes_effect")]
    RecibeEfecto {
        #[serde(rename = "effect")]
        efecto: String,
    },
    #[serde(rename = "hears")]
    Percibe {
        #[serde(default, rename = "stimulus")]
        estimulo: Option<String>,
    },
    #[serde(rename = "dies")]
    Muere,
    #[serde(rename = "kills")]
    Mata,
}

impl Disparador {
    pub fn es_suceso(&self) -> bool {
        matches!(
            self,
            Disparador::RecibeDaño
                | Disparador::RecibeEfecto { .. }
                | Disparador::Percibe { .. }
                | Disparador::Muere
                | Disparador::Mata
        )
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origen {
    #[serde(rename = "player")]
    Jugador,
    Mob(String),
    #[serde(rename = "faction")]
    Bando(String),
    #[serde(rename = "own")]
    Propia,
    #[serde(rename = "other")]
    Ajena,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Haz {
    #[serde(rename = "attack")]
    Atacar,
    #[serde(rename = "follow")]
    Seguir {
        #[serde(rename = "target")]
        blanco: Blanco,
    },
    #[serde(rename = "relocate")]
    Reubicar {
        #[serde(rename = "target")]
        blanco: Blanco,
    },
    #[serde(rename = "heal")]
    Curar {
        #[serde(rename = "target")]
        blanco: Blanco,
        #[serde(rename = "amount")]
        cantidad: u32,
    },
    #[serde(rename = "morph")]
    Convertirse {
        mob: String,
        /// Ruta de la forma nueva. La ruta se declara donde nace la entidad:
        /// aquí, en `spawn_entity` o en el placement (`entities[]`).
        #[serde(default)]
        ruta: Option<RutaSpec>,
    },
    /// Escribe un contador propio del mob (el actor es el dueño). No
    /// consume el turno: cede como un noop, para que otra reacción pueda
    /// actuar.
    #[serde(rename = "set_var")]
    SetVar { var: String, value: i32 },
    /// Suma a un contador propio del mob (el actor es el dueño). Cede como
    /// un noop.
    #[serde(rename = "add_var")]
    AddVar { var: String, value: i32 },
    #[serde(rename = "go_to")]
    IrA {
        #[serde(default)]
        x: Option<i32>,
        #[serde(default)]
        y: Option<i32>,
        /// `at` admite la forma ancla: `{"at": {"marker": "A"}}` (o un
        /// par [x, y] inline). Celda literal sigue valiendo con x/y.
        #[serde(default)]
        at: Option<crate::events::Lugar>,
    },
    /// Desmontar el peleo: apaga aggroed/bando_agresor/alerta del actor.
    /// Sin blanco y sin coste de turno: sigue siendo una reacción más
    /// dentro de la tabla.
    #[serde(rename = "calmar")]
    Calmar,
    #[serde(rename = "unload")]
    Descargar {
        a: String,
    },
    #[serde(rename = "load")]
    Cargar {
        de: String,
    },
    #[serde(rename = "reclaim")]
    Reclamar {
        de: String,
    },
    #[serde(rename = "signal")]
    Senalar {
        #[serde(rename = "flag")]
        senal: String,
    },
    #[serde(rename = "consume")]
    Consumir {
        #[serde(default)]
        consume: std::collections::HashMap<String, u32>,
        #[serde(default)]
        produce: std::collections::HashMap<String, u32>,
        #[serde(default)]
        de: Option<String>,
        #[serde(default)]
        a: Option<String>,
    },
    #[serde(rename = "withdraw")]
    Alejarse {
        /// A quién huye; omitido o ausente = el hostil más cercano
        /// (lo que antes era `flee`).
        #[serde(default, rename = "target")]
        blanco: Option<Blanco>,
        #[serde(default, rename = "until")]
        hasta: Option<u32>,
        #[serde(default, rename = "duration")]
        durante: Option<u32>,
        #[serde(default, rename = "radius")]
        radio: Option<u32>,
    },
    /// El pulso radial del verbo `afect_area`: centrado en el actor más el
    /// offset opcional (`dx`/`dy`), sin línea de vista. Es el mismo verbo
    /// que dispara un trigger (`common.schema.json`), con el actor como
    /// origen; el que lo ejecuta queda fuera del daño.
    #[serde(rename = "affect_area")]
    AfectarZona {
        #[serde(rename = "radius")]
        radio: u32,
        #[serde(default, rename = "effects")]
        efectos: Vec<EfectoZona>,
        #[serde(default)]
        dx: i32,
        #[serde(default)]
        dy: i32,
    },
    /// Crea ítems en la bolsa del mob o en el contenedor `a`: el mismo
    /// verbo que dispara un trigger (`GiveItem`), con el mob como actor.
    /// `a` ausente = al propio mob.
    #[serde(rename = "give_item")]
    DarItem {
        item: String,
        #[serde(default)]
        count: u32,
        #[serde(default)]
        a: Option<String>,
    },
}

impl Haz {
    /// Sustituye las zonas de la ruta del morph por los rects del mapa. El
    /// resto de verbos no declara `Area` (sus alcances son números).
    pub fn resolver_area(
        &mut self,
        zonas: &std::collections::HashMap<String, [i32; 4]>,
    ) -> anyhow::Result<()> {
        if let Haz::Convertirse {
            ruta: Some(ruta), ..
        } = self
        {
            ruta.resolver_area(zonas)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blanco {
    #[serde(rename = "player")]
    Jugador,
    Mob(String),
    #[serde(rename = "faction")]
    Bando(String),
    Item(String),
    Tile(char),
    /// El mob que evalúa la condición o ejecuta la acción: "yo". Una
    /// reacción mide distancia desde cualquier ancla hasta sí mismo (la
    /// correa) sin depender de azar del censo (LEASH-HARDCODEADO).
    #[serde(rename = "self")]
    Propio,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropSpec {
    pub item: String,
    #[serde(default = "default_chance")]
    pub chance: u8,
    #[serde(default)]
    pub count: Count,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Count {
    Fixed(u32),
    Range { min: u32, max: u32 },
}

impl Count {
    pub fn resolver(&self, dado: u64) -> u32 {
        match self {
            Count::Fixed(n) => (*n).max(1),
            Count::Range { min, max } => {
                let (min, max) = ((*min).max(1), (*max).max(1));
                if max <= min {
                    min
                } else {
                    min + (dado % ((max - min + 1) as u64)) as u32
                }
            }
        }
    }
}

impl Default for Count {
    fn default() -> Self {
        Count::Fixed(1)
    }
}

fn default_chance() -> u8 {
    100
}

fn default_symbol() -> char {
    'm'
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Actitud {
    #[default]
    Neutral,
    #[serde(rename = "hostile")]
    Hostil,
    #[serde(rename = "peaceful")]
    Pacifico,
}

pub type Bandos = HashMap<String, HashMap<String, Actitud>>;

pub fn default_aggro_radius() -> u32 {
    5
}

fn default_velocidad() -> u32 {
    3
}

fn default_pasos() -> u32 {
    1
}


/// Orden inicial del actor: lo que hace al nacer, antes de que el
/// jugador o el director opinen. Es datos; el adaptador la interpreta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "orden", rename_all = "snake_case")]
pub enum Orden {
    Quieto,
    IrA { x: i32, y: i32 },
    Seguir { blanco: Blanco },
}
