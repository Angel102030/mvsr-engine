//! M107 Corte 1: el lab de edificio de dos plantas carga en modo Z,
//! el jugador sube solo por la columna de la escalera y el save v45
//! conserva la capa (y el camino con capa). Fuera de modo Z, el spawn
//! sin `capa` sigue naciendo en la cima legacy.

use std::path::PathBuf;

use motor_reloj::{faro, Orden, Pos, PosCapa};

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido")
}

fn entidad(mundo: &motor_reloj::Mundo, id: motor_reloj::Id) -> motor_reloj::Entidad {
    mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .expect("la entidad vive")
        .clone()
}

#[test]
fn el_jugador_sube_por_la_escalera_y_el_save_conserva_la_planta() {
    let manifiesto = faro::cargar(&raiz(), "lab_edificio_mvsr").expect("el faro carga el lab");
    assert!(manifiesto.mundo.capas_z(), "el lab declara el modo Z");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let meta = manifiesto
        .mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("meta_arriba"))
        .expect("la meta vive arriba")
        .clone();
    assert_eq!(entidad(&manifiesto.mundo, jugador).capa, 0, "nace en planta baja");
    assert_eq!(meta.capa, 1, "la meta nace en la planta 1");

    let mut mundo = manifiesto.mundo;
    // Directo arriba sobre la losa no hay borde: el camino existe,
    // pero rodea por la escalera (eso lo prueba el cambio de capa).
    assert!(
        mundo
            .puede_mover_a(
                jugador,
                PosCapa::new(Pos::centro_celda(1, 1), 1)
            )
            .is_ok(),
        "hay camino a la planta 1 (por la escalera)"
    );
    mundo.paso(&[Orden::MoverA {
        id: jugador,
        destino: PosCapa::new(meta.pos, 1),
    }]);

    // El camino mismo dice por dónde cruza: el único cambio de capa
    // está en la columna de la escalera (3,2), nunca sobre la losa.
    let camino_inicial = entidad(&mundo, jugador).camino;
    let cambios: Vec<(i32, i32)> = camino_inicial
        .windows(2)
        .filter(|w| w[0].capa != w[1].capa)
        .map(|w| w[0].pos.celda())
        .collect();
    assert_eq!(
        cambios,
        vec![(3, 2)],
        "el A* cambia de capa solo en la escalera: {camino_inicial:?}"
    );

    let mut save_tras_subir = None;
    for _ in 0..3000 {
        mundo.paso(&[]);
        let e = entidad(&mundo, jugador);
        if e.capa == 1 && save_tras_subir.is_none() {
            save_tras_subir = Some(motor_reloj::SaveMvsr::guardar(&mundo));
            break;
        }
    }
    assert_eq!(entidad(&mundo, jugador).capa, 1, "el jugador terminó arriba");

    // El save v45 conserva la planta y los waypoints con su capa.
    let fresco = faro::cargar(&raiz(), "lab_edificio_mvsr")
        .expect("el faro recarga el lab")
        .mundo;
    let recargado = save_tras_subir
        .expect("hubo un save tras subir")
        .cargar_sobre(fresco)
        .expect("el save v45 carga sobre el manifiesto");
    let e = entidad(&recargado, jugador);
    assert_eq!(e.capa, 1, "la planta sobrevive al save");
    assert!(
        e.camino.iter().any(|punto| punto.capa == 1),
        "el camino en curso conserva waypoints de la planta 1: {:?}",
        e.camino
    );
}

#[test]
fn sin_modo_z_el_spawn_sigue_naciendo_en_la_cima() {
    // lab_pilas es el juego de pila M89: dos estratos, sin `capas_z`.
    let manifiesto = faro::cargar(&raiz(), "lab_pilas_mvsr").expect("el faro carga pilas");
    assert!(!manifiesto.mundo.capas_z());
    let cima = manifiesto.mundo.entrada_cima().expect("hay pila");
    assert_eq!(cima, 1, "el lab de pilas tiene dos estratos");
    for e in manifiesto.mundo.entidades() {
        assert_eq!(e.capa, cima, "sin modo Z todo cuerpo vive en la cima");
    }
}

#[test]
fn la_forma_serde_de_mover_a_conserva_el_json_legado() {
    // La forma
    // por defecto debe seguir siendo `{"x":..,"y":..}` pelada, para que
    // las cintas de replay v2–v4 y el cable del servidor no cambien de
    // contrato fuera del modo Z.
    let orden = Orden::MoverA {
        id: motor_reloj::Id(0),
        destino: Pos::new(1024, 2048).into(),
    };
    let valor = serde_json::to_value(&orden).expect("serializa");
    assert_eq!(
        valor["destino"],
        serde_json::json!({ "x": 1024, "y": 2048 }),
        "sin capa real no se publica ni `pos` ni `capa`: {valor}"
    );
    let legada: Orden = serde_json::from_str(
        r#"{"kind":"mover_a","id":0,"destino":{"x":1536,"y":1536}}"#,
    )
    .expect("la cinta vieja parsea igual que siempre");
    match legada {
        Orden::MoverA { destino, .. } => {
            assert_eq!(destino.capa, motor_reloj::CAPA_ACTUAL);
            assert_eq!(destino.pos, Pos::new(1536, 1536));
        }
        otra => panic!("otra orden: {otra:?}"),
    }
    // Y con capa real el campo sí viaja.
    let orden_z = Orden::MoverA {
        id: motor_reloj::Id(0),
        destino: PosCapa::new(Pos::new(1024, 2048), 1),
    };
    let valor_z = serde_json::to_value(&orden_z).expect("serializa");
    assert_eq!(valor_z["destino"]["capa"], 1);
    assert_eq!(valor_z["destino"]["x"], 1024);
}

#[test]
fn un_save_v44_sin_capa_migra_a_la_cima_y_un_camino_corto_es_error() {
    let manifiesto = faro::cargar(&raiz(), "lab_pilas_mvsr").expect("el faro carga pilas");
    let save = motor_reloj::SaveMvsr::guardar(&manifiesto.mundo);
    let mut valor = serde_json::to_value(&save).expect("serializa");
    valor["version"] = serde_json::json!(44);
    for entidad in valor["entidades"].as_array_mut().expect("entidades") {
        entidad.as_object_mut().expect("entidad").remove("capa");
    }
    let texto = valor.to_string();
    let viejo = motor_reloj::SaveMvsr::from_str(&texto).expect("el save v44 parsea");
    let fresco = faro::cargar(&raiz(), "lab_pilas_mvsr")
        .expect("el faro recarga pilas")
        .mundo;
    let recargado = viejo.cargar_sobre(fresco).expect("el save v44 carga");
    for e in recargado.entidades() {
        assert_eq!(e.capa, 1, "sin capa en el save, el cuerpo estaba en la cima");
    }

    // Punto de camino corrupto: error duro al cargar, jamás panic.
    let mut corrupto = valor.clone();
    corrupto["version"] = serde_json::json!(45);
    corrupto["entidades"][0]["camino"] = serde_json::json!([[1]]);
    let corrupto = motor_reloj::SaveMvsr::from_str(&corrupto.to_string()).expect("parsea");
    let fresco = faro::cargar(&raiz(), "lab_pilas_mvsr")
        .expect("el faro recarga pilas")
        .mundo;
    assert!(
        corrupto.cargar_sobre(fresco).is_err(),
        "un waypoint de largo 1 es save corrupto, no un panic"
    );
}

#[test]
fn un_override_que_quita_el_conector_sella_entre_plantas() {
    let manifiesto = faro::cargar(&raiz(), "lab_edificio_mvsr").expect("el faro carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("jugador");
    let meta = manifiesto
        .mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("meta_arriba"))
        .expect("meta")
        .clone();
    let mut mundo = manifiesto.mundo;
    assert!(
        mundo
            .puede_mover_a(jugador, PosCapa::new(meta.pos, 1))
            .is_ok(),
        "con la escalera puesta hay camino arriba"
    );
    // El override de casilla cambia el tile del conector en planta 0:
    // el borde lo lee en runtime y queda sellado por la losa.
    let suelo = mundo.tile_id("suelo").expect("tile suelo existe");
    mundo.set_tile_en(3, 2, 0, suelo).expect("el override aplica");
    assert!(
        mundo
            .puede_mover_a(jugador, PosCapa::new(meta.pos, 1))
            .is_err(),
        "sin conector no hay camino entre plantas"
    );
}

#[test]
fn engendrar_en_otra_planta_no_colisiona_con_la_planta_baja() {
    let manifiesto = faro::cargar(&raiz(), "lab_edificio_mvsr").expect("el faro carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("jugador");
    let mut mundo = manifiesto.mundo;
    // El jugador parado en (5,1) planta 0 no bloquea un nacimiento en
    // la misma (5,1) pero planta 1 (la def `meta_arriba` trae capa 1).
    mundo.paso(&[Orden::Situar {
        id: jugador,
        pos: Pos::centro_celda(5, 1),
    }]);
    mundo.paso(&[Orden::Engendrar {
        def: "meta_arriba".to_string(),
        pos: Pos::centro_celda(5, 1),
        bando: None,
        capa: None,
    }]);
    let recien = mundo
        .entidades()
        .iter()
        .filter(|e| e.def.as_deref() == Some("meta_arriba") && e.pos.celda() == (5, 1))
        .collect::<Vec<_>>();
    assert_eq!(recien.len(), 1, "nació exactamente uno en (5,1): {recien:?}");
    assert_eq!(recien[0].capa, 1, "y nació en la planta 1");
    assert_eq!(entidad(&mundo, jugador).capa, 0, "el de abajo sigue abajo");
}

fn buscar<'a>(mundo: &'a motor_reloj::Mundo, def: &str) -> &'a motor_reloj::Entidad {
    mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some(def))
        .unwrap_or_else(|| panic!("vive un {def}"))
}

#[test]
fn la_los_no_cruza_la_losa_pero_si_por_el_hueco() {
    let manifiesto = faro::cargar(&raiz(), "lab_edificio_mvsr").expect("el faro carga el lab");
    let mundo = &manifiesto.mundo;
    let jugador = manifiesto.jugador_vivo().expect("jugador");
    let vista = entidad(mundo, jugador).vista;
    // Recta planta baja → planta 1 por la fila 1: la capa interpola
    // sobre losa sellada a mitad de camino; no hay línea de vista.
    assert!(
        !mundo.linea_visible_en(vista, (1, 1), 0, (5, 1), 1),
        "la losa tapa la vista entre plantas"
    );
    assert!(
        !mundo.linea_de_tiro_en(vista, (1, 1), 0, (5, 1), 1),
        "tampoco hay línea de tiro a través de la losa"
    );
    // La diagonal a (5,3) interpola el cambio de capa justo sobre la
    // columna de la escalera (3,2): por el hueco sí hay línea.
    assert!(
        mundo.linea_visible_en(vista, (1, 1), 0, (5, 3), 1),
        "la diagonal que cruza por el hueco de la escalera sí ve"
    );
    // Vertical pura por el hueco de la escalera: el borde no está
    // sellado (arriba no hay superficie) y sí se ve.
    assert!(
        mundo.linea_visible_en(vista, (3, 2), 0, (3, 2), 1),
        "por el hueco de la escalera sí se ve a la otra planta"
    );
    // Un paso al lado ya pisa losa: el borde se cierra ahí.
    assert!(
        !mundo.linea_visible_en(vista, (3, 2), 0, (4, 2), 1),
        "salirse del hueco es cruzarse con la losa"
    );
    // Misma planta: la LOS de siempre, sin tocar la cima.
    assert!(
        mundo.linea_visible_en(vista, (1, 1), 0, (5, 3), 0),
        "en la misma planta la vista es la de siempre"
    );
}

#[test]
fn la_vista_del_actor_solo_lista_ocupantes_de_su_planta() {
    let manifiesto = faro::cargar(&raiz(), "lab_edificio_mvsr").expect("el faro carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("jugador");
    let mundo = &manifiesto.mundo;
    let abajo_id = buscar(mundo, "abajo").id;
    let meta_id = buscar(mundo, "meta_arriba").id;
    let vista = motor_reloj::vista::vista(mundo, jugador, 4).expect("vista del actor");
    let celda_meta = vista
        .celdas
        .iter()
        .find(|c| (c.x, c.y) == (5, 3))
        .expect("la celda (5,3) está en el barrio");
    let ocupantes = celda_meta
        .detalle
        .as_ref()
        .expect("la celda se ve desde abajo en su planta")
        .ocupantes
        .clone();
    assert!(
        ocupantes.contains(&abajo_id),
        "desde planta baja se lista al de abajo: {ocupantes:?}"
    );
    assert!(
        !ocupantes.contains(&meta_id),
        "la meta de la planta 1 no es ocupante de la planta baja"
    );
}

#[test]
fn el_splash_no_baja_de_planta_y_el_drop_se_toma_en_su_planta() {
    let manifiesto = faro::cargar(&raiz(), "lab_edificio_mvsr").expect("el faro carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("jugador");
    let mut mundo = manifiesto.mundo;

    // El splash de la torreta contra `abajo` (misma planta, (5,3,0))
    // no debe tocar a la meta en (5,3,1): mismo XY, otra planta.
    let meta_id = buscar(&mundo, "meta_arriba").id;
    let abajo_id = buscar(&mundo, "abajo").id;
    for _ in 0..300 {
        mundo.paso(&[]);
        if entidad(&mundo, abajo_id).hp.unwrap_or(99) < 10 {
            break;
        }
    }
    assert!(
        entidad(&mundo, abajo_id).hp.unwrap_or(99) < 10,
        "la torreta sí pegó en su planta"
    );
    assert_eq!(
        entidad(&mundo, meta_id).hp,
        Some(10),
        "el splash no bajó de planta a matar a la meta"
    );

    // El jugador sube por la escalera, mata a la meta en su planta y
    // el drop queda arriba; desde abajo no se puede tomar.
    mundo.paso(&[Orden::MoverA {
        id: jugador,
        destino: PosCapa::new(Pos::centro_celda(3, 2), 1),
    }]);
    for _ in 0..3000 {
        if entidad(&mundo, jugador).capa == 1 {
            break;
        }
        mundo.paso(&[]);
    }
    assert_eq!(entidad(&mundo, jugador).capa, 1, "el jugador subió");
    for _ in 0..3000 {
        if mundo.entidades().iter().all(|e| e.id != meta_id) {
            break;
        }
        mundo.paso(&[]);
    }
    assert!(
        mundo.entidades().iter().all(|e| e.id != meta_id),
        "la torreta mató a la meta en su planta"
    );
    assert_eq!(
        mundo.drops_en_capa(5, 3, 1).len(),
        1,
        "el drop cayó en la planta 1"
    );
    assert!(
        mundo.drops_en_capa(5, 3, 0).is_empty(),
        "y no en la planta baja"
    );

    // Persistencia: el drop en capa 1 sobrevive al
    // roundtrip, y un save <46 sin capa de drop cae a la cima (=1 aquí).
    let save_v46 = motor_reloj::SaveMvsr::guardar(&mundo);
    let fresco = faro::cargar(&raiz(), "lab_edificio_mvsr")
        .expect("el faro recarga el lab")
        .mundo;
    let recargado = save_v46
        .clone()
        .cargar_sobre(fresco)
        .expect("el save v46 carga");
    assert_eq!(
        recargado.drops_en_capa(5, 3, 1).len(),
        1,
        "el drop en capa 1 sobrevive al roundtrip v46"
    );
    let mut valor = serde_json::to_value(&save_v46).expect("serializa");
    valor["version"] = serde_json::json!(45);
    for drop in valor["drops"].as_array_mut().expect("drops") {
        drop.as_object_mut().expect("drop").remove("capa");
    }
    let viejo = motor_reloj::SaveMvsr::from_str(&valor.to_string()).expect("parsea v45");
    let fresco = faro::cargar(&raiz(), "lab_edificio_mvsr")
        .expect("el faro recarga el lab")
        .mundo;
    let migrado = viejo.cargar_sobre(fresco).expect("el save v45 migra");
    assert_eq!(
        migrado.drops_en_capa(5, 3, 1).len(),
        1,
        "sin capa en el save, el drop cae a la cima (capa 1 de este lab)"
    );

    mundo.paso(&[Orden::TomarDrop {
        actor: abajo_id,
        x: 5,
        y: 3,
        item: "llave".to_string(),
    }]);
    assert_eq!(
        mundo.drops_en_capa(5, 3, 1).len(),
        1,
        "desde la planta baja el drop de arriba es intocable"
    );

    mundo.paso(&[Orden::MoverA {
        id: jugador,
        destino: PosCapa::new(Pos::centro_celda(5, 3), 1),
    }]);
    for _ in 0..3000 {
        let e = entidad(&mundo, jugador);
        if e.capa == 1 && e.pos.celda() == (5, 3) {
            break;
        }
        mundo.paso(&[]);
    }
    mundo.paso(&[Orden::TomarDrop {
        actor: jugador,
        x: 5,
        y: 3,
        item: "llave".to_string(),
    }]);
    assert!(
        mundo.drops_en_capa(5, 3, 1).is_empty(),
        "en su planta el drop sí se toma"
    );
    let bolsa = &entidad(&mundo, jugador).contenedores["principal"];
    assert_eq!(bolsa.get("llave"), Some(&1), "la llave quedó en la bolsa");
}

#[test]
fn el_misil_aa_sube_y_sigue_subiendo_hasta_el_plano_del_volador() {
    let manifiesto = faro::cargar(&raiz(), "lab_aa_capa_mvsr").expect("el faro carga el lab AA");
    let mut mundo = manifiesto.mundo;
    // Sin el blanco de la losa ni la losa misma en (4,2): cielo abierto
    // entre el cañón (1,2,z0) y el volador (7,2,z1).
    let volador = buscar(&mundo, "volador").id;

    let mut vio_vz_positiva = false;
    let mut cruzo_de_capa = false;
    let mut roundtrip_ok = false;
    for _ in 0..2000 {
        mundo.paso(&[]);
        for p in mundo.proyectiles() {
            if p.vz > 0 {
                vio_vz_positiva = true;
            }
            if p.z > 1024 {
                cruzo_de_capa = true;
            }
            if !roundtrip_ok && p.vz > 0 {
                // Persistencia v47 a mitad de vuelo: z/vz viajan.
                let save = motor_reloj::SaveMvsr::guardar(&mundo);
                let fresco = faro::cargar(&raiz(), "lab_aa_capa_mvsr")
                    .expect("recarga")
                    .mundo;
                let recargado = save.cargar_sobre(fresco).expect("carga v47");
                let vivo = recargado
                    .proyectiles()
                    .iter()
                    .find(|q| q.def_id == p.def_id)
                    .expect("el misil sobrevive al save");
                assert_eq!(vivo.z, p.z, "la altura viaja en el save");
                assert_eq!(vivo.vz, p.vz, "y la velocidad vertical también");
                roundtrip_ok = true;
            }
        }
        if mundo.entidades().iter().all(|e| e.id != volador) {
            break;
        }
    }
    assert!(
        mundo.entidades().iter().all(|e| e.id != volador),
        "el AA derribó al volador en su planta"
    );
    assert!(vio_vz_positiva, "el misil nació con vz hacia arriba");
    assert!(cruzo_de_capa, "y cruzó la frontera de capa en vuelo");
    assert!(roundtrip_ok, "hubo proyectil en vuelo para el roundtrip");
}

#[test]
fn el_misil_se_estrella_en_la_losa_y_el_blanco_sobrevive() {
    let manifiesto = faro::cargar(&raiz(), "lab_aa_capa_mvsr").expect("el faro carga el lab AA");
    let aa = manifiesto.jugador_vivo().expect("el cañón es el jugador");
    let mut mundo = manifiesto.mundo;
    // Losa en (3,2) sobre la trayectoria: un disparo manual balístico
    // (sin presa: manda el rumbo y la `vel_z_inicial` de la plantilla,
    // 256/tick) cruza la frontera de capa justo bajo esa losa y se
    // estrella ahí, sin tocar al blanco de (4,2).
    let losa = mundo.tile_id("losa").expect("tile losa");
    mundo.set_tile_en(3, 2, 1, losa).expect("losa en (3,2)");
    assert!(mundo.fijar_auto(aa, 0, false), "auto apagado: dispara la orden");
    let volador = buscar(&mundo, "volador").id;
    mundo.paso(&[Orden::Disparo {
        id: aa,
        def: "misil_aa".to_string(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(
        mundo.proyectiles().len(),
        1,
        "el misil nació y vuela este mismo tick"
    );
    for _ in 0..30 {
        mundo.paso(&[]);
    }
    assert!(
        mundo.proyectiles().is_empty(),
        "el misil murió contra la losa mucho antes del TTL (120)"
    );
    assert_eq!(
        entidad(&mundo, volador).hp,
        Some(3),
        "el volador jamás recibió un impacto: el misil murió en la losa"
    );
}

#[test]
fn el_volador_cruza_de_capa_sin_conector() {
    let manifiesto = faro::cargar(&raiz(), "lab_aa_capa_mvsr").expect("el faro carga el lab AA");
    let aa = manifiesto.jugador_vivo().expect("el cañón es el jugador");
    let mut mundo = manifiesto.mundo;
    mundo.fijar_auto(aa, 0, false);
    let volador = buscar(&mundo, "volador").id;
    mundo.paso(&[Orden::MoverA {
        id: volador,
        destino: PosCapa::new(Pos::centro_celda(7, 2), 0),
    }]);
    for _ in 0..3000 {
        if entidad(&mundo, volador).capa == 0 {
            break;
        }
        mundo.paso(&[]);
    }
    let e = entidad(&mundo, volador);
    assert_eq!(e.capa, 0, "el volador bajó de capa por sí mismo");
    assert_eq!(e.pos.celda(), (7, 2), "y llegó a la celda pedida");
    assert!(e.cruza_capas, "y lo hizo con su rasgo de def activo");

    // El rasgo se rehidrata por def al cargar (no viaja en el save).
    let save = motor_reloj::SaveMvsr::guardar(&mundo);
    let fresco = faro::cargar(&raiz(), "lab_aa_capa_mvsr")
        .expect("el faro recarga el lab AA")
        .mundo;
    let recargado = save.cargar_sobre(fresco).expect("el save carga");
    assert!(
        buscar(&recargado, "volador").cruza_capas,
        "cruza_capas vuelve desde la def del manifiesto"
    );
}

#[test]
fn la_migracion_v47_de_proyectiles_cae_al_centro_de_la_cima() {
    // Regresión: la migración corría
    // antes de instalar los proyectiles del save (sobre la lista
    // vacía del manifiesto) y no hacía nada.
    let manifiesto = faro::cargar(&raiz(), "lab_aa_capa_mvsr").expect("el faro carga el lab AA");
    let aa = manifiesto.jugador_vivo().expect("el cañón es el jugador");
    let mut mundo = manifiesto.mundo;
    assert!(mundo.fijar_auto(aa, 0, false));
    mundo.paso(&[Orden::Disparo {
        id: aa,
        def: "misil_aa".to_string(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1, "hay un misil en vuelo");
    let save = motor_reloj::SaveMvsr::guardar(&mundo);

    // Como si fuera un save v46 (sin z/vz): al cargar sobre el lab
    // (cima = capa 1), el misil queda en el centro de la cima.
    let mut valor = serde_json::to_value(&save).expect("serializa");
    valor["version"] = serde_json::json!(46);
    for p in valor["proyectiles"].as_array_mut().expect("proyectiles") {
        let obj = p.as_object_mut().expect("proyectil");
        obj.remove("z");
        obj.remove("vz");
    }
    let viejo = motor_reloj::SaveMvsr::from_str(&valor.to_string()).expect("parsea v46");
    let fresco = faro::cargar(&raiz(), "lab_aa_capa_mvsr")
        .expect("recarga")
        .mundo;
    let migrado = viejo.cargar_sobre(fresco).expect("el save v46 carga");
    let vivo = migrado
        .proyectiles()
        .iter()
        .find(|p| p.def_id == "misil_aa")
        .expect("el misil sobrevivió a la carga");
    assert_eq!(vivo.z, 1536, "migra al centro de la cima (capa 1)");
    assert_eq!(vivo.vz, 0);

    // Y una altura imposible en v47 se recorta a la pila destino.
    let mut valor = serde_json::to_value(&save).expect("serializa");
    valor["proyectiles"][0]["z"] = serde_json::json!(999999);
    let alto = motor_reloj::SaveMvsr::from_str(&valor.to_string()).expect("parsea v47");
    let fresco = faro::cargar(&raiz(), "lab_aa_capa_mvsr")
        .expect("recarga")
        .mundo;
    let recortado = alto.cargar_sobre(fresco).expect("el save v47 carga");
    assert_eq!(
        recortado.proyectiles()[0].z,
        2047,
        "z queda recortada al techo de la pila (2 capas)"
    );
}

#[test]
fn el_vigilante_solo_ve_al_jugador_por_la_franja_de_la_ventana() {
    // Lab de una casa (hide & seek aéreo): el vigilante vuela fijo en la
    // capa 7 sobre la calle y el jugador camina en capa 0 tras el muro
    // oeste (x=7), cuya ventana es la banda 3. El rayo desciende y cruza
    // el plano del muro a distinta banda según qué tan lejos esté el
    // jugador detrás de él: pegado al muro cruza por el muro bajo
    // (banda 2), a media casa cruza por la ventana (banda 3) y al fondo
    // por el dintel (banda 4). La franja visible emerge de la geometría,
    // sin regla especial de sigilo.
    let manifiesto = faro::cargar(&raiz(), "lab_casa_mvsr").expect("el faro carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("jugador");
    let mut mundo = manifiesto.mundo;
    let vigilante = buscar(&mundo, "vigilante").clone();
    assert_eq!(vigilante.capa, 7, "el vigilante vuela en la capa superior");
    let desde = vigilante.pos.celda();
    // Nota (muestreo): con el vigilante en (4,6) la franja visible es
    // x=9..9. En x=10 el paso de Bresenham salta de capa 5 a 3 justo en
    // la celda del muro y el borde 4|5 ahí está sellado por la losa
    // sobre el dintel: geométricamente el rayo continuo pasaría por la
    // ventana, pero la LOS muestreada de D6 lo corta. Es la especificación
    // vigente (muestreo por planta), no un corte a través de la losa.
    let esperado = [(8, false), (9, true), (10, false), (11, false)];
    for (x, ve) in esperado {
        mundo.paso(&[Orden::Situar {
            id: jugador,
            pos: motor_reloj::Pos::centro_celda(x, 6),
        }]);
        assert_eq!(
            mundo.linea_de_tiro_en(vigilante.vista, desde, vigilante.capa, (x, 6), 0),
            ve,
            "tiro al jugador en x={x}: {}",
            if ve { "la franja de la ventana lo ve" } else { "fuera de la franja no lo ve" }
        );
        assert_eq!(
            mundo.linea_visible_en(vigilante.vista, desde, vigilante.capa, (x, 6), 0),
            ve,
            "vista al jugador en x={x}"
        );
    }
}
