//! Contadores del contenido (M62): la forma `vars` que mundo, bando y
//! entidad comparten. Puro datos; el recorte vive aquí (mismo
//! invariante que el motor turnos aplica al aplicar.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VarLimite {
    #[serde(default)]
    pub min: Option<i32>,
    #[serde(default)]
    pub max: Option<i32>,
}

/// Contador declarado: valor inicial y topes. Un solo tipo para todos los
/// dueños (mundo, bando, entidad): la declaración es la misma, lo que
/// cambia es quién la usa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VarDef {
    #[serde(default)]
    pub init: i32,
    #[serde(flatten)]
    pub limite: VarLimite,
}

impl VarLimite {
    pub fn aplica(&self, valor: i32) -> i32 {
        let mut recorte = valor;
        if let Some(min) = self.min {
            recorte = recorte.max(min);
        }
        if let Some(max) = self.max {
            recorte = recorte.min(max);
        }
        recorte
    }
}

