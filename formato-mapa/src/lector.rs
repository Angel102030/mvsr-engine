use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{ensure, Context, Result};

use crate::cabecera::{Cabecera, TAM_CABECERA};
use crate::rle;

/// Lee el archivo por chunks: el índice se carga entero (son unos bytes
/// por chunk) y el resto del mapa nunca entra en memoria.
pub struct Lector {
    archivo: File,
    cabecera: Cabecera,
    offsets: Vec<u64>,
    largo: u64,
}

impl Lector {
    pub fn abrir(ruta: &Path) -> Result<Self> {
        let mut archivo = File::open(ruta).with_context(|| format!("abriendo {}", ruta.display()))?;
        let largo = archivo.metadata().context("leyendo el tamaño del archivo")?.len();
        let mut cabecera_bytes = [0u8; TAM_CABECERA];
        archivo
            .read_exact(&mut cabecera_bytes)
            .with_context(|| format!("leyendo la cabecera de {}", ruta.display()))?;
        let cabecera = Cabecera::leer(&cabecera_bytes)?;

        archivo.seek(SeekFrom::Start(TAM_CABECERA as u64))?;
        let mut count_bytes = [0u8; 4];
        archivo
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
            "el archivo se corta antes de terminar el índice"
        );
        let mut offsets = Vec::new();
        offsets
            .try_reserve_exact(count)
            .map_err(|_| anyhow::anyhow!("no se puede reservar el índice de chunks"))?;
        for _ in 0..count {
            let mut bytes = [0u8; 8];
            archivo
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
            ensure!(*ultimo <= largo, "el índice apunta más allá del archivo");
        }
        Ok(Self {
            archivo,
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
        self.archivo.seek(SeekFrom::Start(inicio))?;
        let mut datos = Vec::new();
        datos
            .try_reserve_exact(largo)
            .map_err(|_| anyhow::anyhow!("no se puede reservar el bloque {indice}"))?;
        datos.resize(largo, 0);
        self.archivo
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
