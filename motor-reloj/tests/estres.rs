//! Arnés de caos: mundos aleatorios con órdenes aleatorias
//! para que un bug se deje ver. Tres fuentes de verdad:
//! (1) invariantes: ningún cuerpo ocupa una celda sólida;
//! (2) determinismo: mismo seed + mismos inputs = misma historia;
//! (3) regresión: un mob apoyado en la cara de un muro
//! conserva su eje paralelo (el contacto tangencial es apoyo, no
//! ocupación) — antes de ese fix el cuerpo se quedaba pegado.

use motor_reloj::{Colision, Cuerpo, HpAlTransformar, Mapa, Mundo, Objetivo, Orden, Pos, ProyectilDef};
use std::collections::HashMap;

use motor_reloj::rng::Rng;
use std::sync::atomic::{AtomicU64, Ordering};

static MAPA_SEQ: AtomicU64 = AtomicU64::new(0);

fn mapa_desde_texto(texto: &str) -> Mapa {
    let bytes = mapa_mvsr::compilar_mapa(texto, "#").expect("mapa ASCII válido");
    let seq = MAPA_SEQ.fetch_add(1, Ordering::Relaxed);
    let ruta = std::env::temp_dir().join(format!(
        "mvsr-estres-{}-{seq}.map.bin",
        std::process::id()
    ));
    std::fs::write(&ruta, bytes).expect("escribe el binario de test");
    let mapa = Mapa::desde_binario(&ruta).expect("carga el binario de test");
    std::fs::remove_file(ruta).ok();
    mapa
}

fn mapa_aleatorio(semilla: u64) -> Mapa {
    let mut rng = Rng::new(semilla);
    // Borde sólido + rocas sueltas en el interior: el peor escenario
    // para el clamp contra muros (esquinas y rincones muertos).
    let ancho = 30u32;
    let alto = 16u32;
    let mut filas: Vec<String> = Vec::with_capacity(alto as usize);
    for y in 0..alto {
        let mut fila = String::with_capacity(ancho as usize);
        for x in 0..ancho {
            let borde = x == 0 || y == 0 || x == ancho - 1 || y == alto - 1;
            let interior = x >= 2 && x < ancho - 2 && y >= 2 && y < alto - 2;
            if borde || (interior && rng.rango(100) < 12) {
                fila.push('#');
            } else {
                fila.push('.');
            }
        }
        filas.push(fila);
    }
    let texto = filas.join("\n");
    mapa_desde_texto(&texto)
}

fn circulo(mapa: &Mapa, x: i32, y: i32, radio: i32) -> bool {
    let r: i64 = radio as i64;
    let cx_min = (x as i64 - r).div_euclid(1024);
    let cx_max = (x as i64 + r).div_euclid(1024);
    let cy_min = (y as i64 - r).div_euclid(1024);
    let cy_max = (y as i64 + r).div_euclid(1024);
    for cy in cy_min..=cy_max {
        for cx in cx_min..=cx_max {
            if !mapa.es_solida(cx as i32, cy as i32) {
                continue;
            }
            let cell_x_min = cx as i64 * 1024;
            let cell_x_max = cell_x_min + 1024;
            let cell_y_min = cy as i64 * 1024;
            let cell_y_max = cell_y_min + 1024;
            // Punto de la celda más cercano al centro del círculo:
            // si la distancia es estrictamente menor que el radio, el
            // círculo entra en la celda; un tangentazo exacto en la
            // cara es el cuerpo apoyado contra la pared (legal).
            let near_x = (x as i64).clamp(cell_x_min, cell_x_max);
            let near_y = (y as i64).clamp(cell_y_min, cell_y_max);
            let dx = x as i64 - near_x;
            let dy = y as i64 - near_y;
            if dx * dx + dy * dy < r * r {
                return true;
            }
        }
    }
    false
}

fn mundo_aleatorio(semilla: u64, cuerpos: usize) -> Mundo {
    let mut rng = Rng::new(semilla);
    let mapa = mapa_aleatorio(semilla);
    let mut mundo = Mundo::nuevo(semilla).con_mapa(mapa);
    for i in 0..cuerpos {
        let radio = 409;
        let mut intentos = 0;
        let (px, py) = loop {
            let cx = 1 + rng.rango(28) as i64;
            let cy = 1 + rng.rango(14) as i64;
            let x = cx * 1024 + 512;
            let y = cy * 1024 + 512;
            if intentos > 200 {
                panic!("no había celda libre para el cuerpo {i} (intentos > 200)");
            }
            if !circulo(&mundo.mapa().expect("con mapa"), x as i32, y as i32, radio) {
                break (x as i32, y as i32);
            }
            intentos += 1;
        };
        let vel_max = [0, 1024, 2048, 4096][rng.rango(4) as usize];
        let agilidad = [128, 512, 1024][rng.rango(3) as usize];
        let hp = if rng.rango(3) == 0 { Some(rng.rango(5) as i32 + 1) } else { None };
        mundo.engendrar_def(
            Pos::new(px, py),
            (0, 0),
            &format!("e{i}"),
            Cuerpo {
                vel_max,
                vel_min: 0,
                enfocar: None,
                agilidad,
                giro: None,
                avanza: false,
                desviacion_max: 0,
                giro_en_sitio: true,
                vel_giro: None,
                giro_por_velocidad: Vec::new(),
                volumen: 1,
                capacidad_volumen: 0,
                radio_embarque: 2048,
                masa: 1,
                transporte_al_morir: Default::default(),
                exposicion_pasajeros: 0,
                anclado: false,
                traspasable: false,
                colision_proyectiles: true,
                sin_blanco: false,
                sin_efectos: false,
                campo: None,
                hp_al_transformar: HpAlTransformar::Conservar,
                seguir_ruta: false,
                dominios: 0,
                vista: 0,
                vista_presupuesto: None,
                torretas: Vec::new(),
                concentrar_fuego: false,
                fric: [0, 64, 256][rng.rango(3) as usize],
                perseguir: None,
                hp,
                hp_max: hp,
                capas: Vec::new(),
                resistencias: HashMap::new(),
                blindaje_direccional: Default::default(),
                radio,
                vars: HashMap::new(),
                tags: Vec::new(),
                bando: None,
                contenedores: HashMap::new(),
                contenedores_def: HashMap::new(),
                percepcion: None,
                reacciones: Vec::new(),
                utilidad: None,
                drops: Vec::new(),
                recetas: Vec::new(),
                engendrables: Vec::new(),
                fsm: None,
                genera: None,
            },
        );
    }
    mundo = mundo.con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 40,
        danio: 1,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Todo,
        al_expirar: None,
        al_impactar: None,
        punto_llegada: false,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,
        efectos: Vec::new(),
        rebotes: 0,
        empuje_blanco: 0,
    }]);
    mundo
}

fn orden_aleatoria(mundo: &Mundo, rng: &mut Rng) -> Vec<Orden> {
    let mut ordenes = Vec::new();
    for e in mundo.entidades() {
        let id = e.id;
        let giro = rng.rango(1024) as i32;
        match rng.rango(10) {
            0..=6 => {
                // Velocidad en una dirección aleatoria.
                let dx = rng.siguiente() as i64;
                let dy = rng.siguiente() as i64;
                let mag = ((dx as i128 * dx as i128 + dy as i128 * dy as i128) as f64).sqrt() as i64;
                let (mut sx, mut sy) = (dx as i32, dy as i32);
                if mag > 0 {
                    sx = (dx as i128 * 2048 / mag as i128) as i32;
                    sy = (dy as i128 * 2048 / mag as i128) as i32;
                }
                ordenes.push(Orden::Velocidad { id, vel: (sx, sy) });
            }
            7..=8 => {
                if e.giro.is_some() {
                    ordenes.push(Orden::Rumbo { id, angulo: giro });
                } else {
                    ordenes.push(Orden::Velocidad { id, vel: (0, 0) });
                }
            }
            _ => {
                // Disparo desde el centro con plantilla declarada.
                if !mundo.plantillas_proy().is_empty() {
                    let dx = rng.siguiente() as i64;
                    let dy = rng.siguiente() as i64;
                    let mag = ((dx as i128 * dx as i128 + dy as i128 * dy as i128) as f64).sqrt() as i64;
                    let (mut rx, mut ry) = (1024, 0);
                    if mag > 0 {
                        rx = (dx as i128 * 1024 / mag as i128) as i32;
                        ry = (dy as i128 * 1024 / mag as i128) as i32;
                    }
                    ordenes.push(Orden::Disparo { id, def: "piedra".into(), rumbo: (rx, ry), torreta: 999 });
                }
            }
        }
    }
    ordenes
}

#[test]
fn caos_no_viola_los_muros() {
    for semilla in [7u64, 12345, 999999, 2026, 777, 31415] {
        let mut mundo = mundo_aleatorio(semilla, 40);
        let mut rng = Rng::new(semilla.wrapping_add(1));
        for _ in 0..120 {
            let ordenes = orden_aleatoria(&mundo, &mut rng);
            mundo.paso(&ordenes);
            let mapa = mundo.mapa().expect("con mapa");
            for e in mundo.entidades() {
                if circulo(&mapa, e.pos.x, e.pos.y, e.radio) {
                    for e in mundo.entidades() {
                        println!("  id {} pos {},{} cell {},{}", e.id.0, e.pos.x, e.pos.y, e.pos.x.div_euclid(1024), e.pos.y.div_euclid(1024));
                    }
                    panic!(
                        "semilla {semilla}: el cuerpo {} quedó dentro de un muro (pos {},{})",
                        e.id.0, e.pos.x, e.pos.y
                    );
                }
            }
        }
    }
}

#[test]
fn caos_es_determinista() {
    for semilla in [7u64, 12345, 999999, 2026] {
        let mut a = mundo_aleatorio(semilla, 24);
        let mut b = mundo_aleatorio(semilla, 24);
        let mut rng_a = Rng::new(semilla.wrapping_add(1));
        let mut rng_b = Rng::new(semilla.wrapping_add(1));
        for _ in 0..150 {
            let ordenes_a = orden_aleatoria(&a, &mut rng_a);
            let ordenes_b = orden_aleatoria(&b, &mut rng_b);
            a.paso(&ordenes_a);
            b.paso(&ordenes_b);
        }
        assert_eq!(
            a.estado_cuantizado(),
            b.estado_cuantizado(),
            "semilla {semilla}: mismo caos deja historia distinta"
        );
    }
}

////////////////////////////////////////////////////////////////
// Regresión del Corte 17 (pared de ancho completo): un mob apoyado
// en la cara de un muro conserva el eje paralelo. Antes del fix, al
// terminar el clamp el cuerpo quedaba tangente exacto y el barrido
// del eje perpendicular trataba la pared tangencial como ocupada:
// el eje en paralelo moría con cada roce (reported 2026-11-17).
////////////////////////////////////////////////////////////////

fn cuerpo_standard(vel_max: i32, agilidad: i32, persigue: Option<Objetivo>) -> Cuerpo {
    Cuerpo {
        vel_max,
        vel_min: 0,
        enfocar: None,
        agilidad,
        giro: None,
        avanza: false,
        desviacion_max: 0,
        giro_en_sitio: true,
        vel_giro: None,
        giro_por_velocidad: Vec::new(),
        volumen: 1,
        capacidad_volumen: 0,
        radio_embarque: 2048,
        masa: 1,
        transporte_al_morir: Default::default(),
        exposicion_pasajeros: 0,
        anclado: false,
        traspasable: false,
        colision_proyectiles: true,
        sin_blanco: false,
        sin_efectos: false,
        campo: None,
        hp_al_transformar: HpAlTransformar::Conservar,
        seguir_ruta: false,
        dominios: 0,
        vista: 0,
        vista_presupuesto: None,
        torretas: Vec::new(),
        concentrar_fuego: false,
        fric: 0,
        perseguir: persigue,
        hp: None,
        hp_max: None,
        capas: Vec::new(),
        resistencias: HashMap::new(),
        blindaje_direccional: Default::default(),
        radio: 409,
        vars: HashMap::new(),
        tags: Vec::new(),
        bando: None,
        contenedores: HashMap::new(),
        contenedores_def: HashMap::new(),
        percepcion: None,
        reacciones: Vec::new(),
        utilidad: None,
        drops: Vec::new(),
        recetas: Vec::new(),
        engendrables: Vec::new(),
        fsm: None,
        genera: None,
    }
}

fn mundo_muro(
    mapa_txt: &str,
    ogro: (i32, i32),
    jugador: (i32, i32),
) -> (Mundo, motor_reloj::Id, motor_reloj::Id) {
    let mapa = mapa_desde_texto(mapa_txt);
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
    let j = mundo.engendrar_def(Pos::new(jugador.0, jugador.1), (0, 0), "jugador", cuerpo_standard(2048, 1024, None));
    let o = mundo.engendrar_def(
        Pos::new(ogro.0, ogro.1),
        (0, 0),
        "ogro",
        cuerpo_standard(1792, 384, Some(Objetivo::Fijo("jugador".into()))),
    );
    (mundo, j, o)
}

fn cuerpo_pos(mundo: &Mundo, id: motor_reloj::Id) -> (i32, i32) {
    let e = mundo.entidades().iter().find(|e| e.id == id).expect("entidad viva");
    (e.pos.x, e.pos.y)
}

const PARED_H: &str = "########\n#......#\n#......#\n########\n#......#\n#......#\n#......#\n########\n";

#[test]
fn pared_horizontal_no_congela_el_eje_paralelo() {
    let (mut mundo, jugador, ogro) = mundo_muro(PARED_H, (4608, 1536), (4608, 5632));
    let spawn_x = 4608;
    // Barrido monotónico: con el bug del Corte 17 el ogro quedaba
    // tangente exacto al muro superior y su eje horizontal moría.
    for _ in 0..40 {
        mundo.paso(&[Orden::Velocidad { id: jugador, vel: (2048, 0) }]);
    }
    let (ox, _) = cuerpo_pos(&mundo, ogro);
    assert!(
        ox - spawn_x >= 2 * 1024,
        "el ogro quedó pegado contra el muro (x fija en {ox} tras 40 ticks)"
    );
}

const PARED_V: &str = "############\n#.#........#\n#.#........#\n#.#........#\n#.#........#\n#.#........#\n#.#........#\n#.#........#\n############\n";

#[test]
fn pared_vertical_no_congela_el_eje_paralelo() {
    let (mut mundo, jugador, ogro) = mundo_muro(PARED_V, (1024 + 512, 4096 + 512), (9 * 1024 + 512, 4096 + 512));
    let spawn_y = 4096 + 512;
    // Barrido monotónico: con el bug del Corte 17 el ogro quedaba
    // tangente exacto al muro izquierdo y su eje vertical moría.
    for _ in 0..40 {
        mundo.paso(&[Orden::Velocidad { id: jugador, vel: (0, 2048) }]);
    }
    let (_, oy) = cuerpo_pos(&mundo, ogro);
    assert!(
        oy - spawn_y >= 2 * 1024,
        "el ogro quedó pegado contra el muro (y fija en {oy} tras 40 ticks)"
    );
}
