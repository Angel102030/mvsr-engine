//! El compilador de mapas y el loader binario conservan la geometría y el
//! bloqueo de los mapas legacy (los otros usan `tiles`). El test no duplica
//! el adaptador ASCII: llama `mapa-mvsr` y abre el `.map.bin` resultante.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use motor_reloj::Mapa;

fn mapas(dir: &Path, salida: &mut Vec<PathBuf>) -> Result<()> {
    for entrada in fs::read_dir(dir).with_context(|| format!("leyendo {}", dir.display()))? {
        let entrada = entrada?;
        let ruta = entrada.path();
        if entrada.file_type()?.is_dir() {
            mapas(&ruta, salida)?;
        } else if ruta.extension().and_then(|e| e.to_str()) == Some("map") {
            salida.push(ruta);
        }
    }
    Ok(())
}

#[test]
fn los_mapas_mvsr_compilados_conservan_geometria_y_solidos() -> Result<()> {
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
    let escritos = mapa_mvsr::compilar_directorio(&raiz)?;
    assert_eq!(escritos.len(), 34, "el inventario de mapas del corpus no cambió sin avisar");

    let mut rutas = Vec::new();
    mapas(&raiz, &mut rutas)?;
    rutas.sort();
    let mut legacy = 0;
    for ruta in rutas {
        let texto = fs::read_to_string(&ruta)?;
        let normalizado = texto.replace("\r\n", "\n");
        let lineas: Vec<&str> = normalizado.lines().collect();
        let ancho = lineas[0].chars().count() as i32;
        let alto = lineas.len() as i32;
        let manifiesto = ruta
            .parent()
            .and_then(Path::parent)
            .context("el mapa cuelga de un contenido")?
            .join("manifest.json");
        let valor: serde_json::Value = serde_json::from_str(&fs::read_to_string(&manifiesto)?)?;
        if valor.get("tiles").is_some() {
            continue;
        }
        legacy += 1;
        let solidos = valor
            .get("solidos")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("#");
        let bin = mapa_mvsr::ruta_binaria(&ruta);
        let mapa = Mapa::desde_binario(&bin)?;
        assert_eq!(mapa.ancho(), ancho, "ancho de {}", ruta.display());
        assert_eq!(mapa.alto(), alto, "alto de {}", ruta.display());
        for (y, linea) in lineas.iter().enumerate() {
            for (x, simbolo) in linea.chars().enumerate() {
                assert_eq!(
                    mapa.es_solida(x as i32, y as i32),
                    solidos.chars().any(|bloquea| bloquea == simbolo),
                    "bloqueo de {} en ({x},{y})",
                    ruta.display()
                );
            }
        }
    }
    assert_eq!(legacy, 15, "los 15 mapas legacy conservan su ruta de paridad");
    Ok(())
}
