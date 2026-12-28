//! Percepción, vista, memoria e IA mínima de `Mundo` (capa percepción):
//! búsqueda espacial, LOS y trazado de línea, dominio, condiciones, FSM y
//! pasivos. Módulo hijo para aligerar `mundo.rs`; sin cambio de superficie.

use super::*;

impl Mundo {
    /// Máscara de dominios de la celda en `pos` y la capa del cuerpo
    /// (trigger FSM por dominio): la del tile efectivo (con overrides
    /// de casilla de esa entrada, como `Mundo::pasa`), o legacy (sin
    /// máscara: todo menos sólido). Sin mapa, 0 (ningún trigger de
    /// dominio cumple).
    fn dominio_en(&self, pos: Pos, capa: u16) -> u64 {
        let Some(mapa) = self.mapa.as_ref() else {
            return 0;
        };
        let (x, y) = pos.celda();
        if x < 0
            || y < 0
            || x >= mapa.ancho()
            || y >= mapa.alto()
            || capa as usize >= mapa.estratos()
        {
            return 0;
        }
        match self
            .tile_en_capa(x, y, capa)
            .and_then(|id| self.tiles.get(&id))
        {
            Some(def) => def
                .pasa
                .unwrap_or(if mapa.es_solida_en(x, y, capa as usize) {
                    0
                } else {
                    u64::MAX
                }),
            None => {
                if mapa.es_solida_en(x, y, capa as usize) {
                    0
                } else {
                    u64::MAX
                }
            }
        }
    }

    /// Evalúa las transiciones automáticas de la FSM (timer y
    /// dominio; `Evento` solo viene por orden del cliente). Una
    /// transición por cuerpo por tick, en orden de declaración.
    pub(super) fn evaluar_fsm(&mut self) {
        let fsm_por_def: FastMap<&str, &FsmDef> = self
            .spawn_defs
            .iter()
            .filter_map(|(nombre, cuerpo)| {
                cuerpo.fsm.as_ref().map(|fsm| (nombre.as_str(), fsm))
            })
            .collect();
        if fsm_por_def.is_empty() {
            return;
        }
        // Filtro por firma antes de la búsqueda en el set: la
        // mayoría de los cuerpos no tiene FSM y `firma_cadena` es
        // más barata que hashear el nombre completo por entidad.
        let fsm_firmas: FastSet<u64> = fsm_por_def
            .keys()
            .map(|nombre| firma_cadena(nombre))
            .collect();
        for entidad in &mut self.entidades {
            if matches!(entidad.ubicacion, Ubicacion::Libre)
                && let Some(def) = entidad.def.as_deref()
                && fsm_firmas.contains(&firma_cadena(def))
                && fsm_por_def.contains_key(def)
            {
                entidad.fsm_ticks = entidad.fsm_ticks.saturating_add(1);
            }
        }
        let mut cambios: Vec<(Id, String)> = Vec::new();
        for entidad in &self.entidades {
            if matches!(entidad.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            // Solo un cuerpo con FSM pudo incrementar fsm_ticks arriba.
            if entidad.fsm_ticks == 0 {
                continue;
            }
            let Some(spec) = entidad
                .def
                .as_deref()
                .and_then(|def_actual| fsm_por_def.get(def_actual).copied())
            else {
                continue;
            };
            for transicion in &spec.transiciones {
                let cumple = match &transicion.cuando {
                    CuandoFsm::Evento => false,
                    CuandoFsm::Timer(n) => entidad.fsm_ticks >= *n,
                    CuandoFsm::Dominio(mascara) => {
                        self.dominio_en(entidad.pos, entidad.capa) & *mascara != 0
                    }
                };
                if cumple {
                    cambios.push((entidad.id, transicion.a.clone()));
                    break;
                }
            }
        }
        for (id, a) in cambios {
            self.transformar_en_sitio(id, &a);
        }
    }

    /// Generación pasiva (M106): cada cuerpo con `genera` acumula
    /// ticks y abona su stock al vencer el período. Sin bando no
    /// hay a quién abonar (se acumula igual, sin efecto).
    pub(super) fn generar_pasivo(&mut self) {
        let generas: FastMap<&str, &GeneraDef> = self
            .spawn_defs
            .iter()
            .filter_map(|(nombre, cuerpo)| {
                cuerpo.genera.as_ref().map(|g| (nombre.as_str(), g))
            })
            .collect();
        // Sin ningún def con `genera` ningún cuerpo abona: no hace
        // falta resolver tile ni def de cada entidad cada tick.
        if generas.is_empty() {
            return;
        }
        let generas_firmas: FastSet<u64> = generas
            .keys()
            .map(|nombre| firma_cadena(nombre))
            .collect();
        let mut abonos: Vec<(String, GeneraDef)> = Vec::new();
        // Tiles bajo cada cuerpo, resueltos antes del loop mutable
        // (la condición `sobre_tile` se evalúa contra esta foto).
        let tiles_bajo: Vec<Option<u16>> = self
            .entidades
            .iter()
            .map(|e| {
                let (cx, cy) = e.pos.celda();
                self.tile_en_capa(cx, cy, e.capa)
            })
            .collect();
        for (entidad, tile_bajo) in self.entidades.iter_mut().zip(tiles_bajo) {
            let Some(def) = entidad.def.as_deref() else {
                continue;
            };
            if !generas_firmas.contains(&firma_cadena(def)) {
                continue;
            }
            let Some(spec) = generas.get(def).copied() else {
                continue;
            };
            if matches!(entidad.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            // Resolución blanda por tile: fuera del tile exigido no
            // acumula (el período cuenta solo ticks sobre el tile).
            if let Some(tile_id) = spec.sobre_tile
                && tile_bajo != Some(tile_id)
            {
                continue;
            }
            entidad.gen_acum = entidad.gen_acum.saturating_add(1);
            while entidad.gen_acum >= spec.cada.max(1) {
                entidad.gen_acum -= spec.cada.max(1);
                if let Some(bando) = &entidad.bando {
                    abonos.push((bando.clone(), spec.clone()));
                }
            }
        }
        for (bando, genera) in abonos {
            self.fijar_stock(&bando, &genera.stock, VarOp::Add, genera.cantidad as i64);
        }
    }

    /// ID de una entrada concreta de la pila, incluido su override sparse.
    pub fn tile_en(&self, x: i32, y: i32, entrada: u16) -> Option<u16> {
        self.casillas
            .get(&(x, y, entrada))
            .and_then(|casilla| casilla.tile)
            .or_else(|| self.mapa.as_ref()?.tile_id(x, y, entrada as usize))
    }

    /// ID visible de una celda: la cima de la pila, como antes de M89.
    pub fn tile_actual(&self, x: i32, y: i32) -> Option<u16> {
        self.tile_en(x, y, self.entrada_cima()?)
    }

    /// Único predicado de movimiento (M88): ¿un cuerpo con esta máscara
    /// puede ocupar la celda? Una celda con `dominios` exige
    /// intersección no vacía; sin máscara manda `blocks` (legacy/fallback).
    pub fn pasa(&self, dominios: u64, x: i32, y: i32) -> bool {
        Terreno {
            mapa: self.mapa.as_ref(),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        }
        .pasa(dominios, x, y)
    }

    /// El mismo predicado de paso, en una capa concreta (M107): fuera
    /// de modo Z solo la cima tiene física, y esta capa la respeta
    /// igual que `pasa`.
    pub(crate) fn pasa_en(&self, dominios: u64, x: i32, y: i32, capa: u16) -> bool {
        // Fuera del modo Z la única planta con física es la cima: una
        // consulta pública por otra capa responde como la cima, bit a
        // bit. El interno por capa sí distingue.
        if !self.capas_z {
            return self.pasa(dominios, x, y);
        }
        Terreno {
            mapa: self.mapa.as_ref(),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        }
        .pasa_en(dominios, x, y, capa)
    }

    /// Tile efectivo en una capa (M107): override de casilla de esa
    /// entrada o el plano del mapa. Es el `tile_en` de M89 leído como
    /// planta en modo Z.
    pub fn tile_en_capa(&self, x: i32, y: i32, capa: u16) -> Option<u16> {
        self.tile_en(x, y, capa)
    }

    /// Único predicado de vista (M88.2): ¿un cuerpo con esta máscara ve a
    /// través de la celda? Intersección con `vista` del tile; sin máscara
    /// manda `es_solida` (legacy/fallback).
    pub fn ve(&self, vista: u64, x: i32, y: i32) -> bool {
        Terreno {
            mapa: self.mapa.as_ref(),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        }
        .ve(vista, x, y)
    }

    /// ¿El borde vertical entre `z` y `z+1` en `(x, y)` deja *mirar*
    /// a través (M107 Corte 2)? Sellado solo si el tile superior es
    /// `superficie` y ningún lado declara `conecta_capa` — la misma
    /// losa que cierra el paso de cuerpos, leída para la vista.
    pub(super) fn borde_no_sellado(&self, x: i32, y: i32, z: u16) -> bool {
        let Some(mapa) = self.mapa.as_ref() else {
            return true;
        };
        if z as usize + 1 >= mapa.estratos() {
            return false;
        }
        let sup = self
            .tile_en_capa(x, y, z + 1)
            .and_then(|id| self.tiles.get(&id));
        if !sup.map(|d| d.superficie).unwrap_or(false) {
            return true;
        }
        let inf = self
            .tile_en_capa(x, y, z)
            .and_then(|id| self.tiles.get(&id));
        inf.map(|d| d.conecta_capa).unwrap_or(false) || sup.map(|d| d.conecta_capa).unwrap_or(false)
    }

    /// Línea muestreada entre capas (M107 Corte 2, D6): las celdas XY
    /// son el Bresenham de siempre en streaming (sin materializar, es
    /// ruta caliente de percepción/torretas) y la capa interpola
    /// entera por progreso. Cada muestra exige `ve` en su capa (y paga
    /// su `costo_vista` si hay presupuesto); al cambiar de capa en una
    /// celda se exige que el borde vertical ahí no esté sellado.
    /// Con `fisico`, cada muestra exige además no ser sólida en su capa.
    fn asegurar_vista_tabla(&self, vista: u64, capa: u16, fisico: bool) {
        let Some(mapa) = self.mapa.as_ref() else {
            return;
        };
        let (ancho, alto) = (mapa.ancho(), mapa.alto());
        if ancho <= 0 || alto <= 0 {
            return;
        }
        let (aw, ah) = (ancho as usize, alto as usize);
        let palabras = aw.div_ceil(64);
        let clave = (vista, capa, fisico);
        if self
            .vistas_tabla
            .borrow()
            .get(&clave)
            .is_some_and(|t| t.len() == ah * palabras)
        {
            return;
        }
        let terreno = Terreno {
            mapa: Some(mapa),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        };
        let mut tabla = vec![0u64; ah * palabras];
        let capa_usize = capa as usize;
        for y in 0..ah {
            let base = y * palabras;
            for x in 0..aw {
                if terreno.ve_en(vista, x as i32, y as i32, capa)
                    && (!fisico || !mapa.es_solida_en(x as i32, y as i32, capa_usize))
                {
                    tabla[base + (x >> 6)] |= 1u64 << (x & 63);
                }
            }
        }
        self.vistas_tabla.borrow_mut().insert(clave, tabla);
    }

    fn linea_en(
        &self,
        vista: u64,
        desde: (i32, i32),
        capa_desde: u16,
        hasta: (i32, i32),
        capa_hasta: u16,
        presupuesto: Option<i32>,
        fisico: bool,
    ) -> bool {
        let terreno = Terreno {
            mapa: self.mapa.as_ref(),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        };
        let dx_abs = (hasta.0 - desde.0).abs();
        let dy_abs = (hasta.1 - desde.1).abs();
        let total = dx_abs.max(dy_abs);
        let dz = capa_hasta as i32 - capa_desde as i32;
        let capa_en = |i: i32| -> u16 {
            if total == 0 {
                return capa_desde;
            }
            let num = dz * i;
            let off = if num >= 0 {
                (num + total / 2) / total
            } else {
                -((-num + total / 2) / total)
            };
            (capa_desde as i32 + off) as u16
        };
        let mut restante: Option<i64> = presupuesto.map(|p| p as i64);
        // Misma capa: una tabla densa por máscara de vista evita resolver
        // tile/sólido en cada celda de cada LOS (la mayoría de los ticks).
        let vista_guard = if dz == 0 && self.mapa.is_some() {
            self.asegurar_vista_tabla(vista, capa_desde, fisico);
            Some(self.vistas_tabla.borrow())
        } else {
            None
        };
        let vista_densa: Option<&[u64]> = vista_guard
            .as_ref()
            .and_then(|g| g.get(&(vista, capa_desde, fisico)))
            .map(|t| t.as_slice());
        let (ancho_v, alto_v, palabras_v) = self
            .mapa
            .as_ref()
            .map(|m| {
                let aw = m.ancho() as usize;
                (aw, m.alto() as usize, aw.div_ceil(64))
            })
            .unwrap_or((0, 0, 0));
        // Vertical pura en la misma (x, y): no hay muestras XY del
        // medio; se chequean todos los bordes entre ambas capas y
        // luego ve/coste/físico en la celda destino de su capa.
        if total == 0 {
            if dz != 0 {
                let (lo, hi) = if capa_desde < capa_hasta {
                    (capa_desde, capa_hasta)
                } else {
                    (capa_hasta, capa_desde)
                };
                for z in lo..hi {
                    if !self.borde_no_sellado(desde.0, desde.1, z) {
                        return false;
                    }
                }
            }
            if !terreno.ve_en(vista, desde.0, desde.1, capa_hasta) {
                return false;
            }
            if let Some(r) = restante.as_mut() {
                let costo = self
                    .tile_en_capa(desde.0, desde.1, capa_hasta)
                    .and_then(|id| self.tile_def(id))
                    .and_then(|def| def.costo_vista)
                    .unwrap_or(0) as i64;
                *r -= costo;
                if *r < 0 {
                    return false;
                }
            }
            if fisico
                && let Some(mapa) = self.mapa.as_ref()
                && mapa.es_solida_en(desde.0, desde.1, capa_hasta as usize)
            {
                return false;
            }
            return true;
        }
        let sx = if desde.0 < hasta.0 { 1 } else { -1 };
        let sy = if desde.1 < hasta.1 { 1 } else { -1 };
        let mut err = dx_abs - dy_abs;
        let (mut x, mut y) = desde;
        let mut capa_prev = capa_desde;
        for i in 1..=total {
            let e2 = 2 * err;
            if e2 > -dy_abs {
                err -= dy_abs;
                x += sx;
            }
            if e2 < dx_abs {
                err += dx_abs;
                y += sy;
            }
            let capa = if dz == 0 { capa_desde } else { capa_en(i) };
            if dz != 0 && capa != capa_prev {
                let (lo, hi) = if capa_prev < capa {
                    (capa_prev, capa)
                } else {
                    (capa, capa_prev)
                };
                for z in lo..hi {
                    if !self.borde_no_sellado(x, y, z) {
                        return false;
                    }
                }
            }
            let visible = if let Some(tabla) = vista_densa {
                if x < 0 || y < 0 || (x as usize) >= ancho_v || (y as usize) >= alto_v {
                    false
                } else {
                    let ux = x as usize;
                    let i = (y as usize) * palabras_v + (ux >> 6);
                    (tabla[i] >> (ux & 63)) & 1 != 0
                }
            } else {
                terreno.ve_en(vista, x, y, capa)
            };
            if !visible {
                return false;
            }
            if let Some(r) = restante.as_mut() {
                let costo = self
                    .tile_en_capa(x, y, capa)
                    .and_then(|id| self.tile_def(id))
                    .and_then(|def| def.costo_vista)
                    .unwrap_or(0) as i64;
                *r -= costo;
                if *r < 0 {
                    return false;
                }
            }
            if vista_densa.is_none()
                && fisico
                && let Some(mapa) = self.mapa.as_ref()
                && mapa.es_solida_en(x, y, capa as usize)
            {
                return false;
            }
            if dz != 0 {
                capa_prev = capa;
            }
        }
        true
    }

    /// Línea de visión entre capas (M107 Corte 2): misma regla que
    /// `linea_visible`, muestreando por planta con chequeo de borde.
    pub fn linea_visible_en(
        &self,
        vista: u64,
        desde: (i32, i32),
        capa_desde: u16,
        hasta: (i32, i32),
        capa_hasta: u16,
    ) -> bool {
        self.linea_en(vista, desde, capa_desde, hasta, capa_hasta, None, false)
    }

    /// Línea de visión entre capas con presupuesto (M107 Corte 2).
    pub fn linea_visible_en_presupuesto(
        &self,
        vista: u64,
        presupuesto: Option<i32>,
        desde: (i32, i32),
        capa_desde: u16,
        hasta: (i32, i32),
        capa_hasta: u16,
    ) -> bool {
        self.linea_en(
            vista,
            desde,
            capa_desde,
            hasta,
            capa_hasta,
            presupuesto,
            false,
        )
    }

    /// Línea de tiro entre capas (M107 Corte 2): vista por planta y
    /// paso físico por planta, como `linea_de_tiro` por la cima.
    pub fn linea_de_tiro_en(
        &self,
        vista: u64,
        desde: (i32, i32),
        capa_desde: u16,
        hasta: (i32, i32),
        capa_hasta: u16,
    ) -> bool {
        self.linea_en(vista, desde, capa_desde, hasta, capa_hasta, None, true)
    }

    /// Línea de tiro entre capas con presupuesto (M107 Corte 2).
    pub fn linea_de_tiro_en_presupuesto(
        &self,
        vista: u64,
        presupuesto: Option<i32>,
        desde: (i32, i32),
        capa_desde: u16,
        hasta: (i32, i32),
        capa_hasta: u16,
    ) -> bool {
        self.linea_en(
            vista,
            desde,
            capa_desde,
            hasta,
            capa_hasta,
            presupuesto,
            true,
        )
    }

    /// ¿La celda `hasta` es visible desde `desde` con esta máscara? El
    /// origen no es obstáculo; el destino sí. Bresenham de celdas, sin
    /// geometría de radios: lo usan la percepción y la línea de tiro.
    pub fn linea_visible(&self, vista: u64, desde: (i32, i32), hasta: (i32, i32)) -> bool {
        let cima = self.capa_superior();
        self.linea_visible_en(vista, desde, cima, hasta, cima)
    }

    /// Línea de visión con presupuesto de atenuación (visión
    /// atenuada): cada celda cruzada paga su `costo_vista` (0 si el
    /// tile no declara); la línea vale si ninguna celda bloquea por
    /// `ve` (la puerta binaria de siempre, también con máscara 0) y
    /// la suma no pasa el presupuesto. Sin presupuesto (`None`) es
    /// exactamente `linea_visible`.
    pub fn linea_visible_presupuesto(
        &self,
        vista: u64,
        presupuesto: Option<i32>,
        desde: (i32, i32),
        hasta: (i32, i32),
    ) -> bool {
        let cima = self.capa_superior();
        self.linea_visible_en_presupuesto(vista, presupuesto, desde, cima, hasta, cima)
    }

    /// Línea de tiro (M80.10 + M88.2): el blanco debe verse (`ve`) y el
    /// proyectil tener paso físico (nada sólido en la línea). Un tile
    /// puede bloquear vista sin bloquear balas, o al revés; la oferta
    /// exige ambas para no mentir.
    pub fn linea_de_tiro(&self, vista: u64, desde: (i32, i32), hasta: (i32, i32)) -> bool {
        self.linea_de_tiro_presupuesto(vista, None, desde, hasta)
    }

    /// Línea de tiro con presupuesto de vista del tirador (visión
    /// atenuada): ver con coste y además tener paso físico.
    pub fn linea_de_tiro_presupuesto(
        &self,
        vista: u64,
        presupuesto: Option<i32>,
        desde: (i32, i32),
        hasta: (i32, i32),
    ) -> bool {
        let cima = self.capa_superior();
        self.linea_de_tiro_en_presupuesto(vista, presupuesto, desde, cima, hasta, cima)
    }

    /// Estado para el borde: posiciones cuantizadas a celda (piso),
    /// velocidad cruda y facing crudo (1/1024 de vuelta; cuerpos sin
    /// orientación reportan 0). Lo pinta el driver; jamás el núcleo.
    pub fn estado_cuantizado(&self) -> Vec<(u32, (i32, i32), (i32, i32), i32)> {
        self.entidades
            .iter()
            .filter(|entidad| matches!(entidad.ubicacion, Ubicacion::Libre))
            .map(|entidad| {
                (
                    entidad.id.0,
                    entidad.pos.celda(),
                    entidad.vel,
                    if entidad.giro.is_some() {
                        entidad.rumbo
                    } else {
                        0
                    },
                )
            })
            .collect()
    }

    /// Evalúa una condición del vocabulario contra la pizarra global
    /// (M80.6): la usan el cron y el fin; el faro ya la validó.
    pub fn cumple(&self, condicion: &vocabulario::events::Condition) -> bool {
        self.cumple_en(condicion, None)
    }

    /// Como `cumple`, con observador: el ancla `self` y el radio sin
    /// `de` se miden desde esa entidad (la guarda de su torreta).
    /// `Count` es el censo del vocabulario compartido espejado de
    /// Censo por mob/bando/radio/área/bisectriz contra el mundo vivo.
    pub fn cumple_en(
        &self,
        condicion: &vocabulario::events::Condition,
        origen: Option<Id>,
    ) -> bool {
        use vocabulario::events::{Area, Condition, Scope};
        match condicion {
            Condition::Var {
                var,
                gte,
                lte,
                scope,
            } => {
                let valor = match scope {
                    None => self.vars.get(var).copied(),
                    Some(Scope::Propio) => {
                        let Some(origen) = origen else {
                            return false;
                        };
                        let Some(entidad) = self
                            .indice_por_id(origen)
                            .and_then(|idx| self.entidades.get(idx))
                        else {
                            return false;
                        };
                        entidad.vars.get(var).copied().or_else(|| {
                            entidad.vars_def.get(var).map(|def| def.init)
                        })
                    }
                    Some(Scope::Bando(_)) => return false,
                };
                let Some(valor) = valor else {
                    return false;
                };
                gte.is_none_or(|min| valor >= min as i64)
                    && lte.is_none_or(|max| valor <= max as i64)
            }
            Condition::All { list } => list.iter().all(|h| self.cumple_en(h, origen)),
            Condition::Any { list } => list.iter().any(|h| self.cumple_en(h, origen)),
            Condition::Not { inner } => !self.cumple_en(inner, origen),
            Condition::Count {
                mob,
                bando,
                gte,
                lte,
                radius,
                area,
                de,
                mas_cerca_de,
                que_de,
            } => {
                let le_cumple = |e: &Entidad| {
                    mob.as_ref()
                        .is_none_or(|m| e.def.as_deref() == Some(m.as_str()))
                        && bando
                            .as_ref()
                            .is_none_or(|b| e.bando.as_deref() == Some(b.as_str()))
                };
                let total = |f: &dyn Fn(&Entidad) -> bool| {
                    self.entidades
                        .iter()
                        .filter(|e| le_cumple(e) && f(e))
                        .count() as i32
                };
                let valor = if let Some(area) = area {
                    match area {
                        Area::Rect([ax, ay, aw, ah]) => total(&|e| {
                            let (x, y) = e.pos.celda();
                            x >= *ax && x < *ax + *aw && y >= *ay && y < *ay + *ah
                        }),
                        // Sin sidecar de zonas en MVS-R: el faro lo rechaza.
                        Area::Zona(_) => return false,
                    }
                } else if let (Some(una), Some(otra)) = (mas_cerca_de, que_de) {
                    let (Some(a), Some(b)) = (
                        self.resolver_ancla(una, origen),
                        self.resolver_ancla(otra, origen),
                    ) else {
                        return false;
                    };
                    let dist2 = |p: Pos, c: Pos| {
                        let dx = p.x as i64 - c.x as i64;
                        let dy = p.y as i64 - c.y as i64;
                        dx * dx + dy * dy
                    };
                    total(&|e| dist2(e.pos, a) < dist2(e.pos, b))
                } else if let Some(radio) = radius {
                    let centro = match de {
                        Some(ancla) => self.resolver_ancla(ancla, origen),
                        None => origen.and_then(|id| {
                            self.indice_por_id(id)
                                .and_then(|idx| self.entidades.get(idx))
                                .map(|e| e.pos)
                        }),
                    };
                    let Some(centro) = centro else {
                        return false;
                    };
                    let r2 = (*radio as i64) * (*radio as i64);
                    total(&|e| {
                        let dx = e.pos.x as i64 - centro.x as i64;
                        let dy = e.pos.y as i64 - centro.y as i64;
                        dx * dx + dy * dy <= r2
                    })
                } else {
                    total(&|_| true)
                };
                gte.is_none_or(|min| valor >= min) && lte.is_none_or(|max| valor <= max)
            }
            _ => false,
        }
    }

}

/// Lado de cubo adaptado a la caja ocupada: 1 en mapas chicos/medianos
/// (Many Islands 350×350 = 122.5k celdas), 2/4/... en mapas de 1024²
/// o mayores para no materializar una malla de un millón de celdas.
pub(super) fn lado_cubos(entidades: &[Entidad]) -> i32 {
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for e in entidades {
        if matches!(e.ubicacion, Ubicacion::DentroDe(_)) {
            continue;
        }
        let (x, y) = e.pos.celda();
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    if min_x > max_x || min_y > max_y {
        return CUBO_LADO;
    }
    let ancho = max_x as i64 - min_x as i64 + 1;
    let alto = max_y as i64 - min_y as i64 + 1;
    let area = ancho.saturating_mul(alto);
    let mut lado = CUBO_LADO.max(1);
    while lado < 64 && area / ((lado as i64) * (lado as i64)) > MAX_CELDAS_CUBOS {
        lado *= 2;
    }
    lado
}

/// Cubos espaciales por bloque del mundo (M105 C2, bloque
/// M106 C3): índice → cubo de su bloque. Se reconstruye por tick
/// desde las posiciones del paso; con miles de cuerpos, los
/// escaneos por vecindario salen de aquí en vez de barrer todas
/// las entidades.
pub(super) fn cubos_espaciales_con(
    entidades: &[Entidad],
    lado: i32,
    incluir: impl Fn(usize) -> bool,
) -> FastMap<(i32, i32), Vec<usize>> {
    let shift = lado.trailing_zeros();
    let mut cubos: FastMap<(i32, i32), Vec<usize>> = FastMap::default();
    for (idx, e) in entidades.iter().enumerate() {
        // El pasajero suspendido no existe para los índices activos.
        if matches!(e.ubicacion, Ubicacion::DentroDe(_)) || !incluir(idx) {
            continue;
        }
        let celda = e.pos.celda();
        let bloque = (celda.0 >> shift, celda.1 >> shift);
        cubos.entry(bloque).or_default().push(idx);
    }
    cubos
}

#[cfg(test)]
pub(super) fn cubos_espaciales(entidades: &[Entidad]) -> FastMap<(i32, i32), Vec<usize>> {
    cubos_espaciales_con(entidades, CUBO_LADO, |_| true)
}

/// Rango de bloques que toca el disco del radio; `None` = barrido
/// completo (radio ilimitado o astronómico). El rango es superconjunto
/// de todo centro a distancia ≤ radio del origen.
#[inline]
fn rango_cubos_cercanos_con(
    origen_celda: (i32, i32),
    radio: Option<i32>,
    lado: i32,
) -> Option<((i32, i32), (i32, i32))> {
    let radio = radio?;
    let rango64 = (radio.max(0) as i64 + 1023) / 1024;
    if rango64 > 4096 {
        return None;
    }
    let rango = rango64 as i32;
    let shift = lado.trailing_zeros();
    Some((
        (
            (origen_celda.0 - rango) >> shift,
            (origen_celda.1 - rango) >> shift,
        ),
        (
            (origen_celda.0 + rango) >> shift,
            (origen_celda.1 + rango) >> shift,
        ),
    ))
}

#[cfg(test)]
fn rango_cubos_cercanos(
    origen_celda: (i32, i32),
    radio: Option<i32>,
) -> Option<((i32, i32), (i32, i32))> {
    rango_cubos_cercanos_con(origen_celda, radio, CUBO_LADO)
}

/// Llena `candidatos` con los índices de los cubos que tocan el disco
/// del radio (M105 C2) y devuelve `true`; con radio ilimitado o
/// astronómico limpia el buffer y devuelve `false` (barrido completo).
/// El rango de bloques cubre todo centro a distancia ≤ radio del origen
/// (puede traer vecinos fuera del disco, en los bordes del bloque: los
/// filtra la distancia), así que el elegido no cambia.
#[cfg(test)]
fn candidatos_cercanos_en(
    cubos: &FastMap<(i32, i32), Vec<usize>>,
    origen_celda: (i32, i32),
    radio: Option<i32>,
    candidatos: &mut Vec<usize>,
) -> bool {
    candidatos.clear();
    let Some((bloque_min, bloque_max)) = rango_cubos_cercanos(origen_celda, radio) else {
        // Radio astronómico o ilimitado: el barrido completo es más
        // barato que enumerar cubos vacíos (y la semántica no cambia).
        return false;
    };
    for by in bloque_min.1..=bloque_max.1 {
        for bx in bloque_min.0..=bloque_max.0 {
            if let Some(v) = cubos.get(&(bx, by)) {
                candidatos.extend(v.iter().copied());
            }
        }
    }
    // Sin ordenar: el elegido es el mínimo por (dist2, índice) y
    // no depende del orden de visita (el descarte «ya no puede
    // ganar» compara la tupla completa). Ordenar la ventana por
    // llamada era costo puro por torreta por tick.
    true
}

#[cfg(test)]
pub(super) fn candidatos_cercanos(
    cubos: &FastMap<(i32, i32), Vec<usize>>,
    origen_celda: (i32, i32),
    radio: Option<i32>,
) -> Option<Vec<usize>> {
    let mut candidatos = Vec::new();
    candidatos_cercanos_en(cubos, origen_celda, radio, &mut candidatos).then_some(candidatos)
}

/// Firma barata de una cadena (longitud + primeros/últimos 4 bytes) para
/// descartar clases que no están en la whitelist sin llamar a memcmp.
#[inline(always)]
pub(super) fn firma_cadena(s: &str) -> u64 {
    let b = s.as_bytes();
    let n = b.len();
    let mut x = n as u64;
    if n >= 4 {
        let ini = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64;
        let fin = u32::from_le_bytes([b[n - 4], b[n - 3], b[n - 2], b[n - 1]]) as u64;
        x = x.rotate_left(7) ^ ini;
        x = x.rotate_left(11) ^ fin;
    } else {
        for &c in b {
            x = (x ^ c as u64).wrapping_mul(0x100000001b3);
        }
    }
    x
}

/// Membresía en una whitelist ordenada por `(firma_cadena, nombre)`:
/// búsqueda binaria sin recorrer los 100+ nombres por candidato.
#[inline]
pub(super) fn en_contiene_ordenada(en: &[String], def: &str, f: u64) -> bool {
    let mut lo = 0usize;
    let mut hi = en.len();
    while lo < hi {
        let mid = lo + ((hi - lo) >> 1);
        let n = &en[mid];
        let fn_ = firma_cadena(n);
        if fn_ < f {
            lo = mid + 1;
        } else if fn_ > f {
            hi = mid;
        } else {
            match n.as_str().cmp(def) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return true,
            }
        }
    }
    false
}

pub(super) fn elegir_cercano<F: Fn(&Entidad) -> bool>(
    en: &[String],
    self_id: Id,
    bando_origen: Option<&str>,
    admite_mismo_bando: bool,
    claves: Option<&ClavesElegir>,
    origen: (i32, i32),
    radio: Option<i32>,
    dominios_ataque: Option<u64>,
    entidades: &[Entidad],
    nombres: &HashMap<String, Id>,
    excluir: &[Id],
    visible: &F,
    candidatos: Option<&[usize]>,
    cubos_query: Option<CubosQuery<'_>>,
) -> Option<Id> {
    elegir_cercano_politica(
        en,
        self_id,
        bando_origen,
        false,
        admite_mismo_bando,
        claves,
        origen,
        radio,
        dominios_ataque,
        entidades,
        nombres,
        excluir,
        visible,
        candidatos,
        cubos_query,
    )
}

pub(super) fn elegir_cercano_politica<F: Fn(&Entidad) -> bool>(
    en: &[String],
    self_id: Id,
    // Bando del que elige: lo pasa el caller (que ya tiene la
    // ranura del cuerpo) en vez de rebuscarlo con un `find` O(n)
    // por llamada — con una llamada por torreta por tick, ese
    // escaneo era una fracción medida del paso en ejércitos densos.
    bando_origen: Option<&str>,
    // `solo_mismo_bando` invierte el filtro: solo aliados (apoyo).
    solo_mismo_bando: bool,
    // `true` admite candidatos del mismo bando (política del ataque);
    // `false` conserva el filtro histórico de solo hostiles.
    admite_mismo_bando: bool,
    claves: Option<&ClavesElegir>,
    origen: (i32, i32),
    radio: Option<i32>,
    dominios_ataque: Option<u64>,
    entidades: &[Entidad],
    nombres: &HashMap<String, Id>,
    excluir: &[Id],
    visible: &F,
    candidatos: Option<&[usize]>,
    cubos_query: Option<CubosQuery<'_>>,
) -> Option<Id> {
    if en.is_empty() {
        return None;
    }
    let mut firmas_en = [0u64; 8];
    let en_corta = en.len() <= firmas_en.len();
    if en_corta {
        for (i, n) in en.iter().enumerate() {
            firmas_en[i] = firma_cadena(n);
        }
    }
    let def_firmas = claves.map(|c| c.def_firmas.as_slice());
    let equipo_ids = claves.map(|c| c.equipo_ids.as_slice());
    let equipo_id_origen = match (claves, bando_origen) {
        (Some(c), Some(equipo)) => c.id_equipo(equipo),
        _ => None,
    };
    // El filtro de bando por cubos solo aplica si la consulta realmente
    // usa la malla; con radio ilimitado cae a barrido completo y el
    // chequeo de bando de `EvalCercano` sigue siendo necesario.
    let cubos_rango = cubos_query.and_then(|(cubos, origen_celda, radio_cubo)| {
        rango_cubos_cercanos_con(origen_celda, radio_cubo, cubos.lado())
            .map(|rango| (cubos, rango))
    });
    let bando_filtrado = !solo_mismo_bando
        && (admite_mismo_bando
            || (candidatos.is_none()
                && equipo_id_origen.is_some()
                && cubos_rango.is_some_and(|(cubos, _)| cubos.filtra_por_bando())));
    let mut ev = EvalCercano {
        en,
        firmas_en,
        en_corta,
        def_firmas,
        nombres_entidad: claves.map(|c| &c.nombres_entidad),
        equipo_ids: if bando_filtrado { None } else { equipo_ids },
        equipo_id_origen: if bando_filtrado { None } else { equipo_id_origen },
        bando_origen: if bando_filtrado { None } else { bando_origen },
        bando_filtrado,
        solo_mismo_bando,
        self_id,
        excluir,
        origen,
        radio2: radio.map(|r| (r as i64) * (r as i64)),
        dominios_ataque,
        nombres,
        visible,
        mejor: None,
    };
    match candidatos {
        Some(idxs) => {
            for &idx in idxs {
                ev.evaluar(idx, &entidades[idx]);
            }
        }
        None => {
            if let Some((cubos, (bloque_min, bloque_max))) = cubos_rango {
                cubos.evaluar_en_rango(
                    bloque_min,
                    bloque_max,
                    if admite_mismo_bando || solo_mismo_bando {
                        None
                    } else {
                        equipo_id_origen
                    },
                    &mut ev,
                    entidades,
                );
            } else {
                for (idx, e) in entidades.iter().enumerate() {
                    ev.evaluar(idx, e);
                }
            }
        }
    }
    ev.mejor.map(|(_, _, id)| id)
}

/// Evalúa una condición de reacción (M80.5) en el tick de think.
pub(super) fn cumple_reaccion(
    condicion: &CondicionReaccion,
    entidad: &Entidad,
    pos: (i32, i32),
    pos_de: &TablaIds,
) -> bool {
    match condicion {
        CondicionReaccion::Amenaza { radio } => entidad.memoria.amenaza.is_some_and(|amenaza| {
            pos_de.get(&amenaza).is_some_and(|(tx, ty)| {
                radio.is_none_or(|radio| {
                    let dx = *tx as i64 - pos.0 as i64;
                    let dy = *ty as i64 - pos.1 as i64;
                    dx * dx + dy * dy <= (radio as i64) * (radio as i64)
                })
            })
        }),
        CondicionReaccion::Objetivo => entidad
            .memoria
            .objetivo
            .is_some_and(|objetivo| pos_de.contains_key(&objetivo)),
        CondicionReaccion::ObjetivoCerca { radio } => {
            entidad.memoria.objetivo.is_some_and(|objetivo| {
                pos_de.get(&objetivo).is_some_and(|(tx, ty)| {
                    let dx = *tx as i64 - pos.0 as i64;
                    let dy = *ty as i64 - pos.1 as i64;
                    dx * dx + dy * dy <= (*radio as i64) * (*radio as i64)
                })
            })
        }
        CondicionReaccion::Lejos { radio } => entidad.memoria.casa.is_some_and(|casa| {
            let dx = pos.0 as i64 - casa.x as i64;
            let dy = pos.1 as i64 - casa.y as i64;
            dx * dx + dy * dy >= (*radio as i64) * (*radio as i64)
        }),
        CondicionReaccion::HpBajo { lte } => entidad.hp.is_some_and(|hp| hp <= *lte),
        CondicionReaccion::Siempre => true,
    }
}

/// Posición de la ranura de memoria que usa una intención.
pub(super) fn posicion_de_ranura(
    ranura: Ranura,
    entidad: &Entidad,
    pos_de: &TablaIds,
) -> Option<(i32, i32)> {
    let id = match ranura {
        Ranura::Objetivo => entidad.memoria.objetivo,
        Ranura::Amenaza => entidad.memoria.amenaza,
    }?;
    pos_de.get(&id).copied()
}

/// Llena un tramo de hasta 64 celdas de `asegurar_pasa_tabla` con
/// `tile_pasa` de id completo: sin bounds check en la máscara.
#[inline]
pub(super) fn llenar_tramo_paso(
    ids_w: &[u16],
    sol_w: &[bool],
    t_w: &mut [bool],
    c_w: &mut [u32],
    tile_pasa: &[Option<u64>; TILES_DENSOS],
    tile_costos_denso: &[u32; TILES_DENSOS],
    dominios: u64,
) -> u64 {
    let mut acum = 0u64;
    let mut bit = 1u64;
    for (((&id, &sol), t_slot), c_slot) in ids_w
        .iter()
        .zip(sol_w)
        .zip(t_w.iter_mut())
        .zip(c_w.iter_mut())
    {
        let mascara = tile_pasa[id as usize];
        let v = match mascara {
            Some(mascara) => mascara & dominios != 0,
            None => !sol,
        };
        *t_slot = v;
        if v {
            acum |= bit;
            *c_slot = tile_costos_denso[id as usize];
        }
        bit <<= 1;
    }
    acum
}

#[inline]
pub(super) fn bit_clara(clara: &[u64], palabras: usize, x: usize, y: usize) -> bool {
    clara
        .get(y * palabras + (x >> 6))
        .is_some_and(|w| (w >> (x & 63)) & 1 != 0)
}
