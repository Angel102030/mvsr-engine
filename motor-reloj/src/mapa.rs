//! Mapa: rejilla de IDs numéricos por estrato y bloqueo derivado del
//! flag `SOLIDO`. El texto ASCII solo vive en el compilador de autoría
//! (`mapa-mvsr`); el runtime carga `.map.bin`.
//!
//! Dos respaldos con la misma API:
//! - **Denso**: planos completos en RAM. Mapas armados en memoria
//!   (tests, labs, ASCII); el acceso es un índice directo.
//! - **Por chunks**: el artefacto vive en disco o en un `Arc<[u8]>`
//!   en memoria y los chunks decodificados entran por una caché
//!   acotada con desalojo de reloj (segunda oportunidad). Abrir valida
//!   todos los bloques RLE sin expandirlos (costo O(artefacto), no
//!   O(celdas)) y junta los IDs presentes; después, leer un chunk solo
//!   puede fallar si la fuente cambia o falla la IO, y eso es un panic
//!   con contexto (fail-fast deliberado: sustituir tiles en silencio
//!   corrompería la simulación), no un tile inventado. La caché nunca
//!   cambia resultados, solo memoria y tiempo: el mismo mapa responde
//!   igual con cualquier capacidad. La fuente en memoria conserva el
//!   artefacto codificado entero (no es streaming total): la caché
//!   acota los chunks decodificados.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::ensure;
use formato_mapa::{Cabecera, FLAG_SOLIDO, Lector};

/// Chunks residentes por defecto con chunk canónico de 32 (cada uno
/// son 2 KB de IDs): ~512 KB de tiles calientes. Con chunks más
/// grandes la capacidad baja para conservar el presupuesto.
pub const CAPACIDAD_CACHE_DEFECTO: usize = 256;

pub struct Mapa {
    ancho: i32,
    alto: i32,
    estratos_n: usize,
    respaldo: Respaldo,
}

enum Respaldo {
    // En producción solo se construye `Chunks`; el denso vive en
    // tests/labs en memoria, pero la API es la misma.
    #[cfg_attr(not(test), allow(dead_code))]
    Denso(Denso),
    Chunks(Box<Chunks>),
}

struct Denso {
    /// Un plano completo por estrato, de abajo arriba.
    estratos: Vec<Vec<u16>>,
    solidos: Vec<bool>,
    /// Sólidos por capa derivados del catálogo (M107, modo Z): un
    /// plano por estrato. Vacío = no derivado; `es_solida_en` cae
    /// entonces a la cima legacy.
    solidos_capa: Vec<Vec<bool>>,
}

/// Edición runtime sobre el artefacto (M89): el `.map.bin` es
/// estático, así que `reemplazar_tile_en` anota aquí y la lectura lo
/// aplica encima del chunk. Disperso: solo celdas tocadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Edicion {
    id: u16,
    blocks: bool,
}

#[derive(Debug, Clone)]
enum Origen {
    Archivo(PathBuf),
    /// Bytes embebidos compartidos con el `Lector` (sin copia doble).
    Memoria(Arc<[u8]>),
}

impl PartialEq for Origen {
    fn eq(&self, otro: &Self) -> bool {
        match (self, otro) {
            (Origen::Archivo(a), Origen::Archivo(b)) => a == b,
            (Origen::Memoria(a), Origen::Memoria(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Origen {}

impl std::fmt::Display for Origen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Origen::Archivo(ruta) => write!(f, "{}", ruta.display()),
            Origen::Memoria(_) => f.write_str("mapa en memoria"),
        }
    }
}

struct Chunks {
    origen: Origen,
    cabecera: Cabecera,
    lector: Arc<Mutex<Lector>>,
    cache: Arc<RwLock<CacheChunks>>,
    capacidad: usize,
    /// IDs de tile usados en todo el mapa, juntados al validar.
    ids_presentes: Arc<[u16]>,
    /// `blocks` por ID de tile tras `derivar_solidos_capa` (M107):
    /// 64 KB fijos en vez de un plano denso por capa. `None` = sin
    /// derivar, toda capa cae a los flags de la cima.
    blocks_derivados: Option<Arc<[bool; 65536]>>,
    ediciones: HashMap<(u16, i32, i32), Edicion>,
}

#[derive(Clone)]
enum DatosChunk {
    Tiles(Arc<[u16]>),
    Flags(Arc<[bool]>),
}

/// Clave de chunk: `(es_flags, estrato, cx, cy)`.
type ClaveChunk = (bool, usize, u32, u32);

struct EntradaCache {
    datos: DatosChunk,
    /// Bit de segunda oportunidad del reloj: el hit lo marca sin lock
    /// exclusivo; el desalojo lo consume al dar la vuelta.
    usado: AtomicBool,
}

struct CacheChunks {
    entradas: HashMap<ClaveChunk, EntradaCache>,
    /// Orden de reloj (FIFO con segunda oportunidad). Evita el
    /// `min_by_key` lineal sobre toda la caché al desalojar.
    orden: VecDeque<ClaveChunk>,
    /// Memo del último chunk tocado: el acceso por celda es caliente
    /// y casi siempre repite chunk (LOS, A*, colisión por ejes), así
    /// que el hit común no paga ni el hash.
    memo: Option<(ClaveChunk, DatosChunk)>,
}

impl CacheChunks {
    fn nueva() -> Self {
        Self {
            entradas: HashMap::new(),
            orden: VecDeque::new(),
            memo: None,
        }
    }
}

impl Clone for Mapa {
    fn clone(&self) -> Self {
        let respaldo = match &self.respaldo {
            Respaldo::Denso(d) => Respaldo::Denso(Denso {
                estratos: d.estratos.clone(),
                solidos: d.solidos.clone(),
                solidos_capa: d.solidos_capa.clone(),
            }),
            // El clon comparte lector y caché (son solo lectura del
            // archivo) pero copia las ediciones: editar un clon no
            // toca al original, igual que con el respaldo denso.
            Respaldo::Chunks(a) => Respaldo::Chunks(Box::new(Chunks {
                origen: a.origen.clone(),
                cabecera: a.cabecera,
                lector: Arc::clone(&a.lector),
                cache: Arc::clone(&a.cache),
                capacidad: a.capacidad,
                ids_presentes: Arc::clone(&a.ids_presentes),
                blocks_derivados: a.blocks_derivados.clone(),
                ediciones: a.ediciones.clone(),
            })),
        };
        Self {
            ancho: self.ancho,
            alto: self.alto,
            estratos_n: self.estratos_n,
            respaldo,
        }
    }
}

impl PartialEq for Mapa {
    /// Igualdad de contenido declarado, no de caché: dos mapas de
    /// archivo son iguales si apuntan al mismo artefacto con las
    /// mismas ediciones y derivación, residan los chunks que residan.
    fn eq(&self, otro: &Self) -> bool {
        if self.ancho != otro.ancho
            || self.alto != otro.alto
            || self.estratos_n != otro.estratos_n
        {
            return false;
        }
        match (&self.respaldo, &otro.respaldo) {
            (Respaldo::Denso(a), Respaldo::Denso(b)) => {
                a.estratos == b.estratos
                    && a.solidos == b.solidos
                    && a.solidos_capa == b.solidos_capa
            }
            (Respaldo::Chunks(a), Respaldo::Chunks(b)) => {
                a.origen == b.origen
                    && a.cabecera == b.cabecera
                    && a.ediciones == b.ediciones
                    && match (&a.blocks_derivados, &b.blocks_derivados) {
                        (None, None) => true,
                        (Some(x), Some(y)) => x == y,
                        _ => false,
                    }
            }
            _ => false,
        }
    }
}

impl Eq for Mapa {}

impl std::fmt::Debug for Mapa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Mapa");
        d.field("ancho", &self.ancho)
            .field("alto", &self.alto)
            .field("estratos", &self.estratos_n);
        match &self.respaldo {
            Respaldo::Denso(_) => d.field("respaldo", &"denso"),
            Respaldo::Chunks(a) => d
                .field("respaldo", &"chunks")
                .field("origen", &a.origen)
                .field("chunks_residentes", &self.chunks_residentes()),
        };
        d.finish()
    }
}

impl Mapa {
    /// Adaptador solo de tests: el texto de autoría vive en
    /// `mapa-mvsr`; el motor de producción no conoce `char`.
    #[cfg(test)]
    pub fn desde_texto(fuente: &str, solidos: &str) -> anyhow::Result<Self> {
        let bloquea: Vec<char> = solidos.chars().filter(|c| !c.is_whitespace()).collect();
        let normalizada = fuente.replace("\r\n", "\n");
        ensure!(!normalizada.contains('\r'), "mapa con CR suelto: usa UTF-8 LF");
        let lineas: Vec<&str> = normalizada.lines().collect();
        ensure!(!lineas.is_empty(), "mapa vacío");
        let ancho = lineas[0].chars().count();
        ensure!(ancho >= 1, "mapa sin ancho");
        let alto = lineas.len() as i32;
        let mut ids = Vec::with_capacity(ancho * lineas.len());
        let mut celdas = Vec::with_capacity(ancho * lineas.len());
        for linea in &lineas {
            ensure!(
                linea.chars().count() == ancho,
                "fila con ancho {} distinto de {ancho}: '{}'",
                linea.chars().count(),
                linea
            );
            for glifo in linea.chars() {
                let solida = bloquea.contains(&glifo);
                ids.push(if solida { 1 } else { 0 });
                celdas.push(solida);
            }
        }
        Ok(Self {
            ancho: ancho as i32,
            alto,
            estratos_n: 1,
            respaldo: Respaldo::Denso(Denso {
                estratos: vec![ids],
                solidos: celdas,
                solidos_capa: Vec::new(),
            }),
        })
    }

    /// Solo tests: arma un mapa apilado desde planos ya resueltos, de
    /// abajo arriba. El plano de bloqueo es el de la cima.
    #[cfg(test)]
    pub(crate) fn desde_planos(
        ancho: i32,
        alto: i32,
        estratos: Vec<Vec<u16>>,
        solidos: Vec<bool>,
    ) -> Self {
        assert!(ancho > 0 && alto > 0, "mapa sin dimensiones");
        let total = ancho as usize * alto as usize;
        assert!(!estratos.is_empty(), "mapa sin estratos");
        assert!(
            estratos.iter().all(|plano| plano.len() == total),
            "plano de tamaño distinto"
        );
        assert_eq!(solidos.len(), total, "flags de tamaño distinto");
        Self {
            ancho,
            alto,
            estratos_n: estratos.len(),
            respaldo: Respaldo::Denso(Denso {
                estratos,
                solidos,
                solidos_capa: Vec::new(),
            }),
        }
    }

    /// Abre el artefacto binario sin expandirlo: valida todos los
    /// bloques RLE en orden (sin materializar celdas) y deja los
    /// tiles tras la caché de chunks. Sin fallback de texto: si falta
    /// el `.map.bin`, el error debe mandar a compilarlo.
    pub fn desde_binario(ruta: &Path) -> anyhow::Result<Self> {
        Self::desde_binario_con_capacidad(ruta, None)
    }

    /// El mismo artefacto binario desde memoria (driver WASM sin
    /// filesystem): misma validación y caché de chunks que archivo.
    /// Los bytes codificados quedan residentes compartidos con el
    /// lector; la caché acota los chunks decodificados.
    pub fn desde_binario_bytes(bytes: &[u8]) -> anyhow::Result<Self> {
        Self::desde_binario_bytes_con_capacidad(bytes, None)
    }

    fn desde_binario_bytes_con_capacidad(
        bytes: &[u8],
        capacidad: Option<usize>,
    ) -> anyhow::Result<Self> {
        let bytes: Arc<[u8]> = bytes.into();
        let lector = Lector::desde_bytes(Arc::clone(&bytes))?;
        Self::desde_lector(lector, Origen::Memoria(bytes), capacidad)
    }

    /// Igual que `desde_binario`, con capacidad de caché explícita en
    /// chunks residentes (tiles y flags comparten presupuesto).
    pub fn desde_binario_con_capacidad(
        ruta: &Path,
        capacidad: Option<usize>,
    ) -> anyhow::Result<Self> {
        let lector = Lector::abrir(ruta)?;
        Self::desde_lector(lector, Origen::Archivo(ruta.to_path_buf()), capacidad)
    }

    fn desde_lector(
        mut lector: Lector,
        origen: Origen,
        capacidad: Option<usize>,
    ) -> anyhow::Result<Self> {
        let cabecera = *lector.cabecera();
        ensure!(cabecera.ancho <= i32::MAX as u32, "ancho de mapa fuera de i32");
        ensure!(cabecera.alto <= i32::MAX as u32, "alto de mapa fuera de i32");
        let mut presentes = [false; 65536];
        lector.validar_todo(&mut presentes)?;
        let ids_presentes: Vec<u16> = (0..=u16::MAX)
            .filter(|id| presentes[*id as usize])
            .collect();
        let capacidad = capacidad
            .unwrap_or_else(|| {
                // Presupuesto ~512 KB de IDs calientes: con chunk 32
                // son 256 chunks; chunk 256 baja a 8 (1 MB).
                let celdas = (cabecera.chunk as usize).pow(2).max(1);
                (CAPACIDAD_CACHE_DEFECTO * 1024 / celdas).clamp(8, CAPACIDAD_CACHE_DEFECTO)
            })
            .max(1);
        Ok(Self {
            ancho: cabecera.ancho as i32,
            alto: cabecera.alto as i32,
            estratos_n: cabecera.estratos as usize,
            respaldo: Respaldo::Chunks(Box::new(Chunks {
                origen,
                cabecera,
                lector: Arc::new(Mutex::new(lector)),
                cache: Arc::new(RwLock::new(CacheChunks::nueva())),
                capacidad,
                ids_presentes: ids_presentes.into(),
                blocks_derivados: None,
                ediciones: HashMap::new(),
            })),
        })
    }

    /// Chunks residentes en la caché (0 en respaldo denso, que no
    /// tiene caché: tiene el mapa entero). Para tests y diagnóstico.
    pub fn chunks_residentes(&self) -> usize {
        match &self.respaldo {
            Respaldo::Denso(_) => 0,
            Respaldo::Chunks(a) => {
                a.cache.read().expect("caché de chunks").entradas.len()
            }
        }
    }

    /// Capacidad de la caché en chunks (0 en respaldo denso).
    pub fn capacidad_cache(&self) -> usize {
        match &self.respaldo {
            Respaldo::Denso(_) => 0,
            Respaldo::Chunks(a) => a.capacidad,
        }
    }

    /// Chunk de tiles de un estrato, de caché o de la fuente. El
    /// artefacto ya se validó al abrir: un fallo aquí es IO en
    /// caliente (fuente cambiada o disco caído) y explota con
    /// contexto en vez de inventar tiles.
    fn chunk_tiles(&self, a: &Chunks, estrato: usize, cx: u32, cy: u32) -> Arc<[u16]> {
        match self.chunk(a, (false, estrato, cx, cy)) {
            DatosChunk::Tiles(datos) => datos,
            DatosChunk::Flags(_) => unreachable!("clave de tiles con datos de flags"),
        }
    }

    fn chunk_flags(&self, a: &Chunks, cx: u32, cy: u32) -> Arc<[bool]> {
        match self.chunk(a, (true, 0, cx, cy)) {
            DatosChunk::Flags(datos) => datos,
            DatosChunk::Tiles(_) => unreachable!("clave de flags con datos de tiles"),
        }
    }

    fn chunk(&self, a: &Chunks, clave: ClaveChunk) -> DatosChunk {
        // Fast path: solo lock compartido y un store atómico en el
        // bit de uso. El acceso caliente de tiles no bloquea a otros
        // lectores ni actualiza estructuras de orden.
        {
            let cache = a.cache.read().expect("caché de chunks");
            if let Some((memo_clave, datos)) = &cache.memo {
                if *memo_clave == clave {
                    if let Some(entrada) = cache.entradas.get(&clave) {
                        entrada.usado.store(true, Ordering::Relaxed);
                    }
                    return datos.clone();
                }
            }
            if let Some(entrada) = cache.entradas.get(&clave) {
                entrada.usado.store(true, Ordering::Relaxed);
                return entrada.datos.clone();
            }
        }
        // Miss: leer de la fuente sin retener la caché (evita bloquear
        // hits mientras se decodifica un chunk).
        let (es_flags, estrato, cx, cy) = clave;
        let datos = {
            let mut lector = a.lector.lock().expect("lector de mapa");
            if es_flags {
                let crudos = lector.leer_flags(cx, cy).unwrap_or_else(|e| {
                    panic!(
                        "leyendo chunk de flags ({cx},{cy}) de {}: {e:#}",
                        a.origen
                    )
                });
                DatosChunk::Flags(
                    crudos
                        .iter()
                        .map(|f| f & FLAG_SOLIDO != 0)
                        .collect::<Vec<_>>()
                        .into(),
                )
            } else {
                let crudos = lector.leer_tiles(estrato, cx, cy).unwrap_or_else(|e| {
                    panic!(
                        "leyendo chunk de tiles ({cx},{cy}) estrato {estrato} de {}: {e:#}",
                        a.origen
                    )
                });
                DatosChunk::Tiles(crudos.into())
            }
        };
        let mut cache = a.cache.write().expect("caché de chunks");
        // Otro hilo pudo insertar el mismo chunk mientras se leía.
        let existente = cache.entradas.get_mut(&clave).map(|entrada| {
            entrada.usado.store(true, Ordering::Relaxed);
            entrada.datos.clone()
        });
        if let Some(existente) = existente {
            cache.memo = Some((clave, existente.clone()));
            return existente;
        }
        while cache.entradas.len() >= a.capacidad {
            let Some(victima) = cache.orden.pop_front() else {
                break;
            };
            let Some(entrada) = cache.entradas.get(&victima) else {
                continue;
            };
            if entrada.usado.swap(false, Ordering::Relaxed) {
                cache.orden.push_back(victima);
            } else {
                cache.entradas.remove(&victima);
                if cache.memo.as_ref().is_some_and(|(clave, _)| *clave == victima) {
                    cache.memo = None;
                }
            }
        }
        cache.entradas.insert(
            clave,
            EntradaCache {
                datos: datos.clone(),
                usado: AtomicBool::new(true),
            },
        );
        cache.orden.push_back(clave);
        cache.memo = Some((clave, datos.clone()));
        datos
    }

    /// Posición dentro de su chunk: `(cx, cy, índice en el chunk)`.
    fn en_chunk(a: &Chunks, x: i32, y: i32) -> (u32, u32, usize) {
        let lado = a.cabecera.chunk as i32;
        let (cx, cy) = (x / lado, y / lado);
        let ancho_chunk = a.cabecera.ancho_de_chunk(cx as u32) as usize;
        let indice = (y - cy * lado) as usize * ancho_chunk + (x - cx * lado) as usize;
        (cx as u32, cy as u32, indice)
    }

    fn edicion(a: &Chunks, entrada: usize, x: i32, y: i32) -> Option<Edicion> {
        if a.ediciones.is_empty() {
            return None;
        }
        a.ediciones.get(&(entrada as u16, x, y)).copied()
    }

    /// Plano de sólidos de la cima, solo en respaldo denso. En
    /// archivo devuelve vacío: quien necesite la cima celda a celda
    /// usa `es_solida`/`recorrer_cima`, no un slice del mapa entero.
    pub(crate) fn solidos(&self) -> &[bool] {
        match &self.respaldo {
            Respaldo::Denso(d) => &d.solidos,
            Respaldo::Chunks(_) => &[],
        }
    }

    /// Fuera del mapa bloquea: la ciudad es finita, no un plano infinito.
    pub fn es_solida(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.ancho || y >= self.alto {
            return true;
        }
        match &self.respaldo {
            Respaldo::Denso(d) => d.solidos[(y * self.ancho + x) as usize],
            Respaldo::Chunks(a) => self.solida_chunks(a, x, y),
        }
    }

    /// Sólido de la cima en respaldo archivo: edición runtime de la
    /// cima si la hay, si no el flag del chunk (sin plano de flags,
    /// nada bloquea, igual que el denso histórico).
    fn solida_chunks(&self, a: &Chunks, x: i32, y: i32) -> bool {
        if let Some(edicion) = Self::edicion(a, self.estratos_n - 1, x, y) {
            return edicion.blocks;
        }
        if a.cabecera.flags == 0 {
            return false;
        }
        let (cx, cy, indice) = Self::en_chunk(a, x, y);
        self.chunk_flags(a, cx, cy)[indice]
    }

    /// Sólido en una capa concreta (M107): fuera del mapa **o de la
    /// pila vertical** bloquea. Sin derivar (mapas legacy/tests), toda
    /// capa cae al plano de la cima de siempre: en modo pila la única
    /// física que existe es la cima, y preguntar por otra capa ahí
    /// responde lo mismo que preguntar por ella, no «vacío».
    pub fn es_solida_en(&self, x: i32, y: i32, capa: usize) -> bool {
        if x < 0 || y < 0 || x >= self.ancho || y >= self.alto || capa >= self.estratos_n {
            return true;
        }
        match &self.respaldo {
            Respaldo::Denso(d) => {
                let indice = (y * self.ancho + x) as usize;
                if let Some(plano) = d.solidos_capa.get(capa) {
                    return plano[indice];
                }
                d.solidos[indice]
            }
            Respaldo::Chunks(a) => {
                let cima = self.estratos_n - 1;
                if capa == cima {
                    return self.solida_chunks(a, x, y);
                }
                match &a.blocks_derivados {
                    // Derivado: manda `blocks` del tile efectivo de
                    // esa capa (edición incluida vía `tile_id`).
                    Some(blocks) => {
                        let id = self.tile_id(x, y, capa).unwrap_or(0);
                        id != 0 && blocks[id as usize]
                    }
                    None => self.solida_chunks(a, x, y),
                }
            }
        }
    }

    /// Deriva los sólidos por capa desde el catálogo (M107): la cima
    /// conserva el plano de flags del binario —es la misma información
    /// que `blocks` de la cima— y cada capa inferior lee `blocks` del
    /// tile de esa celda en su plano de IDs. Los dominios de paso no
    /// entran aquí: `pasa` los resuelve por máscara en su capa.
    pub fn derivar_solidos_capa(&mut self, catalogo: &crate::tile::TileCatalog) {
        match &mut self.respaldo {
            Respaldo::Denso(d) => {
                let total = d.solidos.len();
                let cima = d.estratos.len().saturating_sub(1);
                let mut planos = Vec::with_capacity(d.estratos.len());
                for (capa, ids) in d.estratos.iter().enumerate() {
                    if capa == cima {
                        planos.push(d.solidos.clone());
                    } else {
                        planos.push(
                            ids.iter()
                                .map(|id| {
                                    *id != 0
                                        && catalogo
                                            .get(id)
                                            .map(|def| def.blocks)
                                            .unwrap_or(false)
                                })
                                .collect(),
                        );
                    }
                }
                debug_assert_eq!(planos.len(), d.estratos.len());
                debug_assert!(planos.iter().all(|p| p.len() == total));
                d.solidos_capa = planos;
            }
            // En archivo no se materializa ningún plano: se guarda
            // `blocks` por ID y `es_solida_en` lo cruza con el tile
            // del chunk al vuelo. Mismo resultado, 64 KB fijos.
            Respaldo::Chunks(a) => {
                let mut blocks = [false; 65536];
                for (id, def) in catalogo {
                    blocks[*id as usize] = def.blocks;
                }
                a.blocks_derivados = Some(Arc::new(blocks));
            }
        }
    }

    pub fn ancho(&self) -> i32 {
        self.ancho
    }

    pub fn alto(&self) -> i32 {
        self.alto
    }

    /// Cantidad de estratos de profundidad (1 = mapa plano).
    pub fn estratos(&self) -> usize {
        self.estratos_n
    }

    /// ID de tile en `(x,y,estrato)`; fuera del mapa o estrato = `None`.
    pub fn tile_id(&self, x: i32, y: i32, estrato: usize) -> Option<u16> {
        if x < 0 || y < 0 || x >= self.ancho || y >= self.alto || estrato >= self.estratos_n {
            return None;
        }
        match &self.respaldo {
            Respaldo::Denso(d) => d.estratos[estrato]
                .get((y * self.ancho + x) as usize)
                .copied(),
            Respaldo::Chunks(a) => {
                if let Some(edicion) = Self::edicion(a, estrato, x, y) {
                    return Some(edicion.id);
                }
                let (cx, cy, indice) = Self::en_chunk(a, x, y);
                Some(self.chunk_tiles(a, estrato, cx, cy)[indice])
            }
        }
    }

    /// Tile en una capa con `(x, y, capa)` ya validados por el
    /// llamador (ruta caliente de `pasa_en`/`ve_en`): sin chequeos de
    /// límites ni división por el ancho.
    #[inline]
    pub(crate) fn tile_id_en(&self, capa: usize, x: i32, y: i32) -> u16 {
        match &self.respaldo {
            Respaldo::Denso(d) => d.estratos[capa][(y * self.ancho + x) as usize],
            Respaldo::Chunks(_) => self.tile_id(x, y, capa).unwrap_or(0),
        }
    }

    /// Acceso por índice row-major ya validado por el llamador.
    #[inline]
    pub(crate) fn tile_id_en_capa_por_indice(&self, capa: usize, indice: usize) -> u16 {
        match &self.respaldo {
            Respaldo::Denso(d) => d.estratos[capa][indice],
            Respaldo::Chunks(_) => {
                let ancho = self.ancho as usize;
                self.tile_id_en(capa, (indice % ancho) as i32, (indice / ancho) as i32)
            }
        }
    }

    /// ID visible en la cima de la pila; fuera del mapa = `None`.
    pub fn tile_id_superior(&self, x: i32, y: i32) -> Option<u16> {
        self.tile_id(x, y, self.estratos_n.checked_sub(1)?)
    }

    /// Plano de IDs de la cima, solo en respaldo denso. En archivo es
    /// `None`: los barridos de mapa completo no existen ahí, se
    /// recorre por chunks (`recorrer_capa`) o se consulta por celda.
    pub(crate) fn capa_superior(&self) -> Option<&[u16]> {
        match &self.respaldo {
            Respaldo::Denso(d) => d.estratos.last().map(|plano| plano.as_slice()),
            Respaldo::Chunks(_) => None,
        }
    }

    /// IDs presentes en todos los estratos, para validar el catálogo
    /// al cargar. En archivo salen de la validación de apertura, sin
    /// barrer celdas; en denso se recorren los planos.
    pub(crate) fn ids(&self) -> Box<dyn Iterator<Item = u16> + '_> {
        match &self.respaldo {
            Respaldo::Denso(d) => Box::new(d.estratos.iter().flatten().copied()),
            Respaldo::Chunks(a) => Box::new(a.ids_presentes.iter().copied()),
        }
    }

    /// Recorre una capa celda a celda en orden de chunks (en denso,
    /// orden de filas): cada chunk se lee una vez y la memoria queda
    /// acotada por la caché. Para validaciones de carga que por
    /// semántica tienen que ver cada celda sin materializar el mapa.
    pub(crate) fn recorrer_capa<F>(&self, capa: usize, mut f: F) -> anyhow::Result<()>
    where
        F: FnMut(i32, i32, u16) -> anyhow::Result<()>,
    {
        if capa >= self.estratos_n {
            return Ok(());
        }
        match &self.respaldo {
            Respaldo::Denso(d) => {
                for y in 0..self.alto {
                    for x in 0..self.ancho {
                        f(x, y, d.estratos[capa][(y * self.ancho + x) as usize])?;
                    }
                }
            }
            Respaldo::Chunks(a) => {
                let lado = a.cabecera.chunk as i32;
                for cy in 0..a.cabecera.chunks_y() {
                    for cx in 0..a.cabecera.chunks_x() {
                        let datos = self.chunk_tiles(a, capa, cx, cy);
                        let ancho_chunk = a.cabecera.ancho_de_chunk(cx) as i32;
                        let alto_chunk = a.cabecera.alto_de_chunk(cy) as i32;
                        for dy in 0..alto_chunk {
                            for dx in 0..ancho_chunk {
                                let (x, y) = (cx as i32 * lado + dx, cy as i32 * lado + dy);
                                let id = match Self::edicion(a, capa, x, y) {
                                    Some(edicion) => edicion.id,
                                    None => datos[(dy * ancho_chunk + dx) as usize],
                                };
                                f(x, y, id)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Recorre la cima con su sólido: `(x, y, id, solida)` por celda,
    /// en orden de chunks en archivo. Ver `recorrer_capa`.
    pub(crate) fn recorrer_cima<F>(&self, mut f: F) -> anyhow::Result<()>
    where
        F: FnMut(i32, i32, u16, bool) -> anyhow::Result<()>,
    {
        let cima = self.estratos_n - 1;
        match &self.respaldo {
            Respaldo::Denso(d) => {
                for y in 0..self.alto {
                    for x in 0..self.ancho {
                        let indice = (y * self.ancho + x) as usize;
                        f(x, y, d.estratos[cima][indice], d.solidos[indice])?;
                    }
                }
            }
            Respaldo::Chunks(a) => {
                let lado = a.cabecera.chunk as i32;
                for cy in 0..a.cabecera.chunks_y() {
                    for cx in 0..a.cabecera.chunks_x() {
                        let tiles = self.chunk_tiles(a, cima, cx, cy);
                        let flags = if a.cabecera.flags > 0 {
                            Some(self.chunk_flags(a, cx, cy))
                        } else {
                            None
                        };
                        let ancho_chunk = a.cabecera.ancho_de_chunk(cx) as i32;
                        let alto_chunk = a.cabecera.alto_de_chunk(cy) as i32;
                        for dy in 0..alto_chunk {
                            for dx in 0..ancho_chunk {
                                let (x, y) = (cx as i32 * lado + dx, cy as i32 * lado + dy);
                                let indice = (dy * ancho_chunk + dx) as usize;
                                let (id, solida) =
                                    match Self::edicion(a, cima, x, y) {
                                        Some(edicion) => (edicion.id, edicion.blocks),
                                        None => (
                                            tiles[indice],
                                            flags.as_ref().is_some_and(|f| f[indice]),
                                        ),
                                    };
                                f(x, y, id, solida)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Reemplaza una entrada de la pila (M89). El plano de colisión
    /// solo cambia si la entrada es la cima: la física sigue leyendo
    /// arriba. En archivo queda como edición dispersa sobre el chunk.
    pub(crate) fn reemplazar_tile_en(
        &mut self,
        x: i32,
        y: i32,
        entrada: u16,
        id: u16,
        blocks: bool,
    ) -> bool {
        if x < 0 || y < 0 || x >= self.ancho || y >= self.alto {
            return false;
        }
        if entrada as usize >= self.estratos_n {
            return false;
        }
        match &mut self.respaldo {
            Respaldo::Denso(d) => {
                let indice = (y * self.ancho + x) as usize;
                let Some(celda) = d
                    .estratos
                    .get_mut(entrada as usize)
                    .and_then(|plano| plano.get_mut(indice))
                else {
                    return false;
                };
                *celda = id;
                if entrada as usize == d.estratos.len() - 1 {
                    d.solidos[indice] = blocks;
                }
                // En modo Z el plano derivado de esa capa sigue al
                // tile nuevo; sin derivar, las capas inferiores no
                // tienen plano que seguir.
                if let Some(plano) = d.solidos_capa.get_mut(entrada as usize) {
                    plano[indice] = blocks;
                }
                true
            }
            Respaldo::Chunks(a) => {
                a.ediciones.insert((entrada, x, y), Edicion { id, blocks });
                true
            }
        }
    }

    /// A* determinista 4-vecinos (M79 C2). Devuelve las celdas desde
    /// `desde` hasta `hasta`, ambas incluidas; `None` si no hay paso o
    /// un extremo es sólido. Coste 1 por celda; desempate por
    /// `(f, índice)` para que dos corridas elijan el mismo camino.
    /// A* con la colisión del mapa (`FLAG_SOLIDO`); camino legacy.
    pub fn camino_astar(
        &self,
        desde: (i32, i32),
        hasta: (i32, i32),
    ) -> Option<Vec<(i32, i32)>> {
        self.camino_astar_con(desde, hasta, |x, y| !self.es_solida(x, y))
    }

    /// A* con un predicado de paso por celda (M88): el llamador decide
    /// (dominios del cuerpo). El predicado solo se consulta dentro del
    /// mapa; fuera de rango no hay camino.
    pub fn camino_astar_con<P>(
        &self,
        desde: (i32, i32),
        hasta: (i32, i32),
        pasa: P,
    ) -> Option<Vec<(i32, i32)>>
    where
        P: Fn(i32, i32) -> bool,
    {
        self.camino_astar_ponderado_con(desde, hasta, pasa, |_, _| 1, 1)
    }

    /// A* ponderado: `costo(x, y)` es lo que cuesta ENTRAR en la
    /// celda (≥ `costo_minimo` para que la heurística Manhattan sea
    /// admisible). Delega en la misma búsqueda; con coste uniforme
    /// reproduce `camino_astar_con` exacto.
    pub fn camino_astar_ponderado_con<P, C>(
        &self,
        desde: (i32, i32),
        hasta: (i32, i32),
        pasa: P,
        costo: C,
        costo_minimo: u32,
    ) -> Option<Vec<(i32, i32)>>
    where
        P: Fn(i32, i32) -> bool,
        C: Fn(i32, i32) -> u32,
    {
        let dentro = |x: i32, y: i32| x >= 0 && y >= 0 && x < self.ancho && y < self.alto;
        if !dentro(desde.0, desde.1)
            || !dentro(hasta.0, hasta.1)
            || !pasa(desde.0, desde.1)
            || !pasa(hasta.0, hasta.1)
        {
            return None;
        }
        let indice = |x: i32, y: i32| (y * self.ancho + x) as usize;
        let costo_minimo = costo_minimo.max(1);
        let heuristica = |x: i32, y: i32| {
            ((x - hasta.0).abs() + (y - hasta.1).abs()) as u32 * costo_minimo
        };
        let inicio = indice(desde.0, desde.1);
        let meta = indice(hasta.0, hasta.1);
        // Mapas dispersos: en mapas grandes (1M celdas) el A* suele
        // explorar unas decenas de nodos; dos vectores densos de 1M
        // costaban más en ponerse a cero que la búsqueda entera.
        let mut g: HashMap<usize, u32> = HashMap::new();
        let mut previo: HashMap<usize, usize> = HashMap::new();
        let mut cola: BinaryHeap<Reverse<(u32, u32, i32, i32)>> = BinaryHeap::new();
        g.insert(inicio, 0);
        cola.push(Reverse((
            heuristica(desde.0, desde.1),
            inicio as u32,
            desde.0,
            desde.1,
        )));
        while let Some(Reverse((f, _, x, y))) = cola.pop() {
            let i = indice(x, y);
            if i == meta {
                break;
            }
            let g_i = g.get(&i).copied().unwrap_or(u32::MAX);
            if f > g_i + heuristica(x, y) {
                continue;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if !dentro(nx, ny) || !pasa(nx, ny) {
                    continue;
                }
                let ni = indice(nx, ny);
                let ng = g_i.saturating_add(costo(nx, ny));
                let g_ni = g.get(&ni).copied().unwrap_or(u32::MAX);
                if ng < g_ni {
                    g.insert(ni, ng);
                    previo.insert(ni, i);
                    cola.push(Reverse((
                        ng.saturating_add(heuristica(nx, ny)),
                        ni as u32,
                        nx,
                        ny,
                    )));
                }
            }
        }
        if g.get(&meta).copied().unwrap_or(u32::MAX) == u32::MAX {
            return None;
        }
        let mut celdas = Vec::new();
        let mut actual = meta;
        loop {
            celdas.push(actual);
            if actual == inicio {
                break;
            }
            actual = *previo.get(&actual)?;
        }
        celdas.reverse();
        Some(
            celdas
                .into_iter()
                .map(|i| {
                    let i = i as i32;
                    (i % self.ancho, i / self.ancho)
                })
                .collect(),
        )
    }

    /// A* 3D de rejilla (M107): nodos `(x, y, z)`; laterales en la misma
    /// capa y verticales en la misma `(x, y)` cuando `cruza(x, y, z)`
    /// abre el borde entre `z` y `z+1`. Coste 1 por paso (lateral o
    /// vertical); desempate por `(f, índice)` como el 2D, para que dos
    /// corridas elijan el mismo camino. `pasa` decide cada nodo; el
    /// origen se exime siempre (puede pararse sobre lo que sea).
    pub fn camino_astar_3d<P, F>(
        &self,
        desde: (i32, i32, i32),
        hasta: (i32, i32, i32),
        pasa: P,
        cruza: F,
    ) -> Option<Vec<(i32, i32, i32)>>
    where
        P: Fn(i32, i32, i32) -> bool,
        F: Fn(i32, i32, i32) -> bool,
    {
        let dentro = |x: i32, y: i32, z: i32| {
            x >= 0 && y >= 0 && x < self.ancho && y < self.alto && z >= 0 && (z as usize) < self.estratos_n
        };
        if !dentro(desde.0, desde.1, desde.2)
            || !dentro(hasta.0, hasta.1, hasta.2)
            || !pasa(hasta.0, hasta.1, hasta.2)
        {
            return None;
        }
        let indice = |x: i32, y: i32, z: i32| {
            ((z as usize) * (self.alto as usize) + y as usize) * (self.ancho as usize) + x as usize
        };
        let heuristica = |x: i32, y: i32, z: i32| {
            ((x - hasta.0).abs() + (y - hasta.1).abs() + (z - hasta.2).abs()) as u32
        };
        let inicio = indice(desde.0, desde.1, desde.2);
        let meta = indice(hasta.0, hasta.1, hasta.2);
        // Disperso como el 2D: en un mapa gigante dos vectores densos
        // por capa costaban más que la búsqueda entera. El desempate
        // del heap `(f, índice)` no cambia: mismo camino elegido.
        let mut g: HashMap<usize, u32> = HashMap::new();
        let mut previo: HashMap<usize, usize> = HashMap::new();
        let mut cola: BinaryHeap<Reverse<(u32, u32, i32, i32, i32)>> = BinaryHeap::new();
        g.insert(inicio, 0);
        cola.push(Reverse((heuristica(desde.0, desde.1, desde.2), inicio as u32, desde.0, desde.1, desde.2)));
        while let Some(Reverse((f, _, x, y, z))) = cola.pop() {
            let i = indice(x, y, z);
            if i == meta {
                break;
            }
            let g_i = g.get(&i).copied().unwrap_or(u32::MAX);
            if f > g_i + heuristica(x, y, z) {
                continue;
            }
            let mut vecinos: Vec<(i32, i32, i32)> = Vec::with_capacity(6);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                vecinos.push((x + dx, y + dy, z));
            }
            if z + 1 < self.estratos_n as i32 && cruza(x, y, z) {
                vecinos.push((x, y, z + 1));
            }
            if z > 0 && cruza(x, y, z - 1) {
                vecinos.push((x, y, z - 1));
            }
            for (nx, ny, nz) in vecinos {
                if !dentro(nx, ny, nz) {
                    continue;
                }
                let es_origen = (nx, ny, nz) == desde;
                if !es_origen && !pasa(nx, ny, nz) {
                    continue;
                }
                let ni = indice(nx, ny, nz);
                let ng = g_i.saturating_add(1);
                if ng < g.get(&ni).copied().unwrap_or(u32::MAX) {
                    g.insert(ni, ng);
                    previo.insert(ni, i);
                    cola.push(Reverse((ng.saturating_add(heuristica(nx, ny, nz)), ni as u32, nx, ny, nz)));
                }
            }
        }
        if g.get(&meta).copied().unwrap_or(u32::MAX) == u32::MAX {
            return None;
        }
        let decodificar = |mut i: usize| {
            let x = (i % self.ancho as usize) as i32;
            i /= self.ancho as usize;
            let y = (i % self.alto as usize) as i32;
            let z = (i / self.alto as usize) as i32;
            (x, y, z)
        };
        let mut nodos = Vec::new();
        let mut actual = meta;
        loop {
            nodos.push(decodificar(actual));
            if actual == inicio {
                break;
            }
            actual = *previo.get(&actual)?;
        }
        nodos.reverse();
        Some(nodos)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn astar_por_predicado_ignora_los_solidos_del_mapa() {
        let mapa = Mapa::desde_texto("....\n.##.\n....\n", "#").unwrap();
        let recto = mapa
            .camino_astar_con((0, 1), (3, 1), |_, _| true)
            .expect("hay camino");
        assert_eq!(recto, vec![(0, 1), (1, 1), (2, 1), (3, 1)]);
        assert!(mapa.camino_astar((0, 1), (3, 1)).unwrap().len() > 4);
        assert!(
            mapa.camino_astar_con((0, 1), (3, 1), |x, y| (x, y) == (0, 1))
                .is_none(),
            "un predicado que cierra todo no deja avanzar"
        );
        assert!(
            mapa.camino_astar_con((0, 1), (99, 99), |_, _| true)
                .is_none(),
            "fuera del mapa no hay camino"
        );
    }

    #[test]
    fn astar_rodea_el_muro_y_es_determinista() {
        let mapa = Mapa::desde_texto("....\n.##.\n....\n", "#").unwrap();
        let a = mapa.camino_astar((0, 0), (3, 1)).expect("hay camino");
        let b = mapa.camino_astar((0, 0), (3, 1)).expect("hay camino");
        assert_eq!(a, b, "dos corridas eligen el mismo camino");
        assert_eq!(a.first(), Some(&(0, 0)));
        assert_eq!(a.last(), Some(&(3, 1)));
        assert!(a.len() > 4, "rodea el muro: {a:?}");
        assert!(mapa.camino_astar((0, 0), (1, 1)).is_none(), "destino sólido");
        let sin_paso = Mapa::desde_texto("..#..\n..#..\n#####\n", "#").unwrap();
        assert!(sin_paso.camino_astar((1, 0), (3, 0)).is_none(), "sin paso");
    }

    #[test]
    fn cargar_y_bloqueo_afuera_es_solido() {
        let mapa = Mapa::desde_texto(".#.\n...\n", "#").unwrap();
        assert_eq!(mapa.ancho(), 3);
        assert_eq!(mapa.alto(), 2);
        assert!(!mapa.es_solida(0, 0));
        assert!(mapa.es_solida(1, 0));
        assert!(mapa.es_solida(0, -1));
        assert!(mapa.es_solida(3, 5));
    }

    #[test]
    fn filas_desiguales_son_error_duro() {
        assert!(Mapa::desde_texto("..\n...\n", "#").is_err());
        assert!(Mapa::desde_texto("", "#").is_err());
    }

    #[test]
    fn chars_multibyte_cuentan_bien() {
        // Un glifo ancho vale una celda: `chars` ya lo garantiza.
        let mapa = Mapa::desde_texto("░░█\n░░░\n", "█").unwrap();
        assert!(mapa.es_solida(2, 0));
        assert!(!mapa.es_solida(1, 0));
    }

    #[test]
    fn carga_binario_con_ids_y_flags() {
        let bytes = mapa_mvsr::compilar_mapa("#..\n...\n", "#").unwrap();
        let dir = std::env::temp_dir().join(format!("mapa-bin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("x.map.bin");
        std::fs::write(&ruta, bytes).unwrap();
        let mapa = Mapa::desde_binario(&ruta).unwrap();
        assert_eq!(mapa.ancho(), 3);
        assert_eq!(mapa.alto(), 2);
        assert_eq!(mapa.estratos(), 1);
        assert!(mapa.es_solida(0, 0));
        assert!(!mapa.es_solida(1, 0));
        assert!(mapa.tile_id(0, 0, 0).is_some());
        assert!(mapa.tile_id(3, 0, 0).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn astar_3d_sube_solo_donde_el_borde_abre() {
        // Dos plantas abiertas; el borde abre solo en la columna (2,1).
        let mapa = Mapa::desde_planos(
            4,
            3,
            vec![vec![0; 12], vec![0; 12]],
            vec![false; 12],
        );
        let camino = mapa
            .camino_astar_3d((0, 1, 0), (3, 1, 1), |_, _, _| true, |x, y, _| (x, y) == (2, 1))
            .expect("hay camino por la columna abierta");
        assert_eq!(camino.first(), Some(&(0, 1, 0)));
        assert_eq!(camino.last(), Some(&(3, 1, 1)));
        let idx_cambio = camino
            .windows(2)
            .position(|w| w[0].2 != w[1].2)
            .expect("el camino cambia de capa exactamente una vez");
        assert_eq!((camino[idx_cambio].0, camino[idx_cambio].1), (2, 1));
        // Sin ningún borde abierto no hay paso entre plantas.
        assert!(
            mapa.camino_astar_3d((0, 1, 0), (3, 1, 1), |_, _, _| true, |_, _, _| false)
                .is_none()
        );
        // Determinista: la misma búsqueda elige el mismo camino.
        let otra = mapa
            .camino_astar_3d((0, 1, 0), (3, 1, 1), |_, _, _| true, |x, y, _| (x, y) == (2, 1))
            .unwrap();
        assert_eq!(otra, camino);
    }

    #[test]
    fn solidos_por_capa_se_derivan_del_catalogo() {
        // Planta baja con un muro (id 7, blocks) en (1,0); la cima es
        // el plano de flags legacy (todo libre).
        let mut mapa = Mapa::desde_planos(
            3,
            1,
            vec![vec![0, 7, 0], vec![0, 0, 0]],
            vec![false; 3],
        );
        assert!(!mapa.es_solida_en(1, 0, 0), "sin derivar, la inferior no responde");
        let mut catalogo = crate::tile::TileCatalog::new();
        let mut def = crate::TileDef::default();
        def.blocks = true;
        catalogo.insert(7, def);
        mapa.derivar_solidos_capa(&catalogo);
        assert!(mapa.es_solida_en(1, 0, 0), "la inferior deriva del catálogo");
        assert!(!mapa.es_solida_en(1, 0, 1), "la cima conserva sus flags");
        assert!(mapa.es_solida_en(1, 0, 2), "fuera de la pila bloquea");
    }

    /// Escribe un `.map.bin` con el escritor del formato a partir de
    /// planos densos, para comparar respaldos sobre el mismo mapa.
    fn escribir_binario(
        dir: &std::path::Path,
        ancho: u32,
        alto: u32,
        estratos: &[Vec<u16>],
        flags: &[bool],
    ) -> std::path::PathBuf {
        let cabecera =
            formato_mapa::Cabecera::nueva(ancho, alto, 32, estratos.len() as u16, 1).unwrap();
        let mut escritor = formato_mapa::Escritor::nuevo(cabecera);
        let celda = |plano: &[u16], x: u32, y: u32| plano[(y * ancho + x) as usize];
        for (estrato, plano) in estratos.iter().enumerate() {
            for cy in 0..cabecera.chunks_y() {
                for cx in 0..cabecera.chunks_x() {
                    let mut celdas = Vec::new();
                    for dy in 0..cabecera.alto_de_chunk(cy) {
                        for dx in 0..cabecera.ancho_de_chunk(cx) {
                            celdas.push(celda(plano, cx * 32 + dx, cy * 32 + dy));
                        }
                    }
                    escritor.agregar_tiles(estrato, cx, cy, &celdas).unwrap();
                }
            }
        }
        for cy in 0..cabecera.chunks_y() {
            for cx in 0..cabecera.chunks_x() {
                let mut celdas = Vec::new();
                for dy in 0..cabecera.alto_de_chunk(cy) {
                    for dx in 0..cabecera.ancho_de_chunk(cx) {
                        let solida = flags[((cy * 32 + dy) * ancho + cx * 32 + dx) as usize];
                        celdas.push(if solida { formato_mapa::FLAG_SOLIDO } else { 0 });
                    }
                }
                escritor.agregar_flags(cx, cy, &celdas).unwrap();
            }
        }
        let ruta = dir.join("x.map.bin");
        std::fs::write(&ruta, escritor.finalizar().unwrap()).unwrap();
        ruta
    }

    #[test]
    fn streaming_responde_igual_que_el_denso() {
        // La caché con Mutex conserva Send+Sync del Mundo.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Mapa>();
        // 70x40 cruza bordes de chunk (32) con recorte; 3 estratos.
        let (ancho, alto) = (70i32, 40i32);
        let total = (ancho * alto) as usize;
        let mut estratos: Vec<Vec<u16>> = Vec::new();
        for capa in 0..3u16 {
            estratos.push(
                (0..total)
                    .map(|i| {
                        let (x, y) = (i as i32 % ancho, i as i32 / ancho);
                        ((x * 7 + y * 13 + capa as i32 * 29) % 5) as u16
                    })
                    .collect(),
            );
        }
        let flags: Vec<bool> = estratos[2].iter().map(|id| *id == 3).collect();
        let dir = std::env::temp_dir().join(format!("mapa-stream-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = escribir_binario(&dir, ancho as u32, alto as u32, &estratos, &flags);

        // Capacidad mínima a propósito: el desalojo constante no
        // puede cambiar ni una respuesta.
        let mut archivo = Mapa::desde_binario_con_capacidad(&ruta, Some(2)).unwrap();
        let mut denso = Mapa::desde_planos(ancho, alto, estratos, flags);
        assert_eq!(archivo.chunks_residentes(), 0, "abrir no materializa chunks");

        let mut catalogo = crate::tile::TileCatalog::new();
        for id in 0..5u16 {
            let mut def = crate::TileDef::default();
            def.blocks = id == 3;
            catalogo.insert(id, def);
        }
        archivo.derivar_solidos_capa(&catalogo);
        denso.derivar_solidos_capa(&catalogo);

        // Ediciones runtime en ambas, cima e inferior.
        for mapa in [&mut archivo, &mut denso] {
            assert!(mapa.reemplazar_tile_en(33, 17, 2, 3, true));
            assert!(mapa.reemplazar_tile_en(0, 39, 0, 3, true));
            assert!(mapa.reemplazar_tile_en(69, 0, 1, 0, false));
        }

        for capa in 0..3 {
            for y in 0..alto {
                for x in 0..ancho {
                    assert_eq!(
                        archivo.tile_id(x, y, capa),
                        denso.tile_id(x, y, capa),
                        "tile ({x},{y},{capa})"
                    );
                    assert_eq!(
                        archivo.es_solida_en(x, y, capa),
                        denso.es_solida_en(x, y, capa),
                        "sólida ({x},{y},{capa})"
                    );
                }
            }
        }
        for y in 0..alto {
            for x in 0..ancho {
                assert_eq!(archivo.es_solida(x, y), denso.es_solida(x, y));
            }
        }
        assert!(archivo.chunks_residentes() <= 2, "caché acotada");
        // IDs presentes sin barrer: el conjunto, no la multiplicidad.
        let mut ids_archivo: Vec<u16> = archivo.ids().collect();
        ids_archivo.sort_unstable();
        assert_eq!(ids_archivo, vec![0, 1, 2, 3, 4]);
        // Recorrer la cima por chunks ve cada celda una vez.
        let mut vistas = 0usize;
        archivo
            .recorrer_cima(|x, y, id, solida| {
                assert_eq!(Some(id), archivo.tile_id_superior(x, y));
                assert_eq!(solida, archivo.es_solida(x, y));
                vistas += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(vistas, total);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mapa_en_memoria_responde_igual_que_archivo() {
        let (ancho, alto) = (70i32, 40i32);
        let total = (ancho * alto) as usize;
        let estratos: Vec<Vec<u16>> = (0..3u16)
            .map(|capa| {
                (0..total)
                    .map(|i| {
                        let (x, y) = (i as i32 % ancho, i as i32 / ancho);
                        ((x * 7 + y * 13 + capa as i32 * 29) % 5) as u16
                    })
                    .collect()
            })
            .collect();
        let flags: Vec<bool> = estratos[2].iter().map(|id| *id == 3).collect();
        let dir = std::env::temp_dir().join(format!("mapa-memoria-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = escribir_binario(&dir, ancho as u32, alto as u32, &estratos, &flags);
        let bytes = std::fs::read(&ruta).unwrap();

        let archivo = Mapa::desde_binario_con_capacidad(&ruta, Some(2)).unwrap();
        let memoria = Mapa::desde_binario_bytes_con_capacidad(&bytes, Some(2)).unwrap();
        assert_eq!(memoria.ancho(), archivo.ancho());
        assert_eq!(memoria.alto(), archivo.alto());
        assert_eq!(memoria.estratos(), archivo.estratos());
        assert_eq!(memoria.chunks_residentes(), 0, "abrir no decodifica chunks");
        assert_eq!(memoria.ids().collect::<Vec<_>>(), archivo.ids().collect::<Vec<_>>());
        for capa in 0..3 {
            for y in 0..alto {
                for x in 0..ancho {
                    assert_eq!(
                        memoria.tile_id(x, y, capa),
                        archivo.tile_id(x, y, capa),
                        "tile ({x},{y},{capa})"
                    );
                    assert_eq!(
                        memoria.es_solida_en(x, y, capa),
                        archivo.es_solida_en(x, y, capa),
                        "sólida ({x},{y},{capa})"
                    );
                }
            }
        }
        assert!(memoria.chunks_residentes() <= 2, "caché acotada");
        // El clon y la igualdad comparan el artefacto de memoria.
        assert_eq!(memoria, memoria.clone());
        // Corrupción detectada al abrir con la misma validación.
        let mut corrupto = bytes.clone();
        corrupto[24 + 4..24 + 12].copy_from_slice(&0u64.to_le_bytes());
        assert!(Mapa::desde_binario_bytes(&corrupto).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mapa_grande_abre_sin_expandir() {
        // 5000x5000 celdas, 4 estratos uniformes: el archivo es el
        // índice (~1 MB) y unas corridas RLE; abrir no debe residir
        // ningún chunk ni expandir los 100M de celdas.
        let (ancho, alto, estratos_n) = (5000u32, 5000u32, 4u16);
        let cabecera =
            formato_mapa::Cabecera::nueva(ancho, alto, 32, estratos_n, 1).unwrap();
        let mut escritor = formato_mapa::Escritor::nuevo(cabecera);
        for estrato in 0..estratos_n as usize {
            for cy in 0..cabecera.chunks_y() {
                for cx in 0..cabecera.chunks_x() {
                    let celdas =
                        vec![(estrato + 1) as u16; cabecera.celdas_de_chunk(cx, cy)];
                    escritor.agregar_tiles(estrato, cx, cy, &celdas).unwrap();
                }
            }
        }
        for cy in 0..cabecera.chunks_y() {
            for cx in 0..cabecera.chunks_x() {
                let celdas = vec![0u8; cabecera.celdas_de_chunk(cx, cy)];
                escritor.agregar_flags(cx, cy, &celdas).unwrap();
            }
        }
        let bytes = escritor.finalizar().unwrap();
        assert!(
            bytes.len() < 2_000_000,
            "archivo chico por RLE: {} bytes",
            bytes.len()
        );
        let dir = std::env::temp_dir().join(format!("mapa-grande-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("grande.map.bin");
        std::fs::write(&ruta, &bytes).unwrap();

        let mapa = Mapa::desde_binario_con_capacidad(&ruta, Some(64)).unwrap();
        assert_eq!(mapa.ancho(), 5000);
        assert_eq!(mapa.estratos(), 4);
        assert_eq!(mapa.chunks_residentes(), 0, "abrir no expande");
        assert_eq!(mapa.ids().count(), 4);
        // Esquinas y centro de cada capa, y un barrido diagonal que
        // toca muchos más chunks que la capacidad.
        for capa in 0..4 {
            for (x, y) in [(0, 0), (4999, 0), (0, 4999), (4999, 4999), (2500, 2500)] {
                assert_eq!(mapa.tile_id(x, y, capa), Some((capa + 1) as u16));
                assert!(!mapa.es_solida_en(x, y, capa));
            }
        }
        for i in (0..5000).step_by(37) {
            assert_eq!(mapa.tile_id(i, i, 3), Some(4));
        }
        assert!(
            mapa.chunks_residentes() <= 64,
            "residentes {} tras recorrer el mapa",
            mapa.chunks_residentes()
        );
        // Relectura tras desalojo: la primera esquina sigue ahí.
        assert_eq!(mapa.tile_id(0, 0, 0), Some(1));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
