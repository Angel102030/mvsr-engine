//! Catálogo de tiles de MVS-R. El binario guarda IDs y flags; estas defs
//! viven en el manifiesto y dan semántica estable al ID. No hay símbolos
//! ni ficción de cliente.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use vocabulario::events::Condition;

use crate::item::{Modificador, Op, Stat};

/// La casilla vive en `vocabulario` (D7 purga M106): una sola
/// gramática para ambos motores; el runtime del reloj siembra sus
/// contadores convirtiendo el `VarDef` compartido a su forma i64.
pub use vocabulario::casilla::{CasillaAlCero, CasillaDef};

/// Modificadores realtime que el tile aplica al cuerpo que lo ocupa
/// (M87.2). Son multiplicadores en 1/1024: 1024 = neutro. No hay coste
/// de paso ni pesos de A*; el efectivo se calcula cada tick y la base
/// declarada del cuerpo no se muta (el save la conserva).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileEfecto {
    #[serde(default = "neutro")]
    pub vel_max: i32,
    #[serde(default = "neutro")]
    pub agilidad: i32,
    #[serde(default = "neutro")]
    pub fric: i32,
    /// Multiplicador de `vel_max` solo para cuerpos `avanza`
    /// (ruedas/casco), en la misma escala 1/1024. Si está declarado
    /// sustituye a `vel_max` para esos cuerpos; los que caminan
    /// siguen con `vel_max`, y el coste de A* también cobra
    /// `vel_max` (la navegación es de los que caminan). Ausente =
    /// los `avanza` usan `vel_max`, como siempre. Con `solo_avanza`
    /// es redundante (el faro lo rechaza y pide declarar el
    /// multiplicador en `vel_max`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vel_max_avanza: Option<i32>,
    /// Solo lo sienten los cuerpos `avanza` (ruedas/casco), no los
    /// que caminan con `Orden::Velocidad`. Ausente = lo siente todo
    /// cuerpo, como siempre.
    #[serde(default, skip_serializing_if = "es_falso")]
    pub solo_avanza: bool,
}

impl TileEfecto {
    /// Todo en 1024 no hace nada: el cargador lo rechaza para que un
    /// `efecto: {}` o un valor mal puesto no pase en silencio.
    pub fn es_neutro(&self) -> bool {
        self.vel_max == 1024
            && self.agilidad == 1024
            && self.fric == 1024
            && self.vel_max_avanza.is_none_or(|valor| valor == 1024)
    }

    /// Compila los tres ejes al vocabulario general de modificadores
    /// (M92.4) para los cuerpos que caminan. Neutro no se compila; el
    /// orden es estable. Es también el juego del que sale el coste de
    /// A* (`vel_max` base).
    pub fn modificadores(&self) -> Vec<Modificador> {
        self.compilar(self.vel_max)
    }

    /// Como `modificadores`, pero para cuerpos `avanza`: el eje
    /// `vel_max` usa `vel_max_avanza` si está declarado y si no, el
    /// `vel_max` base. `agilidad`/`fric` son comunes.
    pub fn modificadores_avanza(&self) -> Vec<Modificador> {
        self.compilar(self.vel_max_avanza.unwrap_or(self.vel_max))
    }

    fn compilar(&self, vel_max: i32) -> Vec<Modificador> {
        let mut mods = Vec::new();
        for (stat, valor) in [
            (Stat::VelMax, vel_max),
            (Stat::Agilidad, self.agilidad),
            (Stat::Fric, self.fric),
        ] {
            if valor != 1024 {
                mods.push(Modificador {
                    stat,
                    op: Op::Mult,
                    valor,
                });
            }
        }
        mods
    }
}

fn neutro() -> i32 {
    1024
}

fn es_falso(valor: &bool) -> bool {
    !*valor
}

/// Acción de una oferta de celda (M87.3): el objetivo es la celda que
/// la publicó, así que el contenido no escribe `x`/`y` ni `si_tile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AccionOferta {
    VarCelda {
        var: String,
        #[serde(default)]
        set: Option<i64>,
        #[serde(default)]
        add: Option<i64>,
        /// Capa de la pila (M89); ausente = cima.
        #[serde(default)]
        entrada: Option<u16>,
    },
    SetTile {
        tile: String,
        /// Capa de la pila (M89); ausente = cima.
        #[serde(default)]
        entrada: Option<u16>,
    },
}

/// Oferta declarada por un tile (M87.3). Se publica al apuntar una
/// celda al alcance: `requiere` es el requisito (herramienta/estado),
/// `consume` el coste de bolsa y `acciones` operan sobre esa celda.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfertaCeldaDef {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub requiere: Option<Condition>,
    #[serde(default)]
    pub consume: BTreeMap<String, u32>,
    /// Una sola acción: el cobro y el efecto son atómicos por contrato.
    /// Componer más cosas es trabajo de la primitiva (p. ej. `al_cero`).
    pub accion: AccionOferta,
}

/// Def mínima de un tile. El ID numérico lo asigna el compilador por
/// orden del nombre en el manifiesto; no se duplica dentro de la def.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileDef {
    /// Nombre canónico declarado como clave de `tiles`; no se escribe en
    /// la def JSON, pero permite resolver acciones sin adivinar el ID.
    #[serde(skip)]
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    /// La celda bloquea movimiento/colisión. El compilador lo materializa
    /// como `formato_mapa::FLAG_SOLIDO` en el plano de flags.
    #[serde(default)]
    pub blocks: bool,
    /// Superficie de su capa (M107, modo Z): la celda apoya a un cuerpo
    /// en esta capa y **cierra el borde vertical con la inferior**
    /// salvo conector. Es la losa: un solo tile visto desde arriba
    /// (piso) y desde abajo (techo). `superficie && blocks` es error
    /// duro de carga; usarla sin `capas_z` también.
    #[serde(default, skip_serializing_if = "es_falso")]
    pub superficie: bool,
    /// Conector de capa (M107, modo Z): abre el borde vertical entre
    /// esta capa y la adyacente. Concepto general del motor; que el
    /// contenido lo nombre escalera, hueco o rampa es ficción suya.
    /// Usarlo sin `capas_z` es error duro de carga.
    #[serde(default, skip_serializing_if = "es_falso")]
    pub conecta_capa: bool,
    /// Dominios de paso (M88). Si están, la celda solo pasa a los cuerpos
    /// que comparten alguno; ausente = usa `blocks` (legacy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dominios: Option<Vec<String>>,
    /// Dominios de vista (M88.2). Ausente = hereda `dominios`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vista: Option<Vec<String>>,
    /// Coste de vista de la celda (visión atenuada): puntos que una
    /// línea de visión paga al cruzarla. `None` = sin coste (solo
    /// manda `ve`, como siempre); `Some(0)` = cristal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub costo_vista: Option<i32>,
    /// Resistencias por canal de daño (M90 C2): porcentaje entero,
    /// 100 = neutro, 0 = inmune; canal no declarado cae a `default`
    /// si existe, y si no, a neutro.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub resistencias: HashMap<String, i32>,
    /// Máscara de paso resuelta del registro (M88); `None` = legacy/blocks.
    #[serde(skip)]
    pub pasa: Option<u64>,
    /// Máscara de vista resuelta (M88.2); `None` = legacy/hereda.
    #[serde(skip)]
    pub ve: Option<u64>,
    #[serde(default)]
    pub casilla: Option<CasillaDef>,
    /// Modificador realtime que se aplica al cuerpo parado sobre la
    /// celda al inicio del tick. Ausente = neutro; `null` es rechazo
    /// duro (el schema solo admite objeto u omisión).
    #[serde(default, deserialize_with = "efecto_sin_null")]
    pub efecto: Option<TileEfecto>,
    /// El `efecto` compilado a `Modificador` (M92.4): el mismo camino que
    /// los ítems equipados. `serde(skip)`; lo llena el faro al cargar.
    /// Es el juego de los cuerpos que caminan (y del coste de A*).
    #[serde(skip)]
    pub(crate) efecto_mods: Vec<Modificador>,
    /// El mismo `efecto` compilado para cuerpos `avanza`
    /// (`TileEfecto::modificadores_avanza`): difiere de `efecto_mods`
    /// solo en el eje `vel_max` cuando el tile declara
    /// `vel_max_avanza`. `serde(skip)`; lo llena el faro.
    #[serde(skip)]
    pub(crate) efecto_mods_avanza: Vec<Modificador>,
    /// Ofertas que el tile publica cuando el avatar apunta su celda al
    /// alcance (M87.3). Vacío = la celda no ofrece nada.
    #[serde(default)]
    pub ofertas: Vec<OfertaCeldaDef>,
    /// Sprite de presentación del tile (ruta relativa al manifiesto);
    /// el driver lo pinta por celda y cae al color/glifo si falta.
    /// Es metadato de presentación: el motor no lo interpreta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gfx: Option<String>,
    /// Sprites de transición por clase vecina (autotiling del
    /// driver): `vecino -> ruta`. Metadato de presentación, igual
    /// que `gfx`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gfx_trans: Option<std::collections::HashMap<String, String>>,
}

fn efecto_sin_null<'de, D>(deserializer: D) -> Result<Option<TileEfecto>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let efecto = Option::<TileEfecto>::deserialize(deserializer)?;
    if efecto.is_none() {
        return Err(serde::de::Error::custom(
            "efecto: null no es válido; omite el campo",
        ));
    }
    Ok(efecto)
}

/// Catálogo por ID, ordenado para iteración determinista.
pub type TileCatalog = BTreeMap<u16, TileDef>;
