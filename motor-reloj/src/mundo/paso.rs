//! Paso principal y agenda de `Mundo` (capa scheduler): `paso_interno` y sus
//! variantes con órdenes de tile/uso, cron, bandas y cuentas de tick. Módulo
//! hijo para aligerar `mundo.rs`; traslado textual sin cambio de comportamiento
//! ni de superficie pública.

use super::*;

/// Descanso de torreta: sin blanco, el cañón gira según `descanso` en
/// el marco del casco. La apertura efectiva es `descanso.apertura` o,
/// si falta, la del arco de fuego —siempre acotada a ésta para no salir
/// jamás del arco de fuego—: completa = giro 360 continuo; parcial =
/// barrido entre sus bordes (centrados en el arco) con pausa opcional
/// en cada extremo. `dir` distinto de 0 marca descanso ya activo: en la
/// entrada el ángulo previo puede venir en marco absoluto (lock/manual/
/// espera de retorno) y nace tal cual; solo en continuación se arrastra
/// el Δ del casco.
fn aplicar_descanso_torreta(
    descanso: DescansoDef,
    arco: Option<(i32, i32)>,
    casco: i32,
    delta_casco: i32,
    rumbo_tiro: i32,
    dir: &mut i8,
    pausa: &mut u32,
) -> i32 {
    let vuelta = rumbo::VUELTA;
    let (centro, apertura_fuego) = match arco {
        Some((centro, apertura)) => (centro, apertura.clamp(0, vuelta)),
        None => (0, vuelta),
    };
    let apertura = descanso
        .apertura
        .map_or(apertura_fuego, |a| a.clamp(0, apertura_fuego));
    let es_completo = apertura >= vuelta;
    let entrada = *dir == 0;
    if es_completo {
        *dir = if descanso.velocidad > 0 { 1 } else { -1 };
        *pausa = 0;
        let base = if entrada {
            rumbo_tiro
        } else {
            rumbo_tiro + delta_casco
        };
        return (base + descanso.velocidad).rem_euclid(vuelta);
    }
    let mitad = (apertura / 2).max(0);
    let base = (casco + centro).rem_euclid(vuelta);
    if mitad <= 0 {
        *dir = 0;
        *pausa = 0;
        return base;
    }
    let rel_hull = if entrada {
        rumbo_tiro.rem_euclid(vuelta)
    } else {
        (rumbo_tiro + delta_casco).rem_euclid(vuelta)
    };
    let d = rumbo::diferencia(base, rel_hull).clamp(-mitad, mitad);
    let vel = descanso.velocidad.abs().min(vuelta);
    if vel <= 0 {
        return (base + d).rem_euclid(vuelta);
    }
    if *dir == 0 {
        let signo = if descanso.velocidad > 0 { 1 } else { -1 };
        *dir = if (signo > 0 && d >= mitad) || (signo < 0 && d <= -mitad) {
            -signo
        } else {
            signo
        };
    }
    if *pausa > 0 {
        *pausa -= 1;
        return (base + d).rem_euclid(vuelta);
    }
    let paso = (*dir as i32) * vel;
    let mut nd = d + paso;
    if nd >= mitad {
        nd = mitad;
        *dir = -1;
        *pausa = descanso.pausa_ticks;
    } else if nd <= -mitad {
        nd = -mitad;
        *dir = 1;
        *pausa = descanso.pausa_ticks;
    }
    (base + nd).rem_euclid(vuelta)
}

/// Rebote de un proyectil en un muro: refleja el eje de aproximación
/// a la celda sólida y conserva 3/4 de la velocidad (determinista en
/// enteros). En una esquina diagonal refleja ambos ejes.
fn velocidad_rebotada(vel: (i32, i32), prev: Pos, celda: (i32, i32)) -> (i32, i32) {
    let (cx, cy) = celda;
    let x0 = cx as i64 * 1024;
    let x1 = x0 + 1024;
    let y0 = cy as i64 * 1024;
    let y1 = y0 + 1024;
    let mut reflejar_x =
        (prev.x as i64 <= x0 && vel.0 > 0) || (prev.x as i64 >= x1 && vel.0 < 0);
    let mut reflejar_y =
        (prev.y as i64 <= y0 && vel.1 > 0) || (prev.y as i64 >= y1 && vel.1 < 0);
    if !reflejar_x && !reflejar_y {
        let centro_x = x0 + 512;
        let centro_y = y0 + 512;
        if (prev.x as i64 - centro_x).abs() >= (prev.y as i64 - centro_y).abs() {
            reflejar_x = true;
        } else {
            reflejar_y = true;
        }
    }
    let vx = if reflejar_x { -vel.0 as i64 } else { vel.0 as i64 };
    let vy = if reflejar_y { -vel.1 as i64 } else { vel.1 as i64 };
    (sat_i32(vx * 3 / 4), sat_i32(vy * 3 / 4))
}

/// Punto de la trayectoria `prev -> fin` en la fracción `t` (0..=1024),
/// donde `t` es la entrada del choque calculada sobre el segmento.
pub(super) fn punto_en_trayecto(prev: (i32, i32), fin: Pos, t: i64) -> Pos {
    let t = t.clamp(0, 1024);
    Pos::new(
        sat_i32(prev.0 as i64 + (fin.x as i64 - prev.0 as i64) * t / 1024),
        sat_i32(prev.1 as i64 + (fin.y as i64 - prev.1 as i64) * t / 1024),
    )
}

/// Centro de detonación de un choque contra muro: el último punto libre
/// antes de la celda sólida, retrocediendo desde la fracción de choque
/// `t` hacia la posición previa si hace falta (con radio 0 la muestra
/// puede caer ya dentro de la celda sólida).
pub(super) fn centro_impacto_muro(mapa: &Mapa, prev: (i32, i32), fin: Pos, t: i64) -> Pos {
    let t = t.clamp(0, 1024);
    for paso in (0..=t).rev() {
        let punto = punto_en_trayecto(prev, fin, paso);
        let (cx, cy) = punto.celda();
        if !mapa.es_solida(cx, cy) {
            return punto;
        }
    }
    Pos::new(prev.0, prev.1)
}

/// Explosión de área pendiente del tick: centro, dueño, bando del
/// dueño, área, canal de daño y política de blanco ya resueltos.
type ExplosionPendiente = (
    Pos,
    Option<Id>,
    Option<String>,
    ImpactoArea,
    Option<String>,
    PoliticaBlanco,
);

impl Mundo {
    /// Un tick: órdenes, steering por def, rozamiento, integración,
    /// colisión por eje contra el mapa, proyectiles y sus colisiones.
    /// Sin E/S, reloj de pared ni flotantes; el RNG determinista del
    /// mundo solo se consume donde el contenido lo pide.
    pub fn paso(&mut self, ordenes: &[Orden]) {
        let _ = self.paso_interno(ordenes);
    }

    /// Arma la explosión de área de un proyectil con el bando/política
    /// capturados al nacer o resueltos por el dueño vivo (mismo contrato
    /// para TTL, `punto_llegada` y `detona_al_impactar`).
    fn explosion_de_proyectil(
        &self,
        proyectil: &Proyectil,
        plantilla: &ProyectilDef,
        area: ImpactoArea,
        centro: Pos,
    ) -> ExplosionPendiente {
        let politica_blanco = area
            .politica_blanco
            .unwrap_or(proyectil.politica_blanco);
        let bando_dueño = proyectil.bando_dueño.clone().or_else(|| {
            proyectil.dueño.and_then(|id| {
                self.indice_por_id(id)
                    .and_then(|idx| self.entidades.get(idx))
                    .and_then(|e| e.bando.clone())
            })
        });
        (
            centro,
            proyectil.dueño,
            bando_dueño,
            area,
            plantilla.canal.clone(),
            politica_blanco,
        )
    }

    /// Avanza un tick con `SetTile` y devuelve el resultado real de la
    /// orden, después de que el cron del tick haya podido ocupar celdas.
    pub fn paso_set_tile(&mut self, x: i32, y: i32, id: u16) -> Result<(), &'static str> {
        self.paso_interno(&[Orden::SetTile {
            x,
            y,
            tile: id,
            entrada: None,
        }])
    }

    /// Avanza un tick con `UsarEnCelda` y devuelve el resultado real del
    /// uso. Como `SetTile`, el cron del tick corre antes: si el
    /// spawn ocupa la celda, el uso falla sin cobrar.
    pub fn paso_usar_en_celda(
        &mut self,
        id: Id,
        item: &str,
        x: i32,
        y: i32,
    ) -> Result<(), &'static str> {
        self.paso_interno(&[Orden::UsarEnCelda {
            id,
            item: item.to_string(),
            x,
            y,
        }])
    }

    /// Igual que `paso_set_tile`, pero sobre una entrada de la pila.
    pub fn paso_set_tile_en(
        &mut self,
        x: i32,
        y: i32,
        entrada: u16,
        id: u16,
    ) -> Result<(), &'static str> {
        self.paso_interno(&[Orden::SetTile {
            x,
            y,
            tile: id,
            entrada: Some(entrada),
        }])
    }

    /// Resuelve los destinatarios vivos de una regla de cron en orden
    /// determinista de entidades: el asiento o todos los cuerpos de una
    /// def/rol (sobrevive a respawn con id nuevo).
    fn destinatarios_cron(&self, destinatario: &DestinatarioCron) -> Vec<Id> {
        match destinatario {
            DestinatarioCron::Asiento => self.asiento.into_iter().collect(),
            DestinatarioCron::Def(def) => self
                .entidades
                .iter()
                .filter(|e| e.def.as_deref() == Some(def.as_str()))
                .map(|e| e.id)
                .collect(),
        }
    }

    /// Aplica el cron del tick actual y devuelve las órdenes de
    /// var para que el paso las procese. Las condiciones se evalúan
    /// contra las vars del inicio del paso; las acciones inmediatas
    /// (daño/cura/celda/spawn) se aplican aquí. Idempotente por tick:
    /// si el driver ya lo aplicó, el paso no lo repite.
    pub(crate) fn aplicar_cron(&mut self) -> Vec<Orden> {
        let tick = self.tick;
        if self.cron_aplicado == Some(tick) {
            return Vec::new();
        }
        self.cron_aplicado = Some(tick);
        // El cron puede mover las vars del ambiente (clima…): la
        // máscara de modificadores globales se reevalúa este tick.
        self.globales_activas.set(None);
        // Se saca el cron del mundo para poder mutar `self` sin
        // clonar todas las entradas (y sus Strings) cada tick; se
        // restaura al terminar.
        let entradas = std::mem::take(&mut self.cron);
        let asiento = self.asiento;
        let mut ordenes = Vec::new();
        for entrada in &entradas {
            let dispara = match entrada.cadencia {
                CadenciaCron::Cada(n) => n != 0 && tick > 0 && tick % n == 0,
                CadenciaCron::Tick(t) => tick == t,
            };
            if !dispara {
                continue;
            }
            if let Some(cuando) = &entrada.cuando
                && !self.cumple_en(cuando, asiento)
            {
                continue;
            }
            for accion in &entrada.acciones {
                match accion {
                    CronAccion::SetVar { var, value } => ordenes.push(Orden::Var {
                        destino: VarDestino::Global,
                        nombre: var.clone(),
                        op: VarOp::Set,
                        valor: *value,
                    }),
                    CronAccion::AddVar { var, value } => ordenes.push(Orden::Var {
                        destino: VarDestino::Global,
                        nombre: var.clone(),
                        op: VarOp::Add,
                        valor: *value,
                    }),
                    CronAccion::SetVarEntidad { var, value } => {
                        for id in self.destinatarios_cron(&entrada.destinatario) {
                            ordenes.push(Orden::Var {
                                destino: VarDestino::Entidad(id),
                                nombre: var.clone(),
                                op: VarOp::Set,
                                valor: *value,
                            });
                        }
                    }
                    CronAccion::AddVarAsiento { var, value } => {
                        for id in self.destinatarios_cron(&entrada.destinatario) {
                            ordenes.push(Orden::Var {
                                destino: VarDestino::Entidad(id),
                                nombre: var.clone(),
                                op: VarOp::Add,
                                valor: *value,
                            });
                        }
                    }
                    CronAccion::Dano { cantidad, canal } => {
                        for id in self.destinatarios_cron(&entrada.destinatario) {
                            self.daniar_por(id, *cantidad as i32, None, canal.as_deref());
                        }
                    }
                    CronAccion::Curar { cantidad } => {
                        for id in self.destinatarios_cron(&entrada.destinatario) {
                            self.curar(id, *cantidad as i32);
                        }
                    }
                    CronAccion::Celda(accion) => {
                        self.aplicar_celda(accion);
                    }
                    CronAccion::Area(area) => {
                        for id in self.destinatarios_cron(&entrada.destinatario) {
                            self.aplicar_area_desde(id, area);
                        }
                    }
                    CronAccion::Engendrar { def, pos } => {
                        if let Some(id) = self.engendrar_por_def(def, *pos) {
                            self.emitir_hecho(Hecho::Aparicion { id });
                        }
                    }
                    CronAccion::Noticia { tipo, valor } => {
                        self.encolar_noticia_dato(tipo, 0, *valor);
                    }
                }
            }
        }
        self.cron = entradas;
        ordenes
    }

    fn paso_interno(&mut self, ordenes: &[Orden]) -> Result<(), &'static str> {
        self.paso_interno_con(ordenes)
    }

    fn paso_interno_con(&mut self, ordenes: &[Orden]) -> Result<(), &'static str> {
        // Presupuesto de construcciones de navegacion de este paso
        // (unidades de trabajo deterministas, escala L2): lo que no
        // entre este tick insiste contra el destino y reintenta.
        self.stats_presupuesto.set(0);
        // Histéresis de retención del objetivo: ticks seguidos sin LOS
        // (pero dentro del radio) que el lock tolera antes de soltarse.
        // Es el DEFAULT cuando el def no declara memoria (Percepcion o
        // Cercano): ~1 s a 20 Hz, holgado sobre el parpadeo de borde
        // (adquirir y soltar cada 2 ticks en el caso que lo motivó: un
        // lobo tras un muro oscilando perseguir↔volver sin avanzar
        // nunca) y corto para que «desistir» se sienta inmediato al
        // perder a la presa de verdad. Por especie se declara en el def.
        const TICKS_SIN_VER_PARA_SOLTAR: u32 = 20;
        let mut scratch = std::mem::take(&mut self.scratch_tick);
        let mut resultado_set_tile = None;
        let mut resultado_uso = None;
        // La intención de enfocar es del tick: sin la orden de este
        // paso, ningún cuerpo queda enfocando.
        for entidad in &mut self.entidades {
            entidad.enfocando = false;
            for torreta in &mut entidad.torretas {
                torreta.cargando = false;
            }
        }
        // 0) Cron del manifiesto: se aplica al inicio de cada
        //    paso. Si el driver ya lo aplicó para este tick, el
        //    marcador evita duplicarlo; sus órdenes de var entran antes
        //    que las del paso.
        let cron_ordenes = self.aplicar_cron();
        self.cuenta_regresiva_entidades();
        self.latir_efectos();
        self.latir_campos();
        // FSM v1: transiciones automáticas al inicio del paso
        // (timer/dominio); las de evento llegan con las órdenes.
        self.evaluar_fsm();
        self.generar_pasivo();

        // Aceleradores de este tick: solo cuerpos `avanza` los toman y
        // solo vale el tick en que se mandaron (transitorio).
        let mut aceleradores: HashMap<Id, i32> = HashMap::new();
        // Fuego indexado pendiente: se resuelve tras el giro (6c-2).
        let mut pendientes: Vec<(
            Id,
            String,
            usize,
            Option<Id>,
            Option<(i32, i32)>,
            i32,
            Option<String>,
            Option<Pos>,
        )> = Vec::new();
        let mut cargas_disparadas: Vec<(Id, usize)> = Vec::new();
        // Cadencia del instantáneo manual: sin esto el golpe manual no
        // cobraba cooldown y la cadencia declarada no frenaba nada
        // entre órdenes.
        let mut recargas_manuales: Vec<(Id, usize, u32)> = Vec::new();
        // Golpes instantáneos pendientes: se aplican tras la IA,
        // con su área opcional.
        let mut disparos_tick: Vec<Id> = Vec::new();
        let mut golpes: Vec<(
            Id,
            Id,
            i32,
            Option<String>,
            Option<(ImpactoArea, CentroArea)>,
            Vec<EfectoDef>,
            Option<String>,
            i32,
        )> = Vec::new();
        for orden in cron_ordenes.iter().chain(ordenes.iter()) {
            let dirigido = matches!(&orden, Orden::DisparoDirigido { .. });
            match orden {
                Orden::Velocidad { id, vel } => {
                    let vel_max_efectiva = self
                        .entidades
                        .iter()
                        .find(|entidad| entidad.id == *id)
                        .map(|entidad| self.estadisticas_efectivas(entidad).vel_max);
                    if let Some(entidad) = self.entidad_mut(*id) {
                        let vel_max = vel_max_efectiva.unwrap_or(entidad.vel_max);
                        entidad.vel = clamp_velocidad(*vel, vel_max);
                        // La velocidad manual cancela el camino autónomo:
                        // soltar el cuerpo (`vel 0 0`) detiene un `MoverA`
                        // o una recolección pendientes.
                        entidad.camino.clear();
                        entidad.camino_indice = 0;
                        entidad.embarcando = None;
                        entidad.embarque_limite = 0;
                        // Conducción manual por velocidad: el facing
                        // vuelve a seguir al movimiento (libera un
                        // `Rumbo` manual previo).
                        if entidad.giro.is_some() {
                            entidad.rumbo_manual = false;
                        }
                        // Un cuerpo `avanza` orientado que se mueve por
                        // Velocidad (twin-stick sobre un caza) gira hacia
                        // donde lo mueven: sin esto su rumbo deseado
                        // queda en el inicial y el piso de `vel_min`
                        // lo empuja siempre hacia ahí al soltar la tecla.
                        if entidad.avanza
                            && entidad.giro.is_some()
                            && *vel != (0, 0)
                        {
                            entidad.rumbo_deseado =
                                rumbo::angulo(vel.0 as i64, vel.1 as i64);
                        }
                    }
                }
                Orden::Rumbo { id, angulo } => {
                    // Facing persistente (como Velocidad fija la vel):
                    // el deseado viaja en la entidad y el steering gira
                    // a cadencia. Sin orientación, no hay nada que
                    // apuntar: orden ignorada.
                    if let Some(entidad) = self.entidad_mut(*id)
                        && entidad.giro.is_some()
                    {
                        entidad.rumbo_deseado = angulo.rem_euclid(rumbo::VUELTA);
                        entidad.rumbo_manual = true;
                    }
                }
                Orden::GirarTorreta {
                    id,
                    torreta,
                    angulo,
                    vigencia,
                } => {
                    // Apuntado manual de un punto: manda sobre el lock
                    // y el retorno mientras dure la vigencia; índice o
                    // cuerpo inválido = orden ignorada.
                    if let Some(entidad) = self.entidad_mut(*id)
                        && let Some(punto) = entidad.torretas.get_mut(*torreta)
                    {
                        punto.manual_rumbo = Some(angulo.rem_euclid(rumbo::VUELTA));
                        punto.manual_ticks = (*vigencia).max(1);
                        punto.ticks_sin_lock = 0;
                    }
                }
                Orden::FijarBlanco { id, objetivo } => {
                    // Designación manual del actor: no dispara
                    // ni valida geometría aquí (cada torreta lo valida
                    // por tick); exige que el id exista y no sea el
                    // propio cuerpo. `None` la suelta.
                    let objetivo_valido = objetivo.is_none_or(|oid| {
                        oid != *id
                            && self
                                .entidades
                                .iter()
                                .any(|e| e.id == oid && !e.sin_blanco)
                    });
                    if objetivo_valido
                        && let Some(entidad) = self.entidad_mut(*id)
                    {
                        entidad.designacion = *objetivo;
                        match objetivo {
                            Some(_) => {
                                for punto in &mut entidad.torretas {
                                    punto.manual_rumbo = None;
                                    punto.manual_ticks = 0;
                                    punto.ticks_sin_lock = 0;
                                }
                            }
                            None => {
                                for punto in &mut entidad.torretas {
                                    punto.lock = None;
                                }
                            }
                        }
                    }
                }
                Orden::Embarcar {
                    id,
                    vehiculo,
                    vigencia,
                } => {
                    // Persecución de embarque: valida lo estructural
                    // ya (ambos libres, sin anidar, mismo bando, cabe
                    // hoy); radio y volumen se revalidan al abordar.
                    let valida = {
                        let unidad = self
                            .indice_por_id(*id)
                            .and_then(|idx| self.entidades.get(idx));
                        let veh = self
                            .indice_por_id(*vehiculo)
                            .and_then(|idx| self.entidades.get(idx));
                        match (unidad, veh) {
                            (Some(u), Some(v)) => {
                                *id != *vehiculo
                                    && matches!(u.ubicacion, Ubicacion::Libre)
                                    && matches!(v.ubicacion, Ubicacion::Libre)
                                    && v.capacidad_volumen > 0
                                    && u.capacidad_volumen == 0
                                    && u.pasajeros.is_empty()
                                    && self.mismo_equipo_transporte(u.bando.as_deref(), v.bando.as_deref())
                                    && self.volumen_ocupada(*vehiculo) + u.volumen as i64
                                        <= v.capacidad_volumen as i64
                            }
                            _ => false,
                        }
                    };
                    let limite = if *vigencia > 0 {
                        self.tick + *vigencia as u64
                    } else {
                        0
                    };
                    if valida
                        && let Some(u) = self.entidad_mut(*id)
                    {
                        u.embarcando = Some(*vehiculo);
                        u.embarque_limite = limite;
                        u.embarque_ultima_dist2 = i64::MAX;
                        u.embarque_sin_progreso = 0;
                        u.camino.clear();
                        u.camino_indice = 0;
                    }
                }
                Orden::Desembarcar { vehiculo, pasajero } => {
                    self.desembarcar(*vehiculo, *pasajero);
                }
                Orden::Avance { id, nivel } => {
                    if let Some(entidad) = self.entidad_mut(*id)
                        && entidad.avanza
                    {
                        aceleradores.insert(entidad.id, *nivel);
                    }
                }
                Orden::Enfocar { id, activo } => {
                    if let Some(entidad) = self.entidad_mut(*id) {
                        entidad.enfocando = *activo && entidad.enfocar.is_some();
                    }
                }
                Orden::Cargar {
                    id,
                    torreta,
                    activo,
                } => {
                    if let Some(entidad) = self.entidad_mut(*id)
                        && let Some(punto) = entidad.torretas.get_mut(*torreta)
                        && let Some(carga) = punto.ataque.as_ref().and_then(|a| a.carga.as_ref())
                    {
                        punto.cargando = *activo;
                        if *activo {
                            let ticks = carga.ticks_lleno.max(1) as i64;
                            let paso = (1024 + ticks - 1) / ticks;
                            punto.carga = (punto.carga as i64 + paso).min(1024) as i32;
                        }
                    }
                }
                Orden::Situar { id, pos } => {
                    let era_anclado = self.entidad_mut(*id).map(|entidad| {
                        entidad.pos = *pos;
                        entidad.anclado
                    });
                    if era_anclado == Some(true) {
                        self.invalidar_anclados();
                    }
                }
                Orden::Transicion { id, a } => {
                    // Morph único: el cliente nombra el
                    // destino; solo aplica si la def vigente declara
                    // una arista `Evento` hacia él.
                    let valida = self
                        .entidades
                        .iter()
                        .find(|entidad| entidad.id == *id)
                        .and_then(|entidad| entidad.def.clone())
                        .and_then(|def_actual| {
                            self.spawn_defs.get(&def_actual).and_then(|cuerpo| {
                                cuerpo.fsm.as_ref().map(|spec| {
                                    spec.transiciones
                                        .iter()
                                        .any(|t| t.a == *a && t.cuando == CuandoFsm::Evento)
                                })
                            })
                        })
                        .unwrap_or(false);
                    if valida {
                        self.transformar_en_sitio(*id, a);
                    }
                }
                Orden::MoverA { id, destino } => {
                    let Some((idx, origen, dominios, radio_cuerpo)) = self
                        .entidades
                        .iter()
                        .enumerate()
                        .find(|(_, entidad)| entidad.id == *id)
                        .map(|(i, entidad)| {
                            (
                                i,
                                entidad.pos,
                                entidad.dominios,
                                self.radio_efectiva(entidad),
                            )
                        })
                    else {
                        continue;
                    };
                    let Some(camino) = self.camino_hacia(origen, *destino, dominios, radio_cuerpo)
                    else {
                        continue;
                    };
                    // Sin poblar el campo fino por orden: en mapas
                    // grandes eso pagaba un BFS completo por destino
                    // distinto (medido en L6: 32 ordenes = 32 campos =
                    // segundos en un tick). La ruta gruesa de
                    // `camino_hacia` ya comparte por bloque destino.
                    let entidad = &mut self.entidades[idx];
                    entidad.camino = camino;
                    entidad.camino_indice = 0;
                    entidad.embarcando = None;
                    entidad.embarque_limite = 0;
                }
                Orden::Disparo {
                    id,
                    def,
                    rumbo,
                    torreta,
                }
                | Orden::DisparoDirigido {
                    id,
                    def,
                    rumbo,
                    torreta,
                } => {
                    if let Some(origen) = self
                        .indice_por_id(*id)
                        .and_then(|idx| self.entidades.get(idx))
                    {
                        // Suspendido dentro de un vehículo no dispara.
                        if matches!(origen.ubicacion, Ubicacion::DentroDe(_)) {
                            continue;
                        }
                        if *torreta < origen.torretas.len() {
                            if let Some(ataque) = origen.torretas[*torreta].ataque_efectivo()
                                && origen.torretas[*torreta].carga < ataque.carga_minima()
                            {
                                continue;
                            }
                            // La guarda se cobra aquí igual que en el
                            // catálogo y la proyección: sin esto, lo
                            // publicado como inactivo disparaba por orden.
                            if origen.torretas[*torreta]
                                .cuando
                                .as_ref()
                                .is_some_and(|cuando| !self.cumple_en(cuando, Some(*id)))
                            {
                                continue;
                            }
                            if let Some(ataque) = origen.torretas[*torreta].ataque_efectivo()
                                && !puede_pagar_ataque(origen, &ataque)
                            {
                                continue;
                            }
                            // Cadencia manual como la automatica: el
                            // cooldown se cobra al ejecutar el pendiente
                            // (abajo) y aqui se exige libre. El segundo
                            // pendiente de la misma torreta en el tick
                            // tampoco sale: la orden llego antes del cobro.
                            if origen.torretas[*torreta].cooldown > 0
                                || pendientes
                                    .iter()
                                    .any(|(d, _, i, ..)| *d == *id && *i == *torreta)
                            {
                                continue;
                            }
                            // Fuego indexado: se ejecuta DESPUÉS del giro
                            // (el cañón apunta donde apunta este tick) y
                            // antes de mover proyectiles (la bala vuela
                            // este mismo tick). Con designación del actor
                            // el `Disparo` histórico apunta al blanco
                            // designado y se ignora si esta torreta no lo
                            // puede usar; `DisparoDirigido` siempre sale
                            // por su rumbo (la designación solo alimenta
                            // el guiado). Sin designación, la orden
                            // manual hereda la presa vigente del punto.
                            let designacion = origen.designacion;
                            let desig_angulo = designacion.and_then(|desig| {
                                self.elegibilidad_designada(*id, *torreta, desig).ok()
                            });
                            // `DisparoDirigido` sale SIEMPRE por su rumbo:
                            // la designación persistente no bloquea ni pisa
                            // el nacimiento (solo alimenta el guiado). El
                            // `Disparo` histórico conserva el gate.
                            if !dirigido && designacion.is_some() && desig_angulo.is_none() {
                                continue;
                            }
                            let target = designacion.or(origen.torretas[*torreta].lock);
                            // Instantáneo manual por orden: sin
                            // plantilla que resolver en `pendientes`
                            // y sin lock que heredar si el actor es
                            // externo (el bot nunca lo adquiere: la
                            // adquisición vive en la rama automática).
                            // Manda el rumbo de la orden: raycast desde
                            // el nacimiento del cañón hasta el alcance;
                            // el golpe cae en el primer cuerpo con el
                            // trayecto libre de sólidos — el análogo
                            // instantáneo de la bala dirigida, que
                            // resuelve por vuelo. El disparo cuenta
                            // (calor) aunque el rayo no pegue en nadie.
                            if let Some(ataque) = origen.torretas[*torreta].ataque_efectivo()
                                && ataque.tipo == TipoAtaque::Instantaneo
                            {
                                let dir = if dirigido {
                                    rumbo::angulo(rumbo.0 as i64, rumbo.1 as i64)
                                } else {
                                    desig_angulo.unwrap_or_else(|| {
                                        rumbo::angulo(rumbo.0 as i64, rumbo.1 as i64)
                                    })
                                };
                                let punto = &origen.torretas[*torreta];
                                let nac = nacimiento_punto(
                                    origen.pos.x as i64,
                                    origen.pos.y as i64,
                                    origen.rumbo,
                                    dir,
                                    punto.offset,
                                    punto.canon,
                                );
                                let (vx, vy) = rumbo::vector(dir);
                                let alcance = ataque.alcance as i64;
                                let fin = Pos::new(
                                    sat_i32(nac.x as i64 + vx as i64 * alcance / 1024),
                                    sat_i32(nac.y as i64 + vy as i64 * alcance / 1024),
                                );
                                let mut candidatos: Vec<(i64, Id)> = Vec::new();
                                for e in self.entidades.iter() {
                                    if e.id == *id
                                        || matches!(e.ubicacion, Ubicacion::DentroDe(_))
                                        || e.sin_blanco
                                    {
                                        continue;
                                    }
                                    if !self.admite_bando_ataque(
                                        ataque.politica_blanco,
                                        origen.bando.as_deref(),
                                        e.bando.as_deref(),
                                    ) || !admite_dominio_ataque(
                                        ataque.dominios_ataque,
                                        e.dominios,
                                    ) {
                                        continue;
                                    }
                                    let dist_seg = distancia_segmento_punto(
                                        (nac.x as i64, nac.y as i64),
                                        (fin.x as i64, fin.y as i64),
                                        (e.pos.x as i64, e.pos.y as i64),
                                    );
                                    if dist_seg <= self.radio_efectiva(e) as i64 {
                                        let d2 = (e.pos.x as i64 - nac.x as i64).pow(2)
                                            + (e.pos.y as i64 - nac.y as i64).pow(2);
                                        candidatos.push((d2, e.id));
                                    }
                                }
                                candidatos.sort();
                                let mut golpe_objetivo = None;
                                // `sin_los` explícito (solo con `engendra`):
                                // el blanco del lock/designación vale sin
                                // rayo; siguen mandando alcance, bando,
                                // dominio, `sin_blanco` y cuerpo libre.
                                if ataque.sin_los_efectivo()
                                    && let Some(tid) = target
                                    && let Some(blanco) =
                                        self.entidades.iter().find(|e| e.id == tid)
                                    && !blanco.sin_blanco
                                    && !matches!(blanco.ubicacion, Ubicacion::DentroDe(_))
                                    && self.admite_bando_ataque(
                                        ataque.politica_blanco,
                                        origen.bando.as_deref(),
                                        blanco.bando.as_deref(),
                                    )
                                    && admite_dominio_ataque(
                                        ataque.dominios_ataque,
                                        blanco.dominios,
                                    )
                                {
                                    let dx = blanco.pos.x as i64 - nac.x as i64;
                                    let dy = blanco.pos.y as i64 - nac.y as i64;
                                    if isqrt(dx * dx + dy * dy) <= ataque.alcance as i64 {
                                        golpe_objetivo = Some(tid);
                                    }
                                }
                                for (_, objetivo) in candidatos {
                                    if golpe_objetivo.is_some() {
                                        break;
                                    }
                                    let libre = match self.mapa.as_ref() {
                                        Some(mapa) => {
                                            let ent = self
                                                .entidades
                                                .iter()
                                                .find(|e| e.id == objetivo)
                                                .expect("candidato vivo");
                                            celda_solida_en_trayecto_en(
                                                mapa, &nac, &ent.pos, 256,
                                            )
                                            .is_none()
                                        }
                                        None => true,
                                    };
                                    if libre {
                                        golpe_objetivo = Some(objetivo);
                                        break;
                                    }
                                }
                                if let Some(objetivo) = golpe_objetivo {
                                    let danio = ataque.danio_con_carga(
                                        origen.torretas[*torreta].carga,
                                        ataque.danio,
                                    );
                                    let area = ataque.area.clone().map(|mut area| {
                                        if area.dominios_ataque.is_none() {
                                            area.dominios_ataque = ataque.dominios_ataque.clone();
                                        }
                                        if area.politica_blanco.is_none() {
                                            area.politica_blanco =
                                                Some(ataque.politica_blanco);
                                        }
                                        (area, ataque.centro.unwrap_or_default())
                                    });
                                    golpes.push((
                                        *id,
                                        objetivo,
                                        danio,
                                        ataque.canal.clone(),
                                        area,
                                        ataque.efectos.clone(),
                                        ataque.engendra.clone(),
                                        ataque.empuje_blanco,
                                    ));
                                }
                                if let Some(tirador) =
                                    self.entidades.iter_mut().find(|e| &e.id == id)
                                {
                                    cobrar_ataque(tirador, &ataque);
                                    // Reserva la cadencia ya mismo para que
                                    // una segunda orden manual o la torreta
                                    // automática no resuelvan otro golpe en
                                    // este mismo tick. El cierre del paso la
                                    // normaliza a `cadencia - 1`.
                                    if let Some(punto) = tirador.torretas.get_mut(*torreta) {
                                        punto.cooldown = ataque.cadencia.max(1);
                                    }
                                }
                                disparos_tick.push(*id);
                                cargas_disparadas.push((*id, *torreta));
                                recargas_manuales.push((*id, *torreta, ataque.cadencia));
                                continue;
                            }
                            let danio = origen.torretas[*torreta]
                                .ataque_efectivo()
                                .map(|ataque| {
                                    let base = ataque
                                        .proyectil
                                        .as_ref()
                                        .and_then(|id| {
                                            self.plantillas_proy.iter().find(|p| &p.id == id)
                                        })
                                        .map(|p| p.danio)
                                        .unwrap_or(0);
                                    ataque.danio_con_carga(origen.torretas[*torreta].carga, base)
                                })
                                .unwrap_or_else(|| {
                                    self.plantillas_proy
                                        .iter()
                                        .find(|p| p.id == *def)
                                        .map(|p| p.danio)
                                        .unwrap_or(0)
                                });
                            // La plantilla nace del ataque de la torreta,
                            // no del `def` libre de la orden: un par
                            // torreta/def incoherente disparaba la
                            // plantilla pesada con el costo/cadencia de
                            // la torreta ligera (metralleta sin cobro).
                            let def_efectiva = origen.torretas[*torreta]
                                .ataque_efectivo()
                                .and_then(|a| a.proyectil)
                                .unwrap_or_else(|| def.clone());
                            let tipo = self
                                .plantillas_proy
                                .iter()
                                .find(|p| &p.id == &def_efectiva)
                                .and_then(|p| p.canal.clone());
                            let rumbo_pend = dirigido.then_some(*rumbo);
                            let blanco_pend = designacion.and_then(|desig| {
                                self.entidades
                                    .iter()
                                    .find(|e| e.id == desig)
                                    .map(|e| Pos::new(e.pos.x, e.pos.y))
                            });
                            pendientes.push((
                                *id,
                                def_efectiva,
                                *torreta,
                                target,
                                rumbo_pend,
                                danio,
                                tipo,
                                blanco_pend,
                            ));
                        } else if origen.torretas.is_empty()
                            && let Some(plantilla) =
                                self.plantillas_proy.iter().find(|p| p.id == *def)
                        {
                            // Camino 6a: cuerpo sin puntos, dispara del
                            // centro con el rumbo vectorial dado.
                            let rumbo = *rumbo;
                            let (rx, ry) = (rumbo.0 as i64, rumbo.1 as i64);
                            let mag = isqrt(rx * rx + ry * ry);
                            let vel = if mag == 0 {
                                (0, 0)
                            } else {
                                // Cono angular: solo tiro
                                // directo; con punto queda inerte. El
                                // giro se sortea antes que la magnitud,
                                // igual que en el camino de torreta.
                                let dir_tiro = giro_disperso(
                                    &mut self.rng,
                                    rumbo::angulo(rx, ry),
                                    if plantilla.punto_llegada {
                                        0
                                    } else {
                                        plantilla.dispersion_angulo
                                    },
                                    escala_para(origen, &plantilla),
                                );
                                let ini = plantilla.vel_inicial.unwrap_or(plantilla.vel);
                                let ini = magnitud_dispersa(
                                    &mut self.rng,
                                    ini,
                                    plantilla.dispersion_vel,
                                ) as i64;
                                let ini = magnitud_con_herencia(
                                    dir_tiro,
                                    ini,
                                    plantilla.hereda_velocidad,
                                    origen.vel,
                                );
                                let ini = if ini == 0 && plantilla.acel > 0 {
                                    plantilla.acel.min(plantilla.vel) as i64
                                } else {
                                    ini
                                };
                                if plantilla.dispersion_angulo > 0 && !plantilla.punto_llegada {
                                    let (cx, cy) = rumbo::vector(dir_tiro);
                                    (
                                        ((cx as i64 * ini) / 1024) as i32,
                                        ((cy as i64 * ini) / 1024) as i32,
                                    )
                                } else {
                                    (
                                        ((rx * ini) / mag) as i32,
                                        ((ry * ini) / mag) as i32,
                                    )
                                }
                            };
                            let destino = if plantilla.punto_llegada && mag > 0 {
                                let dir = rumbo::angulo(rx, ry);
                                let alcance = plantilla.vel as i64 * plantilla.ttl as i64;
                                let crudo = punto_a_rumbo(origen.pos, dir, alcance);
                                Some(desplazar_disperso(
                                    &mut self.rng,
                                    crudo,
                                    plantilla.dispersion,
                                    escala_para(origen, &plantilla),
                                ))
                            } else {
                                None
                            };
                            self.proyectiles.push(Proyectil {
                                def_id: def.clone(),
                                pos: origen.pos,
                                origen: Some(origen.pos),
                                vel,
                                danio: plantilla.danio,
                                canal: plantilla.canal.clone(),
                                ttl: plantilla.ttl,
                                radio: plantilla.radio,
                                dueño: Some(*id),
                                bando_dueño: origen.bando.clone(),
                                target: None,
                                dominios_ataque: None,
                                politica_blanco: PoliticaBlanco::Hostiles,
                                efectos: plantilla.efectos.clone(),
                                destino,
                                rebotes_restantes: plantilla.rebotes,
                                empuje_blanco: plantilla.empuje_blanco,
                                detona_al_impactar: plantilla
                                    .al_expirar
                                    .as_ref()
                                    .is_some_and(|area| area.detona_al_impactar),
                            });
                            self.emitir_hecho(Hecho::Disparo { tirador: *id });
                        }
                    }
                }
                Orden::Var {
                    destino,
                    nombre,
                    op,
                    valor,
                } => {
                    // Recorte de la pizarra: clipa a los
                    // min/max declarados; nombre no declarado = orden
                    // ignorada (nada de estado inventado por el mundo).
                    match destino {
                        VarDestino::Global => {
                            self.fijar_var_global(nombre, *op, *valor);
                        }
                        VarDestino::Entidad(id) => {
                            let disparo = self.entidad_mut(*id).and_then(|entidad| {
                                aplicar_var_entidad(entidad, nombre, *op, *valor)
                            });
                            if let Some(destino) = disparo {
                                self.aplicar_al_cero_entidad_id(*id, destino, nombre);
                            }
                        }
                        VarDestino::Bando(bando) => self.fijar_stock(bando, nombre, *op, *valor),
                        VarDestino::Casilla { x, y, entrada } => match entrada {
                            Some(entrada) => {
                                self.fijar_var_casilla_en(*x, *y, *entrada, nombre, *op, *valor);
                            }
                            None => {
                                self.fijar_var_casilla(*x, *y, nombre, *op, *valor);
                            }
                        },
                    }
                }
                Orden::UsarEnCelda { id, item, x, y } => {
                    resultado_uso = Some(self.usar_en_celda(*id, item, *x, *y));
                }
                Orden::SetTile {
                    x,
                    y,
                    tile,
                    entrada,
                } => {
                    resultado_set_tile = Some(match entrada {
                        Some(entrada) => self.set_tile_en(*x, *y, *entrada, *tile),
                        None => self.set_tile(*x, *y, *tile),
                    });
                }
                Orden::TransferirItem {
                    desde,
                    desde_contenedor,
                    hacia,
                    hacia_contenedor,
                    item,
                    cantidad,
                } => {
                    self.transferir_item(
                        *desde,
                        desde_contenedor,
                        *hacia,
                        hacia_contenedor,
                        item,
                        *cantidad,
                    );
                }
                Orden::TomarDrop { actor, x, y, item } => {
                    self.tomar_drop(*actor, *x, *y, item);
                }
                Orden::DarItem {
                    id,
                    contenedor,
                    item,
                    cantidad,
                } => {
                    self.dar_item(*id, contenedor, item, *cantidad);
                }
                Orden::QuitarItem {
                    id,
                    contenedor,
                    item,
                    cantidad,
                } => {
                    self.quitar_item(*id, contenedor, item, *cantidad);
                }
                Orden::SoltarDrop {
                    x,
                    y,
                    item,
                    cantidad,
                } => {
                    self.soltar_drop(*x, *y, item, *cantidad);
                }
                Orden::UsarItem { id, item } => {
                    self.usar_item(*id, item);
                }
                Orden::Curar { id, cantidad } => {
                    self.curar(*id, *cantidad);
                }
                Orden::Danar { id, cantidad } => {
                    self.daniar_por_orden(*id, *cantidad);
                }
                Orden::Despawn { id } => {
                    self.despawn_entidad(*id);
                }
                Orden::Engendrar { def, pos, bando } => {
                    // Lo construido por el jugador no puede nacer sobre el
                    // camino: el juego decide qué es ganar, no
                    // el motor — pero el camino es datos y la orden no lo
                    // pisa. El spawn del cron SÍ nace sobre él (el portal).
                    if self
                        .spawn_defs
                        .get(def)
                        .is_some_and(|cuerpo| pos_toca_ruta(&self.ruta, *pos, cuerpo.radio as i64))
                    {
                        continue;
                    }
                    let engendrado = self.engendrar_por_def(def, *pos);
                    if let Some(id) = engendrado {
                        if let Some(bando) = bando
                            && let Some(entidad) = self.entidades.iter_mut().find(|e| e.id == id)
                        {
                            entidad.bando = Some(bando.clone());
                        }
                        self.emitir_hecho(Hecho::Aparicion { id });
                    }
                }
            }
        }

        // Snapshot mínimo coherente del tick para selector y steering
        // (nombres → pos/id; id → pos/índice). Se construye antes de la
        // fase de escritura; el mundo no muta mientras lo leemos.
        // Llaves propias (no `&str` hacia `self.nombres`): el
        // pre-paso de navegación muta el mundo y no puede
        // convivir con un préstamo vivo del mapa de nombres.
        scratch.tabla_ids.reiniciar(&self.entidades);
        for (i, e) in self.entidades.iter().enumerate() {
            if matches!(e.ubicacion, Ubicacion::Libre) {
                scratch.tabla_ids.insertar(e.id, (e.pos.x, e.pos.y), i);
            }
        }
        let pos_de = &scratch.tabla_ids;
        // Cubos del tick: los locks con radio barren solo
        // su vecindario; sin radio el barrido sigue completo.
        scratch
            .claves
            .reiniciar(&self.entidades, Some(&self.nombres), &self.equipos);
        let claves = &scratch.claves;
        let cubos = CubosTick::nuevo_por_bando(&self.entidades, claves, &mut scratch.cubos_pool);
        let mut plantillas_idx: FastMap<String, usize> =
            FastMap::with_capacity_and_hasher(self.plantillas_proy.len(), Default::default());
        for (i, p) in self.plantillas_proy.iter().enumerate() {
            plantillas_idx.entry(p.id.clone()).or_insert(i);
        }
        // Locks del steering `cercano`: se retienen mientras la presa
        // exista; si desaparece, re-eligen. El steering no tiene
        // alcance — la presa no se suelta por distancia, solo por
        // muerte. Sin reparto de caza (eso es de los puntos).
        for i in 0..self.entidades.len() {
            let self_id = self.entidades[i].id;
            if self.externos.contains(&self_id)
                || matches!(self.entidades[i].ubicacion, Ubicacion::DentroDe(_))
            {
                continue;
            }
            let (radio, memoria, radio_sin_los) = match &self.entidades[i].perseguir {
                Some(Objetivo::Cercano {
                    radio,
                    memoria,
                    radio_sin_los,
                    ..
                }) => (*radio, *memoria, radio_sin_los.clone()),
                _ => continue,
            };
            // El radio sin LOS activo (si hay) detecta sin línea de vista
            // y también extiende el alcance efectivo del selector.
            let sin_los = self.radio_sin_los_vigente(&radio_sin_los);
            let radio_efectivo = match (radio, sin_los) {
                (Some(r), Some(o)) => Some(r.max(o)),
                (r, _) => r,
            };
            let umbral_sin_ver = memoria.unwrap_or(TICKS_SIN_VER_PARA_SOLTAR);
            let origen = pos_de[&self_id];
            let vista = self.entidades[i].vista;
            let presupuesto_vista = self.entidades[i].vista_presupuesto;
            let origen_celda = (origen.0.div_euclid(1024), origen.1.div_euclid(1024));
            // Con `radio`, el lock se suelta al salir del alcance; sin
            // radio se retiene hasta la muerte (comportamiento previo).
            // Un cuerpo con máscara además exige LOS, con la
            // histéresis de arriba: sin ver pero dentro del radio, el
            // lock aguanta K ticks antes de soltarse.
            let lock_sin_blanco = self.entidades[i].memoria.objetivo.is_some_and(|lock| {
                self.indice_por_id(lock)
                    .and_then(|idx| self.entidades.get(idx))
                    .is_some_and(|e| e.sin_blanco)
            });
            let (en_radio, visible) = if lock_sin_blanco {
                (false, false)
            } else {
                match self.entidades[i]
                    .memoria
                    .objetivo
                    .and_then(|lock| pos_de.get(&lock))
                {
                Some((x, y)) => {
                    let dx = *x as i64 - origen.0 as i64;
                    let dy = *y as i64 - origen.1 as i64;
                    let dist2 = dx * dx + dy * dy;
                    let en_radio =
                        radio_efectivo.is_none_or(|r| dist2 <= (r as i64) * (r as i64));
                    let visible = (vista == 0 && presupuesto_vista.is_none())
                        || sin_los.is_some_and(|o| dist2 <= (o as i64) * (o as i64))
                        || self.linea_visible_presupuesto(
                            vista,
                            presupuesto_vista,
                            origen_celda,
                            ((*x).div_euclid(1024), (*y).div_euclid(1024)),
                        );
                    (en_radio, visible)
                }
                None => (false, false),
                }
            };
            if en_radio && visible {
                self.entidades[i].memoria.ticks_sin_ver = 0;
                continue;
            }
            if en_radio
                && self.entidades[i].memoria.objetivo.is_some()
                && self.entidades[i].memoria.ticks_sin_ver < umbral_sin_ver
            {
                self.entidades[i].memoria.ticks_sin_ver += 1;
                continue;
            }
            self.entidades[i].memoria.ticks_sin_ver = 0;
            // Bandas: la re-elección de objetivo solo corre en el tick de
            // think del cuerpo; en los demás el lock inválido se suelta
            // sin barrer el vecindario. Sin bandas `toca_think` es
            // siempre true (comportamiento actual intacto).
            if !self.toca_think(&self.entidades[i]) {
                self.entidades[i].memoria.objetivo = None;
                continue;
            }
            let elegido = {
                let Some(Objetivo::Cercano { en, .. }) = &self.entidades[i].perseguir else {
                    continue;
                };
                // `elegir_cercano` ya excluye `self_id`; el slice vacío
                // evita una asignación por cuerpo y tick.
                let excluido: [Id; 0] = [];
                let visible = |entidad: &Entidad| {
                    let dx = entidad.pos.x as i64 - origen.0 as i64;
                    let dy = entidad.pos.y as i64 - origen.1 as i64;
                    let dist2 = dx * dx + dy * dy;
                    (vista == 0 && presupuesto_vista.is_none())
                        || sin_los.is_some_and(|o| dist2 <= (o as i64) * (o as i64))
                        || self.linea_visible_presupuesto(
                            vista,
                            presupuesto_vista,
                            origen_celda,
                            entidad.pos.celda(),
                        )
                };
                elegir_cercano(
                    en,
                    self_id,
                    claves.equipo_de_indice(i),
                    PoliticaBlanco::Hostiles,
                    Some(claves),
                    origen,
                    radio_efectivo,
                    None,
                    &self.entidades,
                    &self.nombres,
                    &excluido,
                    &visible,
                    None,
                    Some((&cubos, origen_celda, radio_efectivo)),
                )
            };
            self.entidades[i].memoria.objetivo = elegido;
        }

        // Percepción: llena `memoria.objetivo` con el más cercano
        // de la whitelist dentro del radio. Un cuerpo con máscara de vista
        // además exige LOS con `ve`; el legacy (máscara 0) conserva
        // la puerta del radio. El lock se retiene mientras el objetivo siga
        // dentro y visible.
        for i in 0..self.entidades.len() {
            let self_id = self.entidades[i].id;
            if self.externos.contains(&self_id)
                || matches!(self.entidades[i].ubicacion, Ubicacion::DentroDe(_))
            {
                continue;
            }
            let Some((radio_percibe, memoria_percibe, radio_sin_los)) = self.entidades[i]
                .percepcion
                .as_ref()
                .map(|p| (p.radio, p.memoria, p.radio_sin_los.clone()))
            else {
                continue;
            };
            let sin_los = self.radio_sin_los_vigente(&radio_sin_los);
            let radio_percibe_efectivo = match (radio_percibe, sin_los) {
                (Some(r), Some(o)) => Some(r.max(o)),
                (r, _) => r,
            };
            let vista = self.entidades[i].vista;
            let presupuesto_vista = self.entidades[i].vista_presupuesto;
            let origen = pos_de[&self_id];
            let origen_celda = (origen.0.div_euclid(1024), origen.1.div_euclid(1024));
            // Un blanco que mutó a `sin_blanco` deja de serlo al instante:
            // el lock se suelta en vez de retenerse hasta perderlo de vista.
            let lock_sin_blanco = self.entidades[i].memoria.objetivo.is_some_and(|lock| {
                self.indice_por_id(lock)
                    .and_then(|idx| self.entidades.get(idx))
                    .is_some_and(|e| e.sin_blanco)
            });
            let (en_radio, visible) = if lock_sin_blanco {
                (false, false)
            } else {
                match self.entidades[i]
                    .memoria
                    .objetivo
                    .and_then(|lock| pos_de.get(&lock))
                {
                Some((x, y)) => {
                    let dx = *x as i64 - origen.0 as i64;
                    let dy = *y as i64 - origen.1 as i64;
                    let dist2 = dx * dx + dy * dy;
                    let en_radio = radio_percibe_efectivo
                        .is_none_or(|radio| dist2 <= (radio as i64) * (radio as i64));
                    let visible = (vista == 0 && presupuesto_vista.is_none())
                        || sin_los.is_some_and(|o| dist2 <= (o as i64) * (o as i64))
                        || self.linea_visible_presupuesto(
                            vista,
                            presupuesto_vista,
                            origen_celda,
                            (x.div_euclid(1024), y.div_euclid(1024)),
                        );
                    (en_radio, visible)
                }
                None => (false, false),
                }
            };
            if en_radio && visible {
                self.entidades[i].memoria.ticks_sin_ver = 0;
                continue;
            }
            if en_radio
                && self.entidades[i].memoria.objetivo.is_some()
                && self.entidades[i].memoria.ticks_sin_ver
                    < memoria_percibe.unwrap_or(TICKS_SIN_VER_PARA_SOLTAR)
            {
                self.entidades[i].memoria.ticks_sin_ver += 1;
                continue;
            }
            self.entidades[i].memoria.ticks_sin_ver = 0;
            // Bandas: re-elegir blanco solo en el tick de think del cuerpo
            // (la misma puerta que reacciones y steering); en los demás el
            // lock inválido se suelta sin barrer el vecindario.
            if !self.toca_think(&self.entidades[i]) {
                self.entidades[i].memoria.objetivo = None;
                continue;
            }
            let elegido = {
                let Some(percibe) = self.entidades[i].percepcion.as_ref() else {
                    continue;
                };
                // `elegir_cercano` ya excluye `self_id`; el slice vacío
                // evita una asignación por cuerpo y tick.
                let excluido: [Id; 0] = [];
                let visible = |entidad: &Entidad| {
                    let dx = entidad.pos.x as i64 - origen.0 as i64;
                    let dy = entidad.pos.y as i64 - origen.1 as i64;
                    let dist2 = dx * dx + dy * dy;
                    (vista == 0 && presupuesto_vista.is_none())
                        || sin_los.is_some_and(|o| dist2 <= (o as i64) * (o as i64))
                        || self.linea_visible_presupuesto(
                            vista,
                            presupuesto_vista,
                            origen_celda,
                            entidad.pos.celda(),
                        )
                };
                elegir_cercano(
                    &percibe.en,
                    self_id,
                    claves.equipo_de_indice(i),
                    PoliticaBlanco::Hostiles,
                    Some(claves),
                    origen,
                    radio_percibe_efectivo,
                    None,
                    &self.entidades,
                    &self.nombres,
                    &excluido,
                    &visible,
                    None,
                    Some((&cubos, origen_celda, radio_percibe_efectivo)),
                )
            };
            self.entidades[i].memoria.objetivo = elegido;
        }

        // Reacciones: en el tick de think, la primera condición
        // que coincide fija la intención; el aviso de daño se consume.
        for i in 0..self.entidades.len() {
            if self.entidades[i].reacciones.is_empty() {
                continue;
            }
            if self.externos.contains(&self.entidades[i].id)
                || matches!(self.entidades[i].ubicacion, Ubicacion::DentroDe(_))
            {
                continue;
            }
            if !self.toca_think(&self.entidades[i]) {
                continue;
            }
            let id = self.entidades[i].id;
            let pos = pos_de[&id];
            let intencion = {
                let entidad = &self.entidades[i];
                entidad
                    .reacciones
                    .iter()
                    .find_map(|reaccion| {
                        cumple_reaccion(&reaccion.cuando, entidad, pos, pos_de)
                            .then_some(reaccion.hacer)
                    })
                    .unwrap_or(Intencion::Quieto)
            };
            self.entidades[i].memoria.intencion = intencion;
        }

        // Camino declarado: un cuerpo con `seguir_ruta`
        // camina el camino del manifiesto. El progreso es por cuerpo
        // (`ruta_indice`); al llegar al waypoint vigente (radio + 512)
        // avanza al siguiente. Terminado el camino, el cuerpo se queda
        // quieto donde lo dejó — el juego decide qué es eso (en el TD,
        // la derrota la observa el driver).
        let n_entidades = self.entidades.len();
        // Un `Mantener` cuyo blanco desapareció, murió o quedó dentro de
        // un transporte (fuera del snapshot `pos_de`) no puede quedar
        // colgado: se limpia a `Quieto` sin esperar al próximo think.
        for i in 0..n_entidades {
            let intencion = self.entidades[i].memoria.intencion;
            if let Intencion::Mantener { de, .. } = intencion
                && posicion_de_ranura(de, &self.entidades[i], pos_de).is_none()
            {
                self.entidades[i].memoria.intencion = Intencion::Quieto;
            }
        }
        scratch.destino_ruta.clear();
        scratch.destino_ruta.resize(n_entidades, None);
        let mut hechos_ruta: Vec<Id> = Vec::new();
        for i in 0..self.entidades.len() {
            if !self.entidades[i].seguir_ruta {
                continue;
            }
            if self.externos.contains(&self.entidades[i].id)
                || matches!(self.entidades[i].ubicacion, Ubicacion::DentroDe(_))
            {
                continue;
            }
            // Una orden MoverA activa manda sobre el camino declarado.
            if !self.entidades[i].camino.is_empty() {
                continue;
            }
            let mut indice = self.entidades[i].ruta_indice as usize;
            // Un tick puede cruzar varios waypoints si el cuerpo nace
            // encima de los primeros; nunca retrocede ni da vueltas.
            let radio = self.radio_efectiva(&self.entidades[i]) as i64;
            let umbral = radio + 512;
            loop {
                let Some(punto) = self.ruta.get(indice) else {
                    break;
                };
                let dx = punto.x as i64 - self.entidades[i].pos.x as i64;
                let dy = punto.y as i64 - self.entidades[i].pos.y as i64;
                if isqrt(dx * dx + dy * dy) <= umbral {
                    indice += 1;
                    continue;
                }
                scratch.destino_ruta[i] = Some((punto.x, punto.y));
                break;
            }
            // Camino terminado: el cuerpo queda detenido donde llegó y
            // no lo mueve el solape (con `fric: 0` resbalaba como jabalí
            // sobre hielo y se alejaba de su propio objetivo). Si el
            // último waypoint es el cristal (el TD), el cuerpo queda a
            // distancia ≤ 1024+`radio` y el evento `fin_ruta` aplica las
            // acciones declaradas por el contenido.
            if indice as usize >= self.ruta.len() {
                if (self.entidades[i].ruta_indice as usize) < self.ruta.len() {
                    hechos_ruta.push(self.entidades[i].id);
                }
                self.entidades[i].vel = (0, 0);
                if !self.entidades[i].anclado {
                    self.entidades[i].anclado = true;
                    self.invalidar_anclados();
                }
            }
            self.entidades[i].ruta_indice = indice as u32;
        }

        // Snapshot de anclados para la navegación de este tick:
        // lo comparten el suavizado de MoverA y el steering de IA.
        let anclados_nav = self.snapshot_anclados_nav();

                // Camino de una orden `MoverA`: avanza waypoints al
        // llegar y publica el destino vigente para el mismo steering.
        // Los intermedios toleran `radio + 512` para no cortar el giro;
        // el final se mide con el radio: una orden a la celda vecina no
        // se da por llegada desde el borde (issue -MOVER). Al
        // terminar, frena y suelta el camino.
        scratch.destino_camino.clear();
        scratch.destino_camino.resize(n_entidades, None);
        for i in 0..self.entidades.len() {
            if self.entidades[i].camino.is_empty()
                || matches!(self.entidades[i].ubicacion, Ubicacion::DentroDe(_))
            {
                continue;
            }
            let radio = self.radio_efectiva(&self.entidades[i]) as i64;
            let mut indice = self.entidades[i].camino_indice as usize;
            loop {
                let Some(punto) = self.entidades[i].camino.get(indice) else {
                    break;
                };
                let ultimo = indice + 1 == self.entidades[i].camino.len();
                let umbral = radio + if ultimo { 0 } else { 512 };
                let dx = punto.x as i64 - self.entidades[i].pos.x as i64;
                let dy = punto.y as i64 - self.entidades[i].pos.y as i64;
                let dist_actual = isqrt(dx * dx + dy * dy);
                // Pasada (combate aéreo): un cuerpo con piso no
                // puede detenerse en el waypoint — a velocidad de
                // crucero lo sobrevuela y el umbral de 256 nunca se
                // cumple, así que orbita el punto para siempre. Si ya
                // pasó el punto de cerca (quedó detrás de su velocidad
                // dentro de dos pasos de marcha), cuenta como llegado:
                // voló sobre él, que es lo único que un caza puede
                // hacer con un destino. Sin piso no aplica (el frenado
                // exacto del issue de movimiento sigue mandando).
                let pasado = self.entidades[i].vel_min > 0 && {
                    let vel = self.entidades[i].vel;
                    let mag = isqrt(vel.0 as i64 * vel.0 as i64 + vel.1 as i64 * vel.1 as i64);
                    mag > 0
                        && (dx * vel.0 as i64 + dy * vel.1 as i64) < 0
                        && dist_actual <= radio + 2 * mag
                };
                if dist_actual <= umbral || pasado {
                    indice += 1;
                    continue;
                }
                // Suavizado: el A* es de 4 direcciones y su
                // escalera celda a celda se ve en saltos (y a
                // velocidad >1 celda/tick el waypoint queda atrás
                // y el cuerpo oscila). Se apunta al waypoint más
                // lejano alcanzable en recta (lookahead acotado);
                // el camino A* sigue mandando donde hay obstáculo.
                let mut destino_idx = indice;
                let limite = (indice + 12).min(self.entidades[i].camino.len() - 1);
                // Solo se re-escanea cerca del target vigente: lejos
                // de él no hay decisión nueva que tomar y la recta
                // por tick salía más cara que el camino.
                while destino_idx < limite && dist_actual <= 4 * 1024 {
                    let siguiente = self.entidades[i].camino[destino_idx + 1];
                    if self.recta_pasa_con(
                        self.entidades[i].pos,
                        siguiente,
                        self.entidades[i].dominios,
                        radio as i32,
                        &anclados_nav,
                    ) {
                        destino_idx += 1;
                    } else {
                        break;
                    }
                }
                let elegido = self.entidades[i].camino[destino_idx];
                // Un `MoverA` explícito manda sobre el steering autónomo:
                // la reacción `quieto` solo deja sin destino a la IA que
                // decide por su cuenta, no congela un camino ordenado.
                scratch.destino_camino[i] = Some((elegido.x, elegido.y));
                indice = destino_idx;
                break;
            }
            if indice >= self.entidades[i].camino.len() {
                self.entidades[i].camino.clear();
                self.entidades[i].camino_indice = 0;
                self.entidades[i].vel = (0, 0);
            } else {
                self.entidades[i].camino_indice = indice as u32;
            }
        }

                // Navegación por campo compartido: el primer paso
        // por destino se resuelve aquí una sola vez (construir el
        // campo BFS cuesta; repetirlo por agente y por tick, mucho
        // más). La elegibilidad es la misma que la del destino de IA
        // del steering: `Huir` queda fuera (su punto es una dirección
        // de escape, no un sitio al que llegar caminando).
        scratch.destino_ia_map.clear();
        scratch.destino_ia_map.resize(n_entidades, None);
        scratch.trabajos_campo.clear();
        {
            // Los Fijo por nombre se re-resuelven cada tick, pero solo
            // hay unos pocos nombres distintos: cachear el resultado
            // del tick evita un SipHash por cuerpo.
            let mut fijos: Vec<(&str, Option<(i32, i32)>)> = Vec::new();
            for i in 0..self.entidades.len() {
                let entidad = &self.entidades[i];
                if self.externos.contains(&entidad.id)
                    || !self.toca_think(entidad)
                    || matches!(entidad.ubicacion, Ubicacion::DentroDe(_))
                {
                    continue;
                }
                let plan = if !entidad.reacciones.is_empty() {
                    destino_intencion(entidad, pos_de, &self.entidades)
                } else {
                    let destino = match &entidad.perseguir {
                        Some(Objetivo::Fijo(nombre)) => {
                            let clave = nombre.as_str();
                            if let Some((_, resuelto)) =
                                fijos.iter().find(|(n, _)| *n == clave)
                            {
                                *resuelto
                            } else {
                                let resuelto = self.nombres.get(clave).and_then(|id| {
                                    let sin_blanco = self
                                        .entidades
                                        .iter()
                                        .find(|e| e.id == *id)
                                        .is_some_and(|e| e.sin_blanco);
                                    if sin_blanco {
                                        None
                                    } else {
                                        pos_de.get(id).copied()
                                    }
                                });
                                fijos.push((clave, resuelto));
                                resuelto
                            }
                        }
                        _ => destino_perseguir(entidad, pos_de, &self.nombres, &self.entidades),
                    };
                    destino.map(|destino| DestinoIntencion {
                        destino,
                        navega: entidad.perseguir.is_some(),
                    })
                };
                let Some(DestinoIntencion { destino, navega }) = plan else {
                    continue;
                };
                scratch.destino_ia_map[i] = Some(destino);
                if scratch.destino_camino[i].is_some() {
                    continue;
                }
                if navega {
                    scratch.trabajos_campo.push((
                        i,
                        entidad.pos,
                        entidad.dominios,
                        self.radio_efectiva(entidad),
                        destino,
                    ));
                }
            }
        }
        scratch.destino_campo.clear();
        scratch.destino_campo.resize(n_entidades, None);
        {
            let (trabajos, destino_campo) =
                (&scratch.trabajos_campo, &mut scratch.destino_campo);
            for &(i, origen, dominios, radio, destino) in trabajos {
                let paso = self.destino_navegable_con(
                    origen,
                    destino,
                    dominios,
                    radio,
                    &anclados_nav,
                );
                if paso != destino {
                    destino_campo[i] = Some(paso);
                }
            }
        }

        // Transporte (pre-paso, antes del borrow del mapa): el
        // pasajero sigue al vehículo y un embarque que se consuma
        // este tick ya no juega; el loop principal los salta igual.
        for i in 0..self.entidades.len() {
            if !self.sincronizar_pasajero(i, pos_de) {
                self.embarque_chequear(i, pos_de);
            }
        }
                let mapa = self.mapa.as_ref();
        let mut anclado_movido = false;
        let pasa_guard_loop = if mapa.is_some() {
            Some(self.pasa_tablas.borrow())
        } else {
            None
        };
        let mut dom_cache_loop: Option<u64> = None;
        let mut pasa_cache_loop: Option<&[bool]> = None;
        for i in 0..self.entidades.len() {
            let entidad = &self.entidades[i];
            if matches!(entidad.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            let pos_antes = entidad.pos;
            let era_anclado = entidad.anclado;
            let externo = self.externos.contains(&entidad.id);
            let estadisticas = self.estadisticas_efectivas(entidad);
            let vel_max_efectiva = estadisticas.vel_max;
            let agilidad_efectiva = estadisticas.agilidad;
            let fric_efectiva = estadisticas.fric;
            let radio_efectiva = estadisticas.radio as i64;
            // El arma automática de un agente con reacciones respeta la
            // intención: dispara en `Perseguir` y en `Quieto`
            // con objetivo presente en memoria (la parada a tiro:
            // plantado a distancia de tiro con el blanco percibido sí
            // dispara); una presa que huye, un cuerpo que vuelve a casa
            // o un quieto sin objetivo no disparan. Se calcula antes de
            // la fase de escritura (el borrow de `entidad` muere al
            // mutar el vector).
            let armado = !externo
                && (entidad.reacciones.is_empty()
                    || matches!(entidad.memoria.intencion, Intencion::Perseguir { .. })
                    || (matches!(entidad.memoria.intencion, Intencion::Quieto)
                        && entidad.memoria.objetivo.is_some()));
            // Destino del steering una vez por tick: el Fijo re-resuelve
            // su nombre (sin estado); el Cercano lee el lock vigente
            // (retención hasta la muerte; se mantiene viva en el pre-pass).
            // La banda decide si este cuerpo piensa en IA este tick;
            // una orden MoverA/recolección manda igual (destino_camino).
            let piensa_ahora = self.toca_think(entidad) && !externo;
            // La orden MoverA manda sobre el steering; el `perseguir`
            // de una def con `seguir_ruta` es para después del camino
            // (terminado, el cuerpo queda quieto).
            let mut destino = scratch.destino_camino[i];
            let mut destino_ia = false;
            if destino.is_none() && piensa_ahora {
                // Una banda dormida no adquiere destino de IA; la
                // orden MoverA/recolección sí manda (destino_camino).
                destino_ia = true;
                destino = scratch.destino_ia_map[i];
            }
            if destino.is_none() {
                // La ruta declarada no es IA: corre también en dormido.
                destino = scratch.destino_ruta[i];
            }
            if let Some(vehiculo) = entidad.embarcando {
                // Persecución de embarque: el destino es el vehículo
                // en movimiento (snapshot del tick), sin campo de IA.
                destino = pos_de.get(&vehiculo).copied();
                destino_ia = false;
            }
            // Navegación bajo el steering: el pre-paso ya dejó el
            // primer paso por el campo compartido cuando la recta
            // está cerrada; una orden o una ruta ya trae camino.
            let destino = if destino_ia {
                scratch.destino_campo[i].or(destino)
            } else {
                destino
            };
            // 0) Orientación: el rumbo gira a cadencia `giro` hacia el
            //    deseado con prioridad fija — Rumbo manual vigente >
            //    cobertura de arco (el casco gira hasta que un blanco
            //    con lock entre en el arco de alguna torreta) >
            //    destino de IA > rumbo_deseado. Cuerpo sin `giro` no
            //    tiene rumbo que girar. Puro: se aplica al final junto
            //    con la vel (el borrow de lectura vive hasta la fase
            //    de escritura).
            let angulo_destino = if entidad.giro.is_some() || entidad.desviacion_max > 0 {
                destino.map(|(tx, ty)| {
                    rumbo::angulo(
                        tx as i64 - entidad.pos.x as i64,
                        ty as i64 - entidad.pos.y as i64,
                    )
                })
            } else {
                None
            };
            let mut rumbo_deseado_nuevo = entidad.rumbo_deseado;
            let vel_mag_actual = isqrt(
                entidad.vel.0 as i64 * entidad.vel.0 as i64
                    + entidad.vel.1 as i64 * entidad.vel.1 as i64,
            );
            let rumbo_nuevo = if let Some(cadencia) = entidad.giro {
                let deseado = if entidad.rumbo_manual {
                    entidad.rumbo_deseado
                } else if let Some(cobertura) = cobertura_casco(entidad, pos_de) {
                    // Con destino vigente la cobertura no saca el casco
                    // del cono ruta ± desviacion_max (0 = historico:
                    // manda la ruta); plantado, la cobertura es libre.
                    match angulo_destino {
                        Some(ad) => {
                            let rel = rumbo::diferencia(ad, cobertura)
                                .clamp(-entidad.desviacion_max, entidad.desviacion_max);
                            (ad + rel).rem_euclid(rumbo::VUELTA)
                        }
                        None => cobertura,
                    }
                } else if let Some(ad) = angulo_destino {
                    ad
                } else {
                    entidad.rumbo_deseado
                };
                // El último rumbo deseado sobrevive a la ruta: al llegar
                // a destino (o perder el blanco) el casco se queda
                // mirando hacia donde iba, no vuelve a un rumbo_deseado
                // viejo (p. ej. el 0 inicial del este).
                rumbo_deseado_nuevo = deseado;
                // Un cuerpo que declara `giro_en_sitio: false` tampoco
                // gira parado cuando el facing llega por `Rumbo` manual:
                // el barco/vehiculo tiene que estar en marcha (mismo
                // umbral de detenido que el steering) para virar.
                if entidad.rumbo_manual && !entidad.giro_en_sitio && vel_mag_actual <= 8 {
                    Some(entidad.rumbo)
                } else {
                    let cadencia_efectiva = rumbo::cadencia_giro(
                        cadencia,
                        &entidad.giro_por_velocidad,
                        vel_mag_actual,
                    );
                    Some(rumbo::girar(entidad.rumbo, deseado, cadencia_efectiva))
                }
            } else {
                None
            };
            let rumbo_actual = rumbo_nuevo.unwrap_or(entidad.rumbo);
            // Δ del casco este tick: los cañones sin objetivo propio
            // giran con él (6c-3 cambia tracking por apuntado cuando
            // hay target). Copias antes de la fase de escritura.
            let delta_casco = rumbo_nuevo
                .map(|nuevo| rumbo::diferencia(entidad.rumbo, nuevo))
                .unwrap_or(0);
            let tiene_torretas = !entidad.torretas.is_empty();
            // 1) Steering: la velocidad deseada del tick.
            //    Deslizante (default): mantiene su vel (ausente/muerto
            //    = quieta si `perseguir`).
            //    `avanza` (carro, caza): la deseada SIEMPRE se proyecta
            //    sobre el rumbo — magnitud según la IA (`perseguir` o
            //    el acelerador de este tick (`Orden::Avance`; hay que
            //    pisarlo cada tick — sin orden, frena). Si ambas, la IA
            //    manda: el cuerpo con cerebro no toma input del driver.
            //    Las bandas limitan la cadencia: el dormido
            //    conserva inercia; el ambiente/activo piensa en su
            //    cadencia. Física intacta; sólo la IA decide.
            let mut acelera: Option<i32> = None;
            let mut objetivo_steering = false;
            let mut deseada = if entidad.avanza && (piensa_ahora || externo) {
                acelera = aceleradores.get(&entidad.id).copied();
                (0, 0)
            } else if !piensa_ahora {
                entidad.vel
            } else if entidad.perseguir.is_some()
                || entidad.seguir_ruta
                || !entidad.reacciones.is_empty()
            {
                (0, 0)
            } else {
                entidad.vel
            };
            // Piso de velocidad (combate aéreo): solo cuerpos
            // `avanza` con `vel_min > 0` — la deseada nunca cae bajo el
            // piso en la dirección de marcha, y sin orden ni destino el
            // cuerpo sigue al ralentí en vez de frenar a cero. El piso
            // se recorta a la vel_max vigente para que un multiplicador
            // (enfocar/efectos) nunca invierta el clamp.
            // El piso no despierta al dormido ni pisa su inercia: solo
            // aplica cuando el cuerpo piensa este tick o es externo
            // (la misma puerta que lee el acelerador, arriba).
            let piso: i64 = if entidad.avanza
                && entidad.vel_min > 0
                && vel_max_efectiva > 0
                && (piensa_ahora || externo)
            {
                (entidad.vel_min.min(vel_max_efectiva)) as i64
            } else {
                0
            };
            // Anti-atasco de navegación (runtime, no viaja en save):
            // estado propio en vez de reutilizar Pos. El cálculo se
            // hace mientras se conoce el destino del tick y se persiste
            // al final del steering.
            let mut atasco_nuevo = entidad.memoria.atasco;
            let anti_atasco_aplica = destino_ia && !entidad.avanza;
            if !anti_atasco_aplica {
                atasco_nuevo.limpiar();
            }
            if let Some((tx, ty)) = destino {
                objetivo_steering = true;
                let dx = tx as i64 - entidad.pos.x as i64;
                let dy = ty as i64 - entidad.pos.y as i64;
                let dist = isqrt(dx * dx + dy * dy);
                if dist == 0 {
                    atasco_nuevo.limpiar();
                    if piso > 0 {
                        let (rx, ry) = rumbo::vector(rumbo_actual);
                        deseada = (
                            (rx as i64 * piso / 1024) as i32,
                            (ry as i64 * piso / 1024) as i32,
                        );
                    } else {
                        deseada = (0, 0);
                    }
                } else {
                    let vel_objetivo_base = if vel_max_efectiva > 0 {
                        (vel_max_efectiva as i64).min(dist)
                    } else {
                        dist
                    };
                    let vel_objetivo = if piso > 0 {
                        vel_objetivo_base.clamp(piso, (vel_max_efectiva as i64).max(piso))
                    } else {
                        vel_objetivo_base
                    };
                    // Componente mínima hacia el destino: si el
                    // destino queda casi sobre un eje, la división
                    // entera trunca el otro a 0 y el cuerpo no
                    // endereza nunca (atasco en el borde de un
                    // corredor: a 13 unidades del centro, el
                    // círculo roza la roca vecina y el norte se
                    // bloquea para siempre).
                    let eje = |d: i64| -> i32 {
                        let v = (d * vel_objetivo / dist) as i32;
                        if v == 0 && d != 0 {
                            d.signum() as i32
                        } else {
                            v
                        }
                    };
                    // `desviacion_max` > 0 desacopla el avance del
                    // rumbo dentro de ese cono (velocidad libre hacia
                    // el destino); fuera de él manda la proyección
                    // sobre el rumbo. Con 0 no hay cono: aplica la
                    // regla `avanza` y giro (ver más abajo).
                    let dentro_cono = entidad.desviacion_max > 0
                        && rumbo::diferencia(
                            rumbo_actual,
                            angulo_destino.unwrap_or_else(|| rumbo::angulo(dx, dy)),
                        )
                        .abs()
                            <= entidad.desviacion_max;
                    if entidad.avanza && !dentro_cono {
                        // Un cuerpo `avanza` que puede frenar gira en
                        // el sitio si está parado (hasta alinear) o si
                        // el destino queda fuera del cono frontal de
                        // 45° en marcha: así no orbita eternamente un
                        // blanco cercano con radio de giro grande.
                        // Dentro de ese cono gira en marcha; `Rumbo`
                        // manual manda y `vel_min > 0` (aéreos) nunca
                        // puede parar.
                        let error = rumbo::diferencia(
                            rumbo_actual,
                            angulo_destino.unwrap_or_else(|| rumbo::angulo(dx, dy)),
                        )
                        .abs();
                        let vel_mag = vel_mag_actual;
                        let parado = vel_mag <= 8;
                        let puede_girar = entidad.giro.is_some_and(|base| {
                            rumbo::cadencia_giro(base, &entidad.giro_por_velocidad, vel_mag) > 0
                        });
                        let fuera_cono = error > 128;
                        let vel_rapida = entidad
                            .vel_giro
                            .is_some_and(|umbral| vel_mag > umbral as i64);
                        let puede_pivotar = entidad.giro_en_sitio && puede_girar;
                        let girar_en_sitio = puede_pivotar
                            && entidad.vel_min == 0
                            && !entidad.rumbo_manual
                            && !vel_rapida
                            && ((parado && error > 16) || fuera_cono);
                        if girar_en_sitio {
                            deseada = (0, 0);
                        } else {
                            // Gira y avanza: la deseada sale del rumbo
                            // recién girado, no de la recta al objetivo.
                            // Dentro del cono frontal frena de forma
                            // proporcional al error (100% alineado,
                            // 50% al borde), sin llegar a cero.
                            let factor_giro = if entidad.vel_min == 0
                                && !entidad.rumbo_manual
                                && puede_girar
                            {
                                (1024 - error * 4).clamp(512, 1024)
                            } else {
                                1024
                            };
                            let mut vel_deseada =
                                (vel_objetivo * factor_giro as i64 / 1024).max(1);
                            // Por encima de `vel_giro`, fuera del cono
                            // no frena: conserva la velocidad actual
                            // mientras gira (el tope de radio de abajo
                            // puede bajarla si el destino está cerca).
                            if entidad.vel_min == 0
                                && !entidad.rumbo_manual
                                && vel_rapida
                                && fuera_cono
                            {
                                vel_deseada = vel_mag.max(1);
                            }
                            // Tope dinámico de radio mientras el morro
                            // no está alineado (más allá de 16/1024):
                            // v <= dist * giro / 326 (radio <= dist/2).
                            // Sin él, inercia con agilidad baja y giro
                            // alto orbita el destino aun dentro del cono.
                            if entidad.vel_min == 0
                                && !entidad.rumbo_manual
                                && error > 16
                            {
                                if let Some(base) = entidad.giro {
                                    let cadencia = rumbo::cadencia_giro(
                                        base,
                                        &entidad.giro_por_velocidad,
                                        vel_mag,
                                    );
                                    if cadencia > 0 {
                                        let tope = (dist * cadencia as i64 / 326).max(1);
                                        vel_deseada = vel_deseada.min(tope);
                                    }
                                }
                            }
                            let (rx, ry) = rumbo::vector(rumbo_actual);
                            let mut vx = (rx as i64 * vel_deseada / 1024) as i32;
                            let mut vy = (ry as i64 * vel_deseada / 1024) as i32;
                            // Mismo correctivo que `eje`, pero solo cuando
                            // el integrador del tick anterior trabó ese eje:
                            // el redondeo de 1024 direcciones puede dejar en
                            // 0 el componente lateral del rumbo y un cuerpo
                            // `avanza` de radio 512 queda rozando una esquina
                            // (costas, muros) sin poder centrarse en el
                            // pasillo. Un paso lateral mínimo hacia el
                            // waypoint lo despega; sin bloqueo se conserva
                            // la proyección pura sobre el morro.
                            if entidad.bloqueo_ejes & 1 != 0 && vy == 0 && dy != 0 {
                                vy = dy.signum() as i32;
                            }
                            if entidad.bloqueo_ejes & 2 != 0 && vx == 0 && dx != 0 {
                                vx = dx.signum() as i32;
                            }
                            deseada = (vx, vy);
                        }
                    } else {
                        deseada = (eje(dx), eje(dy));
                    }
                    // Anti-atasco: destino de IA lejano y el cuerpo no
                    // progresa (muro, esquina, multitud). Tras
                    // `ATASCO_TICKS_SIN_PROGRESO` ticks sin acercarse
                    // `ATASCO_UMBRAL_PROGRESO`, desvía en perpendicular
                    // `ATASCO_TICKS_DESVIO` ticks, alternando el lado
                    // por intento y conservando un tercio de avance.
                    // No aplica a `avanza` (su rumbo manda) ni a
                    // destino cercano (puede estar atacando parado).
                    if anti_atasco_aplica && dist > ATASCO_DISTANCIA_MINIMA {
                        // Un destino distinto (aunque esté a distancia
                        // parecida) reinicia el progreso y cualquier
                        // desvío heredado del destino anterior. Un
                        // blanco móvil que avanza poco entre ticks no
                        // cuenta como cambio: solo actualiza el
                        // seguimiento y no corta el desvío en curso.
                        let destino_actual = (tx, ty);
                        if let Some((ox, oy)) = atasco_nuevo.destino {
                            let ddx = tx as i64 - ox as i64;
                            let ddy = ty as i64 - oy as i64;
                            if isqrt(ddx * ddx + ddy * ddy)
                                > ATASCO_UMBRAL_PROGRESO
                            {
                                atasco_nuevo.limpiar();
                            }
                        }
                        atasco_nuevo.destino = Some(destino_actual);
                        // Durante un desvío no se acumula progreso:
                        // al expirar quedan 0 ticks y el siguiente
                        // desvío exige otros `ATASCO_TICKS_SIN_PROGRESO`.
                        if atasco_nuevo.desvio_ticks == 0 {
                            // Progreso = acercarse al destino, no solo
                            // moverse: oscilar contra un muro también es
                            // atasco. La distancia ancla vive en `Atasco`,
                            // no en un `Pos` sobrecargado.
                            match atasco_nuevo.distancia_ancla {
                                None => {
                                    atasco_nuevo.distancia_ancla = Some(dist);
                                    atasco_nuevo.ticks_sin_progreso = 0;
                                }
                                Some(ancla)
                                    if dist
                                        <= ancla.saturating_sub(ATASCO_UMBRAL_PROGRESO) =>
                                {
                                    atasco_nuevo.distancia_ancla = Some(dist);
                                    atasco_nuevo.ticks_sin_progreso = 0;
                                }
                                Some(_) => {
                                    atasco_nuevo.ticks_sin_progreso = atasco_nuevo
                                        .ticks_sin_progreso
                                        .saturating_add(1);
                                }
                            }
                            if atasco_nuevo.ticks_sin_progreso
                                >= ATASCO_TICKS_SIN_PROGRESO
                            {
                                atasco_nuevo.desvio_ticks =
                                    ATASCO_TICKS_DESVIO;
                                atasco_nuevo.intentos =
                                    atasco_nuevo.intentos.wrapping_add(1);
                                atasco_nuevo.lado = if entidad
                                    .id
                                    .0
                                    .wrapping_add(atasco_nuevo.intentos)
                                    % 2
                                    == 0
                                {
                                    1
                                } else {
                                    -1
                                };
                                atasco_nuevo.ticks_sin_progreso = 0;
                                atasco_nuevo.distancia_ancla = Some(dist);
                            }
                        }
                        if atasco_nuevo.desvio_ticks > 0 {
                            atasco_nuevo.desvio_ticks -= 1;
                            let lado = atasco_nuevo.lado as i64;
                            // Perpendicular (-dy, dx)/dist * lado +
                            // avance/ATASCO_DIVISOR_AVANCE, normalizado
                            // a `vel_objetivo` para no salir por encima.
                            let vx = -dy * lado + dx / ATASCO_DIVISOR_AVANCE;
                            let vy = dx * lado + dy / ATASCO_DIVISOR_AVANCE;
                            let norma = isqrt(vx * vx + vy * vy).max(1);
                            deseada = (
                                (vx * vel_objetivo / norma) as i32,
                                (vy * vel_objetivo / norma) as i32,
                            );
                        }
                    } else {
                        atasco_nuevo.limpiar();
                    }
                }
            } else if let Some(nivel) = acelera {
                objetivo_steering = true;
                let (rx, ry) = rumbo::vector(rumbo_actual);
                let tope = vel_max_efectiva as i64;
                let mut mag = (nivel as i64).clamp(-tope, tope);
                if piso > 0 {
                    mag = if mag >= 0 { mag.max(piso) } else { mag.min(-piso) };
                }
                deseada = (
                    (rx as i64 * mag / 1024) as i32,
                    (ry as i64 * mag / 1024) as i32,
                );
            } else if piso > 0 {
                objetivo_steering = true;
                // Sin acelerador este tick y con piso declarado: el
                // motor queda al ralentí sobre el rumbo, no frena.
                let (rx, ry) = rumbo::vector(rumbo_actual);
                deseada = (
                    (rx as i64 * piso / 1024) as i32,
                    (ry as i64 * piso / 1024) as i32,
                );
            }
            // Velocidad de crucero que deja la rozadura sobre la deseada:
            // es el punto fijo que el steering debe alcanzar sin quedar por
            // debajo de una orden de velocidad directa reemitida cada tick.
            let crucero = if objetivo_steering {
                aplicar_friccion(deseada, fric_efectiva)
            } else {
                deseada
            };
            // 2) Corrección asintótica hacia la deseada (agilidad). Si el
            // residuo es más pequeño que el escalón del blend, mover
            // 1 unidad garantiza convergencia exacta en vez de parálisis.
            let agilidad = agilidad_efectiva as i64;
            let correccion = |actual: i64, buscado: i64| -> i64 {
                let diferencia = buscado - actual;
                let paso = diferencia * agilidad / 1024;
                if diferencia != 0 && paso == 0 {
                    if diferencia > 0 { 1 } else { -1 }
                } else {
                    paso
                }
            };
            // Feed-forward de rozadura: en el crucero, repone lo que la
            // corrección asintótica no alcanza para que la rozadura final
            // caiga exactamente en `aplicar_friccion(deseada, fric)`. La
            // rozadura se sigue aplicando cada tick (giros y cambios de
            // tile conservan su frenado).
            let compensar = |buscado: i64, crucero: i64| -> i64 {
                if objetivo_steering {
                    buscado - crucero - correccion(crucero, buscado)
                } else {
                    0
                }
            };
            let vel = (
                sat_i32(
                    entidad.vel.0 as i64
                        + correccion(entidad.vel.0 as i64, deseada.0 as i64)
                        + compensar(deseada.0 as i64, crucero.0 as i64),
                ),
                sat_i32(
                    entidad.vel.1 as i64
                        + correccion(entidad.vel.1 as i64, deseada.1 as i64)
                        + compensar(deseada.1 as i64, crucero.1 as i64),
                ),
            );
            // 3) Rozadura.
            let vel = aplicar_friccion(vel, fric_efectiva);
            let vel = clamp_velocidad(vel, vel_max_efectiva);
            // Impulso de retroceso vivo: entra DESPUES del clamp (el
            // brinco supera vel_max un momento) y decae con friccion
            // (minimo 256/tick para que siempre frene en ~4 ticks de
            // vida media, aunque el cuerpo sea sin rozamiento).
            let vel = if self.empuje_pendiente.is_empty() {
                vel
            } else {
                match self.empuje_pendiente.remove(&entidad.id) {
                    Some(imp) => {
                        let decayido = aplicar_friccion(imp, fric_efectiva.max(256));
                        if decayido != (0, 0) {
                            self.empuje_pendiente.insert(entidad.id, decayido);
                        }
                        (
                            sat_i32(vel.0 as i64 + decayido.0 as i64),
                            sat_i32(vel.1 as i64 + decayido.1 as i64),
                        )
                    }
                    None => vel,
                }
            };
            // Sin cadencia de giro el rumbo quedaba congelado en 0
            // (el cuerpo miraba al este para siempre): el facing
            // sigue a la velocidad cuando el cuerpo se mueve.
            self.entidades[i].rumbo = rumbo_nuevo.unwrap_or_else(|| {
                if entidad.giro.is_none() && vel != (0, 0) {
                    rumbo::angulo(vel.0 as i64, vel.1 as i64)
                } else {
                    entidad.rumbo
                }
            });
            self.entidades[i].rumbo_deseado = rumbo_deseado_nuevo;
            self.entidades[i].memoria.atasco = atasco_nuevo;
            self.entidades[i].vel = vel;
            let cuerpo_id = self.entidades[i].id;
            // La designación vive en el actor mientras su blanco exista:
            // si murió/desapareció se limpia aquí, con o sin
            // torretas, y los locks que apuntaban a él se sueltan.
            let designacion = {
                let actual = self.entidades[i].designacion;
                let vivo = actual.is_some_and(|tid| {
                    tid != cuerpo_id && self.entidades.iter().any(|e| e.id == tid)
                });
                if actual.is_some() && !vivo {
                    let e = &mut self.entidades[i];
                    e.designacion = None;
                    for t in &mut e.torretas {
                        if t.lock == actual {
                            t.lock = None;
                        }
                    }
                }
                if vivo { actual } else { None }
            };
            if tiene_torretas {
                // IA de los puntos (6c-3): el punto con `ataque` +
                // `objetivo` apunta y, si alineado/en rango/cooldown 0,
                // dispara. Lock suelto cuando la presa deja de existir o
                // sale del alcance del ataque — mismo `else` para muerte
                // y fuga (el sensor no distingue). El apuntado REEMPLAZA
                // al tracking pasivo de ese punto este tick; el cooldown
                // decae siempre.
                let (pos_x, pos_y, casco) = {
                    let e = &self.entidades[i];
                    (e.pos.x, e.pos.y, e.rumbo)
                };
                for idx in 0..self.entidades[i].torretas.len() {
                    let (
                        offset,
                        giro_c,
                        arco,
                        canon,
                        rumbo_tiro,
                        cooldown_tiro,
                        carga_tiro,
                        manual_rumbo,
                        manual_ticks,
                        retorno_def,
                        ticks_sin_lock_snap,
                        descanso_def,
                        descanso_dir_snap,
                        descanso_pausa_snap,
                        predecir_tiro,
                    ) = {
                        let p = &self.entidades[i].torretas[idx];
                        (
                            p.offset,
                            p.giro,
                            p.arco,
                            p.canon,
                            p.rumbo,
                            p.cooldown,
                            p.carga,
                            p.manual_rumbo,
                            p.manual_ticks,
                            p.retorno,
                            p.ticks_sin_lock,
                            p.descanso,
                            p.descanso_dir,
                            p.descanso_pausa,
                            p.predecir,
                        )
                    };
                    let manual_vigente = manual_rumbo.is_some() && manual_ticks > 0;
                    let mut ticks_sin_lock_local = if manual_vigente {
                        0
                    } else {
                        ticks_sin_lock_snap
                    };
                    // Sin clonar ataque/objetivo/guarda por torreta
                    // y por tick: el bloque trabaja por referencia
                    // y solo clona lo que nace de un disparo (el
                    // área instantánea). Medido en el lab de
                    // perfilado: esas clonaciones (sobre todo la
                    // whitelist `en` del objetivo) eran la mayor
                    // parte del costo de la fase de torretas a
                    // ejércitos densos. La referencia vive hasta
                    // el warmup, que muta la torreta: por eso
                    // `ticks_lleno` se copia escalar más abajo.
                    let auto = self.entidades[i].torretas[idx].auto;
                    let consume_carga = self.entidades[i].torretas[idx]
                        .ataque
                        .as_ref()
                        .and_then(|a| a.carga.as_ref())
                        .is_some_and(|c| c.danio_max.is_some());
                    let guarda_ok = self.entidades[i].torretas[idx]
                        .cuando
                        .as_ref()
                        .is_none_or(|c| self.cumple_en(c, Some(cuerpo_id)));
                    let mut nuevo_rumbo = rumbo_tiro;
                    let mut retorno_due = false;
                    let mut rest_motion = false;
                    let mut desc_dir = descanso_dir_snap;
                    let mut desc_pausa = descanso_pausa_snap;
                    let mut lock_final = self.entidades[i].torretas[idx].lock;
                    let mut recarga: Option<u32> = None;
                    let mut plantilla = String::new();
                    let mut golpe: Option<(
                        Id,
                        i32,
                        Option<String>,
                        Option<(ImpactoArea, CentroArea)>,
                        Vec<EfectoDef>,
                        Option<String>,
                        i32,
                    )> = None;
                    let mut danio_tiro = 0;
                    let equipo_origen = claves.equipo_de_indice(i);
                    let equipo_id_origen = claves
                        .equipo_ids
                        .get(i)
                        .copied()
                        .filter(|&b| b != u32::MAX);
                    let ataque_ref = self.entidades[i].torretas[idx].ataque.as_ref();
                    let objetivo_ref = self.entidades[i].torretas[idx].objetivo.as_ref();
                    // Designación por actor: cada torreta valida
                    // rango/arco/visión/bando/dominio cada tick. Si vale,
                    // apunta al intercepto y no adquiere otro blanco ni
                    // dispara sola; si no, no cae al selector automático.
                    if let Some(tid) = designacion {
                        match self.elegibilidad_designada(cuerpo_id, idx, tid) {
                            Ok(deseo_libre) => {
                                lock_final = Some(tid);
                                ticks_sin_lock_local = 0;
                                let deseado = if let Some((centro, apertura)) = arco {
                                    let mitad = apertura / 2;
                                    let base = (casco + centro).rem_euclid(rumbo::VUELTA);
                                    let rel =
                                        rumbo::diferencia(base, deseo_libre).clamp(-mitad, mitad);
                                    (base + rel).rem_euclid(rumbo::VUELTA)
                                } else {
                                    deseo_libre
                                };
                                nuevo_rumbo = rumbo::girar(rumbo_tiro, deseado, giro_c);
                            }
                            Err(_) => {
                                lock_final = None;
                                ticks_sin_lock_local = ticks_sin_lock_snap.saturating_add(1);
                            }
                        }
                    }
                    match (ataque_ref, objetivo_ref) {
                        (Some(ataque), Some(objetivo_def))
                            if designacion.is_none() && armado && auto && !manual_vigente =>
                        {
                            let nac = nacimiento_punto(
                                pos_x as i64,
                                pos_y as i64,
                                casco,
                                rumbo_tiro,
                                offset,
                                canon,
                            );
                            let en_rango = |id: Id| -> bool {
                                pos_de.get(&id).is_some_and(|(tx, ty)| {
                                    let dx = *tx as i64 - nac.x as i64;
                                    let dy = *ty as i64 - nac.y as i64;
                                    isqrt(dx * dx + dy * dy) <= ataque.alcance as i64
                                })
                            };
                            let (radio_percibe, sin_los_selector) = match &objetivo_def {
                                Objetivo::Cercano { radio, radio_sin_los, .. } => (
                                    *radio,
                                    self.radio_sin_los_vigente(radio_sin_los),
                                ),
                                _ => (None, None),
                            };
                            let radio_percibe_efectivo = match (radio_percibe, sin_los_selector) {
                                (Some(r), Some(o)) => Some(r.max(o)),
                                (r, _) => r,
                            };
                            let sin_los_ataque = ataque.sin_los_efectivo();
                            let en_radio = |id: Id| -> bool {
                                radio_percibe_efectivo.is_none_or(|radio| {
                                    pos_de.get(&id).is_some_and(|(tx, ty)| {
                                        let dx = *tx as i64 - nac.x as i64;
                                        let dy = *ty as i64 - nac.y as i64;
                                        dx * dx + dy * dy <= (radio as i64) * (radio as i64)
                                    })
                                })
                            };
                            // La torreta no dispara a lo que el cuerpo no
                            // ve ni a través de un sólido: el mismo
                            // predicado de tiro que las ofertas. El bypass
                            // `ataque.sin_los` (con `engendra`) y el radio
                            // `radio_sin_los` activo del selector detectan
                            // sin LOS.
                            let vista = self.entidades[i].vista;
                            let presupuesto_vista = self.entidades[i].vista_presupuesto;
                            let origen_vista = self.entidades[i].pos.celda();
                            let visible = |entidad: &Entidad| {
                                let dx = entidad.pos.x as i64 - nac.x as i64;
                                let dy = entidad.pos.y as i64 - nac.y as i64;
                                let dist2 = dx * dx + dy * dy;
                                sin_los_ataque
                                    || sin_los_selector
                                        .is_some_and(|o| dist2 <= (o as i64) * (o as i64))
                                    || (vista == 0 && presupuesto_vista.is_none())
                                    || self.linea_de_tiro_presupuesto(
                                        vista,
                                        presupuesto_vista,
                                        origen_vista,
                                        entidad.pos.celda(),
                                    )
                            };
                            let visible_id = |id: Id| -> bool {
                                if sin_los_ataque {
                                    return true;
                                }
                                let dist2 = pos_de.get(&id).map(|(x, y)| {
                                    let dx = *x as i64 - nac.x as i64;
                                    let dy = *y as i64 - nac.y as i64;
                                    dx * dx + dy * dy
                                });
                                if sin_los_selector.is_some_and(|o| {
                                    dist2.is_some_and(|d2| d2 <= (o as i64) * (o as i64))
                                }) {
                                    return true;
                                }
                                (vista == 0 && presupuesto_vista.is_none())
                                    || pos_de.get(&id).is_some_and(|(x, y)| {
                                        self.linea_de_tiro_presupuesto(
                                            vista,
                                            presupuesto_vista,
                                            origen_vista,
                                            ((*x).div_euclid(1024), (*y).div_euclid(1024)),
                                        )
                                    })
                            };
                            // 1) Lock vigente: existe, está en rango de tiro,
                            //    dentro del radio de percepción y visible.
                            let admite_dominio_id = |id: Id| -> bool {
                                let Some(idx) = pos_de.indice(&id) else {
                                    return false;
                                };
                                let Some(e) = self.entidades.get(idx) else {
                                    return false;
                                };
                                e.id == id
                                    && admite_dominio_ataque(
                                        ataque.dominios_ataque,
                                        e.dominios,
                                    )
                                    && admite_bando_ataque_ids(
                                        ataque.politica_blanco,
                                        equipo_id_origen,
                                        claves
                                            .equipo_ids
                                            .get(idx)
                                            .copied()
                                            .filter(|&b| b != u32::MAX),
                                    )
                            };
                            // El lock además debe seguir en la whitelist
                            // del selector `en`/`Fijo`: si la entidad
                            // cambió de def (p.ej. obra convertida) o el
                            // nombre cambió de id, el lock viejo ya no
                            // sirve y se re-elige.
                            let en_objetivo_id = |id: Id| -> bool {
                                let sin_blanco = self
                                    .indice_por_id(id)
                                    .and_then(|idx| self.entidades.get(idx))
                                    .is_some_and(|e| e.sin_blanco);
                                if sin_blanco {
                                    return false;
                                }
                                match &objetivo_def {
                                    Objetivo::Fijo(nombre) => {
                                        self.nombres.get(nombre.as_str()).copied() == Some(id)
                                    }
                                    Objetivo::Cercano { en, .. } => {
                                        let Some(idx) = pos_de.indice(&id) else {
                                            return false;
                                        };
                                        let Some(e) = self.entidades.get(idx) else {
                                            return false;
                                        };
                                        en_contiene_bando(en, e.bando.as_deref())
                                            || match &e.def {
                                                Some(def) => en.iter().any(|n| n == def),
                                                None => self
                                                    .nombres
                                                    .iter()
                                                    .any(|(n, id2)| *id2 == id && en.iter().any(|n2| n2 == n)),
                                            }
                                    }
                                }
                            };
                            let lock_previo = lock_final;
                            let lock_valido = lock_final.is_some_and(|id| {
                                en_rango(id)
                                    && en_radio(id)
                                    && visible_id(id)
                                    && admite_dominio_id(id)
                                    && en_objetivo_id(id)
                            });
                            if !lock_valido {
                                // Bandas: el barrido de candidatos solo corre
                                // en el tick de think del cuerpo; en los demás
                                // el lock inválido se suelta sin re-elegir (el
                                // apuntado y el disparo de un lock vigente
                                // siguen todos los ticks). Sin bandas
                                // `piensa_ahora` es siempre true.
                                lock_final = if !piensa_ahora {
                                    None
                                } else {
                                    match &objetivo_def {
                                        Objetivo::Fijo(nombre) => {
                                            self.nombres
                                                .get(nombre.as_str())
                                                .copied()
                                                .filter(|id| {
                                                    !self
                                                        .entidades
                                                        .iter()
                                                        .find(|e| e.id == *id)
                                                        .is_some_and(|e| e.sin_blanco)
                                                        && en_rango(*id)
                                                        && en_radio(*id)
                                                        && visible_id(*id)
                                                        && admite_dominio_id(*id)
                                                })
                                        }
                                        Objetivo::Cercano { en, radio, .. } => {
                                            // `en_rango` filtra por
                                            // isqrt(dist2) <= alcance:
                                            // pasar alcance+1 a
                                            // `elegir_cercano` recorta el
                                            // disco sin cambiar el elegido
                                            // (el más cercano fuera de
                                            // alcance implica que no hay
                                            // ninguno dentro).
                                            let tope_alcance = ataque.alcance.max(0).saturating_add(1);
                                            let radio_base = match (*radio, sin_los_selector) {
                                                (Some(r), Some(o)) => Some(r.max(o)),
                                                (r, _) => r,
                                            };
                                            let radio_efectivo = Some(
                                                radio_base.map_or(tope_alcance, |r| {
                                                    r.min(tope_alcance)
                                                }),
                                            );
                                            // Reparto de blanco del MISMO
                                            // cuerpo: se excluyen los
                                            // candidatos en lock por puntos
                                            // hermanos (pile-on entre
                                            // cuerpos distinto, no aquí).
                                            // Sin locks hermanos no hay nada
                                            // que excluir: el conjunto vacío
                                            // no aloca (a 2000 ejércitos el
                                            // collect por torreta por tick
                                            // era la mitad del costo).
                                            let excluidos: Vec<Id> = if self.entidades[i]
                                                .concentrar_fuego
                                            {
                                                Vec::new()
                                            } else if self.entidades[i]
                                                .torretas
                                                .iter()
                                                .enumerate()
                                                .any(|(j, p)| j != idx && p.lock.is_some())
                                            {
                                                self.entidades[i]
                                                    .torretas
                                                    .iter()
                                                    .enumerate()
                                                    .filter(|(j, _)| *j != idx)
                                                    .filter_map(|(_, p)| p.lock)
                                                    .collect()
                                            } else {
                                                Vec::new()
                                            };
                                            // Candidatos por cubos dentro del
                                            // alcance, siempre (sin umbral de
                                            // tamaño): la ventana de bloques
                                            // es superconjunto del disco de
                                            // alcance y el mínimo
                                            // (dist2, índice) de
                                            // `elegir_cercano` no depende del
                                            // orden de visita — paridad
                                            // exigida por test
                                            // (`elegir_cercano_con_candidatos_...`).
                                            // El umbral anterior (>512
                                            // entidades) dejaba los mundos
                                            // medianos en barrido completo por
                                            // torreta sin lock por tick:
                                            // medido en el lab de perfilado,
                                            // el paso se disparaba a ~420
                                            // entidades (1700 ms/50t) y bajaba
                                            // a ~265 ms/50t con cubos siempre.
                                            elegir_cercano_politica(
                                                en,
                                                cuerpo_id,
                                                equipo_origen,
                                                ataque.politica_blanco,
                                                Some(claves),
                                                (nac.x, nac.y),
                                                radio_efectivo,
                                                ataque.dominios_ataque,
                                                &self.entidades,
                                                &self.nombres,
                                                &excluidos,
                                                &visible,
                                                None,
                                                Some((&cubos, nac.celda(), Some(ataque.alcance))),
                                            )
                                            .filter(|id| en_rango(*id))
                                        }
                                    }
                                };
                            }
                            // El lock tras reacquire puede no valer (un
                            // `Fijo` fuera de rango/radio/visible/dominio):
                            // el disparo exige el lock final válido, no
                            // el previo a reacquire.
                            let lock_final_valido = if lock_final == lock_previo {
                                lock_valido
                            } else {
                                lock_final.is_some_and(|id| {
                                    en_rango(id)
                                        && en_radio(id)
                                        && visible_id(id)
                                        && admite_dominio_id(id)
                                })
                            };
                            // Retorno al reposo: cuenta ticks sin lock
                            // válido; al superar `tras_ticks` el cañón
                            // vuelve al frente relativo del casco.
                            ticks_sin_lock_local = if lock_final_valido {
                                0
                            } else {
                                ticks_sin_lock_snap.saturating_add(1)
                            };
                            retorno_due = !lock_final_valido
                                && retorno_def.is_some_and(|tras| ticks_sin_lock_local > tras);
                            if !lock_final_valido {
                                if retorno_def.is_none() {
                                    if descanso_def.is_some() {
                                        rest_motion = true;
                                    } else {
                                        // Sin retorno ni blanco: el cañón
                                        // conserva su ángulo relativo al
                                        // casco, no el absoluto.
                                        nuevo_rumbo = (rumbo_tiro + delta_casco)
                                            .rem_euclid(rumbo::VUELTA);
                                    }
                                } else if retorno_due && descanso_def.is_some() {
                                    rest_motion = true;
                                }
                            }
                            // 2) Apuntar: girar el cañón hacia el
                            //    objetivo (clamp al arco si lo hay).
                            if let Some((tx, ty)) =
                                lock_final.and_then(|id| pos_de.get(&id).copied())
                            {
                                let _ = (tx, ty);
                                // Predict: con proyectil, el
                                // cañón apunta al intercepto; misma
                                // fórmula compartida con el blanco manual.
                                let deseo_libre = lock_final
                                    .and_then(|tid| {
                                        pos_de
                                            .indice(&tid)
                                            .and_then(|idx| self.entidades.get(idx))
                                    })
                                    .map(|blanco| {
                                        let vel_def = ataque
                                            .proyectil
                                            .as_deref()
                                            .and_then(|pid| plantillas_idx.get(pid))
                                            .and_then(|&idx| self.plantillas_proy.get(idx))
                                            .map(|p| p.vel);
                                        rumbo_hacia_blanco(
                                            Pos::new(pos_x, pos_y),
                                            canon,
                                            ataque,
                                            blanco,
                                            vel_def,
                                            predecir_tiro,
                                        )
                                    })
                                    .unwrap_or(rumbo_tiro);
                                let (deseado, deseo_dentro) = if let Some((centro, apertura)) = arco
                                {
                                    let mitad = apertura / 2;
                                    let base = (casco + centro).rem_euclid(rumbo::VUELTA);
                                    let rel = rumbo::diferencia(base, deseo_libre);
                                    let rel_acotado = rel.clamp(-mitad, mitad);
                                    (
                                        (base + rel_acotado).rem_euclid(rumbo::VUELTA),
                                        rel.abs() <= mitad,
                                    )
                                } else {
                                    (deseo_libre, true)
                                };
                                nuevo_rumbo = rumbo::girar(rumbo_tiro, deseado, giro_c);
                                let alineado = rumbo::diferencia(nuevo_rumbo, deseado) == 0;
                                if alineado
                                    && lock_final_valido
                                    && deseo_dentro
                                    && cooldown_tiro == 0
                                    && !pendientes
                                        .iter()
                                        .any(|(d, _, i, ..)| *d == cuerpo_id && *i == idx)
                                    && guarda_ok
                                    && carga_tiro >= ataque.carga_minima()
                                    && puede_pagar_ataque(&self.entidades[i], ataque)
                                {
                                    recarga = Some(ataque.cadencia);
                                    match ataque.tipo {
                                        TipoAtaque::Proyectil => {
                                            if let Some(proyectil) = &ataque.proyectil {
                                                plantilla = proyectil.clone();
                                                let base = self
                                                    .plantillas_proy
                                                    .iter()
                                                    .find(|p| &p.id == proyectil)
                                                    .map(|p| p.danio)
                                                    .unwrap_or(0);
                                                danio_tiro =
                                                    ataque.danio_con_carga(carga_tiro, base);
                                            }
                                        }
                                        TipoAtaque::Instantaneo => {
                                            if let Some(objetivo) = lock_final {
                                                golpe = Some((
                                                    objetivo,
                                                    ataque
                                                        .danio_con_carga(carga_tiro, ataque.danio),
                                                    ataque.canal.clone(),
                                                    ataque.area.clone().map(|mut area| {
                                                        if area.politica_blanco.is_none() {
                                                            area.politica_blanco =
                                                                Some(ataque.politica_blanco);
                                                        }
                                                        (area, ataque.centro.unwrap_or_default())
                                                    }),
                                                    ataque.efectos.clone(),
                                                    ataque.engendra.clone(),
                                                    ataque.empuje_blanco,
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        _ if designacion.is_none() && manual_vigente => {
                            // Manual vigente manda: apunta a mano (clamp
                            // al arco), sin autoadquirir ni disparar solo.
                            // El disparo sigue siendo del driver.
                            let deseo_libre = manual_rumbo.unwrap();
                            let deseado = if let Some((centro, apertura)) = arco {
                                let mitad = apertura / 2;
                                let base = (casco + centro).rem_euclid(rumbo::VUELTA);
                                let rel =
                                    rumbo::diferencia(base, deseo_libre).clamp(-mitad, mitad);
                                (base + rel).rem_euclid(rumbo::VUELTA)
                            } else {
                                deseo_libre
                            };
                            nuevo_rumbo = rumbo::girar(rumbo_tiro, deseado, giro_c);
                        }
                        _ if designacion.is_none() => {
                            if auto && descanso_def.is_some() && lock_final.is_none() {
                                rest_motion = true;
                            } else {
                                // Punto sin IA: tracking pasivo (Δ del casco).
                                nuevo_rumbo = (rumbo_tiro + delta_casco).rem_euclid(rumbo::VUELTA);
                            }
                        }
                        _ => {}
                    }
                    if rest_motion && !manual_vigente {
                        if let Some(descanso) = descanso_def {
                            nuevo_rumbo = aplicar_descanso_torreta(
                                descanso,
                                arco,
                                casco,
                                delta_casco,
                                rumbo_tiro,
                                &mut desc_dir,
                                &mut desc_pausa,
                            );
                        }
                    } else if retorno_due && !manual_vigente {
                        let centro_arco = arco.map(|(c, _)| c).unwrap_or(0);
                        let reposo = (casco + centro_arco).rem_euclid(rumbo::VUELTA);
                        nuevo_rumbo = rumbo::girar(rumbo_tiro, reposo, giro_c);
                        desc_dir = 0;
                        desc_pausa = 0;
                    } else {
                        desc_dir = 0;
                        desc_pausa = 0;
                    }
                    self.entidades[i].torretas[idx].rumbo = nuevo_rumbo;
                    {
                        let p = &mut self.entidades[i].torretas[idx];
                        p.ticks_sin_lock = ticks_sin_lock_local;
                        p.descanso_dir = desc_dir;
                        p.descanso_pausa = desc_pausa;
                        if p.manual_rumbo.is_some() {
                            if p.manual_ticks <= 1 {
                                p.manual_rumbo = None;
                                p.manual_ticks = 0;
                            } else {
                                p.manual_ticks -= 1;
                            }
                        }
                    }
                    match recarga {
                        Some(recarga) => {
                            // Instantáneo: se cobra aquí mismo, una sola
                            // vez, porque no pasa por `pendientes`.
                            if let Some((objetivo, danio, tipo, area, efectos, engendra, empuje_blanco)) = golpe {
                                if let Some(ataque_auto) =
                                    self.entidades[i].torretas[idx].ataque_efectivo()
                                {
                                    cobrar_ataque(&mut self.entidades[i], &ataque_auto);
                                }
                                self.entidades[i].torretas[idx].cooldown =
                                    recarga.saturating_sub(1);
                                // Solo el arma con `danio_max` consume
                                // su carga al disparar; sin el, la carga
                                // manual se retiene tras el disparo.
                                if consume_carga {
                                    self.entidades[i].torretas[idx].carga = 0;
                                }
                                golpes.push((
                                    cuerpo_id,
                                    objetivo,
                                    danio,
                                    tipo,
                                    area,
                                    efectos,
                                    engendra,
                                    empuje_blanco,
                                ));
                                // Instantáneo automático: el hecho viaja
                                // encolado hasta tras el loop (el mapa
                                // sigue prestado). El de proyectil se
                                // emite al resolver `pendientes`, para
                                // cubrir también el manual con torreta.
                                disparos_tick.push(cuerpo_id);
                            }
                            // Proyectil: `pendientes` revalida el costo y
                            // cobra+cadencia+carga al nacer la bala; así
                            // dos torretas del mismo tirador no gastan la
                            // misma munición dos veces.
                            if !plantilla.is_empty() {
                                let tipo_plantilla = self
                                    .plantillas_proy
                                    .iter()
                                    .find(|p| p.id == plantilla)
                                    .and_then(|p| p.canal.clone());
                                pendientes.push((
                                    cuerpo_id,
                                    plantilla,
                                    idx,
                                    lock_final,
                                    None,
                                    danio_tiro,
                                    tipo_plantilla,
                                    // Tiro a punto: el blanco va congelado
                                    // a la posición (ya predicha por la
                                    // torreta al apuntar); la predicción de
                                    // abajo no vuelve a moverlo este tick.
                                    lock_final
                                        .and_then(|id| pos_de.get(&id).copied())
                                        .map(|(x, y)| Pos::new(x, y)),
                                ));
                            }
                        }
                        None => {
                            self.entidades[i].torretas[idx].cooldown =
                                cooldown_tiro.saturating_sub(1);
                        }
                    }
                    self.entidades[i].torretas[idx].lock = lock_final;
                }
            }

            // 4) Integración por ejes con colisión. La pasabilidad es
            // del cuerpo: el terreno resuelve su máscara. En modo
            // pila se usa la tabla densa por dominios si ya está lista;
            // un cuerpo quieto no consulta colisión este tick.
            let pasa_densa = if vel != (0, 0) {
                match &pasa_guard_loop {
                    Some(g) => {
                        let dominios = self.entidades[i].dominios;
                        if dom_cache_loop != Some(dominios) {
                            dom_cache_loop = Some(dominios);
                            pasa_cache_loop = g.get(&dominios).map(|t| t.pasa.as_slice());
                        }
                        pasa_cache_loop
                    }
                    None => None,
                }
            } else {
                None
            };
            let terreno = Terreno {
                mapa: self.mapa.as_ref(),
                casillas: &self.casillas,
                tile_pasa: &self.tile_pasa,
                tile_vista: &self.tile_vista,
                pasa_densa,
            };
            let y_fija = self.entidades[i].pos.y;
            let desde_x = self.entidades[i].pos.x;
            let hasta_x = sat_i32(desde_x as i64 + vel.0 as i64);
            let mut bloqueo_ejes = 0u8;
            if mapa.is_some() && vel.0 != 0 {
                match cruce_bloqueado(
                    &terreno,
                    self.entidades[i].dominios,
                    y_fija,
                    desde_x,
                    hasta_x,
                    true,
                    radio_efectiva as i32,
                ) {
                    Some(limite) => {
                        self.entidades[i].pos.x = limite;
                        self.entidades[i].vel.0 = 0;
                        bloqueo_ejes |= 1;
                    }
                    None => self.entidades[i].pos.x = hasta_x,
                }
            } else {
                self.entidades[i].pos.x = hasta_x;
            }
            let x_fija = self.entidades[i].pos.x;
            let desde_y = self.entidades[i].pos.y;
            let hasta_y = sat_i32(desde_y as i64 + vel.1 as i64);
            if mapa.is_some() && vel.1 != 0 {
                match cruce_bloqueado(
                    &terreno,
                    self.entidades[i].dominios,
                    x_fija,
                    desde_y,
                    hasta_y,
                    false,
                    radio_efectiva as i32,
                ) {
                    Some(limite) => {
                        self.entidades[i].pos.y = limite;
                        self.entidades[i].vel.1 = 0;
                        bloqueo_ejes |= 2;
                    }
                    None => self.entidades[i].pos.y = hasta_y,
                }
            } else {
                self.entidades[i].pos.y = hasta_y;
            }
            self.entidades[i].bloqueo_ejes = bloqueo_ejes;
            if era_anclado && self.entidades[i].pos != pos_antes {
                anclado_movido = true;
            }
        }
        drop(pasa_guard_loop);
        cubos.devolver(&mut scratch.cubos_pool);
        if anclado_movido {
            // Una plataforma anclada se movió: los campos la daban
            // por terreno en su celda vieja.
            self.campos_epoch = self.campos_epoch.wrapping_add(1);
            self.anclas_epoch = self.anclas_epoch.wrapping_add(1);
        }

                // 5) Separación por solape (en MVS-R el
                // reparto usa `masa` opcional, default 1): el
        // vector de empuje se resuelve desde la posición original de
        // todos los cuerpos (índice i/j fija el orden) y se aplica por
        // eje con el mismo clamp contra el mapa que la integración
        // normal — los muros limitan TODO movimiento, incluido el
        // que nace del solape.
        //
        // Un cuerpo anclado no se mueve por el solape: el empuje
        // entero lo carga el otro (base fija del TD — sin esto, la
        // oleada empujaba al cristal y la base "huía" del ataque).
        let n = self.entidades.len();
        // Separación por solape con snapshot caliente compacto (32 B por
        // cuerpo) y malla enlazada reutilizada entre ticks: el bucle de
        // pares lee vecinos al azar y tocar `Entidad` (840 B) por par
        // castigaba la caché; la malla solo limpia las celdas ocupadas
        // (sin el `memset` de ~1 MB/tick de la malla densa).
        scratch.sep.resize(n, CuerpoSep::default());
        let mut radio_max = 0i64;
        let mut min_x = i64::MAX;
        let mut max_x = i64::MIN;
        let mut min_y = i64::MAX;
        let mut max_y = i64::MIN;
        let mut activos = 0usize;
        for (i, e) in self.entidades.iter().enumerate() {
            let r = self.radio_efectiva(e) as i64;
            let activo =
                !matches!(e.ubicacion, Ubicacion::DentroDe(_)) && !e.traspasable;
            scratch.sep[i] = CuerpoSep {
                x: e.pos.x,
                y: e.pos.y,
                vx: e.vel.0,
                vy: e.vel.1,
                anclado: e.anclado,
                activo,
                masa: e.masa,
                radio: r,
            };
            if !activo {
                continue;
            }
            radio_max = radio_max.max(r);
            let x = e.pos.x as i64;
            let y = e.pos.y as i64;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            activos += 1;
        }
        // Lado en potencia de dos (mismo tope que antes, redondeado
        // hacia arriba): el paso a celda es un shift aritmético en vez
        // de `div_euclid` por cuerpo (4 divisiones i64 por cuerpo y
        // paso en la partición) y conserva el piso para negativos.
        let base_lado = (radio_max * 3 / 4).max(1024) as u64;
        let mut lado_cubo: i64 = base_lado.next_power_of_two().min(1 << 30) as i64;
        let mut min_cx = 0i64;
        let mut max_cx = 0i64;
        let mut min_cy = 0i64;
        let mut max_cy = 0i64;
        if activos > 0 {
            loop {
                let shift = lado_cubo.trailing_zeros();
                min_cx = min_x >> shift;
                max_cx = max_x >> shift;
                min_cy = min_y >> shift;
                max_cy = max_y >> shift;
                let cols = (max_cx - min_cx + 1) as usize;
                let fils = (max_cy - min_cy + 1) as usize;
                if cols.saturating_mul(fils) <= 262_144 || lado_cubo >= (1i64 << 30) {
                    break;
                }
                lado_cubo *= 2;
            }
        }
        let shift = lado_cubo.trailing_zeros();
        // Rejilla con origen fijo del mapa cuando los cuerpos caben en
        // él: la geometría queda estable entre ticks y la limpieza toca
        // solo las celdas ocupadas. Sin mapa (o con cuerpos fuera) se usa
        // la caja de los activos, que puede cambiar de geometría.
        let mut origen_x = 0i64;
        let mut origen_y = 0i64;
        let mut columnas = 0usize;
        let mut filas = 0usize;
        if activos > 0 {
            let mut absoluto = false;
            if let Some(m) = mapa {
                let cols = (((m.ancho() as i64) * 1024 - 1) >> shift) + 1;
                let fils = (((m.alto() as i64) * 1024 - 1) >> shift) + 1;
                let total = cols.saturating_mul(fils) as usize;
                if total <= 262_144
                    && min_cx >= 0
                    && min_cy >= 0
                    && max_cx < cols
                    && max_cy < fils
                {
                    columnas = cols as usize;
                    filas = fils as usize;
                    absoluto = true;
                }
            }
            if !absoluto {
                origen_x = min_cx;
                origen_y = min_cy;
                columnas = (max_cx - min_cx + 1) as usize;
                filas = (max_cy - min_cy + 1) as usize;
            }
        }
        let total_celdas = columnas * filas;
        let geom = (shift, columnas, filas, origen_x, origen_y);
        if scratch.sep_geom == Some(geom) && scratch.sep_cabezas.len() == total_celdas {
            for &c in &scratch.sep_toca {
                scratch.sep_cabezas[c as usize] = u32::MAX;
                scratch.sep_radios[c as usize] = 0;
            }
        } else {
            scratch.sep_cabezas.clear();
            scratch.sep_cabezas.resize(total_celdas, u32::MAX);
            scratch.sep_radios.clear();
            scratch.sep_radios.resize(total_celdas, 0);
        }
        scratch.sep_toca.clear();
        scratch.sep_geom = Some(geom);
        scratch.sep_siguiente.resize(n, u32::MAX);
        if activos > 0 {
            for (idx, sep) in scratch.sep.iter().enumerate().rev() {
                // El pasajero no empuja ni es empujado: va con el casco.
                if !sep.activo {
                    continue;
                }
                let cx = ((sep.x as i64) >> shift) - origen_x;
                let cy = ((sep.y as i64) >> shift) - origen_y;
                let celda = cy as usize * columnas + cx as usize;
                scratch.sep_siguiente[idx] = scratch.sep_cabezas[celda];
                if scratch.sep_cabezas[celda] == u32::MAX {
                    scratch.sep_toca.push(celda as u32);
                }
                scratch.sep_cabezas[celda] = idx as u32;
                let r = sep.radio as u32;
                if r > scratch.sep_radios[celda] {
                    scratch.sep_radios[celda] = r;
                }
            }
        }
        scratch.sep_empuje.clear();
        scratch.sep_empuje.resize(n, (0i64, 0i64));
        if activos > 0 {
            separar_rango_con_cursor(
                0,
                n,
                &scratch.sep,
                &mut scratch.sep_cabezas,
                &scratch.sep_siguiente,
                &scratch.sep_radios,
                radio_max,
                lado_cubo,
                shift,
                origen_x,
                origen_y,
                columnas,
                filas,
                &mut scratch.sep_empuje,
            );
        }
        // Tope de empuje por tick: sin el, una multitud que converge
        // a un punto (embarcar, cuellos de botella) suma los empujes
        // de todos los vecinos y dispara a las unidades a miles de
        // unidades por tick, mas rapido que su propia marcha. El
        // exceso de solape se resuelve en los ticks siguientes.
        for i in 0..n {
            let (ex, ey) = scratch.sep_empuje[i];
            let sep = scratch.sep[i];
            let vx = sep.vx as i64;
            let vy = sep.vy as i64;
            let vel_mag = super::isqrt(vx * vx + vy * vy);
            let lim = vel_mag.max(256);
            let mag2 = ex * ex + ey * ey;
            if mag2 > lim * lim {
                let mag = super::isqrt(mag2).max(1);
                scratch.sep_empuje[i] = (ex * lim / mag, ey * lim / mag);
            }
        }
        let mut anclado_confinado = false;
        {
            let pasa_guard = if mapa.is_some() {
                Some(self.pasa_tablas.borrow())
            } else {
                None
            };
            let mut dom_cache: Option<u64> = None;
            let mut pasa_cache: Option<&[bool]> = None;
            let max_x_mapa = mapa.map(|m| m.ancho() as i64 * 1024 - 1);
            let max_y_mapa = mapa.map(|m| m.alto() as i64 * 1024 - 1);
            for i in 0..n {
                let (ex, ey) = scratch.sep_empuje[i];
                if ex != 0 || ey != 0 {
                    let dominios = self.entidades[i].dominios;
                    let pasa_densa = match &pasa_guard {
                        Some(g) => {
                            if dom_cache != Some(dominios) {
                                dom_cache = Some(dominios);
                                pasa_cache = g.get(&dominios).map(|t| t.pasa.as_slice());
                            }
                            pasa_cache
                        }
                        None => None,
                    };
                    let terreno = Terreno {
                        mapa,
                        casillas: &self.casillas,
                        tile_pasa: &self.tile_pasa,
                        tile_vista: &self.tile_vista,
                        pasa_densa,
                    };
                    let radio = scratch.sep[i].radio as i32;
                    if ex != 0 {
                        if mapa.is_some() {
                            let y_fija = self.entidades[i].pos.y;
                            let desde_x = self.entidades[i].pos.x;
                            let hasta_x = sat_i32(desde_x as i64 + ex);
                            self.entidades[i].pos.x = match cruce_bloqueado(
                                &terreno,
                                dominios,
                                y_fija,
                                desde_x,
                                hasta_x,
                                true,
                                radio,
                            ) {
                                Some(limite) => limite,
                                None => hasta_x,
                            };
                        } else {
                            self.entidades[i].pos.x =
                                sat_i32(self.entidades[i].pos.x as i64 + ex);
                        }
                    }
                    if ey != 0 {
                        if mapa.is_some() {
                            let x_fija = self.entidades[i].pos.x;
                            let desde_y = self.entidades[i].pos.y;
                            let hasta_y = sat_i32(desde_y as i64 + ey);
                            self.entidades[i].pos.y = match cruce_bloqueado(
                                &terreno,
                                dominios,
                                x_fija,
                                desde_y,
                                hasta_y,
                                false,
                                radio,
                            ) {
                                Some(limite) => limite,
                                None => hasta_y,
                            };
                        } else {
                            self.entidades[i].pos.y =
                                sat_i32(self.entidades[i].pos.y as i64 + ey);
                        }
                    }
                }
                // Confinamiento al interior del mapa (los muros son el borde).
                if let (Some(max_x), Some(max_y)) = (max_x_mapa, max_y_mapa) {
                    let r = scratch.sep[i].radio;
                    let entidad = &mut self.entidades[i];
                    let antes = entidad.pos;
                    entidad.pos.x = entidad
                        .pos
                        .x
                        .clamp(r as i32, (max_x - r) as i32)
                        .clamp(0, i32::MAX);
                    entidad.pos.y = entidad
                        .pos
                        .y
                        .clamp(r as i32, (max_y - r) as i32)
                        .clamp(0, i32::MAX);
                    if entidad.anclado && entidad.pos != antes {
                        anclado_confinado = true;
                    }
                }
            }
        }
        if anclado_confinado {
            // El clamp movió un anclado (p. ej. cambió su radio
            // efectivo): los campos lo daban por terreno en la
            // celda vieja.
            self.invalidar_anclados();
        }

        for tirador in disparos_tick {
            self.emitir_hecho(Hecho::Disparo { tirador });
        }

        // Golpes instantáneos de la IA: daño + evento visual + efectos.
        for (actor, objetivo, danio, tipo, area, efectos, engendra, empuje_blanco) in golpes {
            self.golpe_instantaneo_con_area(
                actor,
                objetivo,
                danio,
                tipo.as_deref(),
                area,
                &efectos,
                empuje_blanco,
            );
            if let Some(def) = engendra {
                self.engendrar_junto_a(actor, &def);
            }
        }

        // 5.5) Fuego indexado diferido (6c-2): la orden se encoló
        // antes del giro y se resuelve aquí — el cañón nace de la
        // posición asentada con su rumbo fresco y la bala vuela este
        // mismo tick (la fase 6 la mueve). Falta de entidad/plantilla
        // o índice inválido: orden ignorada (determinista).
        let mut recargas: Vec<(Id, usize, u32)> = Vec::new();
        for (dueño, def, idx, target, rumbo_orden, danio, tipo, blanco) in pendientes {
            let Some(origen_idx) = self.indice_por_id(dueño) else {
                continue;
            };
            let Some(&plantilla_idx) = plantillas_idx.get(def.as_str()) else {
                continue;
            };
            let origen = &self.entidades[origen_idx];
            let plantilla = &self.plantillas_proy[plantilla_idx];
            let vel_lanzador = origen.vel;
            if idx >= origen.torretas.len() {
                continue;
            }
            let punto = &origen.torretas[idx];
            let ataque_ref = punto.ataque.as_ref();
            let tiene_ataque = ataque_ref.is_some();
            let alcance_torreta = ataque_ref.map_or(
                plantilla.vel as i64 * plantilla.ttl as i64,
                |ataque| ataque.alcance as i64,
            );
            let empuje = ataque_ref.map_or(0, |ataque| ataque.empuje_tirador);
            let dominios_ataque = ataque_ref.and_then(|ataque| ataque.dominios_ataque);
            let politica_blanco = ataque_ref
                .map(|ataque| ataque.politica_blanco)
                .unwrap_or(PoliticaBlanco::Hostiles);
            let cadencia_cobro = ataque_ref.map(|ataque| ataque.cadencia);
            let coste = ataque_ref
                .map(|ataque| crate::mundo::CosteDisparo::de(ataque))
                .unwrap_or_default();
            let consume_carga = ataque_ref
                .and_then(|ataque| ataque.carga.as_ref())
                .is_some_and(|carga| carga.danio_max.is_some());
            // Revalida el costo en el punto de cobro: varias torretas u
            // órdenes del mismo tirador encoladas en el mismo tick compiten
            // por el mismo saldo; la segunda ya no dispara si no alcanza.
            if let Some(ataque) = ataque_ref
                && !crate::mundo::puede_pagar_ataque(origen, ataque)
            {
                continue;
            }
            // Con designación activa el tiro va al blanco
            // designado: exige que la torreta lo tenga validado este tick
            // y toma la posición del blanco al disparar.
            // Con designación activa el `Disparo` histórico exige que la
            // torreta tenga validado al designado este tick. El
            // `DisparoDirigido` (rumbo_orden Some) no pasa por ese gate:
            // su dirección de nacimiento es el rumbo de la orden y la
            // designación solo alimenta target/guía.
            let dirigido = rumbo_orden.is_some();
            let designacion = origen.designacion;
            if !dirigido
                && let Some(desig) = designacion
                && origen.torretas[idx].lock != Some(desig)
            {
                continue;
            }
            let target = designacion.or(target);
            let blanco = if let Some(desig) = designacion {
                self.entidades
                    .iter()
                    .find(|e| e.id == desig)
                    .map(|e| Pos::new(e.pos.x, e.pos.y))
            } else {
                blanco
            };
            // `DisparoDirigido` manda su rumbo aunque la IA de la torreta
            // haya re-apuntado este tick: ni el cañón ni una designación
            // persistente pisan la dirección de nacimiento. La IA empuja
            // `None` y conserva el rumbo del cañón (la designación solo
            // alimenta el `target` del guiado en vuelo).
            let dir = match rumbo_orden {
                Some((dx, dy)) => rumbo::angulo(dx as i64, dy as i64),
                None => punto.rumbo,
            };
            let pos = nacimiento_punto(
                origen.pos.x as i64,
                origen.pos.y as i64,
                origen.rumbo,
                dir,
                punto.offset,
                punto.canon,
            );
            // Punto de llegada: con blanco fijado por la IA es
            // ese blanco (o su intercepto exacto si la torreta tiene
            // `predecir`, cayendo a la posición actual sin solución);
            // sin él (orden manual a rumbo) cae a alcance de la
            // torreta sobre el rumbo de salida — sin alcance
            // declarado, a `vel × ttl` del nacimiento. La dispersión
            // desplaza el punto y la de velocidad la magnitud inicial.
            let escala = escala_para(origen, &plantilla);
            let destino_punto = if plantilla.punto_llegada {
                let crudo = match blanco {
                    Some(blanco) => {
                        if punto.predecir {
                            let vel_blanco = target
                                .and_then(|tid| self.indice_por_id(tid))
                                .and_then(|idx| self.entidades.get(idx))
                                .map(|e| e.vel)
                                .unwrap_or((0, 0));
                            predecir_impacto(pos, plantilla.vel, blanco, vel_blanco)
                                .unwrap_or(blanco)
                        } else {
                            blanco
                        }
                    }
                    None => {
                        // Orden manual dirigida: la magnitud de su vector
                        // es la distancia al punto buscado (tope: el
                        // alcance de la torreta); la IA sin rumbo usa el
                        // alcance completo como hasta ahora.
                        let alcance = match rumbo_orden {
                            Some((dx, dy)) => {
                                let mag = isqrt(
                                    (dx as i64) * (dx as i64)
                                        + (dy as i64) * (dy as i64),
                                );
                                if mag > 0 {
                                    mag.min(alcance_torreta)
                                } else {
                                    alcance_torreta
                                }
                            }
                            None => alcance_torreta,
                        };
                        punto_a_rumbo(pos, dir, alcance)
                    }
                };
                Some(desplazar_disperso(
                    &mut self.rng,
                    crudo,
                    plantilla.dispersion,
                    escala,
                ))
            } else {
                None
            };
            // Cono angular: rota la salida en tiro directo;
            // con punto de llegada queda inerte (manda el disco, y el
            // faro rechaza la mezcla en manifiestos).
            let dir = if plantilla.punto_llegada {
                dir
            } else {
                giro_disperso(&mut self.rng, dir, plantilla.dispersion_angulo, escala)
            };
            let (cx, cy) = rumbo::vector(dir);
            let ini_base = plantilla.vel_inicial.unwrap_or(plantilla.vel);
            let ini = magnitud_dispersa(&mut self.rng, ini_base, plantilla.dispersion_vel) as i64;
            let ini =
                magnitud_con_herencia(dir, ini, plantilla.hereda_velocidad, vel_lanzador);
            let ini = if ini == 0 && plantilla.acel > 0 {
                plantilla.acel.min(plantilla.vel) as i64
            } else {
                ini
            };
            // La XY sale siempre del rumbo del cañón.
            let vel = (
                ((cx as i64 * ini) / 1024) as i32,
                ((cy as i64 * ini) / 1024) as i32,
            );
            let bando_dueño = origen.bando.clone();
            self.proyectiles.push(Proyectil {
                def_id: def,
                pos,
                origen: Some(pos),
                vel,
                danio,
                canal: tipo,
                ttl: plantilla.ttl,
                radio: plantilla.radio,
                dueño: Some(dueño),
                bando_dueño,
                target,
                dominios_ataque,
                politica_blanco,
                efectos: plantilla.efectos.clone(),
                destino: destino_punto,
                rebotes_restantes: plantilla.rebotes,
                empuje_blanco: plantilla.empuje_blanco,
                detona_al_impactar: plantilla
                    .al_expirar
                    .as_ref()
                    .is_some_and(|area| area.detona_al_impactar),
            });
            aplicar_empuje(self, dueño, dir, empuje);
            if tiene_ataque
                && let Some(idx_ent) = self.indice_por_id(dueño)
            {
                let entidad = &mut self.entidades[idx_ent];
                coste.cobrar(&mut entidad.vars, &mut entidad.contenedores);
            }
            if consume_carga {
                cargas_disparadas.push((dueño, idx));
            }
            if let Some(cadencia) = cadencia_cobro {
                recargas.push((dueño, idx, cadencia));
            }
            self.emitir_hecho(Hecho::Disparo { tirador: dueño });
        }
        for (id, torreta, cadencia) in recargas.into_iter().chain(recargas_manuales) {
            if let Some(idx) = self.indice_por_id(id)
                && let Some(punto) = self.entidades[idx].torretas.get_mut(torreta)
            {
                punto.cooldown = cadencia.saturating_sub(1);
            }
        }
        for (id, torreta) in cargas_disparadas {
            if let Some(idx) = self.indice_por_id(id)
                && let Some(punto) = self.entidades[idx].torretas.get_mut(torreta)
            {
                punto.carga = 0;
            }
        }

        // Invariante (documental, no afirmada en el hot-path): tras
        // paso(), ningún cuerpo solapa una celda sólida (muros limitan
        // todo el movimiento, push incluido). La invariante se exige
        // en los tests de arena al mapa (celda_solida_bajo_circulo): aquí el
        // contrato es físico; el motor no interrumpe gameplay si una
        // situación imposible aparece (GM corrupto).

                // 6) Proyectiles: integración + TTL + paredes + colisión con cuerpos.
        // A 1) todos se mueven; a 2) a 0 se despawnan; antes de vida
        // útil, el impacto con cuerpo gana al timer (orden determinista:
        // primero proyectil, luego víctima por menor índice).

        // Guiado (perseguidor + predict): si la def trae
        // `guiado` y la bala fijó su `target`, la vel vira hacia el
        // intercepto predicho (posición + velocidad del blanco ×
        // distancia/vel_tope) al ritmo de la def (conservación de
        // magnitud, girar del rumbo). El target ausente (muerto)
        // vuelve al balístico: sigue inercial.
        let guias: Vec<(usize, i32, (i64, i64))> = self
            .proyectiles
            .iter()
            .enumerate()
            .filter_map(|(idx, proyectil)| {
                let plantilla = *plantillas_idx.get(proyectil.def_id.as_str())?;
                let plantilla = &self.plantillas_proy[plantilla];
                // Tiro a punto: el punto no se mueve; el guiado a la
                // entidad queda apagado y la trayectoria es la de salida.
                if plantilla.punto_llegada {
                    return None;
                }
                let guiado = plantilla.guiado?;
                let target_id = proyectil.target?;
                let objetivo = self
                    .indice_por_id(target_id)
                    .and_then(|i| self.entidades.get(i))?;
                // Predict: intercepto estimado con la
                // velocidad tope de la def como denominador del
                // tiempo de vuelo — con rampa subestima al
                // principio y converge al acelerar.
                let (dx, dy) = (
                    objetivo.pos.x as i64 - proyectil.pos.x as i64,
                    objetivo.pos.y as i64 - proyectil.pos.y as i64,
                );
                let destino = if plantilla.vel > 0 {
                    let dist = isqrt(dx * dx + dy * dy);
                    (
                        objetivo.pos.x as i64 + objetivo.vel.0 as i64 * dist / plantilla.vel as i64,
                        objetivo.pos.y as i64 + objetivo.vel.1 as i64 * dist / plantilla.vel as i64,
                    )
                } else {
                    (objetivo.pos.x as i64, objetivo.pos.y as i64)
                };
                Some((idx, guiado, destino))
            })
            .collect();
        for (idx, guiado, destino) in guias {
            let proyectil = &mut self.proyectiles[idx];
            let (vx, vy) = (proyectil.vel.0 as i64, proyectil.vel.1 as i64);
            let mag_xy = isqrt(vx * vx + vy * vy);
            if mag_xy == 0 {
                continue;
            }
            let (dx, dy) = (
                destino.0 - proyectil.pos.x as i64,
                destino.1 - proyectil.pos.y as i64,
            );
            let vel_dir = rumbo::angulo(vx, vy);
            let deseado = rumbo::angulo(dx, dy);
            let nuevo = rumbo::girar(vel_dir, deseado, guiado);
            let (cos, sin) = rumbo::vector(nuevo);
            proyectil.vel = (
                sat_i32(cos as i64 * mag_xy / 1024),
                sat_i32(sin as i64 * mag_xy / 1024),
            );
        }
        // Rampa (opt-in por def): la magnitud crece `acel` por
        // tick hasta topar en `vel`, en la dirección ya girada por
        // el guiado. Sin `acel` el vuelo conserva su magnitud.
        for proyectil in &mut self.proyectiles {
            let Some(&idx) = plantillas_idx.get(proyectil.def_id.as_str()) else {
                continue;
            };
            let (acel, tope, ttl_plantilla, nace_en_cero) = {
                let p = &self.plantillas_proy[idx];
                (
                    p.acel,
                    p.vel,
                    p.ttl,
                    p.vel_inicial == Some(0) && p.hereda_velocidad == 0,
                )
            };
            if acel <= 0 {
                continue;
            }
            // `vel_inicial: 0`: el nacimiento ya sembró el primer paso
            // de `acel` en el rumbo del disparo; no se suma dos veces en
            // el tick de nacimiento.
            if nace_en_cero && proyectil.ttl == ttl_plantilla {
                continue;
            }
            let mag = isqrt(
                proyectil.vel.0 as i64 * proyectil.vel.0 as i64
                    + proyectil.vel.1 as i64 * proyectil.vel.1 as i64,
            );
            if mag > 0 && mag < tope as i64 {
                let nueva = (mag + acel as i64).min(tope as i64);
                proyectil.vel = (
                    sat_i32(proyectil.vel.0 as i64 * nueva / mag),
                    sat_i32(proyectil.vel.1 as i64 * nueva / mag),
                );
            }
        }
        // Inercia: la def del proyectil declara `fric` y el
        // motor usa la misma `aplicar_friccion` que los cuerpos. Sin
        // `fric` (0) el vuelo queda idéntico al corpus anterior.
        for proyectil in &mut self.proyectiles {
            let fric = plantillas_idx
                .get(proyectil.def_id.as_str())
                .map(|&i| self.plantillas_proy[i].fric)
                .unwrap_or(0);
            proyectil.vel = aplicar_friccion(proyectil.vel, fric);
        }
        // Trayectoria previa para la colisión barrida:
        // el paso del proyectil este tick contra el círculo de cada
        // cuerpo — sin esto, un proyectil rápido "tunelaba" al
        // estilo de la flecha de 4096 u/tick contra un cofre de 505.
        let poses_previas: Vec<(i32, i32)> = self
            .proyectiles
            .iter()
            .map(|p| (p.pos.x, p.pos.y))
            .collect();
        for proyectil in &mut self.proyectiles {
            proyectil.pos.desplazar(proyectil.vel.0, proyectil.vel.1);
            proyectil.ttl -= 1;
        }

        // Barrido ordenado por trayectoria: con pasos de varias
        // celdas (bala rápida), cuerpo y muro del mismo tick se
        // ordenan por la fracción del segmento donde aparecen. El
        // primer cuerpo en la línea se lleva el impacto; un muro
        // delante de él lo tapa.
        let mut impactos: Vec<(usize, usize, i64)> = Vec::new();
        // El radio efectivo puede cambiar por el empuje/confinamiento
        // (modificadores de tile) o por golpes de área de este tick: el
        // máximo para la bbox se recalcula al construir la rejilla.
        let radio_max_proy = if self.proyectiles.is_empty() {
            0
        } else {
            self.entidades
                .iter()
                .map(|e| self.radio_efectiva(e) as i64)
                .max()
                .unwrap_or(0)
        };
        let rejilla_proy = if self.proyectiles.is_empty() {
            None
        } else {
            RejillaProyectiles::nueva(&self.entidades, radio_max_proy)
        };
        let mut candidatos_proy: Vec<usize> = Vec::new();
        for (p_idx, proyectil) in self.proyectiles.iter().enumerate() {
            // Colisión declarada: `todo` = toda víctima menos
            // su dueño; `solo_objetivo` = solo su presa (o nadie, si ya
            // no la tiene); `ninguna` = transparente a todos.
            let (colision, granada) = plantillas_idx
                .get(proyectil.def_id.as_str())
                .map(|&i| {
                    let p = &self.plantillas_proy[i];
                    (p.colision, p.rebotes > 0 && p.al_expirar.is_some())
                })
                .unwrap_or((Colision::Todo, false));
            if granada
                || colision == Colision::Ninguna
                || (colision == Colision::SoloObjetivo && proyectil.target.is_none())
            {
                continue;
            }
            // v67+: el bando del tirador viaja con la bala; si el dueño
            // murió sigue decidiendo la relación de equipo. Saves v≤66
            // sin instantánea caen al dueño vivo (comportamiento viejo).
            let bando_dueño = proyectil.bando_dueño.as_deref().or_else(|| {
                proyectil.dueño.and_then(|id| {
                    self.indice_por_id(id)
                        .and_then(|idx| self.entidades.get(idx))
                        .and_then(|e| e.bando.as_deref())
                })
            });
            let mut mejor: Option<usize> = None;
            let mut entrada_mejor = i64::MAX;
            let mut dist_mejor = i64::MAX;
            macro_rules! probar_candidato {
                ($e_idx:expr) => {{
                    let e_idx = $e_idx;
                    let entidad = &self.entidades[e_idx];
                    // El pasajero suspendido no es blanco de proyectiles:
                    // la bala pasa al casco que lo contiene. Un cuerpo
                    // sin `colision_proyectiles` deja pasar la bala.
                    if matches!(entidad.ubicacion, Ubicacion::DentroDe(_))
                        || !entidad.colision_proyectiles
                    {
                        continue;
                    }
                    if proyectil.dueño == Some(entidad.id) {
                        // El dueño es inmune a sus propias balas; v4 sin
                        // dueño no excluye a nadie.
                        continue;
                    }
                    if !self.admite_bando_ataque(
                        proyectil.politica_blanco,
                        bando_dueño,
                        entidad.bando.as_deref(),
                    ) {
                        continue;
                    }
                    if colision == Colision::SoloObjetivo
                        && proyectil.target != Some(entidad.id)
                    {
                        continue;
                    }
                    // El arma no daña otros dominios: el cuerpo fuera de
                    // la máscara es transparente para esta bala.
                    if !admite_dominio_ataque(proyectil.dominios_ataque, entidad.dominios) {
                        continue;
                    }
                    let (px, py) = poses_previas[p_idx];
                    let radio_total =
                        proyectil.radio as i64 + self.radio_efectiva(entidad) as i64;
                    if let Some(entrada) = entrada_segmento_circulo(
                        (px as i64, py as i64),
                        (proyectil.pos.x as i64, proyectil.pos.y as i64),
                        (entidad.pos.x as i64, entidad.pos.y as i64),
                        radio_total,
                    ) {
                        if entrada <= entrada_mejor {
                            let dist = distancia_segmento_punto(
                                (px as i64, py as i64),
                                (proyectil.pos.x as i64, proyectil.pos.y as i64),
                                (entidad.pos.x as i64, entidad.pos.y as i64),
                            );
                            if entrada < entrada_mejor || dist < dist_mejor {
                                entrada_mejor = entrada;
                                dist_mejor = dist;
                                mejor = Some(e_idx);
                            }
                        }
                    }
                }};
            }
            if let Some(rejilla) = &rejilla_proy {
                let (px, py) = poses_previas[p_idx];
                let expansion = proyectil.radio as i64 + radio_max_proy;
                let min_x = (px as i64).min(proyectil.pos.x as i64) - expansion;
                let max_x = (px as i64).max(proyectil.pos.x as i64) + expansion;
                let min_y = (py as i64).min(proyectil.pos.y as i64) - expansion;
                let max_y = (py as i64).max(proyectil.pos.y as i64) + expansion;
                rejilla.candidatos_bbox(min_x, min_y, max_x, max_y, &mut candidatos_proy);
                for &e_idx in &candidatos_proy {
                    probar_candidato!(e_idx);
                }
            } else {
                for e_idx in 0..self.entidades.len() {
                    probar_candidato!(e_idx);
                }
            }
            if let Some(e_idx) = mejor {
                impactos.push((p_idx, e_idx, entrada_mejor));
            }
        }

        // Muros del mismo barrido, con su fracción de trayectoria:
        // se calculan antes de aplicar daño para que un muro delante
        // del cuerpo tape el tiro (sin quitar balas del vector
        // todavía: los índices siguen alineados).
        let mut choques: Vec<(usize, (i32, i32), i64)> = Vec::new();
        if let Some(mapa) = self.mapa.as_ref() {
            for (i, p) in self.proyectiles.iter().enumerate() {
                let colision = plantillas_idx
                    .get(p.def_id.as_str())
                    .map(|&i| self.plantillas_proy[i].colision)
                    .unwrap_or_default();
                // Los muros solo detienen a `todo`: `solo_objetivo`
                // y `ninguna` son transparentes (visión).
                if colision != Colision::Todo {
                    continue;
                }
                let (px, py) = poses_previas[i];
                let desde = Pos::new(px, py);
                // Radio 0 actúa como punto: el muestreo de muro usa una
                // extensión mínima de 1 para no atravesar sólidos.
                if let Some((celda, t)) =
                    celda_solida_en_trayecto_t_en(mapa, &desde, &p.pos, p.radio.max(1))
                {
                    choques.push((i, celda, t));
                }
            }
        }
        // El desenlace es lo primero en la trayectoria: muro delante
        // cancela el impacto de cuerpo; cuerpo delante cancela el
        // choque (y su `al_impactar`).
        impactos.retain(|(p_idx, _, entrada)| {
            !choques
                .iter()
                .any(|(i, _, t)| i == p_idx && t < entrada)
        });
        choques.retain(|(i, _, t)| {
            !impactos
                .iter()
                .any(|(p_idx, _, entrada)| p_idx == i && entrada <= t)
        });

        // Rebotes opt-in: el muro refleja la velocidad (3/4) y consume un
        // rebote; la granada temporizada atraviesa cuerpos y, agotados
        // los rebotes, se detiene en el muro esperando el TTL. Sin
        // rebotes nada de esto corre y el muro destruye como siempre.
        let mut choques_destructivos: Vec<(usize, (i32, i32), i64)> = Vec::new();
        for (i, celda, t) in choques.drain(..) {
            let Some(&plantilla_idx) = plantillas_idx.get(self.proyectiles[i].def_id.as_str())
            else {
                choques_destructivos.push((i, celda, t));
                continue;
            };
            let (rebotes, granada) = {
                let p = &self.plantillas_proy[plantilla_idx];
                (p.rebotes, p.al_expirar.is_some())
            };
            if rebotes == 0 {
                choques_destructivos.push((i, celda, t));
                continue;
            }
            let quedan = self.proyectiles[i].rebotes_restantes;
            let prev = poses_previas[i];
            if quedan > 0 {
                let vel = velocidad_rebotada(
                    self.proyectiles[i].vel,
                    Pos::new(prev.0, prev.1),
                    celda,
                );
                let proyectil = &mut self.proyectiles[i];
                proyectil.pos = Pos::new(prev.0, prev.1);
                proyectil.vel = vel;
                proyectil.rebotes_restantes -= 1;
                if !granada && proyectil.danio > 0 {
                    proyectil.danio = sat_i32((proyectil.danio as i64 * 3 / 4).max(1));
                }
            } else if granada {
                let proyectil = &mut self.proyectiles[i];
                proyectil.pos = Pos::new(prev.0, prev.1);
                proyectil.vel = (0, 0);
            } else {
                choques_destructivos.push((i, celda, t));
            }
        }
        let choques = choques_destructivos;

        let mut danio: HashMap<usize, i32> = HashMap::new();
        let mut agresor: HashMap<usize, Option<Id>> = HashMap::new();
        let mut replicas_exposicion: Vec<(Id, i32, Option<Id>, Option<String>)> = Vec::new();
        let mut impactos_efectos: Vec<(Id, Vec<EfectoDef>, Option<Id>)> = Vec::new();
        let mut impactos_empuje: Vec<(Id, Pos, i32)> = Vec::new();
        let mut proyectiles_destruidos: HashSet<usize> = HashSet::new();
        let mut indices_explosion: Vec<usize> = Vec::new();
        let mut explosiones: Vec<ExplosionPendiente> = Vec::new();

        // `detona_al_impactar`: un choque contra muro detona el área en
        // el punto de impacto y consume la bala (sin `al_impactar` ni
        // fuse posterior). Los rebotes lo excluyen en el faro; se
        // revalida aquí para saves manipulados.
        for (i, _, t) in &choques {
            let proyecto = &self.proyectiles[*i];
            let Some(&plantilla_idx) = plantillas_idx.get(proyecto.def_id.as_str()) else {
                continue;
            };
            let plantilla = &self.plantillas_proy[plantilla_idx];
            if plantilla.rebotes != 0 {
                continue;
            }
            let Some(area) = plantilla.al_expirar.clone() else {
                continue;
            };
            if !(proyecto.detona_al_impactar || area.detona_al_impactar) {
                continue;
            }
            if !proyectiles_destruidos.insert(*i) {
                continue;
            }
            let Some(mapa) = self.mapa.as_ref() else {
                continue;
            };
            let centro = centro_impacto_muro(mapa, poses_previas[*i], proyecto.pos, *t);
            explosiones.push(self.explosion_de_proyectil(proyecto, plantilla, area, centro));
        }

        for (p_idx, e_idx, entrada) in impactos {
            // El hecho se emite una vez por impacto; el agresor del
            // desenlace (si muere) es el primero del tick, no el último
            // azaroso de un mapa.
            let (
                agresor_id,
                cantidad,
                tipo,
                efectos,
                empuje_blanco,
                origen_impacto,
                procedencia,
            ) = {
                let proyectil = &self.proyectiles[p_idx];
                (
                    proyectil.dueño,
                    proyectil.danio,
                    proyectil.canal.clone(),
                    proyectil.efectos.clone(),
                    proyectil.empuje_blanco,
                    proyectil.origen.unwrap_or_else(|| {
                        Pos::new(poses_previas[p_idx].0, poses_previas[p_idx].1)
                    }),
                    // La procedencia mira hacia atrás en la trayectoria
                    // del impacto: contraria a la velocidad actual de la
                    // bala (efectiva también tras un rebote).
                    (
                        -(proyectil.vel.0 as i64),
                        -(proyectil.vel.1 as i64),
                    ),
                )
            };
            let victima = self.entidades[e_idx].id;
            if !efectos.is_empty() {
                impactos_efectos.push((victima, efectos, agresor_id));
            }
            if empuje_blanco != 0 {
                impactos_empuje.push((victima, origen_impacto, empuje_blanco));
            }
            // La exposición usa el daño entrante crudo, antes de las
            // resistencias/capas del vehículo; se difiere a después de
            // acumular el daño para no invalidar los índices de `danio`.
            let cantidad_entrante = cantidad;
            if cantidad_entrante > 0
                && self.entidades[e_idx].exposicion_pasajeros > 0
                && !self.entidades[e_idx].pasajeros.is_empty()
            {
                replicas_exposicion.push((victima, cantidad_entrante, agresor_id, tipo.clone()));
            }
            // Misma puerta que instantáneo/área/cron: blindaje
            // direccional, resistencias y capas ordenadas se resuelven
            // por impacto antes de acumular.
            let (cantidad, cara) = self.resolver_golpe(
                e_idx,
                cantidad,
                tipo.as_deref(),
                false,
                Some(procedencia),
            );
            proyectiles_destruidos.insert(p_idx);
            if cantidad > 0 {
                *danio.entry(e_idx).or_default() += cantidad;
                agresor.entry(e_idx).or_insert(agresor_id);
                self.hechos.push(Hecho::Dano {
                    victima,
                    agresor: agresor_id,
                    cantidad,
                    canal: tipo,
                    cara,
                });
            }
            // Impacto contra cuerpo con `detona_al_impactar`: el área
            // revienta en la posición del proyectil al colisionar y
            // sustituye al fuse de TTL/punto de este tick (sin doble
            // detonación).
            if let Some(&plantilla_idx) =
                plantillas_idx.get(self.proyectiles[p_idx].def_id.as_str())
            {
                let plantilla = &self.plantillas_proy[plantilla_idx];
                if plantilla.rebotes == 0
                    && let Some(area) = plantilla.al_expirar.clone()
                    && (self.proyectiles[p_idx].detona_al_impactar
                        || area.detona_al_impactar)
                {
                    let centro =
                        punto_en_trayecto(poses_previas[p_idx], self.proyectiles[p_idx].pos, entrada);
                    let explosion = self.explosion_de_proyectil(
                        &self.proyectiles[p_idx],
                        plantilla,
                        area,
                        centro,
                    );
                    explosiones.push(explosion);
                }
            }
        }

        // Fuse (+ +): con `punto_llegada`, el área revienta
        // al cruzar el punto fijo de llegada (una sola vez, en el
        // punto) y el TTL es respaldo de vida; sin él, revienta al
        // agotar el TTL en su posición final. El dueño no se daña a
        // sí mismo y su bando queda fuera (mismo filtro que la
        // agencia). El centro del cuerpo decide si está en el área;
        // el radio de colisión del proyectil no tiene nada que ver.
        // El impacto directo de cuerpo o muro con `detona_al_impactar`
        // (arriba) conserva prioridad: si el proyectil ya detonó este
        // tick, no se vuelve a disparar el fuse por TTL ni por punto.
        for (idx, proyectil) in self.proyectiles.iter().enumerate() {
            if proyectiles_destruidos.contains(&idx) {
                continue;
            }
            let Some(&plantilla_idx) = plantillas_idx.get(proyectil.def_id.as_str()) else {
                continue;
            };
            let plantilla = &self.plantillas_proy[plantilla_idx];
            let Some(area) = plantilla.al_expirar.clone() else {
                continue;
            };
            let por_punto = proyectil.destino.is_some_and(|destino| {
                let (px, py) = poses_previas[idx];
                // Radio de llegada: el físico del proyectil, con piso
                // de media celda — la distancia es al segmento
                // recorrido este tick, no al extremo, así que un paso
                // rápido no salta el punto; y un proyectil que nace
                // sobre su punto revienta en este mismo tick.
                cruza_punto(
                    Pos::new(px, py),
                    proyectil.pos,
                    destino,
                    proyectil.radio.max(512) as i64,
                )
            });
            let por_ttl = proyectil.ttl == 0;
            if por_punto || por_ttl {
                let centro = if por_punto {
                    proyectil.destino.expect("el fuse por punto trae destino")
                } else {
                    proyectil.pos
                };
                indices_explosion.push(idx);
                let explosion =
                    self.explosion_de_proyectil(proyectil, plantilla, area, centro);
                explosiones.push(explosion);
            }
        }

        // El orden de las muertes define el `seq` de las noticias: se
        // recorre por índice de entidad, no por el hash.
        let mut victimas: Vec<usize> = danio.keys().copied().collect();
        victimas.sort_unstable();
        let mut entidades_destruidas: Vec<(usize, Id)> = Vec::new();
        let mut botines: Vec<(Pos, Vec<Drop>)> = Vec::new();
        // Explosiones al morir del barrido (mismo primitivo que
        // `daniar_por`): se capturan aquí y aplican tras remover.
        for e_idx in victimas {
            let d = danio[&e_idx];
            if let Some(hp) = self.entidades[e_idx].hp {
                if hp - d <= 0 {
                    let victima = self.entidades[e_idx].id;
                    let agresor_id = agresor.get(&e_idx).copied().flatten();
                    self.hechos.push(Hecho::Muerte {
                        victima,
                        agresor: agresor_id,
                    });
                    botines.push((
                        self.pos_drops_al_morir(e_idx),
                        self.entidades[e_idx].drops.clone(),
                    ));
                    entidades_destruidas.push((e_idx, victima));
                } else if let Some(entidad) = self.entidades.get_mut(e_idx) {
                    entidad.hp = Some(hp - d);
                }
            }
        }
        // La réplica de exposición puede matar pasajeros y reindexar
        // `entidades`; se aplica antes de retirar los vehículos muertos
        // (aún presentes y con sus pasajeros dentro) y las bajas se
        // retiran luego por id, nunca por el índice original.
        for (vehiculo, cantidad_entrante, agresor_replica, tipo_replica) in replicas_exposicion {
            self.replicar_exposicion_pasajeros(
                vehiculo,
                cantidad_entrante,
                agresor_replica,
                tipo_replica.as_deref(),
            );
        }

        proyectiles_destruidos.extend(
            self.proyectiles
                .iter()
                .enumerate()
                .filter(|(_, p)| p.ttl == 0)
                .map(|(i, _)| i),
        );
        proyectiles_destruidos.extend(indices_explosion);

        // `al_impactar` daña la celda que detuvo la bala. El impacto
        // de cuerpo y el fuse del mismo tick ganan: la bala ya tiene
        // su desenlace y no se duplica sobre la celda.
        for (i, (cx, cy), _) in &choques {
            if proyectiles_destruidos.contains(i) || self.proyectiles[*i].ttl == 0 {
                continue;
            }
            let danio_celda = plantillas_idx
                .get(self.proyectiles[*i].def_id.as_str())
                .and_then(|&idx| self.plantillas_proy[idx].al_impactar.clone());
            if let Some(danio_celda) = danio_celda {
                self.danar_celda(*cx, *cy, &danio_celda);
            }
        }
        proyectiles_destruidos.extend(choques.into_iter().map(|(i, _, _)| i));

        entidades_destruidas.sort_unstable_by_key(|(idx, _)| std::cmp::Reverse(*idx));
        for (_, id) in entidades_destruidas {
            let Some(idx) = self.indice_por_id(id) else {
                continue;
            };
            if self.entidades[idx].anclado {
                self.invalidar_anclados();
            }
            let idx = self.resolver_pasajeros_al_retirar(idx);
            self.entidades.remove(idx);
        }
        for (pos, drops) in botines {
            self.soltar_drops(pos, &drops);
        }
        // Efectos de impacto directo del proyectil: se aplican al cuerpo
        // que sigue vivo tras el daño (cura, HoT/DoT, buffs). El área de
        // `al_expirar` es un eje aparte con sus propios `efectos`.
        for (victima, efectos, agresor) in impactos_efectos {
            if self.indice_por_id(victima).is_none() {
                continue;
            }
            for efecto in &efectos {
                self.aplicar_efecto(victima, efecto, agresor);
            }
        }

        // después de los impactos para no mezclar índices de muertos.
        let mut rejilla_area: Option<RejillaArea> = None;
        for (centro, dueño, bando_dueño, area, tipo, politica_blanco) in explosiones {
            let rehacer = rejilla_area.as_ref().is_none_or(|r| {
                r.entidades_len != self.entidades.len() || r.siguiente_id != self.siguiente_id
            });
            if rehacer {
                rejilla_area = RejillaArea::construir(&self.entidades, 4096, self.siguiente_id);
            }
            self.aplicar_area_con_rejilla(
                centro,
                area.radio,
                area.danio,
                tipo.as_deref(),
                area.celdas.as_ref(),
                area.falloff.as_ref(),
                area.dominios_ataque,
                dueño,
                bando_dueño,
                &area.efectos,
                area.bloquea,
                politica_blanco,
                area.empuje_blanco,
                rejilla_area.as_ref(),
            );
        }
        // Empuje físico del impacto directo del proyectil: tras las
        // explosiones y muertes para que un blanco muerto no se mueva
        // y para conservar la semántica del golpe original.
        for (victima, origen, empuje) in impactos_empuje {
            self.aplicar_empuje_blanco(victima, origen, empuje);
        }
        let mut ordenados: Vec<usize> = proyectiles_destruidos.into_iter().collect();
        ordenados.sort_unstable_by(|a, b| b.cmp(a));
        for idx in ordenados {
            self.proyectiles.remove(idx);
        }

        // calcula siempre al final del paso (determinista); el tick
        // NO forma parte de la Foto. El baseline se adopta fuera del
        // `paso` (cargar/inicio/`con_foto_inicial`), nunca aquí: toda
        // mutación dentro del paso mueve la revisión.
        // 7) Bandas: la distancia al ancla decide la banda;
        //    se re-deriva al final del paso, con la posición ya asentada,
        //    y guía el steering del paso siguiente.
        if self.bandas.is_some() {
            self.recalcular_bandas();
        }
        for id in hechos_ruta {
            self.emitir_hecho(Hecho::FinRuta { id });
        }
        self.drenar_hechos();
        self.revalidar_revision();
        self.tick = self.tick.wrapping_add(1);
        self.scratch_tick = scratch;
        resultado_uso.or(resultado_set_tile).unwrap_or(Ok(()))
    }

    /// Recalcula la revisión/foto tras una mutación fuera de `paso`
    /// (p. ej. el spawn de `Accion::Engendrar` después del schedule).
    pub(crate) fn revalidar_revision(&mut self) {
        let foto = crate::agencia::foto(self);
        if foto != self.foto {
            self.revision = self.revision.wrapping_add(1);
            self.foto = foto;
        }
    }

    /// Cuenta regresiva de vars de entidad declaradas (la fogata
    /// que se apaga, cualquier temporizador con dueño): baja 1 por
    /// paso hasta el mínimo; al cruzarlo aplica el `al_cero_entidad`
    /// declarado. Solo dispara al cruzar: una var que nace en el
    /// piso no expira hasta que algo la suba y vuelva a caer.
    /// Determinista: orden de entidades, un destino por entidad y tick.
    fn cuenta_regresiva_entidades(&mut self) {
        let mut expiradas: Vec<(usize, Id, AlCeroEntidad, String)> = Vec::new();
        for (idx, entidad) in self.entidades.iter_mut().enumerate() {
            // Suspendido dentro de un vehículo: su cuenta se congela.
            if matches!(entidad.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            // Orden alfabético: `vars_def` es HashMap y dos vars que
            // cruzan el mismo tick deben elegir destino igual en
            // toda instancia (replay bit a bit), nunca por hash.
            let mut nombres: Vec<&str> = Vec::new();
            for (nombre, def) in &entidad.vars_def {
                if def.cuenta_regresiva {
                    nombres.push(nombre.as_str());
                }
            }
            if nombres.is_empty() {
                continue;
            }
            if nombres.len() > 1 {
                nombres.sort_unstable();
            }
            for nombre in nombres {
                let def = entidad
                    .vars_def
                    .get(nombre)
                    .expect("def recién listada");
                let actual = entidad.vars.get(nombre).copied().unwrap_or(def.init);
                let nuevo = fijar_var(actual, def, VarOp::Add, -1);
                if let Some(valor) = entidad.vars.get_mut(nombre) {
                    *valor = nuevo;
                } else {
                    entidad.vars.insert(nombre.to_owned(), nuevo);
                }
                let piso = def.min.unwrap_or(i64::MIN);
                if actual > piso && nuevo <= piso {
                    if let Some(destino) = &def.al_cero_entidad {
                        expiradas.push((idx, entidad.id, destino.clone(), nombre.to_owned()));
                    }
                    break;
                }
            }
        }
        // De atrás hacia adelante: remover no corre los índices.
        expiradas.sort_by_key(|(idx, _, _, _)| std::cmp::Reverse(*idx));
        for (_, id, destino, nombre_var) in expiradas {
            self.aplicar_al_cero_entidad_id(id, destino, &nombre_var);
        }
    }

    /// Aplica el destino declarado por `al_cero_entidad` a la entidad
    /// `id` (cuenta regresiva o cruce del mínimo por efecto/orden/evento):
    /// `Convertir` morpha en el sitio; el resto retira y, si el destino
    /// no aplica (tile ocupado/spawn solapado), restaura y sube la var un
    /// escalón para reintentar el próximo tick.
    pub(super) fn aplicar_al_cero_entidad_id(
        &mut self,
        id: Id,
        destino: AlCeroEntidad,
        nombre_var: &str,
    ) {
        let Some(idx) = self.indice_por_id(id) else {
            return;
        };
        let nombre_registrado = self
            .nombres
            .iter()
            .find(|(_, v)| **v == id)
            .map(|(k, _)| k.clone());
        let era_anclado = self.entidades[idx].anclado;
        let bando_original = self.entidades[idx].bando.clone();
        let pos = self.entidades[idx].pos;
        if let AlCeroEntidad::Convertir { def } = &destino {
            if self.transformar_en_sitio(id, def) {
                return;
            }
        }
        let idx = self.resolver_pasajeros_al_retirar(idx);
        let entidad = self.entidades.remove(idx);
        self.nombres.retain(|_, v| *v != id);
        let aplicada = match &destino {
            AlCeroEntidad::Desaparecer => true,
            AlCeroEntidad::Tile { tile } => match self.tile_id(tile) {
                Some(tile_id) => {
                    let (cx, cy) = pos.celda();
                    let entrada = self
                        .mapa
                        .as_ref()
                        .map(|m| m.estratos().saturating_sub(1) as u16)
                        .unwrap_or(0);
                    self.set_tile_en(cx, cy, entrada, tile_id).is_ok()
                }
                None => false,
            },
            AlCeroEntidad::Convertir { def } => {
                // El convertido hereda el bando del original,
                // incluido `None`: sin esto, una obra de un bando
                // terminaría neutral al completarse y una neutral
                // tomaría el bando de la plantilla del destino.
                match self.engendrar_por_def(def, pos) {
                    Some(nuevo) => {
                        if let Some(convertida) =
                            self.entidades.iter_mut().find(|e| e.id == nuevo)
                        {
                            convertida.bando = bando_original.clone();
                        }
                        true
                    }
                    None => false,
                }
            }
        };
        if aplicada {
            // La expiración retira un anclado del terreno que los campos
            // ya construidos cuentan como obstáculo: la época sube como
            // en toda muerte de anclado; si la entidad vuelve
            // (restaurada), no se tocó nada.
            if era_anclado {
                self.invalidar_anclados();
            }
        } else {
            let mut restaurada = entidad;
            if let Some(v) = restaurada.vars.get_mut(nombre_var) {
                *v += 1;
            }
            if let Some(nombre) = nombre_registrado {
                self.nombres.insert(nombre, id);
            }
            let idx = idx.min(self.entidades.len());
            self.entidades.insert(idx, restaurada);
        }
    }

    /// Recalcula las bandas de todos los cuerpos contra el ancla viva
    /// más cercana. Dormido 0 Hz, Ambiente/Activo según la
    /// def del manifiesto; la degradación lleva doble histéresis.
    pub(crate) fn recalcular_bandas(&mut self) {
        let Some(cfg) = self.bandas.as_ref() else {
            return;
        };
        let anclas: Vec<Pos> = self.anclas_vivas();
        if anclas.is_empty() {
            for entidad in &mut self.entidades {
                if matches!(entidad.ubicacion, Ubicacion::DentroDe(_)) {
                    continue;
                }
                entidad.banda = Banda::Dormido;
            }
            // Sin anclas vivas nadie despierta por distancia, pero el
            // suelo de abajo sigue aplicando (destino permanente).
            self.suelo_perseguidor_fijo();
            return;
        }
        // Pre-calcular distancias contra las anclas de este paso.
        // `isqrt(d2) <= r` para d2 > 0 equivale a `d2 <= r² + 2r`
        // (umbral = (r+1)² - 1); con d2 <= 0 el isqrt viejo daba 0.
        let techo = |r: i64| -> i64 {
            if r < 0 {
                -1
            } else {
                r.saturating_mul(r).saturating_add(r.saturating_mul(2))
            }
        };
        let activo = techo(cfg.rango_activo);
        let ambiente = techo(cfg.rango_ambiente);
        let activo_h = techo(cfg.rango_activo + cfg.histeresis);
        let ambiente_h = techo(cfg.rango_ambiente + cfg.histeresis);
        for entidad in &mut self.entidades {
            if matches!(entidad.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            let mut min_dist2 = i64::MAX;
            for ancla in &anclas {
                let dx = entidad.pos.x as i64 - ancla.x as i64;
                let dy = entidad.pos.y as i64 - ancla.y as i64;
                let d2 = dx * dx + dy * dy;
                if d2 < min_dist2 {
                    min_dist2 = d2;
                }
            }
            let dentro = |umbral: i64| -> bool {
                if min_dist2 <= 0 {
                    umbral >= 0
                } else {
                    min_dist2 <= umbral
                }
            };
            entidad.banda = match entidad.banda {
                Banda::Dormido => {
                    if dentro(activo) {
                        Banda::Activo
                    } else if dentro(ambiente) {
                        Banda::Ambiente
                    } else {
                        Banda::Dormido
                    }
                }
                Banda::Ambiente => {
                    if dentro(activo) {
                        Banda::Activo
                    } else if dentro(ambiente_h) {
                        Banda::Ambiente
                    } else {
                        Banda::Dormido
                    }
                }
                Banda::Activo => {
                    if dentro(activo_h) {
                        Banda::Activo
                    } else if dentro(ambiente_h) {
                        Banda::Ambiente
                    } else {
                        Banda::Dormido
                    }
                }
            };
        }
        self.suelo_perseguidor_fijo();
    }

    /// Suelo de banda del perseguidor fijo: su destino es permanente
    /// (nombre, no territorio), así que dormir a distancia lo haría
    /// inalcanzable para siempre — el ancla nunca se acerca sola si
    /// el que debe moverse es él. Ambiente, no Activo: piensa
    /// perezoso y conserva la economía de bandas.
    fn suelo_perseguidor_fijo(&mut self) {
        for entidad in &mut self.entidades {
            if matches!(entidad.perseguir, Some(Objetivo::Fijo(_)))
                && entidad.banda == Banda::Dormido
                && matches!(entidad.ubicacion, Ubicacion::Libre)
            {
                entidad.banda = Banda::Ambiente;
            }
        }
    }

    /// Anclas vivas para bandas: resuelve cada entrada como nombre de
    /// spawn/def (opt-in vía nombres) o como etiqueta `#tag`.
    pub(crate) fn anclas_vivas(&self) -> Vec<Pos> {
        let Some(cfg) = self.bandas.as_ref() else {
            return Vec::new();
        };
        let mut out: Vec<Pos> = Vec::new();
        for ancla in &cfg.anclas {
            match ancla.strip_prefix('#') {
                Some(tag) => {
                    // Cualquier cuerpo del mundo cuyo def lleve el tag.
                    for entidad in &self.entidades {
                        let Some(def) = &entidad.def else {
                            continue;
                        };
                        if self
                            .tags_spawn
                            .get(def.as_str())
                            .is_some_and(|tags| tags.iter().any(|t| t == tag))
                        {
                            out.push(entidad.pos);
                        }
                    }
                }
                None => {
                    if let Some(id) = self.nombres.get(ancla.as_str()) {
                        if let Some(entidad) = self
                            .indice_por_id(*id)
                            .and_then(|idx| self.entidades.get(idx))
                        {
                            out.push(entidad.pos);
                        }
                    }
                }
            }
        }
        out
    }

    /// ¿Toca think en este tick para este cuerpo? Dormido jamás;
    /// Ambiente/Activo con cadencia declarada y escalonado por id.
    fn toca_think(&self, entidad: &Entidad) -> bool {
        let Some(cfg) = self.bandas.as_ref() else {
            return true;
        };
        let offset = entidad.id.0 as u64;
        match entidad.banda {
            Banda::Dormido => false,
            Banda::Ambiente => (self.tick.wrapping_add(offset)) % cfg.ambiente.max(1) as u64 == 0,
            Banda::Activo => (self.tick.wrapping_add(offset)) % cfg.activo.max(1) as u64 == 0,
        }
    }

    /// Resuelve un ancla de `Count` a un lugar del mundo: el primer
    /// cuerpo del def nombrado, o el observador (`self`). El resto
    /// de anclas las rechaza el faro en MVS-R (sin sidecars de
    /// marcadores/zonas que resolver).
    pub(super) fn resolver_ancla(
        &self,
        ancla: &crate::vocabulario::events::Ancla,
        origen: Option<Id>,
    ) -> Option<Pos> {
        use crate::vocabulario::events::Ancla;
        match ancla {
            Ancla::Mob(def) => self
                .entidades
                .iter()
                .find(|e| e.def.as_deref() == Some(def.as_str()))
                .map(|e| e.pos),
            Ancla::EnSi(true) => {
                origen.and_then(|id| {
                    self.indice_por_id(id)
                        .and_then(|idx| self.entidades.get(idx))
                        .map(|e| e.pos)
                })
            }
            _ => None,
        }
    }

}

/// Procesa los pares de solape para las entidades `[i_ini, i_fin)`
/// sobre la malla del tick con cursor por celda: las listas están en
/// orden ascendente y cada `i` avanza la cabeza de la celda más allá
/// de `i`, evitando recorrer y descartar `j <= i` en cada consulta.
/// Solo lee la malla y escribe en `empuje`; los índices `j > i`
/// garantizan que cada par se evalúa una sola vez.
#[allow(clippy::too_many_arguments)]
fn separar_rango_con_cursor(
    i_ini: usize,
    i_fin: usize,
    sep: &[CuerpoSep],
    cabezas: &mut [u32],
    siguiente: &[u32],
    radios_celda: &[u32],
    radio_max: i64,
    lado_cubo: i64,
    shift: u32,
    origen_x: i64,
    origen_y: i64,
    columnas: usize,
    filas: usize,
    empuje: &mut [(i64, i64)],
) {
    for i in i_ini..i_fin {
        let ci = &sep[i];
        if !ci.activo {
            continue;
        }
        let ri = ci.radio;
        let radio_celdas = ((ri + radio_max).max(0) + lado_cubo - 1) >> shift;
        let cx = (ci.x as i64) >> shift;
        let cy = (ci.y as i64) >> shift;
        let gy0 = (cy - radio_celdas).max(origen_y);
        let gy1 = (cy + radio_celdas).min(origen_y + filas as i64 - 1);
        let gx0 = (cx - radio_celdas).max(origen_x);
        let gx1 = (cx + radio_celdas).min(origen_x + columnas as i64 - 1);
        if gy0 > gy1 || gx0 > gx1 {
            continue;
        }
        let (emp_i, emp_resto) = {
            let (izq, der) = empuje.split_at_mut(i + 1);
            (&mut izq[i], der)
        };
        let px = ci.x as i64;
        let py = ci.y as i64;
        for gy in gy0..=gy1 {
            let base = (gy - origen_y) as usize * columnas;
            for gx in gx0..=gx1 {
                let celda = base + (gx - origen_x) as usize;
                let mut j = cabezas[celda];
                if j == u32::MAX {
                    continue;
                }
                // `radio_max` global hace visitar vecinas lejanas a cuerpos
                // chicos; la caja de la celda y su radio máximo real
                // descartan las que ningún par de la celda puede solapar
                // (dist por eje ≥ suma de radios ⇒ el solape es imposible).
                let suma = ri + radios_celda[celda] as i64;
                let x0 = gx << shift;
                let x1 = x0 + lado_cubo - 1;
                let dx_min = if px < x0 {
                    x0 - px
                } else if px > x1 {
                    px - x1
                } else {
                    0
                };
                if dx_min >= suma {
                    continue;
                }
                let y0 = gy << shift;
                let y1 = y0 + lado_cubo - 1;
                let dy_min = if py < y0 {
                    y0 - py
                } else if py > y1 {
                    py - y1
                } else {
                    0
                };
                if dy_min >= suma {
                    continue;
                }
                while j != u32::MAX && (j as usize) <= i {
                    j = siguiente[j as usize];
                }
                cabezas[celda] = j;
                while j != u32::MAX {
                    let jj = j as usize;
                    let cj = &sep[jj];
                    if !(ci.anclado && cj.anclado) {
                        empujar_solape_sep(ci, cj, emp_i, &mut emp_resto[jj - i - 1]);
                    }
                    j = siguiente[jj];
                }
            }
        }
    }
}
