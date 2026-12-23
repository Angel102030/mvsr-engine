//! El formato del mapa binario de runtime (M76).
//!
//! Lo usan dos bandas que no se deben conocer: el **compilador** escribe
//! el archivo desde la fuente de autoría y el **motor** lo lee por
//! chunks. Aquí vive solo el acuerdo en bytes —cabecera, estratos de
//! IDs, RLE e índice de chunks— para que ninguno tenga que conocer al
//! otro. No sabe de tiles, de símbolos ni de contenido: solo de enteros
//! y bytes.

#![forbid(unsafe_code)]

/// Tamaño canónico de chunk del formato v1.
pub const CHUNK: usize = 32;

/// Bit 0 del plano de flags: la celda bloquea movimiento/colisión.
/// El binario no conoce el nombre; lo comparten compilador y motor.
pub const FLAG_SOLIDO: u8 = 1;

pub mod cabecera;
pub mod escritor;
pub mod lector;
pub mod rle;

pub use cabecera::{Cabecera, MAGIC, TAM_CABECERA, VERSION};
pub use escritor::Escritor;
pub use lector::Lector;
