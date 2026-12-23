//! Mapa: una rejilla de IDs numéricos por estrato y un colchón de bloqueo
//! derivado del flag `SOLIDO`. El texto ASCII solo vive en el compilador de
//! autoría (`mapa-mvsr`); el runtime carga `.map.bin`.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::path::Path;

use anyhow::ensure;
use formato_mapa::{FLAG_SOLIDO, Lector};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapa {
    ancho: i32,
    alto: i32,
    /// Un plano completo por estrato, de abajo arriba.
    estratos: Vec<Vec<u16>>,
    solidos: Vec<bool>,
    /// Sólidos por capa derivados del catálogo (M107, modo Z): un plano
    /// por estrato. Vacío = no derivado; `es_solida_en` cae entonces a
    /// la cima legacy. El binario solo trae el flag de la cima.
    solidos_capa: Vec<Vec<bool>>,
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
            estratos: vec![ids],
            solidos: celdas,
            solidos_capa: Vec::new(),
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
            estratos,
            solidos,
            solidos_capa: Vec::new(),
        }
    }

    /// Carga el artefacto binario por chunks. Sin fallback de texto: si
    /// falta el `.map.bin`, el error debe mandar a compilarlo.
    pub fn desde_binario(ruta: &Path) -> anyhow::Result<Self> {
        let mut lector = Lector::abrir(ruta)?;
        let cabecera = *lector.cabecera();
        ensure!(cabecera.ancho <= i32::MAX as u32, "ancho de mapa fuera de i32");
        ensure!(cabecera.alto <= i32::MAX as u32, "alto de mapa fuera de i32");
        let total = (cabecera.ancho as usize)
            .checked_mul(cabecera.alto as usize)
            .ok_or_else(|| anyhow::anyhow!("tamaño de mapa desborda usize"))?;
        let mut estratos = Vec::new();
        estratos
            .try_reserve_exact(cabecera.estratos as usize)
            .map_err(|_| anyhow::anyhow!("no se pueden reservar los estratos del mapa"))?;
        for estrato in 0..cabecera.estratos as usize {
            let mut plano = Vec::new();
            plano
                .try_reserve_exact(total)
                .map_err(|_| anyhow::anyhow!("no se puede reservar el estrato {estrato}"))?;
            plano.resize(total, 0);
            for cy in 0..cabecera.chunks_y() {
                for cx in 0..cabecera.chunks_x() {
                    let celdas = lector.leer_tiles(estrato, cx, cy)?;
                    let ancho_chunk = cabecera.ancho_de_chunk(cx) as usize;
                    for (indice, id) in celdas.into_iter().enumerate() {
                        let x = cx * cabecera.chunk as u32 + indice as u32 % ancho_chunk as u32;
                        let y = cy * cabecera.chunk as u32 + indice as u32 / ancho_chunk as u32;
                        plano[(y * cabecera.ancho + x) as usize] = id;
                    }
                }
            }
            estratos.push(plano);
        }
        let solidos = if cabecera.flags > 0 {
            let mut flags = Vec::new();
            flags
                .try_reserve_exact(total)
                .map_err(|_| anyhow::anyhow!("no se puede reservar el plano de flags"))?;
            flags.resize(total, false);
            for cy in 0..cabecera.chunks_y() {
                for cx in 0..cabecera.chunks_x() {
                    let celdas = lector.leer_flags(cx, cy)?;
                    let ancho_chunk = cabecera.ancho_de_chunk(cx) as usize;
                    for (indice, flag) in celdas.into_iter().enumerate() {
                        let x = cx * cabecera.chunk as u32 + indice as u32 % ancho_chunk as u32;
                        let y = cy * cabecera.chunk as u32 + indice as u32 / ancho_chunk as u32;
                        flags[(y * cabecera.ancho + x) as usize] = flag & FLAG_SOLIDO != 0;
                    }
                }
            }
            flags
        } else {
            let mut flags = Vec::new();
            flags
                .try_reserve_exact(total)
                .map_err(|_| anyhow::anyhow!("no se puede reservar el plano de flags"))?;
            flags.resize(total, false);
            flags
        };
        Ok(Self {
            ancho: cabecera.ancho as i32,
            alto: cabecera.alto as i32,
            estratos,
            solidos,
            solidos_capa: Vec::new(),
        })
    }

    /// Plano de sólidos de la cima por índice row-major ya validado por
    /// el llamador (barridos de mapa completo sin multiplicar por fila).
    pub(crate) fn solidos(&self) -> &[bool] {
        &self.solidos
    }

    /// Fuera del mapa bloquea: la ciudad es finita, no un plano infinito.
    pub fn es_solida(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.ancho || y >= self.alto {
            return true;
        }
        self.solidos[(y * self.ancho + x) as usize]
    }

    /// Sólido en una capa concreta (M107): fuera del mapa **o de la
    /// pila vertical** bloquea. Sin derivar (mapas legacy/tests), toda
    /// capa cae al plano de la cima de siempre: en modo pila la única
    /// física que existe es la cima, y preguntar por otra capa ahí
    /// responde lo mismo que preguntar por ella, no «vacío».
    pub fn es_solida_en(&self, x: i32, y: i32, capa: usize) -> bool {
        if x < 0 || y < 0 || x >= self.ancho || y >= self.alto || capa >= self.estratos.len() {
            return true;
        }
        let indice = (y * self.ancho + x) as usize;
        if let Some(plano) = self.solidos_capa.get(capa) {
            return plano[indice];
        }
        self.solidos[indice]
    }

    /// Deriva los sólidos por capa desde el catálogo (M107): la cima
    /// conserva el plano de flags del binario —es la misma información
    /// que `blocks` de la cima— y cada capa inferior lee `blocks` del
    /// tile de esa celda en su plano de IDs. Los dominios de paso no
    /// entran aquí: `pasa` los resuelve por máscara en su capa.
    pub fn derivar_solidos_capa(&mut self, catalogo: &crate::tile::TileCatalog) {
        let total = self.solidos.len();
        let cima = self.estratos.len().saturating_sub(1);
        let mut planos = Vec::with_capacity(self.estratos.len());
        for (capa, ids) in self.estratos.iter().enumerate() {
            if capa == cima {
                planos.push(self.solidos.clone());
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
        debug_assert_eq!(planos.len(), self.estratos.len());
        debug_assert!(planos.iter().all(|p| p.len() == total));
        self.solidos_capa = planos;
    }

    pub fn ancho(&self) -> i32 {
        self.ancho
    }

    pub fn alto(&self) -> i32 {
        self.alto
    }

    /// Cantidad de estratos de profundidad (1 = mapa plano).
    pub fn estratos(&self) -> usize {
        self.estratos.len()
    }

    /// ID de tile en `(x,y,estrato)`; fuera del mapa o estrato = `None`.
    pub fn tile_id(&self, x: i32, y: i32, estrato: usize) -> Option<u16> {
        if x < 0 || y < 0 || x >= self.ancho || y >= self.alto {
            return None;
        }
        self.estratos
            .get(estrato)?
            .get((y * self.ancho + x) as usize)
            .copied()
    }

    /// Acceso directo al plano de un estrato con índice ya validado por
    /// el llamador (ruta caliente de `pasa_en`/`ve_en`).
    #[inline]
    pub(crate) fn tile_id_en_capa_por_indice(&self, capa: usize, indice: usize) -> u16 {
        self.estratos[capa][indice]
    }

    /// ID visible en la cima de la pila; fuera del mapa = `None`.
    pub fn tile_id_superior(&self, x: i32, y: i32) -> Option<u16> {
        self.tile_id(x, y, self.estratos.len().checked_sub(1)?)
    }

    /// Plano de IDs de la cima; los motores de navegación lo leen
    /// directo en barridos de mapa completo sin repetir chequeos de
    /// límites por celda.
    pub(crate) fn capa_superior(&self) -> Option<&[u16]> {
        self.estratos.last().map(|plano| plano.as_slice())
    }

    /// IDs presentes en todos los estratos, para validar el catálogo al cargar.
    pub(crate) fn ids(&self) -> impl Iterator<Item = u16> + '_ {
        self.estratos.iter().flatten().copied()
    }

    /// Reemplaza una entrada de la pila (M89). El plano de colisión solo
    /// cambia si la entrada es la cima: la física sigue leyendo arriba.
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
        let Some(plano) = self.estratos.get_mut(entrada as usize) else {
            return false;
        };
        let indice = (y * self.ancho + x) as usize;
        let Some(celda) = plano.get_mut(indice) else {
            return false;
        };
        *celda = id;
        if entrada as usize == self.estratos.len() - 1 {
            self.solidos[indice] = blocks;
        }
        // En modo Z el plano derivado de esa capa sigue al tile nuevo;
        // sin derivar, las capas inferiores no tienen plano que seguir.
        if let Some(plano) = self.solidos_capa.get_mut(entrada as usize) {
            plano[indice] = blocks;
        }
        true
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
            x >= 0 && y >= 0 && x < self.ancho && y < self.alto && z >= 0 && (z as usize) < self.estratos.len()
        };
        if !dentro(desde.0, desde.1, desde.2)
            || !dentro(hasta.0, hasta.1, hasta.2)
            || !pasa(hasta.0, hasta.1, hasta.2)
        {
            return None;
        }
        let total = (self.ancho as usize)
            .checked_mul(self.alto as usize)?
            .checked_mul(self.estratos.len())?;
        let indice = |x: i32, y: i32, z: i32| {
            ((z as usize) * (self.alto as usize) + y as usize) * (self.ancho as usize) + x as usize
        };
        let heuristica = |x: i32, y: i32, z: i32| {
            ((x - hasta.0).abs() + (y - hasta.1).abs() + (z - hasta.2).abs()) as u32
        };
        let inicio = indice(desde.0, desde.1, desde.2);
        let meta = indice(hasta.0, hasta.1, hasta.2);
        let mut g = vec![u32::MAX; total];
        let mut previo: Vec<Option<usize>> = vec![None; total];
        let mut cola: BinaryHeap<Reverse<(u32, u32, i32, i32, i32)>> = BinaryHeap::new();
        g[inicio] = 0;
        cola.push(Reverse((heuristica(desde.0, desde.1, desde.2), inicio as u32, desde.0, desde.1, desde.2)));
        while let Some(Reverse((f, _, x, y, z))) = cola.pop() {
            let i = indice(x, y, z);
            if i == meta {
                break;
            }
            if f > g[i] + heuristica(x, y, z) {
                continue;
            }
            let mut vecinos: Vec<(i32, i32, i32)> = Vec::with_capacity(6);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                vecinos.push((x + dx, y + dy, z));
            }
            if z + 1 < self.estratos.len() as i32 && cruza(x, y, z) {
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
                let ng = g[i].saturating_add(1);
                if ng < g[ni] {
                    g[ni] = ng;
                    previo[ni] = Some(i);
                    cola.push(Reverse((ng.saturating_add(heuristica(nx, ny, nz)), ni as u32, nx, ny, nz)));
                }
            }
        }
        if g[meta] == u32::MAX {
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
            actual = previo[actual]?;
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
}
