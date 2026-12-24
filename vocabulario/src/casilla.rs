//! Casilla y contenedor declarados (D7 purga M106): puro datos del
//! contenido MVS-R; el runtime resuelve la transición y los contenedores
//! sobre esta forma.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::def::DropSpec;
use crate::vari::VarDef;

/// Bloque `casilla` de un tile: contadores propios y transición única
/// al caer una var a cero. `tile` del `al_cero` es el id del tile
/// destino en el manifiesto, validado al cargar el catálogo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CasillaDef {
    #[serde(default)]
    pub vars: BTreeMap<String, VarDef>,
    #[serde(default, rename = "al_cero")]
    pub al_cero: Option<CasillaAlCero>,
}

/// Transición al llegar la var nombrada a cero: a qué tile cambia la
/// celda y qué botín suelta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CasillaAlCero {
    /// Nombre de la var que dispara la transición.
    pub var: String,
    /// Tile destino del swap.
    pub tile: String,
    #[serde(default)]
    pub drops: Vec<DropSpec>,
}

/// Configuración declarada de un contenedor: qué acepta, cuántos
/// stacks distintos y cuánta capacidad por dimensión; `equipo` marca
/// los slots de los que se lee el equipo. El estado (los ítems) vive
/// en la entidad; esto es contenido por def. Las mecánicas locales de
/// un motor (p. ej. el emisor de M92.5b en el reloj) se envuelven
/// fuera de este núcleo, no dentro.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContenedorDef {
    /// Tags de ítem que acepta; vacío = cualquiera.
    #[serde(default)]
    pub acepta: Vec<String>,
    /// Stacks distintos máximos; ausente = sin tope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
    /// Capacidad por dimensión (nombres del registro `capacidades`).
    #[serde(default)]
    pub capacidad: HashMap<String, u32>,
    /// El equipo se lee de los contenedores con esta marca.
    #[serde(default, skip_serializing_if = "es_falso")]
    pub equipo: bool,
}

fn es_falso(valor: &bool) -> bool {
    !*valor
}
