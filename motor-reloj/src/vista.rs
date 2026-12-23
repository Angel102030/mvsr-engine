//! Vista por actor: proyección pura de `Mundo` para un actor y radio, con la
//! FOV del actor. Sirve a clientes para leer celdas, tiles, ocupantes y drops
//! sin duplicar la lógica. No sabe de JSON, sesiones ni red.

use std::collections::BTreeMap;

use crate::mundo::{Id, ItemStack, Mundo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vista {
    pub centro: (i32, i32),
    pub radio: i32,
    pub celdas: Vec<CeldaVista>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CeldaVista {
    pub x: i32,
    pub y: i32,
    pub visible: bool,
    /// `None` si la celda no es visible o cae fuera del mapa.
    pub detalle: Option<DetalleCelda>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetalleCelda {
    pub solida: bool,
    pub ocupantes: Vec<Id>,
    pub drops: Vec<ItemStack>,
    pub tile_id: Option<u16>,
    pub casilla: Option<BTreeMap<String, i64>>,
    pub entradas: Vec<EntradaVista>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaVista {
    pub entrada: u16,
    pub tile_id: Option<u16>,
    pub casilla: Option<BTreeMap<String, i64>>,
}

/// Barrio cuadrado `radio` centrado en el actor, con su FOV. Las celdas
/// invisibles o fuera del mapa no llevan detalle.
pub fn vista(mundo: &Mundo, actor: Id, radio: i32) -> Result<Vista, &'static str> {
    let Some(origen) = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
    else {
        return Err("no_registrado");
    };
    let Some(mapa) = mundo.mapa() else {
        return Err("sin_mapa");
    };
    let (cx, cy) = origen.pos.celda();
    let mut celdas = Vec::new();
    for dy in -radio..=radio {
        for dx in -radio..=radio {
            let (x, y) = (cx + dx, cy + dy);
            let visible = mundo.linea_visible_en_presupuesto(
                origen.vista,
                origen.vista_presupuesto,
                (cx, cy),
                origen.capa,
                (x, y),
                origen.capa,
            );
            let dentro = x >= 0 && y >= 0 && x < mapa.ancho() && y < mapa.alto();
            let detalle = if visible && dentro {
                Some(detalle_en(mundo, x, y, origen.capa).expect("celda dentro del mapa"))
            } else {
                None
            };
            celdas.push(CeldaVista {
                x,
                y,
                visible,
                detalle,
            });
        }
    }
    Ok(Vista {
        centro: (cx, cy),
        radio,
        celdas,
    })
}

/// Detalle de una celda del mapa para la vista del cliente (cima).
pub fn detalle(mundo: &Mundo, x: i32, y: i32) -> Result<DetalleCelda, &'static str> {
    detalle_en(mundo, x, y, mundo.entrada_cima().unwrap_or(0))
}

/// Detalle de una celda en una planta (M107 Corte 2): ocupantes y
/// drops solo de esa capa; el resto de la ficha (entradas/casilla)
/// sigue describiendo la pila completa.
pub fn detalle_en(mundo: &Mundo, x: i32, y: i32, capa: u16) -> Result<DetalleCelda, &'static str> {
    let Some(mapa) = mundo.mapa() else {
        return Err("sin_mapa");
    };
    if x < 0 || y < 0 || x >= mapa.ancho() || y >= mapa.alto() {
        return Err("fuera_mapa");
    }
    let ocupantes = mundo
        .entidades()
        .iter()
        .filter(|entidad| {
            entidad.pos.celda() == (x, y)
                && entidad.capa == capa
                && matches!(entidad.ubicacion, crate::mundo::Ubicacion::Libre)
        })
        .map(|entidad| entidad.id)
        .collect();
    let entradas = if mapa.estratos() > 1 {
        (0..mapa.estratos())
            .map(|entrada| {
                let entrada = entrada as u16;
                EntradaVista {
                    entrada,
                    tile_id: mundo.tile_en(x, y, entrada),
                    casilla: mundo.casilla_vars_en(x, y, entrada),
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(DetalleCelda {
        solida: mapa.es_solida_en(x, y, capa as usize),
        ocupantes,
        drops: mundo.drops_en_capa(x, y, capa).to_vec(),
        tile_id: mundo.tile_en_capa(x, y, capa),
        casilla: mundo.casilla_vars_en(x, y, capa),
        entradas,
    })
}

#[cfg(test)]
mod pruebas {
    use std::path::PathBuf;

    use super::*;

    fn raiz() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido")
    }

    #[test]
    fn la_vista_usa_la_fov_y_el_centro_del_actor() {
        crate::faro::asegurar_mapas_prueba();
        let manifiesto = crate::faro::cargar(&raiz(), "lab_los_mvsr").expect("lab LOS");
        let actor = manifiesto.jugador_vivo().expect("jugador");
        let vista8 = vista(&manifiesto.mundo, actor, 8).expect("vista");
        let origen = manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == actor)
            .expect("actor");
        assert_eq!(vista8.centro, origen.pos.celda());
        assert_eq!(vista8.celdas.len(), 17 * 17);
        assert!(
            vista8
                .celdas
                .iter()
                .any(|celda| celda.visible && celda.detalle.is_some()),
            "la vista ve al menos su celda"
        );
        let pequena = vista(&manifiesto.mundo, actor, 1).expect("vista radio 1");
        assert_eq!(pequena.celdas.len(), 9);
        assert_eq!(pequena.celdas[4].x, vista8.centro.0);
    }

    #[test]
    fn la_vista_falla_sin_mapa_o_actor() {
        crate::faro::asegurar_mapas_prueba();
        let manifiesto = crate::faro::cargar(&raiz(), "lab_wire").expect("lab wire");
        let actor = manifiesto.jugador_vivo().expect("jugador");
        assert_eq!(vista(&manifiesto.mundo, actor, 4), Err("sin_mapa"));
        assert_eq!(
            vista(&manifiesto.mundo, Id(999), 4),
            Err("no_registrado")
        );
    }
}
