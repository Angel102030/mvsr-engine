//! Replay por input: una cinta graba las órdenes y las ofertas discretas
//! emitidas por tick; cargarla sobre un manifiesto fresco reproduce el mundo
//! fase a fase gracias al determinismo (semilla + punto fijo + input). La
//! cinta es input puro: no es un save.

use serde::{Deserialize, Serialize};

use crate::mundo::{Id, Orden};

/// v4: eventos de ciclo de vida (`Controlador`) y atribución
/// por sesión (`sesion`/`seq`) en las entradas. v3 (0.8): un
/// `Batch` aplica N entradas ordenadas con **un** `paso`. v2 y v3 siguen
/// aceptándose al reproducir.
pub const REPLAY_VERSION: u32 = 4;

/// Una entrada por paso: órdenes continuas, una oferta ejecutada,
/// `auto` o un lote del server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum EntradaReplay {
    Ordenes { tick: u64, ordenes: Vec<Orden> },
    Oferta {
        tick: u64,
        #[serde(default)]
        sesion: u64,
        #[serde(default)]
        seq: u64,
        actor: Id,
        oferta: String,
        revision: u64,
    },
    /// Evento de ciclo de vida del server: marca o desmarca el
    /// controlador externo de un actor al llegar a su tick. Sin esto, una
    /// unión tardía o una baja no se pueden reproducir bit a bit.
    Controlador {
        tick: u64,
        #[serde(default)]
        sesion: u64,
        #[serde(default)]
        seq: u64,
        actor: Id,
        externo: bool,
    },
    Auto {
        tick: u64,
        actor: Id,
        torreta: usize,
        activo: bool,
    },
    /// Varias entradas del mismo tick, aplicadas con un solo `paso`.
    /// El orden se conserva: las órdenes derivadas de una oferta se
    /// insertan en la posición de esa oferta, no al final.
    Batch {
        tick: u64,
        #[serde(default)]
        entradas: Vec<EntradaBatch>,
    },
}

/// Entrada ordenada de un `Batch`: una oferta por id o un bloque de
/// órdenes continuas del cliente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum EntradaBatch {
    Oferta {
        #[serde(default)]
        sesion: u64,
        #[serde(default)]
        seq: u64,
        actor: Id,
        oferta: String,
        revision: u64,
    },
    Ordenes {
        #[serde(default)]
        sesion: u64,
        #[serde(default)]
        seq: u64,
        ordenes: Vec<Orden>,
    },
}

impl EntradaReplay {
    pub fn tick(&self) -> u64 {
        match self {
            Self::Ordenes { tick, .. }
            | Self::Oferta { tick, .. }
            | Self::Auto { tick, .. }
            | Self::Controlador { tick, .. }
            | Self::Batch { tick, .. } => *tick,
        }
    }
}

/// La cinta completa (se guarda en saves/mvsr/; gitignored).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayMvsr {
    pub version: u32,
    pub juego: String,
    pub seed: u64,
    pub tick_inicial: u64,
    pub tick_final: u64,
    pub entradas: Vec<EntradaReplay>,
}

/// El grabador de la sesión: acumula entradas por paso (el bin las empuja).
#[derive(Default, Debug)]
pub struct GrabadorReplay {
    pasos: Vec<EntradaReplay>,
    tick_inicial: u64,
}

impl GrabadorReplay {
    pub fn nuevo() -> Self {
        Self::default()
    }

    pub fn nuevo_desde(tick_inicial: u64) -> Self {
        Self {
            pasos: Vec::new(),
            tick_inicial,
        }
    }

    pub fn tick_inicial(&self) -> u64 {
        self.tick_inicial
    }

    pub fn registrar(&mut self, tick: u64, ordenes: &[Orden]) {
        if ordenes.is_empty() {
            return;
        }
        self.pasos.push(EntradaReplay::Ordenes {
            tick,
            ordenes: ordenes.to_vec(),
        });
    }

    /// Registra la oferta con la revisión de **entrada**, no la que
    /// devuelve el mundo: el replay la revalida igual que el vivo.
    pub fn registrar_oferta(&mut self, tick: u64, actor: Id, oferta: &str, revision: u64) {
        self.pasos.push(EntradaReplay::Oferta {
            tick,
            sesion: 0,
            seq: 0,
            actor,
            oferta: oferta.to_string(),
            revision,
        });
    }

    pub fn registrar_auto(&mut self, tick: u64, actor: Id, torreta: usize, activo: bool) {
        self.pasos.push(EntradaReplay::Auto {
            tick,
            actor,
            torreta,
            activo,
        });
    }

    /// Registra el alta/baja de un controlador externo en su tick: el
    /// replay re-marca en el mismo punto de la cinta.
    pub fn registrar_controlador(&mut self, tick: u64, actor: Id, externo: bool) {
        self.pasos.push(EntradaReplay::Controlador {
            tick,
            sesion: 0,
            seq: 0,
            actor,
            externo,
        });
    }

    /// Graba un lote del server en el orden canónico de los inputs.
    /// Lo derivado por `preparar` no se graba: el replay lo vuelve a
    /// derivar en la misma posición.
    pub fn registrar_batch(&mut self, tick: u64, entradas: &[EntradaBatch]) {
        if entradas.is_empty() {
            return;
        }
        self.pasos.push(EntradaReplay::Batch {
            tick,
            entradas: entradas.to_vec(),
        });
    }

    pub fn entradas(&self) -> usize {
        self.pasos.len()
    }

    pub fn to_replay(self, juego: String, seed: u64, tick_final: u64) -> ReplayMvsr {
        ReplayMvsr {
            version: REPLAY_VERSION,
            juego,
            seed,
            tick_inicial: self.tick_inicial,
            tick_final,
            entradas: self.pasos,
        }
    }
}

/// Reproduce la cinta sobre un mundo ya construido (el manifiesto lo
/// arma el llamador). Cada tick grabado se aplica sobre el tick
/// correspondiente; ticks no grabados consumen paso vacío (igual que
/// una partida sin input externo). Al final avanza hasta `tick_final`
/// para no perder los ticks silenciosos de la cola.
pub fn reproducir(mundo: &mut crate::mundo::Mundo, cinta: &ReplayMvsr) -> Result<usize, String> {
    if ![2, 3, REPLAY_VERSION].contains(&cinta.version) {
        return Err(format!(
            "replay versión {} no soportada (esperadas 2, 3 o {REPLAY_VERSION})",
            cinta.version
        ));
    }
    // La cinta solo es honesta desde el mundo en su tick inicial:
    // avanzar un mundo fresco hasta un tick_inicial mayor inventaría
    // un estado que los inputs grabados no produjeron (sesión cargada
    // de save o recortada con un segundo grabar).
    if cinta.tick_inicial != mundo.tick() {
        return Err(format!(
            "replay: la cinta nace en el tick {} pero el mundo está en {}: reproduce desde el manifiesto fresco de su tick inicial (una sesión cargada de save no se puede reproducir desde cero)",
            cinta.tick_inicial,
            mundo.tick()
        ));
    }
    let mut aplicadas = 0;
    for ent in &cinta.entradas {
        while mundo.tick() < ent.tick() {
            mundo.paso(&[]);
        }
        match ent {
            EntradaReplay::Ordenes { ordenes, .. } => mundo.paso(ordenes),
            EntradaReplay::Oferta {
                actor,
                oferta,
                revision,
                ..
            } => {
                crate::agencia::ejecutar_oferta(mundo, *actor, oferta, *revision)
                    .map_err(|motivo| format!("replay: oferta '{oferta}' falló: {motivo}"))?;
            }
            EntradaReplay::Auto {
                actor,
                torreta,
                activo,
                ..
            } => {
                if !mundo.fijar_auto(*actor, *torreta, *activo) {
                    return Err(format!(
                        "replay: auto de {actor:?} torreta {torreta} no existe"
                    ));
                }
            }
            EntradaReplay::Controlador {
                actor, externo, ..
            } => {
                if !mundo.marcar_controlador(*actor, *externo) {
                    return Err(format!(
                        "replay: controlador de {actor:?} no existe"
                    ));
                }
            }
            EntradaReplay::Batch { entradas, .. } => {
                let mut del_tick = Vec::new();
                for entrada in entradas {
                    match entrada {
                        EntradaBatch::Ordenes { ordenes, .. } => {
                            del_tick.extend(ordenes.clone());
                        }
                        EntradaBatch::Oferta {
                            actor,
                            oferta,
                            revision,
                            ..
                        } => {
                            match crate::agencia::preparar_oferta(
                                mundo, *actor, oferta, *revision,
                            )
                            .map_err(|motivo| {
                                format!("replay: oferta '{oferta}' falló: {motivo}")
                            })? {
                                crate::agencia::Preparada::Ordenes(ordenes) => {
                                    del_tick.extend(ordenes)
                                }
                                crate::agencia::Preparada::Inmediata => {}
                                crate::agencia::Preparada::UsarEnCelda { .. }
                                | crate::agencia::Preparada::Engendrar { .. } => {
                                    return Err(format!(
                                        "replay: la oferta '{oferta}' es una excepción serializada y no cabe en un batch"
                                    ));
                                }
                            }
                        }
                    }
                }
                mundo.paso(&del_tick);
            }
        }
        aplicadas += 1;
    }
    while mundo.tick() < cinta.tick_final {
        mundo.paso(&[]);
    }
    Ok(aplicadas)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::{Mundo, Orden, Pos};

    #[test]
    fn grabador_cuenta_entradas() {
        let mut g = GrabadorReplay::nuevo();
        assert_eq!(g.entradas(), 0);
        g.registrar(0, &[]);
        assert_eq!(g.entradas(), 0);
        g.registrar(0, &[Orden::Velocidad { id: crate::Id(0), vel: (256, 0) }]);
        g.registrar(1, &[Orden::Situar { id: crate::Id(0), pos: Pos::new(1024, 1024) }]);
        assert_eq!(g.entradas(), 2);
        let r = g.to_replay("lab".into(), 7, 3);
        assert_eq!(r.juego, "lab");
        assert_eq!(r.version, REPLAY_VERSION);
        assert_eq!(r.tick_inicial, 0);
        assert_eq!(r.tick_final, 3);
        assert_eq!(r.entradas.len(), 2);
    }

    #[test]
    fn reproducir_cero_sobre_cero() {
        let mut mundo = Mundo::nuevo(7);
        let cinta = ReplayMvsr {
            version: REPLAY_VERSION,
            juego: "vacio".into(),
            seed: 7,
            tick_inicial: 0,
            tick_final: 0,
            entradas: Vec::new(),
        };
        let aplicadas = reproducir(&mut mundo, &cinta).expect("cinta vacía");
        assert_eq!(aplicadas, 0);
        assert_eq!(mundo.tick(), 0);
    }

    #[test]
    fn reproducir_bit_exacto() {
        let mut a = mundo_prueba();
        let mut b = mundo_prueba();
        let mut grabador = GrabadorReplay::nuevo();
        for _ in 0..5 {
            let ordenes = vec![Orden::Velocidad { id: crate::Id(0), vel: (1024, 0) }];
            let tick_antes = a.tick();
            a.paso(&ordenes);
            grabador.registrar(tick_antes, &ordenes);
        }
        let cinta = grabador.to_replay("lab".into(), 7, 5);
        assert_eq!(cinta.entradas.len(), 5);
        let aplicadas = reproducir(&mut b, &cinta).expect("replay");
        assert_eq!(aplicadas, 5);
        assert_eq!(a.estado_cuantizado(), b.estado_cuantizado());
        assert_eq!(a.tick(), b.tick());
    }

    #[test]
    fn un_batch_de_ordenes_avanza_un_solo_tick() {
        let mut a = mundo_prueba();
        let mut b = mundo_prueba();
        let ordenes = vec![Orden::Velocidad {
            id: crate::Id(0),
            vel: (1024, 0),
        }];
        a.paso(&ordenes);
        let mut grabador = GrabadorReplay::nuevo();
        grabador.registrar_batch(
            0,
            &[EntradaBatch::Ordenes {
                sesion: 0,
                seq: 0,
                ordenes: ordenes.clone(),
            }],
        );
        let cinta = grabador.to_replay("lab".into(), 7, 1);
        assert_eq!(cinta.version, REPLAY_VERSION);
        let aplicadas = reproducir(&mut b, &cinta).expect("replay");
        assert_eq!(aplicadas, 1);
        assert_eq!(a.tick(), 1);
        assert_eq!(b.tick(), 1);
        assert_eq!(a.estado_cuantizado(), b.estado_cuantizado());
    }

    #[test]
    fn reproducir_acepta_cintas_v2() {
        let mut a = mundo_prueba();
        let mut b = mundo_prueba();
        let ordenes = vec![Orden::Velocidad {
            id: crate::Id(0),
            vel: (1024, 0),
        }];
        a.paso(&ordenes);
        let mut grabador = GrabadorReplay::nuevo();
        grabador.registrar(0, &ordenes);
        let mut cinta = grabador.to_replay("lab".into(), 7, 1);
        cinta.version = 2;
        let aplicadas = reproducir(&mut b, &cinta).expect("replay v2");
        assert_eq!(aplicadas, 1);
        assert_eq!(a.estado_cuantizado(), b.estado_cuantizado());
    }

    #[test]
    fn un_controlador_tardio_reproduce_el_vivo() {
        let mut a = mundo_prueba();
        let mut grabador = GrabadorReplay::nuevo();
        // Dos ticks interno: la velocidad inicial corre sin controlador.
        a.paso(&[]);
        a.paso(&[]);
        assert_eq!(a.tick(), 2);
        // Unión tardía: externo desde el tick 2 (el marcado limpia vel).
        grabador.registrar_controlador(a.tick(), crate::Id(0), true);
        a.marcar_controlador(crate::Id(0), true);
        a.paso(&[]);
        a.paso(&[]);
        a.paso(&[]);
        // Baja a mitad de partida y una orden ya interno.
        grabador.registrar_controlador(a.tick(), crate::Id(0), false);
        a.marcar_controlador(crate::Id(0), false);
        let ordenes = vec![Orden::Velocidad {
            id: crate::Id(0),
            vel: (512, 0),
        }];
        let tick_antes = a.tick();
        a.paso(&ordenes);
        grabador.registrar(tick_antes, &ordenes);
        let cinta = grabador.to_replay("lab".into(), 7, a.tick());
        assert_eq!(cinta.version, REPLAY_VERSION);
        let mut b = mundo_prueba();
        let aplicadas = reproducir(&mut b, &cinta).expect("replay");
        assert_eq!(aplicadas, 3);
        assert_eq!(a.estado_cuantizado(), b.estado_cuantizado());
        assert_eq!(a.tick(), b.tick());
    }

    #[test]
    fn reproducir_curar_y_despawn_es_bit_exacto() {
        fn mundo_b5_b7() -> Mundo {
            let mut mundo = Mundo::nuevo(7);
            mundo.engendrar_def(
                Pos::new(1024, 1024),
                (0, 0),
                "curado",
                crate::Cuerpo {
                    hp: Some(3),
                    hp_max: Some(10),
                    ..crate::Cuerpo::nuevo()
                },
            );
            mundo.engendrar_def(
                Pos::new(2048, 1024),
                (0, 0),
                "retirado",
                crate::Cuerpo {
                    hp: Some(4),
                    drops: vec![crate::mundo::Drop {
                        item: "rama".into(),
                        chance: 100,
                        count: 1,
                    }],
                    ..crate::Cuerpo::nuevo()
                },
            );
            mundo
        }
        let mut a = mundo_b5_b7();
        let mut b = mundo_b5_b7();
        let mut grabador = GrabadorReplay::nuevo();
        for _ in 0..3 {
            let ordenes = vec![
                Orden::Curar {
                    id: crate::Id(0),
                    cantidad: 4,
                },
                Orden::Despawn {
                    id: crate::Id(1),
                },
            ];
            let tick_antes = a.tick();
            a.paso(&ordenes);
            grabador.registrar(tick_antes, &ordenes);
        }
        let cinta = grabador.to_replay("lab".into(), 7, 3);
        let aplicadas = reproducir(&mut b, &cinta).expect("replay");
        assert_eq!(aplicadas, 3);
        assert_eq!(a.estado_cuantizado(), b.estado_cuantizado());
        assert_eq!(a.tick(), b.tick());
    }

    #[test]
    fn reproducir_rechaza_tick_inicial_ajeno() {
        // Una cinta nacida tras cargar un save (tick_inicial > 0)
        // no se puede reproducir desde el manifiesto fresco:
        // avanzar en vacío inventaría el estado. Error claro.
        let mut mundo = mundo_prueba();
        let cinta = ReplayMvsr {
            version: REPLAY_VERSION,
            juego: "lab".into(),
            seed: 7,
            tick_inicial: 5,
            tick_final: 6,
            entradas: Vec::new(),
        };
        let error = reproducir(&mut mundo, &cinta).expect_err("tick ajeno debe rechazar");
        assert!(error.contains("tick inicial"), "{error}");
        assert_eq!(mundo.tick(), 0, "el mundo no avanzó");
    }

    #[test]
    fn reproducir_acepta_cintas_v3_desde_json() {
        // Forma v3 real: las entradas del Batch no traen sesion/seq.
        let json = r#"{"version":3,"juego":"lab","seed":7,"tick_inicial":0,"tick_final":1,"entradas":[{"tipo":"batch","tick":0,"entradas":[{"tipo":"ordenes","ordenes":[{"kind":"velocidad","id":0,"vel":[1024,0]}]}]}]}"#;
        let cinta: ReplayMvsr = serde_json::from_str(json).expect("cinta v3 desde JSON");
        let mut mundo = mundo_prueba();
        let aplicadas = reproducir(&mut mundo, &cinta).expect("replay v3");
        assert_eq!(aplicadas, 1);
        assert_eq!(mundo.tick(), 1);
    }

    fn mundo_prueba() -> Mundo {
        let mut mundo = Mundo::nuevo(7);
        mundo.engendrar_def(Pos::new(512, 512), (1024, 0), "vivo", crate::Cuerpo::nuevo());
        mundo
    }
}
