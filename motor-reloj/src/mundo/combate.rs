//! Combate, efectos, estadísticas y torretas de `Mundo` (capa cuerpo/efectos):
//! daño y absorción, áreas, proyectiles/torretas, efectos temporales y
//! modificadores de estadísticas. Módulo hijo para aligerar `mundo.rs`;
//! sin cambio de superficie pública.

use super::*;

impl Mundo {
    /// Apunta manualmente una torreta: el `Atacar` de agencia
    /// fija el cañón al blanco antes del `Disparo`. Fuera de rango/
    /// índice devuelve `false` sin mutar.
    pub fn apuntar_torreta(&mut self, id: Id, indice: usize, angulo: i32) -> bool {
        let Some(entidad) = self.entidades.iter_mut().find(|entidad| entidad.id == id) else {
            return false;
        };
        let Some(torreta) = entidad.torretas.get_mut(indice) else {
            return false;
        };
        torreta.rumbo = angulo.rem_euclid(crate::rumbo::VUELTA);
        true
    }

    /// Aplica las acciones de las reglas cuyo suceso ocurrió en este
    /// paso. El faro ya validó `add_var` global y las acciones de celda.
    pub(super) fn aplicar_evento(&mut self, evento: Evento, actor: Option<Id>) {
        let reglas = self.eventos.clone();
        let mut disparos: Vec<(Id, AlCeroEntidad, String)> = Vec::new();
        for regla in reglas {
            if regla.cuando != evento {
                continue;
            }
            for accion in regla.acciones {
                match accion {
                    AccionEvento::AddVar { var, value } => {
                        self.fijar_var_global(&var, VarOp::Add, value);
                    }
                    AccionEvento::AddVarActor { var, value } => {
                        if let Some(actor) = actor {
                            let disparo = self.entidad_mut(actor).and_then(|entidad| {
                                aplicar_var_entidad(entidad, &var, VarOp::Add, value)
                            });
                            if let Some(destino) = disparo
                                && !disparos.iter().any(|(id, _, _)| *id == actor)
                            {
                                disparos.push((actor, destino, var));
                            }
                        }
                    }
                    AccionEvento::Celda(accion) => {
                        self.aplicar_celda(&accion);
                    }
                    AccionEvento::Area(area) => {
                        if let Some(asiento) = self.asiento {
                            self.aplicar_area_desde(asiento, &area);
                        }
                    }
                }
            }
        }
        for (id, destino, var) in disparos {
            self.aplicar_al_cero_entidad_id(id, destino, &var);
        }
    }

    /// Transforma en el sitio al cuerpo `id` a la def `a` (morph
    /// único, compartido por FSM y `Convertir`): recopia los
    /// campos de def (física, torretas, dominios, reacciones…)
    /// conservando identidad, posición, velocidad, bando, vars,
    /// contenedores y camino; por defecto el HP se conserva clampado al
    /// nuevo tope (transformar no cura), salvo que la def destino declare
    /// `hp_al_transformar: lleno` (mejora de edificio restaura 100 %);
    /// rumbo/cooldown/carga/lock viajan por índice de torreta.
    /// Sin def registrada destino, no hace nada.
    pub fn transformar_en_sitio(&mut self, id: Id, a: &str) -> bool {
        let Some(mut cuerpo) = self.spawn_defs.get(a).cloned() else {
            return false;
        };
        ordenar_objetivos_cuerpo(&mut cuerpo);
        let cambio_anclado = {
            let Some(e) = self.entidad_mut(id) else {
                return false;
            };
            let era_anclado = e.anclado;
            let era_traspasable = e.traspasable;
            e.vel_max = cuerpo.vel_max.max(0);
            e.enfocar = cuerpo.enfocar.clone();
            e.enfocando = false;
            e.agilidad = cuerpo.agilidad.clamp(0, 1024);
            e.fric = cuerpo.fric.clamp(0, 1024);
            e.perseguir = cuerpo.perseguir;
            e.percepcion = cuerpo.percepcion;
            e.reacciones = cuerpo.reacciones;
            e.utilidad = cuerpo.utilidad;
            e.drops = cuerpo.drops;
            e.recetas = cuerpo.recetas;
            e.engendrables = cuerpo.engendrables;
            e.hp_max = cuerpo.hp_max.or(cuerpo.hp);
            if let Some(hp) = e.hp {
                e.hp = match (e.hp_max, cuerpo.hp_al_transformar) {
                    (Some(max), HpAlTransformar::Lleno) => Some(max),
                    (Some(max), HpAlTransformar::Conservar) => Some(hp.min(max)),
                    (None, _) => Some(hp),
                };
            }
            e.radio = cuerpo.radio.max(0);
            e.masa = cuerpo.masa.max(1);
            e.giro = cuerpo.giro.map(|cadencia| cadencia.clamp(0, 1024));
            e.avanza = cuerpo.avanza;
            e.vel_min = cuerpo.vel_min.max(0);
            e.desviacion_max = cuerpo.desviacion_max.clamp(0, 512);
            e.giro_en_sitio = cuerpo.giro_en_sitio;
            e.vel_giro = cuerpo.vel_giro;
            e.giro_por_velocidad = cuerpo.giro_por_velocidad.clone();
            e.anclado = cuerpo.anclado;
            e.traspasable = cuerpo.traspasable;
            e.colision_proyectiles = cuerpo.colision_proyectiles;
            e.sin_blanco = cuerpo.sin_blanco;
            e.sin_efectos = cuerpo.sin_efectos;
            if e.sin_efectos {
                e.efectos.clear();
            }
            e.campo = cuerpo.campo.clone();
            e.seguir_ruta = cuerpo.seguir_ruta;
            e.dominios = cuerpo.dominios;
            e.vista = cuerpo.vista;
            e.vista_presupuesto = cuerpo.vista_presupuesto;
            e.resistencias = cuerpo.resistencias;
            e.blindaje_direccional = cuerpo.blindaje_direccional.acotado();
            // Contenido por def del transporte: el morph adopta la
            // exposición de pasajeros sin tocar el resto del estado de
            // transporte preexistente.
            e.exposicion_pasajeros = cuerpo
                .exposicion_pasajeros
                .min(crate::mundo::EXPOSICION_PASAJEROS_MAX);
            // Torretas de la def destino con el estado por índice
            // conservado (matriz): rumbo, cooldown, carga y lock
            // del punto viejo viajan al punto nuevo en la misma
            // ranura; los puntos nuevos nacen con su estado de def.
            let previas: Vec<(i32, u32, i32, Option<Id>)> = e
                .torretas
                .iter()
                .map(|p| (p.rumbo, p.cooldown, p.carga, p.lock))
                .collect();
            e.torretas = cuerpo.torretas;
            e.concentrar_fuego = cuerpo.concentrar_fuego;
            for (nueva_t, previa) in e.torretas.iter_mut().zip(previas.iter()) {
                nueva_t.rumbo = previa.0;
                nueva_t.cooldown = previa.1;
                nueva_t.carga = previa.2;
                nueva_t.lock = previa.3;
            }
            e.vars_def = cuerpo.vars.clone();
            // Las vars que la def destino no declara no heredan (si no,
            // un edificio terminado guardaría `obra`/`obra_total` de su
            // cascarón y el FE/HUD vería una obra fantasma).
            e.vars.retain(|nombre, _| cuerpo.vars.contains_key(nombre));
            for (nombre, def_var) in &cuerpo.vars {
                e.vars
                    .entry(nombre.clone())
                    .or_insert_with(|| fijar_var(def_var.init, def_var, VarOp::Set, def_var.init));
            }
            e.contenedores_def = cuerpo.contenedores_def;
            e.def = Some(a.to_string());
            e.fsm_ticks = 0;
            e.gen_acum = 0;
            e.anclado != era_anclado || e.traspasable != era_traspasable
        };
        if cambio_anclado {
            // El conjunto de anclados cambió: los campos construidos
            // ya no valen (misma regla que engendrar/morir anclados).
            self.invalidar_anclados();
        }
        true
    }

    /// Máscara de modificadores globales activos este tick: se evalúa
    /// una vez tras el cron (que la invalida) y se cachea; el faro
    /// limita las reglas a 64 para que quepan.
    pub(super) fn mascara_globales(&self) -> u64 {
        debug_assert!(
            self.modificadores_globales.len() <= 64,
            "modificadores_globales excede la máscara de 64 bits"
        );
        if let Some(mascara) = self.globales_activas.get() {
            return mascara;
        }
        let mut mascara = 0u64;
        for (i, regla) in self.modificadores_globales.iter().enumerate() {
            if self.cumple_en(&regla.cuando, None) {
                mascara |= 1u64 << i;
            }
        }
        self.globales_activas.set(Some(mascara));
        mascara
    }

    /// ¿Alguna regla global activa alcanza a este cuerpo?
    fn hay_global_activa_para(&self, entidad: &Entidad) -> bool {
        if self.modificadores_globales.is_empty() {
            return false;
        }
        let activas = self.mascara_globales();
        activas != 0
            && self
                .modificadores_globales
                .iter()
                .enumerate()
                .any(|(i, regla)| activas & (1u64 << i) != 0 && regla.alcanza(entidad))
    }

    /// Modificadores del tile que el cuerpo ocupa al inicio del tick;
    /// ya vienen compilados como `Modificador`; sin efecto = neutro.
    fn modificadores_de_celda(&self, entidad: &Entidad) -> &[Modificador] {
        if !self.hay_efecto_tiles {
            return &[];
        }
        let (x, y) = (
            entidad.pos.x.div_euclid(1024),
            entidad.pos.y.div_euclid(1024),
        );
        let Some(id) = self.tile_actual(x, y) else {
            return &[];
        };
        // `solo_avanza`: la superficie frena ruedas, no pies.
        if !entidad.avanza
            && self
                .tile_efecto_solo_avanza
                .get(id as usize)
                .copied()
                .unwrap_or(false)
        {
            return &[];
        }
        // Filtro por dominios del cuerpo: fuera de la máscara el
        // efecto no aplica (la base queda intacta).
        let filtro = self
            .tile_efecto_dominios
            .get(id as usize)
            .copied()
            .unwrap_or(0);
        if filtro != 0 && entidad.dominios & filtro == 0 {
            return &[];
        }
        // Cada tipo de cuerpo lee su juego compilado: el de ruedas
        // lleva `vel_max_avanza` si el tile lo declara; el de pies,
        // el `vel_max` base. Sin declaración son el mismo juego.
        let tabla = if entidad.avanza {
            &self.tile_efecto_mods_avanza
        } else {
            &self.tile_efecto_mods
        };
        tabla
            .get(id as usize)
            .map(|mods| &mods[..])
            .unwrap_or(&[])
    }

    /// Recorre los modificadores del cuerpo en orden determinista:
    /// equipo→celda→efectos→enfoque. Compartido por stats y radio
    /// efectivo para no duplicar la resolución del equipo.
    fn por_cada_modificador(&self, entidad: &Entidad, mut f: impl FnMut(Modificador)) {
        if !entidad.contenedores.is_empty() {
            // Mismo orden que `contenedores_ordenados()` (principal primero,
            // luego alfabético) sin clonar los nombres en cada llamada.
            let mut nombres: Vec<&str> = entidad
                .contenedores
                .keys()
                .map(String::as_str)
                .chain(entidad.contenedores_def.keys().map(String::as_str))
                .collect();
            nombres.sort_unstable();
            nombres.dedup();
            if let Some(posicion) = nombres.iter().position(|nombre| *nombre == "principal") {
                let principal = nombres.remove(posicion);
                nombres.insert(0, principal);
            }
            for contenedor in nombres {
                if !entidad.es_equipo(contenedor) {
                    continue;
                }
                let Some(bolsa) = entidad.contenedores.get(contenedor) else {
                    continue;
                };
                if bolsa.len() == 1 {
                    if let Some((item, _)) = bolsa.iter().next()
                        && let Some(def) = self.items.get(item)
                    {
                        for m in &def.modificadores {
                            f(*m);
                        }
                    }
                    continue;
                }
                let mut items: Vec<&String> = bolsa.keys().collect();
                items.sort_unstable();
                for item in items {
                    if let Some(def) = self.items.get(item) {
                        for m in &def.modificadores {
                            f(*m);
                        }
                    }
                }
            }
        }
        for m in self.modificadores_de_celda(entidad) {
            f(*m);
        }
        // Ambiente global: tras la celda y antes de los efectos vivos.
        let activas = self.mascara_globales();
        if activas != 0 {
            for (i, regla) in self.modificadores_globales.iter().enumerate() {
                if activas & (1u64 << i) != 0 && regla.alcanza(entidad) {
                    for m in &regla.modificadores {
                        f(*m);
                    }
                }
            }
        }
        for efecto in &entidad.efectos {
            for m in &efecto.modificadores {
                f(*m);
            }
        }
        if entidad.enfocando
            && let Some(enfocar) = &entidad.enfocar
        {
            f(Modificador {
                stat: Stat::VelMax,
                op: Op::Mult,
                valor: enfocar.vel_max,
            });
        }
    }

    /// Radio efectivo aislado para el chequeo de nacimientos: recorre
    /// los modificadores una vez y solo aplica los de `Stat::Radio`
    /// (sumas primero, luego multiplicaciones), sin armar el resto de
    /// `Estadisticas`.
    #[inline(always)]
    pub(super) fn radio_efectiva(&self, entidad: &Entidad) -> i32 {
        if entidad.contenedores.is_empty() && entidad.efectos.is_empty() {
            let global_radio = self.hay_global_radio && {
                let activas = self.mascara_globales();
                activas != 0
                    && self
                        .modificadores_globales
                        .iter()
                        .enumerate()
                        .any(|(i, regla)| {
                            activas & (1u64 << i) != 0
                                && regla.alcanza(entidad)
                                && regla.modificadores.iter().any(|m| m.stat == Stat::Radio)
                        })
            };
            if !self.hay_efecto_radio && !global_radio {
                return entidad.radio.max(0);
            }
            if global_radio {
                return self.radio_efectiva_con_mods(entidad);
            }
            let tile_radio = self
                .modificadores_de_celda(entidad)
                .iter()
                .any(|m| m.stat == Stat::Radio);
            if !tile_radio {
                return entidad.radio.max(0);
            }
        }
        self.radio_efectiva_con_mods(entidad)
    }

    fn radio_efectiva_con_mods(&self, entidad: &Entidad) -> i32 {
        let mut radio = entidad.radio;
        let mut mult = [0i32; 4];
        let mut n_mult = 0usize;
        let mut mult_extra: Vec<i32> = Vec::new();
        self.por_cada_modificador(entidad, |m| {
            if m.stat != Stat::Radio {
                return;
            }
            match m.op {
                Op::Add => radio = radio.saturating_add(m.valor),
                Op::Mult => {
                    if n_mult < mult.len() {
                        mult[n_mult] = m.valor;
                        n_mult += 1;
                    } else {
                        mult_extra.push(m.valor);
                    }
                }
            }
        });
        for v in mult[..n_mult].iter().copied() {
            radio = multiplicar_stat(radio, v, i32::MAX);
        }
        for v in mult_extra {
            radio = multiplicar_stat(radio, v, i32::MAX);
        }
        radio.max(0)
    }

    /// Estadísticas efectivas del cuerpo este tick: base + modificadores
    /// del equipo + efecto del tile. No muta la base ni viaja al save.
    pub(super) fn estadisticas_efectivas(&self, entidad: &Entidad) -> Estadisticas {
        if entidad.contenedores.is_empty()
            && entidad.efectos.is_empty()
            && !entidad.enfocando
            && self.modificadores_de_celda(entidad).is_empty()
            && !self.hay_global_activa_para(entidad)
        {
            let mut vel_max = entidad.vel_max.max(0);
            if entidad.vel_max > 0 {
                vel_max = vel_max.max(1);
            }
            return Estadisticas {
                vel_max,
                agilidad: entidad.agilidad.clamp(0, 1024),
                fric: entidad.fric.clamp(0, 1024),
                hp_max: entidad.hp_max.map(|max| max.max(1)),
                radio: entidad.radio.max(0),
            };
        }
        let mut acc = ModosEfectivos::nuevo(Estadisticas {
            vel_max: entidad.vel_max,
            agilidad: entidad.agilidad,
            fric: entidad.fric,
            hp_max: entidad.hp_max,
            radio: entidad.radio,
        });
        self.por_cada_modificador(entidad, |m| acc.empujar(m));
        let mut stats = acc.terminar();
        stats.agilidad = stats.agilidad.clamp(0, 1024);
        stats.fric = stats.fric.clamp(0, 1024);
        stats.radio = stats.radio.max(0);
        stats.vel_max = stats.vel_max.max(0);
        if let Some(max) = stats.hp_max {
            stats.hp_max = Some(max.max(1));
        }
        // En `vel_max`, 0 significa "sin límite": un cuerpo que sí
        // declara tope no puede quedar ilimitado por un efecto 0 o por
        // el redondeo. El mínimo 1 conserva la penalización máxima.
        if entidad.vel_max > 0 {
            stats.vel_max = stats.vel_max.max(1);
        }
        stats
    }

    /// Daña un cuerpo desde fuera del paso: hp, hecho `dano` y
    /// `muerte` si cae. El mundo drena los hechos en el próximo `paso`.
    /// Golpe instantáneo: daño directo + evento visual para que
    /// los drivers pinten el rayo/impacto. El daño letal sigue el
    /// pipeline normal de `daniar`.
    /// Golpe instantáneo con área opcional: el impacto directo
    /// y, si el ataque la declara, el área en el centro elegido.
    pub(crate) fn golpe_instantaneo_con_area(
        &mut self,
        desde: Id,
        objetivo: Id,
        danio: i32,
        tipo: Option<&str>,
        area: Option<(ImpactoArea, CentroArea)>,
        efectos: &[EfectoDef],
        empuje_blanco: i32,
    ) {
        let Some(desde_pos) = self
            .entidades
            .iter()
            .find(|entidad| entidad.id == desde)
            .map(|entidad| entidad.pos)
        else {
            return;
        };
        let Some(hasta) = self
            .entidades
            .iter()
            .find(|entidad| entidad.id == objetivo)
            .map(|entidad| entidad.pos)
        else {
            return;
        };
        if danio > 0 {
            let procedencia = (
                desde_pos.x as i64 - hasta.x as i64,
                desde_pos.y as i64 - hasta.y as i64,
            );
            self.daniar_con_absorcion(
                objetivo,
                danio,
                Some(desde),
                tipo,
                false,
                Some(procedencia),
            );
        }
        if danio > 0 || !efectos.is_empty() {
            self.efectos.push(crate::efectos::Effect::Impacto {
                desde: desde_pos,
                hasta,
                radio: 0,
            });
        }
        let objetivo_vivo = self
            .entidades
            .iter()
            .any(|entidad| entidad.id == objetivo && entidad.hp.is_none_or(|hp| hp > 0));
        if objetivo_vivo {
            for efecto in efectos {
                self.aplicar_efecto(objetivo, efecto, Some(desde));
            }
        }
        if let Some((area, centro)) = area {
            let centro = match centro {
                CentroArea::Objetivo => hasta,
                CentroArea::Cuerpo => desde_pos,
            };
            let bando = self
                .indice_por_id(desde)
                .and_then(|idx| self.entidades.get(idx))
                .and_then(|entidad| entidad.bando.clone());
            self.aplicar_area_bando_con_empuje(
                centro,
                area.radio,
                area.danio,
                tipo,
                area.celdas.as_ref(),
                area.falloff.as_ref(),
                area.dominios_ataque,
                Some(desde),
                bando,
                &area.efectos,
                area.bloquea,
                area.politica_blanco.unwrap_or(PoliticaBlanco::Hostiles),
                area.empuje_blanco,
            );
        }
        // Impulso físico directo (opt-in): después del área para que el
        // blanco no escape del área del mismo golpe; no-op si murió, si
        // ya estaba en el origen o si es anclado.
        if empuje_blanco != 0
            && self
                .entidades
                .iter()
                .any(|e| e.id == objetivo && e.hp.is_none_or(|hp| hp > 0))
        {
            self.aplicar_empuje_blanco(objetivo, desde_pos, empuje_blanco);
        }
    }

    /// Área de daño circular: el mismo primitivo para el
    /// `al_expirar` del proyectil, el área instantánea y las acciones
    /// de cuerpo. Excluye al dueño y a su bando, como la agencia.
    /// `celdas` agrega el canal de celdas (misma geometría de
    /// centro en radio); `danio` de cuerpos puede ser 0 si solo hay
    /// celdas.
    /// Aplica un efecto temporal a una entidad (mismo grupo —o mismo id
    /// sin grupo— reemplaza por tope y expulsa al más viejo; refresca
    /// duración y fase de pulso).
    pub(crate) fn aplicar_efecto(&mut self, victima: Id, def: &EfectoDef, agresor: Option<Id>) {
        let Some(idx) = self.indice_por_id(victima) else {
            return;
        };
        if self.entidades[idx].sin_efectos {
            return;
        }
        // Efecto instantáneo: los ops se pagan una sola vez al recibirlo
        // (impacto/área/consumo) y no queda estado temporal.
        if def.inmediato {
            for op in &def.ops {
                self.aplicar_op_inmediato(victima, op, agresor);
            }
            return;
        }
        let entidad = &mut self.entidades[idx];
        let activo = EfectoActivo {
            id: def.id.clone(),
            grupo: def.grupo.clone(),
            grupo_tope: def.grupo_tope,
            restantes: def.duracion_ticks,
            cada_ticks: def.cada_ticks.max(1),
            desde_ultimo: 0,
            ops: def.ops.clone(),
            modificadores: def.modificadores.clone(),
            agresor,
        };
        let tope = activo.grupo_tope.unwrap_or(1).max(1) as usize;
        let mut resto: Vec<EfectoActivo> = Vec::new();
        let mut del_grupo: Vec<EfectoActivo> = Vec::new();
        for previo in std::mem::take(&mut entidad.efectos) {
            let mismo = match (&previo.grupo, &activo.grupo) {
                (Some(a), Some(b)) => a == b,
                (None, None) => previo.id == activo.id,
                _ => false,
            };
            if mismo {
                del_grupo.push(previo);
            } else {
                resto.push(previo);
            }
        }
        // La fase se captura antes del recorte por tope: el expulsado
        // es justo el que llevaba el pulso en curso.
        let fase_previa = del_grupo.last().map(|previo| previo.desde_ultimo);
        while del_grupo.len() >= tope {
            del_grupo.remove(0);
        }
        let mut activo = activo;
        if let Some(fase) = fase_previa {
            activo.desde_ultimo = fase;
        }
        resto.append(&mut del_grupo);
        resto.push(activo);
        entidad.efectos = resto;
    }

    /// Latido de efectos (fase 0, tras el cron): cada efecto cuenta su
    /// duración y late cada `cada_ticks` con sus ops; al expirar se
    /// retira y el HP se recorta al nuevo tope si un modificador baja.
    pub(super) fn latir_efectos(&mut self) {
        let mut pulsos: Vec<(Id, EfectoOp, Option<Id>)> = Vec::new();
        let mut expirados_tope: Vec<Id> = Vec::new();
        let mut disparos: Vec<(Id, AlCeroEntidad, String)> = Vec::new();
        for entidad in &mut self.entidades {
            // El pasajero suspendido no late: sus efectos se congelan.
            // Un cuerpo `sin_efectos` no sostiene estados temporales.
            if matches!(entidad.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            if entidad.sin_efectos {
                entidad.efectos.clear();
                continue;
            }
            for efecto in &mut entidad.efectos {
                efecto.restantes = efecto.restantes.saturating_sub(1);
                efecto.desde_ultimo = efecto.desde_ultimo.saturating_add(1);
                if efecto.desde_ultimo >= efecto.cada_ticks {
                    efecto.desde_ultimo = 0;
                    for op in &efecto.ops {
                        pulsos.push((entidad.id, op.clone(), efecto.agresor));
                    }
                }
            }
            // Solo recorta quien acaba de perder un modificador de
            // tope (el vigor de un efecto al vencer); perder equipo NO
            // recorta la vida (invariante probado del motor).
            if entidad.efectos.iter().any(|efecto| {
                efecto.restantes == 0
                    && efecto
                        .modificadores
                        .iter()
                        .any(|m| m.stat == Stat::HpMax)
            }) {
                expirados_tope.push(entidad.id);
            }
            entidad.efectos.retain(|efecto| efecto.restantes > 0);
        }
        for (victima, op, agresor) in pulsos {
            match op {
                EfectoOp::Dano { cantidad, canal } => {
                    self.daniar_por(victima, cantidad, agresor, canal.as_deref());
                }
                EfectoOp::Cura { cantidad } => {
                    self.curar_por(victima, cantidad, agresor);
                }
                EfectoOp::AddVar { var, value } => {
                    if let Some(idx) = self.indice_por_id(victima) {
                        let entidad = &mut self.entidades[idx];
                        if let Some(destino) =
                            aplicar_var_entidad(entidad, &var, VarOp::Add, value)
                            && !disparos.iter().any(|(id, _, _)| *id == victima)
                        {
                            disparos.push((victima, destino, var));
                        }
                    }
                }
            }
        }
        for id in expirados_tope {
            let Some(idx) = self.indice_por_id(id) else {
                continue;
            };
            let efectiva = self.estadisticas_efectivas(&self.entidades[idx]).hp_max;
            if let (Some(hp_max), Some(hp)) = (efectiva, self.entidades[idx].hp) {
                if hp > hp_max {
                    self.entidades[idx].hp = Some(hp_max);
                }
            }
        }
        for (id, destino, var) in disparos {
            self.aplicar_al_cero_entidad_id(id, destino, &var);
        }
    }

    /// Latido de campos de efecto móviles (nubes de clima y similares):
    /// cada `cada_ticks` ticks (fase por tick del mundo, determinista)
    /// el cuerpo aplica sus `efectos` a los cuerpos sin `sin_efectos`
    /// dentro del radio, excluido él mismo. Nace antes de la
    /// integración para que el campo de este tick lea las posiciones
    /// con que el cuerpo entró.
    pub(super) fn latir_campos(&mut self) {
        let tick = self.tick;
        let mut pulsos: Vec<(Id, Vec<EfectoDef>, Pos, i32)> = Vec::new();
        for entidad in &self.entidades {
            if matches!(entidad.ubicacion, Ubicacion::DentroDe(_)) {
                continue;
            }
            let Some(campo) = &entidad.campo else {
                continue;
            };
            if campo.cada_ticks == 0 || tick % campo.cada_ticks as u64 != 0 {
                continue;
            }
            pulsos.push((
                entidad.id,
                campo.efectos.clone(),
                entidad.pos,
                campo.radio,
            ));
        }
        for (dueño, efectos, centro, radio) in pulsos {
            let radio2 = radio as i64 * radio as i64;
            let victimas: Vec<Id> = self
                .entidades
                .iter()
                .filter(|e| {
                    if e.id == dueño
                        || e.sin_efectos
                        || matches!(e.ubicacion, Ubicacion::DentroDe(_))
                    {
                        return false;
                    }
                    let dx = e.pos.x as i64 - centro.x as i64;
                    let dy = e.pos.y as i64 - centro.y as i64;
                    dx * dx + dy * dy <= radio2
                })
                .map(|e| e.id)
                .collect();
            for victima in victimas {
                for efecto in &efectos {
                    self.aplicar_efecto(victima, efecto, Some(dueño));
                }
            }
        }
    }

    pub(crate) fn aplicar_area(
        &mut self,
        centro: Pos,
        radio: i32,
        danio: i32,
        tipo: Option<&str>,
        celdas: Option<&DanioCelda>,
        falloff: Option<&FalloffArea>,
        dominios_ataque: Option<u64>,
        dueño: Option<Id>,
        efectos: &[EfectoDef],
        bloquea: bool,
    ) {
        let bando = dueño.and_then(|id| {
            self.indice_por_id(id)
                .and_then(|idx| self.entidades.get(idx))
                .and_then(|entidad| entidad.bando.clone())
        });
        self.aplicar_area_bando(
            centro,
            radio,
            danio,
            tipo,
            celdas,
            falloff,
            dominios_ataque,
            dueño,
            bando,
            efectos,
            bloquea,
            PoliticaBlanco::Hostiles,
        );
    }

    /// Como `aplicar_area` pero con el bando excluido explícito (el
    /// dueño ya murió: su bando se capturó antes de removerlo) y la
    /// política de blanco ya resuelta.
    pub(crate) fn aplicar_area_bando(
        &mut self,
        centro: Pos,
        radio: i32,
        danio: i32,
        tipo: Option<&str>,
        celdas: Option<&DanioCelda>,
        falloff: Option<&FalloffArea>,
        dominios_ataque: Option<u64>,
        dueño: Option<Id>,
        bando: Option<String>,
        efectos: &[EfectoDef],
        bloquea: bool,
        politica_blanco: PoliticaBlanco,
    ) {
        // Tope de profundidad para la cadena
        // síncrona área→muerte→área de las explosiones encadenadas.
        // Pasado el tope, el área no
        // se aplica: invariante anti-desborde, no balance.
        if self.profundidad_area >= 16 {
            return;
        }
        self.profundidad_area += 1;
        self.aplicar_area_bando_inner(
            centro,
            radio,
            danio,
            tipo,
            celdas,
            falloff,
            dominios_ataque,
            dueño,
            bando,
            efectos,
            bloquea,
            politica_blanco,
            0,
            None,
        );
        self.profundidad_area -= 1;
    }

    /// Variante de `aplicar_area_bando` con el `empuje_blanco` del
    /// `ImpactoArea`: el mismo helper entero aplica a cada víctima.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn aplicar_area_bando_con_empuje(
        &mut self,
        centro: Pos,
        radio: i32,
        danio: i32,
        tipo: Option<&str>,
        celdas: Option<&DanioCelda>,
        falloff: Option<&FalloffArea>,
        dominios_ataque: Option<u64>,
        dueño: Option<Id>,
        bando: Option<String>,
        efectos: &[EfectoDef],
        bloquea: bool,
        politica_blanco: PoliticaBlanco,
        empuje_blanco: i32,
    ) {
        if self.profundidad_area >= 16 {
            return;
        }
        self.profundidad_area += 1;
        self.aplicar_area_bando_inner(
            centro,
            radio,
            danio,
            tipo,
            celdas,
            falloff,
            dominios_ataque,
            dueño,
            bando,
            efectos,
            bloquea,
            politica_blanco,
            empuje_blanco,
            None,
        );
        self.profundidad_area -= 1;
    }

    /// Como `aplicar_area` pero con una rejilla espacial viva del tick
    /// para acotar el barrido de víctimas (la usa el bucle de explosiones
    /// tras remover muertos, cuando la estructura de entidades cambia).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn aplicar_area_con_rejilla(
        &mut self,
        centro: Pos,
        radio: i32,
        danio: i32,
        tipo: Option<&str>,
        celdas: Option<&DanioCelda>,
        falloff: Option<&FalloffArea>,
        dominios_ataque: Option<u64>,
        dueño: Option<Id>,
        bando: Option<String>,
        efectos: &[EfectoDef],
        bloquea: bool,
        politica_blanco: PoliticaBlanco,
        empuje_blanco: i32,
        rejilla: Option<&RejillaArea>,
    ) {
        if self.profundidad_area >= 16 {
            return;
        }
        self.profundidad_area += 1;
        self.aplicar_area_bando_inner(
            centro,
            radio,
            danio,
            tipo,
            celdas,
            falloff,
            dominios_ataque,
            dueño,
            bando,
            efectos,
            bloquea,
            politica_blanco,
            empuje_blanco,
            rejilla,
        );
        self.profundidad_area -= 1;
    }

    fn aplicar_area_bando_inner(
        &mut self,
        centro: Pos,
        radio: i32,
        danio: i32,
        tipo: Option<&str>,
        celdas: Option<&DanioCelda>,
        falloff: Option<&FalloffArea>,
        dominios_ataque: Option<u64>,
        dueño: Option<Id>,
        bando: Option<String>,
        efectos: &[EfectoDef],
        bloquea: bool,
        politica_blanco: PoliticaBlanco,
        empuje_blanco: i32,
        rejilla: Option<&RejillaArea>,
    ) {
        if radio <= 0
            || (danio <= 0 && celdas.is_none() && efectos.is_empty() && empuje_blanco == 0)
        {
            return;
        }
        self.efectos
            .push(crate::efectos::Effect::Explosion { centro, radio });
        // Con bloqueo y daño a celdas, las celdas caen primero: el
        // hueco abierto deja pasar el daño a cuerpos en este disparo.
        let celdas_primero = bloquea && celdas.is_some();
        if celdas_primero {
            self.danar_celdas_en_area(centro, radio, celdas.unwrap(), falloff);
        }
        if danio > 0 || !efectos.is_empty() || empuje_blanco != 0 {
            let radio2 = radio as i64 * radio as i64;
            let filtrar = |entidad: &Entidad| -> Option<(Id, i64, Pos)> {
                if Some(entidad.id) == dueño {
                    return None;
                }
                // Daño y efectos son ejes separados: un cuerpo sin hp
                // no recibe daño, pero sí efectos si no es `sin_efectos`;
                // un cuerpo `sin_efectos` recibe daño si tiene hp.
                let puede_danio = danio > 0 && entidad.hp.is_some();
                let puede_efecto = !efectos.is_empty() && !entidad.sin_efectos;
                let puede_empuje = empuje_blanco != 0 && !entidad.anclado;
                if !puede_danio && !puede_efecto && !puede_empuje {
                    return None;
                }
                // El pasajero suspendido no recibe daño de área:
                // su suerte la decide la política de muerte del
                // vehículo que lo contiene.
                if matches!(entidad.ubicacion, Ubicacion::DentroDe(_)) {
                    return None;
                }
                if !admite_dominio_ataque(dominios_ataque, entidad.dominios) {
                    return None;
                }
                let dx = entidad.pos.x as i64 - centro.x as i64;
                let dy = entidad.pos.y as i64 - centro.y as i64;
                let dist2 = dx * dx + dy * dy;
                if dist2 > radio2 {
                    return None;
                }
                // Bando y LOS al final: solo los candidatos dentro
                // del radio pagan memcmp/raycast.
                if !self.admite_bando_ataque(
                    politica_blanco,
                    bando.as_deref(),
                    entidad.bando.as_deref(),
                ) {
                    return None;
                }
                if bloquea && self.segmento_bloqueado(centro, entidad.pos) {
                    return None;
                }
                Some((entidad.id, isqrt(dist2), entidad.pos))
            };
            let victimas: Vec<(Id, i64, Pos)> = if let Some(rejilla) = rejilla {
                let mut idxs = Vec::new();
                rejilla.indices_en_disco(centro, radio, &mut idxs);
                idxs.sort_unstable();
                idxs.into_iter()
                    .filter_map(|idx| filtrar(&self.entidades[idx]))
                    .collect()
            } else {
                self.entidades.iter().filter_map(filtrar).collect()
            };
            for (victima, dist, pos_victima) in victimas {
                let monto = danio_con_falloff(danio, dist, radio, falloff);
                if monto > 0 {
                    let procedencia = (
                        centro.x as i64 - pos_victima.x as i64,
                        centro.y as i64 - pos_victima.y as i64,
                    );
                    self.daniar_por_procedencia(
                        victima,
                        monto,
                        dueño,
                        tipo,
                        Some(procedencia),
                    );
                }
                // Daño y efectos son ejes separados: el área aplica sus
                // efectos a todo cuerpo elegible del radio aunque el daño
                // sea 0 o el falloff lo haya redondeado a cero.
                for def_efecto in efectos {
                    self.aplicar_efecto(victima, def_efecto, dueño);
                }
                if empuje_blanco != 0 {
                    self.aplicar_empuje_blanco(victima, centro, empuje_blanco);
                }
            }
        }
        if !celdas_primero {
            if let Some(celdas) = celdas {
                self.danar_celdas_en_area(centro, radio, celdas, falloff);
            }
        }
    }

    /// ¿Hay una celda sólida entre `desde` y `hasta` (excluidas las de
    /// origen y destino)? Muestreo cada cuarto de celda a lo largo del
    /// segmento: grueso pero determinista y barato a radios de área.
    fn segmento_bloqueado(&self, desde: Pos, hasta: Pos) -> bool {
        let Some(mapa) = self.mapa() else {
            return false;
        };
        let dx = hasta.x as i64 - desde.x as i64;
        let dy = hasta.y as i64 - desde.y as i64;
        let pasos = (isqrt(dx * dx + dy * dy) / 256 + 1).max(1);
        let origen = desde.celda();
        let destino = hasta.celda();
        let mut ultima = origen;
        for i in 1..pasos {
            let muestra = Pos::new(
                sat_i32(desde.x as i64 + dx * i / pasos),
                sat_i32(desde.y as i64 + dy * i / pasos),
            );
            let celda = muestra.celda();
            if celda == origen || celda == destino || celda == ultima {
                continue;
            }
            ultima = celda;
            if mapa.es_solida(celda.0, celda.1) {
                return true;
            }
        }
        false
    }

    /// Daña una celda con su canal resuelto contra el tile de la cima
    /// inmune (`default: 0` incluido) = no toca ni cuenta.
    /// Es la única puerta de daño a casillas, para el área y para el
    /// impacto directo del proyectil.
    pub(super) fn danar_celda(&mut self, x: i32, y: i32, danio: &DanioCelda) -> bool {
        let resistencias = self
            .tile_actual(x, y)
            .and_then(|id| self.tile_def(id))
            .map(|def| def.resistencias.clone())
            .unwrap_or_default();
        let monto = monto_tipado(danio.danio, danio.canal.as_deref(), &resistencias);
        if monto <= 0 {
            return false;
        }
        self.fijar_var_casilla(x, y, &danio.var, VarOp::Add, -(monto as i64))
    }

    /// Daña las celdas cuyo centro cae en el radio. Recorre el
    /// mapa en orden de coordenada para que los `al_cero` y sus drops
    /// salgan deterministas; una celda sin la var se salta sin error.
    fn danar_celdas_en_area(
        &mut self,
        centro: Pos,
        radio: i32,
        danio: &DanioCelda,
        falloff: Option<&FalloffArea>,
    ) -> usize {
        let Some((ancho, alto)) = self.mapa.as_ref().map(|mapa| (mapa.ancho(), mapa.alto())) else {
            return 0;
        };
        if ancho <= 0 || alto <= 0 {
            return 0;
        }
        let radio2 = radio as i64 * radio as i64;
        let min_x = (centro.x as i64 - radio as i64)
            .div_euclid(1024)
            .clamp(0, ancho as i64 - 1) as i32;
        let max_x = (centro.x as i64 + radio as i64)
            .div_euclid(1024)
            .clamp(0, ancho as i64 - 1) as i32;
        let min_y = (centro.y as i64 - radio as i64)
            .div_euclid(1024)
            .clamp(0, alto as i64 - 1) as i32;
        let max_y = (centro.y as i64 + radio as i64)
            .div_euclid(1024)
            .clamp(0, alto as i64 - 1) as i32;
        let mut tocadas = 0;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let dx = (x as i64 * 1024 + 512) - centro.x as i64;
                let dy = (y as i64 * 1024 + 512) - centro.y as i64;
                let dist2 = dx * dx + dy * dy;
                if dist2 > radio2 {
                    continue;
                }
                let monto = danio_con_falloff(danio.danio, isqrt(dist2), radio, falloff);
                if monto <= 0 {
                    continue;
                }
                let escalado = DanioCelda {
                    danio: monto,
                    ..danio.clone()
                };
                if self.danar_celda(x, y, &escalado) {
                    tocadas += 1;
                }
            }
        }
        tocadas
    }

    /// Área centrada en un cuerpo con un offset en unidades 1024:
    /// cron/eventos y trampas. El cuerpo es el dueño (no se
    /// daña a sí mismo ni a su bando).
    pub(crate) fn aplicar_area_desde(&mut self, id: Id, area: &AccionArea) {
        let Some(pos) = self
            .indice_por_id(id)
            .and_then(|idx| self.entidades.get(idx))
            .map(|entidad| entidad.pos)
        else {
            return;
        };
        let centro = Pos::new(pos.x.saturating_add(area.dx), pos.y.saturating_add(area.dy));
        self.aplicar_area(
            centro,
            area.radio,
            area.danio,
            area.canal.as_deref(),
            None,
            None,
            None,
            Some(id),
            &[],
            false,
        );
    }

    pub fn daniar(&mut self, id: Id, cantidad: i32) {
        self.daniar_por(id, cantidad, None, None);
    }

    pub(super) fn daniar_por(&mut self, id: Id, cantidad: i32, agresor: Option<Id>, tipo: Option<&str>) {
        self.daniar_por_procedencia(id, cantidad, agresor, tipo, None);
    }

    fn daniar_por_procedencia(
        &mut self,
        id: Id,
        cantidad: i32,
        agresor: Option<Id>,
        tipo: Option<&str>,
        procedencia: Option<(i64, i64)>,
    ) {
        self.daniar_con_absorcion(id, cantidad, agresor, tipo, false, procedencia);
    }

    /// Único punto de daño que atraviesa la suspensión (`DentroDe`):
    /// lo usa exclusivamente `Orden::Danar`. El resto de las puertas
    /// (combate, cron `Dano`, `daniar` directo) conserva la guarda.
    pub(crate) fn daniar_por_orden(&mut self, id: Id, cantidad: i32) {
        if cantidad <= 0 {
            return;
        }
        self.daniar_con_absorcion(id, cantidad, None, None, true, None);
    }

    /// Capas efectivas de una entidad: primero las de su def (orden
    /// declarado), luego las de los ítems en contenedores de equipo
    /// (contenedores en orden determinista, ítems en orden, una vez por
    /// tipo presente). Solo lectura: el saldo vive en las vars.
    fn capas_efectivas(&self, idx: usize) -> Vec<CapaDef> {
        let Some(entidad) = self.entidades.get(idx) else {
            return Vec::new();
        };
        let mut capas = Vec::new();
        if let Some(def) = entidad
            .def
            .as_deref()
            .and_then(|nombre| self.spawn_defs.get(nombre))
        {
            capas.extend(def.capas.iter().cloned());
        }
        if entidad.contenedores.is_empty() {
            return capas;
        }
        for contenedor in entidad.contenedores_ordenados() {
            if !entidad.es_equipo(&contenedor) {
                continue;
            }
            let Some(bolsa) = entidad.contenedores.get(&contenedor) else {
                continue;
            };
            let mut items: Vec<&String> = bolsa
                .iter()
                .filter(|(_, cantidad)| **cantidad > 0)
                .map(|(item, _)| item)
                .collect();
            items.sort_unstable();
            for item in items {
                if let Some(def) = self.items.get(item) {
                    capas.extend(def.capas.iter().cloned());
                }
            }
        }
        capas
    }

    /// Aplica una capa al daño restante y devuelve lo que pasa a la
    /// siguiente capa/vida. El estado solo es la var de la entidad.
    fn aplicar_capa(&mut self, idx: usize, capa: &CapaDef, danio: i32, tipo: Option<&str>) -> i32 {
        if danio <= 0 {
            return danio;
        }
        let [drena, pasa] = capa.regla(tipo);
        let Some(entidad) = self.entidades.get(idx) else {
            return danio;
        };
        let Some(&valor) = entidad.vars.get(&capa.var) else {
            return danio;
        };
        let piso = entidad
            .vars_def
            .get(&capa.var)
            .and_then(|def| def.min)
            .unwrap_or(0)
            .max(0);
        let saldo = (valor - piso).max(0);
        let d = danio as i128;
        let drena = drena.max(0) as i128;
        let pasa = pasa.max(0) as i128;
        let (gastar, sale) = if drena == 0 {
            if saldo <= 0 {
                (0, danio)
            } else {
                let sale = (d * pasa / 100).clamp(0, i32::MAX as i128) as i32;
                (0, sale)
            }
        } else {
            let pide = d * drena / 100;
            if pide <= 0 {
                (0, danio)
            } else {
                let gasta = pide.min(saldo as i128);
                let numer = d * (pasa * gasta + 100 * (pide - gasta));
                let den = 100 * pide;
                let sale = (numer / den).clamp(0, i32::MAX as i128) as i32;
                (gasta as i64, sale)
            }
        };
        if gastar > 0 {
            if let Some(entidad) = self.entidades.get_mut(idx) {
                let actual = entidad.vars.get(&capa.var).copied().unwrap_or(0);
                let def_var = entidad.vars_def.get(&capa.var).cloned();
                let nuevo = match def_var {
                    Some(def_var) => fijar_var(actual, &def_var, VarOp::Add, -gastar),
                    None => actual.saturating_sub(gastar).max(0),
                };
                entidad.vars.insert(capa.var.clone(), nuevo);
            }
        }
        sale
    }

    /// Clasifica la procedencia `(dx, dy)` (vector del defensor al
    /// origen del golpe) en las tres zonas fijas respecto al rumbo:
    /// frente/popa son ±60° alrededor del rumbo y su opuesto (120° cada
    /// una), costado el resto. Producto punto entero, cero floats.
    fn clasificar_cara_impacto(
        &self,
        idx: usize,
        procedencia: Option<(i64, i64)>,
    ) -> Option<CaraImpacto> {
        let entidad = self.entidades.get(idx)?;
        entidad.giro?;
        let (dx, dy) = procedencia?;
        if dx == 0 && dy == 0 {
            return None;
        }
        let (fx, fy) = rumbo::vector(entidad.rumbo);
        let dx = dx as i128;
        let dy = dy as i128;
        let fx = fx as i128;
        let fy = fy as i128;
        let dot = dx * fx + dy * fy;
        if dot == 0 {
            return Some(CaraImpacto::Costado);
        }
        let norm2 = dx * dx + dy * dy;
        let facing2 = fx * fx + fy * fy;
        // cos(60°) = 1/2: 4·dot² >= |v|²·|rumbo|².
        let dentro_de_cono = 4 * dot * dot >= norm2 * facing2;
        if !dentro_de_cono {
            Some(CaraImpacto::Costado)
        } else if dot > 0 {
            Some(CaraImpacto::Frente)
        } else {
            Some(CaraImpacto::Espalda)
        }
    }

    /// Única puerta de daño a un cuerpo: blindaje direccional (una vez,
    /// antes de resistencias), resistencias (una vez) y capas ordenadas.
    /// Devuelve el monto que baja al HP y la cara golpeada; 0 si el
    /// cuerpo no recibe daño (inmortal, pasajero o todo absorbido).
    pub(super) fn resolver_golpe(
        &mut self,
        idx: usize,
        cantidad: i32,
        tipo: Option<&str>,
        atraviesa_suspension: bool,
        procedencia: Option<(i64, i64)>,
    ) -> (i32, Option<CaraImpacto>) {
        if cantidad <= 0 {
            return (0, None);
        }
        let Some(entidad) = self.entidades.get(idx) else {
            return (0, None);
        };
        // El pasajero suspendido no recibe daño directo salvo la orden
        // explícita `Danar` (bandera interna); un cuerpo sin HP es
        // inmortal y no drena capas.
        if (!atraviesa_suspension && matches!(entidad.ubicacion, Ubicacion::DentroDe(_)))
            || entidad.hp.is_none()
        {
            return (0, None);
        }
        let cara = self.clasificar_cara_impacto(idx, procedencia);
        let pct = self.entidades[idx]
            .blindaje_direccional
            .multiplicador(cara);
        let mut restante = Self::aplicar_porcentaje(cantidad, pct);
        if restante <= 0 {
            return (0, cara);
        }
        let resistencias = self.entidades[idx].resistencias.clone();
        restante = monto_tipado(restante, tipo, &resistencias);
        if restante <= 0 {
            return (0, cara);
        }
        let capas = self.capas_efectivas(idx);
        for capa in capas {
            restante = self.aplicar_capa(idx, &capa, restante, tipo);
            if restante <= 0 {
                break;
            }
        }
        (restante, cara)
    }

    fn aplicar_porcentaje(base: i32, pct: u16) -> i32 {
        let cantidad = base.max(0) as i128;
        (cantidad * pct as i128 / 100).clamp(0, i32::MAX as i128) as i32
    }

    /// Replica a los pasajeros de `vehiculo` la fracción entera
    /// `exposicion_pasajeros` del daño entrante (antes de las
    /// resistencias/capas del vehículo). Cada pasajero que siga
    /// `DentroDe(vehiculo)` recibe el mismo agresor y canal por
    /// `daniar_con_absorcion(..., true)`, con sus propias resistencias
    /// y capas. Se recorre la lista en orden de abordaje y se revalida
    /// cada id porque un pasajero puede morir y reindexar el mundo.
    pub(super) fn replicar_exposicion_pasajeros(
        &mut self,
        vehiculo: Id,
        cantidad_entrante: i32,
        agresor: Option<Id>,
        tipo: Option<&str>,
    ) {
        if cantidad_entrante <= 0 {
            return;
        }
        let Some(idx) = self.indice_por_id(vehiculo) else {
            return;
        };
        let exposicion = self.entidades[idx]
            .exposicion_pasajeros
            .min(crate::mundo::EXPOSICION_PASAJEROS_MAX) as i64;
        if exposicion == 0 {
            return;
        }
        let pasajeros = self.entidades[idx].pasajeros.clone();
        if pasajeros.is_empty() {
            return;
        }
        let replica = (cantidad_entrante as i64 * exposicion / 100) as i32;
        if replica <= 0 {
            return;
        }
        let tipo_propio = tipo.map(|t| t.to_string());
        for pid in pasajeros {
            let sigue_dentro = self.indice_por_id(pid).is_some_and(|pidx| {
                matches!(
                    self.entidades[pidx].ubicacion,
                    Ubicacion::DentroDe(v) if v == vehiculo
                )
            });
            if !sigue_dentro {
                continue;
            }
            self.daniar_con_absorcion(pid, replica, agresor, tipo_propio.as_deref(), true, None);
        }
    }

    fn daniar_con_absorcion(
        &mut self,
        id: Id,
        cantidad: i32,
        agresor: Option<Id>,
        tipo: Option<&str>,
        atraviesa_suspension: bool,
        procedencia: Option<(i64, i64)>,
    ) {
        let Some(idx) = self.indice_por_id(id) else {
            return;
        };
        let cantidad_entrante = cantidad;
        let (cantidad, cara) =
            self.resolver_golpe(idx, cantidad, tipo, atraviesa_suspension, procedencia);
        if !atraviesa_suspension {
            self.replicar_exposicion_pasajeros(id, cantidad_entrante, agresor, tipo);
        }
        if cantidad <= 0 {
            return;
        }
        // La réplica pudo matar pasajeros y reindexar `entidades`.
        let Some(idx) = self.indice_por_id(id) else {
            return;
        };
        let Some(hp) = self.entidades[idx].hp else {
            return;
        };
        let tipo_propio = tipo.map(|t| t.to_string());
        if hp as i64 - cantidad as i64 <= 0 {
            let pos = self.pos_drops_al_morir(idx);
            let drops = self.entidades[idx].drops.clone();
            // El golpe letal también es un `dano` (reglas globales); la
            // muerte va después.
            self.hechos.push(Hecho::Dano {
                victima: id,
                agresor,
                cantidad,
                canal: tipo_propio,
                cara,
            });
            self.hechos.push(Hecho::Muerte {
                victima: id,
                agresor,
            });
            if self.entidades[idx].anclado {
                self.invalidar_anclados();
            }
            let idx = self.resolver_pasajeros_al_retirar(idx);
            self.entidades.remove(idx);
            self.soltar_drops(pos, &drops);
        } else {
            self.entidades[idx].hp = Some((hp as i64 - cantidad as i64) as i32);
            self.hechos.push(Hecho::Dano {
                victima: id,
                agresor,
                cantidad,
                canal: tipo_propio,
                cara,
            });
        }
    }

    /// Detiene un cuerpo sin tocar su camino: al recargar un
    /// save, la velocidad instantánea del avatar no debe arrastrarlo; el
    /// `camino` de un `MoverA` sí se conserva. No es una orden: es una
    /// corrección de borde del driver al abrir.
    pub fn detener(&mut self, id: Id) {
        if let Some(entidad) = self.entidades.iter_mut().find(|entidad| entidad.id == id) {
            entidad.vel = (0, 0);
        }
    }

    /// Aplica un op de efecto instantáneo (impacto/área) sin pasar por
    /// el estado temporal; `AddVar` resuelve su `al_cero` al momento.
    fn aplicar_op_inmediato(&mut self, victima: Id, op: &EfectoOp, agresor: Option<Id>) {
        match op {
            EfectoOp::Dano { cantidad, canal } => {
                self.daniar_por(victima, *cantidad, agresor, canal.as_deref());
            }
            EfectoOp::Cura { cantidad } => {
                self.curar_por(victima, *cantidad, agresor);
            }
            EfectoOp::AddVar { var, value } => {
                let disparo = self
                    .indice_por_id(victima)
                    .and_then(|idx| self.entidades.get_mut(idx))
                    .and_then(|entidad| aplicar_var_entidad(entidad, var, VarOp::Add, *value));
                if let Some(destino) = disparo {
                    self.aplicar_al_cero_entidad_id(victima, destino, var);
                }
            }
        }
    }

    /// Impulso físico entero y determinista al blanco de un impacto o
    /// área: `empuje > 0` lo aleja de `origen`, `empuje < 0` lo atrae
    /// sin rebasar el origen (si la magnitud supera la distancia, queda
    /// exactamente en el origen). No-op si `empuje == 0`, la víctima es
    /// `anclado`, no existe o coincide con el origen (`dist == 0`).
    /// El desplazamiento se aplica por ejes con la misma colisión
    /// contra muros y bordes del mapa que el resto de la física.
    pub(super) fn aplicar_empuje_blanco(&mut self, victima: Id, origen: Pos, empuje: i32) {
        if empuje == 0 {
            return;
        }
        let Some(idx) = self.indice_por_id(victima) else {
            return;
        };
        let (pos, anclado, dominios, radio) = {
            let e = &self.entidades[idx];
            (e.pos, e.anclado, e.dominios, self.radio_efectiva(e))
        };
        if anclado {
            return;
        }
        let dx = pos.x as i64 - origen.x as i64;
        let dy = pos.y as i64 - origen.y as i64;
        let dist2 = dx * dx + dy * dy;
        if dist2 == 0 {
            return;
        }
        let dist = isqrt(dist2);
        if dist <= 0 {
            return;
        }
        let magnitud = empuje.unsigned_abs() as i64;
        if magnitud == 0 {
            return;
        }
        // Atractor: el desplazamiento no puede superar la distancia al
        // origen; al llegar exactamente se detiene (evita oscilación).
        let alcance = if empuje < 0 { magnitud.min(dist) } else { magnitud };
        let mx = (dx as i128 * alcance as i128 / dist as i128) as i64;
        let my = (dy as i128 * alcance as i128 / dist as i128) as i64;
        let (ex, ey) = if empuje > 0 { (mx, my) } else { (-mx, -my) };
        if ex == 0 && ey == 0 {
            return;
        }
        let mut nx = pos.x;
        let mut ny = pos.y;
        if let Some(mapa) = self.mapa.as_ref() {
            let terreno = Terreno {
                mapa: Some(mapa),
                casillas: &self.casillas,
                tile_pasa: &self.tile_pasa,
                tile_vista: &self.tile_vista,
                pasa_densa: None,
            };
            if ex != 0 {
                let hasta_x = sat_i32(nx as i64 + ex);
                nx = match cruce_bloqueado(
                    &terreno,
                    dominios,
                    ny,
                    nx,
                    hasta_x,
                    true,
                    radio,
                ) {
                    Some(limite) => limite,
                    None => hasta_x,
                };
            }
            if ey != 0 {
                let hasta_y = sat_i32(ny as i64 + ey);
                ny = match cruce_bloqueado(
                    &terreno,
                    dominios,
                    nx,
                    ny,
                    hasta_y,
                    false,
                    radio,
                ) {
                    Some(limite) => limite,
                    None => hasta_y,
                };
            }
            // Confinamiento al interior del mapa (los muros son el borde),
            // igual que la integración y la separación por solape.
            let max_x = mapa.ancho() as i64 * 1024 - 1;
            let max_y = mapa.alto() as i64 * 1024 - 1;
            let r = radio.max(0) as i64;
            if max_x >= 0 && max_y >= 0 {
                let min_x = r.clamp(0, i32::MAX as i64) as i32;
                let max_x_i = (max_x - r).max(r).clamp(0, i32::MAX as i64) as i32;
                if min_x <= max_x_i {
                    nx = nx.clamp(min_x, max_x_i);
                }
                let min_y = r.clamp(0, i32::MAX as i64) as i32;
                let max_y_i = (max_y - r).max(r).clamp(0, i32::MAX as i64) as i32;
                if min_y <= max_y_i {
                    ny = ny.clamp(min_y, max_y_i);
                }
            }
        } else {
            nx = sat_i32(nx as i64 + ex);
            ny = sat_i32(ny as i64 + ey);
        }
        self.entidades[idx].pos = Pos::new(nx, ny);
    }

    /// Cura un cuerpo desde fuera del paso; sin hp no hace nada.
    pub fn curar(&mut self, id: Id, cantidad: i32) {
        self.curar_por(id, cantidad, None);
    }

    /// Núcleo de curación: aplica el tope efectivo sin recortar una vida
    /// ya por encima de él y publica `Hecho::Cura` con el monto realmente
    /// curado y la vida/tope efectivos resultantes (también si cura 0).
    fn curar_por(&mut self, id: Id, cantidad: i32, agresor: Option<Id>) {
        let Some(idx) = self.indice_por_id(id) else {
            return;
        };
        let Some(hp) = self.entidades[idx].hp else {
            return;
        };
        let hp_max = self.estadisticas_efectivas(&self.entidades[idx]).hp_max;
        let curado = hp.saturating_add(cantidad.max(0));
        let nuevo = match hp_max {
            // Si la vida ya supera el tope efectivo (equipo perdido),
            // curar no la recorta: solo sube hasta el tope.
            Some(max) => curado.min(max).max(hp),
            None => curado,
        };
        self.entidades[idx].hp = Some(nuevo);
        self.hechos.push(Hecho::Cura {
            victima: id,
            agresor,
            cantidad: nuevo.saturating_sub(hp).max(0),
            hp: nuevo,
            hp_max,
        });
    }

    /// Suelta el botín de una muerte: un cuerpo-contenedor por
    /// ítem sorteado. La bolsa `principal` es lo que el jugador toma.
    pub(super) fn soltar_drops(&mut self, pos: Pos, drops: &[Drop]) {
        let (x, y) = pos.celda();
        for drop in drops {
            if drop.count == 0 || drop.chance == 0 {
                continue;
            }
            if self.rng.rango(100) >= drop.chance as u32 {
                continue;
            }
            agregar_stack(&mut self.drops, x, y, &drop.item, drop.count);
        }
    }

    pub fn estado_torretas(&self) -> Vec<(u32, Vec<TorretaVista>)> {
        self.entidades
            .iter()
            .map(|entidad| {
                (
                    entidad.id.0,
                    entidad
                        .torretas
                        .iter()
                        .map(|punto| TorretaVista {
                            nacimiento: {
                                let p = nacimiento_punto(
                                    entidad.pos.x as i64,
                                    entidad.pos.y as i64,
                                    entidad.rumbo,
                                    punto.rumbo,
                                    punto.offset,
                                    punto.canon,
                                );
                                (p.x, p.y)
                            },
                            rumbo: punto.rumbo,
                            cooldown: punto.cooldown,
                            lock: punto.lock.map(|id| id.0),
                            auto: punto.auto,
                            origen: punto
                                .origen
                                .as_ref()
                                .map(|origen| (origen.contenedor.clone(), origen.item.clone())),
                            ataque: punto.ataque.as_ref().map(|ataque| ataque.id.clone()),
                            alcance: punto.ataque.as_ref().map_or(0, |ataque| ataque.alcance),
                            carga: punto.carga,
                            cargando: punto.cargando,
                        })
                        .collect(),
                )
            })
            .collect()
    }

    /// Plantillas de proyectil cargadas; el driver las
    /// lee para pintar sus defs.
    pub fn plantillas_proy(&self) -> &[ProyectilDef] {
        &self.plantillas_proy
    }

}

pub(super) fn cada_efecto_default() -> u32 {
    20
}

/// Desplaza `centro` por un vector aleatorio del disco de radio
/// `dispersion` con el RNG del World: ángulo uniforme de la vuelta y raíz
/// cuadrada entera del
/// producto para repartir el área, no solo el anillo. Con
/// `dispersion <= 0` devuelve el centro sin consumir azar (el tiro
/// exacto no mueve el estado del RNG: replay idéntico).
pub(super) fn desplazar_disperso(rng: &mut Rng, centro: Pos, dispersion: i32, escala: i64) -> Pos {
    if dispersion <= 0 {
        return centro;
    }
    // Como el cono: se sortea siempre que hay declarado, aunque la
    // escala efectiva sea 0; el radio sí se escala.
    let efectiva = (dispersion as i64 * escala / 1024).max(0);
    let angulo = rng.rango(1024) as i32;
    let dentro = isqrt((rng.rango(1024) as i64 + 1) * efectiva * efectiva / 1024);
    let (cx, cy) = rumbo::vector(angulo);
    Pos::new(
        sat_i32(centro.x as i64 + cx as i64 * dentro / 1024),
        sat_i32(centro.y as i64 + cy as i64 * dentro / 1024),
    )
}

/// Magnitud inicial con dispersión de velocidad: `ini` escalada por
/// (1024 ± azar)/1024, con el mismo RNG
/// del World. Con `dispersion_vel <= 0` devuelve `ini` sin consumir
/// azar (la trayectoria histórica no se mueve).
pub(super) fn magnitud_dispersa(rng: &mut Rng, ini: i32, dispersion_vel: i32) -> i32 {
    if dispersion_vel <= 0 || ini <= 0 {
        return ini;
    }
    let azar = rng.rango((2 * dispersion_vel + 1) as u32) as i64 - dispersion_vel as i64;
    ((ini as i64 * (1024 + azar)) / 1024).max(1) as i32
}

/// Dirección de salida con dispersión angular: `dir` rotado por un
/// giro uniforme en [-dispersion_angulo, +dispersion_angulo] (1/1024
/// de vuelta), con el RNG del World. Con 0 devuelve `dir` sin
/// consumir azar: el stream histórico no se mueve.
pub(super) fn giro_disperso(rng: &mut Rng, dir: i32, dispersion_angulo: i32, escala: i64) -> i32 {
    if dispersion_angulo <= 0 {
        return dir;
    }
    // El sorteo siempre ocurre con lo declarado (aunque la escala
    // effective sea 0): el stream no depende del estado del tirador.
    let efectivo = (dispersion_angulo as i64 * escala / 1024).clamp(0, 1_048_576);
    let giro = rng.rango((2 * efectivo + 1) as u32) as i64 - efectivo;
    (dir as i64 + giro).rem_euclid(1024) as i32
}

pub(super) fn ordenar_objetivos_cuerpo(cuerpo: &mut Cuerpo) {
    if let Some(percepcion) = &mut cuerpo.percepcion {
        ordenar_lista_en(&mut percepcion.en);
    }
    if let Some(objetivo) = &mut cuerpo.perseguir {
        ordenar_objetivo_en(objetivo);
    }
    for torreta in &mut cuerpo.torretas {
        if let Some(objetivo) = &mut torreta.objetivo {
            ordenar_objetivo_en(objetivo);
        }
    }
}

/// Rumbo de casco que centra en su arco al blanco con lock de alguna
/// torreta lista (desempate por distancia angular y DPS de torreta).
/// `None` si ninguna torreta tiene arco+lock, si el casco no gira
/// (`giro` 0/ausente: un emplazamiento fijo no se recoloca) o si el
/// blanco ya no tiene posición. Lo lee el steering con el lock del
/// tick anterior.
pub(super) fn cobertura_casco(entidad: &Entidad, pos_de: &TablaIds) -> Option<i32> {
    match entidad.giro {
        Some(cadencia) if cadencia > 0 => {}
        _ => return None,
    }
    // (distancia angular, DPS aprox, candidato): a igual distancia
    // gana el punto de mayor daño por segundo; el orden estable por
    // índice de torreta zanja el resto.
    let mut mejor: Option<(i32, i32, i32)> = None;
    for torreta in &entidad.torretas {
        // Una torreta en manual no apunta a su lock: su arco no debe
        // seguir girando el casco por un blanco que ya no apunta.
        if torreta.manual_rumbo.is_some() && torreta.manual_ticks > 0 {
            continue;
        }
        let Some((centro, _apertura)) = torreta.arco else {
            continue;
        };
        let Some(lock) = torreta.lock else {
            continue;
        };
        let Some(&(tx, ty)) = pos_de.get(&lock) else {
            continue;
        };
        let beta = rumbo::angulo(tx as i64 - entidad.pos.x as i64, ty as i64 - entidad.pos.y as i64);
        // Apuntar el casco al centro del blanco en vez de clavarlo en el
        // borde del arco: el borde dejaba cualquier desfase de un tick
        // (boca del cañón desplazada, blanco en movimiento) fuera de
        // `apertura/2` y bloqueaba el disparo aunque la torreta gire.
        // Con el blanco centrado sobra ±mitad de margen.
        let candidato = (beta - centro).rem_euclid(rumbo::VUELTA);
        let actual = entidad.rumbo;
        let dist = rumbo::diferencia(actual, candidato).abs();
        let dps = torreta
            .ataque
            .as_ref()
            .map(|a| a.danio * 30 / (a.cadencia as i32 + 1))
            .unwrap_or(0);
        if mejor.is_none_or(|(dist_mejor, dps_mejor, _)| {
            dist < dist_mejor || (dist == dist_mejor && dps > dps_mejor)
        }) {
            mejor = Some((dist, dps, candidato));
        }
    }
    mejor.map(|(_, _, candidato)| candidato)
}

/// Escala de puntería al nacer: la var declarada por la plantilla en
/// la entidad que dispara (1/1024 = ×1); sin var o sin declarar, ×1.
/// La leen el cono y el disco; la magnitud (`dispersion_vel`) no.
pub(super) fn escala_para(origen: &Entidad, plantilla: &ProyectilDef) -> i64 {
    plantilla
        .dispersion_escala_var
        .as_ref()
        .and_then(|nombre| mapa_get_corto(&origen.vars, nombre.as_str()).copied())
        .unwrap_or(1024)
        .max(0)
}

/// ¿El segmento `a→b` cruza el punto `p` a menos de `radio` (el
/// fuse de punto de llegada)? Incluye el extremo inicial: un
/// nacimiento ya sobre el punto revienta en el primer tick de vuelo
/// en vez de esperar el respaldo de TTL.
pub(super) fn cruza_punto(a: Pos, b: Pos, p: Pos, radio: i64) -> bool {
    distancia_segmento_punto(
        (a.x as i64, a.y as i64),
        (b.x as i64, b.y as i64),
        (p.x as i64, p.y as i64),
    ) <= radio
}

/// Punto de llegada de un nacimiento sin blanco fijado: el
/// rumbo `dir` desde `desde` a `alcance` unidades. Lo comparten el
/// cuerpo sin torretas, el disparo manual sin lock y los splits sin
/// destino heredado.
pub(super) fn punto_a_rumbo(desde: Pos, dir: i32, alcance: i64) -> Pos {
    let (ux, uy) = rumbo::vector(dir);
    Pos::new(
        sat_i32(desde.x as i64 + ux as i64 * alcance.max(0) / 1024),
        sat_i32(desde.y as i64 + uy as i64 * alcance.max(0) / 1024),
    )
}

/// Magnitud inicial con herencia del lanzador: suma `hereda`
/// (fracción 0..=1024) de la componente de `vel_lanzador` sobre el
/// rumbo `dir`. Solo cambia la rapidez a lo largo del tiro; la
/// dirección queda intacta para que `punto_llegada` no se desvíe.
pub(super) fn magnitud_con_herencia(
    dir: i32,
    ini: i64,
    hereda: i32,
    vel_lanzador: (i32, i32),
) -> i64 {
    if hereda <= 0 {
        return ini;
    }
    let (ux, uy) = rumbo::vector(dir);
    let proyeccion =
        ((ux as i64 * vel_lanzador.0 as i64 + uy as i64 * vel_lanzador.1 as i64) / 1024) as i64;
    ini + (hereda as i64 * proyeccion) / 1024
}

/// Rumbo de apuntado hacia un blanco desde el **pivote** del cuerpo
/// (centro del casco, no la boca del cañón): con ataque de proyectil
/// predice el intercepto usando la velocidad tope de la plantilla;
/// instantáneo apunta al centro. Misma fórmula para la IA y la
/// designación manual. El pivote es el punto fijo del apuntado con
/// cañón largo: usar la boca situada con el rumbo del tick anterior
/// desplazaba el deseo fuera del arco al moverse (y bloqueaba el tiro).
/// `vel_def` es la velocidad de la plantilla ya resuelta por el
/// llamador: evita buscar la plantilla por id en cada apuntado.
/// Con `predecir` (opt-in de la torreta) usa la cuadrática exacta
/// (`predecir_impacto_con_canon`) descontando `canon` del recorrido de
/// vuelo y cae a la posición actual si no hay intercepto; sin la bandera
/// conserva la predicción lineal histórica desde el pivote. La
/// predicción asume velocidad constante del blanco y del proyectil (sin
/// `acel`, `fric` ni `hereda_velocidad`).
pub(super) fn rumbo_hacia_blanco(
    origen: Pos,
    canon: i32,
    ataque: &AtaqueDef,
    objetivo: &Entidad,
    vel_def: Option<i32>,
    predecir: bool,
) -> i32 {
    let dx = objetivo.pos.x as i64 - origen.x as i64;
    let dy = objetivo.pos.y as i64 - origen.y as i64;
    if ataque.tipo == TipoAtaque::Proyectil
        && let Some(vel_def) = vel_def.filter(|v| *v > 0)
    {
        if predecir {
            return match predecir_impacto_con_canon(
                origen,
                canon,
                vel_def,
                objetivo.pos,
                objetivo.vel,
            ) {
                Some(pos) => rumbo::angulo(
                    pos.x as i64 - origen.x as i64,
                    pos.y as i64 - origen.y as i64,
                ),
                None => rumbo::angulo(dx, dy),
            };
        }
        let dist = isqrt(dx * dx + dy * dy);
        return rumbo::angulo(
            dx + objetivo.vel.0 as i64 * dist / vel_def as i64,
            dy + objetivo.vel.1 as i64 * dist / vel_def as i64,
        );
    }
    rumbo::angulo(dx, dy)
}

/// Punto central (sin dispersión) donde revienta un proyectil de mecha
/// fija disparado por la torreta `torreta_idx` con rumbo `dir`. Repite
/// la integración de `paso` para el tramo balístico (fricción por tick
/// antes de mover) solo para la previsualización de puntería; no consume
/// RNG ni muta el mundo. `None` si el proyectil detona en punto
/// (`punto_llegada`), no tiene área al expirar, o su vuelo no es
/// balístico puro (`guiado`/`acel` lo desvían o aceleran y la proyección
/// no los replica). Si además `colision: todo` y
/// `al_expirar.detona_al_impactar: true`, corta en el primer choque
/// contra muro o cuerpo visible con el mismo punto de detonación que
/// `paso`; un cuerpo oculto tras niebla/velo no recorta la mira, aunque
/// el proyectil real sí pueda interceptarlo en vuelo.
impl Mundo {
    pub(crate) fn previsualizar_mecha_fija(
        &self,
        origen: &Entidad,
        torreta_idx: usize,
        plantilla: &ProyectilDef,
        dir: i32,
    ) -> Option<(i32, i32)> {
        if plantilla.punto_llegada
            || plantilla.al_expirar.is_none()
            || plantilla.guiado.is_some()
            || plantilla.acel > 0
        {
            return None;
        }
        let punto = origen.torretas.get(torreta_idx)?;
        let ataque = punto.ataque_efectivo();
        let politica_blanco = ataque
            .as_ref()
            .map(|ataque| ataque.politica_blanco)
            .unwrap_or_default();
        let dominios_ataque = ataque.as_ref().and_then(|ataque| ataque.dominios_ataque);
        let sin_los = ataque
            .as_ref()
            .is_some_and(|ataque| ataque.sin_los_efectivo());
        let detona_al_impactar = plantilla.colision == Colision::Todo
            && plantilla.rebotes == 0
            && plantilla
                .al_expirar
                .as_ref()
                .is_some_and(|area| area.detona_al_impactar);
        let nac = nacimiento_punto(
            origen.pos.x as i64,
            origen.pos.y as i64,
            origen.rumbo,
            dir,
            punto.offset,
            punto.canon,
        );
        let ini_base = plantilla.vel_inicial.unwrap_or(plantilla.vel) as i64;
        let ini = magnitud_con_herencia(dir, ini_base, plantilla.hereda_velocidad, origen.vel);
        let (cx, cy) = rumbo::vector(dir);
        let mut vel = (
            ((cx as i64 * ini) / 1024) as i32,
            ((cy as i64 * ini) / 1024) as i32,
        );
        let mut pos = nac;
        for _ in 0..plantilla.ttl {
            vel = aplicar_friccion(vel, plantilla.fric);
            let previa = pos;
            pos.desplazar(vel.0, vel.1);
            if !detona_al_impactar {
                continue;
            }
            let mut t_cuerpo: Option<(i64, i64)> = None;
            let radio_proyectil = plantilla.radio.max(0) as i64;
            for entidad in &self.entidades {
                if entidad.id == origen.id
                    || matches!(entidad.ubicacion, Ubicacion::DentroDe(_))
                    || !entidad.colision_proyectiles
                {
                    continue;
                }
                if !self.admite_bando_ataque(
                    politica_blanco,
                    origen.bando.as_deref(),
                    entidad.bando.as_deref(),
                ) || !admite_dominio_ataque(dominios_ataque, entidad.dominios)
                {
                    continue;
                }
                let visible = sin_los
                    || (origen.vista == 0 && origen.vista_presupuesto.is_none())
                    || self.linea_de_tiro_presupuesto(
                        origen.vista,
                        origen.vista_presupuesto,
                        origen.pos.celda(),
                        entidad.pos.celda(),
                    );
                if !visible {
                    continue;
                }
                let radio_total = radio_proyectil + self.radio_efectiva(entidad) as i64;
                let Some(entrada) = entrada_segmento_circulo(
                    (previa.x as i64, previa.y as i64),
                    (pos.x as i64, pos.y as i64),
                    (entidad.pos.x as i64, entidad.pos.y as i64),
                    radio_total,
                ) else {
                    continue;
                };
                let dist = distancia_segmento_punto(
                    (previa.x as i64, previa.y as i64),
                    (pos.x as i64, pos.y as i64),
                    (entidad.pos.x as i64, entidad.pos.y as i64),
                );
                if t_cuerpo.is_none_or(|(mejor_t, mejor_dist)| {
                    entrada < mejor_t || (entrada == mejor_t && dist < mejor_dist)
                }) {
                    t_cuerpo = Some((entrada, dist));
                }
            }
            let t_muro = self.mapa.as_ref().and_then(|mapa| {
                super::navegacion::celda_solida_en_trayecto_t_en(
                    mapa,
                    &previa,
                    &pos,
                    plantilla.radio.max(1),
                )
            });
            if let Some((entrada, _)) = t_cuerpo
                && t_muro.is_none_or(|(_, t)| entrada <= t)
            {
                let centro = super::paso::punto_en_trayecto((previa.x, previa.y), pos, entrada);
                return Some((centro.x, centro.y));
            }
            if let Some((_, t)) = t_muro
                && let Some(mapa) = self.mapa.as_ref()
            {
                let centro = super::paso::centro_impacto_muro(mapa, (previa.x, previa.y), pos, t);
                return Some((centro.x, centro.y));
            }
        }
        Some((pos.x, pos.y))
    }
}

/// Nacimiento de la bala de un punto: offset rotado con el casco más
/// `canon` sobre el rumbo del cañón, todo a escala 1024 (piso entero).
pub(super) fn nacimiento_punto(
    pos_x: i64,
    pos_y: i64,
    casco: i32,
    punto_rumbo: i32,
    offset: (i32, i32),
    canon: i32,
) -> Pos {
    let (cs, sn) = rumbo::vector(casco);
    let (ox, oy) = (offset.0 as i64, offset.1 as i64);
    let (cx, cy) = rumbo::vector(punto_rumbo);
    Pos::new(
        sat_i32(
            pos_x + (ox * cs as i64 - oy * sn as i64) / 1024 + (cx as i64 * canon as i64 / 1024),
        ),
        sat_i32(
            pos_y + (ox * sn as i64 + oy * cs as i64) / 1024 + (cy as i64 * canon as i64 / 1024),
        ),
    )
}

impl Mundo {
    /// Valida un blanco designado para una torreta concreta y
    /// devuelve el rumbo deseado hacia su intercepto. Misma regla para
    /// el apuntado del paso y la proyección `propio`: rango, arco,
    /// visión/LOS, bando y dominio.
    pub(crate) fn elegibilidad_designada(
        &self,
        actor: Id,
        torreta_idx: usize,
        objetivo_id: Id,
    ) -> Result<i32, MotivoDesignacion> {
        let Some(actor_idx) = self.indice_por_id(actor) else {
            return Err(MotivoDesignacion::SinArmas);
        };
        let Some(actor_e) = self.entidades.get(actor_idx) else {
            return Err(MotivoDesignacion::SinArmas);
        };
        let Some(torreta) = actor_e.torretas.get(torreta_idx) else {
            return Err(MotivoDesignacion::SinArmas);
        };
        let Some(ataque) = torreta.ataque_efectivo() else {
            return Err(MotivoDesignacion::SinArmas);
        };
        let Some(obj) = self
            .indice_por_id(objetivo_id)
            .and_then(|idx| self.entidades.get(idx))
        else {
            return Err(MotivoDesignacion::SinObjetivo);
        };
        if objetivo_id == actor
            || !matches!(obj.ubicacion, Ubicacion::Libre)
            || obj.sin_blanco
        {
            return Err(MotivoDesignacion::SinObjetivo);
        }
        let nac = nacimiento_punto(
            actor_e.pos.x as i64,
            actor_e.pos.y as i64,
            actor_e.rumbo,
            torreta.rumbo,
            torreta.offset,
            torreta.canon,
        );
        let dx = obj.pos.x as i64 - nac.x as i64;
        let dy = obj.pos.y as i64 - nac.y as i64;
        if isqrt(dx * dx + dy * dy) > ataque.alcance as i64 {
            return Err(MotivoDesignacion::FueraDeAlcance);
        }
        let vel_def = ataque
            .proyectil
            .as_ref()
            .and_then(|pid| self.plantillas_proy.iter().find(|p| &p.id == pid))
            .map(|p| p.vel);
        let pivote = Pos::new(actor_e.pos.x, actor_e.pos.y);
        let deseo = rumbo_hacia_blanco(
            pivote,
            torreta.canon,
            &ataque,
            obj,
            vel_def,
            torreta.predecir,
        );
        if let Some((centro, apertura)) = torreta.arco {
            let base = (actor_e.rumbo + centro).rem_euclid(rumbo::VUELTA);
            if rumbo::diferencia(base, deseo).abs() > apertura / 2 {
                return Err(MotivoDesignacion::FueraDeArco);
            }
        }
        let visible = ataque.sin_los_efectivo()
            || (actor_e.vista == 0 && actor_e.vista_presupuesto.is_none())
            || self.linea_de_tiro_presupuesto(
                actor_e.vista,
                actor_e.vista_presupuesto,
                (actor_e.pos.x.div_euclid(1024), actor_e.pos.y.div_euclid(1024)),
                obj.pos.celda(),
            );
        if !visible {
            return Err(MotivoDesignacion::SinVision);
        }
        if !self.admite_bando_ataque(
            ataque.politica_blanco,
            actor_e.bando.as_deref(),
            obj.bando.as_deref(),
        ) {
            return Err(MotivoDesignacion::MismoBando);
        }
        if !admite_dominio_ataque(ataque.dominios_ataque, obj.dominios) {
            return Err(MotivoDesignacion::FueraDeDominio);
        }
        Ok(deseo)
    }
}

/// Clamp por magnitud, entero y determinista.
/// Multiplicador de terreno en 1/1024 sobre una estadística base. El
/// tope recorta `agilidad`/`fric` (0..=1024); `vel_max` pasa i32::MAX.
/// La base guardada no se muta: el efecto se recalcula cada tick.
fn multiplicar_stat(base: i32, mult: i32, tope: i32) -> i32 {
    if mult == 1024 {
        return base;
    }
    ((base as i64 * mult as i64 / 1024).clamp(0, tope as i64)) as i32
}

/// Aplica un modificador a un valor. `Mult` usa la misma semilla 1024
/// que el terreno y satura a `i32::MAX`; las sumas saturan.
fn aplicar_valor(valor: &mut i32, modificador: Modificador) {
    match modificador.op {
        Op::Add => *valor = valor.saturating_add(modificador.valor),
        Op::Mult => *valor = multiplicar_stat(*valor, modificador.valor, i32::MAX),
    }
}

pub(super) fn aplicar_a_stat(stats: &mut Estadisticas, modificador: Modificador) {
    match modificador.stat {
        Stat::VelMax => aplicar_valor(&mut stats.vel_max, modificador),
        Stat::Agilidad => aplicar_valor(&mut stats.agilidad, modificador),
        Stat::Fric => aplicar_valor(&mut stats.fric, modificador),
        Stat::HpMax => {
            if let Some(max) = stats.hp_max.as_mut() {
                aplicar_valor(max, modificador);
            }
        }
        Stat::Radio => aplicar_valor(&mut stats.radio, modificador),
    }
}

/// Monto resuelto de un golpe tipado: la víctima declara un
/// porcentaje por tipo (100 = neutro, 0 = inmune, >100 = débil);
/// un tipo no declarado cae a la llave `default` si existe (el
/// default legado de tala) y si no, a neutro. Entero
/// truncado, nunca negativo: es la única puerta por la que un tipo
/// se convierte en números, para todo vehículo de daño.
pub(super) fn monto_tipado(base: i32, tipo: Option<&str>, resistencias: &HashMap<String, i32>) -> i32 {
    let cantidad = base.max(0) as i64;
    let pct = tipo
        .and_then(|t| mapa_get_corto(resistencias, t))
        .or_else(|| mapa_get_corto(resistencias, "default"))
        .copied()
        .unwrap_or(100)
        .max(0) as i64;
    (cantidad * pct / 100).clamp(0, i32::MAX as i64) as i32
}
