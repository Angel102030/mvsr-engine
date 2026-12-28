//! Ratchet de la doctrina: el contenido no habla en verbos de cliente de
//! otro estilo. Si un contenido vuelve a declarar
//! `withdraw`/`go_to`/`melee`/`reactions`/`utility`…, el candado truena;
//! la política se compone con las primitivas.
//!
//! Canon: `docs/DOCTRINA-INFRAESTRUCTURA.md`.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Vocabulario de cliente que el motor no acepta en su contenido. La lista
/// crece solo cuando un cliente intenta meter un verbo/campo de juego;
/// el detalle y el porqué viven en la doctrina, no aquí.
const PROHIBIDAS: &[&str] = &[
    "withdraw",
    "go_to",
    "melee",
    "correa",
    "behavior",
    "leash",
    "wander_range",
    "aggro_radius",
    "reach",
    "stats",
    "pass",
    "sight",
    "los",
    "domains",
    "slot",
    "equip",
    "craft",
    "zone",
    "dialogue",
    "on_interact",
    "triggers",
    "route",
    "reactions",
    "utility",
];

fn archivos_json(dir: &Path, salida: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        if ruta.is_dir() {
            archivos_json(&ruta, salida);
        } else if ruta.extension().is_some_and(|extension| extension == "json") {
            salida.push(ruta);
        }
    }
}

fn revisar(valor: &Value, archivo: &str, hallazgos: &mut Vec<String>) {
    match valor {
        Value::Object(mapa) => {
            for (clave, hijo) in mapa {
                if PROHIBIDAS.contains(&clave.as_str()) {
                    hallazgos.push(format!("{archivo}: clave '{clave}'"));
                }
                revisar(hijo, archivo, hallazgos);
            }
        }
        Value::Array(lista) => {
            for hijo in lista {
                revisar(hijo, archivo, hallazgos);
            }
        }
        _ => {}
    }
}

#[test]
fn el_contenido_mvsr_no_usa_vocabulario_de_cliente() {
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("motor-reloj cuelga de la raíz del workspace")
        .join("contenido");
    let mut archivos = Vec::new();
    archivos_json(&raiz, &mut archivos);
    assert!(
        !archivos.is_empty(),
        "el ratchet debe ver contenido MVS-R en {}",
        raiz.display()
    );

    let mut hallazgos = Vec::new();
    for archivo in archivos {
        let texto = std::fs::read_to_string(&archivo).expect("contenido legible");
        let valor: Value = serde_json::from_str(&texto).expect("contenido JSON");
        revisar(&valor, &archivo.display().to_string(), &mut hallazgos);
    }
    assert!(
        hallazgos.is_empty(),
        "la doctrina MVS-R no acepta verbos/campos de cliente en el contenido:\n{}\n\
         Compón con las primitivas (huir, MoverA, Disparo, drops, recetas, eventos); \
         canon: docs/DOCTRINA-INFRAESTRUCTURA.md",
        hallazgos.join("\n")
    );
}
