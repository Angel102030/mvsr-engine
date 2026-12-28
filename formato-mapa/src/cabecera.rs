use anyhow::{ensure, Result};

/// La firma del archivo: si no empieza con esto, no es un mapa de MVS.
pub const MAGIC: [u8; 4] = *b"MVSR";

/// La versión del formato que este binario lee y escribe.
pub const VERSION: u16 = 1;

/// Bytes fijos de la cabecera: magic, versión, ancho, alto, chunk,
/// estratos, planos de flags y un reservado para el futuro.
pub const TAM_CABECERA: usize = 24;

/// Límites del formato v1: evitan que una cabecera corrupta obligue a
/// reservar mapas imposibles. El chunk canónico de autoría es 32, pero
/// el formato admite hasta 256: en mapas gigantes el chunk grande es lo
/// que mantiene chico el índice (ver `MAX_BYTES_INDICE`).
pub const MAX_CHUNK: u16 = 256;
pub const MAX_ESTRATOS: u16 = 16;
pub const MAX_CHUNKS: usize = 16_777_216;
/// Presupuesto del índice de offsets en RAM (8 bytes por bloque: un
/// bloque por chunk y estrato, más el plano de flags). Es el único
/// costo denso que queda al abrir: los tiles viven en disco y el
/// runtime los lee por chunk con caché acotada, así que ya no hay
/// presupuesto de materialización del mapa entero. Con chunk 32 un
/// mapa de 100 000 de lado y 4 estratos pediría ~390 MB de índice y
/// se rechaza; con chunk 128 el mismo mapa pide ~24 MB.
pub const MAX_BYTES_INDICE: usize = 128 * 1024 * 1024;

/// La forma del mapa: dimensiones, tamaño de chunk y cuántos estratos
/// (planos de profundidad) tiene.
///
/// Un estrato es una imagen completa del mapa. La celda (x,y) del mapa
/// es la lista de IDs que hay en esa posición en cada estrato, de abajo
/// arriba: el estrato 0 es el fondo y el último es la cima.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cabecera {
    pub version: u16,
    pub ancho: u32,
    pub alto: u32,
    /// Celdas por lado de un chunk.
    pub chunk: u16,
    /// Cuántos estratos de profundidad tiene el mapa (1 = mapa plano).
    pub estratos: u16,
    /// Cuántos planos de flags por celda hay (0 o 1 hoy).
    pub flags: u16,
}

impl Cabecera {
    pub fn nueva(ancho: u32, alto: u32, chunk: u16, estratos: u16, flags: u16) -> Result<Self> {
        ensure!(ancho > 0, "el mapa no puede tener ancho cero");
        ensure!(alto > 0, "el mapa no puede tener alto cero");
        ensure!(chunk > 0, "el chunk no puede medir cero");
        ensure!(estratos >= 1, "el mapa necesita al menos un estrato");
        ensure!(flags <= 1, "hoy hay un solo plano de flags por celda");
        let cabecera = Self {
            version: VERSION,
            ancho,
            alto,
            chunk,
            estratos,
            flags,
        };
        cabecera.validar_limites()?;
        Ok(cabecera)
    }

    fn validar_limites(&self) -> Result<()> {
        ensure!(self.chunk > 0, "el chunk no puede medir cero");
        ensure!(self.chunk <= MAX_CHUNK, "el chunk excede el límite del formato");
        ensure!(self.estratos >= 1, "el mapa necesita al menos un estrato");
        ensure!(self.estratos <= MAX_ESTRATOS, "demasiados estratos de profundidad");
        let chunks = self
            .chunks_x()
            .checked_mul(self.chunks_y())
            .ok_or_else(|| anyhow::anyhow!("la cantidad de chunks desborda u32"))?;
        ensure!(
            chunks as usize <= MAX_CHUNKS,
            "el mapa declara demasiados chunks"
        );
        let bytes_indice = self
            .bloques()
            .checked_mul(8)
            .ok_or_else(|| anyhow::anyhow!("el índice de chunks desborda usize"))?;
        ensure!(
            bytes_indice <= MAX_BYTES_INDICE,
            "el índice de chunks pediría {bytes_indice} bytes (tope {MAX_BYTES_INDICE}): usa un chunk más grande"
        );
        Ok(())
    }

    pub fn chunks_x(&self) -> u32 {
        if self.chunk == 0 {
            0
        } else {
            self.ancho.div_ceil(self.chunk as u32)
        }
    }

    pub fn chunks_y(&self) -> u32 {
        if self.chunk == 0 {
            0
        } else {
            self.alto.div_ceil(self.chunk as u32)
        }
    }

    pub fn chunks(&self) -> usize {
        self.chunks_x().saturating_mul(self.chunks_y()) as usize
    }

    pub fn bloques_tiles(&self) -> usize {
        self.chunks().saturating_mul(self.estratos as usize)
    }

    pub fn bloques_flags(&self) -> usize {
        if self.flags > 0 { self.chunks() } else { 0 }
    }

    pub fn bloques(&self) -> usize {
        self.bloques_tiles().saturating_add(self.bloques_flags())
    }

    /// Celdas válidas de un chunk: el borde puede quedar recortado.
    pub fn ancho_de_chunk(&self, cx: u32) -> u32 {
        let inicio = cx.saturating_mul(self.chunk as u32);
        (self.ancho.saturating_sub(inicio)).min(self.chunk as u32)
    }

    pub fn alto_de_chunk(&self, cy: u32) -> u32 {
        let inicio = cy.saturating_mul(self.chunk as u32);
        (self.alto.saturating_sub(inicio)).min(self.chunk as u32)
    }

    pub fn celdas_de_chunk(&self, cx: u32, cy: u32) -> usize {
        (self.ancho_de_chunk(cx)).saturating_mul(self.alto_de_chunk(cy)) as usize
    }

    pub fn escribir(&self, salida: &mut Vec<u8>) {
        salida.extend_from_slice(&MAGIC);
        salida.extend_from_slice(&self.version.to_le_bytes());
        salida.extend_from_slice(&self.ancho.to_le_bytes());
        salida.extend_from_slice(&self.alto.to_le_bytes());
        salida.extend_from_slice(&self.chunk.to_le_bytes());
        salida.extend_from_slice(&self.estratos.to_le_bytes());
        salida.extend_from_slice(&self.flags.to_le_bytes());
        salida.extend_from_slice(&0u32.to_le_bytes());
    }

    pub fn leer(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() >= TAM_CABECERA,
            "el archivo se corta antes de la cabecera"
        );
        ensure!(
            bytes[0..4] == MAGIC,
            "no es un mapa de MVS: firma {:?} en vez de {:?}",
            &bytes[0..4],
            MAGIC
        );
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        ensure!(
            version == VERSION,
            "versión de formato {version} no soportada (este binario lee y escribe la {VERSION})"
        );
        let ancho = u32::from_le_bytes(bytes[6..10].try_into().expect("4 bytes"));
        let alto = u32::from_le_bytes(bytes[10..14].try_into().expect("4 bytes"));
        let chunk = u16::from_le_bytes([bytes[14], bytes[15]]);
        let estratos = u16::from_le_bytes([bytes[16], bytes[17]]);
        let flags = u16::from_le_bytes([bytes[18], bytes[19]]);
        let reservado = u32::from_le_bytes(bytes[20..24].try_into().expect("4 bytes"));
        ensure!(
            reservado == 0,
            "el campo reservado de la cabecera debe ir en cero (trae {reservado})"
        );
        let cabecera = Self {
            version,
            ancho,
            alto,
            chunk,
            estratos,
            flags,
        };
        ensure!(cabecera.ancho > 0, "el mapa no puede tener ancho cero");
        ensure!(cabecera.alto > 0, "el mapa no puede tener alto cero");
        ensure!(cabecera.flags <= 1, "hoy hay un solo plano de flags por celda");
        cabecera.validar_limites()?;
        Ok(cabecera)
    }
}
