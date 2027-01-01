//! Navegación y cinemática del mundo (capa cuerpo): pathfinding A* por
//! bloques, campo de flujo, colisión con terreno y empuje/respuesta de
//! contacto. Vive como módulo hijo para que `mundo.rs` no cargue con todo
//! el motor; la superficie pública de `Mundo` no cambia.

use super::*;

/// Snapshot de cuerpos `anclado` (radio > 0) para la navegación del
/// tick: celdas bloqueadas y burbujas infladas por el radio del
/// buscador. Se arma una vez por paso y lo comparten el suavizado de
/// `MoverA` y el steering; los anclados son estáticos en el tick.
///
/// `con_radio` se indexa en cubos de 4×4 celdas: una consulta solo
/// recorre los cubos que pueden tocar la burbuja del anclado (cota por
/// `max_radio`), y aplica la misma desigualdad exacta que el barrido
/// completo. El resultado es bit-idéntico; el coste deja de ser O(N).
#[derive(Default)]
pub(super) struct AncladosNav {
    pub(super) celdas: FastSet<(i32, i32)>,
    pub(super) con_radio: Vec<(Pos, i32)>,
    cubos: FastMap<(i32, i32), Vec<usize>>,
    max_radio: i32,
    /// Anclados con radio enorme que no deben inflar el radio de
    /// búsqueda de todos los cubos; se consultan aparte (exactos).
    grandes: Vec<usize>,
}

const CUBO_ANCLADOS: i64 = 4;
const RADIO_ANCLADO_GRANDE: i32 = 4 * 1024;

impl AncladosNav {
    fn insertar(&mut self, pos: Pos, radio: i32) {
        let indice = self.con_radio.len();
        self.celdas.insert(pos.celda());
        self.con_radio.push((pos, radio));
        if radio > RADIO_ANCLADO_GRANDE {
            self.grandes.push(indice);
            return;
        }
        let (cx, cy) = pos.celda();
        let cubo = (
            (cx as i64).div_euclid(CUBO_ANCLADOS) as i32,
            (cy as i64).div_euclid(CUBO_ANCLADOS) as i32,
        );
        self.cubos.entry(cubo).or_default().push(indice);
        self.max_radio = self.max_radio.max(radio);
    }

    pub(super) fn esta_vacio(&self) -> bool {
        self.celdas.is_empty() && self.con_radio.is_empty()
    }

    /// Rango de cubos (inclusivo) que puede contener un anclado cuya
    /// burbuja alcanza el rectángulo de píxeles `[min_x,max_x]×[min_y,max_y]`.
    /// El radio máximo de los anclados indexados es cota conservadora;
    /// la consulta final filtra con la distancia exacta de cada anclado.
    #[inline]
    fn rango_cubos(
        min_x: i64,
        max_x: i64,
        min_y: i64,
        max_y: i64,
    ) -> ((i32, i32), (i32, i32)) {
        let min_cx = min_x.div_euclid(1024);
        let max_cx = max_x.div_euclid(1024);
        let min_cy = min_y.div_euclid(1024);
        let max_cy = max_y.div_euclid(1024);
        (
            (
                min_cx.div_euclid(CUBO_ANCLADOS) as i32,
                min_cy.div_euclid(CUBO_ANCLADOS) as i32,
            ),
            (
                max_cx.div_euclid(CUBO_ANCLADOS) as i32,
                max_cy.div_euclid(CUBO_ANCLADOS) as i32,
            ),
        )
    }

    #[inline]
    fn centro_choca(&self, indice: usize, cx: i64, cy: i64, radio: i32) -> bool {
        let (pos_anclado, radio_anclado) = self.con_radio[indice];
        let dx = cx - pos_anclado.x as i64;
        let dy = cy - pos_anclado.y as i64;
        let rr = radio_anclado as i64 + radio as i64;
        dx * dx + dy * dy < rr * rr
    }

    /// Recorre solo los anclados candidatos (cubos de pequeños + lista
    /// de gigantes), sin construir un `Vec` intermedio.
    fn para_cada_candidato_bbox(
        &self,
        min_x: i64,
        max_x: i64,
        min_y: i64,
        max_y: i64,
        radio: i32,
        mut f: impl FnMut(usize),
    ) {
        if self.con_radio.is_empty() {
            return;
        }
        let alcance = radio as i64 + self.max_radio as i64;
        let ((bx0, by0), (bx1, by1)) = Self::rango_cubos(
            min_x - alcance,
            max_x + alcance,
            min_y - alcance,
            max_y + alcance,
        );
        for by in by0..=by1 {
            for bx in bx0..=bx1 {
                if let Some(cubo) = self.cubos.get(&(bx, by)) {
                    for &indice in cubo {
                        f(indice);
                    }
                }
            }
        }
        for &indice in &self.grandes {
            f(indice);
        }
    }

    /// Recorre los anclados que podrían tocar alguna celda del rectángulo
    /// inclusivo `[min_x,max_x]×[min_y,max_y]` para un buscador de `radio`.
    pub(super) fn para_cada_candidato_en_celdas(
        &self,
        min_x: i32,
        max_x: i32,
        min_y: i32,
        max_y: i32,
        radio: i32,
        f: impl FnMut(usize),
    ) {
        if min_x > max_x || min_y > max_y {
            return;
        }
        self.para_cada_candidato_bbox(
            min_x as i64 * 1024,
            (max_x as i64 + 1) * 1024 - 1,
            min_y as i64 * 1024,
            (max_y as i64 + 1) * 1024 - 1,
            radio,
            f,
        );
    }

    /// Núcleo de la consulta exacta de burbujas sobre un punto en píxeles.
    #[inline]
    fn burbuja_libre_en_centro(
        &self,
        cx: i64,
        cy: i64,
        radio: i32,
        saltar: &[usize],
    ) -> bool {
        if self.con_radio.is_empty() {
            return true;
        }
        let alcance = radio as i64 + self.max_radio as i64;
        let ((bx0, by0), (bx1, by1)) =
            Self::rango_cubos(cx - alcance, cx + alcance, cy - alcance, cy + alcance);
        for by in by0..=by1 {
            for bx in bx0..=bx1 {
                if let Some(cubo) = self.cubos.get(&(bx, by)) {
                    for &indice in cubo {
                        if !saltar.is_empty() && saltar.contains(&indice) {
                            continue;
                        }
                        if self.centro_choca(indice, cx, cy, radio) {
                            return false;
                        }
                    }
                }
            }
        }
        for &indice in &self.grandes {
            if !saltar.is_empty() && saltar.contains(&indice) {
                continue;
            }
            if self.centro_choca(indice, cx, cy, radio) {
                return false;
            }
        }
        true
    }

    #[inline]
    pub(super) fn burbuja_libre_en_celda(
        &self,
        x: i32,
        y: i32,
        radio: i32,
        saltar: &[usize],
    ) -> bool {
        self.burbuja_libre_en_centro(x as i64 * 1024 + 512, y as i64 * 1024 + 512, radio, saltar)
    }

    #[inline]
    pub(super) fn celda_libre_en(&self, x: i32, y: i32, radio: i32) -> bool {
        if self.celdas.contains(&(x, y)) {
            return false;
        }
        self.burbuja_libre_en_celda(x, y, radio, &[])
    }

    pub(super) fn burbuja_libre_en_punto(&self, pos: Pos, radio: i32) -> bool {
        self.burbuja_libre_en_centro(pos.x as i64, pos.y as i64, radio, &[])
    }

    /// Anclados cuya burbuja contiene exactamente `pos` para `radio`.
    pub(super) fn burbujas_en_punto(&self, pos: Pos, radio: i32) -> Vec<usize> {
        let mut indices = Vec::new();
        let cx = pos.x as i64;
        let cy = pos.y as i64;
        self.para_cada_candidato_bbox(cx, cx, cy, cy, radio, |indice| {
            if self.centro_choca(indice, cx, cy, radio) {
                indices.push(indice);
            }
        });
        indices
    }
}

impl Mundo {
    /// Snapshot de anclados para la navegación del paso actual.
    pub(super) fn snapshot_anclados_nav(&self) -> AncladosNav {
        let mut anclados = AncladosNav::default();
        for entidad in &self.entidades {
            if entidad.anclado && !entidad.traspasable && entidad.radio > 0 {
                anclados.insertar(entidad.pos, entidad.radio);
            }
        }
        anclados
    }

    /// ¿La recta `desde`→`hasta` pisa solo terreno que no frena más
    /// que el neutro (coste ≤ 1024)? El atajo de orden no debe
    /// comerse la preferencia del A* ponderado por sendero rápido
    /// sobre lodo/bosque/agua: si la línea cruza terreno lento,
    /// decide el camino ponderado.
    fn recta_sin_coste_lento(
        &self,
        terreno: &Terreno,
        dominios: u64,
        desde: Pos,
        hasta: Pos,
        tabla: &[Option<u32>],
    ) -> bool {
        let (ox, oy) = desde.celda();
        let (mx, my) = hasta.celda();
        let dx = hasta.x as i64 - desde.x as i64;
        let dy = hasta.y as i64 - desde.y as i64;
        let paso_x = dx.signum();
        let paso_y = dy.signum();
        let adx = dx.unsigned_abs() as i64;
        let ady = dy.unsigned_abs() as i64;
        // Mismo guard de delta que `recta_pasa_con`: en el extremo
        // raro se abandona el atajo y decide el A*.
        if adx > 2_000_000_000 || ady > 2_000_000_000 {
            return false;
        }
        let dx0 = if paso_x > 0 {
            (ox as i64 + 1) * 1024 - desde.x as i64
        } else if paso_x < 0 {
            desde.x as i64 - ox as i64 * 1024
        } else {
            0
        };
        let dy0 = if paso_y > 0 {
            (oy as i64 + 1) * 1024 - desde.y as i64
        } else if paso_y < 0 {
            desde.y as i64 - oy as i64 * 1024
        } else {
            0
        };
        let mut x = ox as i64;
        let mut y = oy as i64;
        let (mx, my) = (mx as i64, my as i64);
        let mut t_x = dx0 * ady;
        let mut t_y = dy0 * adx;
        let inc_x = 1024 * ady;
        let inc_y = 1024 * adx;
        let coste_ok = |x: i64, y: i64| -> bool {
            self.costo_celda(terreno, dominios, x as i32, y as i32, tabla)
                .is_some_and(|c| c <= 1024)
        };
        loop {
            if !coste_ok(x, y) {
                return false;
            }
            if (x, y) == (mx, my) {
                return true;
            }
            let (avanza_x, avanza_y) = if paso_x != 0 && paso_y != 0 && t_x == t_y {
                (true, true)
            } else if paso_y == 0 || (paso_x != 0 && t_x <= t_y) {
                (true, false)
            } else {
                (false, true)
            };
            if avanza_x && avanza_y {
                // En empate diagonal el disco toca también las celdas
                // laterales (misma regla que `recta_pasa_con`).
                if !coste_ok(x + paso_x, y) || !coste_ok(x, y + paso_y) {
                    return false;
                }
                x += paso_x;
                y += paso_y;
                t_x += inc_x;
                t_y += inc_y;
            } else if avanza_x {
                x += paso_x;
                t_x += inc_x;
            } else {
                y += paso_y;
                t_y += inc_y;
            }
        }
    }

    pub(super) fn camino_hacia(&self, desde: Pos, hasta: Pos, dominios: u64, radio: i32) -> Option<Vec<Pos>> {
        // Un cuerpo anclado no se empuja: la ruta debe rodearlo. Los
        // cuerpos móviles no entran al A* (pueden moverse); el inicio se
        // exime para que un cuerpo ya encima de una pila pueda salir.
        // Obstáculos inflados por el radio del buscador: un anclado
        // grande (fábrica/CC) invade las celdas vecinas y una ruta
        // por centros de celda pegada a él equilibra al cuerpo
        // contra su círculo de separación para siempre.
        let anclados = self.snapshot_anclados_nav();
        let libre_de_anclados = |centro: Pos| -> bool {
            anclados.burbuja_libre_en_punto(centro, radio)
        };
        let desde_celda = desde.celda();
        if let Some(mapa) = self.mapa.as_ref() {
            let hasta_celda = hasta.celda();
            let terreno = Terreno {
                mapa: Some(mapa),
                casillas: &self.casillas,
                tile_pasa: &self.tile_pasa,
                tile_vista: &self.tile_vista,
                pasa_densa: None,
            };
            // El disco exacto del destino, como en el A*: sin esto la
            // rama cacheada aceptaba destinos donde el círculo del
            // buscador toca un muro.
            let disco_destino_valido = if radio <= 512 {
                true
            } else {
                let (cx, cy) = (
                    hasta_celda.0 as i64 * 1024 + 512,
                    hasta_celda.1 as i64 * 1024 + 512,
                );
                let r = radio as i64;
                let min_cx = (cx - r).div_euclid(1024);
                let max_cx = (cx + r).div_euclid(1024);
                let min_cy = (cy - r).div_euclid(1024);
                let max_cy = (cy + r).div_euclid(1024);
                let mut ok = true;
                'disco: for cyy in min_cy..=max_cy {
                    for cxx in min_cx..=max_cx {
                        if cxx < 0
                            || cyy < 0
                            || cxx >= mapa.ancho() as i64
                            || cyy >= mapa.alto() as i64
                        {
                            continue;
                        }
                        if terreno.pasa(dominios, cxx as i32, cyy as i32) {
                            continue;
                        }
                        let px = cx.clamp(cxx * 1024, (cxx + 1) * 1024 - 1);
                        let py = cy.clamp(cyy * 1024, (cyy + 1) * 1024 - 1);
                        let dx = cx - px;
                        let dy = cy - py;
                        if dx * dx + dy * dy < r * r {
                            ok = false;
                            break 'disco;
                        }
                    }
                }
                ok
            };
            let destino_valido = !anclados.celdas.contains(&hasta_celda)
                && libre_de_anclados(hasta)
                && terreno.pasa(dominios, hasta_celda.0, hasta_celda.1)
                && disco_destino_valido;
            // Atajo de orden manual: con la recta despejada y sin
            // terreno lento, no hay campo cacheado ni portal grueso
            // que pueda dar una ruta mejor; va directo al destino.
            if destino_valido
                && radio <= 512
                && self.recta_pasa_con(
                    desde,
                    hasta,
                    dominios,
                    radio,
                    &anclados,
                )
                && self.recta_sin_coste_lento(&terreno, dominios, desde, hasta, self.costos_tiles())
            {
                return Some(vec![hasta]);
            }
            // Si un campo para este destino ya está cacheado,
            // la ruta sale del gradiente sin pagar otra búsqueda. Un
            // ejército con la misma orden comparte campo tras el
            // primero (el poblamiento vive en destino_navegable y en la
            // ejecución de `MoverA` en mapas grandes).
            let clave = (
                dominios,
                hasta_celda.0,
                hasta_celda.1,
                self.anclas_epoch,
                radio,
            );
            if let Some(campo) = self.campos_flujo.get(&clave)
                && destino_valido
                && let Some(camino) = camino_por_campo(campo, mapa.ancho(), desde_celda, hasta)
            {
                return Some(camino);
            }
        }
        // Ruta larga por el sustrato grueso (escala L2): bloque a
        // bloque con portales reales y cierre local ponderado. El A*
        // fino de abajo queda para lo corto y como red de seguridad.
        {
            let dist_celdas = (desde_celda.0 - hasta.celda().0).abs()
                + (desde_celda.1 - hasta.celda().1).abs();
            if dist_celdas > 64 {
                if let Some(camino) =
                    self.camino_grueso(desde, hasta, dominios, radio, &anclados)
                {
                    return Some(camino);
                }
            }
        }
        let celdas = match self.mapa.as_ref() {
            Some(mapa) => {
                let terreno = Terreno {
                    mapa: Some(mapa),
                    casillas: &self.casillas,
                    tile_pasa: &self.tile_pasa,
                    tile_vista: &self.tile_vista,
                    pasa_densa: None,
                };
                // Ponderado por velocidad del terreno: el sendero
                // rápido le gana al atajo por bosque/lodo (el coste
                // uniforme elegía el bosque y andar lento era la
                // mitad del tiempo de viaje).
                let tabla = self.costos_tiles();
                let costo_minimo = tabla
                    .iter()
                    .flatten()
                    .copied()
                    .min()
                    .unwrap_or(1024)
                    .min(1024);
                // Un cuerpo con radio mayor que media celda no cabe
                // por el centro de una celda pegada a un muro: el
                // A* de punto lo metía en corredores imposibles y el
                // steering se atascaba contra la roca vecina.
                // Con radio grande solo cuentan celdas con vecinas
                // pasables (misma regla que `recta_pasa`).
                let (ancho_mapa, alto_mapa) = (mapa.ancho(), mapa.alto());
                // Cabeza exacta del disco en el centro de la celda:
                // ninguna celda bloqueada a menos de `radio` del
                // centro. La regla 3x3 anterior cerraba pasillos que
                // el círculo atraviesa sin tocar (esquina a 724 con
                // radio 563) y desconectaba pockets enteros.
                let cabe_en = |x: i32, y: i32| -> bool {
                    let (cx, cy) = (x as i64 * 1024 + 512, y as i64 * 1024 + 512);
                    let r = radio as i64;
                    let min_cx = (cx - r).div_euclid(1024);
                    let max_cx = (cx + r).div_euclid(1024);
                    let min_cy = (cy - r).div_euclid(1024);
                    let max_cy = (cy + r).div_euclid(1024);
                    for cyy in min_cy..=max_cy {
                        for cxx in min_cx..=max_cx {
                            if cxx < 0
                                || cyy < 0
                                || cxx >= ancho_mapa as i64
                                || cyy >= alto_mapa as i64
                            {
                                continue;
                            }
                            if terreno.pasa(dominios, cxx as i32, cyy as i32) {
                                continue;
                            }
                            let px = cx.clamp(cxx * 1024, (cxx + 1) * 1024 - 1);
                            let py = cy.clamp(cyy * 1024, (cyy + 1) * 1024 - 1);
                            let dx = cx - px;
                            let dy = cy - py;
                            if dx * dx + dy * dy < r * r {
                                return false;
                            }
                        }
                    }
                    true
                };
                // Escape de burbuja (IA 1.2): quien nace dentro de
                // la burbuja inflada de un anclado (spawn junto al
                // centro de mando) no tiene vecina libre y el A*
                // lo encerraba. Solo se relajan las burbujas que
                // contienen al origen (salir de la propia); la
                // celda del anclado bloquea siempre.
                let burbujas_origen: Vec<(Pos, i32)> = anclados
                    .burbujas_en_punto(desde, radio)
                    .into_iter()
                    .map(|indice| anclados.con_radio[indice])
                    .collect();
                let libre_o_escape = |centro: Pos| -> bool {
                    libre_de_anclados(centro)
                        || burbujas_origen.iter().any(|(pos_anclado, radio_anclado)| {
                            let dx = centro.x as i64 - pos_anclado.x as i64;
                            let dy = centro.y as i64 - pos_anclado.y as i64;
                            let rr = *radio_anclado as i64 + radio as i64;
                            dx * dx + dy * dy < rr * rr
                        })
                };
                mapa.camino_astar_ponderado_con(
                    desde_celda,
                    hasta.celda(),
                    |x, y| {
                        (x, y) == desde_celda
                            || (!anclados.celdas.contains(&(x, y))
                                && libre_o_escape(Pos::new(x * 1024 + 512, y * 1024 + 512))
                                && terreno.pasa(dominios, x, y)
                                && (radio <= 512 || cabe_en(x, y)))
                    },
                    |x, y| {
                        self.costo_celda(&terreno, dominios, x, y, tabla)
                            .unwrap_or(u32::MAX / 2)
                    },
                    costo_minimo,
                )?
            }
            None => vec![desde_celda, hasta.celda()],
        };
        let mut camino: Vec<Pos> = celdas
            .iter()
            .skip(1)
            .map(|&(x, y)| Pos::new(x * 1024 + 512, y * 1024 + 512))
            .collect();
        match camino.last_mut() {
            Some(ultimo) => *ultimo = hasta,
            None => camino.push(hasta),
        }
        Some(camino)
    }

    /// Ruta local ponderada en la ventana del bloque destino (±1
    /// bloque): Dijkstra con `costo_celda` (el terreno que frena
    /// cuesta) y anclados —inflados por radio— como obstaculo. Es el
    /// tramo fino de `camino_grueso`; el origen se exime de la burbuja
    /// (salir de la propia, como el A* fino). `None` = sin ruta en la
    /// ventana o destino bloqueado.
    pub(super) fn camino_local_ponderado(
        &self,
        desde: Pos,
        hasta: Pos,
        dominios: u64,
        radio: i32,
        anclados: &AncladosNav,
    ) -> Option<Vec<Pos>> {
        // La ventana justa (+8) no alcanza cuando la ruta debe
        // salir de la caja de los extremos a buscar una puerta (una
        // casa entre origen y destino): se reintenta con margen
        // amplio antes de rendirse, porque el llamador sin ruta
        // gruesa paga el A* fino sobre el mapa entero.
        self.camino_local_ponderado_margen(desde, hasta, dominios, radio, anclados, 8)
            .or_else(|| {
                self.camino_local_ponderado_margen(
                    desde,
                    hasta,
                    dominios,
                    radio,
                    anclados,
                    56,
                )
            })
    }

    fn camino_local_ponderado_margen(
        &self,
        desde: Pos,
        hasta: Pos,
        dominios: u64,
        radio: i32,
        anclados: &AncladosNav,
        margen: i32,
    ) -> Option<Vec<Pos>> {
        SCRATCH_CAMINO_LOCAL.with(|celda| {
            let mut guard = celda.borrow_mut();
            self.camino_local_ponderado_margen_scratch(
                desde,
                hasta,
                dominios,
                radio,
                anclados,
                margen,
                &mut guard,
            )
        })
    }

    fn camino_local_ponderado_margen_scratch(
        &self,
        desde: Pos,
        hasta: Pos,
        dominios: u64,
        radio: i32,
        anclados: &AncladosNav,
        margen: i32,
        scratch: &mut ScratchCaminoLocal,
    ) -> Option<Vec<Pos>> {
        if desde.celda() == hasta.celda() {
            return Some(vec![hasta]);
        }
        if radio > 512
            && radio <= 1024
            && self.recta_disco_pasa(
                desde,
                hasta,
                dominios,
                radio,
                anclados,
            )
        {
            return Some(vec![hasta]);
        }
        if self.recta_pasa_con(
            desde,
            hasta,
            dominios,
            radio,
            anclados,
        ) {
            return Some(vec![hasta]);
        }
        // La clave es por BLOQUES origen/destino, no por celda: un
        // ejercito sale de celdas distintas del mismo bloque hacia
        // el mismo portal, y con clave exacta cada soldado pagaba
        // su A* local. Al acertar se entra a la ruta ajena por el
        // primer punto visible en recta desde aqui.
        let b_seg = Self::BLOQUE_NAV;
        let clave_seg = (
            desde.celda().0.div_euclid(b_seg),
            desde.celda().1.div_euclid(b_seg),
            hasta.celda().0.div_euclid(b_seg),
            hasta.celda().1.div_euclid(b_seg),
            dominios,
            radio,
            self.anclas_epoch,
        );
        {
            let cache = self.segmentos_camino.borrow();
            if let Some(seg) = cache.get(&clave_seg) {
                for i in 0..seg.len().min(32) {
                    if self.recta_pasa_con(
                        desde,
                        seg[i],
                        dominios,
                        radio,
                        anclados,
                    ) {
                        let mut resto: Vec<Pos> = seg[i..].to_vec();
                        if let Some(ultimo) = resto.last_mut() {
                            *ultimo = hasta;
                        }
                        return Some(resto);
                    }
                }
            }
        }
        let (ancho, alto, _, _) = self.dims_bloques();
        if ancho == 0 || alto == 0 {
            return None;
        }
        let dc = hasta.celda();
        let cc = desde.celda();
        // Ventana anclada a la caja de ambos extremos (+8 de margen):
        // la ventana fija de 48 centrada en el bloque destino dejaba
        // fuera al propio destino (mitad baja del bloque) y a origenes
        // lejanos, y el llamador caia al A* fino completo por orden.
        let ox = (cc.0.min(dc.0) - margen).clamp(0, (ancho - 1).max(0));
        let oy = (cc.1.min(dc.1) - margen).clamp(0, (alto - 1).max(0));
        let w = (cc.0.max(dc.0) + 1 + margen - ox).min(ancho - ox);
        let h = (cc.1.max(dc.1) + 1 + margen - oy).min(alto - oy);
        if cc.0 < ox || cc.1 < oy || cc.0 >= ox + w || cc.1 >= oy + h {
            return None;
        }
        let mapa = self.mapa.as_ref()?;
        let terreno = Terreno {
            mapa: Some(mapa),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        };
        // El Dijkstra local tambien debe exigir que el disco quepa en
        // la celda: el A* fino y los bloques ya lo hacen, y sin esto
        // un cuerpo de radio > 512 recibe waypoints pegados al muro y
        // el steering lo incrusta contra la esquina. El origen se exime
        // para que quien ya quedo encajado pueda salir.
        let disco = if radio > 512 {
            let (ancho_mapa, alto_mapa) = (mapa.ancho(), mapa.alto());
            self.asegurar_pasa_disco(dominios, ancho_mapa, alto_mapa, radio);
            Some(self.pasa_disco.borrow())
        } else {
            None
        };
        let disco_ok = disco
            .as_ref()
            .and_then(|m| m.get(&(dominios, radio)))
            .map(|m| m.as_slice());
        let tabla = self.costos_tiles();
        let idx = |x: i32, y: i32| ((y - oy) * w + (x - ox)) as usize;
        let total = (w * h) as usize;
        // Rejilla con marco de una celda bloqueada: el A* camina sin
        // comprobar límites (el marco tiene costo 0 y se descarta).
        let stride = (w + 2) as usize;
        let total_p = stride * (h + 2) as usize;
        let idx_p = |x: i32, y: i32| -> usize {
            ((y - oy + 1) as usize) * stride + (x - ox + 1) as usize
        };
        // Bloqueo por anclados rasterizado una vez en la ventana: la
        // consulta anterior recorría todos los anclados por cada celda
        // (la ventana de margen 56 lo volvía cuadrático en ejércitos
        // con muchas estructuras). Se marca la celda exacta y la burbuja
        // inflada por el radio, con la misma desigualdad estricta.
        let bloqueado = &mut scratch.bloqueado;
        bloqueado.clear();
        bloqueado.resize(total, false);
        let bloqueados_pad = &mut scratch.bloqueados_pad;
        bloqueados_pad.clear();
        anclados.para_cada_candidato_en_celdas(
            ox,
            ox + w - 1,
            oy,
            oy + h - 1,
            radio,
            |indice| {
                let (p, r_anclado) = anclados.con_radio[indice];
                let celda = p.celda();
                if celda.0 >= ox && celda.0 < ox + w && celda.1 >= oy && celda.1 < oy + h {
                    let i = idx(celda.0, celda.1);
                    if !bloqueado[i] {
                        bloqueado[i] = true;
                        bloqueados_pad.push(idx_p(celda.0, celda.1));
                    }
                }
                let rr = r_anclado as i64 + radio as i64;
                let r2 = rr * rr;
                if r2 == 0 {
                    return;
                }
                let lim = rr.abs();
                let min_cx = ((p.x as i64 - lim).div_euclid(1024)).max(ox as i64);
                let max_cx = ((p.x as i64 + lim).div_euclid(1024)).min((ox + w - 1) as i64);
                let min_cy = ((p.y as i64 - lim).div_euclid(1024)).max(oy as i64);
                let max_cy = ((p.y as i64 + lim).div_euclid(1024)).min((oy + h - 1) as i64);
                if min_cx > max_cx || min_cy > max_cy {
                    return;
                }
                for cy in min_cy..=max_cy {
                    for cx in min_cx..=max_cx {
                        let centro_x = cx * 1024 + 512;
                        let centro_y = cy * 1024 + 512;
                        let dx = centro_x - p.x as i64;
                        let dy = centro_y - p.y as i64;
                        if dx * dx + dy * dy < r2 {
                            let i = idx(cx as i32, cy as i32);
                            if !bloqueado[i] {
                                bloqueado[i] = true;
                                bloqueados_pad.push(idx_p(cx as i32, cy as i32));
                            }
                        }
                    }
                }
            },
        );
        // Costo de la ventana calculado una vez por celda: el A*
        // solo lee el arreglo; las libertades y costo_celda se
        // pagaban por cada expansion que miraba la celda (en mapas
        // grandes, la oleada de ordenes lo nota en cientos de ms).
        let costo_v = &mut scratch.costo_v;
        if costo_v.len() < total_p {
            costo_v.resize(total_p, 0);
        }
        // El marco (costo 0) se limpia una vez por búsqueda; el interior
        // se escribe completo abajo, así que no hace falta un fill de
        // todo `total_p` por cada A*.
        for x in 0..stride {
            costo_v[x] = 0;
            costo_v[(h as usize + 1) * stride + x] = 0;
        }
        for y in 1..=h as usize {
            costo_v[y * stride] = 0;
            costo_v[y * stride + stride - 1] = 0;
        }
        let mut usa_tabla_costos = false;
        let inicio_p = idx_p(cc.0, cc.1);
        if self.casillas.is_empty() && mapa.plano_cima().is_some() {
            let total_mapa = (ancho as usize) * (alto as usize);
            self.asegurar_pasa_tabla(dominios, ancho, alto);
            let tablas = self.pasa_tablas.borrow();
            if let Some(tabla) = tablas.get(&dominios)
                && tabla.costos.len() == total_mapa
            {
                let ancho_mapa = mapa.ancho() as usize;
                let costos = tabla.costos.as_slice();
                let w_u = w as usize;
                for dy in 0..h as usize {
                    let cy = oy + dy as i32;
                    let fila_mapa = cy as usize * ancho_mapa + ox as usize;
                    let src = &costos[fila_mapa..fila_mapa + w_u];
                    let dest_ini = (dy + 1) * stride + 1;
                    costo_v[dest_ini..dest_ini + w_u].copy_from_slice(src);
                }
                for &p in bloqueados_pad.iter() {
                    if p != inicio_p {
                        costo_v[p] = 0;
                    }
                }
                usa_tabla_costos = true;
            }
        }
        if !usa_tabla_costos {
            for cy in oy..oy + h {
                for cx in ox..ox + w {
                    let p = idx_p(cx, cy);
                    if (cx, cy) != cc && bloqueado[idx(cx, cy)] {
                        costo_v[p] = 0;
                        continue;
                    }
                    costo_v[p] = self
                        .costo_celda(&terreno, dominios, cx, cy, tabla)
                        .map(|c| c.max(1))
                        .unwrap_or(0);
                }
            }
        }
        if let Some(mask) = disco_ok {
            let ancho_mapa = ancho as usize;
            for cy in oy..oy + h {
                for cx in ox..ox + w {
                    if cx == cc.0 && cy == cc.1 {
                        continue;
                    }
                    let p = idx_p(cx, cy);
                    if costo_v[p] != 0
                        && !mask[cy as usize * ancho_mapa + cx as usize]
                    {
                        costo_v[p] = 0;
                    }
                }
            }
        }
        // Heurística consistente: distancia Manhattan a la meta por
        // el menor costo positivo de celda (toda arista cuesta al
        // menos eso). Desempate del heap `(f, g, idx)`: entre igual
        // f, menor g primero, así todo predecesor óptimo se expande
        // antes que el nodo; en empate exacto de g se elige el menor
        // índice (mismo árbol que Dijkstra con `(g, idx)`).
        let costo_min = tabla
            .iter()
            .flatten()
            .copied()
            .min()
            .unwrap_or(1024)
            .min(1024)
            .max(1) as i64;
        let heur = &mut scratch.heur;
        if heur.len() < total_p {
            heur.resize(total_p, 0);
        }
        let w_u = w as usize;
        let tope = (u32::MAX / 2) as i64;
        let hcol = &mut scratch.hcol;
        if hcol.len() < w_u {
            hcol.resize(w_u, 0);
        }
        for (dx, slot) in hcol[..w_u].iter_mut().enumerate() {
            let cx = ox + dx as i32;
            *slot = ((cx - dc.0).unsigned_abs() as i64 * costo_min)
                .min(tope) as u32;
        }
        for dy in 0..h as usize {
            let cy = oy + dy as i32;
            let fila = ((cy - dc.1).unsigned_abs() as i64 * costo_min)
                .min(tope) as u32;
            let base = (dy + 1) * stride + 1;
            for (slot, &col) in heur[base..base + w_u]
                .iter_mut()
                .zip(hcol[..w_u].iter())
            {
                *slot = col.saturating_add(fila).min(tope as u32);
            }
        }
        let dist = &mut scratch.dist;
        dist.clear();
        dist.resize(total_p, u32::MAX);
        // `previo` no se reinicia: solo se lee en la reconstrucción
        // de celdas alcanzadas en esta búsqueda, y toda celda alcanzada
        // (menos el inicio) recibe su predecesor al relajar.
        let previo = &mut scratch.previo;
        if previo.len() < total_p {
            previo.resize(total_p, u32::MAX);
        }
        let inicio = idx_p(cc.0, cc.1);
        let meta = idx_p(dc.0, dc.1);
        dist[inicio] = 0;
        debug_assert!(total_p <= u32::MAX as usize);
        let cola = &mut scratch.cola;
        cola.clear();
        cola.push(std::cmp::Reverse(
            ((heur[inicio] as u128) << 64) | inicio as u128,
        ));
        while let Some(std::cmp::Reverse(clave)) = cola.pop() {
            let d = ((clave >> 32) & 0xffff_ffff) as u32;
            let ci = (clave & 0xffff_ffff) as usize;
            if d != dist[ci] {
                continue;
            }
            if ci == meta {
                break;
            }
            for ni in [ci + 1, ci - 1, ci + stride, ci - stride] {
                let costo = costo_v[ni];
                if costo == 0 {
                    continue;
                }
                let cand = d.saturating_add(costo);
                if cand < dist[ni] {
                    dist[ni] = cand;
                    previo[ni] = ci as u32;
                    let f = cand.saturating_add(heur[ni]);
                    cola.push(std::cmp::Reverse(
                        ((f as u128) << 64)
                            | ((cand as u128) << 32)
                            | ni as u128,
                    ));
                } else if cand == dist[ni] && (ci as u32) < previo[ni] {
                    previo[ni] = ci as u32;
                }
            }
        }
        if dist[meta] == u32::MAX {
            return None;
        }
        let celdas = &mut scratch.celdas;
        celdas.clear();
        let mut actual = meta;
        loop {
            celdas.push((
                ox + (actual % stride) as i32 - 1,
                oy + (actual / stride) as i32 - 1,
            ));
            if actual == inicio {
                break;
            }
            let p = previo[actual];
            if p == u32::MAX {
                return None;
            }
            actual = p as usize;
        }
        celdas.reverse();
        let mut camino: Vec<Pos> = celdas
            .iter()
            .skip(1)
            .map(|&(x, y)| Pos::new(x * 1024 + 512, y * 1024 + 512))
            .collect();
        match camino.last_mut() {
            Some(ultimo) => *ultimo = hasta,
            None => camino.push(hasta),
        }
        {
            let bytes = camino.len() * std::mem::size_of::<Pos>();
            let mut cache = self.segmentos_camino.borrow_mut();
            let mut orden = self.segmentos_camino_orden.borrow_mut();
            cache.insert(clave_seg, camino.clone());
            orden.push_back(clave_seg);
            let mut total = self.segmentos_camino_bytes.get() + bytes;
            while total > 16 * 1024 * 1024 {
                match orden.pop_front() {
                    Some(vieja) => {
                        if let Some(v) = cache.remove(&vieja) {
                            total -= v.len() * std::mem::size_of::<Pos>();
                        }
                    }
                    None => break,
                }
            }
            self.segmentos_camino_bytes.set(total);
        }
        Some(camino)
    }

    /// Ruta larga gruesa para `camino_hacia`: baja por bloques con
    /// portales reales hasta el bloque destino y cierra con camino
    /// local ponderado (mismo contrato de salida: centros de celda y
    /// ultimo punto exacto). `None` = sin ruta gruesa (el llamador
    /// cae al A* fino). Solo rutas largas: el llamador decide el
    /// umbral; lo corto sigue exacto con el A* de siempre.
    pub(super) fn camino_grueso(
        &self,
        desde: Pos,
        hasta: Pos,
        dominios: u64,
        radio: i32,
        anclados: &AncladosNav,
    ) -> Option<Vec<Pos>> {
        let (ancho, alto, bw, bh) = self.dims_bloques();
        if bw == 0 || bh == 0 {
            return None;
        }
        let mapa = self.mapa.as_ref()?;
        let terreno = Terreno {
            mapa: Some(mapa),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        };
        let dc = hasta.celda();
        let libre = anclados.burbuja_libre_en_punto(hasta, radio);
        if anclados.celdas.contains(&dc) || !libre || !terreno.pasa(dominios, dc.0, dc.1) {
            return None;
        }
        if radio > 512 {
            let pasa = self.pasa_tabla(dominios, ancho, alto);
            if !Self::disco_ok_en(&pasa, ancho, alto, radio, dc.0, dc.1) {
                return None;
            }
        }
        let b = Self::BLOQUE_NAV;
        let bd = (
            dc.0.div_euclid(b).clamp(0, bw - 1),
            dc.1.div_euclid(b).clamp(0, bh - 1),
        );
        let mut camino: Vec<Pos> = Vec::new();
        let mut actual = desde;
        for _ in 0..(bw + bh) * 2 + 64 {
            let bo = (
                actual.celda().0.div_euclid(b).clamp(0, bw - 1),
                actual.celda().1.div_euclid(b).clamp(0, bh - 1),
            );
            if bo == bd {
                let mut seg = self.camino_local_ponderado(
                    actual,
                    hasta,
                    dominios,
                    radio,
                    anclados,
                )?;
                camino.append(&mut seg);
                return Some(camino);
            }
            let entrada = match self.paso_por_bloques(
                actual,
                hasta,
                dominios,
                radio,
                Some(anclados),
            ) {
                Some(e) => e,
                None => {
                    return None;
                }
            };
            let entrada_pos = Pos::new(entrada.0, entrada.1);
            if entrada_pos.celda() == actual.celda() {
                let mut seg = self.camino_local_ponderado(
                    actual,
                    hasta,
                    dominios,
                    radio,
                    anclados,
                )?;
                camino.append(&mut seg);
                return Some(camino);
            }
            let mut seg = self.camino_local_ponderado(
                actual,
                entrada_pos,
                dominios,
                radio,
                anclados,
            )?;
            camino.append(&mut seg);
            actual = entrada_pos;
        }
        None
    }

    /// ¿El disco del cuerpo puede viajar en recta de `desde` a
    /// `hasta`? Recorre las celdas que el segmento toca
    /// (supercover), no el Bresenham de visibilidad: aquel
    /// salta esquinas en diagonal —de `(0,1)` a `(1,2)` sin pisar
    /// `(1,1)`— y un cuerpo no puede cruzar esa esquina. En empate
    /// de cruce cuentan las dos celdas laterales de la esquina.
    /// Tampoco basta el centro: con radio ≤ media celda el disco
    /// solo puede pisar la celda actual y sus vecinas, así que
    /// toda celda tocada exige vecinas pasables; las laterales de
    /// una esquina fuera del mapa bloquean la recta. Con radio
    /// mayor la recta nunca se aprueba y manda el A* paso a paso.
    #[cfg(test)]
    #[inline]
    pub(super) fn recta_pasa(&self, desde: Pos, hasta: Pos, dominios: u64, radio: i32) -> bool {
        let anclados = self.snapshot_anclados_nav();
        self.recta_pasa_con(desde, hasta, dominios, radio, &anclados)
    }

    /// `recta_pasa` con el snapshot de anclados ya resuelto: los
    /// anclados bloquean su celda y su burbuja igual que en
    /// `camino_hacia` (la colisión de cuerpos no puede ser la única
    /// barrera o el steering se queda empujando de frente).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn recta_pasa_con(
        &self,
        desde: Pos,
        hasta: Pos,
        dominios: u64,
        radio: i32,
        anclados: &AncladosNav,
    ) -> bool {
        self.stats_recta_llamadas.set(self.stats_recta_llamadas.get() + 1);
        let Some(mapa) = self.mapa.as_ref() else {
            self.stats_recta_pasa.set(self.stats_recta_pasa.get() + 1);
            return true;
        };
        if radio > 512 {
            return false;
        }
        let meta = hasta.celda();
        if meta.0 < 0 || meta.1 < 0 || meta.0 >= mapa.ancho() || meta.1 >= mapa.alto() {
            return false;
        }
        let (ancho_i32, alto_i32) = (mapa.ancho(), mapa.alto());
        let (ancho, alto) = (ancho_i32 as i64, alto_i32 as i64);
        let hay_anclados = !anclados.esta_vacio();
        let anclados_libres = |x: i64, y: i64| -> bool {
            !hay_anclados
                || x < 0
                || y < 0
                || x >= ancho
                || y >= alto
                || anclados.celda_libre_en(x as i32, y as i32, radio)
        };
        // La tabla densa por dominios resume el paso de la cima (tiles +
        // casillas): evita resolver el tile en cada una de las 9 vecinas
        // por celda (los límites sí se filtran en el bucle).
        let total = (ancho_i32 as usize) * (alto_i32 as usize);
        let listo = self
            .pasa_tablas
            .borrow()
            .get(&dominios)
            .is_some_and(|t| t.pasa.len() == total);
        if !listo {
            self.asegurar_pasa_tabla(dominios, ancho_i32, alto_i32);
        }
        let pasa_guard = self.pasa_tablas.borrow();
        let tabla_paso = pasa_guard.get(&dominios);
        let pasa_mask: Option<&[bool]> = tabla_paso.map(|t| t.pasa.as_slice());
        let clara_mask: Option<&[u64]> = tabla_paso.map(|t| t.clara.as_slice());
        let terreno = Terreno {
            mapa: Some(mapa),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: pasa_mask,
        };
        let palabras_clara = (ancho as usize).div_ceil(64);
        let clara = |x: i64, y: i64| -> bool {
            if hay_anclados && !anclados_libres(x, y) {
                return false;
            }
            if let Some(tabla) = clara_mask
                && x >= 0
                && y >= 0
                && x < ancho
                && y < alto
            {
                return bit_clara(tabla, palabras_clara, x as usize, y as usize);
            }
            for ny in (y - 1)..=(y + 1) {
                for nx in (x - 1)..=(x + 1) {
                    if nx < 0 || ny < 0 || nx >= ancho || ny >= alto {
                        continue;
                    }
                    let dentro = if let Some(tabla) = pasa_mask {
                        tabla[(ny * ancho + nx) as usize]
                    } else {
                        terreno.pasa_dentro(dominios, nx as i32, ny as i32)
                    };
                    if !dentro {
                        return false;
                    }
                }
            }
            true
        };
        let origen = desde.celda();
        // Si ambos extremos están dentro del mapa, todo el supercover
        // intermedio también lo está: la máscara 3x3 se consulta directo.
        let clara_rapida = if !hay_anclados {
            if let Some(tabla) = clara_mask
                && origen.0 >= 0
                && origen.1 >= 0
                && origen.0 < ancho_i32
                && origen.1 < alto_i32
                && tabla.len() == alto as usize * palabras_clara
            {
                Some(tabla)
            } else {
                None
            }
        } else {
            None
        };
        let dx = hasta.x as i64 - desde.x as i64;
        let dy = hasta.y as i64 - desde.y as i64;
        let paso_x: i64 = dx.signum();
        let paso_y: i64 = dy.signum();
        // Distancias al primer borde de celda en cada eje, como
        // numerador del parámetro t sobre el eje (`dist/|d|`).
        let adx_abs = dx.unsigned_abs();
        let ady_abs = dy.unsigned_abs();
        let rapido = adx_abs <= 2_000_000_000 && ady_abs <= 2_000_000_000;
        let (mut x, mut y) = (origen.0 as i64, origen.1 as i64);
        if let Some(tabla) = clara_rapida
            && (dx == 0 || dy == 0)
        {
            // Rectas alineadas a eje: el DDA degenera a un tramo
            // contiguo de la máscara `clara`; se consulta por palabras
            // (horizontal) o por filas fijas (vertical) sin t_x/t_y.
            let ok = if dy == 0 {
                let (x0, x1) = (
                    origen.0.min(meta.0) as usize,
                    origen.0.max(meta.0) as usize,
                );
                let base = origen.1 as usize * palabras_clara;
                let (w0, w1) = (x0 >> 6, x1 >> 6);
                let mut ok = true;
                for w in w0..=w1 {
                    let mut mask = u64::MAX;
                    if w == w0 {
                        mask &= u64::MAX << (x0 & 63);
                    }
                    if w == w1 {
                        let alto = (x1 & 63) as u32;
                        if alto < 63 {
                            mask &= (1u64 << (alto + 1)) - 1;
                        }
                    }
                    if tabla[base + w] & mask != mask {
                        ok = false;
                        break;
                    }
                }
                ok
            } else {
                let x = origen.0 as usize;
                let word = x >> 6;
                let bit = 1u64 << (x & 63);
                let (y0, y1) = (
                    origen.1.min(meta.1) as usize,
                    origen.1.max(meta.1) as usize,
                );
                let mut ok = true;
                for y in y0..=y1 {
                    if tabla[y * palabras_clara + word] & bit == 0 {
                        ok = false;
                        break;
                    }
                }
                ok
            };
            if ok {
                self.stats_recta_pasa.set(self.stats_recta_pasa.get() + 1);
                return true;
            }
            return false;
        }
        if rapido {
            // Coordenadas normales: todo cabe en i64. Se acumulan t_x y
            // t_y (distancia al borde × delta del otro eje) en vez de
            // multiplicar en cada celda.
            let (adx, ady) = (adx_abs as i64, ady_abs as i64);
            let dx0: i64 = if paso_x > 0 {
                (origen.0 as i64 + 1) * 1024 - desde.x as i64
            } else if paso_x < 0 {
                desde.x as i64 - origen.0 as i64 * 1024
            } else {
                0
            };
            let dy0: i64 = if paso_y > 0 {
                (origen.1 as i64 + 1) * 1024 - desde.y as i64
            } else if paso_y < 0 {
                desde.y as i64 - origen.1 as i64 * 1024
            } else {
                0
            };
            let mut t_x = dx0 * ady;
            let mut t_y = dy0 * adx;
            let inc_x = 1024 * ady;
            let inc_y = 1024 * adx;
            if let Some(tabla) = clara_rapida {
                // Con `clara` (ventana 3x3) el bit ya garantiza que las
                // celdas ortogonales pasan: no hace falta `pasa` en
                // el avance diagonal. El índice de palabra se calcula
                // desde `x`/`y` (ya validados y con tabla de largo
                // exacto `alto * palabras_clara`): sin cursor `x_bits`
                // ni chequeo de índice por celda.
                let (mx, my) = (meta.0 as i64, meta.1 as i64);
                loop {
                    // La trayectoria puede quedar fuera del mapa en el
                    // borde exacto de celda (el DDA avanza al cruzar el
                    // límite): misma salida falsa que el `.get()` previo.
                    if x < 0 || y < 0 || x >= ancho || y >= alto {
                        return false;
                    }
                    let x_usize = x as usize;
                    let idx = (y as usize) * palabras_clara + (x_usize >> 6);
                    if (tabla[idx] >> (x_usize & 63)) & 1 == 0 {
                        return false;
                    }
                    if x == mx && y == my {
                        self.stats_recta_pasa.set(self.stats_recta_pasa.get() + 1);
                        return true;
                    }
                    if t_x == t_y {
                        x += paso_x;
                        y += paso_y;
                        t_x += inc_x;
                        t_y += inc_y;
                    } else if t_x < t_y {
                        x += paso_x;
                        t_x += inc_x;
                    } else {
                        y += paso_y;
                        t_y += inc_y;
                    }
                }
            }
            loop {
                if !clara(x, y) {
                    return false;
                }
                if (x, y) == (meta.0 as i64, meta.1 as i64) {
                    self.stats_recta_pasa.set(self.stats_recta_pasa.get() + 1);
                    return true;
                }
                let (avanza_x, avanza_y) = if paso_x != 0 && paso_y != 0 && t_x == t_y {
                    (true, true)
                } else if paso_y == 0 || (paso_x != 0 && t_x <= t_y) {
                    (true, false)
                } else {
                    (false, true)
                };
                if avanza_x && avanza_y {
                    if !anclados_libres(x + paso_x, y)
                        || !anclados_libres(x, y + paso_y)
                        || !terreno.pasa(dominios, (x + paso_x) as i32, y as i32)
                        || !terreno.pasa(dominios, x as i32, (y + paso_y) as i32)
                    {
                        return false;
                    }
                    x += paso_x;
                    y += paso_y;
                    t_x += inc_x;
                    t_y += inc_y;
                } else if avanza_x {
                    x += paso_x;
                    t_x += inc_x;
                } else {
                    y += paso_y;
                    t_y += inc_y;
                }
            }
        }
        let (adx, ady) = (adx_abs as i128, ady_abs as i128);
        let dx0: i128 = if paso_x > 0 {
            ((origen.0 as i64 + 1) * 1024 - desde.x as i64) as i128
        } else if paso_x < 0 {
            (desde.x as i64 - origen.0 as i64 * 1024) as i128
        } else {
            0
        };
        let dy0: i128 = if paso_y > 0 {
            ((origen.1 as i64 + 1) * 1024 - desde.y as i64) as i128
        } else if paso_y < 0 {
            (desde.y as i64 - origen.1 as i64 * 1024) as i128
        } else {
            0
        };
        let mut t_x = dx0 * ady;
        let mut t_y = dy0 * adx;
        let inc_x = 1024 * ady;
        let inc_y = 1024 * adx;
        loop {
            let pasa_ventana = if let Some(tabla) = clara_rapida {
                let i = (y as usize) * palabras_clara + ((x as usize) >> 6);
                tabla
                    .get(i)
                    .is_some_and(|w| (w >> ((x as usize) & 63)) & 1 != 0)
            } else {
                clara(x, y)
            };
            if !pasa_ventana {
                return false;
            }
            if (x, y) == (meta.0 as i64, meta.1 as i64) {
                self.stats_recta_pasa.set(self.stats_recta_pasa.get() + 1);
                return true;
            }
            let (avanza_x, avanza_y) = if paso_x != 0 && paso_y != 0 && t_x == t_y {
                (true, true)
            } else if paso_y == 0 || (paso_x != 0 && t_x <= t_y) {
                (true, false)
            } else {
                (false, true)
            };
            if avanza_x && avanza_y {
                if !anclados_libres(x + paso_x, y)
                    || !anclados_libres(x, y + paso_y)
                    || !terreno.pasa(dominios, (x + paso_x) as i32, y as i32)
                    || !terreno.pasa(dominios, x as i32, (y + paso_y) as i32)
                {
                    return false;
                }
                x += paso_x;
                y += paso_y;
                t_x += inc_x;
                t_y += inc_y;
            } else if avanza_x {
                x += paso_x;
                t_x += inc_x;
            } else {
                y += paso_y;
                t_y += inc_y;
            }
        }
    }

    /// Recta para radios entre 512 y 1024: el disco centrado en cada
    /// celda del recorrido debe caber según `pasa_disco`. Con radio
    /// > 1024 no alcanza con mirar el centro y se conserva el A*
    /// paso a paso (la máscara tampoco cubre el arrastre entre celdas).
    pub(super) fn recta_disco_pasa(
        &self,
        desde: Pos,
        hasta: Pos,
        dominios: u64,
        radio: i32,
        anclados: &AncladosNav,
    ) -> bool {
        let Some(mapa) = self.mapa.as_ref() else {
            return true;
        };
        let (ancho, alto) = (mapa.ancho(), mapa.alto());
        self.asegurar_pasa_disco(dominios, ancho, alto, radio);
        let disco = self.pasa_disco.borrow();
        let Some(mask) = disco.get(&(dominios, radio)) else {
            return false;
        };
        let clara = |x: i64, y: i64| -> bool {
            if x < 0 || y < 0 || x >= ancho as i64 || y >= alto as i64 {
                return true;
            }
            let idx = (y * ancho as i64 + x) as usize;
            if mask.get(idx).copied() != Some(true) {
                return false;
            }
            anclados.celda_libre_en(x as i32, y as i32, radio)
        };
        let origen = desde.celda();
        let meta = hasta.celda();
        let dx = hasta.x as i64 - desde.x as i64;
        let dy = hasta.y as i64 - desde.y as i64;
        let paso_x: i64 = if dx > 0 {
            1
        } else if dx < 0 {
            -1
        } else {
            0
        };
        let paso_y: i64 = if dy > 0 {
            1
        } else if dy < 0 {
            -1
        } else {
            0
        };
        let inf = i128::MAX / 4;
        let mut dist_x: i128 = if paso_x > 0 {
            ((origen.0 as i64 + 1) * 1024 - desde.x as i64) as i128
        } else if paso_x < 0 {
            (desde.x as i64 - origen.0 as i64 * 1024) as i128
        } else {
            inf
        };
        let mut dist_y: i128 = if paso_y > 0 {
            ((origen.1 as i64 + 1) * 1024 - desde.y as i64) as i128
        } else if paso_y < 0 {
            (desde.y as i64 - origen.1 as i64 * 1024) as i128
        } else {
            inf
        };
        let (adx, ady) = (dx.unsigned_abs() as i128, dy.unsigned_abs() as i128);
        let (mut x, mut y) = (origen.0 as i64, origen.1 as i64);
        loop {
            if !clara(x, y) {
                return false;
            }
            if (x, y) == (meta.0 as i64, meta.1 as i64) {
                return true;
            }
            let t_x = if paso_x != 0 { dist_x * ady } else { 0 };
            let t_y = if paso_y != 0 { dist_y * adx } else { 0 };
            if paso_x != 0 && paso_y != 0 && t_x == t_y {
                if !clara(x + paso_x, y) || !clara(x, y + paso_y) {
                    return false;
                }
                x += paso_x;
                y += paso_y;
                dist_x += 1024;
                dist_y += 1024;
            } else if paso_y == 0 || (paso_x != 0 && t_x <= t_y) {
                x += paso_x;
                dist_x += 1024;
            } else {
                y += paso_y;
                dist_y += 1024;
            }
        }
    }

    /// Vacía la caché de campos (cambio de terreno o de mundo al
    /// cargar): lo próximo que pida campo lo reconstruye.
    pub(crate) fn invalidar_campos(&mut self) {
        // Cualquier cambio de terreno o de casillas invalida los
        // campos cacheados: la época sube para que llaves externas
        // (p. ej. `campos_epoca()` del bot) no reutilicen valores viejos.
        self.campos_epoch = self.campos_epoch.wrapping_add(1);
        self.campos_flujo.clear();
        self.campos_orden.clear();
        self.pasa_tablas.borrow_mut().clear();
        self.bloques_pasa.borrow_mut().clear();
        self.bloques_pasa_orden.borrow_mut().clear();
        self.bloques_pasa_bytes.set(0);
        self.campos_bloque.borrow_mut().clear();
        self.campos_bloque_orden.borrow_mut().clear();
        self.campos_bloque_bytes.set(0);
        self.vistas_tabla.borrow_mut().clear();
        self.bordes_conectados.borrow_mut().clear();
        *self.borde_denso.borrow_mut() = BordeDensoCache::default();
        self.pasa_disco.borrow_mut().clear();
        self.campos_locales.borrow_mut().clear();
        self.campos_locales_orden.borrow_mut().clear();
        self.campos_locales_bytes.set(0);
        self.segmentos_camino.borrow_mut().clear();
        self.segmentos_camino_orden.borrow_mut().clear();
        self.segmentos_camino_bytes.set(0);
    }

    /// Invalida las cachés dependientes de anclados y sube la época
    /// pública e interna. Un movimiento/nacimiento/muerte de anclado
    /// sigue invalidando perezosamente por clave, como antes.
    pub(super) fn invalidar_anclados(&mut self) {
        self.campos_epoch = self.campos_epoch.wrapping_add(1);
        self.anclas_epoch = self.anclas_epoch.wrapping_add(1);
    }

    /// Invalida una sola celda tras cambiar su terreno. Actualiza las
    /// cachés densas en el punto afectado y deja las derivadas de
    /// bloques/campos en invalidación acotada y perezosa; nunca barre
    /// el mapa entero. Sube `campos_epoch` para consumidores externos.
    pub(crate) fn invalidar_celda(&mut self, x: i32, y: i32) {
        self.campos_epoch = self.campos_epoch.wrapping_add(1);
        self.campos_flujo.clear();
        self.campos_orden.clear();
        let Some(mapa) = self.mapa.as_ref() else {
            return;
        };
        let (ancho, alto) = (mapa.ancho(), mapa.alto());
        if x < 0 || y < 0 || x >= ancho || y >= alto {
            return;
        }
        let total = (ancho.max(0) * alto.max(0)) as usize;
        self.actualizar_pasa_tablas_celda(x, y, mapa, total);
        self.actualizar_pasa_disco_celda(x, y, ancho, alto, total);
        self.actualizar_bloques_pasa_celda(x, y, ancho, alto, total);
        self.actualizar_vistas_tabla_celda(x, y, mapa, ancho, alto);
        self.invalidar_bordes_celda(x, y);
        // Los campos por bloque y los segmentos locales son derivados
        // perezosos: se vacían y se reconstruyen solo si se piden.
        self.campos_bloque.borrow_mut().clear();
        self.campos_bloque_orden.borrow_mut().clear();
        self.campos_bloque_bytes.set(0);
        self.segmentos_camino.borrow_mut().clear();
        self.segmentos_camino_orden.borrow_mut().clear();
        self.segmentos_camino_bytes.set(0);
        self.invalidar_campos_locales_celda(x, y, ancho, alto);
    }

    fn actualizar_pasa_tablas_celda(&self, x: i32, y: i32, mapa: &Mapa, total: usize) {
        if total == 0 {
            return;
        }
        let ancho = mapa.ancho();
        let alto = mapa.alto();
        let fila = y as usize * ancho as usize;
        let indice = fila + x as usize;
        let terreno = Terreno {
            mapa: Some(mapa),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        };
        let id_eff = terreno.tile_en_cima(mapa, x, y);
        let palabras = (ancho as usize).div_ceil(64);
        let cima = mapa.estratos().saturating_sub(1);
        let mut cache = self.pasa_tablas.borrow_mut();
        for (dominios, tabla) in cache.iter_mut() {
            if tabla.pasa.len() != total {
                continue;
            }
            let pasa = terreno.pasa(*dominios, x, y);
            tabla.pasa[indice] = pasa;
            if tabla.costos.len() == total {
                tabla.costos[indice] = if pasa {
                    let id = id_eff.unwrap_or_else(|| {
                        mapa.tile_id_en_entrada_por_indice(cima, indice)
                    });
                    self.costo_tile(id, *dominios).max(1)
                } else {
                    0
                };
            }
            if tabla.clara.len() != alto as usize * palabras {
                continue;
            }
            let x0 = (x - 1).max(0);
            let x1 = (x + 1).min(ancho - 1);
            let y0 = (y - 1).max(0);
            let y1 = (y + 1).min(alto - 1);
            for cy in y0..=y1 {
                for cx in x0..=x1 {
                    let mut clara = true;
                    'ventana: for dy in -1..=1 {
                        let ny = cy + dy;
                        if ny < 0 || ny >= alto {
                            continue;
                        }
                        for dx in -1..=1 {
                            let nx = cx + dx;
                            if nx < 0 || nx >= ancho {
                                continue;
                            }
                            if !tabla.pasa[ny as usize * ancho as usize + nx as usize] {
                                clara = false;
                                break 'ventana;
                            }
                        }
                    }
                    let word = cy as usize * palabras + (cx as usize >> 6);
                    let bit = 1u64 << ((cx as usize) & 63);
                    if clara {
                        tabla.clara[word] |= bit;
                    } else {
                        tabla.clara[word] &= !bit;
                    }
                }
            }
        }
    }

    fn actualizar_pasa_disco_celda(
        &self,
        x: i32,
        y: i32,
        ancho: i32,
        alto: i32,
        total: usize,
    ) {
        if total == 0 || self.pasa_disco.borrow().is_empty() {
            return;
        }
        let pasos = self.pasa_tablas.borrow();
        let mut discos = self.pasa_disco.borrow_mut();
        for ((dominios, radio), mascara) in discos.iter_mut() {
            if *radio <= 512 || mascara.len() != total {
                continue;
            }
            let Some(tabla) = pasos.get(dominios) else {
                continue;
            };
            if tabla.pasa.len() != total {
                continue;
            }
            // Un cambio en (x,y) solo puede alterar los discos cuyo
            // centro cae a distancia de radio del rectángulo de (x,y).
            let span = radio.div_euclid(1024) + 2;
            let x0 = (x - span).max(0);
            let x1 = (x + span).min(ancho - 1);
            let y0 = (y - span).max(0);
            let y1 = (y + span).min(alto - 1);
            for cy in y0..=y1 {
                for cx in x0..=x1 {
                    let idx = (cy * ancho + cx) as usize;
                    mascara[idx] =
                        Self::disco_ok_en(&tabla.pasa, ancho, alto, *radio, cx, cy);
                }
            }
        }
    }

    fn actualizar_bloques_pasa_celda(
        &self,
        x: i32,
        y: i32,
        ancho: i32,
        alto: i32,
        total: usize,
    ) {
        if total == 0 || self.bloques_pasa.borrow().is_empty() {
            return;
        }
        let b = Self::BLOQUE_NAV;
        let bw = if ancho > 0 { (ancho + b - 1) / b } else { 0 };
        let bh = if alto > 0 { (alto + b - 1) / b } else { 0 };
        if bw == 0 || bh == 0 {
            return;
        }
        let cima = self.mapa.as_ref().and_then(|m| m.plano_cima());
        let pasos = self.pasa_tablas.borrow();
        let discos = self.pasa_disco.borrow();
        let mut cache = self.bloques_pasa.borrow_mut();
        let epoch = self.anclas_epoch;
        for ((dominios, radio_clave, epoca), (tabla, costos)) in cache.iter_mut() {
            if *epoca != epoch
                || tabla.len() != (bw * bh) as usize
                || costos.len() != tabla.len()
            {
                continue;
            }
            let Some(tabla_paso) = pasos.get(dominios) else {
                continue;
            };
            if tabla_paso.pasa.len() != total {
                continue;
            }
            let disco_ok = if *radio_clave > 512 {
                discos
                    .get(&(*dominios, *radio_clave))
                    .map(|m| m.as_slice())
            } else {
                None
            };
            // Un disco de radio > 512 puede cambiar en celdas vecinas
            // dentro del radio, no solo en el bloque de la celda. Se
            // recalcula exactamente el rectángulo de bloques que contiene
            // esas celdas; para radio <= 512 basta el bloque contiene.
            let span = if *radio_clave > 512 {
                (*radio_clave).div_euclid(1024) + 2
            } else {
                0
            };
            let bx0 = (x - span).div_euclid(b).clamp(0, bw - 1);
            let bx1 = (x + span).div_euclid(b).clamp(0, bw - 1);
            let by0 = (y - span).div_euclid(b).clamp(0, bh - 1);
            let by1 = (y + span).div_euclid(b).clamp(0, bh - 1);
            for by in by0..=by1 {
                for bx in bx0..=bx1 {
                    let x0 = (bx * b).max(0);
                    let x1 = ((bx + 1) * b).min(ancho);
                    let y0 = (by * b).max(0);
                    let y1 = ((by + 1) * b).min(alto);
                    let mut pasa_bloque = false;
                    let mut suma: u64 = 0;
                    let mut cuenta: u64 = 0;
                    for cy in y0..y1 {
                        let fila = cy as usize * ancho as usize;
                        for cx in x0..x1 {
                            let idx_celda = fila + cx as usize;
                            if !tabla_paso.pasa[idx_celda]
                                || disco_ok.is_some_and(|mask| !mask[idx_celda])
                            {
                                continue;
                            }
                            pasa_bloque = true;
                            let costo = if tabla_paso.costos.len() == total {
                                tabla_paso.costos[idx_celda]
                            } else {
                                cima
                                    .and_then(|ids| ids.get(idx_celda).copied())
                                    .map(|id| self.costo_tile(id, *dominios))
                                    .unwrap_or(1024)
                            };
                            suma += costo as u64;
                            cuenta += 1;
                        }
                    }
                    let idx_bloque = (by * bw + bx) as usize;
                    tabla[idx_bloque] = pasa_bloque;
                    costos[idx_bloque] = suma
                        .checked_div(cuenta)
                        .map(|media| ((media * b as u64).min(u32::MAX as u64)) as u32)
                        .unwrap_or(u32::MAX);
                }
            }
        }
    }

    fn actualizar_vistas_tabla_celda(
        &self,
        x: i32,
        y: i32,
        mapa: &Mapa,
        ancho: i32,
        alto: i32,
    ) {
        if ancho <= 0 || alto <= 0 || self.vistas_tabla.borrow().is_empty() {
            return;
        }
        let palabras = (ancho as usize).div_ceil(64);
        let total_palabras = alto as usize * palabras;
        let terreno = Terreno {
            mapa: Some(mapa),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        };
        let word = y as usize * palabras + (x as usize >> 6);
        let bit = 1u64 << ((x as usize) & 63);
        let mut cache = self.vistas_tabla.borrow_mut();
        for ((vista, fisico), tabla) in cache.iter_mut() {
            if tabla.len() != total_palabras {
                continue;
            }
            let visible =
                terreno.ve(*vista, x, y) && (!*fisico || !mapa.es_solida(x, y));
            if visible {
                tabla[word] |= bit;
            } else {
                tabla[word] &= !bit;
            }
        }
    }

    fn invalidar_bordes_celda(&self, x: i32, y: i32) {
        let b = Self::BLOQUE_NAV;
        let bx = x.div_euclid(b);
        let by = y.div_euclid(b);
        let epoch = self.anclas_epoch;
        {
            let mut cache = self.bordes_conectados.borrow_mut();
            cache.retain(|clave, _| {
                let (b1x, b1y, b2x, b2y, _dominios, epoca, radio, _anclados) = *clave;
                if epoca != epoch {
                    return false;
                }
                let span = if radio <= 512 {
                    0
                } else {
                    let cell_span = radio.div_euclid(1024) + 2;
                    (cell_span + 15).div_euclid(16) + 1
                };
                let cerca_1 = (b1x - bx).abs().max((b1y - by).abs()) <= span;
                let cerca_2 = (b2x - bx).abs().max((b2y - by).abs()) <= span;
                !(cerca_1 || cerca_2)
            });
        }
        // La caché densa es un derivado de `bordes_conectados`: se
        // invalidan solo las aristas cuyo extremo pudo cambiar, no todo
        // el mapa de bloques. Las aristas afectadas se recomputan en la
        // próxima consulta; las sanas siguen siendo válidas.
        {
            let mut cache = self.borde_denso.borrow_mut();
            for slot in cache.slots.iter_mut() {
                let Some((_dominios, epoca, radio, _anclados)) = slot.ctx else {
                    continue;
                };
                if epoca != epoch || slot.bw <= 0 || slot.bh <= 0 {
                    continue;
                }
                let span = if radio <= 512 {
                    0
                } else {
                    let cell_span = radio.div_euclid(1024) + 2;
                    (cell_span + 15).div_euclid(16) + 1
                };
                let afectado = |cx: i32, cy: i32| {
                    (cx - bx).abs().max((cy - by).abs()) <= span
                };
                let x0 = (bx - span - 1).max(0);
                let x1 = (bx + span + 1).min(slot.bw - 1);
                let y0 = (by - span - 1).max(0);
                let y1 = (by + span + 1).min(slot.bh - 1);
                for cy in y0..=y1 {
                    for cx in x0..=x1 {
                        let base = (cy as usize * slot.bw as usize + cx as usize) * 4;
                        for (dir, (ddx, ddy)) in
                            [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().enumerate()
                        {
                            let b2x = cx + ddx;
                            let b2y = cy + ddy;
                            let b2_valido = b2x >= 0
                                && b2y >= 0
                                && b2x < slot.bw
                                && b2y < slot.bh;
                            if afectado(cx, cy) || (b2_valido && afectado(b2x, b2y)) {
                                slot.celdas[base + dir] = (0, 0);
                                slot.ok[base + dir] = 0;
                            }
                        }
                    }
                }
            }
        }
    }

    fn invalidar_campos_locales_celda(&self, x: i32, y: i32, ancho: i32, alto: i32) {
        let epoch = self.anclas_epoch;
        let mut liberados = 0usize;
        let mut removidas = false;
        {
            let mut cache = self.campos_locales.borrow_mut();
            cache.retain(|clave, valor| {
                let (ox, oy, dist) = valor;
                if clave.3 != epoch {
                    liberados += dist.len() * 4;
                    removidas = true;
                    return false;
                }
                let w = ((*ox + 48).min(ancho) - *ox).max(0);
                let h = ((*oy + 48).min(alto) - *oy).max(0);
                let afectada =
                    x >= *ox && x < *ox + w && y >= *oy && y < *oy + h;
                if afectada {
                    liberados += dist.len() * 4;
                    removidas = true;
                }
                !afectada
            });
        }
        if removidas {
            self.campos_locales_bytes.set(
                self.campos_locales_bytes
                    .get()
                    .saturating_sub(liberados),
            );
            let cache = self.campos_locales.borrow();
            let mut orden = self.campos_locales_orden.borrow_mut();
            orden.retain(|clave| cache.contains_key(clave));
        }
    }

    /// Campo de flujo hacia `hasta`: distancias BFS desde
    /// el destino, por (dominios, celda). Se construye una vez y lo
    /// comparten todos los agentes que van al mismo sitio; los campos
    /// vivos se acotan a 8 (con 2, una oleada de 7 destinos
    /// reconstruía el campo entero por tick y el gate se hundía a
    /// ~20 ticks/s). El mínimo de 8 campos manda también en mapas
    /// XL: con el presupuesto por celdas anterior el tope caía a 2
    /// en un mapa de 9M celdas y el conjunto de trabajo real
    /// (2 destinos × 2 radios = 4 llaves en la compuerta de escala)
    /// hacía girar el FIFO reconstruyendo BFS enteros cada tick
    /// (medido: 2866 ms/tick a 200 entidades; el presupuesto de
    /// 50 ms/tick quedó violado). Techo: 8 campos — en XL
    /// son ~288 MB solo si hay 8 llaves distintas vivas a la vez;
    /// la compuerta usa 4 (~144 MB). Cambiar el tope no cambia
    /// decisiones: el contenido del campo por llave es idéntico,
    /// solo cambia hit/miss.
    /// Un cambio local de terreno (`invalidar_celda`, usado por
    /// `set_tile_en` y la transición `al_cero`) limpia solo estos
    /// campos de flujo; los anclados cuentan como terreno al construir
    /// y su nacimiento/muerte/movimiento sube la época de la llave.
    /// `invalidar_campos` sigue vaciando todo como fallback.
    // Ya nadie siembra el campo fino desde el steering ni desde la
    // ingesta de MoverA (grueso en ambos); queda para quien pide el
    // campo exacto a proposito (`campo_hacia` y tests de escala).

    #[allow(dead_code)]
    pub(super) fn campo_flujo(&mut self, dominios: u64, hasta: (i32, i32), radio: i32) -> &Vec<u32> {
        let clave = (dominios, hasta.0, hasta.1, self.anclas_epoch, radio);
        if !self.campos_flujo.contains_key(&clave) {
            let campo = self.construir_campo(dominios, hasta, radio);
            self.campos_flujo.insert(clave, campo);
            self.campos_orden.push_back(clave);
            // Mínimo 8 campos siempre (ver doc de la fn): un tope
            // por celdas que cae bajo el conjunto de trabajo
            // destino×radio vuelve al FIFO girando y pagando BFS
            // enteros por tick en mapas XL.
            let tope = 8usize;
            while self.campos_flujo.len() > tope {
                match self.campos_orden.pop_front() {
                    Some(vieja) => {
                        self.campos_flujo.remove(&vieja);
                    }
                    None => break,
                }
            }
        }
        self.campos_flujo
            .get(&clave)
            .expect("campo recién construido")
    }

    /// Época de terreno vigente: sube con cada cambio que
    /// invalida los campos BFS cacheados (terreno, anclados). Un
    /// cliente que cachea campos por destino la mete en su llave
    /// para no servir un campo de un mapa ya cambiado.
    pub fn campos_epoca(&self) -> u64 {
        self.campos_epoch
    }

    /// BFS inverso desde el destino por las celdas que pasan para
    /// estos dominios (los anclados cuentan como terreno, igual que
    /// en `camino_hacia`). Coste uniforme: la distancia es el paso.
    /// Distancias BFS desde `hasta` para estos dominios/radio (el
    /// mismo campo que usa el steering). Público para que un cliente
    /// (p. ej. el bot, vía su trait de consultas) responda
    /// "¿hay camino?" cacheando un campo por destino en vez de pagar
    /// un A* por pregunta. Índice `y * ancho + x`; `u32::MAX` =
    /// inalcanzable.
    pub fn campo_hacia(&self, hasta: (i32, i32), dominios: u64, radio: i32) -> Vec<u32> {
        self.construir_campo(dominios, hasta, radio)
    }

    /// Alcanzabilidad desde `desde` a cada destino, en lote y con
    /// la semántica exacta de `campo_hacia` (campo desde el destino
    /// con su relleno de escape): un destino cuenta si es semilla
    /// válida (pasa, no anclado, cabe) y `desde` queda finito en su
    /// campo — en su componente válido, o escapado por celdas de
    /// burbuja hasta ese componente. Sale de etiquetar componentes
    /// válidos una vez (misma tabla/burbuja/disco que
    /// `construir_campo`) en vez de un BFS por destino: el bot lo
    /// usa en la oleada, donde un anillo entero de candidatos
    /// costaba un BFS por celda (medido: miles de campos por tick
    /// de re-emisión en el gate).
    pub fn hay_caminos_desde(
        &self,
        desde: Pos,
        destinos: &[Pos],
        dominios: u64,
        radio: i32,
    ) -> Vec<bool> {
        let n = destinos.len();
        let Some(mapa) = self.mapa.as_ref() else {
            return vec![false; n];
        };
        let (ancho, alto) = (mapa.ancho(), mapa.alto());
        let total = (ancho.max(0) * alto.max(0)) as usize;
        if total == 0 {
            return vec![false; n];
        }
        let idx = |x: i32, y: i32| (y * ancho + x) as usize;
        let dentro = |x: i32, y: i32| x >= 0 && y >= 0 && x < ancho && y < alto;
        let (ux, uy) = desde.celda();
        if !dentro(ux, uy) {
            return vec![false; n];
        }
        let pasa = self.pasa_tabla(dominios, ancho, alto);
        let anclados: FastSet<(i32, i32)> = self
            .entidades
            .iter()
            .filter(|entidad| entidad.anclado && entidad.radio > 0)
            .map(|entidad| entidad.pos.celda())
            .collect();
        let anclados_con_radio: Vec<(Pos, i32)> = self
            .entidades
            .iter()
            .filter(|entidad| entidad.anclado && entidad.radio > 0)
            .map(|entidad| (entidad.pos, entidad.radio))
            .collect();
        let burbuja = Self::burbuja_rejilla(&anclados_con_radio, radio, ancho, alto);
        let es_valida = |x: i32, y: i32| -> bool {
            let i = idx(x, y);
            pasa[i]
                && !anclados.contains(&(x, y))
                && !burbuja[i]
                && Self::disco_ok_en(&pasa, ancho, alto, radio, x, y)
        };
        let es_burbuja_solo = |x: i32, y: i32| -> bool {
            let i = idx(x, y);
            pasa[i]
                && !anclados.contains(&(x, y))
                && burbuja[i]
                && Self::disco_ok_en(&pasa, ancho, alto, radio, x, y)
        };
        let vecinos = |x: i32, y: i32| -> [(i32, i32); 4] {
            [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
        };
        let mut alcanzables = vec![false; total];
        let ui = idx(ux, uy);
        if es_valida(ux, uy) {
            // Componente válido de la unidad (el relleno de escape
            // de otro campo jamás entra a un componente válido
            // ajeno: exige burbuja en el vecino).
            let mut cola = vec![ui];
            alcanzables[ui] = true;
            let mut cabeza = 0;
            while cabeza < cola.len() {
                let actual = cola[cabeza];
                cabeza += 1;
                let (cx, cy) = ((actual as i32) % ancho, (actual as i32) / ancho);
                for (nx, ny) in vecinos(cx, cy) {
                    if dentro(nx, ny) {
                        let ni = idx(nx, ny);
                        if !alcanzables[ni] && es_valida(nx, ny) {
                            alcanzables[ni] = true;
                            cola.push(ni);
                        }
                    }
                }
            }
        } else if es_burbuja_solo(ux, uy) {
            // Región de escape de la unidad (solo burbuja), y los
            // componentes válidos que tocan esa región: son los
            // destinos cuyo campo finita a la unidad por escape.
            let mut region = vec![false; total];
            let mut cola = vec![ui];
            region[ui] = true;
            let mut cabeza = 0;
            while cabeza < cola.len() {
                let actual = cola[cabeza];
                cabeza += 1;
                let (cx, cy) = ((actual as i32) % ancho, (actual as i32) / ancho);
                for (nx, ny) in vecinos(cx, cy) {
                    if dentro(nx, ny) {
                        let ni = idx(nx, ny);
                        if !region[ni] && es_burbuja_solo(nx, ny) {
                            region[ni] = true;
                            cola.push(ni);
                        }
                    }
                }
            }
            for celda in 0..total {
                if !region[celda] {
                    continue;
                }
                let (cx, cy) = ((celda as i32) % ancho, (celda as i32) / ancho);
                for (nx, ny) in vecinos(cx, cy) {
                    if !dentro(nx, ny) {
                        continue;
                    }
                    let ni = idx(nx, ny);
                    if alcanzables[ni] || !es_valida(nx, ny) {
                        continue;
                    }
                    let mut cola = vec![ni];
                    alcanzables[ni] = true;
                    let mut cabeza = 0;
                    while cabeza < cola.len() {
                        let actual = cola[cabeza];
                        cabeza += 1;
                        let (ax, ay) = ((actual as i32) % ancho, (actual as i32) / ancho);
                        for (mx, my) in vecinos(ax, ay) {
                            if dentro(mx, my) {
                                let mi = idx(mx, my);
                                if !alcanzables[mi] && es_valida(mx, my) {
                                    alcanzables[mi] = true;
                                    cola.push(mi);
                                }
                            }
                        }
                    }
                }
            }
        } else {
            return vec![false; n];
        }
        destinos
            .iter()
            .map(|d| {
                let (x, y) = d.celda();
                dentro(x, y) && es_valida(x, y) && alcanzables[idx(x, y)]
            })
            .collect()
    }

    /// Tabla de paso por dominios (cacheada en `pasa_tablas`): el
    /// BFS consulta esta tabla en vez de resolver tile+casilla por
    /// cada vecino. Misma fórmula que `Terreno::pasa`; los
    /// overrides de casilla (sparse) se aplican aparte con la
    /// consulta completa. Depende solo del terreno (no de anclados
    /// ni del destino), así que sobrevive a la época de anclados.
    pub(super) fn asegurar_pasa_tabla(&self, dominios: u64, ancho: i32, alto: i32) {
        let total = (ancho.max(0) * alto.max(0)) as usize;
        if self
            .pasa_tablas
            .borrow()
            .get(&dominios)
            .is_some_and(|t| t.pasa.len() == total)
        {
            return;
        }
        let Some(mapa) = self.mapa.as_ref() else {
            self.pasa_tablas.borrow_mut().insert(
                dominios,
                TablaPaso {
                    pasa: vec![false; total],
                    clara: Vec::new(),
                    costos: Vec::new(),
                },
            );
            return;
        };
        let terreno = Terreno {
            mapa: Some(mapa),
            casillas: &self.casillas,
            tile_pasa: &self.tile_pasa,
            tile_vista: &self.tile_vista,
            pasa_densa: None,
        };
        let aw = ancho.max(0) as usize;
        let ah = alto.max(0) as usize;
        debug_assert_eq!(aw, mapa.ancho() as usize);
        let palabras = aw.div_ceil(64);
        let mut t = vec![false; total];
        let mut filas = vec![0u64; ah * palabras];
        let construir_costos = total <= 2_000_000;
        let mut costos = if construir_costos {
            vec![0u32; total]
        } else {
            Vec::new()
        };
        let cima = mapa.plano_cima();
        let solidos = mapa.solidos();
        if let Some(plano) = cima.filter(|plano| plano.len() == total) {
            let tile_pasa = self.tile_pasa.as_slice();
            let tile_costos = self.tile_costos.as_slice();
            let tile_costos_denso = self.tile_costos_denso.as_slice();
            let tile_efecto_dominios = self.tile_efecto_dominios.as_slice();
            for y in 0..ah {
                let fila = y * aw;
                let base_bits = y * palabras;
                let ids = &plano[fila..fila + aw];
                let sol_row = &solidos[fila..fila + aw];
                let t_row = &mut t[fila..fila + aw];
                if construir_costos {
                    let c_row = &mut costos[fila..fila + aw];
                    let arr_pasa: Result<&[Option<u64>; TILES_DENSOS], _> =
                        tile_pasa.try_into();
                    let arr_costos: Result<&[u32; TILES_DENSOS], _> =
                        tile_costos_denso.try_into();
                    if let (Ok(tp), Ok(tc)) = (arr_pasa, arr_costos) {
                        for (w, ((ids_w, sol_w), (t_w, c_w))) in ids
                            .chunks(64)
                            .zip(sol_row.chunks(64))
                            .zip(t_row.chunks_mut(64).zip(c_row.chunks_mut(64)))
                            .enumerate()
                        {
                            filas[base_bits + w] = llenar_tramo_paso(
                                ids_w,
                                sol_w,
                                t_w,
                                c_w,
                                tp,
                                tc,
                                tile_efecto_dominios,
                                dominios,
                            );
                        }
                    } else {
                        for (w, ((ids_w, sol_w), (t_w, c_w))) in ids
                            .chunks(64)
                            .zip(sol_row.chunks(64))
                            .zip(t_row.chunks_mut(64).zip(c_row.chunks_mut(64)))
                            .enumerate()
                        {
                            let mut acum = 0u64;
                            let mut bit = 1u64;
                            for (((&id, &sol), t_slot), c_slot) in ids_w
                                .iter()
                                .zip(sol_w)
                                .zip(t_w.iter_mut())
                                .zip(c_w.iter_mut())
                            {
                                let mascara = tile_pasa.get(id as usize).copied().flatten();
                                let v = match mascara {
                                    Some(mascara) => mascara & dominios != 0,
                                    None => !sol,
                                };
                                *t_slot = v;
                                if v {
                                    acum |= bit;
                                    // `tile_costos` ya está en [1, 1_000_000] o
                                    // ausente → 1024; no hace falta max(1).
                                    let filtro =
                                        self.tile_efecto_dominios.get(id as usize).copied().unwrap_or(0);
                                    *c_slot = if filtro != 0 && filtro & dominios == 0 {
                                        1024
                                    } else {
                                        tile_costos
                                            .get(id as usize)
                                            .copied()
                                            .flatten()
                                            .unwrap_or(1024)
                                    };
                                }
                                bit <<= 1;
                            }
                            filas[base_bits + w] = acum;
                        }
                    }
                } else {
                    for (w, ((ids_w, sol_w), t_w)) in ids
                        .chunks(64)
                        .zip(sol_row.chunks(64))
                        .zip(t_row.chunks_mut(64))
                        .enumerate()
                    {
                        let mut acum = 0u64;
                        let mut bit = 1u64;
                        for ((&id, &sol), t_slot) in
                            ids_w.iter().zip(sol_w).zip(t_w.iter_mut())
                        {
                            let mascara = tile_pasa.get(id as usize).copied().flatten();
                            let v = match mascara {
                                Some(mascara) => mascara & dominios != 0,
                                None => !sol,
                            };
                            *t_slot = v;
                            if v {
                                acum |= bit;
                            }
                            bit <<= 1;
                        }
                        filas[base_bits + w] = acum;
                    }
                }
            }
        } else {
            for y in 0..ah {
                let fila = y * aw;
                let base_bits = y * palabras;
                for w in 0..palabras {
                    let x0 = w * 64;
                    let x1 = (x0 + 64).min(aw);
                    let mut acum = 0u64;
                    for x in x0..x1 {
                        let i = fila + x;
                        // Sin plano denso (mapa en archivo): el tile y
                        // el sólido salen por celda vía caché de
                        // chunks; el barrido es de carga, no de tick.
                        let id = cima
                            .and_then(|plano| plano.get(i).copied())
                            .or_else(|| {
                                mapa.tile_id(x as i32, y as i32, mapa.estratos() - 1)
                            });
                        let mascara =
                            id.and_then(|id| self.tile_pasa.get(id as usize).copied().flatten());
                        let v = match mascara {
                            Some(mascara) => mascara & dominios != 0,
                            None => !solidos
                                .get(i)
                                .copied()
                                .unwrap_or_else(|| mapa.es_solida(x as i32, y as i32)),
                        };
                        t[i] = v;
                        if v {
                            acum |= 1u64 << (x - x0);
                            if construir_costos {
                                let c = id
                                    .map(|id| self.costo_tile(id, dominios))
                                    .unwrap_or(1024);
                                costos[i] = c.max(1);
                            }
                        }
                    }
                    filas[base_bits + w] = acum;
                }
            }
        }
        if let Some(entrada_cima) = u16::try_from(mapa.estratos().saturating_sub(1)).ok() {
            for ((x, y, entrada), casilla) in &self.casillas {
                if *entrada == entrada_cima
                    && casilla.tile.is_some()
                    && *x >= 0
                    && *y >= 0
                    && *x < ancho
                    && *y < alto
                {
                    let (xu, yu) = (*x as usize, *y as usize);
                    let i = yu * aw + xu;
                    let v = terreno.pasa(dominios, *x, *y);
                    t[i] = v;
                    let bit = 1u64 << (xu & 63);
                    if v {
                        filas[yu * palabras + (xu >> 6)] |= bit;
                    } else {
                        filas[yu * palabras + (xu >> 6)] &= !bit;
                    }
                    if construir_costos {
                        if v {
                            let id_eff = terreno
                                .tile_en_cima(mapa, *x, *y)
                                .unwrap_or_else(|| {
                                    mapa.tile_id_en_entrada_por_indice(entrada_cima as usize, i)
                                });
                            let c = self.costo_tile(id_eff, dominios);
                            costos[i] = c.max(1);
                        } else {
                            costos[i] = 0;
                        }
                    }
                }
            }
        }
        // Ventana 3x3 en bits: por fila se erosiona el paso con las
        // vecinas horizontales (borde exterior = libre) y luego se AND
        // con las filas vecinas existentes. Misma semántica que el
        // triple bucle, O(celdas/64).
        let mut h = vec![0u64; ah * palabras];
        let resto = aw % 64;
        for y in 0..ah {
            let base = y * palabras;
            for w in 0..palabras {
                let r = filas[base + w];
                let prev = if w > 0 { filas[base + w - 1] } else { 0 };
                let next = if w + 1 < palabras {
                    filas[base + w + 1]
                } else {
                    0
                };
                let mut izq = (r << 1) | (prev >> 63);
                if w == 0 {
                    izq |= 1;
                }
                let mut der = (r >> 1) | (next << 63);
                if w + 1 == palabras {
                    if resto == 0 {
                        der |= 1u64 << 63;
                    } else {
                        der |= 1u64 << (resto - 1);
                    }
                }
                let mut hw = r & izq & der;
                if w + 1 == palabras && resto != 0 {
                    hw &= (1u64 << resto) - 1;
                }
                h[base + w] = hw;
            }
        }
        let mut clara = vec![0u64; ah * palabras];
        for y in 0..ah {
            for w in 0..palabras {
                let mut c = h[y * palabras + w];
                if y > 0 {
                    c &= h[(y - 1) * palabras + w];
                }
                if y + 1 < ah {
                    c &= h[(y + 1) * palabras + w];
                }
                clara[y * palabras + w] = c;
            }
        }
        self.pasa_tablas
            .borrow_mut()
            .insert(dominios, TablaPaso { pasa: t, clara, costos });
    }

    fn pasa_tabla(&self, dominios: u64, ancho: i32, alto: i32) -> Vec<bool> {
        self.asegurar_pasa_tabla(dominios, ancho, alto);
        self.pasa_tablas
            .borrow()
            .get(&dominios)
            .map(|t| t.pasa.clone())
            .unwrap_or_default()
    }

    /// Burbuja rasterizada de anclados inflados: misma igualdad
    /// exacta por celda que el escaneo por anclado (distancia
    /// centro a centro < radio_anclado + radio buscador), pero
    /// calculada una vez por construcción. La caja por anclado es
    /// superconjunto; la desigualdad por celda es la misma.
    fn burbuja_rejilla(
        anclados_con_radio: &[(Pos, i32)],
        radio: i32,
        ancho: i32,
        alto: i32,
    ) -> Vec<bool> {
        let total = (ancho.max(0) * alto.max(0)) as usize;
        let mut rejilla = vec![false; total];
        for (pos_anclado, radio_anclado) in anclados_con_radio {
            let rr = *radio_anclado as i64 + radio as i64;
            if rr <= 0 {
                continue;
            }
            let min_cx = (pos_anclado.x as i64 - rr).div_euclid(1024);
            let max_cx = (pos_anclado.x as i64 + rr).div_euclid(1024);
            let min_cy = (pos_anclado.y as i64 - rr).div_euclid(1024);
            let max_cy = (pos_anclado.y as i64 + rr).div_euclid(1024);
            for cy in min_cy.max(0)..=max_cy.min(alto as i64 - 1) {
                for cx in min_cx.max(0)..=max_cx.min(ancho as i64 - 1) {
                    let dx = cx * 1024 + 512 - pos_anclado.x as i64;
                    let dy = cy * 1024 + 512 - pos_anclado.y as i64;
                    if dx * dx + dy * dy < rr * rr {
                        rejilla[(cy * ancho as i64 + cx) as usize] = true;
                    }
                }
            }
        }
        rejilla
    }

    /// Disco exacto del buscador en una celda (radio > media
    /// celda): el círculo centrado en la celda no toca ninguna
    /// celda bloqueada de la tabla de paso. Misma fórmula que el
    /// A* (IA 1.2).
    pub(super) fn disco_ok_en(pasa_celda: &[bool], ancho: i32, alto: i32, radio: i32, x: i32, y: i32) -> bool {
        if radio <= 512 {
            return true;
        }
        let (cx, cy) = (x as i64 * 1024 + 512, y as i64 * 1024 + 512);
        let r = radio as i64;
        let min_cx = (cx - r).div_euclid(1024);
        let max_cx = (cx + r).div_euclid(1024);
        let min_cy = (cy - r).div_euclid(1024);
        let max_cy = (cy + r).div_euclid(1024);
        for cyy in min_cy..=max_cy {
            for cxx in min_cx..=max_cx {
                if cxx < 0 || cyy < 0 || cxx >= ancho as i64 || cyy >= alto as i64 {
                    continue;
                }
                if pasa_celda[(cyy * ancho as i64 + cxx) as usize] {
                    continue;
                }
                let px = cx.clamp(cxx * 1024, (cxx + 1) * 1024 - 1);
                let py = cy.clamp(cyy * 1024, (cyy + 1) * 1024 - 1);
                let dx = cx - px;
                let dy = cy - py;
                if dx * dx + dy * dy < r * r {
                    return false;
                }
            }
        }
        true
    }

    /// `disco_ok_en` para todas las celdas de la tabla en una pasada.
    /// En un mapa mayormente abierto marca desde las celdas bloqueadas
    /// (pocas) en vez de recorrer el vecindario del disco en cada
    /// celda pasable; misma desigualdad entera que `disco_ok_en`.
    pub(super) fn mascara_disco_ok(pasa_celda: &[bool], ancho: i32, alto: i32, radio: i32) -> Vec<bool> {
        let total = (ancho.max(0) * alto.max(0)) as usize;
        if radio <= 512 {
            return vec![true; total];
        }
        let r = radio as i64;
        let r2 = r * r;
        let max_k = ((r + 511) / 1024) as i32;
        let mut ok = vec![true; total];
        let bloqueadas = pasa_celda.iter().filter(|p| !**p).count();
        if bloqueadas == 0 {
            return ok;
        }
        if bloqueadas <= total.saturating_sub(bloqueadas) {
            let dist_eje = |k: i32| -> i64 {
                if k == 0 {
                    0
                } else if k > 0 {
                    k as i64 * 1024 - 511
                } else {
                    (-k) as i64 * 1024 - 512
                }
            };
            // Por cada fila del disco los kx válidos son un intervalo
            // contiguo: se precomputa una vez y se marca el tramo con
            // fill(false) en vez de repetir dist_eje y bounds por celda.
            let mut filas: Vec<(i32, i32, i32)> = Vec::new();
            for ky in -max_k..=max_k {
                let dy = dist_eje(ky);
                let dy2 = dy * dy;
                if dy2 >= r2 {
                    continue;
                }
                let mut hi_kx = 0;
                for kx in 1..=max_k {
                    let dx = dist_eje(kx);
                    if dx * dx + dy2 < r2 {
                        hi_kx = kx;
                    } else {
                        break;
                    }
                }
                let mut lo_kx = 0;
                for mag in 1..=max_k {
                    let dx = dist_eje(-mag);
                    if dx * dx + dy2 < r2 {
                        lo_kx = -mag;
                    } else {
                        break;
                    }
                }
                filas.push((ky, lo_kx, hi_kx));
            }
            // Mapa de diferencias por fila: cada bloqueada marca su
            // intervalo [l,r] con +1/-1 y un barrido final resuelve las
            // cubiertas; evita un fill/memset por fila y por bloqueada.
            // En mapas enormes (4 bytes/celda) se conserva el marcado
            // directo para no pedir un buffer temporal desproporcionado.
            if total <= 2_000_000 {
                let stride = ancho as usize + 1;
                let mut diff = vec![0i32; alto as usize * stride];
                for by in 0..alto {
                    for bx in 0..ancho {
                        if pasa_celda[(by * ancho + bx) as usize] {
                            continue;
                        }
                        for &(ky, lo_kx, hi_kx) in &filas {
                            let y = by + ky;
                            if y < 0 || y >= alto {
                                continue;
                            }
                            let l = (bx + lo_kx).max(0) as usize;
                            let r = (bx + hi_kx).min(ancho - 1) as usize;
                            let base = y as usize * stride;
                            diff[base + l] += 1;
                            diff[base + r + 1] -= 1;
                        }
                    }
                }
                for y in 0..alto as usize {
                    let base = y * stride;
                    let fila = y * ancho as usize;
                    let mut cubiertas = 0i32;
                    for x in 0..ancho as usize {
                        cubiertas += diff[base + x];
                        if cubiertas > 0 {
                            ok[fila + x] = false;
                        }
                    }
                }
                return ok;
            }
            for by in 0..alto {
                for bx in 0..ancho {
                    if pasa_celda[(by * ancho + bx) as usize] {
                        continue;
                    }
                    for &(ky, lo_kx, hi_kx) in &filas {
                        let y = by + ky;
                        if y < 0 || y >= alto {
                            continue;
                        }
                        let l = (bx + lo_kx).max(0) as usize;
                        let r = (bx + hi_kx).min(ancho - 1) as usize;
                        let base = y as usize * ancho as usize;
                        ok[base + l..=base + r].fill(false);
                    }
                }
            }
            ok
        } else {
            // Misma desigualdad que `disco_ok_en`, con los offsets del
            // disco calculados una vez: antes se repetían div_euclid y
            // clamps por cada celda pasable del mapa.
            let dist_eje_exacto = |k: i32| -> i64 {
                let cx = 512i64;
                let lo = k as i64 * 1024;
                let hi = (k as i64 + 1) * 1024 - 1;
                (cx - cx.clamp(lo, hi)).abs()
            };
            let mut offsets: Vec<(i32, i32)> = Vec::new();
            for ky in -max_k..=max_k {
                let dy = dist_eje_exacto(ky);
                let dy2 = dy * dy;
                if dy2 >= r2 {
                    continue;
                }
                for kx in -max_k..=max_k {
                    let dx = dist_eje_exacto(kx);
                    if dx * dx + dy2 < r2 {
                        offsets.push((kx, ky));
                    }
                }
            }
            for y in 0..alto {
                for x in 0..ancho {
                    let idx = (y * ancho + x) as usize;
                    if !pasa_celda[idx] {
                        ok[idx] = false;
                        continue;
                    }
                    for &(kx, ky) in &offsets {
                        let nx = x + kx;
                        let ny = y + ky;
                        if nx < 0 || ny < 0 || nx >= ancho || ny >= alto {
                            continue;
                        }
                        if !pasa_celda[(ny * ancho + nx) as usize] {
                            ok[idx] = false;
                            break;
                        }
                    }
                }
            }
            ok
        }
    }

    /// Prepara la máscara de disco para `(dominios, radio)` sin
    /// clonarla en cada consulta: los llamadores la leen del RefCell.
    fn asegurar_pasa_disco(&self, dominios: u64, ancho: i32, alto: i32, radio: i32) {
        if radio <= 512 {
            return;
        }
        let clave = (dominios, radio);
        let total = (ancho.max(0) * alto.max(0)) as usize;
        if self
            .pasa_disco
            .borrow()
            .get(&clave)
            .is_some_and(|v| v.len() == total)
        {
            return;
        }
        self.asegurar_pasa_tabla(dominios, ancho, alto);
        let ok = {
            let pasa_tablas = self.pasa_tablas.borrow();
            let pasa = pasa_tablas
                .get(&dominios)
                .map(|t| t.pasa.as_slice())
                .unwrap_or(&[]);
            Self::mascara_disco_ok(pasa, ancho, alto, radio)
        };
        self.pasa_disco.borrow_mut().insert(clave, ok);
    }

    pub(super) fn construir_campo(&self, dominios: u64, hasta: (i32, i32), radio: i32) -> Vec<u32> {
        self.stats_campos.set(self.stats_campos.get() + 1);
        let Some(mapa) = self.mapa.as_ref() else {
            return Vec::new();
        };
        let (ancho, alto) = (mapa.ancho(), mapa.alto());
        let total = (ancho.max(0) * alto.max(0)) as usize;
        let mut dist = vec![u32::MAX; total];
        if hasta.0 < 0 || hasta.1 < 0 || hasta.0 >= ancho || hasta.1 >= alto {
            return dist;
        }
        let anclados: FastSet<(i32, i32)> = self
            .entidades
            .iter()
            .filter(|entidad| entidad.anclado && entidad.radio > 0)
            .map(|entidad| entidad.pos.celda())
            .collect();
        let pasa_celda = self.pasa_tabla(dominios, ancho, alto);
        // Mismo disco exacto que el A*: con radio > media celda, una
        // celda solo es transitable si el círculo centrado en ella
        // no toca ninguna celda bloqueada ni ningún anclado inflado
        // (la llave del campo incluye el radio desde el correctivo
        // de la fase IA: sin eso, un campo poblado por un obrero
        // guiaba a un tanque contra el muro).
        let anclados_con_radio: Vec<(Pos, i32)> = self
            .entidades
            .iter()
            .filter(|entidad| entidad.anclado && entidad.radio > 0)
            .map(|entidad| (entidad.pos, entidad.radio))
            .collect();
        let burbuja_celda = Self::burbuja_rejilla(&anclados_con_radio, radio, ancho, alto);
        let burbuja_falla = |x: i32, y: i32| -> bool {
            burbuja_celda[(y as i64 * ancho as i64 + x as i64) as usize]
        };
        let disco_ok =
            |x: i32, y: i32| -> bool { Self::disco_ok_en(&pasa_celda, ancho, alto, radio, x, y) };
        let cabe = |x: i32, y: i32| -> bool { !burbuja_falla(x, y) && disco_ok(x, y) };
        let indice = |x: i32, y: i32| (y * ancho + x) as usize;
        let mut cola: Vec<usize> = Vec::new();
        let mut cabeza = 0;
        // La semilla pasa el mismo predicado que cualquier celda
        // del BFS: sembrar un
        // destino sólido/anclado guiaba a todo el ejército contra
        // el muro mientras el A* lo rechazaba. Semilla inválida =
        // campo vacío; el consumidor cae al A* o a insistir.
        let semilla_valida = !anclados.contains(&hasta)
            && pasa_celda[indice(hasta.0, hasta.1)]
            && cabe(hasta.0, hasta.1);
        // Semilla inválida: el BFS no sale y el relleno de escape
        // no tiene celdas finitas desde las que crecer — el campo
        // es todo `MAX` (lo que el consumidor ya leía). Volver ya
        // ahorra el escaneo completo en los destinos inválidos,
        // que en batalla son miles por tramo (verificaciones de
        // la oleada contra celdas en burbuja).
        if !semilla_valida {
            return dist;
        }
        if semilla_valida {
            dist[indice(hasta.0, hasta.1)] = 0;
            cola.push(indice(hasta.0, hasta.1));
        }
        while cabeza < cola.len() {
            let actual = cola[cabeza];
            cabeza += 1;
            let (cx, cy) = ((actual as i32) % ancho, (actual as i32) / ancho);
            let d = dist[actual];
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (cx + dx, cy + dy);
                if nx < 0 || ny < 0 || nx >= ancho || ny >= alto {
                    continue;
                }
                let ni = indice(nx, ny);
                if dist[ni] != u32::MAX
                    || anclados.contains(&(nx, ny))
                    || !pasa_celda[ni]
                    || !cabe(nx, ny)
                {
                    continue;
                }
                dist[ni] = d + 1;
                cola.push(ni);
            }
        }
        // Relleno de escape (IA 1.2): un cuerpo que nace dentro de
        // una burbuja (spawn pegado al centro de mando, radio
        // 512+1536) no tiene celda válida alrededor y el gradiente
        // lo dejaba sin paso — el A* fresco tampoco lo sacaba.
        // Las celdas excluidas solo por la burbuja reciben
        // distancia sobre un piso por encima de toda distancia
        // válida, para que el descenso salga de la burbuja sin que
        // el gradiente normal entre jamás a ellas (una celda de
        // escape con distancia chica atraía rutas válidas a través
        // de la burbuja: regresión cazada por el test del obrero).
        let piso_escape = dist
            .iter()
            .filter(|d| **d != u32::MAX)
            .max()
            .copied()
            .unwrap_or(0)
            + 1;
        let mut cola_escape: Vec<usize> = Vec::new();
        for (i, d) in dist.iter().enumerate() {
            if *d != u32::MAX {
                cola_escape.push(i);
            }
        }
        let mut cabeza_escape = 0;
        while cabeza_escape < cola_escape.len() {
            let actual = cola_escape[cabeza_escape];
            cabeza_escape += 1;
            let (cx, cy) = ((actual as i32) % ancho, (actual as i32) / ancho);
            let d = dist[actual];
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (cx + dx, cy + dy);
                if nx < 0 || ny < 0 || nx >= ancho || ny >= alto {
                    continue;
                }
                let ni = indice(nx, ny);
                if dist[ni] != u32::MAX
                    || anclados.contains(&(nx, ny))
                    || !pasa_celda[ni]
                    || !disco_ok(nx, ny)
                    || !burbuja_falla(nx, ny)
                {
                    continue;
                }
                dist[ni] = if d < piso_escape {
                    piso_escape + 1
                } else {
                    d + 1
                };
                cola_escape.push(ni);
            }
        }
        dist
    }

    fn dims_bloques(&self) -> (i32, i32, i32, i32) {
        let (ancho, alto) = self
            .mapa
            .as_ref()
            .map(|m| (m.ancho(), m.alto()))
            .unwrap_or((0, 0));
        let b = Self::BLOQUE_NAV;
        (
            ancho,
            alto,
            if ancho > 0 { (ancho + b - 1) / b } else { 0 },
            if alto > 0 { (alto + b - 1) / b } else { 0 },
        )
    }

    /// ¿Hay presupuesto para construir un campo más este paso?
    fn hay_presupuesto(&self) -> bool {
        self.stats_presupuesto.get() < Self::PRESUPUESTO_CONSTRUCCIONES_PASO
    }

    fn gastar_presupuesto(&self) {
        self.stats_presupuesto.set(self.stats_presupuesto.get() + 1);
    }

    /// Tabla de bloques transitables y su costo de entrada por
    /// (dominios, radio, época): un bloque pasa si alguna celda pasa
    /// la tabla del terreno y el disco del radio; su costo es el
    /// promedio de `costo_celda` de sus celdas pasables × lado del
    /// bloque (el agua que frena cuesta mas que el sendero: misma
    /// tabla que el A* fino usa en `camino_hacia`). La casilla de una
    /// celda pesa en el paso, no en el costo (aproximacion v1).
    pub(super) fn tabla_bloques(&self, dominios: u64, radio: i32) -> (Vec<bool>, Vec<u32>) {
        // Para radio <= 512 el disco no restringe ninguna celda: la
        // tabla es idéntica para todos esos radios y comparte caché.
        let radio_clave = if radio <= 512 { 0 } else { radio };
        let clave = (dominios, radio_clave, self.anclas_epoch);
        if let Some(t) = self.bloques_pasa.borrow().get(&clave) {
            return t.clone();
        }
        let (ancho, alto, bw, bh) = self.dims_bloques();
        if bw == 0 || bh == 0 {
            return (Vec::new(), Vec::new());
        }
        self.gastar_presupuesto();
        self.stats_bloques.set(self.stats_bloques.get() + 1);
        self.asegurar_pasa_tabla(dominios, ancho, alto);
        self.asegurar_pasa_disco(dominios, ancho, alto, radio);
        let (tabla, costos) = {
            let total_mapa = (ancho as usize) * (alto as usize);
            let pasa_tablas = self.pasa_tablas.borrow();
            let Some(tabla_paso) = pasa_tablas.get(&dominios) else {
                return (vec![false; (bw * bh) as usize], vec![u32::MAX; (bw * bh) as usize]);
            };
            if tabla_paso.pasa.len() != total_mapa {
                return (vec![false; (bw * bh) as usize], vec![u32::MAX; (bw * bh) as usize]);
            }
            let pasa = tabla_paso.pasa.as_slice();
            let costos_celda = if tabla_paso.costos.len() == total_mapa {
                Some(tabla_paso.costos.as_slice())
            } else {
                None
            };
            let disco = self.pasa_disco.borrow();
            let disco_ok = if radio > 512 {
                disco.get(&(dominios, radio)).map(|v| v.as_slice())
            } else {
                None
            };
            let cima = self.mapa.as_ref().and_then(|m| m.plano_cima());
            let b = Self::BLOQUE_NAV;
            let mut tabla = vec![false; (bw * bh) as usize];
            let mut costos = vec![u32::MAX; (bw * bh) as usize];
            if let Some(cs) = costos_celda
                && disco_ok.is_none()
            {
                // Caso común (radio <= 512 y mapa dentro del tope de
                // costos): promedio por filas del bloque con zips sin
                // índice por celda.
                for by in 0..bh {
                    for bx in 0..bw {
                        let mut suma: u64 = 0;
                        let mut cuenta: u64 = 0;
                        let x0 = (bx * b) as usize;
                        let x1 = (((bx + 1) * b).min(ancho)) as usize;
                        for cy in (by * b)..((by + 1) * b).min(alto) {
                            let fila = (cy * ancho) as usize;
                            for (&p, &c) in pasa[fila + x0..fila + x1]
                                .iter()
                                .zip(cs[fila + x0..fila + x1].iter())
                            {
                                if p {
                                    suma += c as u64;
                                    cuenta += 1;
                                }
                            }
                        }
                        let idx = (by * bw + bx) as usize;
                        tabla[idx] = cuenta > 0;
                        if cuenta > 0 {
                            costos[idx] =
                                (((suma / cuenta) * b as u64).min(u32::MAX as u64)) as u32;
                        }
                    }
                }
            } else {
                for by in 0..bh {
                    for bx in 0..bw {
                        let mut ok = false;
                        let mut suma: u64 = 0;
                        let mut cuenta: u64 = 0;
                        for cy in (by * b)..((by + 1) * b).min(alto) {
                            let fila = (cy * ancho) as usize;
                            for cx in (bx * b)..((bx + 1) * b).min(ancho) {
                                let idx_celda = fila + cx as usize;
                                if !pasa[idx_celda]
                                    || disco_ok.is_some_and(|mask| !mask[idx_celda])
                                {
                                    continue;
                                }
                                ok = true;
                                let costo = match costos_celda {
                                    Some(cs) => cs[idx_celda],
                                    None => cima
                                        .and_then(|ids| ids.get(idx_celda).copied())
                                        .map(|id| self.costo_tile(id, dominios))
                                        .unwrap_or(1024),
                                };
                                suma += costo as u64;
                                cuenta += 1;
                            }
                        }
                        let idx = (by * bw + bx) as usize;
                        tabla[idx] = ok;
                        if cuenta > 0 {
                            costos[idx] =
                                (((suma / cuenta) * b as u64).min(u32::MAX as u64)) as u32;
                        }
                    }
                }
            }
            (tabla, costos)
        };
        {
            let bytes = tabla.len() + costos.len() * std::mem::size_of::<u32>();
            let mut cache = self.bloques_pasa.borrow_mut();
            let mut orden = self.bloques_pasa_orden.borrow_mut();
            // Solo se llega aquí tras un miss: una clave por entrada
            // viva y la cola queda 1:1 con la caché.
            cache.insert(clave, (tabla.clone(), costos.clone()));
            orden.push_back(clave);
            let mut total = self.bloques_pasa_bytes.get() + bytes;
            while total > Self::BYTES_MAX_BLOQUES_PASA {
                match orden.pop_front() {
                    Some(vieja) => {
                        if let Some(v) = cache.remove(&vieja) {
                            total -= v.0.len() + v.1.len() * std::mem::size_of::<u32>();
                        }
                    }
                    None => break,
                }
            }
            self.bloques_pasa_bytes.set(total);
        }
        (tabla, costos)
    }

    /// Vecino de menor distancia en un campo (grueso o local ya
    /// resuelto a índices): el menor valor finito entre los 4 vecinos.
    fn vecino_menor(
        dist: &[u32],
        ancho: i32,
        alto: i32,
        celda: (i32, i32),
    ) -> Option<(i32, i32)> {
        let idx = |x: i32, y: i32| (y * ancho + x) as usize;
        let d = *dist.get(idx(celda.0, celda.1))?;
        if d == u32::MAX || d == 0 {
            return None;
        }
        let mut mejor: Option<(u32, (i32, i32))> = None;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (celda.0 + dx, celda.1 + dy);
            if nx < 0 || ny < 0 || nx >= ancho || ny >= alto {
                continue;
            }
            let nd = dist[idx(nx, ny)];
            if nd < d && mejor.is_none_or(|(bd, _)| nd < bd) {
                mejor = Some((nd, (nx, ny)));
            }
        }
        mejor.map(|(_, c)| c)
    }

    /// Portal hacia el destino: devuelve la celda de entrada del
    /// vecino de menor distancia BFS cuyo borde SI tiene portal real
    /// (el de menor distancia cruda puede estar tras un muro sellado).
    fn siguiente_bloque(
        &self,
        dist: &[u32],
        bw: i32,
        bh: i32,
        bo: (i32, i32),
        dominios: u64,
        cerca_de: (i32, i32),
        radio: i32,
        anclados: Option<&AncladosNav>,
    ) -> Option<(i32, i32)> {
        let (bx, by) = bo;
        if bx < 0 || by < 0 || bx >= bw || by >= bh {
            return None;
        }
        let base = (by * bw + bx) as usize;
        let d0 = *dist.get(base)?;
        if d0 == u32::MAX || d0 == 0 {
            return None;
        }
        let mut candidatos: [(u32, (i32, i32)); 4] = [(u32::MAX, (0, 0)); 4];
        let mut n = 0usize;
        if bx + 1 < bw {
            let nd = dist[base + 1];
            if nd < d0 {
                candidatos[n] = (nd, (bx + 1, by));
                n += 1;
            }
        }
        if bx > 0 {
            let nd = dist[base - 1];
            if nd < d0 {
                candidatos[n] = (nd, (bx - 1, by));
                n += 1;
            }
        }
        if by + 1 < bh {
            let nd = dist[base + bw as usize];
            if nd < d0 {
                candidatos[n] = (nd, (bx, by + 1));
                n += 1;
            }
        }
        if by > 0 {
            let nd = dist[base - bw as usize];
            if nd < d0 {
                candidatos[n] = (nd, (bx, by - 1));
                n += 1;
            }
        }
        candidatos[..n].sort_by_key(|(d, _)| *d);
        candidatos[..n].iter().find_map(|(_, nb)| {
            self.borde_conectado(bo, *nb, dominios, cerca_de, radio, anclados)
        })
    }

    /// Paso grueso: BFS sobre bloques desde el bloque destino
    /// (compartido por todos los que van allí) y la mejor celda
    /// transitable del bloque siguiente. `None` = sin ruta gruesa o
    /// sin presupuesto este tick (el llamador insiste contra el muro).
    fn paso_por_bloques(
        &self,
        desde: Pos,
        hasta: Pos,
        dominios: u64,
        radio: i32,
        anclados: Option<&AncladosNav>,
    ) -> Option<(i32, i32)> {
        let (_ancho, _alto, bw, bh) = self.dims_bloques();
        if bw == 0 || bh == 0 {
            return None;
        }
        let b = Self::BLOQUE_NAV;
        let b_shift = b.trailing_zeros();
        let bloque_de = |celda: (i32, i32)| {
            (
                (celda.0 >> b_shift).clamp(0, bw - 1),
                (celda.1 >> b_shift).clamp(0, bh - 1),
            )
        };
        let bo = bloque_de(desde.celda());
        let bd = bloque_de(hasta.celda());
        if bo == bd {
            return None;
        }
        let clave = (dominios, bd.0, bd.1, self.anclas_epoch, radio);
        let portal: Option<(i32, i32)> = {
            let cache = self.campos_bloque.borrow();
            match cache.get(&clave) {
                Some(dist) => self.siguiente_bloque(
                    dist,
                    bw,
                    bh,
                    bo,
                    dominios,
                    desde.celda(),
                    radio,
                    anclados,
                ),
                None => None,
            }
        };
        let portal = match portal {
            Some(s) => s,
            None => {
                if self.campos_bloque.borrow().contains_key(&clave) {
                    return None; // cacheado e inalcanzable en grueso
                }
                if !self.hay_presupuesto() {
                    return None;
                }
                self.gastar_presupuesto();
                self.stats_bloques.set(self.stats_bloques.get() + 1);
                let (tabla, costos_bloque) = self.tabla_bloques(dominios, radio);
                debug_assert!((bw as i64) * (bh as i64) <= u32::MAX as i64);
                // Rejilla con marco de 1 bloque (marco no transitable): el
                // Dijkstra camina sin checar límites ni recalcular cx/cy por
                // pop; el índice con marco preserva el orden row-major para
                // el desempate del heap.
                let stride = bw as usize + 2;
                let total_p = stride * (bh as usize + 2);
                let mut dist = vec![u32::MAX; total_p];
                // Costo 0 marca bloque intransitable o marco; un bloque
                // pasable siempre tiene costo positivo (promedio ≥ 1 × 16).
                let mut costos_p = vec![0u32; total_p];
                let mut borde_base = vec![0u32; total_p];
                for y in 0..bh as usize {
                    let src = y * bw as usize;
                    let dst = (y + 1) * stride + 1;
                    let w = bw as usize;
                    let t_row = &tabla[src..src + w];
                    let c_row = &costos_bloque[src..src + w];
                    for (x, ((&pasa, &costo), (slot, base))) in t_row
                        .iter()
                        .zip(c_row)
                        .zip(
                            costos_p[dst..dst + w]
                                .iter_mut()
                                .zip(borde_base[dst..dst + w].iter_mut()),
                        )
                        .enumerate()
                    {
                        *slot = if pasa { costo } else { 0 };
                        *base = ((y * w + x) as u32) * 4;
                    }
                }
                let mut cola: std::collections::BinaryHeap<std::cmp::Reverse<u64>> =
                    std::collections::BinaryHeap::new();
                // Dijkstra desde el bloque destino en reversa: entrar
                // a un bloque paga su costo (terreno); el agua frena.
                let inicio = (bd.1 as usize + 1) * stride + (bd.0 as usize + 1);
                dist[inicio] = 0;
                cola.push(std::cmp::Reverse(inicio as u64));
                let ctx4 = (dominios, self.anclas_epoch, radio, anclados.is_some());
                let mut denso = Some(self.borde_denso.borrow());
                let mut slot_idx = denso
                    .as_ref()
                    .and_then(|cache| {
                        cache
                            .slots
                            .iter()
                            .position(|s| s.ctx == Some(ctx4) && s.bw == bw && s.bh == bh)
                    })
                    .unwrap_or(0);
                if denso
                    .as_ref()
                    .is_some_and(|cache| cache.slots[slot_idx].ctx != Some(ctx4))
                {
                    drop(denso.take());
                }
                let pasos: [isize; 4] = [1, -1, stride as isize, -(stride as isize)];
                while let Some(std::cmp::Reverse(clave)) = cola.pop() {
                    let d = (clave >> 32) as u32;
                    let ci = (clave & 0xffff_ffff) as usize;
                    if d != dist[ci] {
                        continue;
                    }
                    let base_borde = borde_base[ci] as usize;
                    for (dir, &paso) in pasos.iter().enumerate() {
                        let ni = ci.wrapping_add_signed(paso);
                        let costo = costos_p[ni];
                        if costo == 0 {
                            continue;
                        }
                        let ok_cache = denso
                            .as_ref()
                            .map_or(0, |cache| cache.slots[slot_idx & 3].ok[base_borde + dir]);
                        let portal_ok = if ok_cache != 0 {
                            ok_cache == 2
                        } else {
                            drop(denso.take());
                                let cx = (ci % stride) as i32 - 1;
                                let cy = (ci / stride) as i32 - 1;
                                let (dx, dy) = match dir {
                                    0 => (1, 0),
                                    1 => (-1, 0),
                                    2 => (0, 1),
                                    _ => (0, -1),
                                };
                                let ok = self
                                    .borde_conectado(
                                        (cx, cy),
                                        (cx + dx, cy + dy),
                                        dominios,
                                        desde.celda(),
                                        radio,
                                        anclados,
                                    )
                                    .is_some();
                                let cache = self.borde_denso.borrow();
                            if let Some(si) = cache.slots.iter().position(|s| {
                                s.ctx == Some(ctx4) && s.bw == bw && s.bh == bh
                            }) {
                                slot_idx = si;
                                denso = Some(cache);
                            }
                            ok
                        };
                        if !portal_ok {
                            continue;
                        }
                        // Costo de entrar AL bloque vecino (el que se
                        // pisa al cruzar), simetrico en reversa.
                        let cand = d.saturating_add(costo);
                        if cand < dist[ni] {
                            dist[ni] = cand;
                            cola.push(std::cmp::Reverse(
                                ((cand as u64) << 32) | ni as u64,
                            ));
                        }
                    }
                }
                drop(denso.take());
                let w = bw as usize;
                let mut dist_plano = vec![u32::MAX; (bw * bh) as usize];
                for y in 0..bh as usize {
                    let src = (y + 1) * stride + 1;
                    let dst = y * w;
                    dist_plano[dst..dst + w].copy_from_slice(&dist[src..src + w]);
                }
                let s = self.siguiente_bloque(
                    &dist_plano,
                    bw,
                    bh,
                    bo,
                    dominios,
                    desde.celda(),
                    radio,
                    anclados,
                );
                let bytes = dist_plano.len() * 4;
                {
                    let mut cache = self.campos_bloque.borrow_mut();
                    let mut orden = self.campos_bloque_orden.borrow_mut();
                    cache.insert(clave, dist_plano);
                    orden.push_back(clave);
                    let mut total = self.campos_bloque_bytes.get() + bytes;
                    while total > Self::BYTES_MAX_CAMPOS_BLOQUE {
                        match orden.pop_front() {
                            Some(vieja) => {
                                if let Some(v) = cache.remove(&vieja) {
                                    total -= v.len() * 4;
                                }
                            }
                            None => break,
                        }
                    }
                    self.campos_bloque_bytes.set(total);
                }
                s?
            }
        };
        // `portal` ya es la celda de entrada del borde hacia el bloque
        // siguiente (la pasable fronteriza mas cercana al agente). El
        // portal puede no estar en recta: el muro que separa el bloque
        // actual del siguiente obliga a rodearlo dentro del bloque de
        // origen. Sin paso local, el steering insiste contra el muro y
        // el cuerpo se queda oscilando en el borde (lab_chase).
        let portal_pos = (portal.0 * 1024 + 512, portal.1 * 1024 + 512);
        let destino_portal = Pos::new(portal_pos.0, portal_pos.1);
        let nav_vacia = AncladosNav::default();
        let anclados = anclados.unwrap_or(&nav_vacia);
        if self.recta_pasa_con(
            desde,
            destino_portal,
            dominios,
            radio,
            anclados,
        ) {
            return Some(portal_pos);
        }
        Some(
            self.paso_local(desde, destino_portal, dominios, radio, anclados)
                .unwrap_or(portal_pos),
        )
    }

    /// Celda de entrada en `b2` desde `b1` para un borde horizontal o
    /// vertical y una máscara de filas/columnas válidas.
    fn portal_desde_mascara(
        mascara: u32,
        b1: (i32, i32),
        b2: (i32, i32),
        centro_a: i32,
    ) -> Option<(i32, i32)> {
        if mascara == 0 {
            return None;
        }
        let b = Self::BLOQUE_NAV;
        let (dx, dy) = (b2.0 - b1.0, b2.1 - b1.1);
        let a = Self::ORDEN_BORDE[centro_a as usize]
            .iter()
            .copied()
            .find(|&a| mascara & (1u32 << a) != 0)? as i32;
        Some(if dx == 1 {
            (b2.0 * b, b2.1 * b + a)
        } else if dx == -1 {
            (b2.0 * b + b - 1, b2.1 * b + a)
        } else if dy == 1 {
            (b2.0 * b + a, b2.1 * b)
        } else {
            (b2.0 * b + a, b2.1 * b + b - 1)
        })
    }

    /// Celda de entrada en `b2` desde `b1`: par de celdas pasables
    /// adyacentes sobre el borde compartido, la mas cercana a
    /// `cerca_de`. Cacheado por (bloques, dominios, epoca).
    fn borde_conectado(
        &self,
        b1: (i32, i32),
        b2: (i32, i32),
        dominios: u64,
        cerca_de: (i32, i32),
        radio: i32,
        anclados: Option<&AncladosNav>,
    ) -> Option<(i32, i32)> {
        let b = Self::BLOQUE_NAV;
        let (dx, dy) = (b2.0 - b1.0, b2.1 - b1.1);
        let dir = match (dx, dy) {
            (1, 0) => 0usize,
            (-1, 0) => 1,
            (0, 1) => 2,
            (0, -1) => 3,
            _ => return None,
        };
        let centro_a = if dx != 0 {
            (cerca_de.1 - b1.1 * b).clamp(0, b - 1)
        } else {
            (cerca_de.0 - b1.0 * b).clamp(0, b - 1)
        };
        let ctx = (dominios, self.anclas_epoch, radio, anclados.is_some());
        let mut generacion = None;
        {
            let mut cache = self.borde_denso.borrow_mut();
            let slot_idx = if let Some(idx) = cache.slots.iter().position(|s| s.ctx == Some(ctx)) {
                idx
            } else {
                let idx = cache
                    .slots
                    .iter()
                    .position(|s| s.ctx.is_none())
                    .unwrap_or(0);
                let (ancho, alto) = self
                    .mapa
                    .as_ref()
                    .map(|m| (m.ancho(), m.alto()))
                    .unwrap_or((0, 0));
                let slot = &mut cache.slots[idx];
                slot.ctx = Some(ctx);
                slot.generacion = slot.generacion.wrapping_add(1);
                if slot.generacion == 0 {
                    slot.generacion = 1;
                }
                slot.bw = if ancho > 0 { (ancho + b - 1) / b } else { 0 };
                slot.bh = if alto > 0 { (alto + b - 1) / b } else { 0 };
                let total = slot.bw.max(0) as usize * slot.bh.max(0) as usize * 4;
                if slot.celdas.len() != total {
                    slot.celdas.clear();
                    slot.celdas.resize(total, (0, 0));
                    slot.ok.clear();
                    slot.ok.resize(total, 0);
                } else {
                    slot.ok.fill(0);
                }
                idx
            };
            let denso = &mut cache.slots[slot_idx];
            if b1.0 >= 0 && b1.1 >= 0 && b1.0 < denso.bw && b1.1 < denso.bh {
                let idx = (b1.1 as usize * denso.bw as usize + b1.0 as usize) * 4 + dir;
                let (marca, valor) = denso.celdas[idx];
                if marca == denso.generacion && denso.ok[idx] != 0 {
                    return Self::portal_desde_mascara(
                        valor as u32,
                        b1,
                        b2,
                        centro_a,
                    );
                }
                generacion = Some((idx, denso.generacion));
            }
        }
        let (ancho, alto) = self
            .mapa
            .as_ref()
            .map(|m| (m.ancho(), m.alto()))
            .unwrap_or((0, 0));
        let clave = (
            b1.0,
            b1.1,
            b2.0,
            b2.1,
            dominios,
            self.anclas_epoch,
            radio,
            anclados.is_some(),
        );
        if let Some(&mascara) = self.bordes_conectados.borrow().get(&clave) {
            if let Some((idx, marca)) = generacion {
                let mut cache = self.borde_denso.borrow_mut();
                if let Some(denso) = cache.slots.iter_mut().find(|s| s.ctx == Some(ctx)) {
                    denso.celdas[idx] = (marca, mascara as u64);
                    denso.ok[idx] = if mascara == 0 { 1 } else { 2 };
                }
            }
            return Self::portal_desde_mascara(mascara, b1, b2, centro_a);
        }
        self.asegurar_pasa_tabla(dominios, ancho, alto);
        self.asegurar_pasa_disco(dominios, ancho, alto, radio);
        let pasa_tablas = self.pasa_tablas.borrow();
        let pasa = pasa_tablas
            .get(&dominios)
            .map(|t| t.pasa.as_slice())
            .unwrap_or(&[]);
        let disco = self.pasa_disco.borrow();
        let disco_ok = if radio > 512 {
            disco.get(&(dominios, radio)).map(|v| v.as_slice())
        } else {
            None
        };
        let portal_libre = |c: (i32, i32)| -> bool {
            let idx = (c.1 * ancho + c.0) as usize;
            if pasa.get(idx).copied() != Some(true) {
                return false;
            }
            if let Some(mask) = disco_ok
                && mask.get(idx).copied() != Some(true)
            {
                return false;
            }
            if let Some(anclados) = anclados
                && !anclados.celda_libre_en(c.0, c.1, radio)
            {
                return false;
            }
            true
        };
        let mut mascara = 0u32;
        for a in 0..b {
            let (ca, cb) = if dx == 1 {
                ((b1.0 * b + b - 1, b1.1 * b + a), (b2.0 * b, b2.1 * b + a))
            } else if dx == -1 {
                ((b1.0 * b, b1.1 * b + a), (b2.0 * b + b - 1, b2.1 * b + a))
            } else if dy == 1 {
                ((b1.0 * b + a, b1.1 * b + b - 1), (b2.0 * b + a, b2.1 * b))
            } else {
                ((b1.0 * b + a, b1.1 * b), (b2.0 * b + a, b2.1 * b + b - 1))
            };
            if ca.0 < 0 || ca.1 < 0 || cb.0 < 0 || cb.1 < 0
                || ca.0 >= ancho || ca.1 >= alto || cb.0 >= ancho || cb.1 >= alto
            {
                continue;
            }
            if portal_libre(ca) && portal_libre(cb) {
                mascara |= 1u32 << a as u32;
            }
        }
        let celda = Self::portal_desde_mascara(mascara, b1, b2, centro_a);
        let clave_rev = (
            b2.0,
            b2.1,
            b1.0,
            b1.1,
            dominios,
            self.anclas_epoch,
            radio,
            anclados.is_some(),
        );
        {
            let mut cache = self.bordes_conectados.borrow_mut();
            if cache.len() > 200_000 {
                cache.clear();
                *self.borde_denso.borrow_mut() = BordeDensoCache::default();
            }
            cache.insert(clave, mascara);
            cache.insert(clave_rev, mascara);
        }
        if let Some((idx, marca)) = generacion {
            let mut cache = self.borde_denso.borrow_mut();
            if let Some(denso) = cache.slots.iter_mut().find(|s| s.ctx == Some(ctx)) {
                let valor = mascara as u64;
                let ok = if mascara == 0 { 1 } else { 2 };
                denso.celdas[idx] = (marca, valor);
                denso.ok[idx] = ok;
                if b2.0 >= 0 && b2.1 >= 0 && b2.0 < denso.bw && b2.1 < denso.bh {
                    let idx_rev = (b2.1 as usize * denso.bw as usize + b2.0 as usize) * 4
                        + (dir ^ 1);
                    denso.celdas[idx_rev] = (marca, valor);
                    denso.ok[idx_rev] = ok;
                }
            }
        }
        celda
    }

    /// Paso local fino dentro del bloque destino (ventana ±1 bloque):
    /// BFS acotado al destino exacto, cacheado por celda destino.
    /// Los cuerpos anclados bloquean su celda y su burbuja inflada
    /// como en `camino_hacia`; si el origen nace dentro de una
    /// burbuja se relaja solo esa burbuja para poder salir, y ese
    /// caso no se cachea porque depende del origen.
    fn paso_local(
        &self,
        desde: Pos,
        hasta: Pos,
        dominios: u64,
        radio: i32,
        anclados: &AncladosNav,
    ) -> Option<(i32, i32)> {
        let (ancho, alto, _, _) = self.dims_bloques();
        if ancho == 0 || alto == 0 {
            return None;
        }
        let b = Self::BLOQUE_NAV;
        let dc = hasta.celda();
        let clave = (dominios, dc.0, dc.1, self.anclas_epoch, radio);
        let hay_anclados = !anclados.esta_vacio();
        let burbujas_origen: Vec<usize> = if hay_anclados {
            anclados.burbujas_en_punto(desde, radio)
        } else {
            Vec::new()
        };
        let cacheable = burbujas_origen.is_empty();
        if cacheable
            && let Some((ox, oy, dist, w, h)) = self
                .campos_locales
                .borrow()
                .get(&clave)
                .map(|(ox, oy, d)| {
                    (
                        *ox,
                        *oy,
                        d.clone(),
                        ancho.min(*ox + 48) - *ox,
                        alto.min(*oy + 48) - *oy,
                    )
                })
        {
            let cc = desde.celda();
            let rel = (cc.0 - ox, cc.1 - oy);
            if rel.0 < 0 || rel.1 < 0 || rel.0 >= w || rel.1 >= h {
                return None;
            }
            return Self::vecino_menor(&dist, w, h, rel)
                .map(|c| ((c.0 + ox) * 1024 + 512, (c.1 + oy) * 1024 + 512));
        }
        if !self.hay_presupuesto() {
            return None;
        }
        self.gastar_presupuesto();
        self.stats_locales.set(self.stats_locales.get() + 1);
        let ox = (dc.0.div_euclid(b) * b - b).clamp(0, (ancho - 1).max(0));
        let oy = (dc.1.div_euclid(b) * b - b).clamp(0, (alto - 1).max(0));
        let w = (ox + 48).min(ancho) - ox;
        let h = (oy + 48).min(alto) - oy;
        let idx = |x: i32, y: i32| ((y - oy) * w + (x - ox)) as usize;
        let libre = |x: i32, y: i32| -> bool {
            if !self.pasa(dominios, x, y) {
                return false;
            }
            if !hay_anclados {
                return true;
            }
            if anclados.celdas.contains(&(x, y)) {
                return false;
            }
            anclados.burbuja_libre_en_celda(x, y, radio, &burbujas_origen)
        };
        let mut dist = vec![u32::MAX; (w * h) as usize];
        if dc.0 >= ox && dc.0 < ox + w && dc.1 >= oy && dc.1 < oy + h && libre(dc.0, dc.1) {
            let mut cola: Vec<(i32, i32)> = vec![dc];
            dist[idx(dc.0, dc.1)] = 0;
            let mut cabeza = 0;
            while cabeza < cola.len() {
                let (cx, cy) = cola[cabeza];
                cabeza += 1;
                let d = dist[idx(cx, cy)];
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, ny) = (cx + dx, cy + dy);
                    if nx < ox || ny < oy || nx >= ox + w || ny >= oy + h {
                        continue;
                    }
                    let ni = idx(nx, ny);
                    if dist[ni] != u32::MAX || !libre(nx, ny) {
                        continue;
                    }
                    dist[ni] = d + 1;
                    cola.push((nx, ny));
                }
            }
        }
        if cacheable {
            let bytes = dist.len() * 4;
            let mut cache = self.campos_locales.borrow_mut();
            let mut orden = self.campos_locales_orden.borrow_mut();
            cache.insert(clave, (ox, oy, dist.clone()));
            orden.push_back(clave);
            let mut total = self.campos_locales_bytes.get() + bytes;
            while total > Self::BYTES_MAX_CAMPOS_LOCALES {
                match orden.pop_front() {
                    Some(vieja) => {
                        if let Some((_, _, v)) = cache.remove(&vieja) {
                            total -= v.len() * 4;
                        }
                    }
                    None => break,
                }
            }
            self.campos_locales_bytes.set(total);
        }
        let cc = desde.celda();
        let rel = (cc.0 - ox, cc.1 - oy);
        if rel.0 < 0 || rel.1 < 0 || rel.0 >= w || rel.1 >= h {
            return None;
        }
        Self::vecino_menor(&dist, w, h, rel)
            .map(|c| ((c.0 + ox) * 1024 + 512, (c.1 + oy) * 1024 + 512))
    }

    /// Destino efectivo del steering de IA:
    /// 1) en el mismo bloque, recta o campo local fino al destino
    /// exacto; 2) entre bloques con campo grueso ya construido, paso
    /// por bloques cacheado (sin pagar el DDA de la recta por agente
    /// y tick: medido en L1/L2, el DDA con hashmaps por celda domina
    /// cuando hay cache caliente); 3) sin cache, la recta primero y
    /// solo si esta cerrada se construye el campo grueso del bloque
    /// destino (compartido). Las construcciones nuevas respetan un
    /// presupuesto por paso en unidades de trabajo: lo que no entra
    /// insiste contra el destino exacto este tick. Sin camino
    /// devuelve el destino tal cual (insistir contra el muro).
    #[cfg(test)]
    pub(super) fn destino_navegable(
        &mut self,
        desde: Pos,
        hasta: (i32, i32),
        dominios: u64,
        radio: i32,
    ) -> (i32, i32) {
        let anclados = self.snapshot_anclados_nav();
        self.destino_navegable_con(desde, hasta, dominios, radio, &anclados)
    }

    pub(super) fn destino_navegable_con(
        &mut self,
        desde: Pos,
        hasta: (i32, i32),
        dominios: u64,
        radio: i32,
        anclados: &AncladosNav,
    ) -> (i32, i32) {
        self.stats_navegable.set(self.stats_navegable.get() + 1);
        let destino = Pos::new(hasta.0, hasta.1);
        if desde.celda() == destino.celda() {
            return hasta;
        }
        let anclados_opc = if anclados.esta_vacio() {
            None
        } else {
            Some(anclados)
        };
        let b = Self::BLOQUE_NAV;
        let b_shift = b.trailing_zeros();
        let bo = (desde.celda().0 >> b_shift, desde.celda().1 >> b_shift);
        let bd = (destino.celda().0 >> b_shift, destino.celda().1 >> b_shift);
        if bo == bd {
            if self.recta_pasa_con(desde, destino, dominios, radio, anclados) {
                return hasta;
            }
            return self
                .paso_local(
                    desde,
                    destino,
                    dominios,
                    radio,
                    anclados,
                )
                .unwrap_or(hasta);
        }
        let clave_campo = (dominios, bd.0, bd.1, self.anclas_epoch, radio);
        let en_cache = self.campos_bloque.borrow().contains_key(&clave_campo);
        if en_cache {
            if let Some(paso) =
                self.paso_por_bloques(desde, destino, dominios, radio, anclados_opc)
            {
                return paso;
            }
            // Cacheado pero sin paso (inalcanzable en grueso): la
            // recta puede estar abierta aunque el bloque destino
            // quedo sellado en el grafo grueso.
            if self.recta_pasa_con(desde, destino, dominios, radio, anclados) {
                return hasta;
            }
            return hasta;
        }
        if self.recta_pasa_con(
            desde,
            destino,
            dominios,
            radio,
            anclados,
        ) {
            return hasta;
        }
        self.paso_por_bloques(desde, destino, dominios, radio, anclados_opc)
            .unwrap_or(hasta)
    }

    /// Contadores acumulados de navegación (medición L0/L1/L2):
    /// `(campos_finos_construidos, llamadas_destino_navegable,
    /// llamadas_recta, rectas_que_pasan, campos_gruesos,
    /// campos_locales)`. Diagnóstico puro: no afectan la simulación
    /// ni viajan al save.
    pub fn estadisticas_navegacion(&self) -> (u64, u64, u64, u64, u64, u64) {
        (
            self.stats_campos.get(),
            self.stats_navegable.get(),
            self.stats_recta_llamadas.get(),
            self.stats_recta_pasa.get(),
            self.stats_bloques.get(),
            self.stats_locales.get(),
        )
    }

    /// Valida una orden `MoverA` sin mutar: el protocolo responde el
    /// motivo en vez de aceptar un movimiento que no se ejecuta.
    pub fn puede_mover_a(&self, id: Id, destino: Pos) -> Result<(), &'static str> {
        let entidad = self
            .entidades
            .iter()
            .find(|entidad| entidad.id == id)
            .ok_or("la unidad no existe")?;
        if entidad.vel_max <= 0 {
            return Err("la unidad no es móvil");
        }
        let camino = self.camino_hacia(
            entidad.pos,
            destino,
            entidad.dominios,
            self.radio_efectiva(entidad),
        );
        if camino.is_none() {
            return Err("no hay camino al destino");
        }
        Ok(())
    }

}

/// Distancia punto↔segmento ≤ radio: el círculo toca el segmento.
fn toca_segmento(a: (i64, i64), b: (i64, i64), p: (i64, i64), radio: i64) -> bool {
    distancia_segmento_punto(a, b, p) <= radio
}

/// El círculo (radio, unidades 1024) toca el camino en algún tramo.
pub(super) fn pos_toca_ruta(ruta: &[Pos], pos: Pos, radio: i64) -> bool {
    if ruta.len() == 1 {
        let dx = ruta[0].x as i64 - pos.x as i64;
        let dy = ruta[0].y as i64 - pos.y as i64;
        return dx * dx + dy * dy <= (radio + 512) * (radio + 512);
    }
    for tramo in ruta.windows(2) {
        if toca_segmento(
            (tramo[0].x as i64, tramo[0].y as i64),
            (tramo[1].x as i64, tramo[1].y as i64),
            (pos.x as i64, pos.y as i64),
            radio + 512,
        ) {
            return true;
        }
    }
    false
}

pub(super) fn clamp_velocidad(vel: (i32, i32), vel_max: i32) -> (i32, i32) {
    if vel_max <= 0 {
        return vel;
    }
    let mag = isqrt(vel.0 as i64 * vel.0 as i64 + vel.1 as i64 * vel.1 as i64);
    if mag <= vel_max as i64 {
        return vel;
    }
    (
        (vel.0 as i64 * vel_max as i64 / mag) as i32,
        (vel.1 as i64 * vel_max as i64 / mag) as i32,
    )
}

pub(super) fn aplicar_friccion(vel: (i32, i32), fric: i32) -> (i32, i32) {
    let fric = fric.clamp(0, 1024);
    if fric == 0 {
        return vel;
    }
    let caida = 1024 - fric as i64;
    // Trunción de magnitud (determinista en ambas cajas).
    let eje = |v: i32| {
        let signo = v.signum() as i64;
        let mag = (v.unsigned_abs() as i64) * caida / 1024;
        (signo * mag as i64) as i32
    };
    (eje(vel.0), eje(vel.1))
}

pub(super) fn aplicar_empuje(mundo: &mut Mundo, id: Id, dir: i32, empuje: i32) {
    // El impulso se ACUMULA para la fase de movimiento del tick
    // siguiente (el disparo se resuelve despues): ahi entra como
    // velocidad extra que decae con la friccion — un brinco con
    // inercia, no un desplazamiento seco.
    if empuje == 0 {
        return;
    }
    let (cx, cy) = rumbo::vector(dir);
    let entrada = mundo.empuje_pendiente.entry(id).or_insert((0, 0));
    entrada.0 = sat_i32(entrada.0 as i64 - (cx as i64 * empuje as i64) / 1024);
    entrada.1 = sat_i32(entrada.1 as i64 - (cy as i64 * empuje as i64) / 1024);
}

pub(super) fn cruce_bloqueado(
    terreno: &Terreno,
    dominios: u64,
    fijo: i32,
    desde: i32,
    hasta: i32,
    es_x: bool,
    extens: i32,
) -> Option<i32> {
    if hasta == desde {
        // Un desplazamiento de longitud cero no puede colisionar: la
        // celda que el cuerpo ya ocupa se checó al entrar. Sin esta
        // salida, hasta==desde reportaba la colisión en el origen y
        // teletransportaba el cuerpo hacia atrás (reportado 2026-11-15:
        // avanzar al sur o a la esquina NE movía el cuerpo solo).
        return None;
    }
    let min = desde.min(hasta) as i64;
    let max = desde.max(hasta) as i64;
    let celda_min = min >> 10;
    let celda_max = max >> 10;
    let r = extens as i64;
    let franja_min = (fijo as i64 - r) >> 10;
    // Contacto tangencial exacto (fijo + r cae justo en la frontera de
    // celda) es apoyo, no ocupación: la celda tangencial falseaba el
    // barrido del eje paralelo y congelaba el cuerpo en cada descanso.
    let franja_max = (fijo as i64 + r - 1) >> 10;
    // Distancia del rectángulo de la celda al segmento del centro
    // este tick (eje paralelo en `fijo`, recorrido `min..=max`):
    // una celda de la franja solo bloquea si su caja queda a menos
    // de `r` del segmento. El cuadrado envolvente anterior bloqueaba
    // por celdas que el círculo ni tocaba (esquinas en diagonal) y
    // congelaba cuerpos en corredores de una celda.
    let distancia_celda_segmento = |celda: i64, franja: i64| -> i64 {
        // Ambos ejes: `celda` es la casilla del eje de viaje y
        // `franja` la del eje fijo; invertirlos en vertical comparaba
        // el índice X contra el rango de viaje Y.
        let (eje_celda, eje_franja) = (celda, franja);
        // Caja inclusiva [borde, borde+1024]: el mismo punto cercano
        // que usa el arnés de invariantes (`circulo` en estres); con
        // el último píxel interior el cálculo quedaba 1 unidad blando
        // en el borde exacto y un cuerpo terminaba solapando por 287.
        let (c0, c1) = (eje_celda * 1024, (eje_celda + 1) * 1024);
        let dx = if max < c0 {
            c0 - max
        } else if min > c1 {
            min - c1
        } else {
            0
        };
        let (f0, f1) = (eje_franja * 1024, (eje_franja + 1) * 1024);
        let dy = if (fijo as i64) < f0 {
            f0 - fijo as i64
        } else if (fijo as i64) > f1 {
            fijo as i64 - f1
        } else {
            0
        };
        dx * dx + dy * dy
    };
    let central = (fijo as i64) >> 10;
    let r2 = r * r;
    let (ancho_m, alto_m) = terreno
        .mapa
        .map_or((0, 0), |m| (m.ancho() as i64, m.alto() as i64));
    let pasa_densa = terreno.pasa_densa;
    // Macro en vez de closure: se expande dentro de los bucles de
    // cruce (evita la llamada por celda) y en modo pila consulta la
    // tabla densa con un solo chequeo de límites.
    macro_rules! celula_bloqueada {
        ($celda:expr) => {{
            let celda = $celda;
            let mut bloqueada = false;
            for franja in franja_min..=franja_max {
                let (cx, cy) = if es_x {
                    (celda, franja)
                } else {
                    (franja, celda)
                };
                let pasa = if let Some(tabla) = pasa_densa {
                    cx >= 0
                        && cy >= 0
                        && cx < ancho_m
                        && cy < alto_m
                        && tabla[(cy * ancho_m + cx) as usize]
                } else {
                    terreno.pasa(dominios, cx as i32, cy as i32)
                };
                // La fila/columna central manda como siempre (muro de
                // frente); las laterales deciden por distancia exacta al
                // segmento (el cuadrado envolvente congelaba cuerpos en
                // esquinas que el círculo ni tocaba).
                if !pasa
                    && (franja == central
                        || distancia_celda_segmento(celda, franja) < r2)
                {
                    bloqueada = true;
                    break;
                }
            }
            bloqueada
        }};
    }
    if hasta > desde {
        // Solo las celdas que el cuerpo entra este tick: la de origen
        // ya la ocupa y un cuerpo adentro no está en muro.
        for celda in (celda_min + 1)..=celda_max {
            if celula_bloqueada!(celda) {
                return Some(sat_i32(celda * 1024 - extens as i64));
            }
        }
        // El círculo de destino también pica: la trayectoria puede
        // terminar dentro de la celda sólida adyacente aunque hasta
        // no la alcance (el cuerpo se solapa con el muro por su
        // borde — reportado 2026-11-17: la balsa enterró la proa en
        // la fila 15 sin que el clamp disparara).
        let extra = celda_max + 1;
        let borde = extra * 1024 - extens as i64;
        if borde <= hasta as i64 && celula_bloqueada!(extra) {
            return Some(sat_i32(borde));
        }
    } else {
        // Viajando hacia el norte/poniente: entra por las celdas
        // posteriores al origen, en orden de viaje (hasta la celda de
        // origen exclusive).
        for celda in (celda_min..=celda_max - 1).rev() {
            if celula_bloqueada!(celda) {
                return Some(sat_i32((celda + 1) * 1024 + extens as i64));
            }
        }
        // Mismo punto ciego, sentido contrario: la celda del borde
        // norte del círculo de destino también cuenta.
        let extra = celda_min - 1;
        let borde = celda_min * 1024 + extens as i64;
        if borde >= hasta as i64 && celula_bloqueada!(extra) {
            return Some(sat_i32(borde));
        }
    }
    None
}

/// La celda sólida más cercana al círculo (radio `extens`) alrededor de
/// `pos`, si alguna lo toca. En empate gana la primera en orden de
/// barrido `(y, x)`; `r = 0` nunca toca, como el despawn anterior.
fn celda_solida_bajo_circulo_en(
    mapa: &Mapa,
    pos: &Pos,
    extens: i32,
) -> Option<(i32, i32)> {
    let r = extens as i64;
    let min_x = (pos.x as i64 - r).div_euclid(1024);
    let max_x = (pos.x as i64 + r).div_euclid(1024);
    let min_y = (pos.y as i64 - r).div_euclid(1024);
    let max_y = (pos.y as i64 + r).div_euclid(1024);
    let mut mejor: Option<((i32, i32), i64)> = None;
    for cy in min_y..=max_y {
        for cx in min_x..=max_x {
            if !mapa.es_solida(cx as i32, cy as i32) {
                continue;
            }
            let (cx0, cy0, cx1, cy1) = (cx * 1024, cy * 1024, (cx + 1) * 1024, (cy + 1) * 1024);
            // punto más cercano de la celda al círculo:
            let px = (pos.x as i64).clamp(cx0, cx1 - 1);
            let py = (pos.y as i64).clamp(cy0, cy1 - 1);
            let dx = pos.x as i64 - px;
            let dy = pos.y as i64 - py;
            let d2 = dx * dx + dy * dy;
            if d2 < r * r && mejor.is_none_or(|(_, mejor_d2)| d2 < mejor_d2) {
                mejor = Some(((cx as i32, cy as i32), d2));
            }
        }
    }
    mejor.map(|(celda, _)| celda)
}

#[cfg(test)]
pub(super) fn celda_solida_bajo_circulo(mapa: &Mapa, pos: &Pos, extens: i32) -> Option<(i32, i32)> {
    celda_solida_bajo_circulo_en(mapa, pos, extens)
}

/// La primera celda sólida que toca el círculo del proyectil a lo largo
/// de su paso (`desde` → `hasta`). Sin esto un proyectil rápido
/// atravesaba un muro de una celda entre dos ticks (el disparo
/// directo debe golpear el muro que está en la trayectoria, no el que
/// queda cerca del punto final).
pub(super) fn celda_solida_en_trayecto_en(
    mapa: &Mapa,
    desde: &Pos,
    hasta: &Pos,
    extens: i32,
) -> Option<((i32, i32), u16)> {
    let cima = mapa.estratos().saturating_sub(1) as u16;
    celda_solida_en_trayecto_t_en(mapa, desde, hasta, extens).map(|(celda, _)| (celda, cima))
}

/// Igual, con la fracción del paso [0, 1024] donde el círculo toca
/// la celda: ordena muro contra cuerpo en el mismo tick (un muro
/// delante del cuerpo tapa el tiro aunque ambos caigan en el mismo
/// paso de varias celdas).
pub(super) fn celda_solida_en_trayecto_t_en(
    mapa: &Mapa,
    desde: &Pos,
    hasta: &Pos,
    extens: i32,
) -> Option<((i32, i32), i64)> {
    let dx = hasta.x as i64 - desde.x as i64;
    let dy = hasta.y as i64 - desde.y as i64;
    let distancia = isqrt(dx * dx + dy * dy);
    // Paso <= radio: ninguna celda de 1024 de ancho puede quedar entre
    // dos muestras, y el círculo conserva la cobertura del borde.
    let paso = extens.max(1) as i64;
    let pasos = (distancia / paso + 1).max(1);
    for i in 1..=pasos {
        let muestra = Pos::new(
            sat_i32(desde.x as i64 + dx * i / pasos),
            sat_i32(desde.y as i64 + dy * i / pasos),
        );
        if let Some(celda) = celda_solida_bajo_circulo_en(mapa, &muestra, extens) {
            return Some((celda, i * 1024 / pasos));
        }
    }
    None
}

/// Vecina de `celda` con menor distancia en el campo de flujo:
/// el primer paso cuesta abajo hacia el destino que sembró el campo.
/// Desempate fijo por orden de ejes; `None` si la celda no alcanza el
/// destino (distancia infinita o ya en él).
pub(super) fn paso_por_campo(campo: &[u32], ancho: i32, celda: (i32, i32)) -> Option<(i32, i32)> {
    if ancho <= 0 {
        return None;
    }
    let alto = (campo.len() / ancho as usize) as i32;
    let indice = |x: i32, y: i32| (y as i64 * ancho as i64 + x as i64) as usize;
    let d = *campo.get(indice(celda.0, celda.1))?;
    if d == u32::MAX || d == 0 {
        return None;
    }
    let mut mejor: Option<(u32, (i32, i32))> = None;
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let (nx, ny) = (celda.0 + dx, celda.1 + dy);
        // Sin cota superior el índice envuelve al este (lee la
        // primera celda de la fila siguiente) y aborta al sur.
        if nx < 0 || ny < 0 || nx >= ancho || ny >= alto {
            continue;
        }
        let Some(nd) = campo.get(indice(nx, ny)).copied() else {
            continue;
        };
        if nd < d && mejor.is_none_or(|(bd, _)| nd < bd) {
            mejor = Some((nd, (nx, ny)));
        }
    }
    mejor.map(|(_, celda)| celda)
}

/// Ruta completa desde `desde` hasta `hasta` siguiendo el campo de
/// flujo: el mismo contrato que `camino_hacia` (centros de
/// celda, último waypoint exacto). `None` si no hay descenso.
fn camino_por_campo(campo: &[u32], ancho: i32, desde: (i32, i32), hasta: Pos) -> Option<Vec<Pos>> {
    let meta = hasta.celda();
    if desde == meta {
        return Some(vec![hasta]);
    }
    let mut camino = Vec::new();
    let mut actual = desde;
    while actual != meta {
        let siguiente = paso_por_campo(campo, ancho, actual)?;
        camino.push(Pos::centro_celda(siguiente.0, siguiente.1));
        actual = siguiente;
        if camino.len() > campo.len() {
            return None;
        }
    }
    if let Some(ultimo) = camino.last_mut() {
        *ultimo = hasta;
    }
    Some(camino)
}

/// Acceso a mapas de contenido pequeños (vars/resistencias): evita
/// SipHash cuando hay pocas claves; con más usa el mapa.
#[inline]
pub(super) fn mapa_get_corto<'a, V>(mapa: &'a HashMap<String, V>, clave: &str) -> Option<&'a V> {
    if mapa.len() <= 8 {
        mapa.iter().find(|(k, _)| k.as_str() == clave).map(|(_, v)| v)
    } else {
        mapa.get(clave)
    }
}

#[inline]
pub(super) fn mapa_get_mut_corto<'a, V>(
    mapa: &'a mut HashMap<String, V>,
    clave: &str,
) -> Option<&'a mut V> {
    if mapa.len() <= 8 {
        mapa.iter_mut()
            .find(|(k, _)| k.as_str() == clave)
            .map(|(_, v)| v)
    } else {
        mapa.get_mut(clave)
    }
}

/// Datos calientes del cuerpo para la separación por solape, en un
/// struct compacto (32 B): el bucle de pares lee vecinos al azar y
/// tocar la `Entidad` completa (840 B) por par castigaba la caché.
#[derive(Clone, Copy, Default)]
pub(super) struct CuerpoSep {
    pub x: i32,
    pub y: i32,
    pub vx: i32,
    pub vy: i32,
    pub anclado: bool,
    /// `false` = pasajero dentro de un vehículo (no entra a la malla).
    pub activo: bool,
    pub masa: i32,
    pub radio: i64,
}

/// Aplica el empuje de solape de un par `(i, j)` (i < j) sobre
/// `empuje`; misma aritmética y prioridad de anclados que el bucle
/// previo, extraída para procesar los pares al vuelo sin Vec.
#[inline(always)]
pub(super) fn empujar_solape_sep(
    ci: &CuerpoSep,
    cj: &CuerpoSep,
    empuje_i: &mut (i64, i64),
    empuje_j: &mut (i64, i64),
) {
    let dx = cj.x as i64 - ci.x as i64;
    let dy = cj.y as i64 - ci.y as i64;
    let min_dist = ci.radio + cj.radio;
    // Rechazo por caja antes de multiplicar: la mayoría de pares del
    // cubo ni se acercan en algún eje.
    if dx >= min_dist || dx <= -min_dist || dy >= min_dist || dy <= -min_dist {
        return;
    }
    let dist2 = dx * dx + dy * dy;
    // Atajo sobre distancia al cuadrado: evita isqrt para la mayoría
    // de pares del cubo que no se solapan. Para min_dist <= 3e9,
    // dist >= min_dist ⇔ dist2 >= min_dist² (isqrt monótona); el caso
    // extremo conserva la comparación original.
    if min_dist <= 3_000_000_000 && dist2 >= min_dist * min_dist {
        return;
    }
    let dist = isqrt(dist2);
    if dist >= min_dist {
        return;
    }
    let (dir_x, dir_y, efectiva_dist) = if dist == 0 {
        (1i64, 0i64, 1i64)
    } else {
        (dx, dy, dist)
    };
    let solape = min_dist - efectiva_dist;
    let (parte_i, parte_j) = match (ci.anclado, cj.anclado) {
        (true, true) => (0, 0),
        (true, false) => (0, solape),
        (false, true) => (solape, 0),
        (false, false) => {
            // El solape se reparte en proporcion inversa a la masa: el
            // cuerpo pesado cede menos y el ligero sale despedido; masas
            // iguales conservan el mitad/mitad historico exacto. La
            // división normal cabe en i64; solo el caso extremo de masas
            // enormes cae a i128 para no desbordar.
            let mi = ci.masa.max(1) as i64;
            let mj = cj.masa.max(1) as i64;
            let denom = mi + mj;
            let parte_i = match solape.checked_mul(mj) {
                Some(prod) => prod / denom,
                None => ((solape as i128 * mj as i128) / (mi as i128 + mj as i128)) as i64,
            };
            (parte_i, solape - parte_i)
        }
    };
    // El reparto suma en i64 con wrapping: el resultado no depende
    // del orden de acumulación de los pares.
    empuje_i.0 = empuje_i.0.wrapping_sub(dir_x * parte_i / efectiva_dist);
    empuje_i.1 = empuje_i.1.wrapping_sub(dir_y * parte_i / efectiva_dist);
    empuje_j.0 = empuje_j.0.wrapping_add(dir_x * parte_j / efectiva_dist);
    empuje_j.1 = empuje_j.1.wrapping_add(dir_y * parte_j / efectiva_dist);
}

/// Destino de huida: un punto al otro lado del blanco, a cuatro celdas
/// del cuerpo. El signo del steering, no un verbo de juego.
fn destino_huida(pos: (i32, i32), objetivo: (i32, i32)) -> (i32, i32) {
    let dx = pos.0 as i64 - objetivo.0 as i64;
    let dy = pos.1 as i64 - objetivo.1 as i64;
    let mag = isqrt(dx * dx + dy * dy);
    if mag == 0 {
        return (pos.0.saturating_add(4096), pos.1);
    }
    (
        sat_i32(pos.0 as i64 + dx * 4096 / mag),
        sat_i32(pos.1 as i64 + dy * 4096 / mag),
    )
}

/// Destino que pide la IA sin reacciones ni orden: el fijo por
/// nombre o el lock del `Cercano`. Lo comparten el pre-paso de
/// navegación y el steering, para no resolver dos veces.
pub(super) fn destino_perseguir(
    entidad: &Entidad,
    pos_de: &TablaIds,
    nombres: &HashMap<String, Id>,
    entidades: &[Entidad],
) -> Option<(i32, i32)> {
    let es_sin_blanco = |id: Id| {
        entidades
            .iter()
            .find(|e| e.id == id)
            .is_some_and(|e| e.sin_blanco)
    };
    match &entidad.perseguir {
        Some(Objetivo::Fijo(nombre)) => nombres
            .get(nombre.as_str())
            .copied()
            .filter(|id| !es_sin_blanco(*id))
            .and_then(|id| pos_de.get(&id))
            .copied(),
        Some(Objetivo::Cercano { .. }) => entidad
            .memoria
            .objetivo
            .filter(|id| !es_sin_blanco(*id))
            .and_then(|lock| pos_de.get(&lock))
            .copied(),
        None => None,
    }
}

/// Punto de la banda al que retroceder en `Mantener`: sobre la recta
/// blanco→cuerpo, a `min` unidades del blanco, desplazado por la
/// velocidad del blanco para alcanzar la banda también con blancos en
/// movimiento. El steering frena solo al llegar (la distancia al
/// destino es exactamente lo que falta), así que no sobrepasa ni oscila.
/// Mismo fallback que `destino_huida` si cuerpo y blanco coinciden.
fn destino_retroceso(
    pos: (i32, i32),
    objetivo: (i32, i32),
    vel_objetivo: (i32, i32),
    min: i32,
) -> (i32, i32) {
    let dx = pos.0 as i64 - objetivo.0 as i64;
    let dy = pos.1 as i64 - objetivo.1 as i64;
    let mag = isqrt(dx * dx + dy * dy);
    let min = i64::from(min.max(0));
    let centro = (
        (objetivo.0 as i64).saturating_add(vel_objetivo.0 as i64),
        (objetivo.1 as i64).saturating_add(vel_objetivo.1 as i64),
    );
    if mag == 0 {
        return (sat_i32(centro.0 + min.max(1)), sat_i32(centro.1));
    }
    // Redondeo hacia afuera: con truncación el punto entero puede caer
    // a distancia `min - 1` y el cuerpo perseguiría el borde sin
    // alcanzarlo (micro-ticks de retroceso cada paso).
    let escala = |d: i64| -> i64 {
        let n = d * min;
        let s = n.signum();
        let abs = (n.abs().saturating_add(mag - 1)) / mag;
        s * abs
    };
    (
        sat_i32(centro.0 + escala(dx)),
        sat_i32(centro.1 + escala(dy)),
    )
}

/// Destino que pide la intención vigente y si conviene resolverlo con
/// la navegación A* (`navega`) o con steering directo (`Huir`, retroceso).
pub(super) struct DestinoIntencion {
    pub(super) destino: (i32, i32),
    pub(super) navega: bool,
}

/// Destino que pide la intención vigente. `Mantener` aplica la banda
/// entera de histéresis: acerca solo por encima de `max`, retrocede
/// solo por debajo de `min` con `retrocede`, y se planta dentro.
pub(super) fn destino_intencion(
    entidad: &Entidad,
    pos_de: &TablaIds,
    entidades: &[Entidad],
) -> Option<DestinoIntencion> {
    let pos = (entidad.pos.x, entidad.pos.y);
    let directo = |destino| Some(DestinoIntencion {
        destino,
        navega: false,
    });
    let con_ruta = |destino| Some(DestinoIntencion {
        destino,
        navega: true,
    });
    match entidad.memoria.intencion {
        Intencion::Quieto => None,
        Intencion::Perseguir { de } => {
            posicion_de_ranura(de, entidad, pos_de).and_then(con_ruta)
        }
        Intencion::Huir { de } => {
            posicion_de_ranura(de, entidad, pos_de)
                .and_then(|objetivo| directo(destino_huida(pos, objetivo)))
        }
        Intencion::Volver => entidad
            .memoria
            .casa
            .map(|casa| (casa.x, casa.y))
            .and_then(con_ruta),
        Intencion::Mantener {
            de,
            min,
            max,
            retrocede,
        } => {
            let id = id_de_ranura(de, entidad)?;
            let objetivo = *pos_de.get(&id)?;
            let vel_objetivo = entidades
                .iter()
                .find(|e| e.id == id)
                .map_or((0, 0), |e| e.vel);
            // Distancia evaluada contra la posición que tendrá el blanco
            // al cerrar el tick (posición + velocidad entera): así un
            // blanco que se mueve a ritmo constante no hace saltar la
            // banda por un tick de retraso ni fuerza pulsos.
            let pred = (
                (objetivo.0 as i64).saturating_add(vel_objetivo.0 as i64),
                (objetivo.1 as i64).saturating_add(vel_objetivo.1 as i64),
            );
            let dx = pred.0 - pos.0 as i64;
            let dy = pred.1 - pos.1 as i64;
            let dist = isqrt(dx * dx + dy * dy);
            if dist > max as i64 {
                con_ruta(objetivo)
            } else if dist < min as i64 && retrocede {
                directo(destino_retroceso(pos, objetivo, vel_objetivo, min))
            } else {
                None
            }
        }
    }
}
