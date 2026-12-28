//! RLE por corridas: (conteo, valor). El conteo es `u16` porque un
//! chunk de 64x64 tiene 4096 celdas y un byte no alcanza.

use anyhow::{ensure, Result};

/// Comprime una tira de IDs de tile.
pub fn comprimir_u16(valores: &[u16]) -> Vec<u8> {
    let mut salida = Vec::new();
    let mut i = 0;
    while i < valores.len() {
        let valor = valores[i];
        let mut cuenta = 1usize;
        while i + cuenta < valores.len()
            && valores[i + cuenta] == valor
            && cuenta < u16::MAX as usize
        {
            cuenta += 1;
        }
        salida.extend_from_slice(&(cuenta as u16).to_le_bytes());
        salida.extend_from_slice(&valor.to_le_bytes());
        i += cuenta;
    }
    salida
}

/// Descomprime una tira de IDs de tile. `esperado` es cuántas celdas
/// tiene el chunk: el archivo lo dice, y el bloque tiene que concordar.
pub fn descomprimir_u16(bytes: &[u8], esperado: usize) -> Result<Vec<u16>> {
    let mut salida = Vec::with_capacity(esperado);
    let mut i = 0;
    while i < bytes.len() {
        ensure!(i + 4 <= bytes.len(), "corrida RLE truncada");
        let cuenta = u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
        let valor = u16::from_le_bytes([bytes[i + 2], bytes[i + 3]]);
        i += 4;
        ensure!(cuenta > 0, "corrida RLE de largo cero");
        ensure!(
            salida.len() + cuenta <= esperado,
            "el RLE declara más celdas de las que caben en el chunk"
        );
        salida.resize(salida.len() + cuenta, valor);
    }
    ensure!(
        salida.len() == esperado,
        "el RLE declara {} celdas y el chunk trae {esperado}",
        salida.len()
    );
    Ok(salida)
}

/// Comprime una tira de máscaras de flags (un byte por celda).
pub fn comprimir_u8(valores: &[u8]) -> Vec<u8> {
    let mut salida = Vec::new();
    let mut i = 0;
    while i < valores.len() {
        let valor = valores[i];
        let mut cuenta = 1usize;
        while i + cuenta < valores.len()
            && valores[i + cuenta] == valor
            && cuenta < u16::MAX as usize
        {
            cuenta += 1;
        }
        salida.extend_from_slice(&(cuenta as u16).to_le_bytes());
        salida.push(valor);
        i += cuenta;
    }
    salida
}

/// Descomprime una tira de máscaras de flags.
pub fn descomprimir_u8(bytes: &[u8], esperado: usize) -> Result<Vec<u8>> {
    let mut salida = Vec::with_capacity(esperado);
    let mut i = 0;
    while i < bytes.len() {
        ensure!(i + 3 <= bytes.len(), "corrida RLE truncada");
        let cuenta = u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
        let valor = bytes[i + 2];
        i += 3;
        ensure!(cuenta > 0, "corrida RLE de largo cero");
        ensure!(
            salida.len() + cuenta <= esperado,
            "el RLE declara más celdas de las que caben en el chunk"
        );
        salida.resize(salida.len() + cuenta, valor);
    }
    ensure!(
        salida.len() == esperado,
        "el RLE declara {} celdas y el chunk trae {esperado}",
        salida.len()
    );
    Ok(salida)
}

/// Valida una tira de IDs sin expandirla: mismas reglas que
/// `descomprimir_u16`, pero el costo es O(corridas), no O(celdas).
/// `al_valor` recibe cada valor presente (para juntar el catálogo de
/// IDs usados sin materializar el chunk).
pub fn validar_u16(
    bytes: &[u8],
    esperado: usize,
    al_valor: &mut impl FnMut(u16),
) -> Result<()> {
    let mut total = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        ensure!(i + 4 <= bytes.len(), "corrida RLE truncada");
        let cuenta = u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
        let valor = u16::from_le_bytes([bytes[i + 2], bytes[i + 3]]);
        i += 4;
        ensure!(cuenta > 0, "corrida RLE de largo cero");
        total += cuenta;
        ensure!(
            total <= esperado,
            "el RLE declara más celdas de las que caben en el chunk"
        );
        al_valor(valor);
    }
    ensure!(
        total == esperado,
        "el RLE declara {total} celdas y el chunk trae {esperado}"
    );
    Ok(())
}

/// Valida una tira de flags sin expandirla (ver `validar_u16`).
pub fn validar_u8(bytes: &[u8], esperado: usize) -> Result<()> {
    let mut total = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        ensure!(i + 3 <= bytes.len(), "corrida RLE truncada");
        let cuenta = u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
        i += 3;
        ensure!(cuenta > 0, "corrida RLE de largo cero");
        total += cuenta;
        ensure!(
            total <= esperado,
            "el RLE declara más celdas de las que caben en el chunk"
        );
    }
    ensure!(
        total == esperado,
        "el RLE declara {total} celdas y el chunk trae {esperado}"
    );
    Ok(())
}
