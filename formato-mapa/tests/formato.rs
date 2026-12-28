//! El formato es un acuerdo entre el compilador y el motor: si estos
//! tests no lo fijan, los dos lados pueden dejar de entenderse sin que
//! nadie lo note.

use std::fs;

use anyhow::Result;
use formato_mapa::{Cabecera, Escritor, Lector};

/// Corta un plano denso en el chunk pedido (el borde queda recortado).
fn trozo_u16(plano: &[u16], ancho: u32, alto: u32, chunk: u16, cx: u32, cy: u32) -> Vec<u16> {
    let mut salida = Vec::new();
    for y in cy * chunk as u32..(cy + 1) * chunk as u32 {
        for x in cx * chunk as u32..(cx + 1) * chunk as u32 {
            if x < ancho && y < alto {
                salida.push(plano[(y * ancho + x) as usize]);
            }
        }
    }
    salida
}

fn trozo_u8(plano: &[u8], ancho: u32, alto: u32, chunk: u16, cx: u32, cy: u32) -> Vec<u8> {
    let mut salida = Vec::new();
    for y in cy * chunk as u32..(cy + 1) * chunk as u32 {
        for x in cx * chunk as u32..(cx + 1) * chunk as u32 {
            if x < ancho && y < alto {
                salida.push(plano[(y * ancho + x) as usize]);
            }
        }
    }
    salida
}

/// Escribe un mapa completo: un estrato por plano, en el orden que el
/// lector espera.
fn escribir(
    ruta: &std::path::Path,
    cabecera: Cabecera,
    estratos: &[Vec<u16>],
    flags: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let mut escritor = Escritor::nuevo(cabecera);
    for (indice, plano) in estratos.iter().enumerate() {
        for cy in 0..cabecera.chunks_y() {
            for cx in 0..cabecera.chunks_x() {
                escritor.agregar_tiles(
                    indice,
                    cx,
                    cy,
                    &trozo_u16(
                        plano,
                        cabecera.ancho,
                        cabecera.alto,
                        cabecera.chunk,
                        cx,
                        cy,
                    ),
                )?;
            }
        }
    }
    if let Some(plano) = flags {
        for cy in 0..cabecera.chunks_y() {
            for cx in 0..cabecera.chunks_x() {
                escritor.agregar_flags(
                    cx,
                    cy,
                    &trozo_u8(
                        plano,
                        cabecera.ancho,
                        cabecera.alto,
                        cabecera.chunk,
                        cx,
                        cy,
                    ),
                )?;
            }
        }
    }
    let bytes = escritor.finalizar()?;
    fs::write(ruta, &bytes)?;
    Ok(bytes)
}

#[test]
fn ida_y_vuelta_conserva_los_estratos_y_los_flags() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("formato-mapa-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let ruta = dir.join("mapa.bin");

    // 5x3 con chunk 4: el segundo chunk del eje x queda recortado.
    let cabecera = Cabecera::nueva(5, 3, 4, 2, 1)?;
    let base: Vec<u16> = (0..15).map(|i| (i % 7) as u16 + 1).collect();
    let encima: Vec<u16> = vec![9; 15];
    let flags: Vec<u8> = (0..15).map(|i| (i % 2) as u8).collect();
    escribir(&ruta, cabecera, &[base.clone(), encima.clone()], Some(&flags))?;

    let mut lector = Lector::abrir(&ruta)?;
    assert_eq!(lector.cabecera(), &cabecera);
    assert_eq!(lector.cabecera().chunks_x(), 2);
    assert_eq!(lector.cabecera().chunks_y(), 1);

    for cy in 0..cabecera.chunks_y() {
        for cx in 0..cabecera.chunks_x() {
            assert_eq!(
                lector.leer_tiles(0, cx, cy)?,
                trozo_u16(&base, 5, 3, 4, cx, cy),
                "estrato 0 en ({cx},{cy})"
            );
            assert_eq!(
                lector.leer_tiles(1, cx, cy)?,
                trozo_u16(&encima, 5, 3, 4, cx, cy),
                "estrato 1 en ({cx},{cy})"
            );
            assert_eq!(
                lector.leer_flags(cx, cy)?,
                trozo_u8(&flags, 5, 3, 4, cx, cy),
                "flags en ({cx},{cy})"
            );
        }
    }
    fs::remove_dir_all(&dir)?;
    Ok(())
}


#[test]
fn el_lector_en_memoria_valida_igual_que_el_archivo() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("formato-memoria-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let ruta = dir.join("mapa.bin");
    let cabecera = Cabecera::nueva(5, 3, 4, 2, 1)?;
    let base: Vec<u16> = (0..15).map(|i| (i % 7) as u16 + 1).collect();
    let encima: Vec<u16> = vec![9; 15];
    let flags: Vec<u8> = (0..15).map(|i| (i % 2) as u8).collect();
    let bytes = escribir(&ruta, cabecera, &[base, encima], Some(&flags))?;

    let mut archivo = Lector::abrir(&ruta)?;
    let mut memoria = Lector::desde_bytes(bytes.clone())?;
    assert_eq!(memoria.cabecera(), archivo.cabecera());
    for cy in 0..cabecera.chunks_y() {
        for cx in 0..cabecera.chunks_x() {
            assert_eq!(memoria.leer_tiles(0, cx, cy)?, archivo.leer_tiles(0, cx, cy)?);
            assert_eq!(memoria.leer_tiles(1, cx, cy)?, archivo.leer_tiles(1, cx, cy)?);
            assert_eq!(memoria.leer_flags(cx, cy)?, archivo.leer_flags(cx, cy)?);
        }
    }
    let mut ids_archivo = [false; 65536];
    let mut ids_memoria = [false; 65536];
    archivo.validar_todo(&mut ids_archivo)?;
    memoria.validar_todo(&mut ids_memoria)?;
    assert_eq!(ids_archivo, ids_memoria);

    let mut corrupto = bytes.clone();
    let primer_offset = 24 + 4;
    corrupto[primer_offset..primer_offset + 8].copy_from_slice(&0u64.to_le_bytes());
    assert!(Lector::desde_bytes(corrupto).is_err(), "mismo rechazo de índice");
    let mut truncado = Lector::desde_bytes(bytes[..bytes.len() - 1].to_vec())?;
    let mut ids_truncados = [false; 65536];
    assert!(
        truncado.validar_todo(&mut ids_truncados).is_err(),
        "la validación completa detecta el bloque cortado en memoria"
    );
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn la_salida_es_reproducible() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("formato-mapa-repro-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let cabecera = Cabecera::nueva(4, 4, 2, 1, 0)?;
    let plano: Vec<u16> = (0..16).map(|i| (i % 3) as u16).collect();
    let uno = escribir(&dir.join("a.bin"), cabecera, &[plano.clone()], None)?;
    let dos = escribir(&dir.join("b.bin"), cabecera, &[plano], None)?;
    assert_eq!(uno, dos, "mismo mapa → mismos bytes");
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn un_mapa_sin_flags_no_trae_plano_de_flags() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("formato-mapa-sinflags-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let ruta = dir.join("mapa.bin");
    let cabecera = Cabecera::nueva(2, 2, 2, 1, 0)?;
    escribir(&ruta, cabecera, &[vec![1, 2, 3, 4]], None)?;
    let mut lector = Lector::abrir(&ruta)?;
    assert!(
        lector.leer_flags(0, 0).is_err(),
        "sin plano de flags no hay flags que leer"
    );
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn la_firma_y_la_version_se_verifican() {
    let cabecera = Cabecera::nueva(2, 2, 2, 1, 0).expect("cabecera válida");
    let mut bytes = Vec::new();
    cabecera.escribir(&mut bytes);

    let mut otra = bytes.clone();
    otra[0] = b'X';
    assert!(
        Cabecera::leer(&otra).is_err(),
        "otra firma no es un mapa de MVS"
    );

    let mut otra = bytes.clone();
    otra[4] = 9;
    assert!(
        Cabecera::leer(&otra).is_err(),
        "una versión que este binario no conoce se rechaza"
    );

    assert!(
        Cabecera::leer(&bytes[..10]).is_err(),
        "una cabecera cortada se rechaza"
    );
}

#[test]
fn un_archivo_truncado_se_rechaza() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("formato-mapa-corto-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let ruta = dir.join("mapa.bin");
    let cabecera = Cabecera::nueva(4, 4, 2, 1, 0)?;
    let bytes = escribir(&ruta, cabecera, &[vec![0; 16]], None)?;
    fs::write(&ruta, &bytes[..bytes.len() - 3])?;
    let mut lector = Lector::abrir(&ruta)?;
    assert!(
        lector.leer_tiles(0, 0, 0).is_ok(),
        "el corte está al final: los bloques de arriba siguen buenos"
    );
    assert!(
        lector.leer_tiles(0, 1, 1).is_err(),
        "un bloque cortado no se devuelve como datos buenos"
    );
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn el_escritor_exige_los_bloques_en_orden() -> Result<()> {
    let cabecera = Cabecera::nueva(4, 4, 2, 1, 0)?;
    let mut escritor = Escritor::nuevo(cabecera);
    escritor.agregar_tiles(0, 0, 0, &[0; 4])?;
    assert!(
        escritor.agregar_tiles(0, 0, 1, &[0; 4]).is_err(),
        "el índice depende del orden: un bloque fuera de turno se rechaza"
    );
    Ok(())
}

#[test]
fn cabecera_extrema_se_rechaza_sin_panico() {
    assert!(Cabecera::nueva(u32::MAX, u32::MAX, 1, 1, 0).is_err());
    assert!(Cabecera::nueva(4, 4, 257, 1, 0).is_err());
    assert!(Cabecera::nueva(4, 4, 32, 17, 0).is_err());
    // El presupuesto ya no es de materialización sino de índice:
    // 5000x5000 con 5 estratos cabe (el runtime hace streaming),
    // pero 100 000 de lado con chunk 32 pediría ~390 MB de índice.
    assert!(Cabecera::nueva(5000, 5000, 32, 5, 1).is_ok());
    assert!(Cabecera::nueva(100_000, 100_000, 32, 4, 1).is_err());
    assert!(Cabecera::nueva(100_000, 100_000, 128, 4, 1).is_ok());

    let mut bytes = Vec::new();
    Cabecera::nueva(2, 2, 2, 1, 0).unwrap().escribir(&mut bytes);
    bytes[6..10].copy_from_slice(&u32::MAX.to_le_bytes());
    bytes[10..14].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Cabecera::leer(&bytes).is_err());
}

#[test]
fn indice_invalido_se_rechaza_al_abrir() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("formato-indice-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let ruta = dir.join("x.bin");
    let cabecera = Cabecera::nueva(4, 4, 2, 1, 0)?;
    let bytes = escribir(&ruta, cabecera, &[vec![1; 16]], None)?;
    let mut corrupto = bytes.clone();
    let primer_offset = 24 + 4;
    corrupto[primer_offset..primer_offset + 8].copy_from_slice(&0u64.to_le_bytes());
    fs::write(&ruta, corrupto)?;
    assert!(Lector::abrir(&ruta).is_err(), "un offset dentro del índice es inválido");
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn el_rle_pondera_las_corridas() {
    let plano = vec![3u16; 300];
    let comprimido = formato_mapa::rle::comprimir_u16(&plano);
    assert_eq!(comprimido.len(), 4, "300 celdas iguales son una corrida");
    let vuelta = formato_mapa::rle::descomprimir_u16(&comprimido, 300).expect("vuelta");
    assert_eq!(vuelta, plano);
}

#[test]
fn un_rle_con_corrida_cero_o_descartado_se_rechaza() {
    assert!(
        formato_mapa::rle::descomprimir_u16(&[0, 0, 1, 0], 1).is_err(),
        "una corrida de largo cero no puede avanzar"
    );
    assert!(
        formato_mapa::rle::descomprimir_u16(&[2, 0, 1, 0], 1).is_err(),
        "una corrida que declara más celdas de las que caben se rechaza"
    );
    assert!(
        formato_mapa::rle::descomprimir_u16(&[1, 0], 1).is_err(),
        "una corrida truncada se rechaza"
    );
}
