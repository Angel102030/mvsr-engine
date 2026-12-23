//! Vocabulario declarativo de contenido: los tipos que el autor escribe
//! en JSON y que el motor evalúa. Sin tipos de simulación —grid, índice,
//! reloj, Marco ni casillas—: este crate no depende de ningún motor; la
//! evaluación vive en el motor.

#![forbid(unsafe_code)]

pub fn objeto_sin_comentario(raw: &str) -> anyhow::Result<serde_json::Value> {
    let mut valor: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| anyhow::anyhow!("JSON inválido: {e}"))?;
    if let Some(objeto) = valor.as_object_mut() {
        objeto.remove("_comentario");
    }
    Ok(valor)
}

pub mod casilla;
pub mod color;
pub mod def;
pub mod events;
pub mod id;
pub mod rasgo;
pub mod stats;
pub mod vari;

pub use casilla::{CasillaAlCero, CasillaDef, ContenedorDef};
pub use color::ColorName;
pub use def::{Orden};
pub use id::EntityId;
pub use rasgo::{PESO_MAX, PESO_MIN, Pesos, Rasgo};
pub use stats::Stats;
pub use vari::{VarDef, VarLimite};
