//! Tipos auxiliares compartidos por eventos y casillas del contenido MVS-R.
//! Sin modelo de actor ni gramática de turnos: solo lo que el faro MVS-R lee.

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoRuta {
    #[default]
    Loop,
    Pingpong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RutaSpec {
    #[serde(rename = "points")]
    pub puntos: Vec<PuntoRuta>,
    #[serde(default, rename = "mode")]
    pub modo: ModoRuta,
    #[serde(default, rename = "wait")]
    pub espera: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PuntoRuta {
    XY([i32; 2]),
    Marcador(String),
    Azar {
        #[serde(rename = "random")]
        cantidad: u32,
        #[serde(rename = "area")]
        area: crate::events::Area,
    },
}

impl RutaSpec {
    /// Sustituye las zonas de la ruta por los rects del mapa; las rutas
    /// corren en carga, así que aquí es donde se resuelven.
    pub fn resolver_area(
        &mut self,
        zonas: &std::collections::HashMap<String, [i32; 4]>,
    ) -> Result<()> {
        for punto in &mut self.puntos {
            if let PuntoRuta::Azar { area, .. } = punto {
                let rect = crate::events::resolver_area(area, zonas)?;
                *area = rect;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blanco {
    #[serde(rename = "player")]
    Jugador,
    Mob(String),
    #[serde(rename = "faction")]
    Bando(String),
    Item(String),
    Tile(char),
    /// El mob que evalúa la condición o ejecuta la acción: "yo".
    #[serde(rename = "self")]
    Propio,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropSpec {
    pub item: String,
    #[serde(default = "default_chance")]
    pub chance: u8,
    #[serde(default)]
    pub count: Count,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Count {
    Fixed(u32),
    Range { min: u32, max: u32 },
}

impl Count {
    pub fn resolver(&self, dado: u64) -> u32 {
        match self {
            Count::Fixed(n) => (*n).max(1),
            Count::Range { min, max } => {
                let (min, max) = ((*min).max(1), (*max).max(1));
                if max <= min {
                    min
                } else {
                    min + (dado % ((max - min + 1) as u64)) as u32
                }
            }
        }
    }
}

impl Default for Count {
    fn default() -> Self {
        Count::Fixed(1)
    }
}

fn default_chance() -> u8 {
    100
}
