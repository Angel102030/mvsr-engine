//! Identificadores del contenido (M62, Ruta A): verdaderas identidades
//! estables, no punteros. Los motores las guardan, las serializan en
//! saves y las publican en el catálogo.

use serde::{Deserialize, Serialize};

/// Identificador estable de una entidad; nunca un índice (los índices
/// mueren y los saves tendrían designación rota).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EntityId(u64);

impl EntityId {
    pub fn nuevo(valor: u64) -> Self {
        EntityId(valor)
    }

    pub fn valor(self) -> u64 {
        self.0
    }
}
