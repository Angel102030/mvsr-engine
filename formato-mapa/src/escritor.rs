use anyhow::{ensure, Result};

use crate::cabecera::{Cabecera, TAM_CABECERA};
use crate::rle;

/// Escribe el archivo: cabecera, índice de chunks y los bloques RLE.
///
/// El índice es un arreglo de offsets (`u64`) y el largo de cada bloque
/// sale del offset siguiente: por eso los bloques se escriben en orden
/// y el índice es la tabla de contenidos del archivo.
pub struct Escritor {
    cabecera: Cabecera,
    bloques: Vec<Vec<u8>>,
    /// El bloque que sigue: el escritor no acepta huecos ni cambios de
    /// orden, porque el índice depende de ese orden.
    siguiente: usize,
}

impl Escritor {
    pub fn nuevo(cabecera: Cabecera) -> Self {
        Self {
            cabecera,
            bloques: Vec::new(),
            siguiente: 0,
        }
    }

    pub fn cabecera(&self) -> &Cabecera {
        &self.cabecera
    }

    /// Agrega el bloque de IDs de un chunk de un estrato.
    pub fn agregar_tiles(
        &mut self,
        estrato: usize,
        cx: u32,
        cy: u32,
        celdas: &[u16],
    ) -> Result<()> {
        ensure!(
            estrato < self.cabecera.estratos as usize,
            "estrato {estrato} fuera de la cabecera (hay {})",
            self.cabecera.estratos
        );
        let esperado = self.cabecera.celdas_de_chunk(cx, cy);
        ensure!(
            celdas.len() == esperado,
            "el chunk ({cx},{cy}) trae {} celdas y el mapa pide {esperado}",
            celdas.len()
        );
        let indice = self.indice_de_tiles(estrato, cx, cy)?;
        let esperado = self.siguiente;
        ensure!(
            indice == esperado,
            "los bloques van en orden: se esperaba el {esperado} y llegó el {indice}"
        );
        self.bloques.push(rle::comprimir_u16(celdas));
        self.siguiente += 1;
        Ok(())
    }

    /// Agrega el bloque de flags de un chunk.
    pub fn agregar_flags(&mut self, cx: u32, cy: u32, celdas: &[u8]) -> Result<()> {
        ensure!(
            self.cabecera.flags > 0,
            "esta cabecera no declara plano de flags"
        );
        let esperado = self.cabecera.celdas_de_chunk(cx, cy);
        ensure!(
            celdas.len() == esperado,
            "el chunk ({cx},{cy}) trae {} celdas y el mapa pide {esperado}",
            celdas.len()
        );
        let indice = self.indice_de_flags(cx, cy)?;
        let esperado = self.siguiente;
        ensure!(
            indice == esperado,
            "los bloques van en orden: se esperaba el {esperado} y llegó el {indice}"
        );
        self.bloques.push(rle::comprimir_u8(celdas));
        self.siguiente += 1;
        Ok(())
    }

    /// Cierra el archivo: cabecera, índice y bloques.
    pub fn finalizar(self) -> Result<Vec<u8>> {
        ensure!(
            self.siguiente == self.cabecera.bloques(),
            "faltan bloques: se escribieron {} y la cabecera pide {}",
            self.siguiente,
            self.cabecera.bloques()
        );
        let index_bytes = (self.bloques.len() as u64)
            .checked_mul(8)
            .ok_or_else(|| anyhow::anyhow!("el tamaño del índice desborda u64"))?;
        let inicio_datos = (TAM_CABECERA as u64)
            .checked_add(4)
            .and_then(|n| n.checked_add(index_bytes))
            .ok_or_else(|| anyhow::anyhow!("el tamaño del índice desborda u64"))?;
        let mut offsets = Vec::new();
        offsets
            .try_reserve_exact(self.bloques.len())
            .map_err(|_| anyhow::anyhow!("no se puede reservar el índice de chunks"))?;
        let mut cursor = inicio_datos;
        for bloque in &self.bloques {
            offsets.push(cursor);
            cursor = cursor
                .checked_add(bloque.len() as u64)
                .ok_or_else(|| anyhow::anyhow!("el archivo desborda u64"))?;
        }
        let largo = usize::try_from(cursor)
            .map_err(|_| anyhow::anyhow!("el archivo desborda usize"))?;
        let mut salida = Vec::new();
        salida
            .try_reserve_exact(largo)
            .map_err(|_| anyhow::anyhow!("no se puede reservar el archivo de salida"))?;
        self.cabecera.escribir(&mut salida);
        salida.extend_from_slice(&(self.bloques.len() as u32).to_le_bytes());
        for offset in &offsets {
            salida.extend_from_slice(&offset.to_le_bytes());
        }
        for bloque in &self.bloques {
            salida.extend_from_slice(bloque);
        }
        Ok(salida)
    }

    fn indice_de_tiles(&self, estrato: usize, cx: u32, cy: u32) -> Result<usize> {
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
