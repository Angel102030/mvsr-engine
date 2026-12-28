use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use anyhow::{ensure, Context, Result};

use crate::cabecera::{Cabecera, TAM_CABECERA};
use crate::rle;

/// Fuente de bytes del artefacto: archivo (streaming por chunks, el
/// mapa grande nunca entra entero) o memoria (driver WASM sin
/// filesystem, donde el `.map.bin` viaja embebido). Ambas pasan por
/// la misma validación de cabecera e índice.
enum Fuente {
    Archivo(File),
    Memoria(Cursor<Arc<[u8]>>),
}

impl Read for Fuente {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Fuente::Archivo(f) => f.read(buf),
            Fuente::Memoria(c) => c.read(buf),
        }
    }
}

impl Seek for Fuente {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        match self {
            Fuente::Archivo(f) => f.seek(pos),
            Fuente::Memoria(c) => c.seek(pos),
        }
    }
}

/// Lee el artefacto por chunks: el índice se carga entero (son unos
/// bytes por chunk) y el resto del mapa nunca se materializa acá.
pub struct Lector {
    fuente: Fuente,
    cabecera: Cabecera,
    offsets: Vec<u64>,
    largo: u64,
}

impl Lector {
    pub fn abrir(ruta: &Path) -> Result<Self> {
        let archivo = File::open(ruta).with_context(|| format!("abriendo {}", ruta.display()))?;
        let largo = archivo.metadata().context("leyendo el tamaño del archivo")?.len();
        Self::desde_fuente(Fuente::Archivo(archivo), largo)
            .with_context(|| format!("leyendo {}", ruta.display()))
    }

    /// El mismo artefacto desde memoria (WASM embebido, tests): la
    /// validación de cabecera/índice es idéntica a la de archivo.
    /// Acepta `Vec<u8>` o un `Arc<[u8]>` ya compartido para no copiar
    /// el artefacto entre el llamador y el lector.
    pub fn desde_bytes(bytes: impl Into<Arc<[u8]>>) -> Result<Self> {
        let bytes = bytes.into();
        let largo = bytes.len() as u64;
        Self::desde_fuente(Fuente::Memoria(Cursor::new(bytes)), largo)
    }

    fn desde_fuente(mut fuente: Fuente, largo: u64) -> Result<Self> {
        let mut cabecera_bytes = [0u8; TAM_CABECERA];
        fuente
            .read_exact(&mut cabecera_bytes)
            .context("leyendo la cabecera del mapa")?;
        let cabecera = Cabecera::leer(&cabecera_bytes)?;

        fuente.seek(SeekFrom::Start(TAM_CABECERA as u64))?;
        let mut count_bytes = [0u8; 4];
        fuente
            .read_exact(&mut count_bytes)
            .context("leyendo el tamaño del índice de chunks")?;
        let count = u32::from_le_bytes(count_bytes) as usize;
        ensure!(
            count == cabecera.bloques(),
            "el índice declara {count} bloques y la cabecera pide {}",
            cabecera.bloques()
        );
        let index_bytes = (count as u64)
            .checked_mul(8)
            .ok_or_else(|| anyhow::anyhow!("el tamaño del índice desborda u64"))?;
        let inicio_datos = (TAM_CABECERA as u64)
            .checked_add(4)
            .and_then(|n| n.checked_add(index_bytes))
            .ok_or_else(|| anyhow::anyhow!("el tamaño del índice desborda u64"))?;
        ensure!(
            inicio_datos <= largo,
            "los datos se cortan antes de terminar el índice"
        );
        let mut offsets = Vec::new();
        offsets
            .try_reserve_exact(count)
            .map_err(|_| anyhow::anyhow!("no se puede reservar el índice de chunks"))?;
        for _ in 0..count {
            let mut bytes = [0u8; 8];
            fuente
                .read_exact(&mut bytes)
                .context("leyendo el índice de chunks")?;
            offsets.push(u64::from_le_bytes(bytes));
        }
        if let Some(primero) = offsets.first() {
            ensure!(
                *primero >= inicio_datos,
                "el primer chunk cae dentro del índice"
            );
        }
        for par in offsets.windows(2) {
            ensure!(
                par[0] < par[1],
                "el índice de chunks no está ordenado (offsets {:?} y {:?})",
                par[0],
                par[1]
            );
        }
        if let Some(ultimo) = offsets.last() {
            ensure!(*ultimo <= largo, "el índice apunta más allá de los datos");
        }
        Ok(Self {
            fuente,
            cabecera,
            offsets,
            largo,
        })
    }

    pub fn cabecera(&self) -> &Cabecera {
        &self.cabecera
    }

    /// Los IDs de un chunk de un estrato, en orden de fila.
    pub fn leer_tiles(&mut self, estrato: usize, cx: u32, cy: u32) -> Result<Vec<u16>> {
        let bloque = self.indice_de_tiles(estrato, cx, cy)?;
        let datos = self.leer_bloque(bloque)?;
        rle::descomprimir_u16(&datos, self.cabecera.celdas_de_chunk(cx, cy))
    }

    /// La máscara de flags de un chunk, en orden de fila.
    pub fn leer_flags(&mut self, cx: u32, cy: u32) -> Result<Vec<u8>> {
        ensure!(
            self.cabecera.flags > 0,
            "esta cabecera no declara plano de flags"
        );
        let bloque = self.indice_de_flags(cx, cy)?;
        let datos = self.leer_bloque(bloque)?;
        rle::descomprimir_u8(&datos, self.cabecera.celdas_de_chunk(cx, cy))
    }

    /// Valida todos los bloques en orden, sin expandir ninguno: cada
    /// RLE tiene que declarar exactamente las celdas de su chunk.
    /// `ids_presentes` junta los IDs de tile usados en todo el mapa.
    /// El costo es O(tamaño del artefacto), no O(celdas): tras esto, leer
    /// un chunk en caliente solo puede fallar si la fuente cambia o
    /// falla la IO, no por contenido corrupto.
    pub fn validar_todo(&mut self, ids_presentes: &mut [bool; 65536]) -> Result<()> {
        let cabecera = self.cabecera;
        for estrato in 0..cabecera.estratos as usize {
            for cy in 0..cabecera.chunks_y() {
                for cx in 0..cabecera.chunks_x() {
                    let bloque = self.indice_de_tiles(estrato, cx, cy)?;
                    let datos = self.leer_bloque(bloque)?;
                    rle::validar_u16(
                        &datos,
                        cabecera.celdas_de_chunk(cx, cy),
                        &mut |id| ids_presentes[id as usize] = true,
                    )
                    .with_context(|| {
                        format!("chunk de tiles ({cx},{cy}) del estrato {estrato} corrupto")
                    })?;
                }
            }
        }
        if cabecera.flags > 0 {
            for cy in 0..cabecera.chunks_y() {
                for cx in 0..cabecera.chunks_x() {
                    let bloque = self.indice_de_flags(cx, cy)?;
                    let datos = self.leer_bloque(bloque)?;
                    rle::validar_u8(&datos, cabecera.celdas_de_chunk(cx, cy))
                        .with_context(|| format!("chunk de flags ({cx},{cy}) corrupto"))?;
                }
            }
        }
        Ok(())
    }

    fn leer_bloque(&mut self, indice: usize) -> Result<Vec<u8>> {
        let inicio = self.offsets[indice];
        let fin = if indice + 1 < self.offsets.len() {
            self.offsets[indice + 1]
        } else {
            self.largo
        };
        ensure!(fin >= inicio, "el bloque {indice} tiene largo negativo");
        let largo = usize::try_from(fin - inicio)
            .map_err(|_| anyhow::anyhow!("el bloque {indice} es demasiado grande"))?;
        self.fuente.seek(SeekFrom::Start(inicio))?;
        let mut datos = Vec::new();
        datos
            .try_reserve_exact(largo)
            .map_err(|_| anyhow::anyhow!("no se puede reservar el bloque {indice}"))?;
        datos.resize(largo, 0);
        self.fuente
            .read_exact(&mut datos)
            .with_context(|| format!("leyendo el bloque {indice}"))?;
        Ok(datos)
    }

    fn indice_de_tiles(&self, estrato: usize, cx: u32, cy: u32) -> Result<usize> {
        ensure!(
            estrato < self.cabecera.estratos as usize,
            "estrato {estrato} fuera de la cabecera (hay {})",
            self.cabecera.estratos
        );
        self.checar_chunk(cx, cy)?;
        let dentro = (cy * self.cabecera.chunks_x() + cx) as usize;
        estrato
            .checked_mul(self.cabecera.chunks())
            .and_then(|n| n.checked_add(dentro))
            .ok_or_else(|| anyhow::anyhow!("el índice del chunk desborda usize"))
    }

    fn indice_de_flags(&self, cx: u32, cy: u32) -> Result<usize> {
        self.checar_chunk(cx, cy)?;
        let dentro = (cy * self.cabecera.chunks_x() + cx) as usize;
        self.cabecera
            .bloques_tiles()
            .checked_add(dentro)
            .ok_or_else(|| anyhow::anyhow!("el índice de flags desborda usize"))
    }

    fn checar_chunk(&self, cx: u32, cy: u32) -> Result<()> {
        ensure!(
            cx < self.cabecera.chunks_x() && cy < self.cabecera.chunks_y(),
            "el chunk ({cx},{cy}) está fuera del mapa ({}x{} chunks)",
            self.cabecera.chunks_x(),
            self.cabecera.chunks_y()
        );
        Ok(())
    }
}
