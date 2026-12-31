//! Ítems, celdas, inventario, embarque y engendrado de `Mundo` (capa
//! interacción/contenido): consulta y acción de bolsas, estaciones, tiles/
//! casillas, drops, pasajeros y spawn. Módulo hijo para aligerar `mundo.rs`;
//! sin cambio de superficie pública.

use super::*;

impl Mundo {
    /// Volumen ocupado en un vehículo (suma de sus pasajeros).
    pub(super) fn volumen_ocupada(&self, vehiculo: Id) -> i64 {
        let Some(v) = self
            .indice_por_id(vehiculo)
            .and_then(|idx| self.entidades.get(idx))
        else {
            return 0;
        };
        v.pasajeros
            .iter()
            .filter_map(|pid| {
                self.indice_por_id(*pid)
                    .and_then(|idx| self.entidades.get(idx))
                    .map(|e| e.volumen as i64)
            })
            .sum()
    }

    /// ¿Cabe un cuerpo con ese radio/dominios en `pos`?
    /// Espejo de `puede_engendrar` sin registro de def: sirve al
    /// desembarque, donde la unidad ya existe y conserva identidad.
    fn sitio_libre_para(
        &self,
        excluir: Id,
        pos: Pos,
        radio: i32,
        dominios: u64,
    ) -> bool {
        if let Some(mapa) = &self.mapa {
            let max_x = mapa.ancho() as i64 * 1024;
            let max_y = mapa.alto() as i64 * 1024;
            if pos.x < 0 || pos.y < 0 || pos.x as i64 >= max_x || pos.y as i64 >= max_y {
                return false;
            }
            if !self.pasa(
                dominios,
                pos.x.div_euclid(1024),
                pos.y.div_euclid(1024),
            ) {
                return false;
            }
        }
        for e in &self.entidades {
            if e.id == excluir || matches!(e.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            let radio_efectivo = self.radio_efectiva(e) as i64;
            if radio_efectivo <= 0 {
                continue;
            }
            let dx = e.pos.x as i64 - pos.x as i64;
            let dy = e.pos.y as i64 - pos.y as i64;
            let r = radio as i64 + radio_efectivo;
            if dx * dx + dy * dy < r * r {
                return false;
            }
        }
        true
    }

    /// Primer sitio libre en espiral alrededor del origen (anillos
    /// de Chebyshev 0..=3, orden (anillo, dy, dx)): determinista.
    fn sitio_desembarque(
        &self,
        origen: Pos,
        radio: i32,
        dominios: u64,
        excluir: Id,
    ) -> Option<Pos> {
        let (cx, cy) = origen.celda();
        let mut offsets: Vec<(i32, i32)> = Vec::new();
        for dy in -3..=3 {
            for dx in -3..=3 {
                offsets.push((dx, dy));
            }
        }
        offsets.sort_by_key(|&(dx, dy)| (dx.abs().max(dy.abs()), dy, dx));
        for (dx, dy) in offsets {
            let pos = Pos::new((cx + dx) * 1024 + 512, (cy + dy) * 1024 + 512);
            if self.sitio_libre_para(excluir, pos, radio, dominios) {
                return Some(pos);
            }
        }
        None
    }

    /// Posición de los drops al morir: si el cuerpo está suspendido
    /// (`DentroDe`), la posición actual del vehículo; si el vehículo ya
    /// no existe, la posición propia como respaldo.
    pub(super) fn pos_drops_al_morir(&self, idx: usize) -> Pos {
        let entidad = &self.entidades[idx];
        match entidad.ubicacion {
            Ubicacion::DentroDe(vehiculo) => self
                .entidades
                .iter()
                .find(|e| e.id == vehiculo)
                .map_or(entidad.pos, |vehiculo| vehiculo.pos),
            Ubicacion::Libre => entidad.pos,
        }
    }

    /// Retira a un pasajero del mundo (política matar / sin sitio):
    /// emite su muerte y lo saca de la lista de su vehículo.
    fn retirar_pasajero(&mut self, pid: Id) {
        if let Some(idx) = self.entidades.iter().position(|e| e.id == pid) {
            let vehiculo = match self.entidades[idx].ubicacion {
                Ubicacion::DentroDe(v) => Some(v),
                Ubicacion::Libre => None,
            };
            let pos = self.pos_drops_al_morir(idx);
            let drops = self.entidades[idx].drops.clone();
            self.entidades.remove(idx);
            self.nombres.retain(|_, v| *v != pid);
            self.soltar_drops(pos, &drops);
            self.hechos.push(Hecho::Muerte {
                victima: pid,
                agresor: None,
            });
            if let Some(v) = vehiculo
                && let Some(veh) = self.entidades.iter_mut().find(|e| e.id == v)
            {
                veh.pasajeros.retain(|p| *p != pid);
            }
        }
    }

    /// Desembarca a los pasajeros indicados (uno o todos en orden de
    /// abordaje): aparecen en espiral alrededor del casco; sin sitio,
    /// mueren (política del vehículo). Sin conductor también baja.
    pub fn desembarcar(&mut self, vehiculo: Id, pasajero: Option<Id>) {
        let Some(vidx) = self.entidades.iter().position(|e| e.id == vehiculo) else {
            return;
        };
        let objetivos: Vec<Id> = match pasajero {
            Some(p) if self.entidades[vidx].pasajeros.contains(&p) => vec![p],
            Some(_) => return,
            None => self.entidades[vidx].pasajeros.clone(),
        };
        let (vpos, politica) = {
            let v = &self.entidades[vidx];
            (v.pos, v.transporte_al_morir)
        };
        for pid in &objetivos {
            let Some(pidx) = self.entidades.iter().position(|e| e.id == *pid) else {
                continue;
            };
            let (radio, dominios) = (self.entidades[pidx].radio, self.entidades[pidx].dominios);
            match self.sitio_desembarque(vpos, radio, dominios, *pid) {
                Some(pos) => {
                    let e = &mut self.entidades[pidx];
                    e.pos = pos;
                    e.ubicacion = Ubicacion::Libre;
                    e.vel = (0, 0);
                    e.camino.clear();
                    e.camino_indice = 0;
                    e.embarcando = None;
                    e.embarque_limite = 0;
                }
                None => {
                    let _ = politica;
                    self.retirar_pasajero(*pid);
                }
            }
        }
        let lista_viva: Vec<Id> = self
            .entidades
            .iter()
            .find(|e| e.id == vehiculo)
            .map(|v| v.pasajeros.clone())
            .unwrap_or_default();
        let vivos: Vec<Id> = lista_viva
            .iter()
            .copied()
            .filter(|pid| {
                self.entidades
                    .iter()
                    .any(|e| e.id == *pid && e.ubicacion == Ubicacion::DentroDe(vehiculo))
            })
            .collect();
        if let Some(v) = self.entidades.iter_mut().find(|e| e.id == vehiculo) {
            v.pasajeros = vivos;
        }
    }

    /// Antes de retirar a un cuerpo: saca a un pasajero de la lista de
    /// su vehículo y resuelve a los pasajeros de un vehículo que
    /// muere según su política (eyectar en espiral o matar). Devuelve
    /// el índice nuevo del cuerpo a retirar (los pasajeros retirados
    /// pueden haber corrido los índices).
    pub(super) fn resolver_pasajeros_al_retirar(&mut self, idx: usize) -> usize {
        let id = self.entidades[idx].id;
        if let Ubicacion::DentroDe(vehiculo) = self.entidades[idx].ubicacion
            && let Some(v) = self.entidades.iter_mut().find(|e| e.id == vehiculo)
        {
            v.pasajeros.retain(|p| *p != id);
        }
        let pasajeros = std::mem::take(&mut self.entidades[idx].pasajeros);
        if pasajeros.is_empty() {
            return idx;
        }
        let (politica, vpos) = {
            let v = &self.entidades[idx];
            (v.transporte_al_morir, v.pos)
        };
        for pid in pasajeros {
            match politica {
                TransporteAlMorir::Matar => self.retirar_pasajero(pid),
                TransporteAlMorir::Eyectar => {
                    let Some(pidx) = self.entidades.iter().position(|e| e.id == pid) else {
                        continue;
                    };
                    let (radio, dominios) =
                        (self.entidades[pidx].radio, self.entidades[pidx].dominios);
                    match self.sitio_desembarque(vpos, radio, dominios, pid) {
                        Some(pos) => {
                            let e = &mut self.entidades[pidx];
                            e.pos = pos;
                            e.ubicacion = Ubicacion::Libre;
                            e.vel = (0, 0);
                            e.camino.clear();
                            e.camino_indice = 0;
                            e.embarcando = None;
                            e.embarque_limite = 0;
                        }
                        None => self.retirar_pasajero(pid),
                    }
                }
            }
        }
        self.entidades
            .iter()
            .position(|e| e.id == id)
            .unwrap_or(idx)
    }

    /// Retira una entidad por orden administrativa (`Orden::Despawn`):
    /// no es una muerte, no suelta drops ni emite `Hecho::Muerte`.
    /// No-op si el id no existe o ya fue retirado. Limpia de forma
    /// determinista todas las referencias que apuntaban a ella
    /// (designación, locks, memoria, embarques, pasajeros, nombres,
    /// asiento/controladores y proyectiles). Los pasajeros de un
    /// vehículo despawnado siguen la política `transporte_al_morir`.
    pub(super) fn despawn_entidad(&mut self, id: Id) {
        let Some(idx) = self.indice_por_id(id) else {
            return;
        };
        let era_anclado = self.entidades[idx].anclado;
        let idx = self.resolver_pasajeros_al_retirar(idx);
        if idx >= self.entidades.len() || self.entidades[idx].id != id {
            // La resolución de pasajeros pudo retirar/reindexar; buscar de nuevo.
            let Some(idx) = self.indice_por_id(id) else {
                self.limpiar_referencias_entidad(id);
                return;
            };
            self.entidades.remove(idx);
        } else {
            self.entidades.remove(idx);
        }
        if era_anclado {
            self.invalidar_anclados();
        }
        self.nombres.retain(|_, v| *v != id);
        if self.asiento == Some(id) {
            self.asiento = None;
        }
        self.externos.remove(&id);
        self.empuje_pendiente.remove(&id);
        self.limpiar_referencias_entidad(id);
    }

    /// Limpia todas las referencias persistidas en otros cuerpos o
    /// proyectiles que apuntan a `id`. Es idempotente y determinista:
    /// recorre el vector de entidades en su orden estable.
    fn limpiar_referencias_entidad(&mut self, id: Id) {
        for entidad in &mut self.entidades {
            if entidad.designacion == Some(id) {
                entidad.designacion = None;
            }
            for torreta in &mut entidad.torretas {
                if torreta.lock == Some(id) {
                    torreta.lock = None;
                }
            }
            if entidad.memoria.objetivo == Some(id) {
                entidad.memoria.objetivo = None;
            }
            if entidad.memoria.amenaza == Some(id) {
                entidad.memoria.amenaza = None;
            }
            if entidad.embarcando == Some(id) {
                entidad.embarcando = None;
                entidad.embarque_limite = 0;
                entidad.embarque_ultima_dist2 = i64::MAX;
                entidad.embarque_sin_progreso = 0;
            }
            entidad.pasajeros.retain(|p| *p != id);
            if entidad.ubicacion == Ubicacion::DentroDe(id) {
                entidad.ubicacion = Ubicacion::Libre;
            }
        }
        for proyectil in &mut self.proyectiles {
            if proyectil.dueño == Some(id) {
                proyectil.dueño = None;
            }
            if proyectil.target == Some(id) {
                proyectil.target = None;
            }
        }
    }

    /// Pasajero suspendido: sigue la posición del vehículo (snapshot
    /// del tick) y no juega este tick. Devuelve true si lo saltó.
    pub(super) fn sincronizar_pasajero(
        &mut self,
        i: usize,
        pos_de: &TablaIds,
    ) -> bool {
        let Ubicacion::DentroDe(vehiculo) = self.entidades[i].ubicacion else {
            return false;
        };
        let destino = pos_de.get(&vehiculo).copied().and_then(|(x, y)| {
            pos_de
                .indice(&vehiculo)
                .and_then(|idx| self.entidades.get(idx))
                .map(|_| (x, y))
        });
        match destino {
            Some((x, y)) => {
                let e = &mut self.entidades[i];
                e.pos = Pos::new(x, y);
                e.vel = (0, 0);
                true
            }
            None => {
                // Vehículo ausente de los índices activos (murió o es
                // pasajero): el pasajero se suelta donde está.
                self.entidades[i].ubicacion = Ubicacion::Libre;
                false
            }
        }
    }

    /// Chequeo de embarque pendiente al inicio del turno de la
    /// unidad: vence, aborta sin progreso o aborda si entró en el
    /// radio y cabe. Devuelve true si abordó (no juega este tick).
    pub(super) fn embarque_chequear(&mut self, i: usize, pos_de: &TablaIds) -> bool {
        let Some(vehiculo) = self.entidades[i].embarcando else {
            return false;
        };
        let unidad_id = self.entidades[i].id;
        let cancelar = |mundo: &mut Mundo| {
            mundo.entidades[i].embarcando = None;
            mundo.entidades[i].embarque_limite = 0;
        };
        let Some(vi) = self.indice_por_id(vehiculo) else {
            cancelar(self);
            return false;
        };
        if !matches!(self.entidades[vi].ubicacion, Ubicacion::Libre) {
            cancelar(self);
            return false;
        }
        let limite = self.entidades[i].embarque_limite;
        if limite > 0 && self.tick >= limite {
            cancelar(self);
            return false;
        }
        let Some(&(vx, vy)) = pos_de.get(&vehiculo) else {
            cancelar(self);
            return false;
        };
        let (ux, uy) = (self.entidades[i].pos.x, self.entidades[i].pos.y);
        let dx = vx as i64 - ux as i64;
        let dy = vy as i64 - uy as i64;
        let dist2 = dx * dx + dy * dy;
        let alcance = self.entidades[i].radio_embarque as i64
            + self.entidades[vi].radio as i64
            + self.entidades[i].radio as i64;
        if dist2 <= alcance * alcance {
            let (bando_u, volumen_u, capacidad_u, lleva) = {
                let u = &self.entidades[i];
                (u.bando.clone(), u.volumen as i64, u.capacidad_volumen, !u.pasajeros.is_empty())
            };
            let (bando_v, capacidad_v) = {
                let v = &self.entidades[vi];
                (v.bando.clone(), v.capacidad_volumen as i64)
            };
            let ocupada = self.volumen_ocupada(vehiculo);
            let cabe = self.mismo_equipo_transporte(bando_u.as_deref(), bando_v.as_deref())
                && capacidad_v > 0
                && capacidad_u == 0
                && !lleva
                && ocupada + volumen_u <= capacidad_v;
            if !cabe {
                cancelar(self);
                return false;
            }
            {
                let u = &mut self.entidades[i];
                u.ubicacion = Ubicacion::DentroDe(vehiculo);
                u.vel = (0, 0);
                u.camino.clear();
                u.camino_indice = 0;
                u.embarcando = None;
                u.embarque_limite = 0;
            }
            if let Some(v) = self.entidades.get_mut(vi)
                && !v.pasajeros.contains(&unidad_id)
            {
                v.pasajeros.push(unidad_id);
            }
            return true;
        }
        let e = &mut self.entidades[i];
        if dist2 >= e.embarque_ultima_dist2 {
            e.embarque_sin_progreso += 1;
            if e.embarque_sin_progreso > 90 {
                e.embarcando = None;
                e.embarque_limite = 0;
            }
        } else {
            e.embarque_sin_progreso = 0;
            e.embarque_ultima_dist2 = dist2;
        }
        false
    }

    pub fn vars(&self) -> HashMap<String, i64> {
        self.vars.clone()
    }

    /// Vista prestada de las vars globales (la Foto las lee sin clonar).
    pub(crate) fn vars_ref(&self) -> &HashMap<String, i64> {
        &self.vars
    }

    /// Definiciones declaradas de las vars globales (`init`/`min`/`max`).
    /// Lectura pura: no muta el mundo ni crea estado.
    pub fn vars_globales_def(&self) -> &HashMap<String, VarDef> {
        &self.vars_globales_def
    }

    /// Stocks de todos los bandos.
    pub fn stocks(&self) -> HashMap<String, HashMap<String, i64>> {
        self.stocks.clone()
    }

    /// Vista prestada de los stocks por bando (la Foto los lee sin clonar).
    pub(crate) fn stocks_ref(&self) -> &HashMap<String, HashMap<String, i64>> {
        &self.stocks
    }

    /// Stock de un bando; `None` si el bando no está declarado.
    pub fn stock_de(&self, bando: &str) -> Option<&HashMap<String, i64>> {
        self.stocks.get(bando)
    }

    /// Valor de un stock concreto de un bando (lectura para HUDs de
    /// facción): 0 si el bando o el stock no están declarados. No
    /// muta el mundo ni el mapa de stocks.
    pub fn stock_bando(&self, bando: &str, stock: &str) -> i64 {
        self.stocks
            .get(bando)
            .and_then(|stocks| stocks.get(stock))
            .copied()
            .unwrap_or(0)
    }

    /// Vars de una entidad por id; `None` si la entidad no existe.
    pub fn vars_de(&self, id: Id) -> Option<&HashMap<String, i64>> {
        self.entidades.iter().find(|e| e.id == id).map(|e| &e.vars)
    }

    /// Bolsas nombradas de una entidad.
    pub fn contenedores_de(&self, id: Id) -> Option<&HashMap<String, HashMap<String, u32>>> {
        self.entidades
            .iter()
            .find(|e| e.id == id)
            .map(|e| &e.contenedores)
    }

    /// Uso actual de cada dimensión declarada por el contenedor: suma
    /// `dimensiones × cantidad` de sus ítems. Para paneles y clientes.
    pub fn capacidad_usada(&self, id: Id, contenedor: &str) -> HashMap<String, u64> {
        let Some(entidad) = self.entidades.iter().find(|entidad| entidad.id == id) else {
            return HashMap::new();
        };
        let Some(def) = entidad.contenedores_def.get(contenedor) else {
            return HashMap::new();
        };
        let vacia = HashMap::new();
        let bolsa = entidad.contenedores.get(contenedor).unwrap_or(&vacia);
        def.capacidad
            .keys()
            .map(|dimension| {
                let usado = bolsa
                    .iter()
                    .map(|(item, cantidad)| {
                        self.items
                            .get(item)
                            .and_then(|def| def.dimensiones.get(dimension))
                            .map_or(0, |valor| u64::from(*valor) * u64::from(*cantidad))
                    })
                    .sum();
                (dimension.clone(), usado)
            })
            .collect()
    }

    /// Valida si un contenedor puede recibir un ítem: tags
    /// (`acepta`), stacks distintos (`max`) y capacidad por dimensión.
    /// No mira el origen; la transferencia completa lo hace abajo.
    pub fn puede_recibir(
        &self,
        id: Id,
        contenedor: &str,
        item: &str,
        cantidad: u32,
    ) -> Result<(), &'static str> {
        let Some(entidad) = self.entidades.iter().find(|entidad| entidad.id == id) else {
            return Err("sin_entidad");
        };
        let vacia = HashMap::new();
        let bolsa = entidad.contenedores.get(contenedor).unwrap_or(&vacia);
        self.validar_recibir_en_bolsa(
            entidad,
            contenedor,
            bolsa,
            std::iter::once((item, cantidad)),
        )
    }

    /// Núcleo de la validación de recepción: la bolsa puede ser
    /// la viva o una proyección (recetas). El dueño/bando no entra aquí.
    fn validar_recibir_en_bolsa<'a>(
        &self,
        entidad: &Entidad,
        contenedor: &str,
        bolsa: &HashMap<String, u32>,
        items: impl Iterator<Item = (&'a str, u32)>,
    ) -> Result<(), &'static str> {
        let items: Vec<(&str, u32)> = items.collect();
        if items.is_empty() || items.iter().any(|(_, cantidad)| *cantidad == 0) {
            return Err("cantidad_cero");
        }
        let Some(def) = entidad.contenedores_def.get(contenedor) else {
            return Ok(());
        };
        let mut nuevos: HashSet<&str> = HashSet::new();
        for (item, _) in &items {
            let def_item = self.items.get(*item);
            if !def.acepta.is_empty()
                && !def_item.is_some_and(|def_item| {
                    def_item
                        .tags
                        .iter()
                        .any(|tag| def.acepta.iter().any(|acepta| acepta == tag))
                })
            {
                return Err("no_acepta");
            }
            if !bolsa.contains_key(*item) {
                nuevos.insert(*item);
            }
        }
        if let Some(max) = def.max
            && bolsa.len() as u32 + nuevos.len() as u32 > max
        {
            return Err("lleno");
        }
        for (dimension, tope) in &def.capacidad {
            let usado: u64 = bolsa
                .iter()
                .map(|(id, cuenta)| {
                    self.items
                        .get(id)
                        .and_then(|def| def.dimensiones.get(dimension))
                        .map_or(0, |dimension| u64::from(*dimension) * u64::from(*cuenta))
                })
                .sum();
            let entra: u64 = items
                .iter()
                .map(|(item, cantidad)| {
                    self.items
                        .get(*item)
                        .and_then(|def| def.dimensiones.get(dimension))
                        .map_or(0, |dimension| u64::from(*dimension) * u64::from(*cantidad))
                })
                .sum();
            if usado.saturating_add(entra) > u64::from(*tope) {
                return Err("sin_capacidad");
            }
        }
        Ok(())
    }

    /// Valida una receta completa: el actor tiene el coste y la
    /// producción cabe en `principal` después de consumirlo. La
    /// proyección usa el mismo orden determinista que `consumir_en_bolsas`.
    pub fn puede_elaborar(
        &self,
        id: Id,
        consume: &HashMap<String, u32>,
        produce: &HashMap<String, u32>,
    ) -> Result<(), &'static str> {
        let Some(entidad) = self.entidades.iter().find(|entidad| entidad.id == id) else {
            return Err("sin_entidad");
        };
        if !consume
            .iter()
            .all(|(item, cantidad)| entidad.tiene_item(item, *cantidad))
        {
            return Err("no_tiene");
        }
        if produce.is_empty() {
            return Ok(());
        }
        let mut bolsas = entidad.contenedores.clone();
        consumir_en_bolsas(&mut bolsas, consume.iter());
        let vacia = HashMap::new();
        let principal = bolsas.get("principal").unwrap_or(&vacia);
        self.validar_recibir_en_bolsa(
            entidad,
            "principal",
            principal,
            produce
                .iter()
                .map(|(item, cantidad)| (item.as_str(), *cantidad)),
        )
    }

    /// Primer contenedor de equipo (orden determinista) que acepta el
    /// ítem y tiene lugar. Un ítem con `ataque` prefiere un slot con
    /// `emisor`; si no hay, cae al primero que acepte. La
    /// oferta `Equipar` lleva el nombre y el ejecutor revalida.
    pub fn equipo_para(&self, id: Id, item: &str) -> Option<String> {
        let entidad = self.entidades.iter().find(|entidad| entidad.id == id)?;
        let candidatos: Vec<String> = entidad
            .contenedores_ordenados()
            .into_iter()
            .filter(|nombre| {
                entidad.es_equipo(nombre) && self.puede_recibir(id, nombre, item, 1).is_ok()
            })
            .collect();
        if self.items.get(item).is_some_and(|def| def.ataque.is_some())
            && let Some(nombre) = candidatos.iter().find(|nombre| {
                entidad
                    .contenedores_def
                    .get(*nombre)
                    .is_some_and(|def| def.emisor.is_some())
            })
        {
            return Some(nombre.clone());
        }
        candidatos.into_iter().next()
    }

    /// Torreta materializada por un ítem de un slot con emisor.
    /// Sin ataque en el ítem no hay torreta.
    fn torreta_de_item(&self, item: &str, contenedor: &str, emisor: &EmisorDef) -> Option<Torreta> {
        let ataque = self.items.get(item)?.ataque.clone()?;
        let arco = emisor.arco;
        let mut objetivo = emisor.objetivo.clone();
        if let Some(objetivo) = &mut objetivo {
            ordenar_objetivo_en(objetivo);
        }
        Some(Torreta {
            offset: emisor.offset,
            giro: emisor.giro,
            arco,
            canon: emisor.canon,
            ataque: Some(ataque),
            objetivo,
            rumbo: arco.map(|(centro, _)| centro).unwrap_or(0),
            cooldown: 0,
            carga: 0,
            cargando: false,
            lock: None,
            cuando: emisor.cuando.clone(),
            auto: emisor.auto,
            origen: Some(OrigenTorreta {
                contenedor: contenedor.to_string(),
                item: item.to_string(),
            }),
            retorno: emisor.retorno,
            manual_rumbo: None,
            manual_ticks: 0,
            ticks_sin_lock: 0,
            descanso: emisor.descanso,
            descanso_dir: 0,
            descanso_pausa: 0,
            predecir: false,
        })
    }

    /// Rehace las torretas de un cuerpo: conserva las base y reconstruye
    /// las de los slots con `emisor` a partir del ítem activo. Si el
    /// mismo ítem sigue, conserva rumbo/cooldown/lock/carga; si cambió,
    /// la torreta nace fresca.
    pub(crate) fn reconciliar_torretas(&mut self, id: Id) {
        // El nacimiento llama aquí justo tras hacer push: mirar el último
        // evita el barrido O(n) en el caso común de spawn.
        let Some(entidad) = self
            .entidades
            .last()
            .filter(|entidad| entidad.id == id)
            .or_else(|| self.entidades.iter().find(|entidad| entidad.id == id))
        else {
            return;
        };
        // Sin torretas de origen equipado ni emisores utilizables, el
        // conjunto no puede cambiar: evita clonar torretas y armar mapas
        // en cada nacimiento.
        if entidad.torretas.iter().all(|t| t.origen.is_none())
            && (entidad.contenedores.is_empty()
                || entidad
                    .contenedores_def
                    .values()
                    .all(|d| d.emisor.is_none()))
        {
            return;
        }
        let actuales = entidad.torretas.clone();
        let mut base: Vec<Torreta> = Vec::new();
        let mut previas: HashMap<String, Torreta> = HashMap::new();
        for torreta in &actuales {
            match &torreta.origen {
                None => base.push(torreta.clone()),
                Some(origen) => {
                    previas.insert(origen.contenedor.clone(), torreta.clone());
                }
            }
        }
        let mut equipos: Vec<(String, EmisorDef)> = entidad
            .contenedores_def
            .iter()
            .filter_map(|(nombre, def)| def.emisor.clone().map(|emisor| (nombre.clone(), emisor)))
            .collect();
        equipos.sort_by(|a, b| a.0.cmp(&b.0));
        let mut nuevas = base;
        for (contenedor, emisor) in equipos {
            let Some(bolsa) = entidad.contenedores.get(&contenedor) else {
                continue;
            };
            // `emisor` exige `max: 1`: el mínimo ordenado es el único.
            let Some(item) = bolsa.keys().min() else {
                continue;
            };
            let Some(torreta) = self.torreta_de_item(item, &contenedor, &emisor) else {
                continue;
            };
            let torreta = match previas.remove(&contenedor) {
                Some(previa)
                    if previa
                        .origen
                        .as_ref()
                        .is_some_and(|origen| origen.item.as_str() == item.as_str()) =>
                {
                    let mut nueva = torreta;
                    nueva.rumbo = previa.rumbo;
                    nueva.cooldown = previa.cooldown;
                    nueva.carga = previa.carga;
                    nueva.lock = previa.lock;
                    nueva.manual_rumbo = previa.manual_rumbo;
                    nueva.manual_ticks = previa.manual_ticks;
                    nueva.ticks_sin_lock = previa.ticks_sin_lock;
                    nueva.descanso_dir = previa.descanso_dir;
                    nueva.descanso_pausa = previa.descanso_pausa;
                    nueva
                }
                _ => torreta,
            };
            nuevas.push(torreta);
        }
        if nuevas != actuales
            && let Some(entidad) = self.entidades.iter_mut().find(|entidad| entidad.id == id)
        {
            entidad.torretas = nuevas;
        }
    }

    /// Valida una transferencia completa sin mutar: origen con la
    /// cantidad exacta y destino que acepta. Atómica por contrato: si
    /// no cabe entero, no se mueve nada.
    pub fn puede_transferir(
        &self,
        desde: Id,
        desde_contenedor: &str,
        hacia: Id,
        hacia_contenedor: &str,
        item: &str,
        cantidad: u32,
    ) -> Result<(), &'static str> {
        if cantidad == 0 {
            return Err("cantidad_cero");
        }
        let Some(origen) = self.entidades.iter().find(|entidad| entidad.id == desde) else {
            return Err("sin_entidad");
        };
        if !self.entidades.iter().any(|entidad| entidad.id == hacia) {
            return Err("sin_entidad");
        }
        if desde == hacia && desde_contenedor == hacia_contenedor {
            return Err("mismo_contenedor");
        }
        let disponible = origen
            .contenedores
            .get(desde_contenedor)
            .and_then(|bolsa| bolsa.get(item))
            .copied()
            .unwrap_or(0);
        if disponible < cantidad {
            return Err("no_tiene");
        }
        self.puede_recibir(hacia, hacia_contenedor, item, cantidad)
    }

    /// Mueve ítems entre contenedores. Solo muta si el origen tiene la
    /// cantidad completa y el destino los acepta; no crea contenedores
    /// vacíos en el origen.
    pub(crate) fn transferir_item(
        &mut self,
        desde: Id,
        desde_contenedor: &str,
        hacia: Id,
        hacia_contenedor: &str,
        item: &str,
        cantidad: u32,
    ) -> bool {
        if self
            .puede_transferir(
                desde,
                desde_contenedor,
                hacia,
                hacia_contenedor,
                item,
                cantidad,
            )
            .is_err()
        {
            return false;
        }
        let Some(origen_idx) = self.entidades.iter().position(|e| e.id == desde) else {
            return false;
        };
        let Some(destino_idx) = self.entidades.iter().position(|e| e.id == hacia) else {
            return false;
        };
        let disponible = self.entidades[origen_idx]
            .contenedores
            .get(desde_contenedor)
            .and_then(|b| b.get(item))
            .copied()
            .unwrap_or(0);
        {
            let bolsa = self.entidades[origen_idx]
                .contenedores
                .get_mut(desde_contenedor)
                .expect("bolsa comprobada");
            let resto = disponible - cantidad;
            if resto == 0 {
                bolsa.remove(item);
            } else {
                bolsa.insert(item.to_string(), resto);
            }
        }
        if self.entidades[origen_idx]
            .contenedores
            .get(desde_contenedor)
            .is_some_and(HashMap::is_empty)
        {
            self.entidades[origen_idx]
                .contenedores
                .remove(desde_contenedor);
        }
        *self.entidades[destino_idx]
            .contenedores
            .entry(hacia_contenedor.to_string())
            .or_default()
            .entry(item.to_string())
            .or_insert(0) += cantidad;
        self.reconciliar_torretas(desde);
        if hacia != desde {
            self.reconciliar_torretas(hacia);
        }
        true
    }

    /// Da una cantidad de un ítem válido a una bolsa nombrada. Atómica:
    /// valida el ítem y que quepa entero con las mismas reglas que
    /// `transferir_item`; si no, no muta nada.
    pub(crate) fn dar_item(
        &mut self,
        id: Id,
        contenedor: &str,
        item: &str,
        cantidad: u32,
    ) -> bool {
        if cantidad == 0
            || item.is_empty()
            || !self.items.contains_key(item)
            || self
                .puede_recibir(id, contenedor, item, cantidad)
                .is_err()
        {
            return false;
        }
        let Some(entidad) = self.entidades.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        let previo = entidad
            .contenedores
            .get(contenedor)
            .and_then(|bolsa| bolsa.get(item))
            .copied()
            .unwrap_or(0);
        let Some(actual) = previo.checked_add(cantidad) else {
            return false;
        };
        entidad
            .contenedores
            .entry(contenedor.to_string())
            .or_default()
            .insert(item.to_string(), actual);
        self.reconciliar_torretas(id);
        true
    }

    /// Retira una cantidad de un ítem de una bolsa nombrada. Atómica:
    /// si falta cantidad no retira nada; si la bolsa queda vacía, se
    /// elimina en vez de dejar un contenedor vacío.
    pub(crate) fn quitar_item(
        &mut self,
        id: Id,
        contenedor: &str,
        item: &str,
        cantidad: u32,
    ) -> bool {
        if cantidad == 0 {
            return false;
        }
        let Some(idx) = self.entidades.iter().position(|e| e.id == id) else {
            return false;
        };
        let disponible = self.entidades[idx]
            .contenedores
            .get(contenedor)
            .and_then(|bolsa| bolsa.get(item))
            .copied()
            .unwrap_or(0);
        if disponible < cantidad {
            return false;
        }
        {
            let bolsa = self.entidades[idx]
                .contenedores
                .get_mut(contenedor)
                .expect("bolsa comprobada");
            let resto = disponible - cantidad;
            if resto == 0 {
                bolsa.remove(item);
            } else {
                bolsa.insert(item.to_string(), resto);
            }
        }
        if self.entidades[idx]
            .contenedores
            .get(contenedor)
            .is_some_and(HashMap::is_empty)
        {
            self.entidades[idx].contenedores.remove(contenedor);
        }
        self.reconciliar_torretas(id);
        true
    }

    /// Valida un uso dirigido a celda sin mutar: ítem en bolsa,
    /// rango, mapa, todos los efectos y coste completo. Un fallo no
    /// consume nada.
    pub fn validar_uso_en_celda(
        &self,
        actor: Id,
        item: &str,
        x: i32,
        y: i32,
    ) -> Result<(), &'static str> {
        let origen = self
            .entidades
            .iter()
            .find(|entidad| entidad.id == actor)
            .ok_or("no_registrado")?;
        if !origen.tiene_item(item, 1) {
            return Err("sin_item");
        }
        if let Some(cerca) = self.cercania_item.get(item)
            && !self.item_cerca_cumple(origen, cerca)
        {
            return Err("sin_progreso");
        }
        let uso = self.usos.get(item).ok_or("no_registrado")?;
        if uso.efectos.len() != 1 {
            return Err("no_registrado");
        }
        let (ox, oy) = origen.pos.celda();
        let dx = x.abs_diff(ox);
        let dy = y.abs_diff(oy);
        if dx > uso.rango || dy > uso.rango {
            return Err("fuera_de_alcance");
        }
        let mapa = self.mapa.as_ref().ok_or("el juego no declara mapa")?;
        if x < 0 || y < 0 || x >= mapa.ancho() || y >= mapa.alto() {
            return Err("fuera del mapa");
        }
        for efecto in &uso.efectos {
            match efecto {
                EfectoUso::SetTile { tile } => {
                    let id = self.tile_id(tile).ok_or("no_registrado")?;
                    let tile_ahi = self.tile_actual(x, y);
                    let validacion = self.validar_set_tile(x, y, id);
                    if tile_ahi == Some(id) {
                        return Err("sin_progreso");
                    }
                    if let Some(sobre) = uso.sobre.as_deref().filter(|s| !s.is_empty()) {
                        let nombre_ahi = tile_ahi
                            .and_then(|t| self.tile_def(t))
                            .map(|d| d.id.as_str());
                        if !nombre_ahi
                            .is_some_and(|n| sobre.iter().any(|s| s == n))
                        {
                            return Err("sin_progreso");
                        }
                    }
                    validacion.map_err(|_| "sin_progreso")?;
                }
                EfectoUso::Engendrar { def } => {
                    let Some(cuerpo) = self.spawn_defs.get(def) else {
                        return Err("no_registrado");
                    };
                    let pos = Pos::centro_celda(x, y);
                    if self.ruta_toca(pos, cuerpo.radio as i64) || !self.puede_engendrar(def, pos) {
                        return Err("sin_progreso");
                    }
                }
            }
        }
        let mut total: BTreeMap<&str, u32> = BTreeMap::new();
        for (clave, cantidad) in &uso.coste {
            if *cantidad == 0 {
                return Err("no_registrado");
            }
            let actual = total.get(clave.as_str()).copied().unwrap_or(0);
            total.insert(clave.as_str(), actual.saturating_add(*cantidad));
        }
        if uso.consume_item {
            let actual = total.get(item).copied().unwrap_or(0);
            total.insert(item, actual.saturating_add(1));
        }
        for (clave, cantidad) in total {
            if !origen.tiene_item(clave, cantidad) {
                return Err("sin_coste");
            }
        }
        Ok(())
    }

    /// Ejecuta un uso dirigido ya validado: cobra materiales e
    /// ítem y aplica los efectos. El llamador validó todo antes; un
    /// fallo de efecto no se espera y dejaría el cobro hecho.
    pub(super) fn usar_en_celda(&mut self, id: Id, item: &str, x: i32, y: i32) -> Result<(), &'static str> {
        self.validar_uso_en_celda(id, item, x, y)?;
        let uso = self.usos.get(item).cloned().ok_or("no_registrado")?;
        let mut total = uso.coste.clone();
        if uso.consume_item {
            *total.entry(item.to_string()).or_default() += 1;
        }
        let Some(entidad) = self.entidades.iter_mut().find(|entidad| entidad.id == id) else {
            return Err("no_registrado");
        };
        consumir_en_bolsas(&mut entidad.contenedores, total.iter());
        self.reconciliar_torretas(id);
        for efecto in &uso.efectos {
            match efecto {
                EfectoUso::SetTile { tile } => {
                    let tile_id = self.tile_id(tile).ok_or("no_registrado")?;
                    self.set_tile(x, y, tile_id)?;
                }
                EfectoUso::Engendrar { def } => {
                    if self
                        .engendrar_por_def(def, Pos::centro_celda(x, y))
                        .is_none()
                    {
                        return Err("sin_progreso");
                    }
                }
            }
        }
        Ok(())
    }

    /// ¿El actor cumple la restricción de cercanía declarada por un
    /// ítem? Vale estar embarcado en una entidad de alguna de las defs,
    /// o estar libre junto a otra entidad libre de esas defs dentro del
    /// radio euclídeo (unidades de 1024). El propio actor no cuenta
    /// aunque su def esté en la lista; las posiciones residuales de
    /// cuerpos embarcados no acercan a nadie.
    fn item_cerca_cumple(&self, entidad: &Entidad, cerca: &CercaniaItem) -> bool {
        let radio = cerca.radio as i128 * 1024;
        self.entidades.iter().any(|otra| {
            if otra.id == entidad.id
                || !otra
                    .def
                    .as_deref()
                    .is_some_and(|def| cerca.admite_def(def))
            {
                return false;
            }
            if entidad.ubicacion == Ubicacion::DentroDe(otra.id) {
                return true;
            }
            if !matches!(entidad.ubicacion, Ubicacion::Libre)
                || !matches!(otra.ubicacion, Ubicacion::Libre)
            {
                return false;
            }
            let dx = otra.pos.x as i128 - entidad.pos.x as i128;
            let dy = otra.pos.y as i128 - entidad.pos.y as i128;
            dx * dx + dy * dy <= radio * radio
        })
    }

    /// ¿Usar el ítem cambiaría al menos una var? Un consumible al tope
    /// no se ofrece ni se gasta: la bolsa lo conserva para cuando haga
    /// falta (Content 3c).
    pub(crate) fn item_utilizable(&self, id: Id, item: &str) -> bool {
        let Some(entidad) = self.entidades.iter().find(|e| e.id == id) else {
            return false;
        };
        if !entidad.tiene_item(item, 1) {
            return false;
        }
        let Some(def) = self.items.get(item) else {
            return false;
        };
        if let Some(cerca) = self.cercania_item.get(item)
            && !self.item_cerca_cumple(entidad, cerca)
        {
            return false;
        }
        let hp_max = self.estadisticas_efectivas(entidad).hp_max;
        let cura = def.heal > 0
            && entidad
                .hp
                .is_some_and(|hp| hp_max.is_none_or(|max| hp < max));
        let efecto = self.efectos_item.contains_key(item) && !entidad.sin_efectos;
        efecto
            || cura
            || def.da_var.iter().any(|(var, delta)| {
            // La var propia de la entidad manda sobre la global homónima:
            // el avatar declara sus medidores en el cuerpo.
            if let Some(def_var) = entidad.vars_def.get(var) {
                let actual = entidad.vars.get(var).copied().unwrap_or(def_var.init);
                return fijar_var(actual, def_var, VarOp::Add, *delta) != actual;
            }
            self.vars_globales_def.get(var).is_some_and(|def_var| {
                let actual = self.vars.get(var).copied().unwrap_or(def_var.init);
                fijar_var(actual, def_var, VarOp::Add, *delta) != actual
            })
        })
    }

    /// Consume un ítem del primer contenedor (determinista) y aplica las
    /// vars declaradas en `give_vars`. Los ítems sin vars aplicables no
    /// se consumen.
    pub(crate) fn usar_item(&mut self, id: Id, item: &str) -> bool {
        if !self.item_utilizable(id, item) {
            return false;
        }
        let Some(idx) = self.entidades.iter().position(|e| e.id == id) else {
            return false;
        };
        let Some(contenedor) = self.entidades[idx].contenedor_con_item(item) else {
            return false;
        };
        let Some(def) = self.items.get(item).cloned() else {
            return false;
        };
        let efecto = self.efectos_item.get(item).cloned();
        let hp_max = self.estadisticas_efectivas(&self.entidades[idx]).hp_max;
        let vars_def = self.vars_globales_def.clone();
        let vars_propias: std::collections::HashSet<String> =
            self.entidades[idx].vars_def.keys().cloned().collect();
        let aplicables: Vec<(String, i64)> = def
            .da_var
            .into_iter()
            .filter(|(var, _)| {
                vars_propias.contains(var) || vars_def.contains_key(var)
            })
            .collect();
        let disponible = self.entidades[idx]
            .contenedores
            .get(&contenedor)
            .and_then(|b| b.get(item))
            .copied()
            .unwrap_or(0);
        {
            let bolsa = self.entidades[idx]
                .contenedores
                .get_mut(&contenedor)
                .expect("bolsa comprobada");
            if disponible == 1 {
                bolsa.remove(item);
            } else {
                bolsa.insert(item.to_string(), disponible - 1);
            }
        }
        if self.entidades[idx]
            .contenedores
            .get(&contenedor)
            .is_some_and(HashMap::is_empty)
        {
            self.entidades[idx].contenedores.remove(&contenedor);
        }
        if def.heal > 0
            && let Some(hp) = self.entidades[idx].hp
        {
            let curado = hp.saturating_add(def.heal as i32);
            self.entidades[idx].hp = Some(match hp_max {
                Some(max) => curado.min(max).max(hp),
                None => curado,
            });
        }
        for (var, delta) in aplicables {
            if vars_propias.contains(&var) {
                self.fijar_var_entidad(id, &var, VarOp::Add, delta);
                continue;
            }
            self.fijar_var_global(&var, VarOp::Add, delta);
        }
        if let Some(efecto) = efecto {
            self.aplicar_efecto(id, &efecto, Some(id));
        }
        self.reconciliar_torretas(id);
        true
    }

    /// Escribe un stock de bando con el recorte declarado. Bando o var
    /// desconocidos = orden ignorada (misma regla que la pizarra).
    pub(crate) fn fijar_stock(&mut self, bando: &str, nombre: &str, op: VarOp, valor: i64) {
        let Some(def) = self
            .stocks_def
            .get(bando)
            .and_then(|vars| vars.get(nombre))
            .cloned()
        else {
            return;
        };
        let actual = self
            .stocks
            .get(bando)
            .and_then(|vars| vars.get(nombre))
            .copied()
            .unwrap_or(def.init);
        let nuevo = fijar_var(actual, &def, op, valor);
        self.stocks
            .entry(bando.to_string())
            .or_default()
            .insert(nombre.to_string(), nuevo);
    }

    /// Estado de los puntos de disparo por entidad (6c-2): el
    /// nacimiento ya con offset rotado y canon aplicados (crudo en
    /// unidades 1024), el rumbo del cañón y el cooldown. El driver
    /// escala; el núcleo ya resolvió la geometría.
    /// Vars globales actuales.
    /// Fija una var global con su recorte declarado: la usan las
    /// recetas; una var no declarada se ignora, como `Orden::Var`.
    pub(crate) fn fijar_var_global(&mut self, nombre: &str, op: VarOp, valor: i64) {
        if let Some(def) = self.vars_globales_def.get(nombre).cloned() {
            let actual = self.vars.get(nombre).copied().unwrap_or(def.init);
            self.vars
                .insert(nombre.to_string(), fijar_var(actual, &def, op, valor));
            self.globales_activas.set(None);
        }
    }

    /// Fija una var propia de una entidad (recorte por su def
    /// declarada; var no declarada = ignorada, como la global).
    pub(crate) fn fijar_var_entidad(&mut self, id: Id, nombre: &str, op: VarOp, valor: i64) {
        let disparo = self
            .entidad_mut(id)
            .and_then(|entidad| aplicar_var_entidad(entidad, nombre, op, valor));
        if let Some(destino) = disparo {
            self.aplicar_al_cero_entidad_id(id, destino, nombre);
        }
    }

    /// Valor perezoso de un contador de la cima; atajo de `casilla_var_en`.
    pub fn casilla_var(&self, x: i32, y: i32, nombre: &str) -> Option<i64> {
        self.casilla_var_en(x, y, self.entrada_cima()?, nombre)
    }

    /// Valor perezoso de un contador en una entrada concreta. La
    /// celda virgen vale su `init`; leerla no crea una entrada sparse.
    pub fn casilla_var_en(&self, x: i32, y: i32, entrada: u16, nombre: &str) -> Option<i64> {
        let id = self.tile_en(x, y, entrada)?;
        let def = self.tile_def(id)?.casilla.as_ref()?;
        let var = def.vars.get(nombre)?;
        Some(
            self.casillas
                .get(&(x, y, entrada))
                .and_then(|casilla| casilla.vars.get(nombre))
                .copied()
                .unwrap_or(var.init as i64),
        )
    }

    /// Todos los contadores de la cima; atajo de `casilla_vars_en`.
    pub fn casilla_vars(&self, x: i32, y: i32) -> Option<BTreeMap<String, i64>> {
        self.casilla_vars_en(x, y, self.entrada_cima()?)
    }

    /// Todos los contadores declarados por una entrada concreta.
    pub fn casilla_vars_en(&self, x: i32, y: i32, entrada: u16) -> Option<BTreeMap<String, i64>> {
        let id = self.tile_en(x, y, entrada)?;
        let def = self.tile_def(id)?.casilla.as_ref()?;
        Some(
            def.vars
                .iter()
                .map(|(nombre, var)| {
                    let valor = self
                        .casillas
                        .get(&(x, y, entrada))
                        .and_then(|casilla| casilla.vars.get(nombre))
                        .copied()
                        .unwrap_or(var.init as i64);
                    (nombre.clone(), valor)
                })
                .collect(),
        )
    }

    /// Escribe un contador de la cima; atajo de `fijar_var_casilla_en`.
    pub(crate) fn fijar_var_casilla(
        &mut self,
        x: i32,
        y: i32,
        nombre: &str,
        op: VarOp,
        valor: i64,
    ) -> bool {
        self.entrada_cima()
            .is_some_and(|entrada| self.fijar_var_casilla_en(x, y, entrada, nombre, op, valor))
    }

    /// Escribe un contador de una entrada y resuelve su `al_cero` sobre
    /// esa misma entrada. El destino solo acepta vars declaradas
    /// por el tile de la entrada; una entrada inferior no espera a que
    /// la celda se desocupe, porque no es la cima pisada.
    pub(crate) fn fijar_var_casilla_en(
        &mut self,
        x: i32,
        y: i32,
        entrada: u16,
        nombre: &str,
        op: VarOp,
        valor: i64,
    ) -> bool {
        let Some(id) = self.tile_en(x, y, entrada) else {
            return false;
        };
        let Some(def) = self.tile_def(id).and_then(|tile| tile.casilla.clone()) else {
            return false;
        };
        let Some(var) = def.vars.get(nombre) else {
            return false;
        };
        let actual = self
            .casillas
            .get(&(x, y, entrada))
            .and_then(|casilla| casilla.vars.get(nombre))
            .copied()
            .unwrap_or(var.init as i64);
        let var_local = VarDef::desde_vocabulario(var);
        let nuevo = fijar_var(actual, &var_local, op, valor);
        let casilla = self
            .casillas
            .entry((x, y, entrada))
            .or_insert_with(|| CasillaRuntime {
                tile: None,
                vars: def
                    .vars
                    .iter()
                    .map(|(clave, def_var)| (clave.clone(), def_var.init as i64))
                    .collect(),
            });
        casilla.vars.insert(nombre.to_string(), nuevo);

        let Some(al_cero) = def.al_cero else {
            return true;
        };
        if al_cero.var != nombre || nuevo != 0 {
            return true;
        }
        let Some((id_destino, tile_destino)) = self
            .tiles
            .iter()
            .find(|(_, tile)| tile.id == al_cero.tile)
            .map(|(id, tile)| (*id, tile.clone()))
        else {
            return true;
        };
        // La transición usa la misma validación que `set_tile_en`: en la
        // cima un destino bloqueante/dominios con cuerpo ocupante o que
        // bloquea la ruta la posponen; en una capa inferior solo manda
        // el mapa. La var queda en cero; un nuevo set/add que la vuelva
        // a dejar en cero reintenta.
        if self.validar_set_tile_en(x, y, entrada, id_destino).is_err() {
            return true;
        }
        if self.mapa.as_mut().is_some_and(|mapa| {
            mapa.reemplazar_tile_en(x, y, entrada, id_destino, tile_destino.blocks)
        }) {
            let casilla = self
                .casillas
                .get_mut(&(x, y, entrada))
                .expect("la casilla se creó antes de la transición");
            casilla.tile = Some(id_destino);
            casilla.vars.clear();
            // El tile cambió por la transición: los derivados del
            // terreno se actualizan en la celda y sus bloques vecinos.
            self.invalidar_celda(x, y);
            // La casilla declara drops con la gramática compartida
            // (DropSpec); el suelo suelta conteos concretos: un
            // rango se resuelve aquí con el dado del mundo.
            let drops_suelo: Vec<Drop> = al_cero
                .drops
                .iter()
                .map(|drop| Drop {
                    item: drop.item.clone(),
                    chance: drop.chance,
                    count: match &drop.count {
                        crate::vocabulario::def::Count::Fixed(n) => *n,
                        rango => rango.resolver(self.rng.rango(u32::MAX) as u64),
                    },
                })
                .collect();
            self.soltar_drops(Pos::centro_celda(x, y), &drops_suelo);
        }
        true
    }

    /// Resuelve un id canónico de tile a su número compilado.
    pub fn tile_id(&self, id: &str) -> Option<u16> {
        self.tiles
            .iter()
            .find(|(_, tile)| tile.id == id)
            .map(|(id, _)| *id)
    }

    /// Valida una sustitución en la cima; atajo de `validar_set_tile_en`.
    pub fn validar_set_tile(&self, x: i32, y: i32, id: u16) -> Result<(), &'static str> {
        let entrada = self.entrada_cima().ok_or("el juego no declara mapa")?;
        self.validar_set_tile_en(x, y, entrada, id)
    }

    /// Valida una sustitución en una entrada concreta. La ocupación
    /// solo bloquea si el tile nuevo es bloqueante o declara dominios
    /// de paso; la ruta solo protege la cima: son la cima que se pisa y
    /// una entrada inferior no cambia la física. Los drops del mapa no
    /// ocupan.
    pub fn validar_set_tile_en(
        &self,
        x: i32,
        y: i32,
        entrada: u16,
        id: u16,
    ) -> Result<(), &'static str> {
        let mapa = self.mapa.as_ref().ok_or("el juego no declara mapa")?;
        if x < 0 || y < 0 || x >= mapa.ancho() || y >= mapa.alto() {
            return Err("celda fuera del mapa");
        }
        if entrada as usize >= mapa.estratos() {
            return Err("entrada fuera de la pila");
        }
        let tile = self
            .tile_def(id)
            .ok_or("tile no declarado en el catálogo")?;
        if entrada as usize == mapa.estratos() - 1 {
            let bloquea_o_domina = tile.blocks || tile.dominios.is_some() || tile.pasa.is_some();
            if bloquea_o_domina
                && self.entidades.iter().any(|entidad| {
                    entidad.pos.x.div_euclid(1024) == x
                        && entidad.pos.y.div_euclid(1024) == y
                })
            {
                return Err("la celda está ocupada");
            }
            if tile.blocks && pos_toca_ruta(&self.ruta, Pos::centro_celda(x, y), 0) {
                return Err("un tile bloqueante no puede caer sobre la ruta");
            }
        }
        Ok(())
    }

    /// Sustituye la cima de la celda; atajo de `set_tile_en`.
    pub fn set_tile(&mut self, x: i32, y: i32, id: u16) -> Result<(), &'static str> {
        let entrada = self.entrada_cima().ok_or("el juego no declara mapa")?;
        self.set_tile_en(x, y, entrada, id)
    }

    /// Sustituye una entrada de la pila y reinicia su estado de casilla.
    /// El cambio queda sparse para el save; solo la cima mueve el
    /// plano de colisión.
    pub fn set_tile_en(
        &mut self,
        x: i32,
        y: i32,
        entrada: u16,
        id: u16,
    ) -> Result<(), &'static str> {
        self.validar_set_tile_en(x, y, entrada, id)?;
        let blocks = self.tile_def(id).expect("tile validado arriba").blocks;
        self.mapa
            .as_mut()
            .expect("mapa validado arriba")
            .reemplazar_tile_en(x, y, entrada, id, blocks);
        self.casillas.insert(
            (x, y, entrada),
            CasillaRuntime {
                tile: Some(id),
                vars: BTreeMap::new(),
            },
        );
        // El terreno cambió: se actualizan solo la celda y los bloques
        // dependientes; el resto de cachés se invalida de forma lazy.
        self.invalidar_celda(x, y);
        Ok(())
    }

    /// Aplica una acción de celda ya compilada. Devuelve cuántas
    /// celdas aceptaron la acción (una escritura no-op también cuenta).
    /// `entrada` elige la entrada de la pila; ausente = cima. El
    /// barrido recorre solo el registro sparse, en orden de coordenada;
    /// una celda ocupada o con la var ausente se salta sin error (la
    /// forma ya la validó el faro).
    pub(crate) fn aplicar_celda(&mut self, accion: &AccionCelda) -> usize {
        match accion {
            AccionCelda::VarCelda {
                x,
                y,
                var,
                op,
                valor,
                entrada,
            } => {
                let Some(entrada) = (*entrada).or(self.entrada_cima()) else {
                    return 0;
                };
                usize::from(self.fijar_var_casilla_en(*x, *y, entrada, var, *op, *valor))
            }
            AccionCelda::SetTile {
                x,
                y,
                tile,
                entrada,
            } => {
                let Some(entrada) = (*entrada).or(self.entrada_cima()) else {
                    return 0;
                };
                usize::from(self.set_tile_en(*x, *y, entrada, *tile).is_ok())
            }
            AccionCelda::SetTiles {
                si_tile,
                tile,
                entrada,
            } => {
                let Some(entrada) = (*entrada).or(self.entrada_cima()) else {
                    return 0;
                };
                let mut tocadas = 0;
                // Solo el registro sparse (una celda una vez, tenga
                // fichas en una capa o en varias): el mapa no se recorre.
                let mut celdas: Vec<(i32, i32)> =
                    self.casillas.keys().map(|(x, y, _)| (*x, *y)).collect();
                celdas.dedup();
                for (x, y) in celdas {
                    if self.tile_en(x, y, entrada) != Some(*si_tile) {
                        continue;
                    }
                    if self.set_tile_en(x, y, entrada, *tile).is_ok() {
                        tocadas += 1;
                    }
                }
                tocadas
            }
        }
    }

    /// Registro sparse observable, ya ordenado por celda y entrada.
    /// Lectura pura: no muta el mundo ni crea estado.
    pub fn casillas(&self) -> impl Iterator<Item = ((i32, i32, u16), &CasillaRuntime)> {
        self.casillas
            .iter()
            .map(|(coord, casilla)| (*coord, casilla))
    }

    /// Registro sparse para persistir, ya ordenado por celda y entrada.
    pub(crate) fn casillas_guardadas(&self) -> Vec<((i32, i32, u16), CasillaRuntime)> {
        self.casillas
            .iter()
            .map(|(coord, casilla)| (*coord, casilla.clone()))
            .collect()
    }

    /// Carga cruda: conserva el estado sparse aunque este mundo no traiga
    /// mapa ni catálogo (camino usado por tests/replays). Sin mapa no
    /// hay cima que resolver: una ficha sin `entrada` cae al fondo.
    pub(crate) fn restaurar_casillas(
        &mut self,
        casillas: BTreeMap<(i32, i32, Option<u16>), CasillaRuntime>,
    ) -> anyhow::Result<()> {
        let mut resueltas = BTreeMap::new();
        for ((x, y, entrada), casilla) in casillas {
            let entrada = entrada.unwrap_or(0);
            anyhow::ensure!(
                resueltas.insert((x, y, entrada), casilla).is_none(),
                "casilla duplicada en el save: ({x}, {y}, {entrada})"
            );
        }
        self.casillas = resueltas;
        self.invalidar_campos();
        Ok(())
    }

    /// Rehidrata sobre el manifiesto: valida coordenadas, entradas,
    /// tiles y vars, y aplica los overrides al mapa fresco antes de
    /// aceptar el save. Una ficha sin `entrada` es de v≤30 y cae en la
    /// cima; una entrada fuera de la pila es error duro.
    pub(crate) fn restaurar_casillas_sobre_mapa(
        &mut self,
        casillas: BTreeMap<(i32, i32, Option<u16>), CasillaRuntime>,
    ) -> anyhow::Result<()> {
        self.invalidar_campos();
        if casillas.is_empty() {
            self.casillas.clear();
            return Ok(());
        }
        let mapa = self.mapa.as_ref().ok_or_else(|| {
            anyhow::anyhow!("el save trae casillas pero el manifiesto no tiene mapa")
        })?;
        let cima = u16::try_from(
            mapa.estratos()
                .checked_sub(1)
                .ok_or_else(|| anyhow::anyhow!("el mapa no tiene estratos"))?,
        )?;
        let mut validadas = Vec::with_capacity(casillas.len());
        for ((x, y, guardada), casilla) in casillas {
            let entrada = guardada.unwrap_or(cima);
            if x < 0 || y < 0 || x >= mapa.ancho() || y >= mapa.alto() {
                anyhow::bail!("casilla guardada fuera del mapa: ({x}, {y})");
            }
            if entrada as usize >= mapa.estratos() {
                anyhow::bail!(
                    "casilla guardada con entrada {entrada} fuera de la pila: ({x}, {y})"
                );
            }
            let id = casilla
                .tile
                .or_else(|| mapa.tile_id(x, y, entrada as usize))
                .ok_or_else(|| anyhow::anyhow!("casilla sin tile en ({x}, {y}, {entrada})"))?;
            let tile = self.tile_def(id).ok_or_else(|| {
                anyhow::anyhow!("casilla ({x}, {y}, {entrada}) usa tile ID {id} inexistente")
            })?;
            if !casilla.vars.is_empty() {
                let declaradas = tile.casilla.as_ref().ok_or_else(|| {
                    anyhow::anyhow!("casilla ({x}, {y}, {entrada}) tiene vars pero su tile no")
                })?;
                for (nombre, valor) in &casilla.vars {
                    let def = declaradas.vars.get(nombre).ok_or_else(|| {
                        anyhow::anyhow!(
                            "casilla ({x}, {y}, {entrada}) tiene var '{nombre}' no declarada"
                        )
                    })?;
                    if def.limite.min.is_some_and(|min| *valor < min as i64)
                        || def.limite.max.is_some_and(|max| *valor > max as i64)
                    {
                        anyhow::bail!(
                            "casilla ({x}, {y}, {entrada}) var '{nombre}' fuera de rango"
                        );
                    }
                }
            }
            validadas.push((x, y, entrada, id, tile.blocks, casilla));
        }
        for (x, y, entrada, id, blocks, _) in &validadas {
            self.mapa
                .as_mut()
                .expect("mapa comprobado arriba")
                .reemplazar_tile_en(*x, *y, *entrada, *id, *blocks);
        }
        let mut resueltas = BTreeMap::new();
        for (x, y, entrada, _, _, casilla) in validadas {
            anyhow::ensure!(
                resueltas.insert((x, y, entrada), casilla).is_none(),
                "casilla duplicada en el save: ({x}, {y}, {entrada})"
            );
        }
        self.casillas = resueltas;
        Ok(())
    }

    /// Drops de una celda; vacío si no hay.
    pub fn drops_en(&self, x: i32, y: i32) -> &[ItemStack] {
        self.drops
            .get(&(x, y))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Drops por celda en orden de coordenada (BTreeMap), para drivers
    /// y lectores que no quieren recorrer el mapa entero.
    pub fn drops(&self) -> impl Iterator<Item = ((i32, i32), &[ItemStack])> {
        self.drops
            .iter()
            .map(|((x, y), pila)| ((*x, *y), pila.as_slice()))
    }

    /// Toma un stack del mapa de drops de la celda y lo suma a la bolsa
    /// `principal` del actor. Valida la capacidad de `principal`;
    /// por eso el stack queda entero en el suelo si no cabe. El `paso`
    /// que lo ordena cobra la revisión y re-ancla la foto.
    pub(crate) fn tomar_drop(&mut self, actor: Id, x: i32, y: i32, item: &str) -> bool {
        if !self.entidades.iter().any(|entidad| entidad.id == actor) {
            return false;
        }
        let Some((indice, cantidad)) = self.drops.get(&(x, y)).and_then(|pila| {
            pila.iter()
                .position(|stack| stack.item == item)
                .map(|indice| (indice, pila[indice].count))
        }) else {
            return false;
        };
        // El suelo no es una fuente infinita: si la bolsa no acepta el
        // stack completo, queda entero donde está (atómico).
        if self
            .puede_recibir(actor, "principal", item, cantidad)
            .is_err()
        {
            return false;
        }
        let Some(pila) = self.drops.get_mut(&(x, y)) else {
            return false;
        };
        let stack = pila.remove(indice);
        if pila.is_empty() {
            self.drops.remove(&(x, y));
        }
        let entidad = self
            .entidades
            .iter_mut()
            .find(|entidad| entidad.id == actor)
            .expect("actor validado arriba");
        let bolsa = entidad
            .contenedores
            .entry("principal".to_string())
            .or_default();
        let actual = bolsa.get(item).copied().unwrap_or(0);
        bolsa.insert(item.to_string(), actual.saturating_add(stack.count));
        true
    }

    /// Suelta una cantidad de un ítem válido en los drops de una celda.
    /// Simétrica de `tomar_drop`: el mismo ítem se fusiona en un stack;
    /// ítem inválido o cantidad 0 = no-op.
    pub(crate) fn soltar_drop(&mut self, x: i32, y: i32, item: &str, cantidad: u32) -> bool {
        if cantidad == 0 || item.is_empty() || !self.items.contains_key(item) {
            return false;
        }
        if let Some(mapa) = &self.mapa
            && (x < 0 || y < 0 || x >= mapa.ancho() || y >= mapa.alto())
        {
            return false;
        }
        agregar_stack(&mut self.drops, x, y, item, cantidad);
        true
    }

    /// Rehidrata el mapa sparse de drops en una carga.
    pub(crate) fn restaurar_drops(&mut self, drops: BTreeMap<(i32, i32), Vec<ItemStack>>) {
        self.drops = drops;
    }

    /// ¿La def puede nacer en `pos`? Def conocida, dentro del mapa,
    /// celda que su dominio permite pisar y sin solape físico. No mira
    /// la ruta: el spawn del cron nace sobre ella; la construcción la valida
    /// aparte.
    pub fn puede_engendrar(&self, def: &str, pos: Pos) -> bool {
        let Some(cuerpo) = self.spawn_defs.get(def) else {
            return false;
        };
        let radio = cuerpo.radio as i64;
        if let Some(mapa) = &self.mapa {
            let max_x = mapa.ancho() as i64 * 1024;
            let max_y = mapa.alto() as i64 * 1024;
            let (x, y) = (pos.x as i64, pos.y as i64);
            if x < 0 || y < 0 || x >= max_x || y >= max_y {
                return false;
            }
            let cell_x = pos.x.div_euclid(1024);
            let cell_y = pos.y.div_euclid(1024);
            if !self.pasa(cuerpo.dominios, cell_x, cell_y) {
                return false;
            }
        }
        for e in &self.entidades {
            // Un cuerpo traspasable tampoco ocupa espacio físico.
            if e.traspasable {
                continue;
            }
            let radio_efectivo = self.radio_efectiva(e) as i64;
            // Un cuerpo de radio 0 es terreno (p. ej. la poza): no
            // bloquea nacimientos sobre su celda. Sin este filtro,
            // engendrar cualquier cosa con radio > 0 en su centro
            // siempre falla por autocolisión a distancia 0.
            if radio_efectivo <= 0 {
                continue;
            }
            let dx = e.pos.x as i64 - pos.x as i64;
            let dy = e.pos.y as i64 - pos.y as i64;
            let r = radio + radio_efectivo;
            if dx * dx + dy * dy < r * r {
                return false;
            }
        }
        true
    }

    /// Busca un `Pos` de nacimiento válido para `def` cerca de `centro`
    /// con el mismo predicado que `puede_engendrar`. Primero prueba el
    /// `centro` exacto; si no sirve, recorre anillos de Chebyshev
    /// `d = 0..=radio_max` de centros de celda alrededor de `centro.celda()`
    /// en orden fijo: dentro de cada anillo, `dy` ascendente y luego `dx`
    /// ascendente (fila superior de izquierda a derecha, laterales, fila
    /// inferior). Devuelve el primer candidato válido o `None`.
    ///
    /// `radio_max` se mide en celdas (Chebyshev); un valor negativo o una
    /// def desconocida devuelven `None`. El radio efectivo se acota para
    /// evitar búsquedas arbitrariamente caras: con mapa y centro dentro,
    /// al radio que cubre todo el mapa desde esa celda; con mapa y centro
    /// fuera, a `max(ancho, alto)`; sin mapa, a
    /// `MAX_RADIO_NACIMIENTO_SIN_MAPA` (256). Solo lectura, determinista
    /// y sin RNG.
    pub fn buscar_nacimiento(&self, def: &str, centro: Pos, radio_max: i32) -> Option<Pos> {
        const MAX_RADIO_NACIMIENTO_SIN_MAPA: i32 = 256;
        if radio_max < 0 || !self.spawn_defs.contains_key(def) {
            return None;
        }
        if self.puede_engendrar(def, centro) {
            return Some(centro);
        }
        let (cx, cy) = centro.celda();
        let radio_max = match self.mapa.as_ref() {
            Some(mapa) => {
                let (ancho, alto) = (mapa.ancho(), mapa.alto());
                if ancho > 0
                    && alto > 0
                    && cx >= 0
                    && cy >= 0
                    && cx < ancho
                    && cy < alto
                {
                    let cubre = cx
                        .max(ancho - 1 - cx)
                        .max(cy)
                        .max(alto - 1 - cy);
                    radio_max.min(cubre)
                } else {
                    radio_max.min(ancho.max(alto).max(1))
                }
            }
            None => radio_max.min(MAX_RADIO_NACIMIENTO_SIN_MAPA),
        };
        let probar = |dx: i32, dy: i32| -> Option<Pos> {
            let pos = Pos::centro_celda(cx.saturating_add(dx), cy.saturating_add(dy));
            if pos != centro && self.puede_engendrar(def, pos) {
                Some(pos)
            } else {
                None
            }
        };
        for d in 0..=radio_max {
            if d == 0 {
                if let Some(pos) = probar(0, 0) {
                    return Some(pos);
                }
                continue;
            }
            for dx in -d..=d {
                if let Some(pos) = probar(dx, -d) {
                    return Some(pos);
                }
            }
            for dy in (-d + 1)..d {
                if let Some(pos) = probar(-d, dy) {
                    return Some(pos);
                }
                if let Some(pos) = probar(d, dy) {
                    return Some(pos);
                }
            }
            for dx in -d..=d {
                if let Some(pos) = probar(dx, d) {
                    return Some(pos);
                }
            }
        }
        None
    }

    pub fn engendrar(&mut self, pos: Pos, vel: (i32, i32)) -> Id {
        self.engendrar_def(pos, vel, "", Cuerpo::nuevo())
    }

    /// Engendra con def de cuerpo (campos nombrados). `nombre` vacío =
    /// sin nombre (el steering no puede apuntarlo).
    pub fn engendrar_def(&mut self, pos: Pos, vel: (i32, i32), nombre: &str, cuerpo: Cuerpo) -> Id {
        let def = if nombre.is_empty() {
            None
        } else {
            Some(nombre.to_string())
        };
        self.engendrar_interior(pos, vel, nombre, def, cuerpo, true)
    }

    /// Engendra una entidad engendrada por contrato de contenido
    /// (p. ej. cron, `Orden::Engendrar`): anónima en el registro de
    /// nombres; su `def` viaja como id del spawn-def del que nace.
    #[cfg(test)]
    pub(crate) fn engendrar_anonimo(
        &mut self,
        pos: Pos,
        vel: (i32, i32),
        def: &str,
        cuerpo: Cuerpo,
    ) -> Id {
        self.engendrar_interior(pos, vel, "", Some(def.to_string()), cuerpo, true)
    }

    /// Engendra `def` junto al tirador (efecto `engendra` de un ataque
    /// instantáneo): primer centro de celda libre en espiral determinista
    /// (Chebyshev ≤3, orden (anillo, dy, dx)) que además sea alcanzable
    /// desde la celda del tirador por pasos ortogonales que la def puede
    /// pisar. Sin sitio —todo ocupado, sólido o al otro lado de una
    /// puerta/muro cerrado— no nace y devuelve `None`: la llamada nunca
    /// mete al engendrado dentro de un recinto cerrado.
    pub(crate) fn engendrar_junto_a(&mut self, tirador: Id, def: &str) -> Option<Id> {
        let origen = self
            .entidades
            .iter()
            .find(|e| e.id == tirador)
            .map(|e| e.pos)?;
        let dominios = self.spawn_defs.get(def)?.dominios;
        let (cx, cy) = origen.celda();
        // BFS ortogonal acotado al anillo de búsqueda. La celda del
        // tirador es origen aunque la def no la pise.
        let mut alcanzables: Vec<(i32, i32)> = vec![(cx, cy)];
        let mut frente: std::collections::VecDeque<(i32, i32)> =
            std::collections::VecDeque::from([(cx, cy)]);
        while let Some((x, y)) = frente.pop_front() {
            for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if (nx - cx).abs().max((ny - cy).abs()) > 3
                    || alcanzables.contains(&(nx, ny))
                    || !self.pasa(dominios, nx, ny)
                {
                    continue;
                }
                alcanzables.push((nx, ny));
                frente.push_back((nx, ny));
            }
        }
        let mut offsets: Vec<(i32, i32)> = Vec::new();
        for dy in -3..=3 {
            for dx in -3..=3 {
                offsets.push((dx, dy));
            }
        }
        offsets.sort_by_key(|&(dx, dy)| (dx.abs().max(dy.abs()), dy, dx));
        for (dx, dy) in offsets {
            if !alcanzables.contains(&(cx + dx, cy + dy)) {
                continue;
            }
            let pos = Pos::centro_celda(cx + dx, cy + dy);
            if self.puede_engendrar(def, pos) {
                let id = self.engendrar_por_def(def, pos)?;
                self.emitir_hecho(Hecho::Aparicion { id });
                return Some(id);
            }
        }
        None
    }

    /// Engendra una def del contenido en una posición.
    /// Retorna `None` si `puede_engendrar` dice que no — la orden es
    /// ignorada (determinista).
    pub(crate) fn engendrar_por_def(&mut self, def: &str, pos: Pos) -> Option<Id> {
        if !self.puede_engendrar(def, pos) {
            return None;
        }
        let cuerpo = self.spawn_defs.get(def)?.clone();
        Some(self.engendrar_interior(pos, (0, 0), "", Some(def.to_string()), cuerpo, false))
    }

    fn engendrar_interior(
        &mut self,
        pos: Pos,
        vel: (i32, i32),
        nombre: &str,
        def: Option<String>,
        mut cuerpo: Cuerpo,
        registrar_def: bool,
    ) -> Id {
        ordenar_objetivos_cuerpo(&mut cuerpo);
        let id = Id(self.siguiente_id);
        self.siguiente_id = self.siguiente_id.wrapping_add(1);
        if !nombre.is_empty() {
            self.nombres.insert(nombre.to_string(), id);
        }
        // Si la def ya vive en `spawn_defs` (cron/ordenes), no se
        // clona el cuerpo entero otra vez para reinsertarlo idéntico.
        let anclado_nuevo = cuerpo.anclado;
        let cuerpo_registro = if registrar_def {
            Some(cuerpo.clone())
        } else {
            None
        };
        let (def_entidad, def_registro) = if registrar_def {
            (def.clone(), def)
        } else {
            (def, None)
        };
        self.entidades.push(Entidad {
            id,
            pos,
            vel,
            banda: Banda::Dormido,
            vel_max: cuerpo.vel_max.max(0),
            vel_min: cuerpo.vel_min.max(0),
            enfocar: cuerpo.enfocar.clone(),
            enfocando: false,
            agilidad: cuerpo.agilidad.clamp(0, 1024),
            fric: cuerpo.fric.clamp(0, 1024),
            perseguir: cuerpo.perseguir,
            memoria: Memoria {
                objetivo: None,
                amenaza: None,
                casa: Some(pos),
                intencion: Intencion::Quieto,
                ticks_sin_ver: 0,
                atasco: Atasco::default(),
            },
            percepcion: cuerpo.percepcion,
            reacciones: cuerpo.reacciones,
            utilidad: cuerpo.utilidad,
            drops: cuerpo.drops,
            efectos: Vec::new(),
            recetas: cuerpo.recetas,
            engendrables: cuerpo.engendrables,
            hp: cuerpo.hp,
            hp_max: cuerpo.hp_max.or(cuerpo.hp),
            radio: cuerpo.radio.max(0),
            masa: cuerpo.masa.max(1),
            rumbo: 0,
            rumbo_deseado: 0,
            rumbo_manual: false,
            desviacion_max: cuerpo.desviacion_max.clamp(0, 512),
            giro_en_sitio: cuerpo.giro_en_sitio,
            vel_giro: cuerpo.vel_giro,
            giro_por_velocidad: cuerpo.giro_por_velocidad.clone(),
            ubicacion: Ubicacion::Libre,
            pasajeros: Vec::new(),
            volumen: cuerpo.volumen.max(0),
            capacidad_volumen: cuerpo.capacidad_volumen.max(0),
            radio_embarque: cuerpo.radio_embarque.max(0),
            transporte_al_morir: cuerpo.transporte_al_morir,
            exposicion_pasajeros: cuerpo
                .exposicion_pasajeros
                .min(crate::mundo::EXPOSICION_PASAJEROS_MAX),
            embarcando: None,
            embarque_limite: 0,
            embarque_ultima_dist2: i64::MAX,
            embarque_sin_progreso: 0,
            bloqueo_ejes: 0,
            giro: cuerpo.giro.map(|cadencia| cadencia.clamp(0, 1024)),
            avanza: cuerpo.avanza,
            anclado: cuerpo.anclado,
            traspasable: cuerpo.traspasable,
            colision_proyectiles: cuerpo.colision_proyectiles,
            sin_blanco: cuerpo.sin_blanco,
            sin_efectos: cuerpo.sin_efectos,
            campo: cuerpo.campo,
            seguir_ruta: cuerpo.seguir_ruta,
            dominios: cuerpo.dominios,
            vista: cuerpo.vista,
            vista_presupuesto: cuerpo.vista_presupuesto,
            resistencias: cuerpo.resistencias,
            blindaje_direccional: cuerpo.blindaje_direccional.acotado(),
            ruta_indice: 0,
            camino: Vec::new(),
            camino_indice: 0,
            torretas: cuerpo.torretas,
            concentrar_fuego: cuerpo.concentrar_fuego,
            designacion: None,
            vars: cuerpo
                .vars
                .iter()
                .map(|(nombre, def)| {
                    (
                        nombre.clone(),
                        fijar_var(def.init, def, VarOp::Set, def.init),
                    )
                })
                .collect(),
            vars_def: cuerpo.vars,
            fsm_ticks: 0,
            gen_acum: 0,
            def: def_entidad,
            bando: cuerpo.bando,
            contenedores: cuerpo.contenedores,
            contenedores_def: cuerpo.contenedores_def.clone(),
        });
        if anclado_nuevo {
            // Un anclado nuevo queda dentro de los campos ya
            // construidos: la época los invalida.
            self.invalidar_anclados();
        }
        if let (Some(d), Some(cuerpo_registro)) = (def_registro, cuerpo_registro) {
            self.spawn_defs.insert(d, cuerpo_registro);
        }
        // Un arma que nace equipada materializa su torreta.
        self.reconciliar_torretas(id);
        id
    }

}

/// Aplica una mutación de var de entidad y devuelve el destino
/// `al_cero_entidad` si el valor cruza el mínimo de arriba a abajo
/// (antes del clamp, para no perder el cruce con overshoot). Cubre
/// efectos `add_var`, órdenes `Var` y acciones de evento.
pub(super) fn aplicar_var_entidad(
    entidad: &mut Entidad,
    nombre: &str,
    op: VarOp,
    valor: i64,
) -> Option<AlCeroEntidad> {
    let def = entidad.vars_def.get(nombre)?.clone();
    let actual = entidad.vars.get(nombre).copied().unwrap_or(def.init);
    let nuevo = fijar_var(actual, &def, op, valor);
    entidad.vars.insert(nombre.to_string(), nuevo);
    let piso = def.min.unwrap_or(i64::MIN);
    if actual > piso && nuevo <= piso {
        def.al_cero_entidad
    } else {
        None
    }
}

/// Recorte del valor de una var a `[min, max]` declarado:
/// `max` es tope, jamás anillo; `Add` saturante. Una única forma
/// en todo el mundo — todo recorte del hermanice pasa por aquí.
pub(super) fn fijar_var(actual: i64, def: &VarDef, op: VarOp, valor: i64) -> i64 {
    let crudo = match op {
        VarOp::Set => valor,
        VarOp::Add => actual.saturating_add(valor),
    };
    let crudo = def.min.map(|m| crudo.max(m)).unwrap_or(crudo);
    def.max.map(|m| crudo.min(m)).unwrap_or(crudo)
}
