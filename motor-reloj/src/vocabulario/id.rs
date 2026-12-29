//! Identificadores del contenido: verdaderas identidades
//! estables, no punteros. El motor las guarda, las serializa en
//! saves y las publica en el catálogo.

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
