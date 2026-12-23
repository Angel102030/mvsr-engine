//! Marco: retrato puro de la rejilla derivado del mundo para que los drivers
//! pinten sin releer `Mundo`. La presentación nunca vive dentro del modelo:
//! es una copia nueva por paso, determinista, jamás parte del digest del
//! replay ni del save.

use vocabulario::color::ColorName;

use crate::mundo::{Id, Mundo};

/// Una celda del retrato. `simbolo`/`actor` los resuelve el motor (solo
/// conoce terreno e identidad de cuerpos); los colores quedan reservados
/// hasta que el contenido declare tiles — véase el plan del corte 26.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Celda {
    /// `#` muro, `.` piso (engine no conoce otro terreno hoy).
    pub simbolo: char,
    /// Reserva aditiva: hoy siempre `None` — el contenido
    /// MVSR no porta colores de tiles.
    pub frente: Option<ColorName>,
    /// Reserva aditiva: hoy siempre `None`.
    pub fondo: Option<ColorName>,
    /// Cuerpo sobre la celda. Retrato de un cuerpo por celda: varios
    /// solapados → gana el de menor id (inserción monótona). `None` = vacío.
    pub actor: Option<Id>,
}

/// Retrato bidimensional del mundo en un paso, row-major. `origen` reserva
/// el ancla de viewport; hoy siempre `(0, 0)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marco {
    pub columnas: u32,
    pub filas: u32,
    pub celdas: Vec<Celda>,
    pub origen: (u32, u32),
}

impl Marco {
    /// Copia derivada del mundo; `None` si el mundo no declara mapa (el
    /// contenido sin rejilla no se pinta).
    pub fn desde_mundo(mundo: &Mundo) -> Option<Self> {
        Self::desde_mundo_en(mundo, (0, 0), u32::MAX, u32::MAX)
    }

    /// Copia derivada recortada a una ventana del mundo (M105 C3):
    /// `origen`/`columnas`/`filas` en celdas del mundo, clampeadas
    /// al mapa; `Marco.origen` guarda la esquina real recortada y
    /// las coordenadas de `celda()` son locales a la ventana. En un
    /// mapa de 9M celdas construir el retrato completo por frame
    /// cuesta ~81 ms: el driver pide solo lo que la cámara ve.
    pub fn desde_mundo_en(
        mundo: &Mundo,
        origen: (i32, i32),
        columnas: u32,
        filas: u32,
    ) -> Option<Self> {
        Self::desde_mundo_en_capa(
            mundo,
            origen,
            columnas,
            filas,
            mundo.entrada_cima().unwrap_or(0),
        )
    }

    /// Como `desde_mundo_en` pero retratando una planta concreta
    /// (M107 Corte 4): el sólido y el actor de cada celda son los de
    /// esa capa — el cutaway del conductor.
    pub fn desde_mundo_en_capa(
        mundo: &Mundo,
        origen: (i32, i32),
        columnas: u32,
        filas: u32,
        capa: u16,
    ) -> Option<Self> {
        // Fuera del modo Z la única planta con física es la cima: la
        // capa pedida se normaliza a ella (terreno y actor a la par).
        let capa = if mundo.capas_z() {
            capa
        } else {
            mundo.entrada_cima().unwrap_or(0)
        };
        let mapa = mundo.mapa()?;
        let (ancho, alto) = (mapa.ancho(), mapa.alto());
        let x0 = origen.0.clamp(0, ancho);
        let y0 = origen.1.clamp(0, alto);
        let columnas = columnas.min((ancho - x0).max(0) as u32);
        let filas = filas.min((alto - y0).max(0) as u32);
        let mut celdas = Vec::with_capacity((columnas as usize) * (filas as usize));
        for y in y0..y0 + filas as i32 {
            for x in x0..x0 + columnas as i32 {
                celdas.push(Celda {
                    simbolo: if mapa.es_solida_en(x, y, capa as usize) { '#' } else { '.' },
                    frente: None,
                    fondo: None,
                    actor: None,
                });
            }
        }
        for entidad in mundo.entidades() {
            if entidad.capa != capa {
                continue;
            }
            let (cx, cy) = entidad.pos.celda();
            let (lx, ly) = (cx - x0, cy - y0);
            if lx < 0 || ly < 0 || lx >= columnas as i32 || ly >= filas as i32 {
                continue;
            }
            let idx = (ly as u32 * columnas + lx as u32) as usize;
            // Solo el primer cuerpo escribe: inserción monótona => menor id gana.
            if celdas[idx].actor.is_none() {
                celdas[idx].actor = Some(entidad.id);
            }
        }
        Some(Marco {
            columnas,
            filas,
            celdas,
            origen: (x0 as u32, y0 as u32),
        })
    }

    /// Lectura con límites; fuera del retrato → `None`, nunca pánico.
    pub fn celda(&self, x: u32, y: u32) -> Option<&Celda> {
        if x >= self.columnas || y >= self.filas {
            return None;
        }
        Some(&self.celdas[(y * self.columnas + x) as usize])
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::pos::Pos;
    use crate::Mapa;

    #[test]
    fn mundo_sin_mapa_no_deriva_marco() {
        let mundo = Mundo::nuevo(7);
        assert!(Marco::desde_mundo(&mundo).is_none());
    }

    #[test]
    fn el_terreno_se_pinta_con_hashes_y_pisos() {
        let mapa = Mapa::desde_texto(".#\n..", "#").unwrap();
        let mundo = Mundo::nuevo(7).con_mapa(mapa);
        let marco = Marco::desde_mundo(&mundo).expect("con mapa hay marco");
        assert_eq!(marco.columnas, 2);
        assert_eq!(marco.filas, 2);
        assert_eq!(marco.origen, (0, 0));
        assert_eq!(marco.celda(1, 0).map(|c| c.simbolo), Some('#'));
        assert_eq!(marco.celda(0, 0).map(|c| c.simbolo), Some('.'));
        assert_eq!(marco.celda(1, 1).map(|c| c.simbolo), Some('.'));
    }

    #[test]
    fn el_cuerpo_aparece_en_su_celda_y_gana_el_menor_id() {
        let mapa = Mapa::desde_texto("....", "#").unwrap();
        let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
        let uno = mundo.engendrar(Pos::desde_celda(1, 0), (0, 0));
        let dos = mundo.engendrar(Pos::desde_celda(1, 0), (0, 0));
        let marco = Marco::desde_mundo(&mundo).expect("con mapa hay marco");
        assert_eq!(marco.celda(1, 0).and_then(|c| c.actor), Some(uno));
        assert!(uno < dos);
    }

    #[test]
    fn el_cuerpo_fuera_de_la_rejilla_se_ignora_sin_panico() {
        let mapa = Mapa::desde_texto("..", "#").unwrap();
        let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
        mundo.engendrar(Pos::desde_celda(-1, 3), (0, 0));
        let marco = Marco::desde_mundo(&mundo).expect("con mapa hay marco");
        assert!(marco.celdas.iter().all(|c| c.actor.is_none()));
    }

    #[test]
    fn la_ventana_recorta_el_marco_al_rectangulo_pedido() {
        let mapa = Mapa::desde_texto("....\n.##.\n....\n....", "#").unwrap();
        let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
        let dentro = mundo.engendrar(Pos::desde_celda(2, 2), (0, 0));
        let fuera = mundo.engendrar(Pos::desde_celda(0, 0), (0, 0));
        // Ventana con origen y tamaño más allá del mapa: se clampea.
        let marco = Marco::desde_mundo_en(&mundo, (1, 1), 99, 99).expect("hay ventana");
        assert_eq!(marco.origen, (1, 1));
        assert_eq!((marco.columnas, marco.filas), (3, 3));
        assert_eq!(marco.celda(0, 0).map(|c| c.simbolo), Some('#'), "el muro local (1,1)");
        assert_eq!(marco.celda(1, 1).and_then(|c| c.actor), Some(dentro));
        assert!(
            marco.celdas.iter().all(|c| c.actor != Some(fuera)),
            "el cuerpo fuera de la ventana no entra"
        );
        // Origen fuera del mapa por la derecha: ventana vacía, sin pánico.
        let vacio = Marco::desde_mundo_en(&mundo, (99, 0), 10, 10).expect("ventana vacía válida");
        assert_eq!((vacio.columnas, vacio.filas), (0, 4));
    }

    #[test]
    fn celda_fuera_de_rango_devuelve_none() {
        let mapa = Mapa::desde_texto(".", "#").unwrap();
        let mundo = Mundo::nuevo(7).con_mapa(mapa);
        let marco = Marco::desde_mundo(&mundo).expect("con mapa hay marco");
        assert!(marco.celda(1, 0).is_none());
        assert!(marco.celda(0, 1).is_none());
    }
}
