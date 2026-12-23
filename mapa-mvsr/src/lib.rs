//! Compilador de mapas ASCII de MVS-R al formato neutral `formato-mapa`.
//! El texto sigue siendo la fuente de autoría; el `.map.bin` es un
//! artefacto de runtime que no se commitea. El motor ya no lee símbolos
//! en producción: M85.2 abrió el binario sin fallback de texto.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Secuencia para temporales únicos dentro del mismo proceso: dos tests
/// del mismo binario compilan el corpus en paralelo (mismo pid) y con
/// el pid a secas colisionaban al renombrar (`ENOENT` en el segundo).
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

use anyhow::{Context, Result, ensure};
use formato_mapa::{CHUNK, Cabecera, Escritor, FLAG_SOLIDO};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TileAutor {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    blocks: bool,
    #[serde(default, rename = "casilla")]
    _casilla: Option<serde_json::Value>,
    /// Modificadores realtime (M87.2); el compilador de mapas no los
    /// interpreta, pero el manifiesto no se puede rechazar por traerlos.
    #[serde(default, rename = "efecto")]
    _efecto: Option<serde_json::Value>,
    /// Ofertas de celda (M87.3); el compilador de mapas no las usa.
    #[serde(default, rename = "ofertas")]
    _ofertas: Option<serde_json::Value>,
    /// Dominios de paso (M88); los resuelve el faro, no el binario.
    #[serde(default, rename = "dominios")]
    _dominios: Option<serde_json::Value>,
    /// Dominios de vista (M88.2); el binario no los lleva.
    #[serde(default, rename = "vista")]
    _vista: Option<serde_json::Value>,
    /// Coste de vista por celda (visión atenuada); el binario no lo lleva.
    #[serde(default, rename = "costo_vista")]
    _costo_vista: Option<serde_json::Value>,
    /// Resistencias por canal (M90 C2); el binario no las lleva.
    #[serde(default, rename = "resistencias")]
    _resistencias: Option<serde_json::Value>,
    /// Sprite de presentación de la celda; el binario no lo lleva.
    #[serde(default, rename = "gfx")]
    _gfx: Option<serde_json::Value>,
    /// Sprites de transición de autotiling; el binario no los lleva.
    #[serde(default, rename = "gfx_trans")]
    _gfx_trans: Option<serde_json::Value>,
    /// Superficie de capa (M107); la resuelve el faro, no el binario.
    #[serde(default, rename = "superficie")]
    _superficie: Option<serde_json::Value>,
    /// Conector de capa (M107); la resuelve el faro, no el binario.
    #[serde(default, rename = "conecta_capa")]
    _conecta_capa: Option<serde_json::Value>,
}

#[derive(Debug)]
struct FuenteMapa {
    ruta: PathBuf,
    texto: String,
    solidos: String,
    tiles: Option<std::collections::BTreeMap<String, TileAutor>>,
    tile_ids: Option<std::collections::BTreeMap<String, String>>,
}

/// Ruta del artefacto binario de un `.map` de autoría.
pub fn ruta_binaria(ruta_mapa: &Path) -> PathBuf {
    let mut nombre = ruta_mapa.as_os_str().to_os_string();
    nombre.push(".bin");
    PathBuf::from(nombre)
}

/// Separa la pila de estratos de un `.map`: una línea `---` marca el
/// borde entre capas, de abajo arriba. Sin separador = una sola capa.
fn capas_de_texto(texto: &str) -> Result<Vec<String>> {
    let normalizado = texto.replace("\r\n", "\n");
    ensure!(
        !normalizado.contains('\r'),
        "mapa con CR suelto: usa UTF-8 LF"
    );
    let mut capas = Vec::new();
    let mut actual = Vec::new();
    for linea in normalizado.lines() {
        if linea.trim_end() == "---" {
            ensure!(!actual.is_empty(), "capa vacía antes de `---`");
            capas.push(actual.join("\n"));
            actual.clear();
        } else {
            actual.push(linea);
        }
    }
    ensure!(!actual.is_empty(), "mapa vacío");
    capas.push(actual.join("\n"));
    ensure!(
        capas.len() <= formato_mapa::cabecera::MAX_ESTRATOS as usize,
        "el mapa declara {} estratos y el formato admite {}",
        capas.len(),
        formato_mapa::cabecera::MAX_ESTRATOS
    );
    Ok(capas)
}

/// Compila un `.map` ASCII a bytes del formato M76. Los IDs se asignan
/// por orden de carácter para que la salida sea reproducible; el flag
/// `SOLIDO` conserva la semántica de `solidos` sin meter chars al motor.
pub fn compilar_mapa(texto: &str, solidos: &str) -> Result<Vec<u8>> {
    let capas = capas_de_texto(texto)?;
    let mut simbolos = BTreeSet::new();
    for capa in &capas {
        for linea in capa.lines() {
            simbolos.extend(linea.chars());
        }
    }
    ensure!(
        simbolos.len() < u16::MAX as usize,
        "el mapa usa más tipos de tile de los que caben en u16"
    );
    let id_de: BTreeMap<char, u16> = simbolos
        .iter()
        .enumerate()
        .map(|(i, simbolo)| (*simbolo, i as u16 + 1))
        .collect();
    let bloquea = solidos.chars().filter(|c| !c.is_whitespace()).collect();
    compilar_con_ids(&capas, &bloquea, &id_de)
}

/// Compila con una tabla de IDs ya resuelta. La usa el compilador de
/// directorio para que el mismo carácter tenga el mismo ID en todo el
/// corpus MVS-R, no solo dentro de un mapa. Las capas van de abajo
/// arriba; los flags de colisión salen de la cima.
fn compilar_con_ids(
    capas: &[String],
    bloquea: &HashSet<char>,
    id_de: &BTreeMap<char, u16>,
) -> Result<Vec<u8>> {
    let Some(primera) = capas.first() else {
        anyhow::bail!("mapa vacío");
    };
    let lineas_primera: Vec<&str> = primera.lines().collect();
    ensure!(!lineas_primera.is_empty(), "mapa vacío");
    let ancho = lineas_primera[0].chars().count();
    let alto = lineas_primera.len();
    ensure!(ancho > 0, "mapa sin ancho");
    ensure!(ancho <= u32::MAX as usize, "ancho de mapa fuera de u32");
    ensure!(alto <= u32::MAX as usize, "alto de mapa fuera de u32");
    let mut ids_por_capa = Vec::with_capacity(capas.len());
    for capa in capas {
        let lineas: Vec<&str> = capa.lines().collect();
        ensure!(!lineas.is_empty(), "capa vacía");
        ensure!(
            lineas.len() == alto,
            "capa con alto {} distinto de {alto}",
            lineas.len()
        );
        for linea in &lineas {
            ensure!(
                linea.chars().count() == ancho,
                "fila con ancho {} distinto de {ancho}",
                linea.chars().count()
            );
        }
        let ids: Vec<u16> = lineas
            .iter()
            .flat_map(|linea| linea.chars())
            .map(|simbolo| {
                id_de
                    .get(&simbolo)
                    .copied()
                    .ok_or_else(|| anyhow::anyhow!("el símbolo {simbolo:?} no tiene ID"))
            })
            .collect::<Result<_>>()?;
        ids_por_capa.push(ids);
    }
    let flags: Vec<u8> = capas
        .last()
        .expect("hay al menos una capa")
        .lines()
        .flat_map(|linea| linea.chars())
        .map(|simbolo| {
            if bloquea.contains(&simbolo) {
                FLAG_SOLIDO
            } else {
                0
            }
        })
        .collect();

    let cabecera = Cabecera::nueva(
        ancho as u32,
        alto as u32,
        CHUNK as u16,
        capas.len() as u16,
        1,
    )?;
    let mut escritor = Escritor::nuevo(cabecera);
    for (estrato, ids) in ids_por_capa.iter().enumerate() {
        for cy in 0..cabecera.chunks_y() {
            for cx in 0..cabecera.chunks_x() {
                let celdas = cabecera.celdas_de_chunk(cx, cy);
                let ancho_chunk = cabecera.ancho_de_chunk(cx) as usize;
                let mut ids_chunk = Vec::with_capacity(celdas);
                for indice in 0..celdas {
                    let x = cx * cabecera.chunk as u32 + indice as u32 % ancho_chunk as u32;
                    let y = cy * cabecera.chunk as u32 + indice as u32 / ancho_chunk as u32;
                    let fuente = (y * cabecera.ancho + x) as usize;
                    ids_chunk.push(ids[fuente]);
                }
                escritor.agregar_tiles(estrato, cx, cy, &ids_chunk)?;
            }
        }
    }
    // El formato manda todos los bloques de IDs antes que los flags.
    for cy in 0..cabecera.chunks_y() {
        for cx in 0..cabecera.chunks_x() {
            let celdas = cabecera.celdas_de_chunk(cx, cy);
            let ancho_chunk = cabecera.ancho_de_chunk(cx) as usize;
            let mut flags_chunk = Vec::with_capacity(celdas);
            for indice in 0..celdas {
                let x = cx * cabecera.chunk as u32 + indice as u32 % ancho_chunk as u32;
                let y = cy * cabecera.chunk as u32 + indice as u32 / ancho_chunk as u32;
                let fuente = (y * cabecera.ancho + x) as usize;
                flags_chunk.push(flags[fuente]);
            }
            escritor.agregar_flags(cx, cy, &flags_chunk)?;
        }
    }
    escritor.finalizar()
}

fn id_tile_valido(id: &str) -> bool {
    let mut chars = id.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn compilar_catalogo(
    texto: &str,
    tiles: &BTreeMap<String, TileAutor>,
    tile_ids: &BTreeMap<String, String>,
) -> Result<Vec<u8>> {
    ensure!(!tiles.is_empty(), "`tiles` vacío");
    ensure!(
        !tile_ids.is_empty(),
        "un mapa con `tiles` exige `tile_ids` no vacío"
    );
    ensure!(
        tiles.len() < u16::MAX as usize,
        "demasiados tiles para IDs u16"
    );
    let mut id_por_nombre = BTreeMap::new();
    for (indice, (id, tile)) in tiles.iter().enumerate() {
        ensure!(
            id_tile_valido(id),
            "id de tile inválido '{id}' (usa minúsculas, dígitos y _)"
        );
        if let Some(nombre) = &tile.name {
            ensure!(!nombre.trim().is_empty(), "tile '{id}' con `name` vacío");
        }
        id_por_nombre.insert(id, indice as u16 + 1);
    }
    let mut id_de = BTreeMap::new();
    let mut bloquea = HashSet::new();
    for (glifo, id) in tile_ids {
        let mut chars = glifo.chars();
        let Some(simbolo) = chars.next() else {
            anyhow::bail!("`tile_ids` trae un símbolo vacío");
        };
        ensure!(
            chars.next().is_none() && simbolo != '\r' && simbolo != '\n',
            "cada clave de `tile_ids` debe ser un carácter: '{glifo}'"
        );
        let id_num = id_por_nombre
            .get(id)
            .copied()
            .ok_or_else(|| anyhow::anyhow!("`tile_ids` apunta al tile inexistente '{id}'"))?;
        id_de.insert(simbolo, id_num);
        if tiles[id].blocks {
            bloquea.insert(simbolo);
        }
    }
    let capas = capas_de_texto(texto)?;
    compilar_con_ids(&capas, &bloquea, &id_de)
}

/// Compila todos los mapas declarados por `contenido/**/manifest.json`.
/// Devuelve los `.map.bin` escritos, ordenados. Un manifiesto sin `mapa`
/// no produce artefacto.
pub fn compilar_directorio(raiz_contenido: &Path) -> Result<Vec<PathBuf>> {
    let base = raiz_contenido.to_path_buf();
    let mut fuentes: Vec<FuenteMapa> = Vec::new();
    for sub in ["labs", "juegos"] {
        let dir = base.join(sub);
        if !dir.is_dir() {
            continue;
        }
        for entrada in fs::read_dir(&dir).with_context(|| format!("leyendo {}", dir.display()))? {
            let entrada = entrada?;
            let casa = entrada.path();
            let manifiesto = casa.join("manifest.json");
            if !manifiesto.is_file() {
                continue;
            }
            let valor: serde_json::Value = serde_json::from_str(
                &fs::read_to_string(&manifiesto)
                    .with_context(|| format!("leyendo {}", manifiesto.display()))?,
            )
            .with_context(|| format!("JSON inválido en {}", manifiesto.display()))?;
            let Some(ruta_mapa) = valor.get("mapa").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let tiles = valor
                .get("tiles")
                .map(|crudo| {
                    serde_json::from_value(crudo.clone())
                        .with_context(|| format!("{}: 'tiles' inválido", manifiesto.display()))
                })
                .transpose()?;
            let tile_ids = valor
                .get("tile_ids")
                .map(|crudo| {
                    serde_json::from_value(crudo.clone())
                        .with_context(|| format!("{}: 'tile_ids' inválido", manifiesto.display()))
                })
                .transpose()?;
            ensure!(
                tiles.is_some() == tile_ids.is_some(),
                "{}: `tiles` y `tile_ids` van juntos",
                manifiesto.display()
            );
            if tiles.is_some() {
                ensure!(
                    valor.get("solidos").is_none(),
                    "{}: `tiles` usa `blocks`; no mezcles `solidos`",
                    manifiesto.display()
                );
            }
            let solidos = valor
                .get("solidos")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("#")
                .to_string();
            let ruta = casa.join(ruta_mapa);
            let texto =
                fs::read_to_string(&ruta).with_context(|| format!("leyendo {}", ruta.display()))?;
            fuentes.push(FuenteMapa {
                ruta,
                texto,
                solidos,
                tiles,
                tile_ids,
            });
        }
    }
    // Compatibilidad: solo los mapas sin catálogo comparten IDs por
    // carácter. Así, agregar tiles a un juego no renumera el corpus viejo.
    let mut simbolos = BTreeSet::new();
    for fuente in &fuentes {
        if fuente.tiles.is_some() {
            continue;
        }
        for capa in capas_de_texto(&fuente.texto)? {
            for linea in capa.lines() {
                simbolos.extend(linea.chars());
            }
        }
    }
    ensure!(
        simbolos.len() < u16::MAX as usize,
        "el corpus usa más tipos de tile de los que caben en u16"
    );
    let id_de: BTreeMap<char, u16> = simbolos
        .iter()
        .enumerate()
        .map(|(i, simbolo)| (*simbolo, i as u16 + 1))
        .collect();
    let mut salida = Vec::new();
    for fuente in fuentes {
        let bytes = match (&fuente.tiles, &fuente.tile_ids) {
            (Some(tiles), Some(tile_ids)) => compilar_catalogo(&fuente.texto, tiles, tile_ids),
            (None, None) => {
                let bloquea = fuente
                    .solidos
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                let capas = capas_de_texto(&fuente.texto)?;
                compilar_con_ids(&capas, &bloquea, &id_de)
            }
            _ => unreachable!("el manifiesto ya validó el par tiles/tile_ids"),
        }
        .with_context(|| format!("compilando {}", fuente.ruta.display()))?;
        let bin = ruta_binaria(&fuente.ruta);
        // Escritura atómica: varios test-bins pueden compilar el mismo
        // corpus en paralelo y el reader nunca ve un `.bin` a medias.
        let mut tmp = bin
            .file_name()
            .expect("el artefacto tiene nombre")
            .to_os_string();
        tmp.push(format!(
            ".{}.{}.tmp",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let tmp = bin.with_file_name(tmp);
        fs::write(&tmp, &bytes).with_context(|| format!("escribiendo {}", tmp.display()))?;
        fs::rename(&tmp, &bin).with_context(|| format!("publicando {}", bin.display()))?;
        salida.push(bin);
    }
    salida.sort();
    Ok(salida)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use formato_mapa::Lector;

    #[test]
    fn compila_flags_y_es_reproducible() -> Result<()> {
        let texto = "##..\n#...\n....\n";
        let uno = compilar_mapa(texto, "#")?;
        let dos = compilar_mapa(texto, "#")?;
        assert_eq!(uno, dos);
        let dir = std::env::temp_dir().join(format!("mapa-mvsr-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let ruta = dir.join("x.map.bin");
        fs::write(&ruta, &uno)?;
        let mut lector = Lector::abrir(&ruta)?;
        assert_eq!(lector.cabecera().flags, 1);
        assert_eq!(lector.leer_flags(0, 0)?, vec![1, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn compilar_mapa_rechaza_mas_simbolos_que_u16() {
        let texto: String = (0x10000u32..0x20000)
            .map(|codigo| char::from_u32(codigo).expect("code point válido"))
            .collect();
        let error = compilar_mapa(&texto, "").expect_err("65 536 símbolos no caben");
        assert!(error.to_string().contains("caben en u16"), "{error}");
    }

    #[test]
    fn compila_estratos_y_los_flags_salen_de_la_cima() -> Result<()> {
        let texto = "..\n..\n---\n##\n##\n";
        let bytes = compilar_mapa(texto, "#")?;
        let dir = std::env::temp_dir().join(format!("mapa-mvsr-pilas-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let ruta = dir.join("p.map.bin");
        fs::write(&ruta, &bytes)?;
        let mut lector = Lector::abrir(&ruta)?;
        assert_eq!(lector.cabecera().estratos, 2);
        assert_ne!(
            lector.leer_tiles(0, 0, 0)?[0],
            lector.leer_tiles(1, 0, 0)?[0],
            "cada capa conserva su tile"
        );
        assert_eq!(
            lector.leer_flags(0, 0)?[0],
            FLAG_SOLIDO,
            "los flags son de la cima"
        );
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn catalogo_asigna_ids_por_nombre_y_blocks_a_flags() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("mapa-mvsr-tiles-{}", std::process::id()));
        let casa = dir.join("labs/x");
        fs::create_dir_all(casa.join("maps"))?;
        fs::write(casa.join("maps/x.map"), "#.T\n...\n")?;
        fs::write(
            casa.join("manifest.json"),
            serde_json::to_vec(&serde_json::json!({
                "id": "x",
                "mapa": "maps/x.map",
                "tiles": {
                    "piso": { "blocks": false },
                    "pared": { "name": "Pared", "blocks": true },
                    "arbol": { "blocks": true }
                },
                "tile_ids": { "#": "pared", ".": "piso", "T": "arbol" }
            }))?,
        )?;
        compilar_directorio(&dir)?;
        let mut lector = Lector::abrir(&casa.join("maps/x.map.bin"))?;
        assert_eq!(
            lector.leer_tiles(0, 0, 0)?,
            vec![2, 3, 1, 3, 3, 3]
        );
        assert_eq!(
            lector.leer_flags(0, 0)?,
            vec![1, 0, 1, 0, 0, 0]
        );
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn catalogo_rechaza_puente_incompleto_y_mezcla_con_solidos() -> Result<()> {
        let tiles = BTreeMap::from([
            (
                "piso".to_string(),
                TileAutor {
                    name: None,
                    blocks: false,
                    _casilla: None,
                    _efecto: None,
                    _ofertas: None,
                    _dominios: None,
                    _vista: None,
                    _costo_vista: None,
                    _resistencias: None,
                    _gfx: None,
                    _gfx_trans: None,
                    _superficie: None,
                    _conecta_capa: None,
                },
            ),
            (
                "pared".to_string(),
                TileAutor {
                    name: None,
                    blocks: true,
                    _casilla: None,
                    _efecto: None,
                    _ofertas: None,
                    _dominios: None,
                    _vista: None,
                    _costo_vista: None,
                    _resistencias: None,
                    _gfx: None,
                    _gfx_trans: None,
                    _superficie: None,
                    _conecta_capa: None,
                },
            ),
        ]);
        let incompleto = BTreeMap::from([("#".to_string(), "pared".to_string())]);
        assert!(compilar_catalogo("#.\n", &tiles, &incompleto).is_err());
        let dir = std::env::temp_dir().join(format!("mapa-mvsr-mezcla-{}", std::process::id()));
        let casa = dir.join("labs/x");
        fs::create_dir_all(casa.join("maps"))?;
        fs::write(casa.join("maps/x.map"), "#.\n")?;
        fs::write(
            casa.join("manifest.json"),
            serde_json::to_vec(&serde_json::json!({
                "id": "x",
                "mapa": "maps/x.map",
                "solidos": "#",
                "tiles": { "pared": { "blocks": true }, "piso": {} },
                "tile_ids": { "#": "pared", ".": "piso" }
            }))?,
        )?;
        assert!(compilar_directorio(&dir).is_err());
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn agregar_un_catalogo_no_renumera_el_mapa_legacy() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("mapa-mvsr-compat-{}", std::process::id()));
        let legacy = dir.join("labs/legacy");
        fs::create_dir_all(legacy.join("maps"))?;
        fs::write(legacy.join("maps/x.map"), "#.\n..\n")?;
        fs::write(
            legacy.join("manifest.json"),
            r##"{"id":"legacy","mapa":"maps/x.map","solidos":"#"}"##,
        )?;
        compilar_directorio(&dir)?;
        let antes = fs::read(legacy.join("maps/x.map.bin"))?;

        let nuevo = dir.join("labs/con_catalogo");
        fs::create_dir_all(nuevo.join("maps"))?;
        fs::write(nuevo.join("maps/x.map"), "T.\n..\n")?;
        fs::write(
            nuevo.join("manifest.json"),
            serde_json::to_vec(&serde_json::json!({
                "id": "con_catalogo", "mapa": "maps/x.map",
                "tiles": { "floor": {}, "tree": { "blocks": true } },
                "tile_ids": { ".": "floor", "T": "tree" }
            }))?,
        )?;
        compilar_directorio(&dir)?;
        assert_eq!(fs::read(legacy.join("maps/x.map.bin"))?, antes);
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn ids_son_compartidos_entre_mapas() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("mapa-mvsr-ids-{}", std::process::id()));
        for id in ["a", "b"] {
            let casa = dir.join(format!("labs/{id}"));
            fs::create_dir_all(casa.join("maps"))?;
            fs::write(casa.join("maps/x.map"), "#.\n..\n")?;
            fs::write(
                casa.join("manifest.json"),
                r##"{"id":"x","mapa":"maps/x.map","solidos":"#"}"##,
            )?;
        }
        compilar_directorio(&dir)?;
        let mut a = Lector::abrir(&dir.join("labs/a/maps/x.map.bin"))?;
        let mut b = Lector::abrir(&dir.join("labs/b/maps/x.map.bin"))?;
        assert_eq!(a.leer_tiles(0, 0, 0)?, b.leer_tiles(0, 0, 0)?);
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn compila_directorio_y_escribe_el_artefacto_binario() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("mapa-mvsr-dir-{}", std::process::id()));
        let casa = dir.join("labs/x");
        fs::create_dir_all(casa.join("maps"))?;
        fs::write(casa.join("maps/x.map"), "###\n#.#\n###\n")?;
        fs::write(
            casa.join("manifest.json"),
            r##"{"id":"x","mapa":"maps/x.map","solidos":"#"}"##,
        )?;
        let escritos = compilar_directorio(&dir)?;
        assert_eq!(escritos, vec![casa.join("maps/x.map.bin")]);
        assert!(escritos[0].is_file());
        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
