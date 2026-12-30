//! Suite de benchmarks determinista de `Mundo::paso` y del roundtrip de save.
//!
//! Uso (siempre en release):
//!   cargo run --release --example benchmarks
//!   cargo run --release --example benchmarks -- --completo
//!   cargo run --release --example benchmarks -- navegacion_anclados
//!   cargo run --release --example benchmarks -- --ticks 5 navegacion_anclados
//!
//! Solo std: `Instant` para medir y `black_box` para evitar que el compilador
//! elimine el trabajo. El setup y la compilación/carga del mapa quedan fuera
//! del cronómetro; el loop medido no hace I/O ni asignaciones extra.

use std::hint::black_box;
use std::time::Instant;

use motor_reloj::agencia::digest;
use motor_reloj::{
    AtaqueDef, Colision, CondicionReaccion, Condition, Cuerpo, EfectoDef, EfectoOp, FalloffArea,
    ImpactoArea, Intencion, Mapa, Mundo, Objetivo, Orden, Percepcion, PoliticaBlanco, Pos,
    ProyectilDef, RadioSinLos, Ranura, Reaccion, SaveMvsr, TipoAtaque, Torreta, VarDef,
};

const SEMILLA_BASE: u64 = 0x5EED_2026_1230;

struct Escenario {
    nombre: &'static str,
    construir: fn() -> Caso,
}

enum Caso {
    Paso { mundo: Mundo, ordenes: Vec<Orden> },
    Save { mundo: Mundo },
}

struct Resultado {
    nombre: &'static str,
    ticks: usize,
    entidades: usize,
    proyectiles: usize,
    ordenes_tick: usize,
    avg_us: f64,
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    max_us: f64,
    digest: u64,
    ok: bool,
}

// ---------------------------------------------------------------------------
// Helpers de construcción (todo fuera del cronómetro)
// ---------------------------------------------------------------------------

fn mapa_desde_filas(filas: &[String]) -> Mapa {
    let texto = filas.join("\n");
    let bytes = mapa_mvsr::compilar_mapa(&texto, "#").expect("mapa ASCII válido");
    Mapa::desde_binario_bytes(&bytes).expect("binario de mapa válido")
}

fn mapa_rect(ancho: i32, alto: i32, borde: bool) -> Vec<String> {
    let mut filas = Vec::with_capacity(alto as usize);
    for y in 0..alto {
        let mut fila = String::with_capacity(ancho as usize);
        for x in 0..ancho {
            let muro = borde && (x == 0 || y == 0 || x == ancho - 1 || y == alto - 1);
            fila.push(if muro { '#' } else { '.' });
        }
        filas.push(fila);
    }
    filas
}

fn es_solida_filas(filas: &[String], x: i32, y: i32) -> bool {
    filas
        .get(y as usize)
        .and_then(|fila| fila.as_bytes().get(x as usize))
        .is_some_and(|c| *c == b'#')
}

fn torreta(
    offset: (i32, i32),
    ataque: AtaqueDef,
    en: Vec<String>,
    radio: Option<i32>,
    radio_sin_los: Vec<RadioSinLos>,
) -> Torreta {
    Torreta {
        offset,
        giro: 1024,
        arco: None,
        canon: 0,
        ataque: Some(ataque),
        objetivo: Some(Objetivo::Cercano {
            cercano: true,
            en,
            radio,
            memoria: Some(30),
            radio_sin_los,
        }),
        rumbo: 0,
        cooldown: 0,
        carga: 0,
        cargando: false,
        lock: None,
        cuando: None,
        auto: true,
        origen: None,
        retorno: None,
        manual_rumbo: None,
        manual_ticks: 0,
        ticks_sin_lock: 0,
        descanso: None,
        descanso_dir: 0,
        descanso_pausa: 0,
        predecir: false,
    }
}

fn ataque_proyectil(id: &str, plantilla: &str, alcance: i32, cadencia: u32) -> AtaqueDef {
    AtaqueDef {
        id: id.into(),
        tipo: TipoAtaque::Proyectil,
        alcance,
        cadencia,
        danio: 0,
        canal: None,
        colision: Colision::Todo,
        proyectil: Some(plantilla.into()),
        area: None,
        centro: None,
        carga: None,
        dominios_ataque: None,
        politica_blanco: PoliticaBlanco::Hostiles,
        efectos: Vec::new(),
        empuje_tirador: 0,
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        engendra: None,
        sin_los: false,
        empuje_blanco: 0,
    }
}

fn ataque_instantaneo(id: &str, alcance: i32, cadencia: u32) -> AtaqueDef {
    AtaqueDef {
        id: id.into(),
        tipo: TipoAtaque::Instantaneo,
        alcance,
        cadencia,
        danio: 0,
        canal: None,
        colision: Colision::Todo,
        proyectil: None,
        area: None,
        centro: None,
        carga: None,
        dominios_ataque: None,
        politica_blanco: PoliticaBlanco::Hostiles,
        efectos: Vec::new(),
        empuje_tirador: 0,
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        engendra: None,
        sin_los: false,
        empuje_blanco: 0,
    }
}

fn efecto_cura(id: &str, duracion: u32, cada: u32, cantidad: i32) -> EfectoDef {
    EfectoDef {
        id: id.into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: duracion,
        cada_ticks: cada,
        inmediato: false,
        ops: vec![EfectoOp::Cura { cantidad }],
        modificadores: Vec::new(),
    }
}

fn efecto_dano_inmediato(id: &str, cantidad: i32) -> EfectoDef {
    EfectoDef {
        id: id.into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 1,
        cada_ticks: 1,
        inmediato: true,
        ops: vec![EfectoOp::Dano {
            cantidad,
            canal: None,
        }],
        modificadores: Vec::new(),
    }
}

fn area_de_onda(radio: i32, danio: i32, efectos: Vec<EfectoDef>) -> ImpactoArea {
    ImpactoArea {
        radio,
        danio,
        celdas: None,
        falloff: Some(FalloffArea { piso: 40 }),
        dominios_ataque: None,
        politica_blanco: None,
        efectos,
        bloquea: false,
        empuje_blanco: 0,
        detona_al_impactar: false,
    }
}

fn proyectil(
    id: &str,
    vel: i32,
    ttl: u32,
    danio: i32,
    colision: Colision,
    guiado: Option<i32>,
    fric: i32,
    vel_inicial: Option<i32>,
    acel: i32,
    dispersion: i32,
    dispersion_vel: i32,
    dispersion_angulo: i32,
    al_expirar: Option<ImpactoArea>,
    efectos: Vec<EfectoDef>,
) -> ProyectilDef {
    ProyectilDef {
        id: id.into(),
        vel,
        vel_inicial,
        hereda_velocidad: 0,
        acel,
        ttl,
        danio,
        canal: None,
        radio: 96,
        guiado,
        fric,
        colision,
        al_expirar,
        punto_llegada: false,
        dispersion,
        dispersion_vel,
        dispersion_angulo,
        dispersion_escala_var: None,
        al_impactar: None,
        efectos,
        rebotes: 0,
        empuje_blanco: 0,
    }
}

fn plantillas_proyectiles() -> Vec<ProyectilDef> {
    vec![
        proyectil(
            "recto",
            5120,
            12,
            1,
            Colision::Todo,
            None,
            0,
            None,
            0,
            0,
            0,
            0,
            None,
            Vec::new(),
        ),
        proyectil(
            "guiado",
            2560,
            20,
            1,
            Colision::Todo,
            Some(384),
            16,
            None,
            0,
            0,
            64,
            48,
            None,
            vec![efecto_cura("botiquin", 20, 5, 1)],
        ),
        proyectil(
            "acelerado",
            4096,
            22,
            2,
            Colision::Todo,
            None,
            32,
            Some(0),
            192,
            0,
            128,
            64,
            None,
            Vec::new(),
        ),
        proyectil(
            "portador",
            1536,
            24,
            0,
            Colision::Ninguna,
            None,
            96,
            None,
            0,
            0,
            0,
            128,
            Some(area_de_onda(
                1024,
                1,
                vec![efecto_dano_inmediato("onda", 1)],
            )),
            Vec::new(),
        ),
    ]
}

fn cuerpo_movil(meta: &str) -> Cuerpo {
    Cuerpo {
        vel_max: 900,
        agilidad: 512,
        radio: 150,
        perseguir: Some(Objetivo::Fijo(meta.into())),
        ..Cuerpo::nuevo()
    }
}

fn cuerpo_ancla(radio: i32) -> Cuerpo {
    Cuerpo {
        anclado: true,
        radio,
        ..Cuerpo::nuevo()
    }
}

// ---------------------------------------------------------------------------
// Escenarios de navegación y pathfinding
// ---------------------------------------------------------------------------

fn construir_navegacion(con_gigante: bool) -> Caso {
    let ancho = 128;
    let alto = 64;
    let mut filas = mapa_rect(ancho, alto, true);
    // Pilares sueltos en la zona de obstáculos (no en la salida izquierda).
    for y in 2..alto - 2 {
        for x in 24..ancho - 2 {
            let pilar = (x % 19 == 10 && y % 13 == 6)
                || (x % 23 == 17 && y % 17 == 11)
                || (x % 31 == 7 && y % 7 == 3);
            if pilar {
                let mut nueva = filas[y as usize].clone().into_bytes();
                nueva[x as usize] = b'#';
                filas[y as usize] = String::from_utf8(nueva).expect("ascii");
            }
        }
    }
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 1).con_mapa(mapa);

    // 256 móviles en la mitad izquierda; la meta queda lejos a la derecha.
    let mut creados = 0usize;
    'moviles: for y in (2..alto - 2).step_by(4) {
        for x in 2..22 {
            if creados >= 256 {
                break 'moviles;
            }
            if es_solida_filas(&filas, x, y) {
                continue;
            }
            mundo.engendrar_def(
                Pos::centro_celda(x, y),
                (0, 0),
                "unidad",
                cuerpo_movil("meta"),
            );
            creados += 1;
        }
    }
    assert_eq!(creados, 256, "256 móviles de navegación");
    mundo.engendrar_def(
        Pos::centro_celda(123, 32),
        (0, 0),
        "meta",
        cuerpo_ancla(300),
    );

    // Muchos obstáculos anclados chicos: ejercita AncladosNav y anti-atasco de navegación.
    let mut anclas = 0usize;
    'anclas: for y in (2..alto - 2).step_by(4) {
        for x in (24..ancho - 4).step_by(5) {
            if anclas >= 256 {
                break 'anclas;
            }
            if es_solida_filas(&filas, x, y) || (x, y) == (123, 32) {
                continue;
            }
            mundo.engendrar_def(Pos::centro_celda(x, y), (0, 0), "ancla", cuerpo_ancla(220));
            anclas += 1;
        }
    }
    assert_eq!(anclas, 256, "256 anclas chicas");
    if con_gigante {
        mundo.engendrar_def(
            Pos::centro_celda(65, 32),
            (0, 0),
            "gigante",
            cuerpo_ancla(3000),
        );
    }
    Caso::Paso {
        mundo,
        ordenes: Vec::new(),
    }
}

fn construir_pathfinding_plano() -> Caso {
    let ancho = 100;
    let alto = 64;
    let filas = mapa_rect(ancho, alto, true);
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0x10).con_mapa(mapa);
    let mut ordenes = Vec::new();
    let mut creados = 0usize;
    'moviles: for y in (3..alto - 3).step_by(4) {
        for x in (2..20).step_by(2) {
            if creados >= 96 {
                break 'moviles;
            }
            let id = mundo.engendrar_def(
                Pos::centro_celda(x, y),
                (0, 0),
                "unidad",
                cuerpo_movil("destino_plano"),
            );
            let ty = 4 + (creados as i32 % 56);
            ordenes.push(Orden::MoverA {
                id,
                destino: Pos::centro_celda(94, ty).into(),
            });
            creados += 1;
        }
    }
    assert_eq!(creados, 96);
    mundo.engendrar_def(
        Pos::centro_celda(94, 32),
        (0, 0),
        "destino_plano",
        cuerpo_ancla(200),
    );
    Caso::Paso { mundo, ordenes }
}

fn construir_pathfinding_laberinto() -> Caso {
    let ancho = 65;
    let alto = 65;
    let mut filas = mapa_rect(ancho, alto, true);
    // Pasillo serpenteante: muros horizontales alternando el hueco a izquierda
    // y derecha. Las filas pares impares quedan abiertas.
    for y in (2..alto - 1).step_by(2) {
        let hueco = if ((y / 2) % 2) == 0 { 2 } else { ancho - 3 };
        let mut nueva = filas[y as usize].clone().into_bytes();
        for x in 1..ancho - 1 {
            if x != hueco {
                nueva[x as usize] = b'#';
            }
        }
        filas[y as usize] = String::from_utf8(nueva).expect("ascii");
    }
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0x20).con_mapa(mapa);
    let mut ordenes = Vec::new();
    let mut creados = 0usize;
    'moviles: for y in [63, 61] {
        for x in (28..60).step_by(1) {
            if creados >= 4 {
                break 'moviles;
            }
            if es_solida_filas(&filas, x, y) {
                continue;
            }
            let id = mundo.engendrar_def(
                Pos::centro_celda(x, y),
                (0, 0),
                "unidad",
                Cuerpo {
                    radio: 110,
                    ..cuerpo_movil("meta_laberinto")
                },
            );
            ordenes.push(Orden::MoverA {
                id,
                destino: Pos::centro_celda(2 + (creados as i32 % 61), 1).into(),
            });
            creados += 1;
        }
    }
    assert_eq!(creados, 4);
    mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "meta_laberinto",
        cuerpo_ancla(220),
    );
    Caso::Paso { mundo, ordenes }
}

fn construir_pathfinding_pocos_obstaculos() -> Caso {
    let ancho = 100;
    let alto = 64;
    let mut filas = mapa_rect(ancho, alto, true);
    // Pocas paredes y esquinas: casos borde de recta/atajo y cobertura.
    let muros: &[(i32, i32, i32, i32)] = &[
        (22, 8, 1, 18),
        (22, 8, 10, 1),
        (40, 34, 1, 20),
        (40, 53, 14, 1),
        (58, 4, 1, 20),
        (58, 4, 16, 1),
        (76, 30, 1, 26),
        (76, 30, 12, 1),
    ];
    for &(x0, y0, w, h) in muros {
        for y in y0..(y0 + h).min(alto - 1) {
            let mut fila = filas[y as usize].clone().into_bytes();
            for x in x0..(x0 + w).min(ancho - 1) {
                if x > 0 && y > 0 {
                    fila[x as usize] = b'#';
                }
            }
            filas[y as usize] = String::from_utf8(fila).expect("ascii");
        }
    }
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0x30).con_mapa(mapa);
    let mut ordenes = Vec::new();
    let mut creados = 0usize;
    'moviles: for y in (3..alto - 3).step_by(4) {
        for x in (2..18).step_by(2) {
            if creados >= 16 {
                break 'moviles;
            }
            let id = mundo.engendrar_def(
                Pos::centro_celda(x, y),
                (0, 0),
                "unidad",
                cuerpo_movil("meta_pocos"),
            );
            let ty = 5 + (creados as i32 % 54);
            ordenes.push(Orden::MoverA {
                id,
                destino: Pos::centro_celda(93, ty).into(),
            });
            creados += 1;
        }
    }
    assert_eq!(creados, 16);
    mundo.engendrar_def(
        Pos::centro_celda(93, 32),
        (0, 0),
        "meta_pocos",
        cuerpo_ancla(220),
    );
    Caso::Paso { mundo, ordenes }
}

fn construir_pathfinding_variable() -> Caso {
    let ancho = 128;
    let alto = 64;
    let mut filas = mapa_rect(ancho, alto, true);
    // Primera zona plana, centro con obstáculos densos, cola con pocos.
    for y in 2..alto - 2 {
        for x in 36..86 {
            let denso = (x % 9 == 4 && y % 9 == 3)
                || (x % 14 == 11 && y % 5 == 2)
                || (x % 7 == 0 && y % 13 == 8);
            if denso {
                let mut fila = filas[y as usize].clone().into_bytes();
                fila[x as usize] = b'#';
                filas[y as usize] = String::from_utf8(fila).expect("ascii");
            }
        }
    }
    for y in 2..alto - 2 {
        for x in 92..122 {
            if x == 104 && (12..24).contains(&y) || x == 112 && (34..50).contains(&y) {
                let mut fila = filas[y as usize].clone().into_bytes();
                fila[x as usize] = b'#';
                filas[y as usize] = String::from_utf8(fila).expect("ascii");
            }
        }
    }
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0x40).con_mapa(mapa);
    let mut ordenes = Vec::new();
    let mut creados = 0usize;
    'moviles: for y in (3..alto - 3).step_by(4) {
        for x in (2..26).step_by(2) {
            if creados >= 16 {
                break 'moviles;
            }
            let id = mundo.engendrar_def(
                Pos::centro_celda(x, y),
                (0, 0),
                "unidad",
                cuerpo_movil("meta_variable"),
            );
            let ty = 5 + (creados as i32 % 54);
            ordenes.push(Orden::MoverA {
                id,
                destino: Pos::centro_celda(124, ty).into(),
            });
            creados += 1;
        }
    }
    assert_eq!(creados, 16);
    mundo.engendrar_def(
        Pos::centro_celda(124, 32),
        (0, 0),
        "meta_variable",
        cuerpo_ancla(220),
    );
    Caso::Paso { mundo, ordenes }
}

// ---------------------------------------------------------------------------
// Escenarios de combate, proyectiles y percepción
// ---------------------------------------------------------------------------

fn construir_combate_masivo() -> Caso {
    let ancho = 120;
    let alto = 72;
    let filas = mapa_rect(ancho, alto, true);
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0x50)
        .con_mapa(mapa)
        .con_proyectiles(vec![proyectil(
            "rapida",
            4096,
            16,
            3,
            Colision::Todo,
            None,
            0,
            None,
            0,
            0,
            0,
            0,
            Some(area_de_onda(512, 1, vec![efecto_dano_inmediato("onda", 1)])),
            vec![efecto_cura("botiquin", 20, 5, 1)],
        )]);
    let mut torretas_por_bando = [0usize; 2];
    for bando in 0..2 {
        let (def_nombre, bando_nombre, enemigo, x_base) = if bando == 0 {
            ("soldado_azul", "azul", "soldado_rojo", 4)
        } else {
            ("soldado_rojo", "rojo", "soldado_azul", ancho - 4)
        };
        let signo = if bando == 0 { 1 } else { -1 };
        for i in 0..128 {
            let col = i % 8;
            let fila = i / 8;
            let x = x_base + signo * 2 * col;
            let y = 4 + 3 * fila;
            let torreta_a = torreta(
                (0, 0),
                ataque_proyectil("fuego", "rapida", 200_000, 6),
                vec![enemigo.into()],
                Some(200_000),
                Vec::new(),
            );
            let torreta_b = torreta(
                (180, 0),
                ataque_proyectil("fuego_b", "rapida", 200_000, 6),
                vec![enemigo.into()],
                Some(200_000),
                Vec::new(),
            );
            mundo.engendrar_def(
                Pos::centro_celda(x, y),
                (0, 0),
                def_nombre,
                Cuerpo {
                    vel_max: 250,
                    agilidad: 512,
                    radio: 170,
                    hp: Some(500_000),
                    hp_max: Some(500_000),
                    bando: Some(bando_nombre.into()),
                    perseguir: Some(Objetivo::Cercano {
                        cercano: true,
                        en: vec![enemigo.into()],
                        radio: Some(200_000),
                        memoria: Some(30),
                        radio_sin_los: Vec::new(),
                    }),
                    torretas: vec![torreta_a, torreta_b],
                    concentrar_fuego: true,
                    ..Cuerpo::nuevo()
                },
            );
            torretas_por_bando[bando] += 2;
        }
    }
    assert_eq!(torretas_por_bando, [256, 256]);
    Caso::Paso {
        mundo,
        ordenes: Vec::new(),
    }
}

fn construir_proyectiles_masivos() -> Caso {
    let ancho = 128;
    let alto = 72;
    let mut filas = mapa_rect(ancho, alto, true);
    for y in 10..alto - 10 {
        for x in 40..90 {
            if x % 13 == 6 && y % 11 == 4 {
                let mut fila = filas[y as usize].clone().into_bytes();
                fila[x as usize] = b'#';
                filas[y as usize] = String::from_utf8(fila).expect("ascii");
            }
        }
    }
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0x60)
        .con_mapa(mapa)
        .con_proyectiles(plantillas_proyectiles());
    for i in 0..32 {
        let x = 96 + (i % 8) * 4;
        let y = 8 + (i / 8) * 14;
        mundo.engendrar_def(
            Pos::centro_celda(x, y),
            (0, 0),
            "blanco",
            Cuerpo {
                anclado: true,
                traspasable: true,
                radio: 260,
                hp: Some(50_000_000),
                hp_max: Some(50_000_000),
                bando: Some("rojo".into()),
                ..Cuerpo::nuevo()
            },
        );
    }
    let plantillas = ["recto", "guiado", "acelerado", "portador"];
    for i in 0..512 {
        let x = 2 + 2 * (i % 16) as i32;
        let y = 2 + 2 * (i / 16) as i32;
        let def = plantillas[i % plantillas.len()];
        let torreta = torreta(
            (0, 0),
            ataque_proyectil("dispara", def, 200_000, 2),
            vec!["blanco".into()],
            Some(200_000),
            Vec::new(),
        );
        mundo.engendrar_def(
            Pos::centro_celda(x, y),
            (0, 0),
            "tirador",
            Cuerpo {
                anclado: true,
                traspasable: true,
                radio: 70,
                bando: Some("azul".into()),
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );
    }
    Caso::Paso {
        mundo,
        ordenes: Vec::new(),
    }
}

fn construir_proyectiles_nacimiento() -> Caso {
    let ancho = 96;
    let alto = 64;
    let filas = mapa_rect(ancho, alto, true);
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0x70)
        .con_mapa(mapa)
        .con_proyectiles(plantillas_proyectiles());
    for i in 0..16 {
        let x = 80 + (i % 4) * 3;
        let y = 6 + (i / 4) * 12;
        mundo.engendrar_def(
            Pos::centro_celda(x, y),
            (0, 0),
            "blanco",
            Cuerpo {
                anclado: true,
                traspasable: true,
                radio: 220,
                hp: Some(50_000_000),
                hp_max: Some(50_000_000),
                bando: Some("rojo".into()),
                ..Cuerpo::nuevo()
            },
        );
    }
    let plantillas = ["recto", "guiado", "acelerado", "portador"];
    for i in 0..64 {
        let x = 2 + 2 * (i % 8) as i32;
        let y = 3 + 3 * (i / 8) as i32;
        let torretas = (0..4)
            .map(|t| {
                let offset = [(180, 0), (-180, 0), (0, 180), (0, -180)][t];
                torreta(
                    offset,
                    ataque_proyectil("rapido", plantillas[t % 4], 200_000, 1),
                    vec!["blanco".into()],
                    Some(200_000),
                    Vec::new(),
                )
            })
            .collect();
        mundo.engendrar_def(
            Pos::centro_celda(x, y),
            (0, 0),
            "tirador",
            Cuerpo {
                anclado: true,
                traspasable: true,
                radio: 90,
                bando: Some("azul".into()),
                torretas,
                ..Cuerpo::nuevo()
            },
        );
    }
    Caso::Paso {
        mundo,
        ordenes: Vec::new(),
    }
}

fn construir_percepcion_sin_los(activo: bool) -> Caso {
    let ancho = 96;
    let alto = 48;
    let mut filas = mapa_rect(ancho, alto, true);
    for y in 0..alto {
        let mut fila = filas[y as usize].clone().into_bytes();
        fila[48] = b'#';
        filas[y as usize] = String::from_utf8(fila).expect("ascii");
    }
    let mapa = mapa_desde_filas(&filas);
    let condicion = Condition::Var {
        var: "alerta".into(),
        gte: Some(1),
        lte: None,
        scope: None,
    };
    let radio_sin_los = vec![RadioSinLos {
        radio: 65536,
        cuando: Some(condicion),
    }];
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0x80)
        .con_mapa(mapa)
        .con_vars_globales(vec![(
            "alerta".to_string(),
            VarDef {
                init: if activo { 1 } else { 0 },
                min: None,
                max: None,
                cuenta_regresiva: false,
                al_cero_entidad: None,
            },
        )]);
    for i in 0..64 {
        let x = 52 + 2 * (i % 8) as i32;
        let y = 3 + 4 * (i / 8) as i32;
        mundo.engendrar_def(
            Pos::centro_celda(x, y),
            (0, 0),
            "blanco_rojo",
            Cuerpo {
                anclado: true,
                traspasable: true,
                radio: 160,
                hp: Some(50_000_000),
                hp_max: Some(50_000_000),
                bando: Some("rojo".into()),
                ..Cuerpo::nuevo()
            },
        );
    }
    for i in 0..192 {
        let x = 3 + 2 * (i % 16) as i32;
        let y = 2 + 3 * (i / 16) as i32;
        let percepcion = Percepcion {
            en: vec!["bando:rojo".into()],
            radio: Some(2560),
            memoria: Some(60),
            radio_sin_los: radio_sin_los.clone(),
        };
        mundo.engendrar_def(
            Pos::centro_celda(x, y),
            (0, 0),
            "explorador_azul",
            Cuerpo {
                vel_max: 500,
                agilidad: 512,
                radio: 130,
                hp: Some(50_000_000),
                hp_max: Some(50_000_000),
                bando: Some("azul".into()),
                percepcion: Some(percepcion),
                reacciones: vec![Reaccion {
                    cuando: CondicionReaccion::Objetivo,
                    hacer: Intencion::Perseguir {
                        de: Ranura::Objetivo,
                    },
                }],
                torretas: vec![torreta(
                    (0, 0),
                    ataque_instantaneo("marca", 65536, 8),
                    vec!["bando:rojo".into()],
                    Some(2560),
                    radio_sin_los.clone(),
                )],
                ..Cuerpo::nuevo()
            },
        );
    }
    Caso::Paso {
        mundo,
        ordenes: Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Cache de mapa (chunks) y save roundtrip
// ---------------------------------------------------------------------------

fn construir_mapa_cache(local: bool) -> Caso {
    let ancho = 640;
    let alto = 640;
    let filas = mapa_rect(ancho, alto, true);
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0x90).con_mapa(mapa);
    let mut ordenes = Vec::with_capacity(512);
    for i in 0..512 {
        let (x, y) = if local {
            (312 + (i % 16) as i32, 296 + (i / 16) as i32)
        } else {
            (16 + (i % 32) as i32 * 19, 16 + (i / 32) as i32 * 38)
        };
        let id = mundo.engendrar_def(
            Pos::centro_celda(x, y),
            (0, 0),
            "lector",
            Cuerpo {
                vel_max: 512,
                agilidad: 1024,
                radio: 64,
                traspasable: true,
                ..Cuerpo::nuevo()
            },
        );
        ordenes.push(Orden::Velocidad {
            id,
            vel: (128, 128),
        });
    }
    Caso::Paso { mundo, ordenes }
}

fn construir_save_roundtrip() -> Caso {
    let ancho = 64;
    let alto = 48;
    let filas = mapa_rect(ancho, alto, true);
    let mapa = mapa_desde_filas(&filas);
    let mut mundo = Mundo::nuevo(SEMILLA_BASE ^ 0xA0)
        .con_mapa(mapa)
        .con_proyectiles(vec![proyectil(
            "bala_guardado",
            4096,
            30,
            1,
            Colision::Todo,
            None,
            0,
            None,
            0,
            0,
            0,
            0,
            None,
            Vec::new(),
        )]);
    for bando in 0..2 {
        let (def_nombre, bando_nombre, enemigo, x_base) = if bando == 0 {
            ("soldado_azul", "azul", "soldado_rojo", 3)
        } else {
            ("soldado_rojo", "rojo", "soldado_azul", ancho - 4)
        };
        let signo = if bando == 0 { 1 } else { -1 };
        for i in 0..64 {
            let col = i % 8;
            let fila = i / 8;
            let x = x_base + signo * 2 * col;
            let y = 3 + 4 * fila;
            mundo.engendrar_def(
                Pos::centro_celda(x, y),
                (0, 0),
                def_nombre,
                Cuerpo {
                    vel_max: 600,
                    agilidad: 512,
                    radio: 170,
                    hp: Some(500_000),
                    hp_max: Some(500_000),
                    bando: Some(bando_nombre.into()),
                    perseguir: Some(Objetivo::Cercano {
                        cercano: true,
                        en: vec![enemigo.into()],
                        radio: Some(200_000),
                        memoria: Some(30),
                        radio_sin_los: Vec::new(),
                    }),
                    torretas: vec![
                        torreta(
                            (0, 0),
                            ataque_proyectil("fuego", "bala_guardado", 200_000, 5),
                            vec![enemigo.into()],
                            Some(200_000),
                            Vec::new(),
                        ),
                        torreta(
                            (160, 0),
                            ataque_proyectil("fuego_b", "bala_guardado", 200_000, 5),
                            vec![enemigo.into()],
                            Some(200_000),
                            Vec::new(),
                        ),
                    ],
                    ..Cuerpo::nuevo()
                },
            );
        }
    }
    // Unos ticks de setup para que el save tenga locks/proyectiles vivos.
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    Caso::Save { mundo }
}

// ---------------------------------------------------------------------------
// Runner y estadísticas
// ---------------------------------------------------------------------------

fn percentil(ordenadas: &[u64], p: f64) -> f64 {
    if ordenadas.is_empty() {
        return 0.0;
    }
    let idx = ((ordenadas.len() - 1) as f64 * p).round() as usize;
    ordenadas[idx] as f64 / 1000.0
}

fn ejecutar_medido(caso: Caso, warmup: usize, ticks: usize) -> Resultado {
    match caso {
        Caso::Paso { mut mundo, ordenes } => {
            for _ in 0..warmup {
                black_box(&mut mundo).paso(black_box(ordenes.as_slice()));
            }
            let mut muestras = vec![0u64; ticks];
            for muestra in &mut muestras {
                let inicio = Instant::now();
                black_box(&mut mundo).paso(black_box(ordenes.as_slice()));
                let ns = inicio.elapsed().as_nanos() as u64;
                *muestra = ns;
                black_box(mundo.tick());
            }
            let digest = digest(&mundo);
            let entidades = mundo.entidades().len();
            let proyectiles = mundo.proyectiles().len();
            muestras.sort_unstable();
            let suma: u64 = muestras.iter().sum();
            let avg_us = suma as f64 / muestras.len() as f64 / 1000.0;
            Resultado {
                nombre: "",
                ticks,
                entidades,
                proyectiles,
                ordenes_tick: ordenes.len(),
                avg_us,
                p50_us: percentil(&muestras, 0.50),
                p95_us: percentil(&muestras, 0.95),
                p99_us: percentil(&muestras, 0.99),
                max_us: *muestras.last().unwrap_or(&0) as f64 / 1000.0,
                digest,
                ok: true,
            }
        }
        Caso::Save { mundo } => {
            for _ in 0..warmup.min(20) {
                let texto = SaveMvsr::guardar(&mundo)
                    .to_string()
                    .expect("save de warmup");
                let cargado = SaveMvsr::from_str(&texto)
                    .expect("parse de warmup")
                    .cargar()
                    .expect("carga de warmup");
                black_box(cargado.tick());
            }
            let mut muestras = vec![0u64; ticks];
            for muestra in &mut muestras {
                let inicio = Instant::now();
                let texto = SaveMvsr::guardar(&mundo).to_string().expect("save");
                let cargado = SaveMvsr::from_str(black_box(&texto))
                    .expect("parse save")
                    .cargar()
                    .expect("cargar save");
                black_box(cargado.tick());
                let ns = inicio.elapsed().as_nanos() as u64;
                *muestra = ns;
            }
            let original = digest(&mundo);
            let texto = SaveMvsr::guardar(&mundo).to_string().expect("save final");
            let cargado = SaveMvsr::from_str(&texto)
                .expect("parse final")
                .cargar()
                .expect("cargar final");
            let digest = digest(&cargado);
            let entidades = mundo.entidades().len();
            let proyectiles = mundo.proyectiles().len();
            let mut ordenadas = muestras;
            ordenadas.sort_unstable();
            let suma: u64 = ordenadas.iter().sum();
            let avg_us = suma as f64 / ordenadas.len() as f64 / 1000.0;
            Resultado {
                nombre: "",
                ticks,
                entidades,
                proyectiles,
                ordenes_tick: 0,
                avg_us,
                p50_us: percentil(&ordenadas, 0.50),
                p95_us: percentil(&ordenadas, 0.95),
                p99_us: percentil(&ordenadas, 0.99),
                max_us: *ordenadas.last().unwrap_or(&0) as f64 / 1000.0,
                digest,
                ok: digest == original,
            }
        }
    }
}

fn digest_sin_cronometrar(caso: Caso, warmup: usize, ticks: usize) -> u64 {
    match caso {
        Caso::Paso { mut mundo, ordenes } => {
            for _ in 0..warmup {
                black_box(&mut mundo).paso(black_box(ordenes.as_slice()));
            }
            for _ in 0..ticks {
                black_box(&mut mundo).paso(black_box(ordenes.as_slice()));
            }
            digest(&mundo)
        }
        Caso::Save { mundo } => {
            for _ in 0..warmup.min(20) {
                let texto = SaveMvsr::guardar(&mundo)
                    .to_string()
                    .expect("save de warmup");
                let cargado = SaveMvsr::from_str(&texto)
                    .expect("parse de warmup")
                    .cargar()
                    .expect("carga de warmup");
                black_box(cargado.tick());
            }
            for _ in 0..ticks {
                let texto = SaveMvsr::guardar(&mundo).to_string().expect("save");
                let cargado = SaveMvsr::from_str(&texto)
                    .expect("parse save")
                    .cargar()
                    .expect("cargar save");
                black_box(cargado.tick());
            }
            let texto = SaveMvsr::guardar(&mundo).to_string().expect("save final");
            let cargado = SaveMvsr::from_str(&texto)
                .expect("parse final")
                .cargar()
                .expect("cargar final");
            digest(&cargado)
        }
    }
}

fn escenarios() -> Vec<Escenario> {
    vec![
        Escenario {
            nombre: "navegacion_anclados",
            construir: || construir_navegacion(false),
        },
        Escenario {
            nombre: "navegacion_anclado_gigante",
            construir: || construir_navegacion(true),
        },
        Escenario {
            nombre: "pathfinding_plano",
            construir: construir_pathfinding_plano,
        },
        Escenario {
            nombre: "pathfinding_laberinto",
            construir: construir_pathfinding_laberinto,
        },
        Escenario {
            nombre: "pathfinding_pocos_obstaculos",
            construir: construir_pathfinding_pocos_obstaculos,
        },
        Escenario {
            nombre: "pathfinding_variable",
            construir: construir_pathfinding_variable,
        },
        Escenario {
            nombre: "combate_masivo",
            construir: construir_combate_masivo,
        },
        Escenario {
            nombre: "proyectiles_masivos",
            construir: construir_proyectiles_masivos,
        },
        Escenario {
            nombre: "proyectiles_nacimiento",
            construir: construir_proyectiles_nacimiento,
        },
        Escenario {
            nombre: "percepcion_sin_los",
            construir: || construir_percepcion_sin_los(true),
        },
        Escenario {
            nombre: "percepcion_sin_los_inactivo",
            construir: || construir_percepcion_sin_los(false),
        },
        Escenario {
            nombre: "mapa_cache_hits",
            construir: || construir_mapa_cache(true),
        },
        Escenario {
            nombre: "mapa_cache_miss",
            construir: || construir_mapa_cache(false),
        },
        Escenario {
            nombre: "save_roundtrip",
            construir: construir_save_roundtrip,
        },
    ]
}

fn main() {
    let mut filtro: Option<String> = None;
    let mut completo = false;
    let mut ticks_pedidos: Option<usize> = None;
    let mut argumentos = std::env::args().skip(1);
    while let Some(arg) = argumentos.next() {
        match arg.as_str() {
            "completo" | "--completo" => completo = true,
            "--ticks" => {
                let valor = argumentos
                    .next()
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|v| *v > 0)
                    .expect("--ticks requiere un entero positivo");
                ticks_pedidos = Some(valor);
            }
            otro if otro.starts_with('-') => {
                eprintln!("argumento desconocido: {otro}");
                std::process::exit(2);
            }
            otro => {
                if filtro.is_some() {
                    eprintln!("solo se admite un filtro de escenario");
                    std::process::exit(2);
                }
                filtro = Some(otro.to_string());
            }
        }
    }
    let ticks = ticks_pedidos.unwrap_or(if completo { 180 } else { 60 });
    let warmup = if completo { 100 } else { 50 };
    let todos = escenarios();
    let seleccionados: Vec<&Escenario> = todos
        .iter()
        .filter(|e| {
            filtro
                .as_ref()
                .is_none_or(|f| e.nombre.contains(f.as_str()))
        })
        .collect();
    if seleccionados.is_empty() {
        eprintln!("ningún escenario coincide con el filtro");
        std::process::exit(2);
    }
    println!(
        "{:<30} {:>5} {:>7} {:>7} {:>8} {:>10} {:>10} {:>10} {:>10} {:>10} {:>18}",
        "escenario",
        "N",
        "ent",
        "proy",
        "ord/tick",
        "avg_us",
        "p50_us",
        "p95_us",
        "p99_us",
        "max_us",
        "digest"
    );
    let mut fallo = false;
    for esc in seleccionados {
        // Segunda construcción para verificar determinismo (misma seed, mismo digest).
        let caso = (esc.construir)();
        let mut resultado = ejecutar_medido(caso, warmup, ticks);
        resultado.nombre = esc.nombre;
        let segundo = digest_sin_cronometrar((esc.construir)(), warmup, ticks);
        let determinista = resultado.digest == segundo;
        let etiqueta = match (resultado.ok, determinista) {
            (true, true) => "",
            (false, true) => "DIGEST_SAVE_DISTINTO",
            (true, false) => "NO_DETERMINISTA",
            (false, false) => "DIGEST_SAVE_DISTINTO+NO_DETERMINISTA",
        };
        println!(
            "{:<30} {:>5} {:>7} {:>7} {:>8} {:>10.1} {:>10.1} {:>10.1} {:>10.1} {:>10.1} {:016x} {}",
            resultado.nombre,
            resultado.ticks,
            resultado.entidades,
            resultado.proyectiles,
            resultado.ordenes_tick,
            resultado.avg_us,
            resultado.p50_us,
            resultado.p95_us,
            resultado.p99_us,
            resultado.max_us,
            resultado.digest,
            etiqueta
        );
        if !resultado.ok {
            eprintln!(
                "fallo en {}: el digest del save recargado no coincide con el original",
                resultado.nombre
            );
            fallo = true;
        }
        if !determinista {
            eprintln!(
                "fallo en {}: digest no determinista entre dos corridas",
                resultado.nombre
            );
            fallo = true;
        }
    }
    if fallo {
        eprintln!("fallo de determinismo o de digest en roundtrip");
        std::process::exit(1);
    }
}
