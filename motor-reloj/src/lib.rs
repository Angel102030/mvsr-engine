//! Motor realtime determinista (MVS-R): mundo en punto fijo, tick por pasos y
//! RNG determinista. Sin E/S ni reloj de pared: el driver decide cuándo
//! llamar `Mundo::paso()`. La simulación es pura; la presentación vive del
//! otro lado de la frontera (`docs/DISENO.md`).

#![forbid(unsafe_code)]

pub mod agencia;
mod dominios;
pub mod efectos;
pub mod faro;
pub mod item;
pub mod marco;
mod mapa;
mod mundo;
mod pos;
pub mod replay;
pub mod rng;
pub mod rumbo;
pub mod save;
pub mod tile;
pub mod vista;
pub mod vocabulario;

pub use mapa::Mapa;
pub use marco::{Celda, Marco};
pub use efectos::{EFECTOS_TOPE, Effect, FinEstado};
pub use agencia::{Audiencia, Oferta, TargetRef, digest as digest_foto};
pub use mundo::{
    AplicaGlobal, AtaqueDef, Banda, BandasConfig, BlindajeDireccional, CapaDef, CaraImpacto,
    CasillaRuntime, Colision, CondicionReaccion, ContenedorDef, EfectoDef, EfectoOp,
    FalloffArea, ImpactoArea,
    LineaVista, ModificadorGlobal, RadioSinLos,
    Cuerpo, Entidad, Estadisticas, HpAlTransformar, Id,
    Intencion, Memoria,
    Mundo, Noticia, Objetivo, Orden, Percepcion, Pesos, PoliticaBlanco, Proyectil,
    ProyectilDef, Ranura, Reaccion, RecetaEstacion, TipoAtaque, Torreta, TransporteAlMorir,
    predecir_impacto,
    Ubicacion, Utilidad, VarDestino,
    VarOp, VarDef,
};
pub use item::{EfectoUso, ItemDef, Modificador, Op, Stat, UsoDef};
pub use pos::{DENSIDAD, Pos};
pub use save::SaveMvsr;
pub use tile::{AccionOferta, CasillaAlCero, CasillaDef, OfertaCeldaDef, TileCatalog, TileDef, TileEfecto};
pub use crate::vocabulario::events::Condition;
