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

/// Nombres de juegos o motores externos prohibidos en cualquier texto del
/// repo (regla 11 de la doctrina). Van como bytes para que este mismo archivo
/// no introduzca las menciones que el candado prohíbe.
const EXTERNOS_PROHIBIDOS: &[&[u8]] = &[
    &[114, 119],
    &[114, 117, 115, 116, 101, 100, 32, 119, 97, 114, 102, 97, 114, 101],
    &[114, 105, 109, 119, 111, 114, 108, 100],
    &[114, 105, 109, 32, 119, 111, 114, 108, 100],
    &[102, 97, 99, 116, 111, 114, 105, 111],
    &[115, 116, 97, 114, 99, 114, 97, 102, 116],
    &[119, 97, 114, 99, 114, 97, 102, 116],
    &[109, 105, 110, 101, 99, 114, 97, 102, 116],
    &[100, 119, 97, 114, 102, 32, 102, 111, 114, 116, 114, 101, 115, 115],
    &[111, 112, 101, 110, 114, 97],
    &[122, 101, 114, 111, 45, 107],
    &[116, 111, 116, 97, 108, 32, 97, 110, 110, 105, 104, 105, 108, 97, 116, 105, 111, 110],
    &[97, 103, 101, 32, 111, 102, 32, 101, 109, 112, 105, 114, 101, 115],
    &[99, 111, 109, 109, 97, 110, 100, 32, 38, 32, 99, 111, 110, 113, 117, 101, 114],
    &[99, 111, 109, 109, 97, 110, 100, 32, 97, 110, 100, 32, 99, 111, 110, 113, 117, 101, 114],
    &[115, 117, 112, 114, 101, 109, 101, 32, 99, 111, 109, 109, 97, 110, 100, 101, 114],
    &[98, 101, 121, 111, 110, 100, 32, 97, 108, 108, 32, 114, 101, 97, 115, 111, 110],
    &[111, 112, 101, 110, 116, 116, 100],
    &[115, 116, 101, 108, 108, 97, 114, 105, 115],
    &[97, 103, 101, 32, 111, 102, 32, 109, 121, 116, 104, 111, 108, 111, 103, 121],
    &[99, 111, 109, 112, 97, 110, 121, 32, 111, 102, 32, 104, 101, 114, 111, 101, 115],
    &[104, 101, 97, 114, 116, 115, 32, 111, 102, 32, 105, 114, 111, 110],
    &[99, 114, 117, 115, 97, 100, 101, 114, 32, 107, 105, 110, 103, 115],
    &[101, 117, 114, 111, 112, 97, 32, 117, 110, 105, 118, 101, 114, 115, 97, 108, 105, 115],
    &[115, 105, 110, 115, 32, 111, 102, 32, 97, 32, 115, 111, 108, 97, 114, 32, 101, 109, 112, 105, 114, 101],
    &[104, 111, 109, 101, 119, 111, 114, 108, 100],
    &[115, 112, 114, 105, 110, 103, 32, 114, 116, 115],
    &[48, 32, 97, 46, 100, 46],
    &[102, 116, 108],
    &[100, 111, 116, 97],
    &[108, 101, 97, 103, 117, 101, 32, 111, 102, 32, 108, 101, 103, 101, 110, 100, 115],
    &[102, 111, 114, 116, 110, 105, 116, 101],
    &[111, 118, 101, 114, 119, 97, 116, 99, 104],
    &[103, 114, 97, 110, 100, 32, 116, 104, 101, 102, 116, 32, 97, 117, 116, 111],
    &[116, 104, 101, 32, 119, 105, 116, 99, 104, 101, 114],
    &[115, 107, 121, 114, 105, 109],
    &[102, 97, 108, 108, 111, 117, 116],
    &[99, 121, 98, 101, 114, 112, 117, 110, 107],
    &[101, 108, 100, 101, 110, 32, 114, 105, 110, 103],
    &[100, 97, 114, 107, 32, 115, 111, 117, 108, 115],
    &[98, 97, 108, 100, 117, 114, 39, 115, 32, 103, 97, 116, 101],
    &[112, 97, 116, 104, 32, 111, 102, 32, 101, 120, 105, 108, 101],
    &[112, 111, 107, 101, 109, 111, 110],
    &[112, 111, 107, 195, 169, 109, 111, 110],
    &[122, 101, 108, 100, 97],
];

fn es_limite_de_palabra(byte: u8) -> bool {
    !byte.is_ascii_alphanumeric() && byte != b'_'
}

fn contiene_externo(texto: &str) -> Option<String> {
    let bajo = texto.to_lowercase();
    for bytes in EXTERNOS_PROHIBIDOS {
        let patron = std::str::from_utf8(bytes).expect("patrón UTF-8");
        let token_corto = patron.len() <= 4 && !patron.contains(' ');
        if token_corto {
            let pb = patron.as_bytes();
            let tb = bajo.as_bytes();
            for i in 0..tb.len() {
                if tb[i..].starts_with(pb) {
                    let antes = i.checked_sub(1).map(|j| tb[j]);
                    let despues = tb.get(i + pb.len()).copied();
                    if antes.is_none_or(es_limite_de_palabra)
                        && despues.is_none_or(es_limite_de_palabra)
                    {
                        return Some(patron.to_string());
                    }
                }
            }
        } else if bajo.contains(patron) {
            return Some(patron.to_string());
        }
    }
    None
}

fn archivos_texto_del_repo(dir: &Path, salida: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        if ruta.is_dir() {
            let nombre = entrada.file_name();
            if matches!(nombre.to_string_lossy().as_ref(), ".git" | "target") {
                continue;
            }
            archivos_texto_del_repo(&ruta, salida);
        } else if ruta.is_file()
            && ruta.extension().is_none_or(|ext| ext != "bin")
        {
            salida.push(ruta);
        }
    }
}

#[test]
fn ningun_texto_menciona_juegos_o_motores_externos() {
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("motor-reloj cuelga de la raíz del workspace")
        .to_path_buf();
    let mut archivos = Vec::new();
    archivos_texto_del_repo(&raiz, &mut archivos);
    let mut hallazgos = Vec::new();
    for archivo in archivos {
        let Ok(bytes) = std::fs::read(&archivo) else {
            continue;
        };
        let Ok(texto) = String::from_utf8(bytes) else {
            continue;
        };
        if let Some(patron) = contiene_externo(&texto) {
            let relativo = archivo.strip_prefix(&raiz).unwrap_or(&archivo);
            hallazgos.push(format!("{}: {patron}", relativo.display()));
        }
    }
    assert!(
        hallazgos.is_empty(),
        "la doctrina MVS-R prohíbe mencionar juegos o motores externos \
         (solo se admite MVS-T/MVST como error propio):\n{}\n\
         canon: docs/DOCTRINA-INFRAESTRUCTURA.md (regla 11)",
        hallazgos.join("\n")
    );
}
