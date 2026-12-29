//! Pilas de celdas (estratos del mapa y `entrada`): en 2D los cuerpos
//! viven en el plano y la pila solo elige tile/var por entrada. Los
//! saves viejos con campos verticales retirados cargan aplanados sin perder `casillas.entrada`.

use std::path::PathBuf;

use motor_reloj::{faro, Orden, Pos};

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido")
}

#[test]
fn el_lab_de_pilas_conserva_sus_estratos() {
    let manifiesto = faro::cargar(&raiz(), "lab_pilas_mvsr").expect("el faro carga pilas");
    assert_eq!(manifiesto.mundo.entrada_cima(), Some(1));
    assert_eq!(
        manifiesto
            .mundo
            .tile_en(2, 2, 1)
            .and_then(|id| manifiesto.mundo.tile_def(id))
            .map(|def| def.id.as_str()),
        Some("mirador")
    );
    assert_eq!(
        manifiesto
            .mundo
            .tile_en(2, 2, 0)
            .and_then(|id| manifiesto.mundo.tile_def(id))
            .map(|def| def.id.as_str()),
        Some("arbol")
    );
}

#[test]
fn la_forma_serde_de_mover_a_es_pos_x_y() {
    let orden = Orden::MoverA {
        id: motor_reloj::Id(0),
        destino: Pos::new(1024, 2048),
    };
    let valor = serde_json::to_value(&orden).expect("serializa");
    assert_eq!(
        valor["destino"],
        serde_json::json!({ "x": 1024, "y": 2048 }),
        "el destino es un Pos pelado: {valor}"
    );
    let legada: Orden =
        serde_json::from_str(r#"{"kind":"mover_a","id":0,"destino":{"x":1536,"y":1536}}"#)
            .expect("la cinta parsea igual que siempre");
    match legada {
        Orden::MoverA { destino, .. } => assert_eq!(destino, Pos::new(1536, 1536)),
        otra => panic!("otra orden: {otra:?}"),
    }
}

#[test]
fn un_save_viejo_con_campos_verticales_carga_aplanado_y_un_camino_corto_es_error() {
    let manifiesto = faro::cargar(&raiz(), "lab_pilas_mvsr").expect("el faro carga pilas");
    let save = motor_reloj::SaveMvsr::guardar(&manifiesto.mundo);
    let mut valor = serde_json::to_value(&save).expect("serializa");
    valor["version"] = serde_json::json!(68);
    for entidad in valor["entidades"].as_array_mut().expect("entidades") {
        let entidad = entidad.as_object_mut().expect("entidad");
        entidad.insert("capa".into(), serde_json::json!(1));
        let id = entidad["id"].clone();
        if let Some(camino) = entidad.get_mut("camino").and_then(|c| c.as_array_mut()) {
            for punto in camino {
                if let Some(punto) = punto.as_array_mut() {
                    punto.push(serde_json::json!(1));
                }
            }
        }
        let _ = id;
    }
    valor["drops"] = serde_json::json!([{
        "x": 1,
        "y": 1,
        "capa": 1,
        "items": [{ "item": "rama", "count": 1 }]
    }]);
    valor["proyectiles"] = serde_json::json!([{
        "def_id": "balita",
        "x": 512,
        "y": 512,
        "vx": 1024,
        "vy": 0,
        "z": 1536,
        "vz": 512,
        "danio": 1,
        "ttl": 10,
        "radio": 64
    }]);
    let texto = valor.to_string();
    let viejo = motor_reloj::SaveMvsr::from_str(&texto).expect("el save v68 parsea");
    let fresco = faro::cargar(&raiz(), "lab_pilas_mvsr")
        .expect("el faro recarga pilas")
        .mundo;
    let recargado = viejo.cargar_sobre(fresco).expect("el save v68 carga aplanado");
    assert_eq!(recargado.drops_en(1, 1).len(), 1);
    assert_eq!(recargado.proyectiles().len(), 1);

    // Punto de camino corrupto: error duro al cargar, jamás panic.
    let mut corrupto = valor.clone();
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
