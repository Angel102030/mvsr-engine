//! Combate aéreo Z0 (Corte 0): el lab `lab_aereo_mvsr` carga por el faro
//! y el mundo demuestra las cuatro propiedades del diseño sin servidor:
//! el caza no frena (vel_min), la estación roba el lock al señuelo
//! cercano (pre-lock), el misil ya lanzado revienta contra el señuelo
//! puesto en su trayectoria (intercepto físico) y sin señuelo el mismo
//! misil sí alcanza al caza en línea recta.

use motor_reloj::{agencia, faro, Id, Mundo, Orden, Pos};
use std::path::PathBuf;

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido")
}

fn mundo_lab() -> Mundo {
    faro::cargar(&raiz(), "lab_aereo_mvsr")
        .expect("el faro carga el lab aéreo")
        .mundo
}

fn buscar<'a>(mundo: &'a Mundo, def: &str) -> &'a motor_reloj::Entidad {
    mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some(def))
        .unwrap_or_else(|| panic!("sin entidad {def}"))
}

fn hp(mundo: &Mundo, id: Id) -> Option<i32> {
    mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.hp)
}

fn magnitud(vel: (i32, i32)) -> i64 {
    (((vel.0 as i64).pow(2) + (vel.1 as i64).pow(2)) as f64).sqrt() as i64
}

/// Escenario compartido del misil: cazas enfrentados a quemarropa de
/// lock y el azul dispara su misil por oferta `Atacar` (el camino del
/// piloto externo, que nunca adquiere lock por la rama automática).
fn escenario_misil() -> (Mundo, Id, Id) {
    let mut mundo = mundo_lab();
    let azul = buscar(&mundo, "caza_azul").id;
    let rojo = buscar(&mundo, "caza_rojo").id;
    mundo.paso(&[
        Orden::Situar {
            id: azul,
            pos: Pos::desde_celda(10, 2),
        },
        Orden::Situar {
            id: rojo,
            pos: Pos::desde_celda(30, 2),
        },
    ]);
    let rev = mundo.revision();
    agencia::ejecutar_oferta(
        &mut mundo,
        azul,
        &format!("atacar:misil:1:cuerpo:{}", rojo.0),
        rev,
    )
    .expect("la oferta Atacar del misil se ejecuta");
    (mundo, azul, rojo)
}

#[test]
fn el_caza_externo_no_frena_sin_orden() {
    let mut mundo = mundo_lab();
    let azul = buscar(&mundo, "caza_azul").id;
    mundo.marcar_controlador(azul, true);
    for _ in 0..6 {
        mundo.paso(&[Orden::Avance {
            id: azul,
            nivel: 2048,
        }]);
    }
    assert!(
        magnitud(buscar(&mundo, "caza_azul").vel) > 512,
        "con acelerador va por encima del piso"
    );
    // Sin orden: vel_min sostiene el ralentí (512), no frena a cero.
    for _ in 0..10 {
        mundo.paso(&[]);
        let vel = buscar(&mundo, "caza_azul").vel;
        assert!(
            magnitud(vel) >= 512,
            "sin orden el caza sigue al piso, vel={vel:?}"
        );
    }
}

#[test]
fn el_senuelo_cercano_roba_el_lock_del_aa() {
    let mut mundo = mundo_lab();
    let pos_aa = buscar(&mundo, "aa_rojo").pos;
    let caza = buscar(&mundo, "caza_azul").id;
    // Competencia en la adquisición: caza y señuelo entran al alcance
    // en el mismo tick, el señuelo más cerca (6 vs 12 celdas). El
    // selector `cercano` elige al señuelo. (Un lock ya válido no se
    // roba: el punto lo retiene mientras la presa exista y esté en
    // alcance — el señuelo gana la próxima adquisición, que es la
    // capa pre-lock del diseño.)
    let pos_sen = Pos::new(pos_aa.x - 6 * 1024, pos_aa.y);
    mundo.paso(&[
        Orden::Situar {
            id: caza,
            pos: Pos::new(pos_aa.x - 12 * 1024, pos_aa.y),
        },
        Orden::Engendrar {
            def: "señuelo_azul".into(),
            pos: pos_sen,
            bando: Some("azul".into()),
            capa: None,
        },
    ]);
    let sen = buscar(&mundo, "señuelo_azul").id;
    mundo.paso(&[]);
    assert_eq!(
        buscar(&mundo, "aa_rojo").torretas[0].lock,
        Some(sen),
        "con ambos en alcance, el AA fija al señuelo más cercano"
    );
    assert_ne!(
        buscar(&mundo, "aa_rojo").torretas[0].lock,
        Some(caza),
        "y no al caza más lejano"
    );
}

#[test]
fn el_senuelo_expira_solo_a_su_vida() {
    let mut mundo = mundo_lab();
    let pos = Pos::new(20 * 1024, 20 * 1024);
    mundo.paso(&[Orden::Engendrar {
        def: "señuelo_rojo".into(),
        pos,
        bando: Some("rojo".into()),
        capa: None,
    }]);
    assert!(buscar(&mundo, "señuelo_rojo").id.0 > 0);
    // vida=80 ticks de cuenta regresiva: a los 90 ya desapareció,
    // sin que nadie lo toque.
    for _ in 0..90 {
        mundo.paso(&[]);
    }
    assert!(
        mundo
            .entidades()
            .iter()
            .all(|e| e.def.as_deref() != Some("señuelo_rojo")),
        "el señuelo expira por su var al_cero"
    );
}

#[test]
fn el_misil_sin_senuelo_alcanza_al_caza_en_recta() {
    let (mut mundo, _azul, rojo) = escenario_misil();
    let mut pego = false;
    for _ in 0..300 {
        mundo.paso(&[
            Orden::Rumbo { id: rojo, angulo: 0 },
            Orden::Avance {
                id: rojo,
                nivel: 512,
            },
        ]);
        if hp(&mundo, rojo) < Some(30) {
            pego = true;
            break;
        }
    }
    assert!(pego, "sin señuelo el guiado alcanza al caza que vuela recto");
}

#[test]
fn el_misil_revienta_en_el_senuelo_puesto_en_su_trayectoria() {
    let (mut mundo, _azul, rojo) = escenario_misil();
    let mut solto = false;
    let mut salvo = false;
    for _ in 0..300 {
        // El piloto pone el señuelo en la trayectoria cuando el misil
        // ya viene cerca: punto sobre la línea misil→rojo, a 1536
        // unidades por delante del rojo hacia el misil.
        if !solto {
            let proy = mundo
                .proyectiles()
                .iter()
                .find(|p| p.def_id == "misil")
                .map(|p| p.pos);
            if let Some(pos_misil) = proy {
                let pos_rojo = buscar(&mundo, "caza_rojo").pos;
                let dx = pos_rojo.x as i64 - pos_misil.x as i64;
                let dy = pos_rojo.y as i64 - pos_misil.y as i64;
                let dist = ((dx * dx + dy * dy) as f64).sqrt() as i64;
                if dist > 0 && dist < 9000 {
                    let adelante = 1536i64;
                    let px = pos_rojo.x as i64 - dx * adelante / dist;
                    let py = pos_rojo.y as i64 - dy * adelante / dist;
                    mundo.paso(&[Orden::Engendrar {
                        def: "señuelo_rojo".into(),
                        pos: Pos::new(px as i32, py as i32),
                        bando: Some("rojo".into()),
                        capa: None,
                    }]);
                    solto = true;
                }
            }
        }
        mundo.paso(&[
            Orden::Rumbo { id: rojo, angulo: 0 },
            Orden::Avance {
                id: rojo,
                nivel: 512,
            },
        ]);
        if solto && hp(&mundo, rojo) == Some(30) {
            // El misil ya no existe (revienta en el señuelo) o pasó:
            // si quedan >60 ticks sin daño tras soltar, está salvado.
            let sigue_misil = mundo.proyectiles().iter().any(|p| p.def_id == "misil");
            if !sigue_misil {
                salvo = true;
                break;
            }
        }
    }
    assert!(solto, "el piloto tuvo misil entrante para interceptar");
    assert!(salvo, "el misil murió en el señuelo y el caza salió ileso");
    assert_eq!(hp(&mundo, rojo), Some(30));
    // El señuelo pagó el golpe: murió por el impacto (6 HP contra 20
    // de daño), no quedó vivo ni intacto junto al caza.
    assert!(
        mundo
            .entidades()
            .iter()
            .all(|e| e.def.as_deref() != Some("señuelo_rojo")),
        "el señuelo murió en el intercepto"
    );
}

#[test]
fn el_mover_a_con_vel_min_suelta_el_destino_al_sobrevolarlo() {
    let mut mundo = mundo_lab();
    let caza = buscar(&mundo, "caza_azul").id;
    let destino = Pos::desde_celda(30, 20);
    mundo.paso(&[
        Orden::Situar {
            id: caza,
            pos: Pos::desde_celda(10, 20),
        },
        Orden::MoverA {
            id: caza,
            destino: destino.into(),
        },
    ]);
    // Una sola orden, sin reenvíos: el caza sobrevuela el punto y el
    // camino se suelta en vez de orbitarlo para siempre.
    let mut solto = false;
    for _ in 0..400 {
        mundo.paso(&[]);
        if buscar(&mundo, "caza_azul").camino.is_empty() {
            solto = true;
            break;
        }
    }
    assert!(solto, "con vel_min el MoverA no orbita el destino: lo sobrevuela y suelta");
}
