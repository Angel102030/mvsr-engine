//! Efectos que el motor entrega a los drivers. Viven en runtime, como
//! `Noticia`; no entran al digest del replay. `Fin` lo guarda el save de
//! fin; `Impacto`/`Explosion` son presentación de un tick y no se
//! persisten.

use std::collections::HashMap;

use crate::vocabulario::events::{Condition, Scope};

use crate::faro::FinJuego;
use crate::mundo::{CaraImpacto, Id};
use crate::pos::Pos;
use crate::Mundo;

pub(crate) fn condicion_cumplida(condicion: &Condition, vars: &HashMap<String, i64>) -> bool {
    match condicion {
        Condition::Var {
            var,
            gte,
            lte,
            scope,
        } => {
            // `vars` es el mapa de la entidad que se evalúa (estación,
            // etc.); el alcance propio nombra esa misma var homónima.
            if matches!(scope, Some(Scope::Bando(_))) {
                return false;
            }
            let Some(valor) = vars.get(var).copied() else {
                return false;
            };
            gte.is_none_or(|min| valor >= min as i64)
                && lte.is_none_or(|max| valor <= max as i64)
        }
        Condition::All { list } => list
            .iter()
            .all(|hija| condicion_cumplida(hija, vars)),
        Condition::Any { list } => list
            .iter()
            .any(|hija| condicion_cumplida(hija, vars)),
        Condition::Not { inner } => !condicion_cumplida(inner, vars),
        // El faro rechaza estas capabilities al cargar; una condición
        // construida a mano que llegue aquí no cumple.
        _ => false,
    }
}

/// Tope de la cola de efectos sin drenar: si un driver no llama a
/// `drenar_efectos()`, se descartan los efectos más viejos en vez de
/// acumular memoria sin límite.
pub const EFECTOS_TOPE: usize = 1024;

/// Resultado de un fin declarado por el contenido, ya resuelto.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FinEstado {
    pub victoria: bool,
    pub mensaje: String,
}

/// Salida discreta del motor hacia los drivers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// El contenido declaró un fin y su condición se cumplió.
    Fin(FinEstado),
    /// Daño efectivo a un cuerpo (mismo contenido que el hecho interno
    /// `Hecho::Dano`): proyección pública mínima para que un driver
    /// reaccione a la cara golpeada y al daño recibido.
    Dano {
        victima: Id,
        agresor: Option<Id>,
        cantidad: i32,
        canal: Option<String>,
        cara: Option<CaraImpacto>,
    },
    /// Un ataque instantáneo pegó. Los drivers pintan el rayo.
    Impacto { desde: Pos, hasta: Pos, radio: i32 },
    /// Un proyectil con área agotó su TTL: el driver pinta el
    /// estallido en `centro` con `radio`.
    Explosion { centro: Pos, radio: i32 },
}

impl Mundo {
    /// Encola un efecto para los drivers respetando el tope de la cola.
    pub(crate) fn emitir_efecto(&mut self, efecto: Effect) {
        if self.efectos.len() >= EFECTOS_TOPE {
            self.efectos.pop_front();
        }
        self.efectos.push_back(efecto);
    }

    /// Condición de fin que hoy se cumple. Derrota manda sobre victoria,
    /// igual que el estado publica desde el manifiesto.
    pub fn fin_declarado(&self, fin: &FinJuego) -> Option<FinEstado> {
        // El primer fin observado es final: una partida no se gana y
        // luego se pierde porque una oleada llegue después.
        if let Some(estado) = &self.ultimo_fin {
            return Some(estado.clone());
        }
        if let Some(condicion) = &fin.derrota
            && self.cumple_en(&condicion.cuando, self.asiento())
        {
            return Some(FinEstado {
                victoria: false,
                mensaje: condicion.mensaje.clone(),
            });
        }
        if let Some(condicion) = &fin.victoria
            && self.cumple_en(&condicion.cuando, self.asiento())
        {
            return Some(FinEstado {
                victoria: true,
                mensaje: condicion.mensaje.clone(),
            });
        }
        None
    }

    /// Publica el efecto solo en la transición; llamarlo cada tick no
    /// duplica la pantalla de fin.
    pub fn observar_fin(&mut self, fin: &FinJuego) {
        let estado = self.fin_declarado(fin);
        if self.ultimo_fin != estado {
            if let Some(estado) = &estado {
                self.emitir_efecto(Effect::Fin(estado.clone()));
            }
            self.ultimo_fin = estado;
        }
    }

    /// Entrega y vacía la cola de efectos del tick (acotada a
    /// `EFECTOS_TOPE`; si no se drena, los más viejos se descartan).
    pub fn drenar_efectos(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.efectos).into_iter().collect()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::faro::FinCondicion;

    fn var_igual(var: &str, eq: i32) -> Condition {
        Condition::Var {
            var: var.into(),
            gte: Some(eq),
            lte: Some(eq),
            scope: None,
        }
    }

    fn fin() -> FinJuego {
        FinJuego {
            derrota: Some(FinCondicion {
                cuando: var_igual("combustible", 0),
                mensaje: "te quedaste sin combustible".into(),
            }),
            victoria: Some(FinCondicion {
                cuando: var_igual("botin", 3),
                mensaje: "botín completo".into(),
            }),
        }
    }

    #[test]
    fn la_derrota_gana_sobre_la_victoria() {
        let mut mundo = Mundo::nuevo(7);
        mundo.vars.insert("combustible".into(), 0);
        mundo.vars.insert("botin".into(), 3);
        let estado = mundo.fin_declarado(&fin()).expect("hay fin");
        assert!(!estado.victoria);
        assert_eq!(estado.mensaje, "te quedaste sin combustible");
    }

    #[test]
    fn el_primer_fin_es_final() {
        let mut mundo = Mundo::nuevo(7);
        mundo.vars.insert("botin".into(), 3);
        mundo.observar_fin(&fin());
        assert!(mundo.fin_declarado(&fin()).expect("victoria").victoria);
        // Una derrota posterior no reescribe una partida ya ganada.
        mundo.vars.insert("combustible".into(), 0);
        mundo.observar_fin(&fin());
        let estado = mundo.fin_declarado(&fin()).expect("fin");
        assert!(estado.victoria, "el primer fin se conserva");
        assert_eq!(estado.mensaje, "botín completo");
    }

    #[test]
    fn el_fin_por_censo_cuenta_vivos() {
        // `Count` en fin se evalúa contra el mundo (cumple_en), no
        // solo contra la pizarra de vars.
        let mut mundo = Mundo::nuevo(7);
        for x in [1, 2] {
            mundo.engendrar_def(
                crate::Pos::centro_celda(x, 0),
                (0, 0),
                "rata",
                crate::Cuerpo::nuevo(),
            );
        }
        let fin = crate::faro::FinJuego {
            victoria: Some(crate::faro::FinCondicion {
                cuando: crate::vocabulario::events::Condition::Count {
                    mob: Some("rata".to_string()),
                    bando: None,
                    gte: Some(2),
                    lte: None,
                    radius: None,
                    area: None,
                    de: None,
                    mas_cerca_de: None,
                    que_de: None,
                },
                mensaje: "hay ratas de sobra".to_string(),
            }),
            derrota: None,
        };
        let estado = mundo.fin_declarado(&fin).expect("el censo dispara el fin");
        assert!(estado.victoria);
        assert_eq!(estado.mensaje, "hay ratas de sobra");
    }

    #[test]
    fn la_cola_de_efectos_es_acotada() {
        let mut mundo = Mundo::nuevo(7);
        for i in 0..(EFECTOS_TOPE + 5) {
            mundo.emitir_efecto(Effect::Explosion {
                centro: crate::Pos::new(i as i32, 0),
                radio: 1,
            });
        }
        let efectos = mundo.drenar_efectos();
        assert_eq!(efectos.len(), EFECTOS_TOPE);
        assert_eq!(
            efectos[0],
            Effect::Explosion {
                centro: crate::Pos::new(5, 0),
                radio: 1,
            },
            "sin drenar se descartan los más viejos"
        );
    }

    #[test]
    fn el_efecto_se_emite_una_sola_vez_y_se_drena() {
        let mut mundo = Mundo::nuevo(7);
        mundo.vars.insert("botin".into(), 3);
        mundo.observar_fin(&fin());
        mundo.observar_fin(&fin());
        assert_eq!(mundo.drenar_efectos().len(), 1);
        assert!(mundo.drenar_efectos().is_empty());
    }

    #[test]
    fn sin_condicion_no_hay_efecto() {
        let mut mundo = Mundo::nuevo(7);
        mundo.vars.insert("botin".into(), 1);
        mundo.observar_fin(&fin());
        assert!(mundo.drenar_efectos().is_empty());
    }

    #[test]
    fn los_efectos_no_entran_en_estado_ni_en_save() {
        let mut mundo = Mundo::nuevo(7);
        mundo.vars.insert("botin".into(), 3);
        let antes = (mundo.estado_cuantizado(), mundo.vientre());
        mundo.observar_fin(&fin());
        assert_eq!(antes, (mundo.estado_cuantizado(), mundo.vientre()));
    }
    #[test]
    fn el_fin_por_var_propia_lee_la_entidad_del_asiento() {
        let mut mundo = Mundo::nuevo(7);
        let jugador = mundo.engendrar_def(
            crate::Pos::desde_celda(1, 1),
            (0, 0),
            "jugador",
            crate::Cuerpo {
                vars: HashMap::from([(
                    "frio".to_string(),
                    crate::mundo::VarDef {
                        init: 0,
                        min: Some(0),
                        max: Some(100),
                        cuenta_regresiva: false,
                        al_cero_entidad: None,
                    },
                )]),
                ..crate::Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador));
        let fin = FinJuego {
            derrota: Some(FinCondicion {
                cuando: Condition::Var {
                    var: "frio".into(),
                    gte: None,
                    lte: Some(0),
                    scope: Some(Scope::Propio),
                },
                mensaje: "te congelaste".into(),
            }),
            victoria: None,
        };
        let estado = mundo.fin_declarado(&fin).expect("derrota por var propia");
        assert!(!estado.victoria);
        assert_eq!(estado.mensaje, "te congelaste");
        let sin_asiento = Mundo::nuevo(7);
        assert!(
            sin_asiento.fin_declarado(&fin).is_none(),
            "sin asiento la var propia no resuelve y no dispara el fin"
        );
    }

}
