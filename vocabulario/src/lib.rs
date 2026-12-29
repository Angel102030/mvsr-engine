//! Vocabulario declarativo de contenido: los tipos que el autor escribe
//! en JSON y que el motor evalúa. Sin tipos de simulación (grid, índice
//! ni reloj): este crate no depende de ningún motor; la evaluación vive
//! en el motor.

#![forbid(unsafe_code)]

pub mod casilla;
pub mod color;
pub mod def;
pub mod events;
pub mod id;
pub mod vari;

pub use casilla::{CasillaAlCero, CasillaDef, ContenedorDef};
pub use color::ColorName;
pub use id::EntityId;
pub use vari::{VarDef, VarLimite};
