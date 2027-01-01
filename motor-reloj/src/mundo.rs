use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};

/// Hasher rápido para mapas locales calientes del tick (los `HashMap`
/// públicos siguen con el hasher estándar para no romper la API).
#[derive(Default)]
struct FastHasher(u64);

impl FastHasher {
    #[inline]
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x517cc1b727220a95);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            self.add(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let rem = chunks.remainder();
        if !rem.is_empty() {
            let mut buf = [0u8; 8];
            buf[..rem.len()].copy_from_slice(rem);
            self.add(u64::from_le_bytes(buf));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) { self.add(i as u64); }
    #[inline]
    fn write_u16(&mut self, i: u16) { self.add(i as u64); }
    #[inline]
    fn write_u32(&mut self, i: u32) { self.add(i as u64); }
    #[inline]
    fn write_u64(&mut self, i: u64) { self.add(i); }
    #[inline]
    fn write_usize(&mut self, i: usize) { self.add(i as u64); }
    #[inline]
    fn write_i8(&mut self, i: i8) { self.add(i as i64 as u64); }
    #[inline]
    fn write_i16(&mut self, i: i16) { self.add(i as i64 as u64); }
    #[inline]
    fn write_i32(&mut self, i: i32) { self.add(i as i64 as u64); }
    #[inline]
    fn write_i64(&mut self, i: i64) { self.add(i as u64); }
    #[inline]
    fn write_isize(&mut self, i: isize) { self.add(i as i64 as u64); }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;
type FastSet<T> = HashSet<T, BuildHasherDefault<FastHasher>>;

use crate::item::{EfectoUso, ItemDef, Modificador, Op, Stat, UsoDef};
use crate::rng::Rng;
use serde::{Deserialize, Serialize};
use crate::vocabulario::events::{Condition, Evento};

use crate::mapa::Mapa;
use crate::pos::Pos;
use crate::rumbo;
use crate::tile::TileCatalog;

mod navegacion;
mod percepcion;
mod combate;
mod interaccion;
mod paso;
use navegacion::*;
use percepcion::*;
use combate::*;
use interaccion::*;

/// Identificador estable dentro del mundo; nunca un índice (los índices
/// mueren en `swap_remove` y viajes).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Id(pub u32);

/// Tipo de entrega de un ataque: instantáneo (rayo/contacto) o
/// proyectil (cuerpo viajero). `contacto` no es un tipo: es instantáneo
/// con alcance de una celda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoAtaque {
    #[default]
    Instantaneo,
    Proyectil,
}

/// Centro de un área instantánea: el objetivo impactado o el
/// cuerpo que golpea (cleave/nova). Se exige explícito cuando hay área.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CentroArea {
    #[default]
    Objetivo,
    Cuerpo,
}

/// Política única de blanco sobre el mapa `equipos` del mundo. Gobierna
/// ataque, área, proyectil, catálogo `Atacar`, selector automático y
/// designación manual. El dueño del golpe/área queda siempre inmune
/// aparte, igual que un cuerpo `sin_blanco` o un pasajero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoliticaBlanco {
    /// Solo cuerpos de otro equipo (o sin bando, que no tienen equipo).
    #[default]
    Hostiles,
    /// Solo cuerpos del mismo equipo (`equipos` o mismo bando).
    Aliados,
    /// Cualquier cuerpo salvo el propio dueño/tirador.
    Todos,
}

fn es_politica_hostiles(politica: &PoliticaBlanco) -> bool {
    *politica == PoliticaBlanco::Hostiles
}

/// Motivo por el que el blanco designado no sirve para una torreta
/// concreta. `token()` es el código estable que publica `propio`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoDesignacion {
    SinObjetivo,
    FueraDeAlcance,
    FueraDeArco,
    SinVision,
    MismoBando,
    FueraDeDominio,
    SinArmas,
}

impl MotivoDesignacion {
    /// Precedencia publicada cuando ninguna torreta admite el blanco
    /// Menor gana. El orden es contrato de `propio.designacion`.
    pub(crate) fn precedencia(self) -> u8 {
        match self {
            Self::SinArmas => 0,
            Self::SinObjetivo => 1,
            Self::FueraDeAlcance => 2,
            Self::FueraDeArco => 3,
            Self::SinVision => 4,
            Self::MismoBando => 5,
            Self::FueraDeDominio => 6,
        }
    }

    pub fn token(self) -> &'static str {
        match self {
            Self::SinObjetivo => "sin_objetivo",
            Self::FueraDeAlcance => "fuera_de_alcance",
            Self::FueraDeArco => "fuera_de_arco",
            Self::SinVision => "sin_vision",
            Self::MismoBando => "mismo_bando",
            Self::FueraDeDominio => "fuera_de_dominio",
            Self::SinArmas => "sin_armas",
        }
    }
}

/// Ataque declarado por una torreta. El instantáneo trae su daño
/// y colisión; el proyectil los hereda de la `ProyectilDef` que
/// referencia (`datos`). El `id` es presentación/oferta, no un verbo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtaqueDef {
    pub id: String,
    pub tipo: TipoAtaque,
    /// Alcance de la oferta y del disparo (unidades 1024).
    pub alcance: i32,
    /// Ticks entre disparos (cooldown compartido manual/auto).
    pub cadencia: u32,
    /// Daño del instantáneo; el proyectil usa el de su def.
    #[serde(default)]
    pub danio: i32,
    /// Tipo del daño; ausente = sin tipo (neutro). Nombre libre
    /// del contenido; el motor no lleva registro cerrado de tipos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canal: Option<String>,
    /// Colisión del instantáneo; el proyectil usa la de su def.
    #[serde(default)]
    pub colision: Colision,
    /// Id de la plantilla de proyectil; obligatorio si `tipo` es proyectil.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proyectil: Option<String>,
    /// Área instantánea al impactar; solo para `instantaneo`.
    /// El proyectil lleva la suya en `ProyectilDef.al_expirar`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<ImpactoArea>,
    /// Centro del área instantánea; obligatorio si `area` (el faro lo
    /// exige, no hay default silencioso).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centro: Option<CentroArea>,
    /// Curva de carga del arma: mantener `Cargar` sube `carga`;
    /// soltar dispara con el daño escalado y la oferta se gatea por
    /// `minimo`. Sin `carga`, el ataque se comporta como antes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carga: Option<CargaDef>,
    /// Dominios que este ataque puede dañar: máscara compilada
    /// por el faro desde los nombres declarados en el manifiesto
    /// (`dominios_ataque`); el runtime solo lleva bits. El blanco es
    /// elegible si su propia máscara de dominios intersecta esta.
    /// Ausente = ataca cualquier dominio (histórico).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dominios_ataque: Option<u64>,
    /// Política única de blanco sobre `equipos`: `hostiles` (default,
    /// excluye el mismo equipo), `aliados` (solo mismo equipo, para
    /// apoyo/reparación) o `todos` (cualquiera; el dueño sigue inmune).
    #[serde(default, skip_serializing_if = "es_politica_hostiles")]
    pub politica_blanco: PoliticaBlanco,
    /// Efectos de impacto del golpe instantáneo directo (sin área):
    /// curación, daño en el tiempo... Ausente = sin efectos. En un
    /// ataque de proyectil viajan en la plantilla (`ProyectilDef.efectos`)
    /// y de ahí se copian a la bala al nacer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efectos: Vec<EfectoDef>,
    /// Retroceso al tirador (miliceldas/tick de impulso sumado a su
    /// velocidad al disparar): positivo empuja CONTRA el rumbo (la
    /// patada clasica), negativo A FAVOR (te catapulta hacia la mira).
    /// El faro lo acota a ±2048 (brincos de ≤2 celdas por tick).
    #[serde(default, skip_serializing_if = "es_cero")]
    pub empuje_tirador: i32,
    /// Impulso físico al blanco al impactar (unidades fijas 1024; 0 =
    /// sin empuje). Positivo aleja del origen del golpe; negativo atrae
    /// hacia él sin rebasarlo. Solo en ataques instantáneos directos;
    /// los proyectiles lo declaran en su plantilla y las áreas en su
    /// `ImpactoArea`. El faro lo acota a ±8192.
    #[serde(default, skip_serializing_if = "es_cero")]
    pub empuje_blanco: i32,
    /// Costo de disparo en una var de la entidad (maná y similares):
    /// sin saldo suficiente el disparo no sale; al salir se descuenta.
    /// Ausente = gratis. El faro exige que la var exista en la def.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuesta_var: Option<String>,
    #[serde(default, skip_serializing_if = "es_cero")]
    pub cuesta_cantidad: i32,
    /// Ítem que este ataque consume al disparar (munición): el tirador
    /// debe llevar `cuesta_item_cantidad` en sus bolsas; el faro exige
    /// que el ítem exista en `items`. Ausente = sin costo en ítem.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuesta_item: Option<String>,
    #[serde(default, skip_serializing_if = "es_cero")]
    pub cuesta_item_cantidad: i32,
    /// Def (spawn o plantilla) que nace junto al tirador al ejecutar
    /// este ataque instantáneo con lock/impacto válido: primer centro
    /// de celda libre en espiral determinista (Chebyshev ≤3) y
    /// alcanzable desde el tirador por pasos ortogonales que la def
    /// puede pisar. Sin sitio no nace (la cadencia ya se cobró).
    /// Ausente = no engendra.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engendra: Option<String>,
    /// Con `engendra`, permite adquirir y retener el blanco sin línea
    /// de vista (asedio tras puerta cerrada). Es una bandera explícita:
    /// no se infiere de `danio: 0` ni de la ausencia de área/efectos.
    /// El faro exige que solo se declare junto a `engendra`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sin_los: bool,
}

impl AtaqueDef {
    /// ¿El ataque tiene el bypass explícito de línea de vista? Requiere
    /// `engendra` para no activarse por datos viejos o manipulados.
    pub fn sin_los_efectivo(&self) -> bool {
        self.engendra.is_some() && self.sin_los
    }
}

fn es_cero(v: &i32) -> bool {
    *v == 0
}

/// Curva de carga declarada por el ataque: `ticks_lleno` ticks
/// para llegar a 1024, `minimo` para que `Atacar` sea ejecutable y
/// `danio_max` para escalar el daño al soltar. La fórmula vive en
/// `AtaqueDef::danio_con_carga`; el motor no conoce armas concretas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CargaDef {
    /// Ticks con `Cargar activo` para llegar a 1024 (>= 1).
    pub ticks_lleno: u32,
    /// Carga mínima para disparar (0..=1024); default 0.
    #[serde(default)]
    pub minimo: i32,
    /// Daño máximo al 100% de carga; ausente = la carga solo gatea.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub danio_max: Option<i32>,
}

impl AtaqueDef {
    /// Daño/colisión de contacto: el instantáneo los declara; el
    /// proyectil los hereda de su plantilla. Sin plantilla,
    /// `(0, Ninguna)`.
    pub fn datos(&self, mundo: &Mundo) -> (i32, Colision) {
        match self.tipo {
            TipoAtaque::Instantaneo => (self.danio, self.colision),
            TipoAtaque::Proyectil => self
                .proyectil
                .as_ref()
                .and_then(|id| mundo.plantillas_proy().iter().find(|p| &p.id == id))
                .map(|p| (p.danio, p.colision))
                .unwrap_or((0, Colision::Ninguna)),
        }
    }

    /// Daño que la oferta promete: el de contacto si la colisión lo
    /// permite, el del área instantánea o el del área al
    /// expirar. Un portador `ninguna` con área sí daña, aunque
    /// no por contacto.
    pub fn danio_efectivo(&self, mundo: &Mundo) -> i32 {
        let (danio, colision) = self.datos(mundo);
        let contacto = if colision == Colision::Ninguna {
            0
        } else {
            danio
        };
        contacto
            .max(self.area_instantanea().map_or(0, |area| area.danio))
            .max(self.area(mundo).map_or(0, |area| area.danio))
    }

    /// Daño que el arma puede llegar a hacer con la carga llena:
    /// base o `danio_max`, lo que sea mayor. El utility puntúa esto, no
    /// solo el daño base.
    pub fn danio_potencial(&self, mundo: &Mundo) -> i32 {
        self.danio_efectivo(mundo).max(
            self.carga
                .as_ref()
                .and_then(|carga| carga.danio_max)
                .unwrap_or(0),
        )
    }

    /// ¿El ataque puede cambiar algo? Además del daño a cuerpos, el
    /// canal de celdas cuenta aunque `danio` de cuerpos sea 0: un
    /// área de solo celdas sigue siendo una oferta útil. Los efectos
    /// de impacto directo de la plantilla del proyectil también cuentan
    /// (apoyo con curación/DoT sin daño de contacto).
    pub fn dana_algo(&self, mundo: &Mundo) -> bool {
        self.engendra.is_some()
            || self.danio_potencial(mundo) > 0
            || !self.efectos_impacto(mundo).is_empty()
            || self
                .area_instantanea()
                .is_some_and(|area| area.celdas.is_some() || !area.efectos.is_empty())
            || self
                .area(mundo)
                .is_some_and(|area| area.celdas.is_some() || !area.efectos.is_empty())
    }

    /// Carga mínima para ejecutar la oferta; 0 sin curva.
    pub fn carga_minima(&self) -> i32 {
        self.carga
            .as_ref()
            .map_or(0, |carga| carga.minimo.clamp(0, 1024))
    }

    /// Daño con la carga actual: `base + (danio_max - base) * carga /
    /// 1024`. Una sola fórmula para instantáneo y proyectil; sin
    /// `danio_max`, la carga solo gatea.
    pub fn danio_con_carga(&self, carga: i32, base: i32) -> i32 {
        let Some(carga_def) = &self.carga else {
            return base;
        };
        let Some(max) = carga_def.danio_max else {
            return base;
        };
        let carga = carga.clamp(0, 1024) as i64;
        base + ((max - base) as i64 * carga / 1024) as i32
    }

    /// Área instantánea del ataque, separada del `al_expirar`
    /// del proyectil.
    pub fn area_instantanea(&self) -> Option<ImpactoArea> {
        if self.tipo != TipoAtaque::Instantaneo {
            return None;
        }
        self.area.clone()
    }

    /// ¿Este ataque admite a un cuerpo del `bando_objetivo` como blanco
    /// según la política y el mapa de equipos del mundo? El mundo es la
    /// única fuente de la relación de equipo.
    pub fn admite_bando(
        &self,
        mundo: &Mundo,
        bando_origen: Option<&str>,
        bando_objetivo: Option<&str>,
    ) -> bool {
        mundo.admite_bando_ataque(self.politica_blanco, bando_origen, bando_objetivo)
    }

    /// Área al expirar, si el proyectil la declara.
    pub fn area(&self, mundo: &Mundo) -> Option<ImpactoArea> {
        if self.tipo != TipoAtaque::Proyectil {
            return None;
        }
        self.proyectil
            .as_ref()
            .and_then(|id| mundo.plantillas_proy().iter().find(|p| &p.id == id))
            .and_then(|p| p.al_expirar.clone())
    }

    /// Efectos que el ataque aplica al impacto directo: los propios si
    /// es instantáneo; los de su plantilla de proyectil si es proyectil.
    pub fn efectos_impacto<'a>(&'a self, mundo: &'a Mundo) -> Vec<&'a EfectoDef> {
        match self.tipo {
            TipoAtaque::Instantaneo => self.efectos.iter().collect(),
            TipoAtaque::Proyectil => self
                .proyectil
                .as_ref()
                .and_then(|id| mundo.plantillas_proy().iter().find(|p| &p.id == id))
                .map(|p| p.efectos.iter().collect())
                .unwrap_or_default(),
        }
    }

    /// Efectos de área del ataque (área instantánea o `al_expirar`).
    pub fn efectos_area<'a>(&'a self, mundo: &'a Mundo) -> Vec<&'a EfectoDef> {
        let mut efectos = Vec::new();
        if self.tipo == TipoAtaque::Instantaneo {
            if let Some(area) = &self.area {
                efectos.extend(area.efectos.iter());
            }
        } else {
            if let Some(plantilla) = self
                .proyectil
                .as_ref()
                .and_then(|id| mundo.plantillas_proy().iter().find(|p| &p.id == id))
                && let Some(area) = &plantilla.al_expirar
            {
                efectos.extend(area.efectos.iter());
            }
        }
        efectos
    }
}

impl Torreta {
    /// Ataque efectivo: el declarado. Sin ataque, el punto no
    /// dispara (el `disparar` legacy se retiró).
    pub fn ataque_efectivo(&self) -> Option<AtaqueDef> {
        self.ataque.clone()
    }
}

/// Origen de una torreta materializada por un ítem equipado:
/// el slot y el ítem que la aportan. `None` en la torreta = torreta
/// base del cuerpo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrigenTorreta {
    pub contenedor: String,
    pub item: String,
}

/// Comportamiento de reposo de una torreta cuando no tiene blanco: sin
/// `descanso` queda quieta en el frente/centro del arco; con `velocidad`
/// gira 360° si la apertura efectiva es completa, o barre de ida y vuelta
/// entre sus bordes si es parcial. `apertura` acota el barrido sin tocar
/// el arco de fuego (nunca lo excede); ausente = hereda el `arco`.
/// `pausa_ticks` solo aplica al barrido parcial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescansoDef {
    /// 1/1024 de vuelta por tick; signo = sentido (negativo invierte).
    pub velocidad: i32,
    #[serde(default, skip_serializing_if = "pausa_es_cero")]
    pub pausa_ticks: u32,
    /// Ancho propio del barrido (2..=1024), centrado en el `arco` de
    /// fuego y sin excederlo; ausente = hereda la apertura del `arco`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apertura: Option<i32>,
}

fn pausa_es_cero(pausa: &u32) -> bool {
    *pausa == 0
}

/// Punto de disparo anclado al cuerpo. La def viene
/// del spawn del contenido; el estado (rumbo del cañón, cooldown)
/// viaja en el save. Sin `torretas` no hay disparo automático — el
/// disparador simple es un punto con `offset: [0, 0]` (una sola forma
/// por concepto; los gemelos alternantes son dos puntos, no un modo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Torreta {
    /// Offset relativo al casco (unidades 1024); rota con el rumbo del cuerpo.
    pub offset: (i32, i32),
    /// Cadencia de rotación del cañón (ángulo/tick); 0 = fijo al casco.
    pub giro: i32,
    /// Sector de fuego relativo al casco `(centro, apertura)`; gira con
    /// él. `None` = arco completo (360°).
    pub arco: Option<(i32, i32)>,
    /// Distancia de nacimiento sobre el rumbo del cañón (cañón largo);
    /// default 0 = nace en el punto.
    pub canon: i32,
    /// Ataque declarado: instantáneo o proyectil, con su alcance
    /// y cadencia. Sin ataque, el punto no dispara.
    pub ataque: Option<AtaqueDef>,
    /// Selector de objetivo del punto; ausente = el
    /// punto no apunta por sí mismo (disparo manual solamente).
    pub objetivo: Option<Objetivo>,
    /// Facing absoluto del cañón (1/1024 de vuelta). Inicia en el
    /// centro del arco (o en 0 sin arco): el cargador fija el estado
    /// inicial, el motor no lo adivina.
    pub rumbo: i32,
    /// Cooldown restante en ticks; decae cada tick, dispare o no.
    pub cooldown: u32,
    /// Carga acumulada 0..=1024; persiste en el save y vuelve a
    /// 0 al disparar. Solo tiene sentido si el ataque declara `carga`.
    pub carga: i32,
    /// Intención transitoria del tick: el driver manda `Cargar`; sin
    /// la orden, vuelve a false. No viaja en el save.
    pub cargando: bool,
    /// Lock vigente del punto sobre su víctima (`None` si no hay o no
    /// toca disparar); viaja en el save para que una recarga no olvide
    /// la presa. Lo fija el selector automático o, si hay designación
    /// del actor, el blanco designado (validado cada tick).
    pub lock: Option<Id>,
    /// Guarda de contenido: si no se cumple, el punto apunta pero
    /// no dispara y la agencia no publica `Atacar`. Mismo vocabulario
    /// `var`/`all`/`any`/`not` que `cron`/`fin` (solo vars globales).
    /// `None` = siempre.
    pub cuando: Option<Condition>,
    /// Fuego automático encendido; default true (compat). El
    /// manual sigue disponible con el auto apagado.
    pub auto: bool,
    /// Apuntado predictivo opt-in: con `true` en un ataque de proyectil
    /// usa la cuadrática entera de intercepto descontando `canon` del
    /// recorrido de vuelo y cae a la posición actual del blanco si no
    /// hay solución; `false` conserva la predicción lineal histórica.
    /// Asume velocidad constante (sin `acel`, `fric` ni
    /// `hereda_velocidad`); las torretas emitidas desde ítems equipados
    /// usan `false` por ahora. Default `false`.
    pub predecir: bool,
    /// `None` = torreta base del cuerpo; `Some` = la materializó un
    /// ítem equipado y muere con él.
    pub origen: Option<OrigenTorreta>,
    /// Retorno al reposo (contenido por def): ticks seguidos sin lock
    /// válido tras los cuales el cañón vuelve al frente relativo al
    /// casco (`centro` del arco o 0) o entra a `descanso` si lo declara.
    /// `None` = sin retorno: sin lock conserva su ángulo relativo al
    /// casco (o aplica `descanso` si lo declara). El apuntado manual
    /// manda sobre lock, retorno y descanso mientras `manual_ticks` > 0.
    pub retorno: Option<u32>,
    /// Apuntado manual vigente (ángulo absoluto 1/1024): manda sobre
    /// el lock automático y el retorno mientras `manual_ticks` > 0;
    /// en manual la torreta no autoadquiere ni dispara sola.
    pub manual_rumbo: Option<i32>,
    /// Ticks restantes del apuntado manual (incluido el corriente);
    /// 0 = transitorio de un tick ya consumido.
    pub manual_ticks: u32,
    /// Ticks seguidos sin lock válido (cuenta para `retorno`).
    pub ticks_sin_lock: u32,
    /// Comportamiento de descanso; `None` = quieta en el reposo.
    pub descanso: Option<DescansoDef>,
    /// Estado de descanso: 0 = fuera de descanso; ±1 = barrido activo
    /// (en giro 360, signo de `velocidad` como marca de activo).
    pub descanso_dir: i8,
    /// Ticks de pausa restantes en un extremo del barrido.
    pub descanso_pausa: u32,
}

/// Banda de IA por cuerpo: decide cadencia de think
/// del steering. Física siempre corre — la banda nunca pausa muros,
/// proyectiles ni integración. `Dormido` = 0 Hz (inercia).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Banda {
    #[default]
    Dormido,
    Ambiente,
    Activo,
}

/// Dónde vive un cuerpo: libre en el mundo o suspendido dentro de un
/// vehículo (`DentroDe`). El pasajero sigue en el arena con su id,
/// pero fuera de los índices activos (hash espacial, movimiento, IA,
/// torretas, visión y daño) hasta que desembarca.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Ubicacion {
    #[default]
    Libre,
    DentroDe(Id),
}

/// Qué pasa con los pasajeros cuando el vehículo muere (contenido por
/// def): eyectarlos vivos junto al casco o matarlos adentro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransporteAlMorir {
    #[default]
    Eyectar,
    Matar,
}

/// Tope entero de `exposicion_pasajeros` (porcentaje del daño entrante
/// que un vehículo replica a sus pasajeros).
pub const EXPOSICION_PASAJEROS_MAX: u8 = 100;

/// Tope entero de cada cara de `blindaje_direccional` (porcentaje del
/// daño entrante que se conserva al golpear esa cara).
pub const BLINDAJE_DIRECCIONAL_MAX: u16 = 500;

/// Cara del cuerpo golpeada, derivada del rumbo del defensor y de la
/// dirección de procedencia del daño.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaraImpacto {
    Frente,
    Costado,
    Espalda,
}

fn es_cien_por_defecto(valor: &u16) -> bool {
    *valor == 100
}

/// Multiplicadores enteros (en porcentaje, 100 = neutro) de las tres
/// zonas fijas de blindaje respecto al rumbo del cuerpo. Cada cara se
/// valida en 0..=500 en el manifiesto; un golpe sin dirección o contra
/// un cuerpo sin rumbo no aplica modificador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BlindajeDireccional {
    #[serde(skip_serializing_if = "es_cien_por_defecto")]
    pub frente: u16,
    #[serde(skip_serializing_if = "es_cien_por_defecto")]
    pub costado: u16,
    #[serde(skip_serializing_if = "es_cien_por_defecto")]
    pub espalda: u16,
}

impl Default for BlindajeDireccional {
    fn default() -> Self {
        Self {
            frente: 100,
            costado: 100,
            espalda: 100,
        }
    }
}

impl BlindajeDireccional {
    /// `true` cuando las tres caras son neutras (100%).
    pub const fn es_por_defecto(&self) -> bool {
        self.frente == 100 && self.costado == 100 && self.espalda == 100
    }

    /// Recorta cada cara al rango válido del motor.
    pub const fn acotado(self) -> Self {
        Self {
            frente: if self.frente > BLINDAJE_DIRECCIONAL_MAX {
                BLINDAJE_DIRECCIONAL_MAX
            } else {
                self.frente
            },
            costado: if self.costado > BLINDAJE_DIRECCIONAL_MAX {
                BLINDAJE_DIRECCIONAL_MAX
            } else {
                self.costado
            },
            espalda: if self.espalda > BLINDAJE_DIRECCIONAL_MAX {
                BLINDAJE_DIRECCIONAL_MAX
            } else {
                self.espalda
            },
        }
    }

    /// Porcentaje del daño que sobrevive al golpear `cara` (un golpe sin
    /// dirección conserva el 100%).
    pub const fn multiplicador(self, cara: Option<CaraImpacto>) -> u16 {
        match cara {
            Some(CaraImpacto::Frente) => self.frente,
            Some(CaraImpacto::Costado) => self.costado,
            Some(CaraImpacto::Espalda) => self.espalda,
            None => 100,
        }
    }
}

impl Banda {
    pub fn token(self) -> &'static str {
        match self {
            Self::Dormido => "dormido",
            Self::Ambiente => "ambiente",
            Self::Activo => "activo",
        }
    }
}

/// El bloque `bandas` del manifiesto: promoción por
/// distancia al ancla viva más cercana, con doble histéresis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandasConfig {
    /// Think cada N ticks (Ambiente); ≥ 1.
    pub ambiente: u32,
    /// Think cada N ticks (Activo); ≥ 1.
    pub activo: u32,
    /// Distancia al ancla para subir a Ambiente (unidades 1024).
    pub rango_ambiente: i64,
    /// Distancia al ancla para subir a Activo; menor que el anterior.
    pub rango_activo: i64,
    /// Margen de degradación; evita el flapping.
    pub histeresis: i64,
    /// Anclas: nombres de spawn/def, o etiquetas `#tag`.
    pub anclas: Vec<String>,
}

/// Anti-atasco de navegación: ticks consecutivos sin acercarse al
/// destino antes de iniciar un desvío perpendicular.
const ATASCO_TICKS_SIN_PROGRESO: u32 = 50;
/// Mejora mínima de distancia al destino (unidades 1024) que cuenta
/// como progreso: 1/8 de celda.
const ATASCO_UMBRAL_PROGRESO: i64 = 128;
/// Duración en ticks del desvío perpendicular.
const ATASCO_TICKS_DESVIO: u32 = 25;
/// Distancia mínima al destino (unidades 1024) para aplicar el
/// anti-atasco: con destino cercano el cuerpo puede estar atacando
/// parado o corrigiendo la última celda.
const ATASCO_DISTANCIA_MINIMA: i64 = 1536;
/// Divisor de la componente frontal al desviar: conserva un tercio
/// de avance hacia el destino junto a la perpendicular.
const ATASCO_DIVISOR_AVANCE: i64 = 3;

/// Estado runtime explícito del anti-atasco de navegación. No viaja
/// en el save: al cargar arranca en [`Atasco::default`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Atasco {
    /// Últimas coordenadas seguidas del destino; un salto mayor que
    /// `ATASCO_UMBRAL_PROGRESO` reinicia el progreso y el desvío en
    /// curso, mientras que un blanco móvil que se desplaza poco solo
    /// actualiza el seguimiento.
    pub destino: Option<(i32, i32)>,
    /// Distancia al destino (unidades 1024) en el último progreso
    /// observado; `None` = sin ancla todavía.
    pub distancia_ancla: Option<i64>,
    /// Ticks seguidos sin acercarse al menos `ATASCO_UMBRAL_PROGRESO`.
    pub ticks_sin_progreso: u32,
    /// Ticks de desvío perpendicular restantes.
    pub desvio_ticks: u32,
    /// Lado del desvío vigente: +1 o -1.
    pub lado: i32,
    /// Desvíos iniciados; alterna el lado con la paridad del id.
    pub intentos: u32,
}

impl Atasco {
    /// Limpia el seguimiento de progreso y el desvío en curso. Los
    /// intentos y el lado se conservan para que la alternancia
    /// determinista continúe tras un destino nuevo.
    pub fn limpiar(&mut self) {
        self.destino = None;
        self.distancia_ancla = None;
        self.ticks_sin_progreso = 0;
        self.desvio_ticks = 0;
    }
}

/// Memoria del agente: el estado que comparten percepción y
/// decisión. Es un solo lugar para las referencias que un comportamiento
/// necesita recordar; los números siguen en `vars`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Memoria {
    /// Objetivo vigente del steering/políticas (antes `perseguir_lock`).
    pub objetivo: Option<Id>,
    /// Último agresor observado (hecho `dano`).
    pub amenaza: Option<Id>,
    /// Lugar de origen del cuerpo (leash/regreso); se fija al nacer.
    pub casa: Option<Pos>,
    /// Intención vigente de la tabla de reacciones.
    pub intencion: Intencion,
    /// Ticks seguidos sin ver al objetivo con LOS pero dentro del radio
    /// (histéresis de retención en `paso_interno`): se resetea al verlo.
    /// No viaja en el save; al cargar arranca en 0.
    pub ticks_sin_ver: u32,
    /// Anti-atasco de navegación: runtime puro, no viaja en el save.
    pub atasco: Atasco,
}

/// Modo de puntería declarado por el cuerpo: multiplicadores en
/// 1/1024 mientras el driver mantiene `Enfocar`; 1024 = neutro (el faro
/// lo rechaza) y 0 = penalización máxima (el clamp de stats deja 1
/// unidad/tick, no inmóvil). Por ahora solo `vel_max`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnfocarDef {
    pub vel_max: i32,
}

impl EnfocarDef {
    /// Todo en 1024 no hace nada: el faro rechaza un `enfocar` neutro.
    pub fn es_neutro(&self) -> bool {
        self.vel_max == 1024
    }
}

/// Una entidad con su definición de cuerpo (def del contenido).
/// El cuerpo no trae cerebro: las órdenes llegan por el borde y el
/// steering (`perseguir`) es una política de datos declarada en la def.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entidad {
    pub id: Id,
    pub pos: Pos,
    pub vel: (i32, i32),
    /// Velocidad máxima en magnitud; 0 = sin límite.
    pub vel_max: i32,
    /// Piso de velocidad sobre el rumbo (combate aéreo); 0 = puede
    /// frenar a cero. Solo aplica a cuerpos `avanza`.
    pub vel_min: i32,
    /// Modo de puntería declarado; `None` = el cuerpo no enfoca.
    pub enfocar: Option<EnfocarDef>,
    /// Intención transitoria del tick: el driver la re-manda; no
    /// viaja en el save.
    pub enfocando: bool,
    /// Corrección de velocidad por tick hacia la deseada, en unidades
    /// 1024 (1024 = corrección instantánea; menos = rumbo suave con
    /// sobrepaso — el jabalí embiste y se pasa de largo). Antes `giro`.
    pub agilidad: i32,
    /// Decaimiento de velocidad por tick, fracción 1024 (0 = sin rozamiento).
    pub fric: i32,
    /// Nombre del objetivo de persecución declarado por la def
    /// (`"ogre"` fijo) o whitelist dinámica (`{ cercano: ... }`); el
    /// estado propio del `cercano` vive en `memoria.objetivo`.
    pub perseguir: Option<Objetivo>,
    /// Memoria del agente: objetivo, amenaza y casa. Reemplaza
    /// al `perseguir_lock` suelto; el `Fijo` no tiene estado (re-resuelve
    /// el nombre) y no escribe el slot.
    pub memoria: Memoria,
    /// Percepción por radio; llena `memoria.objetivo`.
    pub percepcion: Option<Percepcion>,
    /// Tabla de reacciones: la política del agente. Vacía = sin
    /// reacciones (se usa el `perseguir` estático si existe).
    pub reacciones: Vec<Reaccion>,
    /// Utility sobre ofertas; `None` = el agente no puntúa.
    pub utilidad: Option<Utilidad>,
    /// Botín de la muerte; contenido, se rehidrata por `def`.
    pub drops: Vec<Drop>,
    /// Efectos temporales activos (quemado y similares): laten en la
    /// fase 0 del paso y expiran por ticks. No viajan en el save.
    pub efectos: Vec<EfectoActivo>,
    /// Recetas de la estación; contenido, se rehidrata por `def`.
    pub recetas: Vec<RecetaEstacion>,
    /// Obras que puede engendrar; contenido, se rehidrata por
    /// `def` y no viaja en el save.
    pub engendrables: Vec<Engendrable>,
    /// Estado de las vars de la entidad (clave declarada
    /// en el spawn); no hay ningún otro lugar donde exista.
    pub vars: HashMap<String, i64>,
    /// Definiciones (recorte) de las vars declaradas en el spawn.
    pub vars_def: HashMap<String, VarDef>,
    /// Ticks desde la entrada al estado FSM vigente (0 sin FSM);
    /// viaja en el save (v40+) para que un timer no se reinicie al
    /// recargar.
    pub fsm_ticks: u32,
    /// Acumulador de la generación pasiva (v41+): ticks desde el
    /// último abono de stock; viaja en el save.
    pub gen_acum: u32,
    /// Id del spawn-def del que nació la entidad; el
    /// steering/election de `Cercano` exige pertenencia de def, no
    /// nombre único (los engendrados por cron/`Engendrar` son
    /// anónimas para el mapa de nombres pero SÍ comparten def).
    /// `None` = nacida de una versión anterior o sin def registrada;
    /// la elección cae entonces al match por nombre (compatibilidad).
    pub def: Option<String>,
    /// Bando del contenido; `None` = sin equipo.
    pub bando: Option<String>,
    /// Banda de IA vigente. Runtime: se re-deriva por
    /// distancia al ancla cada paso; no viaja en el save.
    pub banda: Banda,
    /// HP del cuerpo. `None` = inmortal.
    pub hp: Option<i32>,
    /// Tope de HP: `None` = sin tope (compat v22). El spawn
    /// sin tope explícito usa su `hp` inicial como tope; `heal`/`curar`
    /// no pasan de aquí.
    pub hp_max: Option<i32>,
    /// Resistencias por tipo, de la def del cuerpo. Contenido
    /// por def: se rehidrata al cargar, no viaja en el save.
    pub resistencias: HashMap<String, i32>,
    /// Multiplicadores por cara respecto al `rumbo` (contenido por def:
    /// se rehidrata al cargar, no viaja en el save).
    pub blindaje_direccional: BlindajeDireccional,
    /// Radio físico en unidades 1024; por defecto 409 (≈0.4 celda).
    pub radio: i32,
    /// Masa para el reparto del empuje por solape (contenido por def,
    /// default 1; se rehidrata al cargar). No viaja en el save.
    pub masa: i32,
    /// Facing actual (6c-1): unidades de 1/1024 de vuelta, 0 = +x,
    /// crece hacia +y. Muerto si `giro` es `None` (cuerpo sin orientación).
    pub rumbo: i32,
    /// Facing deseado; el steering gira `rumbo` hacia él a cadencia
    /// `giro` y lo actualiza con el destino/cobertura vigentes cuando
    /// no hay `Rumbo` manual; `Orden::Rumbo` fija el manual persistente.
    pub rumbo_deseado: i32,
    /// El facing lo fijó `Orden::Rumbo` y manda sobre el destino y la
    /// cobertura de arco hasta nueva orden (`Velocidad` lo libera).
    /// Viaja en el save para que el roundtrip sea bit-exacto.
    pub rumbo_manual: bool,
    /// Desviación máxima casco-vs-avance en 1/1024 de vuelta
    /// (contenido por def, se rehidrata al cargar como `vel_min`):
    /// 0 = sin cono (manda el steering `avanza`/giro); >0 = la
    /// velocidad es libre dentro de ese cono y fuera de él cae por
    /// proyección. Solo aplica a `avanza`.
    pub desviacion_max: i32,
    /// Puede pivotar parado cuando el steering `avanza` lo pide
    /// (contenido por def, default true): se rehidrata al cargar.
    pub giro_en_sitio: bool,
    /// Umbral de velocidad para preferir giro en marcha sobre pivote
    /// (contenido por def; `None` = sin umbral).
    pub vel_giro: Option<i32>,
    /// Curva opt-in `(vel_mag, factor 0..=1024)` que multiplica la
    /// cadencia `giro` según la velocidad actual del casco (contenido
    /// por def, se rehidrata al cargar; vacía = factor 1024).
    pub giro_por_velocidad: Vec<(i32, i32)>,
    /// Ubicación en el mundo: libre o suspendido dentro de un
    /// vehículo (transporte). Viaja en el save.
    pub ubicacion: Ubicacion,
    /// Pasajeros embarcados en orden de abordaje (solo vehículos con
    /// capacidad); viaja en el save.
    pub pasajeros: Vec<Id>,
    /// Volumen que ocupa al embarcar (contenido por def, copia al nacer).
    pub volumen: i32,
    /// Capacidad de volumen del contenedor de transporte (0 = no transporta).
    pub capacidad_volumen: i32,
    /// Radio en que se consuma un embarque pendiente (unidades 1024
    /// desde el centro del vehículo, más ambos radios).
    pub radio_embarque: i32,
    /// Política al morir el vehículo con pasajeros adentro.
    pub transporte_al_morir: TransporteAlMorir,
    /// Fracción entera 0..=100 del daño entrante del vehículo que se
    /// replica a cada pasajero (0 = protegidos ante combate).
    pub exposicion_pasajeros: u8,
    /// Embarque pendiente: vehículo al que persigue esta unidad
    /// hasta entrar en su radio o vencer la vigencia.
    pub embarcando: Option<Id>,
    /// Tick límite del embarque pendiente (0 = sin tope).
    pub embarque_limite: u64,
    /// Última distancia² al vehículo en el embarque pendiente
    /// (detección de no-progreso); runtime, no viaja en el save.
    pub embarque_ultima_dist2: i64,
    /// Ticks seguidos sin acercarse al vehículo (aborta a los 90).
    pub embarque_sin_progreso: u32,
    /// Bits de ejes que el integrador del tick anterior trabó contra el
    /// terreno (1 = x, 2 = y). Viaja en el save (v66) porque el steering
    /// `avanza` del tick siguiente lo consulta: permite soltar un
    /// componente lateral mínimo hacia el waypoint cuando la proyección
    /// sobre el rumbo queda en un eje puro.
    pub bloqueo_ejes: u8,
    /// Cadencia de rotación del facing en unidades de ángulo/tick;
    /// `None` = cuerpo sin orientación (el `rumbo` no existe para él).
    /// Antes este campo se llamaba `giro` y era la agilidad.
    pub giro: Option<i32>,
    /// Solo avanza/retrocede sobre su rumbo (carro, caza); requiere
    /// `giro` y `vel_max > 0` — el faro valida la def. Los deslizantes
    /// usan `Orden::Velocidad`; este cuerpo acelera con `Orden::Avance`.
    pub avanza: bool,
    /// Anclado: el solape lo empuja al otro cuerpo, no a él (base fija
    /// del TD). No frena por otros medios: su velocidad es del contenido.
    pub anclado: bool,
    /// Traspasable: los demás cuerpos lo atraviesan (sin separación,
    /// empuje, ocupación de nacimientos ni bloqueo de navegación).
    /// Contenido por def.
    pub traspasable: bool,
    /// Los proyectiles chocan con el cuerpo (default true); false = lo
    /// atraviesan. Eje independiente de `traspasable`.
    pub colision_proyectiles: bool,
    /// No es elegible como blanco de búsquedas/ataques/designación.
    pub sin_blanco: bool,
    /// No recibe `EfectoDef` (estados temporales); el daño lo decide
    /// `hp`. Eje independiente de `traspasable` y `sin_blanco`.
    pub sin_efectos: bool,
    /// Campo de efecto móvil que emite el cuerpo (contenido por def).
    pub campo: Option<CampoDef>,
    /// Camina el camino declarado en el manifiesto. El
    /// estado por cuerpo es `ruta_indice` (el waypoint vigente).
    pub seguir_ruta: bool,
    /// Máscara de dominios de paso; 0 = legacy. Contenido por def:
    /// se rehidrata al cargar, no viaja en el save.
    pub dominios: u64,
    /// Máscara de dominios de vista; 0 = hereda `dominios`.
    pub vista: u64,
    /// Presupuesto de vista (visión atenuada), de la def del cuerpo.
    /// Contenido por def: se rehidrata al cargar, no viaja en el save.
    pub vista_presupuesto: Option<i32>,
    /// Waypoint vigente del camino declarado (índice en `ruta`; == len = terminado).
    pub ruta_indice: u32,
    /// Camino de una orden `MoverA`: waypoints ya resueltos por
    /// A*; `camino_indice` es el vigente. Vacío = sin orden de movimiento.
    pub camino: Vec<Pos>,
    pub camino_indice: u32,
    /// Puntos de disparo anclados al casco; el estado
    /// de cada punto (rumbo del cañón, cooldown) viaja en el save.
    pub torretas: Vec<Torreta>,
    /// Opt-in de fuego concentrado entre torretas hermanas (contenido
    /// por def; viaja en el save v72): con `true`, las torretas
    /// `cercano` del mismo cuerpo pueden fijar el mismo blanco.
    pub concentrar_fuego: bool,
    /// Blanco manual designado por el actor: manda el apuntado y
    /// el destino de todas las torretas con ataque mientras viva; cada
    /// torreta lo valida por tick. `None` = cada torreta usa su selector
    /// automático. Viaja en save v58.
    pub designacion: Option<Id>,
    /// Bolsas nombradas de la entidad `principal`
    /// es la bolsa por defecto; las demás son contenedores nombrados.
    pub contenedores: HashMap<String, HashMap<String, u32>>,
    /// Config de los contenedores declarados, rehidratada por
    /// `def`; los nombres sin config son contenedores libres legacy.
    pub contenedores_def: HashMap<String, ContenedorDef>,
}

impl Entidad {
    /// Suma del ítem en todos los contenedores: el actor tiene una sola
    /// alacena para requisitos, `usar` y consumo de recetas; la
    /// ubicación física solo importa para equipo/capacidad.
    pub fn tiene_item(&self, item: &str, count: u32) -> bool {
        count == 0
            || self
                .contenedores
                .values()
                .filter_map(|bolsa| bolsa.get(item))
                .fold(0u32, |total, cantidad| total.saturating_add(*cantidad))
                >= count
    }

    /// Nombres de contenedor en orden determinista: `principal` primero,
    /// luego alfabético. Incluye los declarados vacíos (un slot existe
    /// aunque no tenga nada). Dos corridas idénticas consumen del mismo
    /// lado.
    pub fn contenedores_ordenados(&self) -> Vec<String> {
        let mut nombres: Vec<String> = self
            .contenedores
            .keys()
            .chain(self.contenedores_def.keys())
            .cloned()
            .collect();
        nombres.sort_unstable();
        nombres.dedup();
        if let Some(posicion) = nombres.iter().position(|nombre| nombre == "principal") {
            let principal = nombres.remove(posicion);
            nombres.insert(0, principal);
        }
        nombres
    }

    /// Primer contenedor (en orden determinista) con al menos una unidad.
    pub fn contenedor_con_item(&self, item: &str) -> Option<String> {
        self.contenedores_ordenados().into_iter().find(|nombre| {
            self.contenedores
                .get(nombre)
                .and_then(|bolsa| bolsa.get(item))
                .is_some_and(|cantidad| *cantidad > 0)
        })
    }

    /// ¿El contenedor está marcado como equipo?.
    pub fn es_equipo(&self, contenedor: &str) -> bool {
        self.contenedores_def
            .get(contenedor)
            .is_some_and(|def| def.equipo)
    }

    /// Primer contenedor **sin** marca de equipo con una unidad del
    /// ítem: el origen natural de `Equipar`.
    pub fn contenedor_comun_con_item(&self, item: &str) -> Option<String> {
        self.contenedores_ordenados().into_iter().find(|nombre| {
            !self.es_equipo(nombre)
                && self
                    .contenedores
                    .get(nombre)
                    .and_then(|bolsa| bolsa.get(item))
                    .is_some_and(|cantidad| *cantidad > 0)
        })
    }
}

/// Cuándo dispara una regla del cron: cada N ticks o una sola
/// vez en el tick exacto. El tick es del mundo; no hay reloj de pared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadenciaCron {
    Cada(u64),
    Tick(u64),
}

/// Destinatario único de una regla de cron para las acciones que
/// apuntan a una entidad (daño, curación, área y vars propias): el
/// asiento declarado o todos los cuerpos vivos de una def/rol.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DestinatarioCron {
    /// El asiento (`jugador`) del manifiesto; default histórico.
    #[default]
    Asiento,
    /// Todos los cuerpos vivos cuya `def` es este nombre de spawn o
    /// plantilla (sobrevive a muerte y respawn con id nuevo).
    Def(String),
}

/// Una regla del cron del manifiesto. `cuando` se evalúa sobre las vars
/// del inicio del paso; las acciones se aplican en orden de
/// declaración. El runtime no viaja en el save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronEntry {
    pub cadencia: CadenciaCron,
    pub cuando: Option<crate::vocabulario::events::Condition>,
    pub destinatario: DestinatarioCron,
    pub acciones: Vec<CronAccion>,
}

/// Acción compilada del cron. `Dano`/`Curar`/`Area` y las vars de
/// entidad (`SetVarEntidad`/`AddVarAsiento`) apuntan al destinatario
/// de la regla (`DestinatarioCron`); las vars globales van a la
/// pizarra; las de celda y el spawn ya vienen compilados por el faro.
/// `Engendrar` usa el punto exacto en unidades 1024 y el runtime
/// revalida la celda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CronAccion {
    SetVar {
        var: String,
        value: i64,
    },
    AddVar {
        var: String,
        value: i64,
    },
    /// `set_var` con `scope: propio` sobre la var homónima de cada
    /// entidad destinataria (asiento o def/rol).
    SetVarEntidad {
        var: String,
        value: i64,
    },
    /// Como `AddVar` pero sobre la var de cada entidad destinataria
    /// (asiento histórico o def/rol): regeneración y drenaje por contenido.
    AddVarAsiento {
        var: String,
        value: i64,
    },
    Dano {
        cantidad: u32,
        canal: Option<String>,
    },
    Curar {
        cantidad: u32,
    },
    Celda(AccionCelda),
    Area(AccionArea),
    Engendrar {
        def: String,
        pos: Pos,
    },
    /// Encola una noticia del feed con tipo (y valor) declarados
    /// por el contenido: el feed no es solo del motor, el juego
    /// anuncia lo suyo (clima, noche, hitos).
    Noticia {
        tipo: String,
        valor: i64,
    },
}

/// Destino declarado de una entidad cuya var cruza el mínimo (por
/// cuenta regresiva, efecto `add_var`, orden `Var` o acción de evento;
/// espejo del `al_cero` de casillas): el motor no decide qué pasa al
/// cruzar, el contenido lo declara por var.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum AlCeroEntidad {
    /// La entidad desaparece sin más.
    Desaparecer,
    /// La entidad desaparece y su celda cima pasa a este tile
    /// (p. ej. la fogata apagada deja ceniza).
    Tile { tile: String },
    /// La entidad se reemplaza por un cuerpo de este def en su
    /// misma posición, heredando el bando del original.
    Convertir { def: String },
}

/// Política de HP al transformarse en el sitio a la def que la declara
/// (morph en `transformar_en_sitio`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HpAlTransformar {
    /// Conserva el HP actual, recortado al nuevo `hp_max` (default histórico).
    #[default]
    Conservar,
    /// Restaura la vida al tope efectivo (100 % `hp_max`); p. ej. mejora de
    /// edificio en sitio. Sin `hp` (inmortal) sigue inmortal.
    Lleno,
}

/// Definición de una var declarada en el manifiesto/spawn:
/// metadatos de recorte. `init` garantizado dentro de
/// `[min, max]` por el cargador del contenido.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VarDef {
    pub init: i64,
    pub min: Option<i64>,
    pub max: Option<i64>,
    /// Cuenta regresiva por tick (solo vars de entidad): baja 1 por
    /// paso hasta el mínimo, donde dispara `al_cero_entidad`. Es el
    /// reloj de la fogata nueva (tiempo de prendido) y de cualquier
    /// contador de entidad que el juego declare. Ausente/false: la var
    /// solo cambia por efectos/órdenes/eventos.
    #[serde(default)]
    pub cuenta_regresiva: bool,
    /// Qué le pasa a la entidad cuando esta var cruza el mínimo (de
    /// arriba a abajo), ya sea por cuenta regresiva o por una mutación
    /// de efecto/orden/evento. Sin declarar: se queda en el piso.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub al_cero_entidad: Option<AlCeroEntidad>,
}

impl VarDef {
    /// La casilla declara sus vars con el `VarDef` compartido del
    /// vocabulario: al operarlas en el runtime se convierten
    /// a la forma i64 del reloj. Sin cuenta regresiva: ese es
    /// significado de entidad (el faro lo rechaza en casillas).
    pub fn desde_vocabulario(def: &crate::vocabulario::VarDef) -> Self {
        Self {
            init: def.init as i64,
            min: def.limite.min.map(|v| v as i64),
            max: def.limite.max.map(|v| v as i64),
            cuenta_regresiva: false,
            al_cero_entidad: None,
        }
    }
}

/// Destino de una orden `Var`: la pizarra del mundo o la de una
/// entidad concreta.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum VarDestino {
    Global,
    Entidad(Id),
    Bando(String),
    /// La casilla; `entrada` elige la capa de la pila, ausente =
    /// cima.
    Casilla {
        x: i32,
        y: i32,
        #[serde(default)]
        entrada: Option<u16>,
    },
}

/// Estado sparse de una celda tocada. `tile` conserva el override vivo;
/// `vars` solo existe cuando el contenido escribió un contador.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CasillaRuntime {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<u16>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vars: BTreeMap<String, i64>,
}

/// Operadores de una var: set remplaza, add suma (delta negativo
/// permitido).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VarOp {
    Set,
    Add,
}

/// Selector de objetivo. Lo usan el steering
/// (`perseguir`) y cada punto de disparo; untagged en JSON: el
/// string es la forma clásica `"ogre"` (fijo por nombre de spawn),
/// la tabla es la dinámica. La whitelist `en` es obligatoria cuando
/// `cercano`; el cargador la exige (`cercano` sin `en` o con `en`
/// vacío es error duro).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Objetivo {
    /// Fijo: siempre el mismo spawn por nombre.
    Fijo(String),
    /// Dinámico: el más cercano de la whitelist (medido desde el
    /// punto o el cuerpo).
    Cercano {
        cercano: bool,
        en: Vec<String>,
        /// Radio de percepción en unidades 1024. `None` = sin
        /// límite (el lock se retiene hasta la muerte, como antes);
        /// `Some` = el objetivo se suelta al salir del radio.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radio: Option<i32>,
        /// Ticks que retiene al objetivo sin LOS dentro del radio
        /// (misma histéresis declarada que `Percepcion::memoria`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        memoria: Option<u32>,
        /// Detección sin línea de vista: entradas `radio`/`cuando`.
        /// Si la condición global (ausente = siempre) se cumple, el
        /// candidato dentro de `radio` es elegible sin LOS y el radio
        /// activo también extiende el alcance efectivo del selector.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        radio_sin_los: Vec<RadioSinLos>,
    },
}

/// Ranura de memoria que una intención usa como blanco.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ranura {
    #[default]
    Objetivo,
    Amenaza,
}

/// Intención vigente del agente. El motor solo sabe ejecutar
/// estas cinco; la ficción y la prioridad las pone la tabla de
/// reacciones del contenido. No hay verbos de juego: `Huir` es el signo
/// opuesto del mismo steering, no un `withdraw`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "intencion", rename_all = "snake_case")]
pub enum Intencion {
    #[default]
    Quieto,
    Perseguir {
        #[serde(default)]
        de: Ranura,
    },
    Huir {
        #[serde(default)]
        de: Ranura,
    },
    Volver,
    /// Mantiene la distancia al blanco de la ranura dentro de la banda
    /// entera `[min, max]` (unidades 1024): si `dist > max` se acerca
    /// con la navegación normal; si `dist < min` solo retrocede cuando
    /// `retrocede` es verdadero, y dentro de la banda (o cerca sin
    /// retroceso) se planta. La banda es la histéresis: no oscila en
    /// los bordes.
    Mantener {
        #[serde(default)]
        de: Ranura,
        min: i32,
        max: i32,
        #[serde(default)]
        retrocede: bool,
    },
}

/// Condición de una reacción: se evalúa en el tick de think,
/// en orden. `Objetivo` mira la percepción (`memoria.objetivo`);
/// `Dano` consume el aviso del último daño; `Lejos` mide la casa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cond", rename_all = "snake_case")]
pub enum CondicionReaccion {
    Amenaza {
        /// Radio de la amenaza (unidades 1024); `None` = sin límite.
        #[serde(default)]
        radio: Option<i32>,
    },
    Objetivo,
    /// Objetivo presente a distancia ≤ radio (unidades 1024) del
    /// cuerpo: la parada a tiro de las reacciones (el soldado se
    /// planta a disparar en vez de besar al blanco).
    ObjetivoCerca {
        radio: i32,
    },
    Lejos {
        radio: i32,
    },
    HpBajo {
        lte: i32,
    },
    Siempre,
}

/// Una reacción evento/condición → intención. La primera que coincide
/// gana; la tabla es la política completa del agente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaccion {
    pub cuando: CondicionReaccion,
    pub hacer: Intencion,
}

/// Botín de una muerte: un ítem con probabilidad y cantidad.
/// Al morir el cuerpo se sueltan en el mapa de drops de la celda; el
/// jugador los toma con la oferta `Tomar`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drop {
    pub item: String,
    #[serde(default = "cien")]
    pub chance: u8,
    #[serde(default = "uno")]
    pub count: u32,
}

/// Pila de un ítem en la celda del mapa de drops. El mismo ítem
/// se agrega; la pila de una celda se ordena por ítem para que dos
/// corridas y el save sean idénticos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemStack {
    pub item: String,
    pub count: u32,
}

/// Suma un ítem a la pila de la celda. `count == 0` no toca; el mismo
/// ítem se agrega y la pila queda ordenada por clave.
pub(crate) fn agregar_stack(
    drops: &mut BTreeMap<(i32, i32), Vec<ItemStack>>,
    x: i32,
    y: i32,
    item: &str,
    count: u32,
) {
    if count == 0 {
        return;
    }
    let pila = drops.entry((x, y)).or_default();
    if let Some(stack) = pila.iter_mut().find(|stack| stack.item == item) {
        stack.count = stack.count.saturating_add(count);
    } else {
        pila.push(ItemStack {
            item: item.to_string(),
            count,
        });
        pila.sort_by(|a, b| a.item.cmp(&b.item));
    }
}

/// Consume un coste de un mapa de bolsas en orden determinista
/// (`principal` primero); lo usan el runtime y la proyección de recetas.
pub(crate) fn consumir_en_bolsas<'a>(
    bolsas: &mut HashMap<String, HashMap<String, u32>>,
    consume: impl IntoIterator<Item = (&'a String, &'a u32)>,
) {
    let mut nombres: Vec<String> = bolsas.keys().cloned().collect();
    nombres.sort_unstable();
    if let Some(posicion) = nombres.iter().position(|nombre| nombre == "principal") {
        let principal = nombres.remove(posicion);
        nombres.insert(0, principal);
    }
    for (item, cantidad) in consume {
        let mut restante = *cantidad;
        for nombre in &nombres {
            if restante == 0 {
                break;
            }
            let Some(bolsa) = bolsas.get_mut(nombre) else {
                continue;
            };
            let tiene = bolsa.get(item).copied().unwrap_or(0);
            if tiene == 0 {
                continue;
            }
            let quita = tiene.min(restante);
            let queda = tiene - quita;
            if queda == 0 {
                bolsa.remove(item);
            } else {
                bolsa.insert(item.clone(), queda);
            }
            restante -= quita;
        }
    }
    bolsas.retain(|_, bolsa| !bolsa.is_empty());
}

fn cien() -> u8 {
    100
}

fn uno() -> u32 {
    1
}

/// Cambio de var que aplica una receta de estación. Por
/// default es global; con `entidad` va a la var propia de la
/// estación misma (p. ej. encender la fogata pone `prende` en la
/// hoguera, no en el mundo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CambioVar {
    pub var: String,
    pub op: VarOp,
    pub value: i64,
    #[serde(default)]
    pub entidad: bool,
}

/// Receta de una estación: consume ítems de la bolsa del actor
/// y produce ítems en ella. Instantánea; las `vars` globales se aplican
/// al ejecutar (p. ej. `frio = 0` al calor de la hoguera). No es un
/// verbo del contenido: es una capacidad de la estación.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecetaEstacion {
    pub id: String,
    #[serde(default)]
    pub consume: HashMap<String, u32>,
    #[serde(default)]
    pub produce: HashMap<String, u32>,
    #[serde(default)]
    pub vars: Vec<CambioVar>,
    /// Guarda contra las vars de la propia estación (p. ej.
    /// `prende >= 1` para calentarse solo con la fogata encendida):
    /// sin cumplirla la receta no se publica ni se ejecuta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuando: Option<crate::vocabulario::events::Condition>,
}

/// Detección sin línea de vista condicionada por la pizarra global:
/// dentro de `radio` (unidades 1024) un candidato es percibido/elegible
/// aunque un muro corte la LOS. `cuando` es una condición de vars
/// globales (sin `count`); ausente = siempre activa. Varias entradas:
/// manda el mayor radio activo. El radio activo también extiende el
/// radio normal de percepción/selección si es mayor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RadioSinLos {
    pub radio: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuando: Option<Condition>,
}

/// Percepción por radio: llena `memoria.objetivo` con el más
/// cercano de la whitelist dentro del radio. Un cuerpo con máscara de
/// vista exige LOS; la máscara 0 conserva el radio legacy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Percepcion {
    pub en: Vec<String>,
    #[serde(default)]
    pub radio: Option<i32>,
    /// Ticks que retiene al objetivo sin LOS pero dentro del radio
    /// (histéresis declarada por especie). `None` = default del engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memoria: Option<u32>,
    /// Detección sin línea de vista (mismo concepto que el selector):
    /// radio activo por condición global; también extiende el radio.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub radio_sin_los: Vec<RadioSinLos>,
}

/// Pesos del utility sobre las ofertas de `agencia`. Los rasgos se
/// normalizan a una escala fija 0..=1024 (1024 = 1.0) con rasgos
/// comparables; el peso firma la preferencia (negativo invierte). Sin
/// rasgos declarados, el agente no usa utility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Pesos {
    /// Peso del daño potencial normalizado contra la vida máxima del blanco.
    #[serde(default)]
    pub dano: i32,
    /// Peso de la cercanía normalizada `1 - distancia / alcance`.
    #[serde(default)]
    pub cercania: i32,
    /// Curación efectiva (limitada a la vida faltante del receptor)
    /// normalizada contra la vida máxima del receptor; 0 = no la valora.
    #[serde(default)]
    pub vida: i32,
    /// Peso de la urgencia del actor (vida faltante `1 - hp / hp_max`)
    /// en ofertas `Usar` de curación propia; 0 = no la valora.
    #[serde(default)]
    pub urgencia: i32,
}

/// Configuración del utility de un agente: puntúa las ofertas
/// del catálogo (el mismo que usa el humano) y el consumidor ejecuta la
/// mejor. `verbo` filtra por verbo de oferta; ausente = todos.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Utilidad {
    #[serde(default)]
    pub pesos: Pesos,
    #[serde(default)]
    pub verbo: Option<String>,
}

/// Orden externa de un tick (input, script o red): el mundo no las inventa.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Orden {
    /// Fija la velocidad (unidades fijas por tick).
    Velocidad { id: Id, vel: (i32, i32) },
    /// Fija el facing deseado (ángulo en 1/1024 de vuelta); el steering
    /// gira el rumbo hacia él a cadencia `giro`. Ignorada en cuerpos
    /// sin orientación.
    Rumbo { id: Id, angulo: i32 },
    /// Apunta manualmente una torreta a un ángulo absoluto (1/1024 de
    /// vuelta): mientras dure la vigencia manda sobre el lock
    /// automático y sobre el retorno al reposo, y la torreta no
    /// autoadquiere blancos. `vigencia` en ticks incluido el
    /// corriente; 0 = solo este tick (reenviar como `Avance`).
    /// El disparo sigue siendo `Disparo`/`DisparoDirigido`.
    GirarTorreta {
        id: Id,
        torreta: usize,
        angulo: i32,
        vigencia: u32,
    },
    /// Fija o suelta el blanco manual del actor (`objetivo: None` =
    /// soltar). No dispara: el gatillo sigue siendo `Disparo`. El
    /// blanco se valida cada tick por torreta (rango, dominio, bando,
    /// visión y arco); persiste mientras viva y se suelta si muere, si
    /// se pide soltar, o si otra orden explícita del actor la reemplaza.
    FijarBlanco {
        id: Id,
        #[serde(default)]
        objetivo: Option<Id>,
    },
    /// Persigue al vehículo hasta entrar en su radio de embarque y
    /// sube si el volumen cabe (validado al abordar: mismo bando,
    /// capacidad libre, sin anidar). `vigencia` en ticks (0 = sin
    /// tope; `Velocidad`/`MoverA` cancelan la persecución).
    Embarcar {
        id: Id,
        vehiculo: Id,
        vigencia: u32,
    },
    /// Baja a los pasajeros del vehículo (uno si `pasajero` viene,
    /// todos en orden de abordaje si no): aparecen en espiral
    /// determinista alrededor del casco; sin sitio, aplica la
    /// política de muerte del vehículo. La velocidad no importa.
    Desembarcar {
        vehiculo: Id,
        pasajero: Option<Id>,
    },
    /// Acelerador del tick para cuerpos `avanza`: velocidad deseada
    /// sobre su rumbo en unidades 1024/tick (negativo = reversa),
    /// clampada a ±`vel_max` por el steering. Transitorio — hay que
    /// pisarlo cada tick (el driver re-manda órdenes cada tick, como
    /// WASD manda Velocidad); sin orden este tick el cuerpo frena,
    /// salvo que su def declare `vel_min > 0` (ralentí al piso).
    Avance { id: Id, nivel: i32 },
    /// Modo de puntería del tick: el driver lo re-manda; sin orden
    /// este tick `enfocando` vuelve a false. No viaja en el save. El
    /// coste lo declara el contenido (`enfocar.vel_max`). Para que una
    /// `Velocidad` del mismo tick use la stat efectiva, esta orden va
    /// antes que ella (el driver ya lo hace).
    Enfocar { id: Id, activo: bool },
    /// Carga de arma del tick: el driver la re-manda mientras
    /// mantiene el disparo; sin orden, `cargando` vuelve a false pero
    /// `carga` persiste. Solo aplica a torretas con ataque `carga`.
    Cargar {
        id: Id,
        torreta: usize,
        activo: bool,
    },
    /// Teletransporte exacto (spawn, swap de mapa, corrección de red).
    Situar { id: Id, pos: Pos },
    /// Avanza la FSM del cuerpo (FSM v1) a la def `a` nombrada por
    /// el cliente: solo aplica si la def vigente declara una
    /// arista `Evento` hacia `a`. Sin FSM o sin esa arista, la
    /// orden no hace nada (morph único).
    Transicion { id: Id, a: String },
    /// Intención de moverse a un punto: el motor resuelve un
    /// camino determinista y lo sigue hasta llegar/cancelar. Sin mapa
    /// va en línea recta.
    MoverA { id: Id, destino: Pos },
    /// Dispara una plantilla de proyectil declarada en el manifiesto.
    /// Con `torreta` válido (y el cuerpo teniéndola): nace en el punto
    /// (+ `canon` sobre el rumbo del cañón) y sale con el rumbo del
    /// cañón — `rumbo` vectorial se ignora, el cañón manda. Sin
    /// torretas: camino 6a (nace en el cuerpo con el `rumbo` dado).
    /// Con torretas pero índice inválido: orden ignorada.
    Disparo {
        id: Id,
        def: String,
        rumbo: (i32, i32),
        torreta: usize,
    },
    /// Disparo con dirección explícita: sale SIEMPRE por el `rumbo`
    /// de la orden aunque el cañón o la IA lo hayan re-apuntado este
    /// tick. Una `designacion` persistente no pisa la dirección de
    /// nacimiento; solo puede alimentar el `guiado` en vuelo. Lo usa
    /// el disparo libre a celda; el `Disparo` histórico conserva la
    /// regla del cañón.
    DisparoDirigido {
        id: Id,
        def: String,
        rumbo: (i32, i32),
        torreta: usize,
    },
    /// La pizarra de vars: set almacena, `Add` suma
    /// (delta negativo permitido); recorte a `[min, max]` declarado;
    /// nombre no declarado = orden ignorada (no se inventa estado).
    Var {
        destino: VarDestino,
        nombre: String,
        op: VarOp,
        valor: i64,
    },
    /// Usa un ítem con `uso` sobre una celda elegida por el cliente
    /// Valida rango, coste y efectos antes de cobrar; el target
    /// no lo publica el catálogo (como `Engendrar`).
    UsarEnCelda {
        id: Id,
        item: String,
        x: i32,
        y: i32,
    },
    /// Reemplaza el tile de una entrada (cima si `entrada` falta). El ID
    /// debe existir en el catálogo; en la cima la ocupación solo bloquea
    /// si el tile nuevo es bloqueante o declara dominios de paso, y un
    /// tile bloqueante no puede atravesar la ruta declarada.
    SetTile {
        x: i32,
        y: i32,
        tile: u16,
        #[serde(default)]
        entrada: Option<u16>,
    },
    /// Engendra una def del contenido en una posición.
    /// Invisible para steering por-nombre (anónima); válida solo si
    /// spawn-def conocido y celda libre — si no, orden ignorada.
    Engendrar {
        def: String,
        pos: Pos,
        /// Bando del cuerpo engendrado; `None` = el de la plantilla.
        /// Lo usa la producción compuesta por el cliente (servidor/
        /// bots): el motor no cola ni cobra nada aquí.
        #[serde(default)]
        bando: Option<String>,
    },
    /// Mueve ítems entre bolsas nombradas (Containers 2). Atómica: si
    /// el origen no tiene la cantidad, no se mueve nada.
    TransferirItem {
        desde: Id,
        desde_contenedor: String,
        hacia: Id,
        hacia_contenedor: String,
        item: String,
        cantidad: u32,
    },
    /// Toma un stack del mapa de drops de una celda. El actor
    /// debe tener la celda a Chebyshev 1; el paso cobra la revisión y
    /// re-ancla la foto como cualquier orden.
    TomarDrop {
        actor: Id,
        x: i32,
        y: i32,
        item: String,
    },
    /// Da una cantidad de un ítem válido a una bolsa nombrada. Es
    /// atómica: aplica las mismas reglas de capacidad, `acepta` y `max`
    /// que `TransferirItem`; ítem inválido o que no cabe entero = no-op.
    DarItem {
        id: Id,
        contenedor: String,
        item: String,
        cantidad: u32,
    },
    /// Retira una cantidad de un ítem de una bolsa nombrada. Es
    /// atómica por contenedor: si falta cantidad no retira nada y no
    /// crea contenedores vacíos.
    QuitarItem {
        id: Id,
        contenedor: String,
        item: String,
        cantidad: u32,
    },
    /// Suelta un ítem válido en el mapa de drops de una celda; el mismo
    /// ítem se fusiona en un solo stack. Cantidad 0 o ítem inválido =
    /// no-op. Es la simétrica de `TomarDrop`.
    SoltarDrop {
        x: i32,
        y: i32,
        item: String,
        cantidad: u32,
    },
    /// Consume un ítem de la bolsa `principal` y aplica su `give_vars`
    /// con el recorte de las vars de la entidad (Containers 2).
    UsarItem { id: Id, item: String },
    /// Cura HP de una entidad viva usando el tope `hp_max` efectivo
    /// (equipo/efectos incluidos); solo HP, no toca escudos ni capas.
    /// No-op si el id no existe, está muerto o no tiene HP; publica
    /// `Hecho::Cura` con el monto realmente curado (también 0).
    Curar { id: Id, cantidad: i32 },
    /// Daña HP de una entidad viva pasando por resistencias y capas.
    /// Es la simétrica de `Curar`; solo esta orden atraviesa la
    /// suspensión (`DentroDe`). `cantidad <= 0` = no-op.
    Danar { id: Id, cantidad: i32 },
    /// Retira una entidad del mundo sin muerte ni drops (despawn
    /// administrativo, p. ej. fusionar un pelotón): no-op si el id no
    /// existe o ya murió. Limpia designación, locks, memoria, embarque,
    /// pasajeros y referencias de proyectiles de forma determinista.
    Despawn { id: Id },
}

/// Colisión del proyectil, **ortogonal** al guiado y al objetivo:
/// cómo interactúa al impactar. `todo` (default) choca
/// con todo cuerpo menos su dueño; `solo_objetivo` solo con su presa
/// (sin presa: transparente a todos); `ninguna` no choca con nada —
/// atraviesa cuerpos y muros; el daño no se aplica.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Colision {
    #[default]
    Todo,
    SoloObjetivo,
    Ninguna,
}

/// Obra que un cuerpo puede engendrar a cambio de una var global:
/// el contenido declara def, moneda y coste; la agencia la
/// publica como oferta con posición y el motor aplica `Var` +
/// `Engendrar`. La etiqueta del panel no es campo del motor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Engendrable {
    pub def: String,
    /// Var global que paga (debe estar declarada en `vars`).
    pub var: String,
    /// Coste por unidad; 0 = gratis.
    #[serde(default)]
    pub costo: i64,
}

/// Config declarada de un contenedor: el núcleo (`acepta`,
/// stacks, capacidad, equipo) es el `ContenedorDef` del vocabulario
/// (una sola gramática, accesible por `Deref`);
/// `emisor` es la extensión local del reloj. El estado (los ítems)
/// vive en `Entidad.contenedores`; esto es contenido por `def` y el
/// save lo rehidrata, no lo guarda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContenedorDef {
    pub comun: crate::vocabulario::ContenedorDef,
    /// Si existe, un ítem con `ataque` en este slot se vuelve una
    /// torreta con esta config. Exige `equipo` y `max: 1`.
    pub emisor: Option<EmisorDef>,
}

impl Default for ContenedorDef {
    fn default() -> Self {
        Self {
            comun: crate::vocabulario::ContenedorDef::default(),
            emisor: None,
        }
    }
}

impl std::ops::Deref for ContenedorDef {
    type Target = crate::vocabulario::ContenedorDef;

    fn deref(&self) -> &Self::Target {
        &self.comun
    }
}

impl std::ops::DerefMut for ContenedorDef {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.comun
    }
}

/// Config de emisor de un slot de arma: los mismos ejes de una
/// torreta base, sin `ataque` (lo pone el ítem) y sin estado (lo lleva
/// la torreta materializada).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmisorDef {
    pub offset: (i32, i32),
    pub giro: i32,
    pub arco: Option<(i32, i32)>,
    pub canon: i32,
    pub objetivo: Option<Objetivo>,
    pub auto: bool,
    pub cuando: Option<Condition>,
    /// Retorno al reposo de la torreta materializada (mismo eje que
    /// `Torreta.retorno`); `None` = apagado.
    pub retorno: Option<u32>,
    /// Descanso de la torreta materializada (mismo eje que
    /// `Torreta.descanso`); `None` = quieta en reposo.
    pub descanso: Option<DescansoDef>,
}

impl Default for EmisorDef {
    /// El fuego automático es el default de las torretas.
    fn default() -> Self {
        Self {
            offset: (0, 0),
            giro: 0,
            arco: None,
            canon: 0,
            objetivo: None,
            auto: true,
            cuando: None,
            retorno: None,
            descanso: None,
        }
    }
}

/// Def de cuerpo para engendrar: todo lo que no es posición ni
/// velocidad inicial. Campos con nombre — engendrar con 11 parámetros
/// sueltos era una fábrica de transposiciones (dos `Option<i32>`
/// adyacentes, `agilidad` y `giro`, indistinguibles en la llamada).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cuerpo {
    /// Velocidad máxima en magnitud; 0 = sin límite.
    pub vel_max: i32,
    /// Piso de velocidad sobre el rumbo para cuerpos `avanza` (0 =
    /// puede frenar). El faro exige 0 <= vel_min <= vel_max.
    pub vel_min: i32,
    /// Modo de puntería declarado; `None` = no enfoca.
    pub enfocar: Option<EnfocarDef>,
    /// Corrección de velocidad por tick (1024 = instantánea; antes `giro`).
    pub agilidad: i32,
    /// Presencia = cuerpo orientado; el valor es la cadencia de rotación.
    pub giro: Option<i32>,
    /// Solo avanza/retrocede sobre su rumbo; requiere `giro` y `vel_max > 0`.
    pub avanza: bool,
    /// Cono de desviación casco-vs-avance (0..=512, 1/1024 de vuelta);
    /// 0 = sin cono (manda el steering `avanza`/giro), 512 = facing
    /// libre. Aditivo: sin tocar `avanza`, solo lo leen los cuerpos
    /// `avanza`.
    pub desviacion_max: i32,
    /// Puede pivotar parado en el steering `avanza` (default true).
    pub giro_en_sitio: bool,
    /// Umbral de velocidad (`vel_mag > umbral`) para preferir
    /// conservar velocidad y girar en marcha fuera del cono frontal
    /// (`None` = sin preferencia).
    pub vel_giro: Option<i32>,
    /// Curva opt-in de autoridad de giro por velocidad: puntos
    /// `(vel_mag, factor 0..=1024)` que multiplican la cadencia `giro`.
    /// Vacía = factor 1024 (comportamiento histórico).
    pub giro_por_velocidad: Vec<(i32, i32)>,
    /// Volumen que consume esta unidad al embarcar en un vehículo
    /// (default 1; un tanque declara más que cualquier camión y
    /// nunca cabe). El límite vive en el vehículo, como una
    /// dimensión de capacidad de los contenedores de ítems.
    pub volumen: i32,
    /// Capacidad de volumen para pasajeros (0 = no transporta).
    pub capacidad_volumen: i32,
    /// Radio de consumación del embarque (unidades 1024, más ambos
    /// radios); default 2048 (dos celdas).
    pub radio_embarque: i32,
    /// Masa para el reparto del empuje por solape (default 1; el
    /// faro rechaza <= 0). Contenido por def, no viaja en el save.
    pub masa: i32,
    /// Política con los pasajeros al morir este vehículo.
    pub transporte_al_morir: TransporteAlMorir,
    /// Fracción entera 0..=100 del daño entrante del vehículo que se
    /// replica a cada pasajero (0 = pasajeros protegidos ante combate).
    pub exposicion_pasajeros: u8,
    /// Cuerpo anclado: el solape lo empuja al otro, no a él (base fija
    /// del TD). No frena por otros medios: su velocidad es del contenido.
    pub anclado: bool,
    /// Traspasable: los demás cuerpos lo atraviesan (física cuerpo-cuerpo).
    pub traspasable: bool,
    /// Los proyectiles chocan con el cuerpo (default true); false = lo atraviesan.
    pub colision_proyectiles: bool,
    /// No es elegible como blanco de búsquedas/ataques/designación.
    pub sin_blanco: bool,
    /// No recibe efectos temporales (`EfectoDef`).
    pub sin_efectos: bool,
    /// Campo de efecto móvil emitido por el cuerpo (radio/cadencia/efectos).
    pub campo: Option<CampoDef>,
    /// HP al transformarse en el sitio hacia esta def (Mejora en sitio).
    pub hp_al_transformar: HpAlTransformar,
    /// Camina el camino declarado en el manifiesto.
    pub seguir_ruta: bool,
    /// Máscara de dominios de paso; 0 = legacy, la celda decide por
    /// `blocks`. Viaja en la entidad, no en el save: es contenido por def.
    pub dominios: u64,
    /// Máscara de dominios de vista; 0 = hereda `dominios`.
    pub vista: u64,
    /// Presupuesto de vista (visión atenuada): puntos totales que
    /// sus líneas de visión pueden gastar en costes de celda.
    /// `None` = sin presupuesto (binario actual, bit a bit).
    pub vista_presupuesto: Option<i32>,
    /// Puntos de disparo anclados al casco (con su estado inicial:
    /// rumbo del cañón = centro del arco o 0, cooldown 0 — el cargador
    /// del contenido los arma; el motor no adivina).
    pub torretas: Vec<Torreta>,
    /// Opt-in de fuego concentrado entre torretas hermanas: si es
    /// `true`, la adquisición de una torreta `cercano` no excluye a
    /// los blancos ya fijados por las otras torretas del mismo cuerpo.
    /// Default `false`: se reparten las presas (pile-on entre cuerpos).
    pub concentrar_fuego: bool,
    /// Rozamiento por tick, fracción 1024 (0 = sin rozamiento).
    pub fric: i32,
    /// Objetivo de persecución (steering por def).
    pub perseguir: Option<Objetivo>,
    /// HP del cuerpo; `None` = inmortal.
    pub hp: Option<i32>,
    /// Tope de HP; `None` = usa el `hp` inicial como tope.
    pub hp_max: Option<i32>,
    /// Capas de absorción previa al daño (en orden); el saldo vive en
    /// las vars de la entidad. Vacío = sin absorción.
    pub capas: Vec<CapaDef>,
    /// Resistencias por tipo de daño: porcentaje entero,
    /// 100 = neutro, 0 = inmune; tipo ausente = neutro.
    pub resistencias: HashMap<String, i32>,
    /// Multiplicadores por cara (frente/costado/espalda) respecto al
    /// rumbo; cada cara es un porcentaje entero 0..=500, default 100.
    pub blindaje_direccional: BlindajeDireccional,
    /// Vars declaradas por def con su recorte; el
    /// estado viaja en la entidad.
    pub vars: HashMap<String, VarDef>,
    /// Radio físico; 409 ≈ 0.4 celda.
    pub radio: i32,
    /// Tags de la def: material crudo que el manifiesto
    /// declara en el spawn (`"tags": ["enemigo"]`) — el steering/las
    /// anclas los cruzan en el paso.
    pub tags: Vec<String>,
    /// Bando declarado por el contenido; `None` = sin equipo.
    pub bando: Option<String>,
    /// Ítems iniciales por contenedor. El estado de
    /// nacimiento; el save manda después.
    pub contenedores: HashMap<String, HashMap<String, u32>>,
    /// Config de los contenedores, rehidratada por `def`; el
    /// save guarda solo los ítems.
    pub contenedores_def: HashMap<String, ContenedorDef>,
    /// Percepción por radio; `None` = sin percepción propia.
    pub percepcion: Option<Percepcion>,
    /// Tabla de reacciones; vacía = sin política reactiva.
    pub reacciones: Vec<Reaccion>,
    /// Utility sobre ofertas; `None` = sin scorer.
    pub utilidad: Option<Utilidad>,
    /// Botín de la muerte; vacío = no suelta nada.
    pub drops: Vec<Drop>,
    /// Recetas de la estación; vacío = no elabora.
    pub recetas: Vec<RecetaEstacion>,
    /// Obras que puede engendrar a cambio de una var global.
    pub engendrables: Vec<Engendrable>,
    /// Máquina de estados acotada (FSM v1): transiciones entre defs
    /// declaradas por triggers cerrados (orden del cliente, timer,
    /// dominio de la celda). `None` = cuerpo sin estados.
    pub fsm: Option<FsmDef>,
    /// Generación pasiva de stock por bando; `None` = no genera.
    pub genera: Option<GeneraDef>,
}

/// Trigger cerrado de una transición FSM (v1): sin expresiones
/// libres — o lo manda el cliente (`Evento`), o vence un timer,
/// o la celda cima intersecta el dominio. Nada más existe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CuandoFsm {
    /// Orden explícita del cliente (`Orden::Transicion`).
    Evento,
    /// Ticks desde la entrada al estado actual.
    Timer(u32),
    /// Máscara de dominios de la celda cima (resuelta por faro).
    Dominio(u64),
}

/// Una arista de la FSM: del def `desde` al def `a` cuando el
/// trigger se cumple. El estado de un cuerpo ES su def vigente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransicionFsm {
    pub cuando: CuandoFsm,
    pub a: String,
}

/// Máquina de estados declarada por la plantilla (FSM v1): lista
/// cerrada de transiciones entre defs del mismo manifiesto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsmDef {
    pub transiciones: Vec<TransicionFsm>,
}

/// Generación pasiva declarada: cada `cada` ticks el cuerpo
/// abona `cantidad` al stock `stock` de su bando. Acotada a un solo
/// stock por def — la cosecha activa sigue siendo composición de
/// cliente; esto cubre edificios que ingresan solos por tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneraDef {
    pub stock: String,
    pub cantidad: i32,
    pub cada: u32,
    /// Tile id exigido bajo el cuerpo para generar (resolución blanda):
    /// fuera de ese tile no acumula ni abona —
    /// el edificio existe pero produce cero. `None` = genera en
    /// cualquier celda.
    pub sobre_tile: Option<u16>,
}

impl Cuerpo {
    /// Defaults del motor: deslizante sin orientación, corrección
    /// instantánea, sin rozamiento, inmortal, radio 409.
    pub fn nuevo() -> Self {
        Self {
            vars: HashMap::new(),
            vel_max: 0,
            vel_min: 0,
            enfocar: None,
            agilidad: 1024,
            giro: None,
            avanza: false,
            desviacion_max: 0,
            giro_en_sitio: true,
            vel_giro: None,
            giro_por_velocidad: Vec::new(),
            volumen: 1,
            capacidad_volumen: 0,
            radio_embarque: 2048,
            masa: 1,
            transporte_al_morir: TransporteAlMorir::Eyectar,
            exposicion_pasajeros: 0,
            anclado: false,
            traspasable: false,
            colision_proyectiles: true,
            sin_blanco: false,
            sin_efectos: false,
            campo: None,
            seguir_ruta: false,
            dominios: 0,
            vista: 0,
            vista_presupuesto: None,
            torretas: Vec::new(),
            concentrar_fuego: false,
            fric: 0,
            perseguir: None,
            hp: None,
            hp_max: None,
            capas: Vec::new(),
            resistencias: HashMap::new(),
            blindaje_direccional: BlindajeDireccional::default(),
            radio: 409,
            tags: Vec::new(),
            bando: None,
            contenedores: HashMap::new(),
            contenedores_def: HashMap::new(),
            percepcion: None,
            reacciones: Vec::new(),
            utilidad: None,
            drops: Vec::new(),
            recetas: Vec::new(),
            engendrables: Vec::new(),
            fsm: None,
            genera: None,
            hp_al_transformar: HpAlTransformar::Conservar,
        }
    }
}

/// Plantilla de proyectil declarada por el contenido.
/// Juntas, vienen del manifiesto; el motor las mantiene en el mundo
/// para generar proyectiles en vuelo vía `Orden::Disparo`.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProyectilDef {
    pub id: String,
    /// Velocidad máxima (magnitud), unidades 1024/tick. Si la def
    /// declara rampa, es el tope al que acelera.
    pub vel: i32,
    /// Magnitud al nacer (opt-in): `None` = arranca a `vel` plena
    /// (histórico). Presente en 0..=`vel`: con 0 (exige `acel > 0` y
    /// `hereda_velocidad` 0) el proyectil nace en reposo y el tick de
    /// nacimiento avanza su primer paso de `acel` en el rumbo del disparo;
    /// después suma `acel` por tick hasta `vel`.
    pub vel_inicial: Option<i32>,
    /// Fracción 0..=1024 de la componente de la velocidad del
    /// lanzador sobre el rumbo del disparo que se suma a la magnitud
    /// inicial al nacer; 0 = vuelo absoluto (histórico). No
    /// cambia la dirección, así que `punto_llegada` conserva la recta
    /// al destino.
    pub hereda_velocidad: i32,
    /// Aceleración por tick hasta topar en `vel` (opt-in); 0 = sin
    /// rampa. Se aplica tras el guiado y antes del rozamiento.
    pub acel: i32,
    /// Vida útil en ticks; a 0 el proyectil se despawn.
    pub ttl: u32,
    /// Daño por impacto.
    pub danio: i32,
    /// Tipo del daño; `None` = sin tipo (neutro).
    pub canal: Option<String>,
    /// Radio físico; default 128 (~0.125 celda).
    pub radio: i32,
    /// Cadencia de viraje hacia el target del proyectil (rumbo/tick)
    /// cuando está presente (perseguidor). 1024 =
    /// giro instantáneo; ausente = balístico (trayectoria fija).
    /// Es la «agilidad» del proyectil: no hay un segundo eje que haga
    /// lo mismo.
    pub guiado: Option<i32>,
    /// Rozamiento por tick, fracción 1024 (0 = sin rozamiento). Es el
    /// mismo eje de inercia del cuerpo: el proyectil frena con
    /// `aplicar_friccion`, no con una fórmula propia.
    pub fric: i32,
    /// Colisión del proyectil:
    /// ortogonal a `guiado`. `todo` (default) = choca con cuerpos y
    /// muros; `solo_objetivo` = solo con su presa (el resto del mundo,
    /// muros incluidos, le es transparente); `ninguna` = fantasma
    /// (atraviesa todo; sin daño por contacto, sirve de portador).
    pub colision: Colision,
    /// Rebotes opt-in en muro (1..=8; 0 = sin rebote, histórico).
    /// Exige `colision: todo`, sin `guiado`, `punto_llegada` ni
    /// `al_impactar`. Cada rebote refleja el vector y conserva 3/4 de
    /// la velocidad. Sin `al_expirar` el daño de contacto se multiplica
    /// por 3/4 (piso 1) por rebote; con `al_expirar` (y `danio: 0`) es
    /// granada temporizada: atraviesa cuerpos sin detonar, al agotar
    /// los rebotes se detiene en el muro y detona al agotar el TTL.
    pub rebotes: u8,
    /// Impulso físico al blanco al impactar (unidades fijas 1024; 0 =
    /// sin empuje). Positivo aleja del origen del disparo; negativo atrae
    /// sin rebasarlo. El faro lo acota a ±8192.
    pub empuje_blanco: i32,
    /// Efecto al agotar el TTL: daño en área en la posición
    /// final. Independiente de `colision`; `ninguna` es el portador
    /// típico (artillería). `radio`/`danio` en las unidades de siempre.
    /// Con `punto_llegada`, el área revienta al cruzar el punto fijo
    /// de llegada (no al TTL: el TTL solo es respaldo de vida).
    pub al_expirar: Option<ImpactoArea>,
    /// Tiro a punto fijo: al nacer, el proyectil guarda el punto de llegada (posición del blanco al
    /// disparar — ya predicha por la torreta cuando viene de IA con
    /// lock — desplazada por `dispersion`) y el área de `al_expirar`
    /// se aplica al cruzarlo, una sola vez. Sin blanco fijado (orden
    /// manual a rumbo) el punto es el del rumbo a alcance de la
    /// torreta; si la torreta no declara alcance, es el mismo rumbo a
    /// `vel × ttl` del nacimiento. El guiado hacia entidad no corre
    /// en este modo: el punto no se mueve. Exige `al_expirar` (el
    /// faro lo exige).
    pub punto_llegada: bool,
    /// Dispersión del punto de llegada por disparo, radio en unidades
    /// 1024: el RNG determinista del World desplaza el punto dentro del
    /// disco.
    /// 0 = tiro exacto al blanco congelado. Solo con
    /// `punto_llegada`; el faro rechaza el resto.
    pub dispersion: i32,
    /// Dispersión de la magnitud inicial por disparo, fracción 1024 de la
    /// magnitud al nacer:
    /// la magnitud efectiva se multiplica por (1024 ± azar)/1024.
    /// 0 = sin variar. Aplica a cualquier nacimiento de proyectil.
    pub dispersion_vel: i32,
    /// Dispersión angular del nacimiento: medio-cono
    /// simétrico en 1/1024 de vuelta que rota la dirección de salida
    /// al nacer. 0 = tiro recto sin consumir azar. Crece con la
    /// distancia: el error lateral es proporcional al alcance. Solo
    /// tiro directo: con `punto_llegada` queda inerte y el faro
    /// rechaza la mezcla en manifiestos (manda el disco).
    pub dispersion_angulo: i32,
    /// Var de escala de la dispersión de puntería:
    /// nombre de una var de la entidad que dispara, leída al nacer;
    /// su valor (1/1024) multiplica el medio-cono y el disco del
    /// punto. Ausente = ×1. No escala `dispersion_vel` (balística,
    /// familia aparte). El faro exige que el cuerpo la declare.
    pub dispersion_escala_var: Option<String>,
    /// Daño a la celda del mapa que detiene el proyectil: el
    /// disparo directo contra un muro. Solo con `colision: todo`
    /// (`solo_objetivo`/`ninguna` son transparentes a muros) y solo si
    /// el impacto de cuerpo o el fuse no se llevaron la bala antes.
    pub al_impactar: Option<DanioCelda>,
    /// Efectos aplicados directamente al cuerpo que impacta el proyectil
    /// (apoyo/curación instantánea o HoT/DoT). El área de `al_expirar`
    /// conserva sus propios `efectos`. Vacío = sin efectos de impacto.
    pub efectos: Vec<EfectoDef>,
}

/// Daño a una celda por su var de casilla: resta `danio` a la var
/// `var` de la cima. Si llega a cero, manda el `al_cero` del tile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DanioCelda {
    /// Var de `TileDef.casilla.vars` que recibe el daño.
    pub var: String,
    /// Puntos a restar; debe ser > 0 (el faro lo exige).
    pub danio: i32,
    /// Canal del daño; ausente = neutro contra toda celda.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canal: Option<String>,
}

/// Caída del daño con la distancia: el centro recibe el daño
/// pleno y el borde del radio recibe `piso` por ciento de él, con
/// interpolación lineal. Es la única forma del concepto: nada de flags
/// adicionales (`NoFalloff`/`FromEdge`/`ExpandTime` quedan fuera hasta
/// que un cliente los pida con nombre y lab).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FalloffArea {
    /// Porcentaje del daño que sobrevive en el borde del radio
    /// (0..=100); el faro lo exige en rango.
    pub piso: i32,
}

/// Operación de un pulso de efecto temporal: subconjunto seguro para
/// latir dentro del paso, sin navegación ni spawns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case", deny_unknown_fields)]
pub enum EfectoOp {
    Dano {
        cantidad: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        canal: Option<String>,
    },
    Cura {
        cantidad: i32,
    },
    AddVar {
        var: String,
        value: i64,
    },
}

/// Efecto temporal declarado: duración y frecuencia son perillas
/// separadas; los bonos van como `Modificador` general, no cerrados.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EfectoDef {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grupo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grupo_tope: Option<u32>,
    /// Vida total en ticks (>=1; lo valida el faro).
    pub duracion_ticks: u32,
    /// Cada cuántos ticks late (default 20 = 1 s a 20 Hz).
    #[serde(default = "cada_efecto_default")]
    pub cada_ticks: u32,
    /// Si es true, aplica sus `ops` una sola vez en el momento de
    /// recibir el efecto (impacto/área/consumo) y no queda estado
    /// temporal; incompatible con `modificadores`. Default false = HoT/DoT
    /// por pulsos cada `cada_ticks`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inmediato: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<EfectoOp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modificadores: Vec<Modificador>,
}

impl EfectoDef {
    /// Cantidad de pulsos que aplica a lo largo de su vida (1 si es
    /// inmediato). Coincide con `latir_efectos`: cada tick avanza y late
    /// al acumular `cada_ticks`, así que es la división entera (0 si
    /// dura menos que la cadencia y sin redondear hacia arriba).
    pub fn pulsos_totales(&self) -> u32 {
        if self.inmediato {
            1
        } else {
            self.duracion_ticks / self.cada_ticks.max(1)
        }
    }
}


/// A qué cuerpos alcanza un modificador global: todos, solo los que
/// avanzan (ruedas/casco) o solo los que caminan. Es una categoría
/// cerrada de locomoción, deliberadamente separada de `dominios`
/// (colisión/vista) y `tags` (contenedores): un clima no debe depender
/// de la máscara de paso ni de etiquetas de inventario; si aparece un
/// caso que pida filtrar por dominio o tag, se amplía con un contrato
/// explícito.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AplicaGlobal {
    #[default]
    Todos,
    Avanza,
    Pies,
}

/// Regla de ambiente del manifiesto (`modificadores_globales`): si
/// `cuando` se cumple contra las vars globales, `modificadores` se
/// suma a las stats efectivas de los cuerpos admitidos por `aplica`
/// y, si se declara, por la whitelist `bandos`. Opt-in: sin la
/// sección, las stats son las históricas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModificadorGlobal {
    pub cuando: Condition,
    #[serde(default)]
    pub aplica: AplicaGlobal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bandos: Option<Vec<String>>,
    pub modificadores: Vec<Modificador>,
}

impl ModificadorGlobal {
    pub(crate) fn alcanza(&self, entidad: &Entidad) -> bool {
        let por_aplica = match self.aplica {
            AplicaGlobal::Todos => true,
            AplicaGlobal::Avanza => entidad.avanza,
            AplicaGlobal::Pies => !entidad.avanza,
        };
        por_aplica
            && self.bandos.as_ref().is_none_or(|bandos| {
                entidad
                    .bando
                    .as_ref()
                    .is_some_and(|bando| bandos.iter().any(|x| x == bando))
            })
    }
}

/// Efecto vivo sobre una entidad: cuenta regresiva propia y pulso
/// cada `cada_ticks`. Transitorio: no viaja en el save (como el
/// empuje de retroceso).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EfectoActivo {
    pub id: String,
    pub grupo: Option<String>,
    pub grupo_tope: Option<u32>,
    pub restantes: u32,
    pub cada_ticks: u32,
    pub desde_ultimo: u32,
    pub ops: Vec<EfectoOp>,
    pub modificadores: Vec<Modificador>,
    pub agresor: Option<Id>,
}

/// Capa de absorción previa al daño: el motor no conoce "escudo" ni
/// "armadura", solo una var con saldo y una regla `[drena, pasa]` por
/// canal. Se evalúan en orden; la vida (hp) queda siempre al final.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapaDef {
    /// Var de la entidad que financia la capa (saldo > 0 = activa).
    pub var: String,
    /// Regla `[drena, pasa]` por canal; ausente = `[100, 0]` (escudo
    /// normal 1:1). `drena` = % del daño que se paga con la var;
    /// `pasa` = % del daño que sigue a la siguiente capa/vida.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub canales: HashMap<String, [i32; 2]>,
}

impl CapaDef {
    /// Regla del canal: tipo exacto, luego `default`, luego `[100, 0]`.
    pub fn regla(&self, canal: Option<&str>) -> [i32; 2] {
        canal
            .and_then(|c| self.canales.get(c))
            .or_else(|| self.canales.get("default"))
            .copied()
            .unwrap_or([100, 0])
    }
}

/// Campo de efecto móvil declarado por un cuerpo (p. ej. una nube de
/// clima): cada `cada_ticks` ticks aplica los `efectos` a todo cuerpo
/// sin `sin_efectos` dentro de `radio` (unidades 1024), en su misma
/// capa. El campo sigue al cuerpo que lo lleva; viaja en el save como
/// parte de la entidad (v64+) y su fase se deriva del tick, sin estado
/// propio de pulso.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampoDef {
    pub radio: i32,
    pub cada_ticks: u32,
    pub efectos: Vec<EfectoDef>,
}

/// Daño en área al expirar un proyectil: radio en unidades
/// 1024 y daño por cuerpo alcanzado. `celdas` agrega el canal de celdas:
/// las celdas cuyo centro cae en el radio reciben el mismo golpe
/// sobre su var de casilla. `falloff` escala ese daño por
/// distancia; ausente = plano de siempre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImpactoArea {
    pub radio: i32,
    pub danio: i32,
    /// Daño a celdas del radio; ausente = solo cuerpos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub celdas: Option<DanioCelda>,
    /// Caída con la distancia; ausente = daño plano (histórico).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub falloff: Option<FalloffArea>,
    /// Filtro de dominio del splash: solo dañan los cuerpos
    /// cuya máscara intersecta esta. Es el mismo concepto que
    /// `AtaqueDef.dominios_ataque` (que gobierna el disparo); el área
    /// declara el suyo porque el proyectil la lleva sin el arma.
    /// Ausente = sin filtro (histórico).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dominios_ataque: Option<u64>,
    /// Override de la política de blanco del ataque/proyectil que originó
    /// el área; ausente = hereda (`hostiles` si no hay origen declarado).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub politica_blanco: Option<PoliticaBlanco>,
    /// Efectos temporales a aplicar a cada cuerpo dañado por el área
    /// (quemado y similares); ausente = sin efectos (histórico).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efectos: Vec<EfectoDef>,
    /// Si es true, el área no daña cuerpos tras celdas sólidas (hay
    /// línea de vista desde el centro; las celdas de origen y destino
    /// no bloquean). Con `celdas`, el daño a celdas va primero: abrir
    /// un hueco deja pasar el daño a cuerpos en el mismo disparo.
    /// Ausente/false = atraviesa (histórico).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bloquea: bool,
    /// Impulso físico a cada cuerpo alcanzado (unidades fijas 1024; 0 =
    /// sin empuje). Positivo aleja del centro del área; negativo atrae
    /// sin rebasarlo. Default 0 = digest intacto; el faro lo acota a ±8192.
    #[serde(default, skip_serializing_if = "es_cero")]
    pub empuje_blanco: i32,
    /// Detona el área al impactar el proyectil contra un cuerpo o muro
    /// (`al_expirar` del proyectil; `colision: todo`, sin `rebotes`).
    /// Ausente/false = comportamiento histórico (solo revienta al TTL o
    /// al `punto_llegada`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub detona_al_impactar: bool,
}

/// Proyectil en vuelo: cuerpo de punto con vel
/// constante, sin steering. Desde 6c-2 lleva `dueño` y lo ignora SOLO
/// a él (un punto `[0, 0]` con HP se suicidaría a quemarropa); los
/// proyectiles de un save v4 cargan sin dueño y no excluyen a nadie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proyectil {
    pub def_id: String,
    pub pos: Pos,
    /// Punto de nacimiento real (boca del cañón o centro del cuerpo) en
    /// unidades 1024: ancla el fogonazo en la vista aunque la torreta
    /// gire o el dueño se mueva después; `None` en saves viejos.
    pub origen: Option<Pos>,
    pub vel: (i32, i32),
    pub danio: i32,
    /// Tipo que copia la plantilla al nacer.
    pub canal: Option<String>,
    pub ttl: u32,
    pub radio: i32,
    /// Entidad que lo disparó; el impacto la salta. `None` = era v4
    /// (sin exclusión, compatibilidad).
    pub dueño: Option<Id>,
    /// Bando del tirador al nacer (v67+): la colisión y el área al
    /// expirar conservan la relación de equipo aunque el dueño muera.
    /// `None` = save v≤66 sin instantánea; se resuelve por el dueño vivo.
    pub bando_dueño: Option<String>,
    /// Víctima fijada al disparar por la IA; el punto
    /// la apuntaba con lock. `None` = disparo por orden (sin presa).
    /// El perseguidor la usa; hoy viaja en el save y no
    /// altera la trayectoria.
    pub target: Option<Id>,
    /// Máscara de dominios del arma que disparó, copiada al
    /// nacer: la colisión salta cuerpos fuera de dominio. Viaja en el
    /// save (v39+); un proyectil viejo sin campo no filtra.
    pub dominios_ataque: Option<u64>,
    /// Política de blanco del ataque que lo disparó (v70+), copiada al
    /// nacer; ausente en saves viejos = `hostiles`.
    pub politica_blanco: PoliticaBlanco,
    /// Efectos de impacto directo copiados de la plantilla al nacer
    /// (v70+): sobreviven al save aunque la plantilla no viaje.
    pub efectos: Vec<EfectoDef>,
    /// Punto fijo de llegada (`punto_llegada`): posición
    /// congelada al nacer contra la que se decide el fuse de área.
    /// `None` = el área solo revienta al TTL (histórico). Viaja en el
    /// save (v46+).
    pub destino: Option<Pos>,
    /// Rebotes restantes del proyectil (v73+): copia de
    /// `ProyectilDef.rebotes` al nacer y decrece en cada rebote. `0` =
    /// sin rebotes (histórico) o agotados. Viaja en el save.
    pub rebotes_restantes: u8,
    /// Empuje al blanco copiado de la plantilla al nacer (v74+): el
    /// impacto directo lo aplica con el helper físico entero. Viaja
    /// en el save para sobrevivir sin la plantilla.
    pub empuje_blanco: i32,
    /// Copia de `al_expirar.detona_al_impactar` al nacer (v75+): si es
    /// true, el impacto contra cuerpo o muro detona el área en el punto
    /// de impacto y destruye el proyectil en vez de esperar TTL/punto.
    pub detona_al_impactar: bool,
}

/// Vista de un punto de disparo para los bordes (6c-2): el nacimiento
/// ya resuelto (unidades 1024), el rumbo del cañón y el cooldown.
/// El `lock` es la presa de la IA vigente (6c-3) — `None` = punto sin
/// presa. Los drivers lo leen para pintar; jamás mutan por aquí.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorretaVista {
    pub nacimiento: (i32, i32),
    pub rumbo: i32,
    pub cooldown: u32,
    pub lock: Option<u32>,
    /// Fuego automático encendido.
    pub auto: bool,
    /// Slot/ítem que materializaron el arma; `None` = base.
    pub origen: Option<(String, String)>,
    /// Id del ataque declarado, para que el cliente sepa qué arma es.
    pub ataque: Option<String>,
    /// Alcance efectivo del ataque en unidades 1024; 0 = sin ataque.
    pub alcance: i32,
    /// Carga acumulada 0..=1024.
    pub carga: i32,
    /// El cliente mantiene `Cargar` este tick.
    pub cargando: bool,
}




/// Snapshot de posiciones e índices por `Id` para el tick: vector denso
/// cuando los ids son compactos (caso normal; sin hash por cuerpo ni por
/// consulta de torreta) y mapa disperso si un save trae ids enormes.
enum TablaIds {
    Densa {
        pos: Vec<Option<(i32, i32)>>,
        indice: Vec<u32>,
    },
    Dispersa {
        pos: FastMap<Id, (i32, i32)>,
        indice: FastMap<Id, usize>,
    },
}

impl Default for TablaIds {
    fn default() -> Self {
        TablaIds::Densa {
            pos: Vec::new(),
            indice: Vec::new(),
        }
    }
}

impl TablaIds {
    /// Reutiliza los buffers entre ticks (sin `malloc`/`free` por tick).
    fn reiniciar(&mut self, entidades: &[Entidad]) {
        let max_id = entidades.iter().map(|e| e.id.0).max().unwrap_or(0) as usize;
        if max_id <= 1_000_000 && max_id <= entidades.len().saturating_mul(8).max(4096) {
            let n = max_id + 1;
            match self {
                TablaIds::Densa { pos, indice } => {
                    pos.clear();
                    pos.resize(n, None);
                    indice.clear();
                    indice.resize(n, u32::MAX);
                }
                _ => {
                    *self = TablaIds::Densa {
                        pos: vec![None; n],
                        indice: vec![u32::MAX; n],
                    }
                }
            }
        } else {
            match self {
                TablaIds::Dispersa { pos, indice } => {
                    pos.clear();
                    indice.clear();
                }
                _ => {
                    *self = TablaIds::Dispersa {
                        pos: FastMap::default(),
                        indice: FastMap::default(),
                    }
                }
            }
        }
    }

    #[inline]
    fn insertar(&mut self, id: Id, pos: (i32, i32), indice: usize) {
        match self {
            TablaIds::Densa { pos: p, indice: ix } => {
                let i = id.0 as usize;
                if i < p.len() {
                    p[i] = Some(pos);
                    ix[i] = indice as u32;
                }
            }
            TablaIds::Dispersa { pos: p, indice: ix } => {
                p.insert(id, pos);
                ix.insert(id, indice);
            }
        }
    }

    #[inline]
    fn get(&self, id: &Id) -> Option<&(i32, i32)> {
        match self {
            TablaIds::Densa { pos, .. } => pos.get(id.0 as usize).and_then(|p| p.as_ref()),
            TablaIds::Dispersa { pos, .. } => pos.get(id),
        }
    }

    #[inline]
    fn contains_key(&self, id: &Id) -> bool {
        match self {
            TablaIds::Densa { pos, .. } => {
                pos.get(id.0 as usize).is_some_and(|p| p.is_some())
            }
            TablaIds::Dispersa { pos, .. } => pos.contains_key(id),
        }
    }

    #[inline]
    fn indice(&self, id: &Id) -> Option<usize> {
        match self {
            TablaIds::Densa { indice, .. } => {
                let v = indice.get(id.0 as usize).copied().unwrap_or(u32::MAX);
                (v != u32::MAX).then_some(v as usize)
            }
            TablaIds::Dispersa { indice, .. } => indice.get(id).copied(),
        }
    }
}

impl std::ops::Index<&Id> for TablaIds {
    type Output = (i32, i32);
    fn index(&self, id: &Id) -> &(i32, i32) {
        self.get(id).expect("id presente en el snapshot del tick")
    }
}

/// Ordena una whitelist `en` por firma y nombre: `EvalCercano` usa
/// búsqueda binaria sobre ese orden y el orden no tiene semántica.
pub(crate) fn ordenar_lista_en(en: &mut [String]) {
    // Por firma primero: la búsqueda binaria descarta con la firma
    // (sin memcmp) y solo compara cadenas cuando la firma coincide.
    en.sort_unstable_by(|a, b| {
        firma_cadena(a)
            .cmp(&firma_cadena(b))
            .then_with(|| a.cmp(b))
    });
}

/// Ordena las whitelists `en` de un objetivo para que `EvalCercano`
/// pueda usar búsqueda binaria; el orden no tiene semántica.
pub(crate) fn ordenar_objetivo_en(objetivo: &mut Objetivo) {
    if let Objetivo::Cercano { en, .. } = objetivo {
        ordenar_lista_en(en);
    }
}


pub(crate) fn ordenar_objetivos_entidad(entidad: &mut Entidad) {
    if let Some(percepcion) = &mut entidad.percepcion {
        ordenar_lista_en(&mut percepcion.en);
    }
    if let Some(objetivo) = &mut entidad.perseguir {
        ordenar_objetivo_en(objetivo);
    }
    for torreta in &mut entidad.torretas {
        if let Some(objetivo) = &mut torreta.objetivo {
            ordenar_objetivo_en(objetivo);
        }
    }
}







/// Elección del más cercano elegible: la
/// whitelist `en` nombra **defs**; pertenencia = `def` de la entidad
/// en esa whitelist (los spawns engenderados por el scheduler son
/// anónimos en `nombres` pero comparten def). Fallback por nombre
/// para saves v7 (entidades sin `def` declarada). Empate por
/// índice de entidad (determinista). Distancia al cuadrado.
/// Lado mínimo de un cubo espacial en celdas: con lado 1 la
/// ventana de un alcance de 8 celdas se acerca al disco real; en mapas
/// grandes el lado crece en potencias de 2 para que la malla densa no
/// pague millones de celdas por tick.
const CUBO_LADO: i32 = 4;
/// Tope de celdas de la malla densa por cubo (el lado se duplica hasta
/// que la caja de entidades quepa). 160k celdas ≈ 1.25 MB de offsets.
const MAX_CELDAS_CUBOS: i64 = 160_000;






/// Malla CSR de bloques ocupados: `offsets[celda]..offsets[celda+1]`
/// indexa `indices` en orden ascendente de entidad (mismo orden que
/// recorrían los cubos). Evita un hash por bloque en cada consulta.
/// Los buffers se reutilizan entre ticks vía el pool de `ScratchTick`:
/// `counts` vuelve a cero al rellenar `indices` en reversa, así que el
/// tick siguiente no paga un `memset` de la malla.
struct MallaCubos {
    bx0: i32,
    by0: i32,
    columnas: usize,
    filas: usize,
    counts: Vec<u32>,
    offsets: Vec<u32>,
    indices: Vec<usize>,
}

impl Default for MallaCubos {
    fn default() -> Self {
        Self {
            bx0: 0,
            by0: 0,
            columnas: 0,
            filas: 0,
            counts: Vec::new(),
            offsets: Vec::new(),
            indices: Vec::new(),
        }
    }
}

impl MallaCubos {
    /// Devuelve `false` si la caja excede el tope de celdas (el llamador
    /// cae al mapa disperso).
    fn construir<F: Fn(usize) -> bool>(
        &mut self,
        entidades: &[Entidad],
        lado: i32,
        incluir: &F,
    ) -> bool {
        let shift = lado.trailing_zeros();
        let mut min_bx = i32::MAX;
        let mut min_by = i32::MAX;
        let mut max_bx = i32::MIN;
        let mut max_by = i32::MIN;
        let mut activos = 0usize;
        for (i, e) in entidades.iter().enumerate() {
            if matches!(e.ubicacion, Ubicacion::DentroDe(_)) || !incluir(i) {
                continue;
            }
            let celda = e.pos.celda();
            let bx = celda.0 >> shift;
            let by = celda.1 >> shift;
            min_bx = min_bx.min(bx);
            min_by = min_by.min(by);
            max_bx = max_bx.max(bx);
            max_by = max_by.max(by);
            activos += 1;
        }
        if activos == 0 {
            self.bx0 = 0;
            self.by0 = 0;
            self.columnas = 0;
            self.filas = 0;
            self.offsets.clear();
            self.offsets.push(0);
            self.indices.clear();
            return true;
        }
        let columnas_i = max_bx as i64 - min_bx as i64 + 1;
        let filas_i = max_by as i64 - min_by as i64 + 1;
        const MAX_CELDAS: i64 = 1 << 20;
        if columnas_i <= 0
            || filas_i <= 0
            || columnas_i.saturating_mul(filas_i) > MAX_CELDAS
        {
            return false;
        }
        let columnas = columnas_i as usize;
        let filas = filas_i as usize;
        let total = columnas * filas;
        self.bx0 = min_bx;
        self.by0 = min_by;
        self.columnas = columnas;
        self.filas = filas;
        // `counts` quedó en cero tras el relleno en reversa del tick
        // anterior; solo se extiende si la malla creció.
        self.counts.resize(total, 0);
        for (i, e) in entidades.iter().enumerate() {
            if matches!(e.ubicacion, Ubicacion::DentroDe(_)) || !incluir(i) {
                continue;
            }
            let celda = e.pos.celda();
            let bx = ((celda.0 >> shift) - min_bx) as usize;
            let by = ((celda.1 >> shift) - min_by) as usize;
            self.counts[by * columnas + bx] += 1;
        }
        self.offsets.clear();
        self.offsets.reserve(total + 1);
        let mut suma = 0u32;
        for &c in &self.counts[..total] {
            self.offsets.push(suma);
            suma += c;
        }
        self.offsets.push(suma);
        self.indices.resize(suma as usize, 0);
        // Se rellena desde el final de cada celda recorriendo las
        // entidades al revés: conserva el orden ascendente y devuelve
        // `counts` a cero sin otro barrido.
        for (i, e) in entidades.iter().enumerate().rev() {
            if matches!(e.ubicacion, Ubicacion::DentroDe(_)) || !incluir(i) {
                continue;
            }
            let celda = e.pos.celda();
            let bx = ((celda.0 >> shift) - min_bx) as usize;
            let by = ((celda.1 >> shift) - min_by) as usize;
            let celda_i = by * columnas + bx;
            self.counts[celda_i] -= 1;
            self.indices[(self.offsets[celda_i] + self.counts[celda_i]) as usize] = i;
        }
        true
    }
}

/// Índice espacial de un conjunto de entidades: malla densa si la caja
/// de bloques ocupados es chica; si no, mapa disperso.
enum CubosTickBase {
    Malla(MallaCubos),
    Mapa(FastMap<(i32, i32), Vec<usize>>),
}

impl CubosTickBase {
    fn nuevo_con(
        entidades: &[Entidad],
        lado: i32,
        incluir: impl Fn(usize) -> bool,
        pool: &mut Vec<MallaCubos>,
    ) -> Self {
        let mut malla = pool.pop().unwrap_or_default();
        if malla.construir(entidades, lado, &incluir) {
            return CubosTickBase::Malla(malla);
        }
        pool.push(malla);
        CubosTickBase::Mapa(cubos_espaciales_con(entidades, lado, incluir))
    }

    fn devolver(self, pool: &mut Vec<MallaCubos>) {
        if let CubosTickBase::Malla(malla) = self {
            pool.push(malla);
        }
    }

    /// Evalúa directamente los candidatos de la ventana sobre `ev`
    /// (sin closure por candidato): el cuerpo de `evaluar` queda
    /// inlineado en el bucle caliente de `elegir_cercano`.
    #[inline(always)]
    fn evaluar_en_rango<F: Fn(&Entidad) -> bool>(
        &self,
        bloque_min: (i32, i32),
        bloque_max: (i32, i32),
        ev: &mut EvalCercano<'_, F>,
        entidades: &[Entidad],
    ) {
        match self {
            CubosTickBase::Malla(m) => {
                if m.columnas == 0 || m.filas == 0 {
                    return;
                }
                let bx0 = bloque_min.0.max(m.bx0);
                let by0 = bloque_min.1.max(m.by0);
                let bx1 = bloque_max
                    .0
                    .min(m.bx0.saturating_add(m.columnas as i32 - 1));
                let by1 = bloque_max
                    .1
                    .min(m.by0.saturating_add(m.filas as i32 - 1));
                if bx0 > bx1 || by0 > by1 {
                    return;
                }
                let col0 = (bx0 - m.bx0) as usize;
                let col1 = (bx1 - m.bx0) as usize;
                for by in by0..=by1 {
                    // Las celdas de una fila son contiguas en `offsets`:
                    // su unión es un solo tramo de `indices`, con el
                    // mismo orden de visita que celda por celda.
                    let base = (by - m.by0) as usize * m.columnas;
                    let ini = m.offsets[base + col0] as usize;
                    let fin = m.offsets[base + col1 + 1] as usize;
                    for &idx in &m.indices[ini..fin] {
                        ev.evaluar(idx, &entidades[idx]);
                    }
                }
            }
            CubosTickBase::Mapa(cubos) => {
                for by in bloque_min.1..=bloque_max.1 {
                    for bx in bloque_min.0..=bloque_max.0 {
                        if let Some(v) = cubos.get(&(bx, by)) {
                            for &idx in v {
                                ev.evaluar(idx, &entidades[idx]);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Índice espacial del tick: una sola malla o una malla por bando
/// (para que una torreta no recorra entidades de su propio bando).
struct CubosTick {
    lado: i32,
    unico: Option<CubosTickBase>,
    por_bando: Vec<(u32, CubosTickBase)>,
}

impl CubosTick {
    #[cfg(test)]
    fn nuevo(entidades: &[Entidad]) -> Self {
        let lado = lado_cubos(entidades);
        let mut pool = Vec::new();
        CubosTick {
            lado,
            unico: Some(CubosTickBase::nuevo_con(entidades, lado, |_| true, &mut pool)),
            por_bando: Vec::new(),
        }
    }

    /// Con pocos bandos (≤4) se construye una malla por bando y cada
    /// consulta con `bando_origen` excluye la propia; con más bandos
    /// se conserva la malla única para no multiplicar la construcción.
    fn nuevo_por_bando(
        entidades: &[Entidad],
        claves: &ClavesElegir,
        pool: &mut Vec<MallaCubos>,
    ) -> Self {
        if claves.equipos.is_empty() || claves.equipos.len() > 4 {
            let lado = lado_cubos(entidades);
            return CubosTick {
                lado,
                unico: Some(CubosTickBase::nuevo_con(
                    entidades,
                    lado,
                    |i| claves.puede_elegirse(i, entidades),
                    pool,
                )),
                por_bando: Vec::new(),
            };
        }
        let lado = lado_cubos(entidades);
        let mut por_bando = Vec::with_capacity(claves.equipos.len() + 1);
        for id in 0..claves.equipos.len() as u32 {
            if claves.equipo_ids.iter().any(|&b| b == id) {
                por_bando.push((
                    id,
                    CubosTickBase::nuevo_con(
                        entidades,
                        lado,
                        |i| {
                            claves.equipo_ids.get(i).copied() == Some(id)
                                && claves.puede_elegirse(i, entidades)
                        },
                        pool,
                    ),
                ));
            }
        }
        if claves.equipo_ids.iter().any(|&b| b == u32::MAX) {
            por_bando.push((
                u32::MAX,
                CubosTickBase::nuevo_con(
                    entidades,
                    lado,
                    |i| {
                        claves.equipo_ids.get(i).copied() == Some(u32::MAX)
                            && claves.puede_elegirse(i, entidades)
                    },
                    pool,
                ),
            ));
        }
        CubosTick {
            lado,
            unico: None,
            por_bando,
        }
    }

    /// Regresa las mallas al pool del mundo para reutilizarlas el
    /// siguiente tick sin volver a asignar.
    fn devolver(self, pool: &mut Vec<MallaCubos>) {
        if let Some(base) = self.unico {
            base.devolver(pool);
        }
        for (_, base) in self.por_bando {
            base.devolver(pool);
        }
    }

    #[inline(always)]
    fn lado(&self) -> i32 {
        self.lado
    }

    #[inline(always)]
    fn filtra_por_bando(&self) -> bool {
        self.unico.is_none()
    }

    #[inline(always)]
    fn evaluar_en_rango<F: Fn(&Entidad) -> bool>(
        &self,
        bloque_min: (i32, i32),
        bloque_max: (i32, i32),
        excluir_bando: Option<u32>,
        ev: &mut EvalCercano<'_, F>,
        entidades: &[Entidad],
    ) {
        if let Some(base) = &self.unico {
            base.evaluar_en_rango(bloque_min, bloque_max, ev, entidades);
            return;
        }
        for (bando, base) in &self.por_bando {
            if Some(*bando) == excluir_bando {
                continue;
            }
            base.evaluar_en_rango(bloque_min, bloque_max, ev, entidades);
        }
    }
}





/// Claves por tick para `elegir_cercano`: firmas de `def` y bando
/// internado a un entero por índice de entidad. Evita recalcular la
/// firma y hacer memcmp del equipo por cada candidato de cada consulta.
#[derive(Default)]
struct ClavesElegir {
    def_firmas: Vec<u64>,
    equipo_ids: Vec<u32>,
    equipos: Vec<String>,
    /// Nombre registrado por ranura para entidades sin `def` (compat
    /// saves v7): solo las pocas entidades con nombre entran al mapa,
    /// no una fila por entidad.
    nombres_entidad: FastMap<usize, String>,
}

impl ClavesElegir {
    #[cfg(test)]
    fn nuevo(entidades: &[Entidad]) -> Self {
        Self::nuevo_con_nombres(entidades, None)
    }

    #[cfg(test)]
    fn nuevo_con_nombres(entidades: &[Entidad], nombres: Option<&HashMap<String, Id>>) -> Self {
        Self::nuevo_con_equipos(entidades, nombres, &HashMap::new())
    }

    #[cfg(test)]
    fn nuevo_con_equipos(
        entidades: &[Entidad],
        nombres: Option<&HashMap<String, Id>>,
        equipos: &HashMap<String, String>,
    ) -> Self {
        let mut claves = Self::default();
        claves.reiniciar(entidades, nombres, equipos);
        claves
    }

    /// Refresca las claves del tick reutilizando la capacidad de los
    /// vectores entre ticks. El mapa `equipos` es el del contenido;
    /// un bando ausente es su propio equipo.
    fn reiniciar(
        &mut self,
        entidades: &[Entidad],
        nombres: Option<&HashMap<String, Id>>,
        equipos: &HashMap<String, String>,
    ) {
        self.def_firmas.clear();
        self.equipo_ids.clear();
        self.equipos.clear();
        self.nombres_entidad.clear();
        let hay_sin_def = entidades.iter().any(|e| e.def.is_none());
        let por_id: FastMap<Id, &str> = if hay_sin_def {
            nombres
                .map(|mapa| mapa.iter().map(|(n, id)| (*id, n.as_str())).collect())
                .unwrap_or_default()
        } else {
            FastMap::default()
        };
        for (i, e) in entidades.iter().enumerate() {
            if hay_sin_def
                && e.def.is_none()
                && let Some(nombre) = por_id.get(&e.id)
            {
                self.nombres_entidad.insert(i, (*nombre).to_string());
            }
            self.def_firmas.push(e.def.as_deref().map_or(0, firma_cadena));
            // Las mallas y cachés de elegibilidad agrupan por el equipo
            // explícito del manifiesto: los bandos aliados comparten
            // ranura y se excluyen entre sí como propios.
            let id = if let Some(bando) = e.bando.as_deref() {
                let equipo = equipos.get(bando).map(String::as_str).unwrap_or(bando);
                if let Some(pos) = self.equipos.iter().position(|b| b == equipo) {
                    pos as u32
                } else {
                    let pos = self.equipos.len() as u32;
                    self.equipos.push(equipo.to_string());
                    pos
                }
            } else {
                u32::MAX
            };
            self.equipo_ids.push(id);
        }
    }

    /// Nombre del equipo internado para la ranura `i` sin clonar el
    /// `String` de la entidad: el bloque de torretas lo necesita en cada
    /// punto y un `clone` por torreta y tick asignaba de más.
    fn equipo_de_indice(&self, i: usize) -> Option<&str> {
        let id = *self.equipo_ids.get(i)?;
        if id == u32::MAX {
            None
        } else {
            self.equipos.get(id as usize).map(|b| b.as_str())
        }
    }

    fn id_equipo(&self, equipo: &str) -> Option<u32> {
        // Fast path: los llamadores del paso toman el `&str` de
        // `equipo_de_indice` (mismo buffer que `self.equipos`); comparar
        // puntero y largo evita un `memcmp` por consulta.
        for (i, b) in self.equipos.iter().enumerate() {
            if b.len() == equipo.len() && std::ptr::eq(b.as_ptr(), equipo.as_ptr()) {
                return Some(i as u32);
            }
        }
        self.equipos
            .iter()
            .position(|b| b == equipo)
            .map(|i| i as u32)
    }

    ///`elegir_cercano` solo puede elegir por def o, sin def, por nombre
    /// registrado: un cuerpo sin def ni nombre nunca pasa la membresía de
    /// la whitelist. Los cubos del tick lo omiten y ahorran evaluarlo en
    /// cada consulta.
    fn puede_elegirse(&self, i: usize, entidades: &[Entidad]) -> bool {
        entidades.get(i).is_some_and(|e| e.def.is_some() || e.bando.is_some())
            || self.nombres_entidad.contains_key(&i)
    }
}

struct EvalCercano<'a, F: Fn(&Entidad) -> bool> {
    en: &'a [String],
    firmas_en: [u64; 8],
    en_corta: bool,
    def_firmas: Option<&'a [u64]>,
    nombres_entidad: Option<&'a FastMap<usize, String>>,
    equipo_ids: Option<&'a [u32]>,
    equipo_id_origen: Option<u32>,
    bando_origen: Option<&'a str>,
    bando_filtrado: bool,
    politica_blanco: PoliticaBlanco,
    self_id: Id,
    excluir: &'a [Id],
    origen: (i32, i32),
    radio2: Option<i64>,
    dominios_ataque: Option<u64>,
    nombres: &'a HashMap<String, Id>,
    visible: &'a F,
    mejor: Option<(i64, usize, Id)>,
}

impl<'a, F: Fn(&Entidad) -> bool> EvalCercano<'a, F> {
    #[inline(always)]
    fn evaluar(&mut self, idx: usize, e: &Entidad) {
        if e.id == self.self_id || (!self.excluir.is_empty() && self.excluir.contains(&e.id)) {
            return;
        }
        // El pasajero suspendido no es elegible ni con barrido completo;
        // un cuerpo `sin_blanco` tampoco es blanco de nadie.
        if matches!(e.ubicacion, Ubicacion::DentroDe(_)) || e.sin_blanco {
            return;
        }
        // Filtro de dominio (máscara de bits) antes de distancia y
        // whitelist: descarta candidatos baratos que jamás podrían
        // ser blanco de este ataque.
        if !admite_dominio_ataque(self.dominios_ataque, e.dominios) {
            return;
        }
        // Membresía por bando se calcula una sola vez y se reutiliza
        // tanto en el descarte temprano (sin `def`) como en la
        // elegibilidad final.
        let bando_elegible = en_contiene_bando(self.en, e.bando.as_deref());
        // Sin `def`, la elegibilidad depende del nombre registrado o de
        // una entrada `bando:<nombre>`: se descarta antes de medir
        // distancia.
        if e.def.is_none() {
            let por_nombre = match self.nombres_entidad {
                Some(nombres) => match nombres.get(&idx).map(String::as_str) {
                    Some(nombre) => {
                        let f = firma_cadena(nombre);
                        if self.en_corta {
                            self.firmas_en
                                .iter()
                                .zip(self.en.iter())
                                .any(|(firma, en)| *firma == f && en == nombre)
                        } else {
                            en_contiene_ordenada(self.en, nombre, f)
                        }
                    }
                    None => false,
                },
                None => self
                    .nombres
                    .iter()
                    .find(|(_, id)| **id == e.id)
                    .is_some_and(|(n, _)| self.en.iter().any(|en| en == n)),
            };
            if !(por_nombre || bando_elegible) {
                return;
            }
        }
        if !self.bando_filtrado {
            let mismo = match (self.equipo_ids, self.equipo_id_origen, self.bando_origen) {
                (Some(ids), Some(id_origen), _) => ids
                    .get(idx)
                    .copied()
                    .is_some_and(|id| id != u32::MAX && id == id_origen),
                // Sin claves no hay mapa de equipos (pruebas); el
                // paso real siempre trae claves y compara ids de equipo.
                (_, _, Some(bando)) => e.bando.as_deref() == Some(bando),
                _ => false,
            };
            let admite = match self.politica_blanco {
                PoliticaBlanco::Hostiles => !mismo,
                PoliticaBlanco::Aliados => mismo,
                PoliticaBlanco::Todos => true,
            };
            if !admite {
                return;
            }
        }
        let dx = e.pos.x as i64 - self.origen.0 as i64;
        let dy = e.pos.y as i64 - self.origen.1 as i64;
        let dist2 = dx * dx + dy * dy;
        if self.radio2.is_some_and(|r2| dist2 > r2) {
            return;
        }
        // La visibilidad (raycast LOS) se evalúa al final y solo
        // si este candidato puede ganar: con (dist2, índice) ya
        // empatado o peor que el mejor, la comparación lexicográfica
        // nunca lo elegiría — mismo elegido, sin pagar el raycast
        // por cada candidato de la ventana.
        if let Some((md, mi, _)) = self.mejor
            && (dist2 > md || (dist2 == md && idx >= mi))
        {
            return;
        }
        // Distancia/radio y guard van antes de la elegibilidad: son
        // filtros puros y más baratos que recorrer la whitelist.
        let elegible = bando_elegible
            || match &e.def {
                Some(def) if self.en_corta => {
                    let f = match self.def_firmas {
                        Some(firmas) => firmas.get(idx).copied().unwrap_or(0),
                        None => firma_cadena(def),
                    };
                    self.firmas_en
                        .iter()
                        .zip(self.en.iter())
                        .any(|(firma, n)| *firma == f && n == def)
                }
                // Las listas largas se ordenan al nacer/cargar el cuerpo:
                // búsqueda binaria en vez de recorrer 100+ nombres por
                // candidato (las listas cortas usan firmas_en).
                Some(def) => {
                    let f = self
                        .def_firmas
                        .map(|firmas| firmas.get(idx).copied().unwrap_or(0))
                        .unwrap_or_else(|| firma_cadena(def));
                    en_contiene_ordenada(self.en, def, f)
                }
                // Sin `def`: la membresía por nombre/bando ya se comprobó
                // antes de la distancia (solo queda el guard/radio/LOS).
                None => true,
            };
        if !elegible {
            return;
        }
        if !(self.visible)(e) {
            return;
        }
        let gana = match self.mejor {
            None => true,
            Some((md, mi, mid)) => {
                dist2 < md
                    || (dist2 == md && (idx < mi || (idx == mi && e.id.0 < mid.0)))
            }
        };
        if gana {
            self.mejor = Some((dist2, idx, e.id));
        }
    }
}

type CubosQuery<'a> = (&'a CubosTick, (i32, i32), Option<i32>);


/// Hecho del mundo: suceso con sus actores, interno al paso.
/// La `Noticia` es su proyección pública (tipo + id, sin daño ni
/// agresor). El bus existe para que las capas de reacción/IA consuman
/// hechos sin que el motor conozca la política del contenido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Hecho {
    Dano {
        victima: Id,
        agresor: Option<Id>,
        cantidad: i32,
        canal: Option<String>,
        /// Cara golpeada derivada del rumbo y la procedencia del daño;
        /// `None` si el golpe no tenía dirección o el cuerpo no gira.
        cara: Option<CaraImpacto>,
    },
    Cura {
        victima: Id,
        agresor: Option<Id>,
        /// Vida realmente recuperada (0 si ya estaba al tope o por encima).
        cantidad: i32,
        /// Vida resultante tras la curación.
        hp: i32,
        /// Tope efectivo de vida con el equipo/efectos vigentes.
        hp_max: Option<i32>,
    },
    Muerte {
        victima: Id,
        agresor: Option<Id>,
    },
    Aparicion {
        id: Id,
    },
    Disparo {
        tirador: Id,
    },
    FinRuta {
        id: Id,
    },
}



/// Resultado de `Mundo::linea_vista`: consulta pública de línea de
/// visión con coste de atenuación. Solo lectura y determinista en
/// enteros; no altera el mundo ni viaja en el save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineaVista {
    /// `true` si todas las celdas muestreadas pasan `ve` y, si se dio
    /// presupuesto, el coste acumulado no lo supera.
    pub visible: bool,
    /// Suma de `costo_vista` de las celdas visibles recorridas: excluye
    /// el origen e incluye el destino (o la última celda visible antes de
    /// un bloqueo). La celda que bloquea por `!ve` **no** se cobra; la
    /// celda que agota o supera el presupuesto **sí** queda incluida en
    /// `costo`. Satura a `i32`.
    pub costo: i32,
    /// Presupuesto restante tras descontar `costo`, acotado a `>= 0`
    /// (`None` si la consulta no declaró presupuesto).
    pub restante: Option<i32>,
}

/// Noticia del mundo: un evento que el mundo
/// encoló — muerte de un cuerpo, aparición por cron/construcción o
/// fin de ruta. El anillo vive en el mundo (tope 64) y viaja en el
/// save v19; los seq son monótonos del mundo entero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Noticia {
    pub seq: u64,
    pub tick: u64,
    /// Tipo discreto; el estado lo publica como dato. Los del
    /// motor son `muerte`/`aparicion`/`fin_ruta`; el contenido
    /// declara los suyos vía la acción de cron `noticia`.
    pub tipo: String,
    /// Id numérico del actor principal de la noticia.
    pub id: u64,
    /// Dato deliberado del emisor (p. ej. el nivel de clima nuevo);
    /// 0 cuando no aplica.
    pub valor: i64,
}

const NOTICIA_TOPE: usize = 64;

/// Acción de celda ya compilada: el faro resolvió ids canónicos
/// y coordenadas; el runtime solo ejecuta contra el registro sparse. El
/// barrido `SetTiles` nunca recorre el mapa: solo celdas tocadas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccionCelda {
    VarCelda {
        x: i32,
        y: i32,
        var: String,
        op: VarOp,
        valor: i64,
        /// Capa de la pila; ausente = cima.
        entrada: Option<u16>,
    },
    SetTile {
        x: i32,
        y: i32,
        tile: u16,
        /// Capa de la pila; ausente = cima.
        entrada: Option<u16>,
    },
    SetTiles {
        si_tile: u16,
        tile: u16,
        /// Capa que barre; ausente = cima.
        entrada: Option<u16>,
    },
}

/// Área de una acción de contenido, ya en unidades 1024: el
/// `dx`/`dy`/`radio` del vocabulario compartido vienen en celdas y el
/// faro los convierte. El centro es el asiento declarado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccionArea {
    pub dx: i32,
    pub dy: i32,
    pub radio: i32,
    pub danio: i32,
    /// Canal del daño; `None` = neutro.
    pub canal: Option<String>,
}

/// Acción de evento reducida al subset que MVS-R evalúa. El descriptor
/// compartido (`GameAction`) ya pasó por el faro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AccionEvento {
    AddVar {
        var: String,
        value: i64,
    },
    /// `add_var` con scope propio: suma a la var homónima de la
    /// entidad sujeto del hecho (el tirador en `disparo`); si esa
    /// entidad no declara la var, la regla no le aplica nada.
    AddVarActor {
        var: String,
        value: i64,
    },
    Celda(AccionCelda),
    Area(AccionArea),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReglaEventoRuntime {
    pub(crate) cuando: Evento,
    pub(crate) acciones: Vec<AccionEvento>,
}

/// Efecto de ítem compilado al subset realtime. `give_vars` ya viene
/// ordenado por clave para que dos cargas produzcan el mismo runtime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRuntime {
    pub da_var: Vec<(String, i64)>,
    /// Curación de hp que aplica el ítem; 0 = no cura.
    pub heal: i32,
    /// Tags de contenido: los filtros de contenedor los leen.
    pub tags: Vec<String>,
    /// Dimensiones de capacidad: `masa`/`volumen`/…
    pub dimensiones: HashMap<String, u32>,
    /// Modificadores de stats al equipar, en el orden declarado.
    pub modificadores: Vec<Modificador>,
    /// Ataque que el ítem aporta al equiparse; necesita un slot
    /// con `emisor` para volverse torreta.
    pub ataque: Option<AtaqueDef>,
    /// Capas de absorción que el ítem aporta al estar equipado.
    pub capas: Vec<CapaDef>,
}

/// Restricción de cercanía declarada por un ítem: hay que estar a
/// `radio` celdas de una entidad libre de alguna de las defs, o
/// embarcado en ella, para poder usarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CercaniaItem {
    pub(crate) defs: Vec<String>,
    pub(crate) radio: u32,
}

impl CercaniaItem {
    pub(crate) fn admite_def(&self, def: &str) -> bool {
        self.defs.iter().any(|d| d == def)
    }
}

impl ItemRuntime {
    pub fn desde(def: &ItemDef) -> Self {
        let mut da_var: Vec<(String, i64)> = def
            .da_var
            .iter()
            .map(|(var, delta)| (var.clone(), *delta as i64))
            .collect();
        da_var.sort_by(|a, b| a.0.cmp(&b.0));
        Self {
            da_var,
            heal: def.heal as i32,
            tags: def.tags.clone(),
            dimensiones: def.dimensiones.clone(),
            modificadores: def.modificadores.clone(),
            ataque: def.ataque.clone(),
            capas: def.capas.clone(),
        }
    }
}

/// Stats efectivos de un cuerpo: base + modificadores de los
/// ítems equipados + efecto del tile. No se guardan: se recalculan y el
/// save conserva la base declarada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estadisticas {
    pub vel_max: i32,
    pub agilidad: i32,
    pub fric: i32,
    /// `None` = sin tope (inmortal); un modificador no lo inventa.
    pub hp_max: Option<i32>,
    pub radio: i32,
}

/// Tabla densa de paso por dominios: `pasa` responde celda a celda y
/// `clara` (bitset) resume si la ventana 3x3 alrededor de la celda pasa,
/// que es el predicado de `recta_pasa`; se guardan juntas para que toda
/// invalidación de `pasa` invalide también `clara`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TablaPaso {
    pasa: Vec<bool>,
    clara: Vec<u64>,
    /// Costo de entrar por celda (0 = bloqueada); vacío si el mapa
    /// excede el tope de memoria para la tabla de costos.
    costos: Vec<u32>,
}



/// Buffers de trabajo reutilizados entre ticks (no son estado del
/// mundo: `Clone`/`PartialEq` los tratan como vacíos para no contaminar
/// la semántica ni el coste de clonar/comparar un mundo). Se sacan con
/// `mem::take` al entrar en `paso_interno` y se devuelven al salir.
#[derive(Default)]
struct ScratchTick {
    tabla_ids: TablaIds,
    claves: ClavesElegir,
    cubos_pool: Vec<MallaCubos>,
    destino_ruta: Vec<Option<(i32, i32)>>,
    destino_camino: Vec<Option<(i32, i32)>>,
    destino_ia_map: Vec<Option<(i32, i32)>>,
    destino_campo: Vec<Option<(i32, i32)>>,
    trabajos_campo: Vec<(usize, Pos, u64, i32, (i32, i32))>,
    sep: Vec<navegacion::CuerpoSep>,
    sep_empuje: Vec<(i64, i64)>,
    sep_cabezas: Vec<u32>,
    sep_siguiente: Vec<u32>,
    sep_radios: Vec<u32>,
    sep_toca: Vec<u32>,
    sep_geom: Option<(u32, usize, usize, i64, i64)>,
}

impl Clone for ScratchTick {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for ScratchTick {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for ScratchTick {}

impl std::fmt::Debug for ScratchTick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ScratchTick")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mundo {
    pub(crate) tick: u64,
    pub(crate) semilla: u64,
    pub(crate) entidades: Vec<Entidad>,
    /// Impulsos de retroceso vivos (id -> velocidad extra en
    /// miliceldas/tick): transitorio en memoria, NO viaja en el save
    /// (un brinco a mitad de partida grabada se pierde al recargar,
    /// como el foco transitorio). Decae en la fase de movimiento.
    pub(crate) empuje_pendiente: HashMap<Id, (i32, i32)>,
    pub(crate) proyectiles: Vec<Proyectil>,
    pub(crate) plantillas_proy: Vec<ProyectilDef>,
    rng: Rng,
    pub(crate) siguiente_id: u32,
    /// Nombre declarado en el spawn → id numérico; el steering lo usa.
    pub(crate) nombres: HashMap<String, Id>,
    mapa: Option<Mapa>,
    /// Catálogo de tiles del manifiesto: contenido, no estado persistido.
    tiles: TileCatalog,
    /// Caché densa de paso/vista por id de tile (derivada de `tiles`).
    tile_pasa: Vec<Option<u64>>,
    tile_vista: Vec<Option<u64>>,
    /// Coste de entrar por id de tile (derivado de `tiles` en `con_tiles`).
    tile_costos: Vec<Option<u32>>,
    /// Mismo coste en tabla densa de id `u16` (None/ausente = 1024) para
    /// el llenado caliente de `TablaPaso` sin Option ni bounds check.
    tile_costos_denso: Vec<u32>,
    /// Modificadores de efecto por id de tile: evitan resolver el
    /// `TileDef` del BTreeMap en las stats efectivas por cuerpo. Es el
    /// juego de los cuerpos que caminan; el coste de A* sale de aquí.
    tile_efecto_mods: Vec<Box<[Modificador]>>,
    /// Igual, pero el juego de los cuerpos `avanza`
    /// (`TileEfecto::vel_max_avanza`); sin ese campo en el tile,
    /// idéntico a `tile_efecto_mods`.
    tile_efecto_mods_avanza: Vec<Box<[Modificador]>>,
    /// Por id de tile: su efecto es `solo_avanza` (solo cuerpos con
    /// ruedas/casco lo sienten; ver `TileEfecto::solo_avanza`).
    tile_efecto_solo_avanza: Vec<bool>,
    /// Por id de tile: máscara de dominios que exige el efecto (0 = sin
    /// filtro; ver `TileEfecto::dominios`). Mismo dimensionado `max_id`
    /// que el resto de tablas `tile_efecto_*`; un cuerpo fuera de la
    /// máscara ignora el efecto y paga coste neutro en A*.
    tile_efecto_dominios: Vec<u64>,
    /// ¿Algún tile declara modificadores de efecto?
    hay_efecto_tiles: bool,
    /// ¿Algún tile modifica `Stat::Radio`? Si no, el radio efectivo
    /// de un cuerpo sin equipo/efectos es su radio base (fast path de
    /// los chequeos de nacimiento).
    hay_efecto_radio: bool,
    /// ¿Alguna regla global declara un modificador de `Stat::Radio`?
    /// Si no, el fast path de radio no escanea `modificadores_globales`.
    hay_global_radio: bool,
    /// Modificadores globales del manifiesto: reglas de ambiente que
    /// el contenido declara con condición sobre vars globales y se
    /// aplican a las stats efectivas de los cuerpos que `aplica` y
    /// `bandos` admiten. Contenido, no estado; se rehidrata del
    /// manifiesto y no viaja en el save.
    pub(crate) modificadores_globales: Vec<ModificadorGlobal>,
    /// Máscara de reglas globales activas del tick (bit i = regla i).
    /// Se evalúa una vez tras el cron y se invalida en el cron
    /// siguiente; runtime, no viaja en el save.
    pub(crate) globales_activas: std::cell::Cell<Option<u64>>,
    /// Estado vivo de casillas tocadas; la clave es la celda y la
    /// entrada de la pila, con la cima como comportamiento por
    /// omisión. Una capa inferior no duplica la física: `solidos` sigue
    /// leyendo la cima.
    casillas: BTreeMap<(i32, i32, u16), CasillaRuntime>,
    /// Drops por celda: sparse; la clave es la celda y las pilas
    /// van ordenadas por ítem. No son entidades: no entran al censo,
    /// al tick ni al render de cuerpos.
    pub(crate) drops: BTreeMap<(i32, i32), Vec<ItemStack>>,
    /// Definiciones y estado de las vars globales. Las
    /// defs son del contenido; el estado viaja en el save.
    pub(crate) vars_globales_def: HashMap<String, VarDef>,
    pub(crate) vars: HashMap<String, i64>,
    /// Defs de stocks por bando: `bando -> var -> VarDef`.
    pub(crate) stocks_def: HashMap<String, HashMap<String, VarDef>>,
    /// Estado de los stocks por bando; viaja en el save.
    pub(crate) stocks: HashMap<String, HashMap<String, i64>>,
    /// Equipos declarados en el manifiesto (`bando -> equipo`).
    /// Contenido, no viaja en el save; ausente = cada bando es su propio
    /// equipo. Separa la alianza de combate/percepción de la identidad de
    /// jugador (`bando`) que manda en stock, sesión y autoridad.
    pub(crate) equipos: HashMap<String, String>,
    /// Recetas de producción por def de productor; contenido,
    /// no viaja en el save.
    /// Defs de spawn declarados (xnom key = id del spawn/def) con su
    /// cuerpo completo. Sustenta `Orden::Engendrar` y el cron;
    /// no es contenido persistido.
    pub(crate) spawn_defs: HashMap<String, Cuerpo>,
    /// Huella del manifiesto del que nació este mundo: el save la viaja
    /// y `cargar_sobre` la verifica contra
    /// el manifiesto destino. Vacía en mundos de test/manual.
    pub(crate) manifiesto_hash: String,
    /// Reglas del cron del manifiesto: se aplican al inicio de
    /// cada paso; el contenido es la única fuente. No viaja en el save.
    pub(crate) cron: Vec<CronEntry>,
    /// Tick en que el cron ya se aplicó; evita duplicarlo cuando el
    /// driver lo llama antes del paso. Runtime: no viaja en el save.
    pub(crate) cron_aplicado: Option<u64>,
    /// El camino declarado por el juego: vacío = sin camino.
    /// No es estado; viaja de la mano del mapa (el manifiesto lo manda).
    pub(crate) ruta: Vec<Pos>,
    /// Anillo de noticias del mundo. Runtime:
    /// nunca viaja en el save; `seq` es global y monótona.
    noticias: VecDeque<Noticia>,
    seq_noticias: u64,
    /// Hechos del paso: se acumulan y se drenan al final del
    /// tick; no viajan en el save (el mundo no se guarda a media fase).
    hechos: Vec<Hecho>,
    /// Efectos transitorios para los drivers: no viajan en
    /// el save, como `Noticia`; se drenan después de cada tick.
    pub(crate) efectos: VecDeque<crate::efectos::Effect>,
    /// Último fin observado: evita repetir el efecto en cada tick.
    pub(crate) ultimo_fin: Option<crate::efectos::FinEstado>,
    /// Revisión monótona de la sesión: sube con
    /// cualquier mutación observable del mundo. No viaja en el save;
    /// calculada por `Agencia` sobre la `Foto` del mundo.
    revision: u64,
    foto: crate::agencia::Foto,
    /// Asiento declarado por el manifiesto: el cuerpo
    /// que maneja el humano. Lo cablea el faro; sin él no hay ofertas
    /// `avatar`.
    asiento: Option<Id>,
    /// Actores controlados por un cliente externo: la IA
    /// interna no decide por ellos. Runtime/sesión; no viaja en el save.
    externos: BTreeSet<Id>,
    /// Reglas de evento ya compiladas al runtime. El
    /// descriptor compartido se valida en el faro; aquí solo queda lo
    /// que este motor sabe ejecutar.
    pub(crate) eventos: Vec<ReglaEventoRuntime>,
    /// Efectos de ítems compilados al runtime local (Containers 2).
    pub(crate) items: HashMap<String, ItemRuntime>,
    /// Usos dirigidos declarados por los ítems; contenido, no
    /// estado: se rehidrata del manifiesto.
    pub(crate) usos: HashMap<String, UsoDef>,
    /// Efectos temporales que los ítems aplican al consumirse; contenido,
    /// no estado: se rehidrata del manifiesto.
    pub(crate) efectos_item: HashMap<String, EfectoDef>,
    /// Restricciones de cercanía de ítems; contenido, no estado.
    pub(crate) cercania_item: HashMap<String, CercaniaItem>,
    /// Tags por nombre del manifiesto; se re-deriva al cargar.
    pub(crate) tags_spawn: HashMap<String, Vec<String>>,
    /// Bandas declaradas; `None` = sin bandas (think cada tick).
    pub(crate) bandas: Option<BandasConfig>,
    /// Campos de flujo cacheados: distancia BFS desde un
    /// destino, por (dominios, celda, época de anclados). Runtime
    /// puro: no viaja en el save y se invalida al cambiar el terreno
    /// o el conjunto de anclados.
    campos_flujo: FastMap<(u64, i32, i32, u64, i32), Vec<u32>>,
    campos_orden: VecDeque<(u64, i32, i32, u64, i32)>,
    campos_epoch: u64,
    /// Época interna de anclados para las cachés de navegación que
    /// dependen de ellos. Los cambios locales de terreno no la suben:
    /// parchean/invalidan esas cachés por celda o bloque.
    anclas_epoch: u64,
    /// Contadores de medición de navegación (L0/L1 de escala):
    /// construcciones de campo, llamadas a `destino_navegable` y
    /// aciertos/fallos de recta. Solo lectura para diagnóstico;
    /// no entran a la Foto, al save ni al replay.
    stats_campos: std::cell::Cell<u64>,
    stats_navegable: std::cell::Cell<u64>,
    stats_recta_llamadas: std::cell::Cell<u64>,
    stats_recta_pasa: std::cell::Cell<u64>,
    /// Navegación gruesa por bloques de 16×16 (escala L2): tabla de
    /// bloques transitables por (dominios, radio, época) y campos BFS
    /// por bloque destino, ambos derivados del terreno y acotados por
    /// bytes en caché. Reemplazan al campo fino global en el steering
    /// (el fino queda para `campo_hacia`/`camino_hacia` de clientes).
    bloques_pasa: std::cell::RefCell<FastMap<(u64, i32, u64), (Vec<bool>, Vec<u32>)>>,
    bloques_pasa_orden: std::cell::RefCell<VecDeque<(u64, i32, u64)>>,
    bloques_pasa_bytes: std::cell::Cell<usize>,
    campos_bloque: std::cell::RefCell<FastMap<(u64, i32, i32, u64, i32), Vec<u32>>>,
    campos_bloque_orden: std::cell::RefCell<VecDeque<(u64, i32, i32, u64, i32)>>,
    campos_bloque_bytes: std::cell::Cell<usize>,
    /// Tabla densa de visibilidad por (máscara vista, física): bits por
    /// celda, construida una vez y reutilizada por cada LOS del tick.
    vistas_tabla: std::cell::RefCell<FastMap<(u64, bool), Vec<u64>>>,
    /// Bordes entre bloques: máscara de filas/columnas del borde con un
    /// par de celdas pasables adyacentes (portal real). La máscara es
    /// independiente de `cerca_de`, así que un acierto de caché elige
    /// siempre el mismo portal que un recálculo fresco.
    bordes_conectados: std::cell::RefCell<
        FastMap<(i32, i32, i32, i32, u64, u64, i32, bool), u32>,
    >,
    borde_denso: std::cell::RefCell<BordeDensoCache>,
    /// Máscara por (dominios, radio) de celdas cuyo disco de radio
    /// cabe en la tabla de paso (mismo disco exacto que el A*): se
    /// construye una vez por radio en vez de repetir `disco_ok_en`
    /// en cada borde o cada celda de bloque.
    pasa_disco: std::cell::RefCell<FastMap<(u64, i32), Vec<bool>>>,
    /// Campos locales de ventana (bloque destino ±1) para el tramo
    /// final exacto dentro del bloque.
    campos_locales: std::cell::RefCell<FastMap<(u64, i32, i32, u64, i32), (i32, i32, Vec<u32>)>>,
    campos_locales_orden: std::cell::RefCell<VecDeque<(u64, i32, i32, u64, i32)>>,
    campos_locales_bytes: std::cell::Cell<usize>,
    /// Segmentos de `camino_local_ponderado` ya resueltos, por par
    /// exacto de celdas: las rutas de un ejercito comparten tramos
    /// (las entradas de bloque se repiten entre ordenes).
    segmentos_camino: std::cell::RefCell<
        FastMap<(i32, i32, i32, i32, u64, i32, u64), Vec<Pos>>,
    >,
    segmentos_camino_orden: std::cell::RefCell<VecDeque<(i32, i32, i32, i32, u64, i32, u64)>>,
    segmentos_camino_bytes: std::cell::Cell<usize>,
    stats_bloques: std::cell::Cell<u64>,
    stats_locales: std::cell::Cell<u64>,
    /// Construcciones de navegación gastadas en el paso corriente
    /// (presupuesto determinista en unidades de trabajo, L2).
    stats_presupuesto: std::cell::Cell<u64>,
    /// Tablas de paso por dominios para el BFS de campos: dependen
    /// solo del terreno (tiles + casillas), no de los anclados, así
    /// que sobreviven a la época de anclados. `invalidar_celda` las
    /// parchea en sitio en la celda cambiada; `invalidar_campos` las
    /// vacía como fallback de carga/cambio masivo. RefCell porque
    /// `construir_campo` recibe `&self`.
    pasa_tablas: std::cell::RefCell<FastMap<u64, TablaPaso>>,
    /// Profundidad viva de `aplicar_area_bando` en esta pila:
    /// la cadena área→muerte→área es síncrona y sin
    /// cota desbordaba la pila con contenido cíclico. Invariante
    /// del motor, no primitiva de autor.
    profundidad_area: u32,
    /// Scratch reutilizable del tick (ver `ScratchTick`).
    scratch_tick: ScratchTick,
}

/// Daño tras el falloff: sin falloff es el daño pleno; con
/// falloff interpola lineal entre el centro (100 %) y el borde
/// (`piso` %). Entero y determinista: el redondeo es hacia abajo,
/// así que un daño chico en el borde puede redondear a cero.
pub(crate) fn danio_con_falloff(
    danio: i32,
    dist: i64,
    radio: i32,
    falloff: Option<&FalloffArea>,
) -> i32 {
    let Some(falloff) = falloff else {
        return danio;
    };
    if radio <= 0 || danio <= 0 {
        return danio;
    }
    let piso = falloff.piso.clamp(0, 100) as i64;
    let dist = dist.clamp(0, radio as i64);
    // Piso exacto de la interpolación lineal, sin truncamientos
    // intermedios: danio * (100*radio - dist*(100-piso)) / (100*radio).
    let numerador = danio as i64 * (100 * radio as i64 - dist * (100 - piso));
    (numerador / (100 * radio as i64)) as i32
}

/// ¿Puede este ataque dañar a un cuerpo con la máscara de dominios
/// dada? Sin máscara declarada, todo es elegible (histórico);
/// con máscara, el blanco debe compartir al menos un bit — su
/// identidad de dominio es su propia máscara de paso. Predicado único:
/// targeting, oferta de
/// agencia y filtro de área consultan esta misma función.
pub(crate) fn admite_bando_ataque_ids(
    politica: PoliticaBlanco,
    bando_origen: Option<u32>,
    bando_objetivo: Option<u32>,
) -> bool {
    match politica {
        PoliticaBlanco::Hostiles => {
            !matches!((bando_origen, bando_objetivo), (Some(a), Some(b)) if a == b)
        }
        PoliticaBlanco::Aliados => {
            matches!((bando_origen, bando_objetivo), (Some(a), Some(b)) if a == b)
        }
        PoliticaBlanco::Todos => true,
    }
}

pub(crate) fn admite_dominio_ataque(mascara: Option<u64>, dominios_blanco: u64) -> bool {
    mascara.is_none_or(|m| dominios_blanco & m != 0)
}

pub(crate) fn isqrt(n: i64) -> i64 {
    if n <= 0 {
        return 0;
    }
    // Semilla por bits: cota superior holgada (x0 ≤ 2·√n), así
    // Newton entero converge en pocas iteraciones al piso exacto.
    // Sin flotantes: el núcleo entero no depende del redondeo f64.
    let bits = 64 - n.leading_zeros();
    let mut x = 1i64 << ((bits + 1) / 2);
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Raíz cuadrada entera (piso exacto) de un `u128`, por Newton entero.
fn isqrt_u128(n: u128) -> u128 {
    if n == 0 {
        return 0;
    }
    let bits = 128 - n.leading_zeros();
    let mut x = 1u128 << bits.div_ceil(2);
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

const ESCALA_PREDICCION: i128 = 1 << 16;

fn punto_predicho(blanco: Pos, vx: i128, vy: i128, t_escalado: i128) -> Pos {
    let x = blanco.x as i128 + vx * t_escalado / ESCALA_PREDICCION;
    let y = blanco.y as i128 + vy * t_escalado / ESCALA_PREDICCION;
    Pos::new(
        x.clamp(i32::MIN as i128, i32::MAX as i128) as i32,
        y.clamp(i32::MIN as i128, i32::MAX as i128) as i32,
    )
}

/// Punto de intercepto de un proyectil balístico contra un blanco que
/// se mueve a velocidad constante. Todo entero (i64/i128), determinista
/// y sin flotantes: resuelve `|(B - O) + V * t|^2 = (v * t)^2` con
/// `t > 0` y devuelve la posición del blanco en el menor instante de
/// impacto; `None` si no hay intercepción (velocidad de proyectil no
/// positiva, discriminante negativo o raíces no positivas). Blanco
/// inmóvil devuelve su posición actual. El caso lineal degenerado
/// (`|V| == v`) se resuelve sin dividir por cero. Asume velocidad
/// constante del blanco y del proyectil: no modela `acel`, `fric` ni
/// `hereda_velocidad`. Las torretas materializadas por ítems equipados
/// usan `predecir: false` por ahora.
pub fn predecir_impacto(
    origen: Pos,
    vel_proyectil: i32,
    blanco_pos: Pos,
    blanco_vel: (i32, i32),
) -> Option<Pos> {
    if vel_proyectil <= 0 {
        return None;
    }
    if blanco_vel == (0, 0) {
        return Some(blanco_pos);
    }
    let dx = blanco_pos.x as i128 - origen.x as i128;
    let dy = blanco_pos.y as i128 - origen.y as i128;
    let vx = blanco_vel.0 as i128;
    let vy = blanco_vel.1 as i128;
    let s = vel_proyectil as i128;
    let c = dx * dx + dy * dy;
    let vv = vx * vx + vy * vy;
    let ss = s * s;
    let p = dx * vx + dy * vy;
    let a = vv - ss;
    if a == 0 {
        // |V| == v: la cuadrática degenera en 2*p*t + c = 0.
        if p >= 0 {
            return None;
        }
        let t_escalado = c * ESCALA_PREDICCION / (-2 * p);
        return Some(punto_predicho(blanco_pos, vx, vy, t_escalado));
    }
    // Discriminante/4 = v^2 * |D|^2 - (D x V)^2 >= 0.
    let ss_c = (ss as u128).checked_mul(c as u128)?;
    let cruz = dx * vy - dy * vx;
    let cruz_abs = cruz.unsigned_abs();
    let cruz2 = cruz_abs.checked_mul(cruz_abs)?;
    let disc4 = ss_c.checked_sub(cruz2)?;
    let raiz = isqrt_u128(disc4);
    let resto = disc4 - raiz * raiz;
    let denom_raiz = raiz * 2 + 1;
    let frac = (resto << 16) / denom_raiz;
    let raiz_escalada = ((raiz << 16) + frac) as i128;
    let neg_p = -p * ESCALA_PREDICCION;
    let den = if a < 0 { -a } else { a };
    let mut numerador: Option<i128> = None;
    for n in [neg_p - raiz_escalada, neg_p + raiz_escalada] {
        let num = if a < 0 { -n } else { n };
        if num > 0 && numerador.is_none_or(|m| num < m) {
            numerador = Some(num);
        }
    }
    let num = numerador?;
    let t_escalado = num / den;
    Some(punto_predicho(blanco_pos, vx, vy, t_escalado))
}

/// Variante interna de `predecir_impacto` para apuntado con cañón
/// adelantado: resuelve `|D + V t| = canon + v t`, asumiendo que el
/// proyectil nace `canon` unidades delante del pivote sobre su propio
/// rumbo de salida. Mismo contrato entero y determinista; `canon <= 0`
/// equivale a `predecir_impacto`.
pub(crate) fn predecir_impacto_con_canon(
    origen: Pos,
    canon: i32,
    vel_proyectil: i32,
    blanco_pos: Pos,
    blanco_vel: (i32, i32),
) -> Option<Pos> {
    if canon <= 0 {
        return predecir_impacto(origen, vel_proyectil, blanco_pos, blanco_vel);
    }
    if vel_proyectil <= 0 {
        return None;
    }
    if blanco_vel == (0, 0) {
        return Some(blanco_pos);
    }
    let dx = blanco_pos.x as i128 - origen.x as i128;
    let dy = blanco_pos.y as i128 - origen.y as i128;
    let vx = blanco_vel.0 as i128;
    let vy = blanco_vel.1 as i128;
    let s = vel_proyectil as i128;
    let c = canon as i128;
    let a = vx * vx + vy * vy - s * s;
    let p = dx * vx + dy * vy - c * s;
    let d = dx * dx + dy * dy - c * c;
    if a == 0 {
        if p == 0 {
            return None;
        }
        let num = -d;
        let den = 2 * p;
        if num == 0 || (num > 0) != (den > 0) {
            return None;
        }
        let t_escalado = num.abs().checked_mul(ESCALA_PREDICCION)? / den.abs();
        return Some(punto_predicho(blanco_pos, vx, vy, t_escalado));
    }
    let disc4 = p.checked_mul(p)?.checked_sub(a.checked_mul(d)?)?;
    if disc4 < 0 {
        return None;
    }
    let disc4 = disc4 as u128;
    let raiz = isqrt_u128(disc4);
    let resto = disc4 - raiz * raiz;
    let denom_raiz = raiz * 2 + 1;
    let frac = (resto << 16) / denom_raiz;
    let raiz_escalada = ((raiz << 16) + frac) as i128;
    let neg_p = -p * ESCALA_PREDICCION;
    let den = a.abs();
    let mut numerador: Option<i128> = None;
    for n in [neg_p - raiz_escalada, neg_p + raiz_escalada] {
        let num = if a < 0 { -n } else { n };
        if num > 0 && numerador.is_none_or(|m| num < m) {
            numerador = Some(num);
        }
    }
    let num = numerador?;
    let t_escalado = num / den;
    Some(punto_predicho(blanco_pos, vx, vy, t_escalado))
}

/// Entrada del segmento al círculo, como fracción fija [0, 1024].
/// Ordena impactos de un mismo tick por quién aparece primero en la
/// trayectoria, no por cercanía perpendicular a la línea: con pasos
/// de varias celdas, el cuerpo más pegado a la línea puede estar
/// detrás de otro (o de un muro) y no debe llevarse el impacto.
pub(crate) fn entrada_segmento_circulo(
    a: (i64, i64),
    b: (i64, i64),
    p: (i64, i64),
    radio: i64,
) -> Option<i64> {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let len2 = abx as i128 * abx as i128 + aby as i128 * aby as i128;
    let (dx, dy) = (p.0 - a.0, p.1 - a.1);
    let radio2 = radio as i128 * radio as i128;
    if len2 == 0 {
        return (dx as i128 * dx as i128 + dy as i128 * dy as i128 <= radio2).then_some(0);
    }
    let proy = dx as i128 * abx as i128 + dy as i128 * aby as i128;
    let perp2_num = (dx as i128 * dx as i128 + dy as i128 * dy as i128) * len2
        - proy * proy;
    if perp2_num > radio2 * len2 {
        return None;
    }
    let cuerda2_num = radio2 * len2 - perp2_num;
    let cuerda = if cuerda2_num <= 0 {
        0
    } else {
        let bits = 128 - cuerda2_num.leading_zeros();
        let mut x = 1i128 << ((bits + 1) / 2);
        loop {
            let y = (x + cuerda2_num / x) / 2;
            if y >= x {
                break x;
            }
            x = y;
        }
    };
    let salida = (proy + cuerda) * 1024 / len2;
    if salida < 0 {
        return None;
    }
    let entrada = (proy - cuerda) * 1024 / len2;
    if entrada > 1024 {
        return None;
    }
    Some(entrada.clamp(0, 1024) as i64)
}

/// Distancia entera punto↔segmento (1024 fija); el proyectil viaja
/// por segmentos y el círculo lo atraviesa.
pub(crate) fn distancia_segmento_punto(a: (i64, i64), b: (i64, i64), p: (i64, i64)) -> i64 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let len2 = abx * abx + aby * aby;
    let (dx, dy) = (p.0 - a.0, p.1 - a.1);
    // t en [0, 1024]: la proyección del punto sobre el segmento, fija
    // en los extremos (más cerca que cualquier interior = el extremo).
    let t = if len2 == 0 {
        0
    } else {
        ((dx * abx + dy * aby) * 1024 / len2).clamp(0, 1024)
    };
    let (cx, cy) = (a.0 + abx * t / 1024, a.1 + aby * t / 1024);
    isqrt((p.0 - cx) * (p.0 - cx) + (p.1 - cy) * (p.1 - cy))
}




/// Acumulador de una pasada de stats: aplica los `Add` al instante y
/// retiene los `Mult` (en pila hasta 4; el excedente raro en `Vec`)
/// para aplicarlos después en el mismo orden. Evita recorrer y ordenar
/// las fuentes dos veces y armar un `Vec` por cuerpo/tick.
struct ModosEfectivos {
    stats: Estadisticas,
    mult: [Modificador; 4],
    n_mult: usize,
    mult_extra: Vec<Modificador>,
}

impl ModosEfectivos {
    fn nuevo(stats: Estadisticas) -> Self {
        Self {
            stats,
            mult: [Modificador {
                stat: Stat::VelMax,
                op: Op::Mult,
                valor: 0,
            }; 4],
            n_mult: 0,
            mult_extra: Vec::new(),
        }
    }

    #[inline]
    fn empujar(&mut self, m: Modificador) {
        match m.op {
            Op::Add => aplicar_a_stat(&mut self.stats, m),
            Op::Mult => {
                if self.n_mult < self.mult.len() {
                    self.mult[self.n_mult] = m;
                    self.n_mult += 1;
                } else {
                    self.mult_extra.push(m);
                }
            }
        }
    }

    fn terminar(mut self) -> Estadisticas {
        for i in 0..self.n_mult {
            aplicar_a_stat(&mut self.stats, self.mult[i]);
        }
        for m in self.mult_extra {
            aplicar_a_stat(&mut self.stats, m);
        }
        self.stats
    }
}

/// Buffers reutilizables del A* local (un hilo por mundo de prueba):
/// sin estado entre ticks; cada búsqueda reescribe lo que lee
/// (`previo` solo se escribe al relajar, `costo_v` borde+interior).
#[derive(Default)]
struct ScratchCaminoLocal {
    bloqueado: Vec<bool>,
    bloqueados_pad: Vec<usize>,
    costo_v: Vec<u32>,
    heur: Vec<u32>,
    hcol: Vec<u32>,
    dist: Vec<u32>,
    previo: Vec<u32>,
    cola: std::collections::BinaryHeap<std::cmp::Reverse<u128>>,
    celdas: Vec<(i32, i32)>,
}

thread_local! {
    static SCRATCH_CAMINO_LOCAL: std::cell::RefCell<ScratchCaminoLocal> =
        std::cell::RefCell::new(ScratchCaminoLocal::default());
}

/// Caché densa de portales para el contexto (dominios, época, radio,
/// anclados) vigente: la consulta por arista en el Dijkstra de bloques
/// es ~450k/50 ticks y casi siempre acierta; la generación por celda
/// evita rellenar el vector al cambiar de contexto.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct BordeDenso {
    ctx: Option<(u64, u64, i32, bool)>,
    generacion: u64,
    bw: i32,
    bh: i32,
    /// `(generación, máscara de portales válidos del borde)`.
    celdas: Vec<(u64, u64)>,
    /// Estado por arista para el Dijkstra: 0 desconocido, 1 sin portal,
    /// 2 con portal. Evita cargar el par `(marca, valor)` en cada vecino.
    ok: Vec<u8>,
}

/// Varios contextos vivos a la vez (p. ej. ejércitos con radios 300/500):
/// un solo slot obligaba a limpiar `ok` (bw*bh*4 bytes) en cada cambio de
/// contexto, dominante en mapas XL con muchos agentes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BordeDensoCache {
    slots: [BordeDenso; BordeDensoCache::MAX_SLOTS],
}

impl Default for BordeDensoCache {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| BordeDenso::default()),
        }
    }
}

impl BordeDensoCache {
    const MAX_SLOTS: usize = 4;
}

/// Ids de tile `u16` completos: `tile_pasa` se indexa por id crudo en
/// el llenado caliente de la tabla de paso sin comprobación de rango.
const TILES_DENSOS: usize = u16::MAX as usize + 1;

/// Vista de solo lectura del terreno para el predicado de paso:
/// mapa, overrides de casilla y caché densa de tiles. La misma regla
/// sirve al movimiento, al A* y al engendrado.
struct Terreno<'a> {
    mapa: Option<&'a Mapa>,
    casillas: &'a BTreeMap<(i32, i32, u16), CasillaRuntime>,
    /// Caché densa por id de tile: máscara de paso/vista (`None` = cae a
    /// `es_solida`, igual que un tile ausente o sin máscara).
    tile_pasa: &'a [Option<u64>],
    tile_vista: &'a [Option<u64>],
    /// Tabla de paso densa por dominios para la cima: si está
    /// presente, `pasa_dentro` evita resolver tile/casillas.
    pasa_densa: Option<&'a [bool]>,
}

impl Terreno<'_> {
    /// Tile efectivo de la cima: el override de casilla de esa
    /// entrada manda sobre el plano del mapa.
    fn tile_en_cima(&self, mapa: &Mapa, x: i32, y: i32) -> Option<u16> {
        let cima = mapa.estratos().saturating_sub(1) as u16;
        if !self.casillas.is_empty()
            && let Some(tile) = self.casillas.get(&(x, y, cima)).and_then(|c| c.tile)
        {
            return Some(tile);
        }
        mapa.tile_id(x, y, cima as usize)
    }

    fn pasa(&self, dominios: u64, x: i32, y: i32) -> bool {
        let Some(mapa) = self.mapa else {
            return true;
        };
        if x < 0 || y < 0 || x >= mapa.ancho() || y >= mapa.alto() {
            return false;
        }
        self.pasa_dentro(dominios, x, y)
    }

    /// Núcleo de `pasa` con `mapa` presente y `(x,y)` ya validados por
    /// el llamador (bucle caliente de `recta_pasa`).
    #[inline]
    fn pasa_dentro(&self, dominios: u64, x: i32, y: i32) -> bool {
        let Some(mapa) = self.mapa else {
            return true;
        };
        let indice = (y * mapa.ancho() + x) as usize;
        if let Some(tabla) = self.pasa_densa {
            return tabla[indice];
        }
        let cima = mapa.estratos().saturating_sub(1);
        let id = if self.casillas.is_empty() {
            mapa.tile_id_en_entrada(cima, x, y)
        } else {
            self.tile_en_cima(mapa, x, y)
                .unwrap_or_else(|| mapa.tile_id_en_entrada(cima, x, y))
        };
        if let Some(Some(mascara)) = self.tile_pasa.get(id as usize).copied() {
            return mascara & dominios != 0;
        }
        !mapa.es_solida(x, y)
    }

    /// `pasa` en la cima + id de tile efectivo en un solo recorrido
    /// (lo usa `costo_celda` en los bucles de pathfinding).
    #[inline]
    fn pasa_y_tile_cima(&self, dominios: u64, x: i32, y: i32) -> (bool, Option<u16>) {
        let Some(mapa) = self.mapa else {
            return (true, None);
        };
        if x < 0 || y < 0 || x >= mapa.ancho() || y >= mapa.alto() {
            return (false, None);
        }
        let cima = mapa.estratos().saturating_sub(1);
        let id = if self.casillas.is_empty() {
            mapa.tile_id_en_entrada(cima, x, y)
        } else {
            self.tile_en_cima(mapa, x, y)
                .unwrap_or_else(|| mapa.tile_id_en_entrada(cima, x, y))
        };
        let pasa = match self.tile_pasa.get(id as usize).copied() {
            Some(Some(mascara)) => mascara & dominios != 0,
            _ => !mapa.es_solida(x, y),
        };
        (pasa, Some(id))
    }

    fn ve(&self, vista: u64, x: i32, y: i32) -> bool {
        let Some(mapa) = self.mapa else {
            return true;
        };
        if x < 0 || y < 0 || x >= mapa.ancho() || y >= mapa.alto() {
            return false;
        }
        let cima = mapa.estratos().saturating_sub(1);
        let id = if self.casillas.is_empty() {
            mapa.tile_id_en_entrada(cima, x, y)
        } else {
            self.tile_en_cima(mapa, x, y)
                .unwrap_or_else(|| mapa.tile_id_en_entrada(cima, x, y))
        };
        if let Some(Some(mascara)) = self.tile_vista.get(id as usize).copied() {
            return mascara & vista != 0;
        }
        !mapa.es_solida(x, y)
    }
}

/// Primera celda bloqueada en el sentido del viaje; devuelve el límite
/// libre exacto antes del bloqueo. Recorre el cuerpo entero en la
/// franja perpendicular al movimiento (fijo ± `extens`): en eje X,
/// todas las filas que el círculo cubre; en eje Y, todas las
/// columnas — un cuerpo no puede rozar horizontalmente un muro que
/// sólo existe arriba/abajo de su celda. Recorrer por orden de
/// viaje es lo único correcto: el mapeado aritmético tomaría una
/// fuera de mapa antes que la pared y aterrizaría dentro de ella.
/// Empuje al tirador (retroceso firmado): desplaza su cuerpo a lo largo
/// del rumbo de salida con la misma colisión por ejes que el movimiento
/// normal (no tuneliza muros). Positivo = contra el rumbo (patada),
/// negativo = a favor (catapulta hacia la mira). Es desplazamiento
/// inmediato, no velocidad: el neutro de velocidad del tick siguiente
/// no se lo come.
/// `pub(crate)`: la proyección de capacidades de `agencia` lee el mismo
/// predicado que cobra el disparo, sin duplicar la regla de costo.
/// Costo de un disparo en ítem: el tirador debe llevar la cantidad
/// declarada en cualquiera de sus bolsas; el consumo sigue el orden
/// determinista de `consumir_en_bolsas`.
fn tiene_cuesta_item(
    contenedores: &HashMap<String, HashMap<String, u32>>,
    item: &str,
    cantidad: i32,
) -> bool {
    if cantidad <= 0 {
        return true;
    }
    let total: u32 = contenedores
        .values()
        .filter_map(|bolsa| bolsa.get(item))
        .fold(0u32, |total, n| total.saturating_add(*n));
    total >= cantidad as u32
}

/// Costo completo de un disparo, congelado antes de mutar la entidad:
/// var de la entidad e ítem de sus bolsas. `cobrar` consume ambos.
#[derive(Debug, Clone, Default)]
pub(crate) struct CosteDisparo {
    var: Option<String>,
    var_cantidad: i32,
    item: Option<String>,
    item_cantidad: u32,
}

impl CosteDisparo {
    pub(crate) fn de(ataque: &AtaqueDef) -> Self {
        Self {
            var: ataque.cuesta_var.clone(),
            var_cantidad: ataque.cuesta_cantidad,
            item: ataque.cuesta_item.clone(),
            item_cantidad: ataque.cuesta_item_cantidad.max(0) as u32,
        }
    }

    pub(crate) fn cobrar(
        &self,
        vars: &mut HashMap<String, i64>,
        contenedores: &mut HashMap<String, HashMap<String, u32>>,
    ) {
        if let Some(v) = self.var.as_deref()
            && self.var_cantidad > 0
            && let Some(saldo) = mapa_get_mut_corto(vars, v)
        {
            *saldo = (*saldo - self.var_cantidad as i64).max(0);
        }
        if let Some(item) = &self.item
            && self.item_cantidad > 0
        {
            consumir_en_bolsas(contenedores, std::iter::once((item, &self.item_cantidad)));
        }
    }
}

pub(crate) fn puede_pagar_ataque(entidad: &Entidad, ataque: &AtaqueDef) -> bool {
    let var_ok = match &ataque.cuesta_var {
        None => true,
        Some(v) => {
            mapa_get_corto(&entidad.vars, v).copied().unwrap_or(0) >= ataque.cuesta_cantidad as i64
        }
    };
    let item_ok = match &ataque.cuesta_item {
        None => true,
        Some(item) => tiene_cuesta_item(&entidad.contenedores, item, ataque.cuesta_item_cantidad),
    };
    var_ok && item_ok
}

/// Cobra el costo completo de un ataque ya validado: var de la entidad
/// y, si la declara, las unidades del ítem en sus bolsas.
pub(crate) fn cobrar_ataque(entidad: &mut Entidad, ataque: &AtaqueDef) {
    CosteDisparo::de(ataque).cobrar(&mut entidad.vars, &mut entidad.contenedores);
}

/// Rejilla de consulta circular para daño de área: los índices se
/// reconstruyen cuando cambia la estructura de entidades y se consultan
/// solo las celdas del disco en vez de recorrer todos los cuerpos.
struct RejillaArea {
    lado: i64,
    min_cx: i64,
    min_cy: i64,
    max_cx: i64,
    max_cy: i64,
    columnas: usize,
    cabezas: Vec<usize>,
    siguiente: Vec<usize>,
    entidades_len: usize,
    siguiente_id: u32,
}

impl RejillaArea {
    fn construir(entidades: &[Entidad], lado_inicial: i64, siguiente_id: u32) -> Option<Self> {
        let mut min_x = i64::MAX;
        let mut max_x = i64::MIN;
        let mut min_y = i64::MAX;
        let mut max_y = i64::MIN;
        let mut hay = false;
        for e in entidades {
            if matches!(e.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            hay = true;
            let x = e.pos.x as i64;
            let y = e.pos.y as i64;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        if !hay {
            return None;
        }
        let mut lado = lado_inicial.max(1);
        let (mut min_cx, mut max_cx, mut min_cy, mut max_cy, mut total);
        loop {
            min_cx = min_x.div_euclid(lado);
            max_cx = max_x.div_euclid(lado);
            min_cy = min_y.div_euclid(lado);
            max_cy = max_y.div_euclid(lado);
            let cols = (max_cx - min_cx + 1) as usize;
            let fils = (max_cy - min_cy + 1) as usize;
            total = cols.saturating_mul(fils);
            if total <= 262_144 || lado >= (1i64 << 30) {
                break;
            }
            lado *= 2;
        }
        let columnas = (max_cx - min_cx + 1) as usize;
        let mut cabezas = vec![usize::MAX; total];
        let mut siguiente = vec![usize::MAX; entidades.len()];
        for (idx, e) in entidades.iter().enumerate().rev() {
            if matches!(e.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            let cx = (e.pos.x as i64).div_euclid(lado) - min_cx;
            let cy = (e.pos.y as i64).div_euclid(lado) - min_cy;
            let celda = cy as usize * columnas + cx as usize;
            siguiente[idx] = cabezas[celda];
            cabezas[celda] = idx;
        }
        Some(Self {
            lado,
            min_cx,
            min_cy,
            max_cx,
            max_cy,
            columnas,
            cabezas,
            siguiente,
            entidades_len: entidades.len(),
            siguiente_id,
        })
    }

    fn indices_en_disco(
        &self,
        centro: Pos,
        radio: i32,
        salida: &mut Vec<usize>,
    ) {
        let radio = radio.max(0) as i64;
        let rceldas = (radio + self.lado - 1) / self.lado;
        let cx = (centro.x as i64).div_euclid(self.lado);
        let cy = (centro.y as i64).div_euclid(self.lado);
        let gx0 = (cx - rceldas).max(self.min_cx);
        let gx1 = (cx + rceldas).min(self.max_cx);
        let gy0 = (cy - rceldas).max(self.min_cy);
        let gy1 = (cy + rceldas).min(self.max_cy);
        if gx0 > gx1 || gy0 > gy1 {
            return;
        }
        for gy in gy0..=gy1 {
            let base = (gy - self.min_cy) as usize * self.columnas;
            for gx in gx0..=gx1 {
                let mut j = self.cabezas[base + (gx - self.min_cx) as usize];
                while j != usize::MAX {
                    salida.push(j);
                    j = self.siguiente[j];
                }
            }
        }
    }
}

/// Rejilla densa de cuerpos activos para acotar la colisión de
/// proyectiles al entorno del segmento barrido (antes era O(P×N)).
struct RejillaProyectiles {
    lado: i64,
    min_cx: i64,
    min_cy: i64,
    columnas: usize,
    cabezas: Vec<usize>,
    siguiente: Vec<usize>,
}

impl RejillaProyectiles {
    fn nueva(entidades: &[Entidad], radio_max: i64) -> Option<Self> {
        let mut min_x = i64::MAX;
        let mut max_x = i64::MIN;
        let mut min_y = i64::MAX;
        let mut max_y = i64::MIN;
        let mut activos = 0usize;
        for e in entidades {
            if matches!(e.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            let x = e.pos.x as i64;
            let y = e.pos.y as i64;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            activos += 1;
        }
        if activos == 0 {
            return None;
        }
        let mut lado = radio_max.max(1024);
        let (min_cx, min_cy, columnas, total) = loop {
            let min_cx = min_x.div_euclid(lado);
            let max_cx = max_x.div_euclid(lado);
            let min_cy = min_y.div_euclid(lado);
            let max_cy = max_y.div_euclid(lado);
            let columnas = (max_cx - min_cx + 1) as usize;
            let fils = (max_cy - min_cy + 1) as usize;
            let total = columnas.saturating_mul(fils);
            if total <= 262_144 || lado >= (1i64 << 30) {
                break (min_cx, min_cy, columnas, total);
            }
            lado *= 2;
        };
        let mut cabezas = vec![usize::MAX; total];
        let mut siguiente = vec![usize::MAX; entidades.len()];
        for (idx, e) in entidades.iter().enumerate().rev() {
            if matches!(e.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            let cx = (e.pos.x as i64).div_euclid(lado) - min_cx;
            let cy = (e.pos.y as i64).div_euclid(lado) - min_cy;
            let celda = cy as usize * columnas + cx as usize;
            siguiente[idx] = cabezas[celda];
            cabezas[celda] = idx;
        }
        Some(RejillaProyectiles {
            lado,
            min_cx,
            min_cy,
            columnas,
            cabezas,
            siguiente,
        })
    }

    fn candidatos_bbox(
        &self,
        min_x: i64,
        min_y: i64,
        max_x: i64,
        max_y: i64,
        salida: &mut Vec<usize>,
    ) {
        salida.clear();
        let cx0 = min_x.div_euclid(self.lado);
        let cx1 = max_x.div_euclid(self.lado);
        let cy0 = min_y.div_euclid(self.lado);
        let cy1 = max_y.div_euclid(self.lado);
        let cols = self.columnas as i64;
        let fils = (self.cabezas.len() / self.columnas.max(1)) as i64;
        let gx0 = cx0.max(self.min_cx);
        let gx1 = cx1.min(self.min_cx + cols - 1);
        let gy0 = cy0.max(self.min_cy);
        let gy1 = cy1.min(self.min_cy + fils - 1);
        if gx0 > gx1 || gy0 > gy1 {
            return;
        }
        for gy in gy0..=gy1 {
            let base = (gy - self.min_cy) as usize * self.columnas;
            for gx in gx0..=gx1 {
                let mut j = self.cabezas[base + (gx - self.min_cx) as usize];
                while j != usize::MAX {
                    salida.push(j);
                    j = self.siguiente[j];
                }
            }
        }
        salida.sort_unstable();
    }
}

impl Mundo {
    pub fn nuevo(semilla: u64) -> Self {
        Self {
            tick: 0,
            semilla,
            entidades: Vec::new(),
            empuje_pendiente: HashMap::new(),
            proyectiles: Vec::new(),
            plantillas_proy: Vec::new(),
            rng: Rng::new(semilla),
            siguiente_id: 0,
            nombres: HashMap::new(),
            mapa: None,
            tiles: TileCatalog::new(),
            tile_pasa: Vec::new(),
            tile_vista: Vec::new(),
            tile_costos: Vec::new(),
            tile_costos_denso: Vec::new(),
            tile_efecto_mods: Vec::new(),
            tile_efecto_mods_avanza: Vec::new(),
            tile_efecto_solo_avanza: Vec::new(),
            tile_efecto_dominios: Vec::new(),
            hay_efecto_tiles: false,
            hay_efecto_radio: false,
            hay_global_radio: false,
            modificadores_globales: Vec::new(),
            globales_activas: std::cell::Cell::new(None),
            casillas: BTreeMap::new(),
            drops: BTreeMap::new(),
            vars_globales_def: HashMap::new(),
            vars: HashMap::new(),
            stocks_def: HashMap::new(),
            stocks: HashMap::new(),
            equipos: HashMap::new(),
            spawn_defs: HashMap::new(),
            manifiesto_hash: String::new(),
            cron: Vec::new(),
            cron_aplicado: None,
            ruta: Vec::new(),
            eventos: Vec::new(),
            items: HashMap::new(),
            usos: HashMap::new(),
            efectos_item: HashMap::new(),
            cercania_item: HashMap::new(),
            noticias: VecDeque::new(),
            seq_noticias: 0,
            hechos: Vec::new(),
            efectos: VecDeque::new(),
            ultimo_fin: None,
            revision: 0,
            foto: crate::agencia::Foto::vacía(),
            asiento: None,
            externos: BTreeSet::new(),
            tags_spawn: HashMap::new(),
            bandas: None,
            campos_flujo: FastMap::default(),
            campos_orden: VecDeque::new(),
            campos_epoch: 0,
            anclas_epoch: 0,
            stats_campos: std::cell::Cell::new(0),
            stats_navegable: std::cell::Cell::new(0),
            stats_recta_llamadas: std::cell::Cell::new(0),
            stats_recta_pasa: std::cell::Cell::new(0),
            bloques_pasa: std::cell::RefCell::new(FastMap::default()),
            bloques_pasa_orden: std::cell::RefCell::new(VecDeque::new()),
            bloques_pasa_bytes: std::cell::Cell::new(0),
            campos_bloque: std::cell::RefCell::new(FastMap::default()),
            campos_bloque_orden: std::cell::RefCell::new(VecDeque::new()),
            campos_bloque_bytes: std::cell::Cell::new(0),
            vistas_tabla: std::cell::RefCell::new(FastMap::default()),
            bordes_conectados: std::cell::RefCell::new(FastMap::default()),
            borde_denso: std::cell::RefCell::new(BordeDensoCache::default()),
            pasa_disco: std::cell::RefCell::new(FastMap::default()),
            campos_locales: std::cell::RefCell::new(FastMap::default()),
            campos_locales_orden: std::cell::RefCell::new(VecDeque::new()),
            campos_locales_bytes: std::cell::Cell::new(0),
            segmentos_camino: std::cell::RefCell::new(FastMap::default()),
            segmentos_camino_orden: std::cell::RefCell::new(VecDeque::new()),
            segmentos_camino_bytes: std::cell::Cell::new(0),
            stats_bloques: std::cell::Cell::new(0),
            stats_locales: std::cell::Cell::new(0),
            stats_presupuesto: std::cell::Cell::new(0),
            pasa_tablas: std::cell::RefCell::new(FastMap::default()),
            profundidad_area: 0,
            scratch_tick: ScratchTick::default(),
        }
    }

    /// Adjunta el mapa sólido (fuera del save: es contenido).
    pub fn con_mapa(mut self, mapa: Mapa) -> Self {
        self.mapa = Some(mapa);
        self.pasa_tablas.borrow_mut().clear();
        self.pasa_disco.borrow_mut().clear();
        self
    }

    /// Adjunta el catálogo de tiles del manifiesto. Es contenido: el save
    /// lo vuelve a tomar de aquí al cargar sobre una partida.
    /// Fija la huella del manifiesto de origen: la puebla el
    /// faro al cargar; el save la viaja y se verifica al recargar.
    pub fn con_manifiesto_hash(mut self, hash: String) -> Self {
        self.manifiesto_hash = hash;
        self
    }

    pub fn con_tiles(mut self, tiles: TileCatalog) -> Self {
        let max_id = tiles.keys().next_back().copied().map(|k| k as usize + 1).unwrap_or(0);
        let mut tile_pasa = vec![None; TILES_DENSOS];
        let mut tile_vista = vec![None; max_id];
        let mut tile_costos: Vec<Option<u32>> = vec![None; max_id];
        let mut tile_costos_denso = vec![1024u32; TILES_DENSOS];
        let mut tile_efecto_mods: Vec<Box<[Modificador]>> = vec![Box::default(); max_id];
        let mut tile_efecto_mods_avanza: Vec<Box<[Modificador]>> = vec![Box::default(); max_id];
        let mut tile_efecto_solo_avanza: Vec<bool> = vec![false; max_id];
        let mut tile_efecto_dominios: Vec<u64> = vec![0; max_id];
        for (&id, def) in &tiles {
            let idx = id as usize;
            if def.pasa.is_some() {
                tile_pasa[idx] = def.pasa;
            }
            if def.ve.is_some() {
                tile_vista[idx] = def.ve;
            }
            if !def.efecto_mods.is_empty() {
                tile_efecto_mods[idx] = def.efecto_mods.clone().into_boxed_slice();
            }
            if !def.efecto_mods_avanza.is_empty() {
                tile_efecto_mods_avanza[idx] =
                    def.efecto_mods_avanza.clone().into_boxed_slice();
            }
            let solo_avanza = def.efecto.as_ref().is_some_and(|e| e.solo_avanza);
            tile_efecto_solo_avanza[idx] = solo_avanza;
            tile_efecto_dominios[idx] = def.efecto_dominios.unwrap_or(0);
            // Un efecto `solo_avanza` no cobra coste de A*: la
            // navegación es de los que caminan y ellos no lo sienten.
            // Por lo mismo el coste sale de `efecto_mods` (`vel_max`
            // base), nunca de `vel_max_avanza`.
            let mut factor: i64 = 1024;
            if !solo_avanza {
                for m in &def.efecto_mods {
                    if m.stat == Stat::VelMax && m.op == Op::Mult {
                        factor = factor * m.valor as i64 / 1024;
                    }
                }
            }
            let costo = if factor <= 0 {
                None
            } else {
                Some(((1024 * 1024) / factor).clamp(1, 1_000_000) as u32)
            };
            if let Some(c) = costo {
                tile_costos_denso[idx] = c;
            }
            tile_costos[idx] = costo;
        }
        // Un efecto solo-`vel_max_avanza` (base neutra) deja
        // `efecto_mods` vacío pero sí frena ruedas; cuenta igual.
        self.hay_efecto_tiles = tiles
            .values()
            .any(|d| !d.efecto_mods.is_empty() || !d.efecto_mods_avanza.is_empty());
        self.hay_efecto_radio = tiles.values().any(|d| {
            d.efecto_mods
                .iter()
                .chain(d.efecto_mods_avanza.iter())
                .any(|m| m.stat == Stat::Radio)
        });
        self.tiles = tiles;
        self.tile_pasa = tile_pasa;
        self.tile_vista = tile_vista;
        self.tile_costos = tile_costos;
        self.tile_costos_denso = tile_costos_denso;
        self.tile_efecto_mods = tile_efecto_mods;
        self.tile_efecto_mods_avanza = tile_efecto_mods_avanza;
        self.tile_efecto_solo_avanza = tile_efecto_solo_avanza;
        self.tile_efecto_dominios = tile_efecto_dominios;
        self.invalidar_campos();
        self
    }

    /// Adjunta el camino del manifiesto: puntos en unidades
    /// 1024, en el orden de recorrido. Vacío = sin camino.
    pub fn con_ruta(mut self, ruta: Vec<Pos>) -> Self {
        self.ruta = ruta;
        self
    }

    /// Adjunta los efectos de ítems del manifiesto (Containers 2).
    pub(crate) fn con_items(mut self, defs: &HashMap<String, ItemDef>) -> Self {
        self.items = defs
            .iter()
            .map(|(clave, def)| (clave.clone(), ItemRuntime::desde(def)))
            .collect();
        self.usos = defs
            .iter()
            .filter_map(|(clave, def)| def.uso.clone().map(|uso| (clave.clone(), uso)))
            .collect();
        self.efectos_item = defs
            .iter()
            .filter_map(|(clave, def)| def.efecto.clone().map(|efecto| (clave.clone(), efecto)))
            .collect();
        self.cercania_item = defs
            .iter()
            .filter_map(|(clave, def)| {
                let cerca = def.usar_cerca_defs.as_ref()?;
                if cerca.is_empty() {
                    return None;
                }
                Some((
                    clave.clone(),
                    CercaniaItem {
                        defs: cerca.clone(),
                        radio: def.usar_cerca_radio,
                    },
                ))
            })
            .collect();
        self
    }

    /// Adjunta las reglas de evento ya compiladas por el faro
    /// (las acciones de celda entran).
    pub(crate) fn con_eventos(mut self, eventos: Vec<ReglaEventoRuntime>) -> Self {
        self.eventos = eventos;
        self
    }


    /// El camino del manifiesto.
    pub fn ruta(&self) -> &[Pos] {
        &self.ruta
    }










    /// Todas las noticias vivas en el anillo ahora (las viejas se
    /// descartan por tope, no se borran).
    pub fn noticias(&self) -> impl Iterator<Item = &Noticia> {
        self.noticias.iter()
    }

    /// Número de noticia global (monótona del mundo; 0 = ninguna).
    pub fn ultima_seq_noticia(&self) -> u64 {
        self.seq_noticias
    }

    /// Restaura el anillo de noticias y su secuencia: el `log`
    /// sobrevive a guardar/cargar. Los tipos los declara el contenido
    /// vía cron, así que sobreviven todos los no vacíos, del motor o
    /// del juego: descartar desconocidos borraría el feed propio.
    pub(crate) fn restaurar_noticias(
        &mut self,
        noticias: Vec<(u64, u64, String, u64, i64)>,
        seq_noticias: u64,
    ) {
        self.noticias = noticias
            .into_iter()
            .filter_map(|(seq, tick, tipo, id, valor)| {
                if tipo.trim().is_empty() {
                    return None;
                }
                Some(Noticia {
                    seq,
                    tick,
                    tipo,
                    id,
                    valor,
                })
            })
            .collect();
        self.seq_noticias = seq_noticias;
    }

    /// Revisión monótona de la sesión del mundo.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Asiento declarado: el cuerpo del humano (lo usa para la
    /// audiencia `avatar`).
    pub(crate) fn asiento(&self) -> Option<Id> {
        self.asiento
    }

    /// Cablea el asiento declarado; llamado por el faro al cargar.
    pub(crate) fn con_asiento(mut self, asiento: Option<Id>) -> Self {
        self.asiento = asiento;
        self
    }

    /// Marca un actor como controlado por un cliente externo.
    /// La IA interna deja de decidir por él; el cliente
    /// manda `Orden`/`ejecutar_oferta`. No viaja en el save: el server
    /// re-marca al cargar. Devuelve false si el actor no existe.
    pub fn marcar_controlador(&mut self, id: Id, externo: bool) -> bool {
        let ya = self.externos.contains(&id);
        if externo == ya {
            return self.entidades.iter().any(|entidad| entidad.id == id);
        }
        let Some(entidad) = self.entidades.iter_mut().find(|entidad| entidad.id == id) else {
            return false;
        };
        if externo {
            self.externos.insert(id);
            let casa = entidad.memoria.casa;
            entidad.memoria = Default::default();
            entidad.memoria.casa = casa;
            entidad.vel = (0, 0);
            entidad.camino.clear();
            entidad.camino_indice = 0;
            // El `auto` es del contenido: no se pisa. El gate `armado`
            // ya impide que dispare mientras el actor sea externo.
            entidad.designacion = None;
            for torreta in &mut entidad.torretas {
                torreta.lock = None;
            }
        } else {
            self.externos.remove(&id);
        }
        self.revalidar_revision();
        true
    }

    pub fn es_externo(&self, id: Id) -> bool {
        self.externos.contains(&id)
    }

    /// Tags por def del manifiesto crudo (nombre → tags).
    pub(crate) fn con_tags_spawn(mut self, tags: HashMap<String, Vec<String>>) -> Self {
        self.tags_spawn = tags;
        self
    }

    /// Activa bandas en el mundo (el bloque ya validado por el faro).
    pub(crate) fn con_bandas(mut self, bandas: BandasConfig) -> Self {
        self.bandas = Some(bandas);
        self
    }

    /// Banda vigente de un cuerpo (para clientes);
    /// `Dormido` si no existe.
    pub fn banda(&self, id: Id) -> Banda {
        self.entidades
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.banda)
            .unwrap_or_default()
    }

    /// Adopta la Foto del mundo como baseline de sesión.
    /// Llamada al final de la carga, antes del primer `paso`: sin
    /// baseline, la revisión subiría en el primer paso por el mero
    /// hecho de existir el mundo.
    pub(crate) fn con_foto_inicial(mut self) -> Self {
        self.foto = crate::agencia::foto(&self);
        self
    }

    pub(crate) fn encolar_noticia(&mut self, tipo: &str, id: u64) {
        self.encolar_noticia_dato(tipo, id, 0);
    }

    pub(crate) fn encolar_noticia_dato(&mut self, tipo: &str, id: u64, valor: i64) {
        let noticia = Noticia {
            seq: self.seq_noticias,
            tick: self.tick,
            tipo: tipo.to_string(),
            id,
            valor,
        };
        self.seq_noticias = self.seq_noticias.wrapping_add(1);
        if self.noticias.len() == NOTICIA_TOPE {
            self.noticias.pop_front();
        }
        self.noticias.push_back(noticia);
    }


    /// Encola un hecho del paso; se drena al final (`drenar_hechos`).
    pub(crate) fn emitir_hecho(&mut self, hecho: Hecho) {
        self.hechos.push(hecho);
    }

    /// Drena los hechos del paso: fija la memoria de las víctimas (el
    /// `dano` deja `amenaza`), publica la noticia de los hechos públicos
    /// y aplica las reglas globales del manifiesto. Determinista: el
    /// orden es el de emisión.
    pub(crate) fn drenar_hechos(&mut self) {
        let hechos = std::mem::take(&mut self.hechos);
        for hecho in hechos {
            match hecho {
                Hecho::Dano {
                    victima,
                    agresor,
                    cantidad,
                    canal,
                    cara,
                } => {
                    self.emitir_efecto(crate::efectos::Effect::Dano {
                        victima,
                        agresor,
                        cantidad,
                        canal,
                        cara,
                    });
                    if let Some(entidad) = self.entidad_mut(victima)
                        && agresor.is_some()
                    {
                        entidad.memoria.amenaza = agresor;
                    }
                    self.aplicar_evento(Evento::Dano, Some(victima));
                }
                Hecho::Cura { .. } => {
                    // La curación no altera la memoria de amenaza ni
                    // publica noticia: el hecho queda disponible para
                    // consumidores internos que lo pidan.
                }
                Hecho::Muerte { victima, .. } => {
                    self.encolar_noticia("muerte", victima.0 as u64);
                    self.aplicar_evento(Evento::Muerte, Some(victima));
                }
                Hecho::Aparicion { id } => {
                    self.encolar_noticia("aparicion", id.0 as u64);
                    self.aplicar_evento(Evento::Aparicion, Some(id));
                }
                Hecho::FinRuta { id } => {
                    self.encolar_noticia("fin_ruta", id.0 as u64);
                    self.aplicar_evento(Evento::FinRuta, Some(id));
                }
                Hecho::Disparo { tirador } => {
                    // Sin noticia: un disparo por tick inundaría el feed.
                    self.aplicar_evento(Evento::Disparo, Some(tirador));
                }
            }
        }
    }

    /// El círculo de `radio` (unidades 1024) en `pos` toca el camino
    /// declarado. El driver lo consulta antes de cobrar (el motor
    /// además lo aplica como rechazo duro de `Orden::Engendrar`).
    pub fn ruta_toca(&self, pos: Pos, radio: i64) -> bool {
        pos_toca_ruta(&self.ruta, pos, radio)
    }

    /// Adjunta el cron del manifiesto. Las reglas se aplican al
    /// inicio de cada paso; el driver no necesita conocerlas.
    pub(crate) fn con_cron(mut self, cron: Vec<CronEntry>) -> Self {
        self.cron = cron;
        self
    }

    /// Instala los modificadores globales del manifiesto (contenido,
    /// como el catálogo de tiles: el save no los trae y `cargar_sobre`
    /// los conserva del manifiesto fresco).
    pub(crate) fn con_modificadores_globales(
        mut self,
        modificadores_globales: Vec<ModificadorGlobal>,
    ) -> Self {
        assert!(
            modificadores_globales.len() <= 64,
            "modificadores_globales admite como máximo 64 reglas"
        );
        self.hay_global_radio = modificadores_globales.iter().any(|regla| {
            regla
                .modificadores
                .iter()
                .any(|m| m.stat == Stat::Radio)
        });
        self.modificadores_globales = modificadores_globales;
        self.globales_activas.set(None);
        self
    }

    /// Reglas de ambiente declaradas en el manifiesto.
    pub fn modificadores_globales(&self) -> &[ModificadorGlobal] {
        &self.modificadores_globales
    }

    /// Reglas del cron cargadas (tests del faro y del mundo).
    pub fn cron(&self) -> &[CronEntry] {
        &self.cron
    }

    /// Cuerpos engendrables registrados del manifiesto:
    /// lectura para clientes que siembran ejércitos en labs
    /// clonando la plantilla viva (torretas/dominios/física).
    pub fn spawn_defs(&self) -> &HashMap<String, Cuerpo> {
        &self.spawn_defs
    }

    /// Registra un def engendrable para el cron/`Engendrar` sin
    /// engendrarlo: los `plantillas` del manifiesto viven aquí
    /// hasta que toca engendrarlos.
    pub(crate) fn registrar_spawn_def(&mut self, nombre: String, mut cuerpo: Cuerpo) {
        ordenar_objetivos_cuerpo(&mut cuerpo);
        self.spawn_defs.insert(nombre, cuerpo);
    }

    /// Adjunta las plantillas de proyectil del manifiesto.
    pub fn con_proyectiles(mut self, plantillas: Vec<ProyectilDef>) -> Self {
        self.plantillas_proy = plantillas;
        self
    }

    /// Adjunta las vars globales del manifiesto (defs y estado
    /// inicial).
    pub fn con_vars_globales(mut self, defs: Vec<(String, VarDef)>) -> Self {
        self.vars_globales_def.clear();
        self.vars.clear();
        for (nombre, def) in defs {
            let init = fijar_var(def.init, &def, VarOp::Set, def.init);
            self.vars.insert(nombre.clone(), init);
            self.vars_globales_def.insert(nombre, def);
        }
        self.globales_activas.set(None);
        self
    }

    /// Adjunta el mapa explícito `bando -> equipo` ya validado por el
    /// faro. Ausente = cada bando es su propio equipo.
    pub(crate) fn con_equipos(mut self, equipos: HashMap<String, String>) -> Self {
        self.equipos = equipos;
        self
    }

    /// Radio sin LOS vigente de una lista `radio_sin_los`: el mayor
    /// `radio` de las entradas cuyo `cuando` (ausente = siempre) se
    /// cumple contra las vars globales. `None` = ninguna entrada activa.
    pub fn radio_sin_los_vigente(&self, entradas: &[RadioSinLos]) -> Option<i32> {
        entradas
            .iter()
            .filter(|entrada| entrada.cuando.as_ref().is_none_or(|cuando| self.cumple(cuando)))
            .map(|entrada| entrada.radio)
            .max()
    }

    /// Equipo de un bando (su propio nombre si no está declarado en
    /// `equipos`). No mira sufijos del nombre: solo el mapa del contenido.
    pub fn equipo_de_bando<'a>(&'a self, bando: &'a str) -> &'a str {
        self.equipos.get(bando).map(String::as_str).unwrap_or(bando)
    }

    /// ¿Dos bandos son del mismo equipo? Sin bando no hay relación de
    /// equipo (un cuerpo neutral no es aliado de nadie).
    pub fn mismo_equipo(&self, bando_a: Option<&str>, bando_b: Option<&str>) -> bool {
        matches!(
            (bando_a, bando_b),
            (Some(a), Some(b)) if self.equipo_de_bando(a) == self.equipo_de_bando(b)
        )
    }

    /// ¿Pueden compartir transporte dos bandos? Conserva la semántica
    /// histórica `bando_u == bando_v`: dos cuerpos sin bando también
    /// coinciden; con bando, mismo equipo.
    pub fn mismo_equipo_transporte(&self, bando_a: Option<&str>, bando_b: Option<&str>) -> bool {
        match (bando_a, bando_b) {
            (None, None) => true,
            (Some(a), Some(b)) => self.equipo_de_bando(a) == self.equipo_de_bando(b),
            _ => false,
        }
    }

    /// Política única de blanco de un ataque/área/proyectil sobre
    /// `equipos`: `hostiles` excluye el mismo equipo (un cuerpo sin bando
    /// no tiene relación y por tanto no se excluye), `aliados` exige mismo
    /// equipo y `todos` admite cualquier cuerpo. El dueño queda inmune
    /// aparte (lo excluyen los llamadores de impacto/área).
    pub fn admite_bando_ataque(
        &self,
        politica: PoliticaBlanco,
        bando_origen: Option<&str>,
        bando_objetivo: Option<&str>,
    ) -> bool {
        match politica {
            PoliticaBlanco::Hostiles => !self.mismo_equipo(bando_origen, bando_objetivo),
            PoliticaBlanco::Aliados => self.mismo_equipo(bando_origen, bando_objetivo),
            PoliticaBlanco::Todos => true,
        }
    }

    /// Mapa completo `bando -> equipo` para clientes: incluye los bandos
    /// declarados en `stocks` aunque no figuren en `equipos` (cada uno es
    /// su propio equipo). Ordenado para una bienvenida determinista.
    pub fn equipos_por_bando(&self) -> BTreeMap<String, String> {
        let mut mapa: BTreeMap<String, String> = self
            .equipos
            .iter()
            .map(|(bando, equipo)| (bando.clone(), equipo.clone()))
            .collect();
        for bando in self.stocks_def.keys().chain(self.stocks.keys()) {
            mapa.entry(bando.clone())
                .or_insert_with(|| bando.clone());
        }
        mapa
    }

    /// Adjunta los stocks por bando: defs + estado inicial.
    pub(crate) fn con_stocks(mut self, defs: HashMap<String, HashMap<String, VarDef>>) -> Self {
        self.stocks = defs
            .iter()
            .map(|(bando, vars)| {
                (
                    bando.clone(),
                    vars.iter()
                        .map(|(nombre, def)| (nombre.clone(), def.init))
                        .collect(),
                )
            })
            .collect();
        self.stocks_def = defs;
        self
    }

    /// Resuelve un camino a un punto: A* si hay mapa,
    /// recta si no. `None` = sin paso. El último waypoint es el punto
    /// exacto para frenar ahí. La pasabilidad usa los dominios del
    /// cuerpo, no el flag ciego del mapa.
    /// Tabla id de tile → coste de entrar (camino ponderado): el
    /// inverso del factor de velocidad del terreno (`efecto`
    /// vel_max Mult; sendero sin efecto = 1024, bosque 768 → 1365,
    /// agua 512 → 2048). Factor 0 = coste infinito (None): pisar
    /// esa celda no avanza. Solo Mult cuentan: es la velocidad de
    /// crucero del terreno, no el empuje puntual de un Add.
    #[inline]
    fn costos_tiles(&self) -> &[Option<u32>] {
        &self.tile_costos
    }

    /// Coste de entrar por un tile para un cuerpo con `dominios`: si
    /// el efecto del tile declara filtro de dominios y el cuerpo no
    /// comparte ninguno, el efecto no aplica y el coste es neutro.
    #[inline]
    fn costo_tile(&self, id: u16, dominios: u64) -> u32 {
        let filtro = self
            .tile_efecto_dominios
            .get(id as usize)
            .copied()
            .unwrap_or(0);
        if filtro != 0 && filtro & dominios == 0 {
            return 1024;
        }
        self.tile_costos
            .get(id as usize)
            .copied()
            .flatten()
            .unwrap_or(1024)
    }

    /// Coste ponderado de entrar a la celda; `None` si no pasa (o
    /// el terreno no deja avanzar: factor 0). Sin def en catálogo,
    /// coste neutro 1024.
    #[inline]
    fn costo_celda(
        &self,
        terreno: &Terreno,
        dominios: u64,
        x: i32,
        y: i32,
        tabla: &[Option<u32>],
    ) -> Option<u32> {
        let (pasa, id) = terreno.pasa_y_tile_cima(dominios, x, y);
        if !pasa {
            return None;
        }
        match id {
            Some(id) => {
                let filtro = self
                    .tile_efecto_dominios
                    .get(id as usize)
                    .copied()
                    .unwrap_or(0);
                if filtro != 0 && filtro & dominios == 0 {
                    return Some(1024);
                }
                tabla
                    .get(id as usize)
                    .copied()
                    .flatten()
                    .or(Some(1024))
            }
            None => Some(1024),
        }
    }

    /// Lado del bloque de la navegación gruesa (escala L2).
    const BLOQUE_NAV: i32 = 16;

    /// Orden de offsets por cercanía a un centro: centro, izq/der a
    /// cada radio. Precomputado porque el barrido es fijo y corre en
    /// cada consulta de borde.
    const ORDEN_BORDE: [[u8; Self::BLOQUE_NAV as usize]; Self::BLOQUE_NAV as usize] = {
        let mut tabla = [[0u8; Self::BLOQUE_NAV as usize]; Self::BLOQUE_NAV as usize];
        let mut centro = 0usize;
        while centro < Self::BLOQUE_NAV as usize {
            let mut n = 0usize;
            let mut k = 0i32;
            while n < Self::BLOQUE_NAV as usize {
                if k == 0 {
                    tabla[centro][n] = centro as u8;
                    n += 1;
                } else {
                    let izq = centro as i32 - k;
                    if izq >= 0 {
                        tabla[centro][n] = izq as u8;
                        n += 1;
                    }
                    let der = centro as i32 + k;
                    if der < Self::BLOQUE_NAV && der != izq && n < Self::BLOQUE_NAV as usize {
                        tabla[centro][n] = der as u8;
                        n += 1;
                    }
                }
                k += 1;
            }
            centro += 1;
        }
        tabla
    };
    /// Construcciones de campos (gruesos o locales) permitidas por
    /// paso: presupuesto determinista en unidades de trabajo. Lo que
    /// excede este tick insiste contra el destino exacto y reintenta
    /// el siguiente (nunca se rebasa el tick por navegar).
    const PRESUPUESTO_CONSTRUCCIONES_PASO: u64 = 64;
    const BYTES_MAX_CAMPOS_BLOQUE: usize = 64 * 1024 * 1024;
    /// Cada tabla de bloques pesa ~5 bytes por bloque (bool + u32); el
    /// tope evita que épocas/radios viejas crezcan sin cota.
    const BYTES_MAX_BLOQUES_PASA: usize = 8 * 1024 * 1024;
    const BYTES_MAX_CAMPOS_LOCALES: usize = 32 * 1024 * 1024;

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn semilla(&self) -> u64 {
        self.semilla
    }





    pub fn entidades(&self) -> &[Entidad] {
        &self.entidades
    }

    /// Proyectiles en vuelo.
    pub fn proyectiles(&self) -> &[Proyectil] {
        &self.proyectiles
    }

    /// El contenido decide cuándo consume RNG; la presentación jamás.
    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }








    /// Enciende/apaga el fuego automático de una torreta. No
    /// toca lock, guarda ni objetivo; el manual sigue disponible.
    pub fn fijar_auto(&mut self, id: Id, torreta: usize, auto: bool) -> bool {
        let Some(entidad) = self.entidades.iter_mut().find(|entidad| entidad.id == id) else {
            return false;
        };
        let Some(punto) = entidad.torretas.get_mut(torreta) else {
            return false;
        };
        punto.auto = auto;
        true
    }

    /// ¿Alcanza el saldo de una var global para pagar `costo` sin que
    /// el recorte lo devuelva hacia arriba? La usa la construcción
    /// antes de gastar.
    pub fn puede_pagar_var_global(&self, nombre: &str, costo: i64) -> bool {
        let Some(def) = self.vars_globales_def.get(nombre) else {
            return false;
        };
        let actual = self.vars.get(nombre).copied().unwrap_or(def.init);
        actual
            .checked_sub(costo.max(0))
            .is_some_and(|resto| def.min.is_none_or(|min| resto >= min))
    }

    /// Radio de la def engendrable (unidades 1024); `None` si no existe.
    pub fn radio_de_def(&self, def: &str) -> Option<i32> {
        self.spawn_defs.get(def).map(|cuerpo| cuerpo.radio.max(0))
    }






    /// `entidades` se mantiene en orden ascendente de `Id` (los altas
    /// asignan ids crecientes y las bajas conservan el orden): búsqueda
    /// binaria con respaldo lineal si un save raro no viene ordenado.
    fn indice_por_id(&self, id: Id) -> Option<usize> {
        match self.entidades.binary_search_by_key(&id, |entidad| entidad.id) {
            Ok(idx) => Some(idx),
            Err(_) => self.entidades.iter().position(|entidad| entidad.id == id),
        }
    }

    fn entidad_mut(&mut self, id: Id) -> Option<&mut Entidad> {
        let idx = self.indice_por_id(id)?;
        self.entidades.get_mut(idx)
    }

    /// El mapa tipado para quien lo necesite (ancho/alto para la UI).
    pub fn mapa(&self) -> Option<&Mapa> {
        self.mapa.as_ref()
    }

    /// Catálogo de tiles cargado desde el manifiesto.
    pub fn tiles(&self) -> &TileCatalog {
        &self.tiles
    }

    /// Def de un ID de tile; `None` si el catálogo no lo declara.
    pub fn tile_def(&self, id: u16) -> Option<&crate::TileDef> {
        self.tiles.get(&id)
    }

    /// Entrada de la cima de la pila del mapa; `None` sin mapa.
    pub fn entrada_cima(&self) -> Option<u16> {
        u16::try_from(self.mapa.as_ref()?.estratos().checked_sub(1)?).ok()
    }























    /// Uso dirigido declarado por un ítem; `None` si no lo tiene.
    pub fn uso_de(&self, item: &str) -> Option<&UsoDef> {
        self.usos.get(item)
    }

    /// Stats efectivos de una entidad por id (UI/estado).
    pub fn estadisticas_de(&self, id: Id) -> Option<Estadisticas> {
        self.entidades
            .iter()
            .find(|entidad| entidad.id == id)
            .map(|entidad| self.estadisticas_efectivas(entidad))
    }






















    /// Reordena las whitelists `en` de las entidades cargadas de un
    /// save (invariante de búsqueda binaria de `EvalCercano`).
    pub(crate) fn ordenar_objetivos_guardados(&mut self) {
        for entidad in &mut self.entidades {
            ordenar_objetivos_entidad(entidad);
        }
    }

    /// Estado crudo para persistir (crate-interno): orden
    /// (semilla, rng_estado, tick, siguiente_id).
    pub(crate) fn vientre(&self) -> (u64, u64, u64, u32) {
        (
            self.semilla,
            self.rng.estado(),
            self.tick,
            self.siguiente_id,
        )
    }

    /// Reconstruye un mundo desde un save validado (crate-interno).
    /// El RNG se repone por estado crudo, no por semilla: un save
    /// cargado reproduce el stream exacto que siguió al guardar.
    pub(crate) fn desde_guardado(
        semilla: u64,
        tick: u64,
        siguiente_id: u32,
        rng_estado: u64,
        mut entidades: Vec<Entidad>,
        proyectiles: Vec<Proyectil>,
        nombres: HashMap<String, Id>,
        plantillas_proy: Vec<ProyectilDef>,
        vars_globales_def: HashMap<String, VarDef>,
        vars: HashMap<String, i64>,
        stocks_def: HashMap<String, HashMap<String, VarDef>>,
        stocks: HashMap<String, HashMap<String, i64>>,
    ) -> Self {
        for entidad in &mut entidades {
            ordenar_objetivos_entidad(entidad);
        }
        Self {
            tick,
            semilla,
            entidades,
            empuje_pendiente: HashMap::new(),
            proyectiles,
            plantillas_proy,
            rng: Rng::con_estado(rng_estado),
            siguiente_id,
            nombres,
            mapa: None,
            tiles: TileCatalog::new(),
            tile_pasa: Vec::new(),
            tile_vista: Vec::new(),
            tile_costos: Vec::new(),
            tile_costos_denso: Vec::new(),
            tile_efecto_mods: Vec::new(),
            tile_efecto_mods_avanza: Vec::new(),
            tile_efecto_solo_avanza: Vec::new(),
            tile_efecto_dominios: Vec::new(),
            hay_efecto_tiles: false,
            hay_efecto_radio: false,
            hay_global_radio: false,
            modificadores_globales: Vec::new(),
            globales_activas: std::cell::Cell::new(None),
            casillas: BTreeMap::new(),
            drops: BTreeMap::new(),
            vars_globales_def,
            vars,
            stocks_def,
            stocks,
            equipos: HashMap::new(),
            spawn_defs: HashMap::new(),
            manifiesto_hash: String::new(),
            cron: Vec::new(),
            cron_aplicado: None,
            ruta: Vec::new(),
            eventos: Vec::new(),
            items: HashMap::new(),
            usos: HashMap::new(),
            efectos_item: HashMap::new(),
            cercania_item: HashMap::new(),
            noticias: VecDeque::new(),
            seq_noticias: 0,
            hechos: Vec::new(),
            efectos: VecDeque::new(),
            ultimo_fin: None,
            revision: 0,
            foto: crate::agencia::Foto::vacía(),
            asiento: None,
            externos: BTreeSet::new(),
            tags_spawn: HashMap::new(),
            bandas: None,
            campos_flujo: FastMap::default(),
            campos_orden: VecDeque::new(),
            campos_epoch: 0,
            anclas_epoch: 0,
            stats_campos: std::cell::Cell::new(0),
            stats_navegable: std::cell::Cell::new(0),
            stats_recta_llamadas: std::cell::Cell::new(0),
            stats_recta_pasa: std::cell::Cell::new(0),
            bloques_pasa: std::cell::RefCell::new(FastMap::default()),
            bloques_pasa_orden: std::cell::RefCell::new(VecDeque::new()),
            bloques_pasa_bytes: std::cell::Cell::new(0),
            campos_bloque: std::cell::RefCell::new(FastMap::default()),
            campos_bloque_orden: std::cell::RefCell::new(VecDeque::new()),
            campos_bloque_bytes: std::cell::Cell::new(0),
            vistas_tabla: std::cell::RefCell::new(FastMap::default()),
            bordes_conectados: std::cell::RefCell::new(FastMap::default()),
            borde_denso: std::cell::RefCell::new(BordeDensoCache::default()),
            pasa_disco: std::cell::RefCell::new(FastMap::default()),
            campos_locales: std::cell::RefCell::new(FastMap::default()),
            campos_locales_orden: std::cell::RefCell::new(VecDeque::new()),
            campos_locales_bytes: std::cell::Cell::new(0),
            segmentos_camino: std::cell::RefCell::new(FastMap::default()),
            segmentos_camino_orden: std::cell::RefCell::new(VecDeque::new()),
            segmentos_camino_bytes: std::cell::Cell::new(0),
            stats_bloques: std::cell::Cell::new(0),
            stats_locales: std::cell::Cell::new(0),
            stats_presupuesto: std::cell::Cell::new(0),
            pasa_tablas: std::cell::RefCell::new(FastMap::default()),
            profundidad_area: 0,
            scratch_tick: ScratchTick::default(),
        }
    }

    /// Repone el estado crudo del RNG — tras cargar sobre el
    /// manifiesto el resto del stream sigue al save.
    pub(crate) fn restaurar_estado_rng(&mut self, rng_estado: u64) {
        self.rng = Rng::con_estado(rng_estado);
    }

    /// Repone la revisión del save y re-ancla la foto de agencia: cargar
    /// no es una mutación y el primer `paso` no debe subirla por eso.
    pub(crate) fn restaurar_revision(&mut self, revision: u64) {
        self.revision = revision;
        self.foto = crate::agencia::foto(self);
    }

    /// Copia la tabla de nombres (para el save).
    pub(crate) fn nombres(&self) -> HashMap<String, Id> {
        self.nombres.clone()
    }









    /// Par para el save: defs globales y estado.
    pub(crate) fn vars_globales_guardados(
        &self,
    ) -> (HashMap<String, VarDef>, HashMap<String, i64>) {
        (self.vars_globales_def.clone(), self.vars.clone())
    }




    /// Trio para el save: defs y estado de los stocks por bando.
    pub(crate) fn stocks_guardados(
        &self,
    ) -> (
        HashMap<String, HashMap<String, VarDef>>,
        HashMap<String, HashMap<String, i64>>,
    ) {
        (self.stocks_def.clone(), self.stocks.clone())
    }













































}

fn sat_i32(v: i64) -> i32 {
    v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

#[cfg(test)]
mod pruebas;
