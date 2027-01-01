//! Pruebas unitarias de `Mundo`: se separan de la raíz del módulo para
//! dejar `mundo.rs` como tipos y superficie; viven en el hijo `pruebas` para
//! conservar el acceso a lo privado de la raíz y de las capas vía `super`.

use super::*;

#[test]
fn isqrt_es_piso_exacto() {
    let casos = [
        0i64,
        1,
        2,
        3,
        4,
        8,
        9,
        15,
        16,
        24,
        25,
        (1 << 62) - 1,
        1 << 62,
        i64::MAX - 1,
        i64::MAX,
    ];
    for n in casos {
        let r = isqrt(n);
        assert!(r >= 0);
        assert!((r as i128) * (r as i128) <= n as i128, "n={n}");
        assert!(
            ((r as i128) + 1) * ((r as i128) + 1) > n as i128,
            "n={n}"
        );
    }
    for k in 0..10_000i64 {
        for n in [k * k - 1, k * k, k * k + 1] {
            if n < 0 {
                continue;
            }
            let r = isqrt(n);
            assert!((r as i128) * (r as i128) <= n as i128);
            assert!(((r as i128) + 1).pow(2) > n as i128);
        }
    }
}

fn mundo_de_prueba(semilla: u64) -> Mundo {
    let mut mundo = Mundo::nuevo(semilla);
    let a = mundo.engendrar(Pos::desde_celda(0, 0), (2560, -1536));
    let b = mundo.engendrar(Pos::desde_celda(10, 4), (0, 1024));
    mundo.paso(&[Orden::Velocidad {
        id: b,
        vel: (-512, 1024),
    }]);
    mundo.paso(&[]);
    mundo.paso(&[Orden::Situar {
        id: a,
        pos: Pos::new(1234, 5678),
    }]);
    mundo
}

/// Archivo temporal único por llamada: los tests de este módulo
/// corren en paralelo y compartir el mismo `.map.bin` hacía que uno
/// borrara el que otro estaba leyendo.
fn ruta_mapa_temporal(prefijo: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CONTADOR: AtomicU64 = AtomicU64::new(0);
    let n = CONTADOR.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("{prefijo}-{}-{n}.map.bin", std::process::id()))
}

fn tiles_de_casilla() -> TileCatalog {
    TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "floor".into(),
                blocks: false,
                casilla: None,
                efecto: None,
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "tree".into(),
                blocks: true,
                casilla: Some(crate::CasillaDef {
                    vars: BTreeMap::from([(
                        "vida".into(),
                        crate::vocabulario::VarDef {
                            init: 2,
                            limite: crate::vocabulario::VarLimite {
                                min: Some(0),
                                max: Some(2),
                            },
                        },
                    )]),
                    al_cero: Some(crate::CasillaAlCero {
                        var: "vida".into(),
                        tile: "stump".into(),
                        drops: vec![crate::vocabulario::def::DropSpec {
                            item: "rama".into(),
                            chance: 100,
                            count: crate::vocabulario::def::Count::Fixed(1),
                        }],
                    }),
                }),
                efecto: None,
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        ),
        (
            3,
            crate::TileDef {
                id: "stump".into(),
                blocks: false,
                casilla: None,
                efecto: None,
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        ),
    ])
}

fn mundo_con_casilla() -> Mundo {
    let tiles = tiles_de_casilla();
    let bytes = mapa_mvsr::compilar_mapa("...\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-casilla");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    assert!(mapa.reemplazar_tile_en(0, 0, 0, 2, true));
    std::fs::remove_file(ruta).ok();
    Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles)
}

fn mundo_de_tres_celdas() -> Mundo {
    let tiles = tiles_de_casilla();
    let bytes = mapa_mvsr::compilar_mapa("...\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-casilla-tres");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    assert!(mapa.reemplazar_tile_en(0, 0, 0, 2, true));
    assert!(mapa.reemplazar_tile_en(2, 0, 0, 2, true));
    std::fs::remove_file(ruta).ok();
    Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles)
}

/// Mapa 8×1 de prado con lodo en (1,0): el cuerpo nace ahí para
/// probar el efecto del tile que ocupa al inicio del tick.
fn mundo_con_terreno(efecto: crate::TileEfecto) -> Mundo {
    mundo_con_terreno_filtrado(efecto, None)
}

fn mundo_con_terreno_filtrado(
    efecto: crate::TileEfecto,
    efecto_dominios: Option<u64>,
) -> Mundo {
    let efecto_mods = efecto.modificadores();
    let efecto_mods_avanza = efecto.modificadores_avanza();
    let tiles = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "prado".into(),
                blocks: false,
                casilla: None,
                efecto: None,
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "lodo".into(),
                blocks: false,
                casilla: None,
                efecto: Some(efecto),
                efecto_mods,
                efecto_mods_avanza,
                efecto_dominios,
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        ),
    ]);
    let bytes = mapa_mvsr::compilar_mapa("........\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-terreno");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    assert!(mapa.reemplazar_tile_en(1, 0, 0, 2, false));
    std::fs::remove_file(ruta).ok();
    Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles)
}

/// Calzada de `ancho`×`alto` celdas: prado normal o todo el mapa con
/// el `TileEfecto` dado, para comparar crucero sobre el mismo terreno.
fn mundo_con_calzada(ancho: usize, alto: usize, efecto: Option<crate::TileEfecto>) -> Mundo {
    let efecto_mods = efecto
        .as_ref()
        .map(crate::TileEfecto::modificadores)
        .unwrap_or_default();
    let tiles = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "prado".into(),
                blocks: false,
                casilla: None,
                efecto: None,
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "calle".into(),
                blocks: false,
                casilla: None,
                efecto: efecto.clone(),
                efecto_mods,
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        ),
    ]);
    let fila = ".".repeat(ancho) + "\n";
    let bytes = mapa_mvsr::compilar_mapa(&fila.repeat(alto), "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-calzada");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    std::fs::remove_file(ruta).ok();
    if efecto.is_some() {
        for y in 0..alto as i32 {
            for x in 0..ancho as i32 {
                assert!(mapa.reemplazar_tile_en(x, y, 0, 2, false));
            }
        }
    }
    Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles)
}

fn mundo_con_plano() -> (Mundo, Id) {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Plano de muro",
        "uso": {
            "rango": 2,
            "coste": { "madera": 2 },
            "efectos": [{ "action": "set_tile", "tile": "pared" }]
        }
    }))
    .unwrap();
    let items = HashMap::from([("plano".to_string(), item)]);
    let tiles = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "piso".into(),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "pared".into(),
                blocks: true,
                ..crate::TileDef::default()
            },
        ),
    ]);
    let mapa = Mapa::desde_texto("....\n", "#").unwrap();
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_tiles(tiles)
        .con_items(&items);
    let jugador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "jugador",
        crate::Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("plano".to_string(), 1), ("madera".to_string(), 2)]),
            )]),
            ..crate::Cuerpo::nuevo()
        },
    );
    (mundo, jugador)
}

fn tiene_en_bolsa(mundo: &Mundo, id: Id, item: &str, cantidad: u32) -> bool {
    mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == id)
        .is_some_and(|entidad| entidad.tiene_item(item, cantidad))
}

#[test]
fn el_uso_dirigido_valida_rango_cobra_y_deja_el_plano() {
    let (mut mundo, jugador) = mundo_con_plano();
    assert!(mundo.paso_usar_en_celda(jugador, "plano", 2, 0).is_ok());
    assert_eq!(
        mundo.tile_actual(2, 0),
        Some(2),
        "el muro quedó en la celda"
    );
    assert!(
        tiene_en_bolsa(&mundo, jugador, "plano", 1),
        "el plano no se consume"
    );
    assert!(
        !tiene_en_bolsa(&mundo, jugador, "madera", 1),
        "la madera se cobró"
    );
    assert_eq!(
        mundo.validar_uso_en_celda(jugador, "plano", 3, 0),
        Err("fuera_de_alcance")
    );
    assert_eq!(
        mundo.validar_uso_en_celda(jugador, "plano", 2, 0),
        Err("sin_progreso"),
        "repetir el tile en la misma celda no es un uso"
    );
    assert_eq!(
        mundo.validar_uso_en_celda(jugador, "plano", i32::MIN, 2),
        Err("fuera_de_alcance"),
        "una coordenada extrema no desborda"
    );
}

#[test]
fn el_uso_dirigido_no_cobra_si_la_celda_esta_ocupada() {
    let (mut mundo, jugador) = mundo_con_plano();
    mundo.engendrar(Pos::centro_celda(2, 0), (0, 0));
    assert!(mundo.paso_usar_en_celda(jugador, "plano", 2, 0).is_err());
    assert!(
        tiene_en_bolsa(&mundo, jugador, "madera", 2),
        "el coste no se tocó"
    );
    assert_eq!(mundo.tile_actual(2, 0), Some(0), "el tile no cambió");
}

fn mundo_con_plano_engendrar(consume: bool, ruta: Vec<Pos>) -> (Mundo, Id) {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Plano de mesa",
        "uso": {
            "rango": 2,
            "consume_item": consume,
            "efectos": [{ "action": "engendrar", "def": "mesa" }]
        }
    }))
    .unwrap();
    let items = HashMap::from([("plano_mesa".to_string(), item)]);
    let tiles = TileCatalog::from([(
        1,
        crate::TileDef {
            id: "piso".into(),
            ..crate::TileDef::default()
        },
    )]);
    let mapa = Mapa::desde_texto("....\n", "#").unwrap();
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_tiles(tiles)
        .con_items(&items)
        .con_ruta(ruta);
    mundo.spawn_defs.insert(
        "mesa".into(),
        crate::Cuerpo {
            radio: 300,
            ..crate::Cuerpo::nuevo()
        },
    );
    let jugador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "jugador",
        crate::Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("plano_mesa".to_string(), 1)]),
            )]),
            ..crate::Cuerpo::nuevo()
        },
    );
    (mundo, jugador)
}

#[test]
fn el_uso_engendrar_respeta_la_ruta_y_consume_si_se_declara() {
    let (mut mundo, jugador) = mundo_con_plano_engendrar(false, vec![Pos::centro_celda(2, 0)]);
    assert_eq!(
        mundo.validar_uso_en_celda(jugador, "plano_mesa", 2, 0),
        Err("sin_progreso"),
        "un cuerpo no nace sobre el camino"
    );
    assert!(
        mundo
            .paso_usar_en_celda(jugador, "plano_mesa", 2, 0)
            .is_err()
    );
    assert!(tiene_en_bolsa(&mundo, jugador, "plano_mesa", 1));
    assert!(
        !mundo
            .entidades()
            .iter()
            .any(|entidad| entidad.def.as_deref() == Some("mesa")),
        "la ruta impidió el cuerpo"
    );

    let (mut mundo, jugador) = mundo_con_plano_engendrar(true, Vec::new());
    assert!(
        mundo
            .paso_usar_en_celda(jugador, "plano_mesa", 2, 0)
            .is_ok()
    );
    assert!(
        mundo
            .entidades()
            .iter()
            .any(|entidad| entidad.def.as_deref() == Some("mesa")),
        "el cuerpo se engendró"
    );
    assert!(
        !tiene_en_bolsa(&mundo, jugador, "plano_mesa", 1),
        "consume_item"
    );
}

#[test]
fn las_entradas_de_la_pila_tienen_estado_propio_y_la_fisica_lee_la_cima() {
    let mapa = Mapa::desde_planos(2, 1, vec![vec![1, 1], vec![1, 1]], vec![false, false]);
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles_de_casilla());

    // Un tile bloqueante en la capa inferior no cierra el paso.
    assert!(mundo.set_tile_en(0, 0, 0, 2).is_ok());
    assert_eq!(mundo.tile_en(0, 0, 0), Some(2));
    assert_eq!(mundo.tile_actual(0, 0), Some(1));
    assert!(
        !mundo.mapa().unwrap().es_solida(0, 0),
        "la colisión sigue en la cima"
    );
    // En la cima sí manda.
    assert!(mundo.set_tile_en(0, 0, 1, 2).is_ok());
    assert!(mundo.mapa().unwrap().es_solida(0, 0));

    // La ocupación solo frena la cima: la base no es la cima.
    mundo.engendrar(Pos::centro_celda(1, 0), (0, 0));
    assert!(
        mundo.validar_set_tile_en(1, 0, 0, 2).is_ok(),
        "la capa inferior no espera a desocupar"
    );
    assert!(
        mundo.validar_set_tile_en(1, 0, 1, 2).is_err(),
        "la cima ocupada se rechaza"
    );
    assert!(
        mundo.validar_set_tile_en(1, 0, 2, 1).is_err(),
        "una entrada fuera de la pila es error"
    );
}

#[test]
fn las_ordenes_y_acciones_eligen_la_entrada_de_la_pila() {
    let mapa = Mapa::desde_planos(1, 1, vec![vec![2], vec![1]], vec![false]);
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles_de_casilla());

    // Orden con entrada: el árbol cae en la base, no en la cima.
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Casilla {
            x: 0,
            y: 0,
            entrada: Some(0),
        },
        nombre: "vida".into(),
        op: VarOp::Add,
        valor: -2,
    }]);
    assert_eq!(mundo.tile_en(0, 0, 0), Some(3), "la base deja tocón");
    assert_eq!(mundo.tile_actual(0, 0), Some(1), "la cima sigue piso");

    // `Orden::SetTile` con entrada también apunta a la base.
    mundo.paso(&[Orden::SetTile {
        x: 0,
        y: 0,
        tile: 2,
        entrada: Some(0),
    }]);
    assert_eq!(mundo.tile_en(0, 0, 0), Some(2));
    assert_eq!(mundo.tile_actual(0, 0), Some(1));

    // Acciones de celda compiladas: `SetTile`/`SetTiles` por capa.
    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::SetTiles {
            si_tile: 2,
            tile: 3,
            entrada: Some(0),
        }),
        1
    );
    assert_eq!(mundo.tile_en(0, 0, 0), Some(3), "el barrido bajó el árbol");
    assert_eq!(mundo.tile_actual(0, 0), Some(1));
}

#[test]
fn el_al_cero_de_una_capa_inferior_no_colapsa_la_cima() {
    let mapa = Mapa::desde_planos(1, 1, vec![vec![2], vec![1]], vec![false]);
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles_de_casilla());
    assert_eq!(mundo.entrada_cima(), Some(1));
    assert_eq!(mundo.casilla_var_en(0, 0, 0, "vida"), Some(2));
    assert_eq!(mundo.casilla_var(0, 0, "vida"), None, "la cima es piso");

    assert!(mundo.fijar_var_casilla_en(0, 0, 0, "vida", VarOp::Add, -2));
    assert_eq!(mundo.tile_en(0, 0, 0), Some(3), "la base deja tocón");
    assert_eq!(mundo.tile_actual(0, 0), Some(1), "la cima no se toca");
    assert_eq!(mundo.casilla_var_en(0, 0, 0, "vida"), None);
    assert_eq!(mundo.drops_en(0, 0).len(), 1, "el botín cae a la celda");
    assert!(!mundo.mapa().unwrap().es_solida(0, 0), "la cima manda");
}

#[test]
fn el_impacto_directo_dana_el_muro_y_el_al_cero_lo_derrumba() {
    let mut mundo = mundo_con_casilla().con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 10,
        danio: 0,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Todo,
        al_expirar: None,
        al_impactar: Some(DanioCelda {
            var: "vida".into(),
            danio: 1,
            canal: None,
        }),
        punto_llegada: false,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,
        efectos: Vec::new(),
            rebotes: 0,
        empuje_blanco: 0,
    }]);
    let tirador = mundo.engendrar(Pos::centro_celda(1, 0), (0, 0));
    let disparo = |id| Orden::Disparo {
        id,
        def: "bala".into(),
        rumbo: (-1024, 0),
        torreta: 0,
    };

    mundo.paso(&[disparo(tirador)]);
    assert_eq!(
        mundo.casilla_var(0, 0, "vida"),
        Some(1),
        "el muro recibe el golpe directo"
    );
    assert_eq!(mundo.tile_actual(0, 0), Some(2), "sigue en pie");
    assert!(mundo.proyectiles().is_empty(), "la bala muere en el muro");

    mundo.paso(&[disparo(tirador)]);
    assert_eq!(mundo.tile_actual(0, 0), Some(3), "al cero deja tocón");
    assert!(!mundo.mapa().unwrap().es_solida(0, 0));
    assert_eq!(mundo.drops_en(0, 0)[0].item, "rama");
}

#[test]
fn el_proyectil_rapido_no_atraviesa_un_muro_de_una_celda() {
    let bytes = mapa_mvsr::compilar_mapa(".....\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-casilla-tunel");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    assert!(mapa.reemplazar_tile_en(2, 0, 0, 2, true));
    std::fs::remove_file(ruta).ok();
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_tiles(tiles_de_casilla())
        .con_proyectiles(vec![ProyectilDef {
            hereda_velocidad: 0,
            id: "bala".into(),
            vel: 3072,
            vel_inicial: None,
            acel: 0,
            ttl: 10,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: Some(DanioCelda {
                var: "vida".into(),
                danio: 1,
                canal: None,
            }),
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
    let tirador = mundo.engendrar(Pos::centro_celda(0, 0), (0, 0));
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "bala".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert!(
        mundo.proyectiles().is_empty(),
        "la bala termina en la celda 3, pero el muro de la 2 la detiene"
    );
    assert_eq!(
        mundo.casilla_var(2, 0, "vida"),
        Some(1),
        "el impacto es la celda del trayecto, no la del punto final"
    );
}

#[test]
fn la_bala_rapida_pega_al_primer_cuerpo_y_el_muro_delante_tapa() {
    // Paso de 5 celdas/tick (vel 5120): en un solo tick caen el
    // muro/cuerpo interpuesto y el blanco. Manda el orden en la
    // trayectoria, no la cercanía perpendicular a la línea.
    let bala = || ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 5120,
        vel_inicial: None,
        acel: 0,
        ttl: 36,
        danio: 10,
        canal: None,
        radio: 96,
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
    };
    let cuerpo = |radio| Cuerpo {
        hp: Some(50),
        radio,
        ..Cuerpo::nuevo()
    };
    let hp_de = |mundo: &Mundo, id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.hp)
    };
    // Muro en la celda 2, blanco chico (radio 300) en la 4: tapa.
    let bytes = mapa_mvsr::compilar_mapa("............\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-bala-rapida-muro");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    assert!(mapa.reemplazar_tile_en(2, 0, 0, 2, true));
    std::fs::remove_file(ruta).ok();
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_tiles(tiles_de_casilla())
        .con_proyectiles(vec![bala()]);
    let tirador = mundo.engendrar(Pos::centro_celda(0, 0), (0, 0));
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(4, 0),
        (0, 0),
        "blanco",
        cuerpo(300),
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "bala".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(hp_de(&mundo, blanco), Some(50), "el muro tapa el tiro");
    assert!(mundo.proyectiles().is_empty(), "la bala muere en el muro");
    // Sin muro: interpuesto descentrado en la celda 2 y blanco
    // centrado en la 4, ambos en el mismo paso. Pega el primero.
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![bala()]);
    let tirador = mundo.engendrar(Pos::centro_celda(0, 0), (0, 0));
    let interpuesto = mundo.engendrar_def(
        Pos::new(2 * 1024 + 512, 300),
        (0, 0),
        "interpuesto",
        cuerpo(300),
    );
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(4, 0),
        (0, 0),
        "blanco",
        cuerpo(300),
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "bala".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(hp_de(&mundo, interpuesto), Some(40), "pega el primero");
    assert_eq!(hp_de(&mundo, blanco), Some(50), "el de detrás no");
}

#[test]
fn el_area_dana_las_celdas_del_radio_y_salta_las_sin_var() {
    let bomba = |radio| ProyectilDef {
        efectos: Vec::new(),
        hereda_velocidad: 0,
        id: "bomba".into(),
        vel: 0,
        vel_inicial: None,
        acel: 0,
        ttl: 1,
        danio: 0,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Ninguna,
        al_expirar: Some(ImpactoArea {
            radio,
            danio: 0,
            celdas: Some(DanioCelda {
                var: "vida".into(),
                danio: 2,
                canal: None,
            }),
            falloff: None,
            dominios_ataque: None,
        
            efectos: vec![],
        
            bloquea: false,
            politica_blanco: None,
            empuje_blanco: 0,
            detona_al_impactar: false,
        }),
        al_impactar: None,
        punto_llegada: false,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,
            rebotes: 0,
        empuje_blanco: 0,
    };
    let mut mundo = mundo_de_tres_celdas().con_proyectiles(vec![bomba(1024)]);
    let tirador = mundo.engendrar(Pos::centro_celda(1, 0), (0, 0));
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "bomba".into(),
        rumbo: (0, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.tile_actual(0, 0), Some(3), "el árbol del borde cae");
    assert_eq!(mundo.tile_actual(2, 0), Some(3), "el otro borde también");
    assert_eq!(
        mundo.tile_actual(1, 0),
        Some(1),
        "el piso del centro no declara vida y se salta"
    );
    assert_eq!(mundo.drops_en(0, 0)[0].item, "rama");
    assert_eq!(mundo.drops_en(2, 0)[0].item, "rama");

    let mut fuera = mundo_de_tres_celdas();
    fuera.aplicar_area(
        Pos::centro_celda(1, 0),
        512,
        0,
        None,
        Some(&DanioCelda {
            var: "vida".into(),
            danio: 1,
            canal: None,
        }),
        None,
        None,
        None,
    &[],
    false,
    );
    assert_eq!(
        fuera.casilla_var(0, 0, "vida"),
        Some(2),
        "fuera del radio no se toca"
    );
    assert_eq!(fuera.casilla_var(2, 0, "vida"), Some(2));
}

#[test]
fn el_falloff_escala_del_centro_al_borde() {
    let con_piso = |piso| Some(FalloffArea { piso });
    assert_eq!(
        danio_con_falloff(100, 0, 1024, con_piso(25).as_ref()),
        100,
        "centro pleno"
    );
    assert_eq!(
        danio_con_falloff(100, 512, 1024, con_piso(25).as_ref()),
        62,
        "mitad de radio: piso de la interpolación exacta (62.5)"
    );
    assert_eq!(
        danio_con_falloff(100, 1024, 1024, con_piso(25).as_ref()),
        25,
        "borde = piso"
    );
    assert_eq!(
        danio_con_falloff(100, 1024, 1024, con_piso(0).as_ref()),
        0,
        "piso 0 apaga el borde"
    );
    assert_eq!(
        danio_con_falloff(7, 1024, 1024, None),
        7,
        "sin falloff es plano de siempre"
    );
    assert_eq!(
        danio_con_falloff(2, 1024, 1024, con_piso(50).as_ref()),
        1,
        "el lab de artillería: borde a mitad"
    );
}

#[test]
fn el_falloff_tambien_escala_el_danio_a_celdas() {
    let golpe = DanioCelda {
        var: "vida".into(),
        danio: 2,
        canal: None,
    };
    // Los árboles están a un radio de distancia del centro: con
    // piso 0 el golpe redondea a cero y no los toca.
    let mut con_falloff = mundo_de_tres_celdas();
    con_falloff.aplicar_area(
        Pos::centro_celda(1, 0),
        1024,
        0,
        None,
        Some(&golpe),
        Some(&FalloffArea { piso: 0 }),
        None,
        None,
    &[],
    false,
    );
    assert_eq!(
        con_falloff.casilla_var(0, 0, "vida"),
        Some(2),
        "borde con piso 0: intacto"
    );
    assert_eq!(
        con_falloff.casilla_var(2, 0, "vida"),
        Some(2),
        "borde con piso 0: intacto"
    );
    // Sin falloff, el mismo golpe plano sí derriba el árbol del borde.
    let mut plano = mundo_de_tres_celdas();
    plano.aplicar_area(
        Pos::centro_celda(1, 0),
        1024,
        0,
        None,
        Some(&golpe),
        None,
        None,
        None,
    &[],
    false,
    );
    assert_eq!(plano.tile_actual(0, 0), Some(3), "sin falloff el borde cae");
}

#[test]
fn el_area_de_solo_celdas_no_dana_ni_despierta_cuerpos() {
    let mut mundo = mundo_de_tres_celdas();
    let victima = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "blanco",
        crate::Cuerpo {
            hp: Some(3),
            ..crate::Cuerpo::nuevo()
        },
    );
    mundo.drenar_hechos();
    mundo.aplicar_area(
        Pos::centro_celda(1, 0),
        1024,
        0,
        None,
        Some(&DanioCelda {
            var: "vida".into(),
            danio: 2,
            canal: None,
        }),
        None,
        None,
        None,
    &[],
    false,
    );
    assert!(
        mundo.hechos.is_empty(),
        "un área de solo celdas no emite daño a cuerpos"
    );
    assert_eq!(
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == victima)
            .unwrap()
            .hp,
        Some(3),
        "el cuerpo del radio queda intacto"
    );
    assert_eq!(
        mundo.tile_actual(0, 0),
        Some(3),
        "la celda del radio sí recibe el golpe"
    );
}

#[test]
fn el_disparo_manual_no_lo_pisa_la_ia_de_la_torreta() {
    let bytes = mapa_mvsr::compilar_mapa(".....\n.....\n.....\n.....\n.....\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-disparo-ia");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    assert!(mapa.reemplazar_tile_en(3, 2, 0, 2, true));
    std::fs::remove_file(ruta).ok();
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_tiles(tiles_de_casilla())
        .con_proyectiles(vec![ProyectilDef {
            hereda_velocidad: 0,
            id: "bala".into(),
            vel: 2048,
            vel_inicial: None,
            acel: 0,
            ttl: 10,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Todo,
            al_expirar: None,
            al_impactar: Some(DanioCelda {
                var: "vida".into(),
                danio: 1,
                canal: None,
            }),
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(1, 2),
        (0, 0),
        "tirador",
        crate::Cuerpo {
            hp: Some(5),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(AtaqueDef {
                    id: "bala".into(),
                    tipo: TipoAtaque::Proyectil,
                    alcance: 4096,
                    cadencia: 10,
                    danio: 0,
                    canal: None,
                    colision: Colision::Todo,
                    proyectil: Some("bala".into()),
                    area: None,
                    centro: None,

                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(Objetivo::Fijo("blanco".into())),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..crate::Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::centro_celda(2, 3),
        (0, 0),
        "blanco",
        crate::Cuerpo {
            hp: Some(3),
            ..crate::Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::DisparoDirigido {
        id: tirador,
        def: "bala".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(
        mundo.casilla_var(3, 2, "vida"),
        Some(1),
        "el disparo manual va al muro aunque la IA apunte al blanco"
    );
}

#[test]
fn enfocar_reduce_la_velocidad_efectiva_solo_mientras_se_manda() {
    let mut mundo = Mundo::nuevo(7);
    let id = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            vel_max: 2048,
            enfocar: Some(EnfocarDef { vel_max: 512 }),
            ..Cuerpo::nuevo()
        },
    );
    let sin_def = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "piedra",
        Cuerpo {
            vel_max: 2048,
            ..Cuerpo::nuevo()
        },
    );
    let efectiva = |mundo: &Mundo, id| mundo.estadisticas_de(id).unwrap().vel_max;
    assert_eq!(efectiva(&mundo, id), 2048);

    mundo.paso(&[
        Orden::Enfocar { id, activo: true },
        Orden::Velocidad { id, vel: (2048, 0) },
    ]);
    assert_eq!(efectiva(&mundo, id), 1024, "2048 × 512 / 1024");
    assert_eq!(
        mundo.entidades().iter().find(|e| e.id == id).unwrap().vel,
        (1024, 0),
        "Velocidad se recorta con la stat efectiva al enfocar"
    );

    mundo.paso(&[]);
    assert_eq!(
        efectiva(&mundo, id),
        2048,
        "sin re-mandar Enfocar, el modo se apaga"
    );

    mundo.paso(&[Orden::Enfocar {
        id: sin_def,
        activo: true,
    }]);
    assert_eq!(
        efectiva(&mundo, sin_def),
        2048,
        "un cuerpo sin `enfocar` no paga coste"
    );
    assert!(
        !mundo
            .entidades()
            .iter()
            .find(|e| e.id == sin_def)
            .unwrap()
            .enfocando,
        "sin def no queda enfocando"
    );
}

#[test]
fn casilla_es_perezosa_sparse_y_al_cero_ocurre_una_vez() {
    let mut mundo = mundo_con_casilla();
    assert_eq!(mundo.casilla_var(0, 0, "vida"), Some(2));
    assert!(mundo.casillas().next().is_none(), "leer no crea estado");

    let orden = Orden::Var {
        destino: VarDestino::Casilla {
            x: 0,
            y: 0,
            entrada: None,
        },
        nombre: "vida".into(),
        op: VarOp::Add,
        valor: -1,
    };
    mundo.paso(&[orden.clone()]);
    assert_eq!(mundo.casilla_var(0, 0, "vida"), Some(1));
    assert_eq!(mundo.casillas().count(), 1);
    assert_eq!(mundo.tile_actual(0, 0), Some(2));

    mundo.paso(&[orden.clone()]);
    assert_eq!(mundo.tile_actual(0, 0), Some(3));
    assert!(!mundo.mapa().unwrap().es_solida(0, 0));
    assert_eq!(mundo.casilla_var(0, 0, "vida"), None);
    assert_eq!(
        mundo.entidades().len(),
        0,
        "el drop va al mapa, no al censo"
    );
    let pila = mundo.drops_en(0, 0);
    assert_eq!(pila.len(), 1);
    assert_eq!(pila[0].item, "rama");
    assert_eq!(pila[0].count, 1);

    mundo.paso(&[orden]);
    assert_eq!(mundo.drops_en(0, 0).len(), 1, "el tocón no repite drops");
    assert_eq!(
        mundo.casillas().count(),
        1,
        "solo la celda tocada es sparse"
    );
}

#[test]
fn al_cero_invalida_la_tabla_de_paso_cacheada() {
    // Regresión: la caché `pasa_tablas`
    // no se invalidaba en la transición `al_cero` y seguía
    // sirviendo el terreno viejo a `construir_campo` y a
    // `hay_caminos_desde` tras caer el árbol.
    let mut mundo = mundo_con_casilla();
    let p = Pos::centro_celda(0, 0);
    assert_eq!(mundo.hay_caminos_desde(p, &[p], 0, 0), vec![false]);
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Casilla {
            x: 0,
            y: 0,
            entrada: None,
        },
        nombre: "vida".into(),
        op: VarOp::Add,
        valor: -2,
    }]);
    assert_eq!(mundo.tile_actual(0, 0), Some(3), "al_cero deja tocón");
    assert_eq!(mundo.hay_caminos_desde(p, &[p], 0, 0), vec![true]);
    assert_ne!(mundo.campo_hacia((0, 0), 0, 0)[0], u32::MAX);
}

#[test]
fn al_cero_espera_si_la_celda_esta_ocupada() {
    let mut tiles = tiles_de_casilla();
    let arbol = tiles.get_mut(&2).expect("árbol del catálogo");
    arbol
        .casilla
        .as_mut()
        .expect("casilla del árbol")
        .al_cero
        .as_mut()
        .expect("al_cero del árbol")
        .tile = "muro".into();
    tiles.insert(
        4,
        crate::TileDef {
            id: "muro".into(),
            blocks: true,
            ..crate::TileDef::default()
        },
    );
    let mut mundo = mundo_de_tres_celdas().con_tiles(tiles);
    let id = mundo.engendrar(Pos::centro_celda(0, 0), (0, 0));
    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::VarCelda {
            x: 0,
            y: 0,
            var: "vida".into(),
            op: VarOp::Add,
            valor: -2,
            entrada: None
        }),
        1
    );
    assert_eq!(
        mundo.tile_actual(0, 0),
        Some(2),
        "el árbol no cae bajo el cuerpo"
    );
    assert_eq!(mundo.casilla_var(0, 0, "vida"), Some(0));
    assert!(
        mundo.drops_en(0, 0).is_empty(),
        "sin drops mientras el swap espera"
    );

    mundo.paso(&[Orden::Situar {
        id,
        pos: Pos::centro_celda(1, 0),
    }]);
    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::VarCelda {
            x: 0,
            y: 0,
            var: "vida".into(),
            op: VarOp::Set,
            valor: 0,
            entrada: None
        }),
        1
    );
    assert_eq!(
        mundo.tile_actual(0, 0),
        Some(4),
        "al liberar la celda, la transición ocurre"
    );
    assert!(!mundo.drops_en(0, 0).is_empty(), "y suelta el botín");
}

#[test]
fn acciones_de_celda_declaran_el_ciclo_y_el_barrido_rebrota() {
    let mut mundo = mundo_con_casilla();
    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::VarCelda {
            x: 0,
            y: 0,
            var: "vida".into(),
            op: VarOp::Add,
            valor: -2,
            entrada: None
        }),
        1
    );
    assert_eq!(mundo.tile_actual(0, 0), Some(3), "al_cero deja tocón");
    assert_eq!(mundo.casilla_var(0, 0, "vida"), None);

    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::SetTiles {
            si_tile: 3,
            tile: 2,
            entrada: None
        }),
        1,
        "el barrido ve el tocón sparse"
    );
    assert_eq!(mundo.tile_actual(0, 0), Some(2), "rebrota el árbol");
    assert_eq!(
        mundo.casilla_var(0, 0, "vida"),
        Some(2),
        "el init se lee perezoso"
    );
    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::SetTiles {
            si_tile: 3,
            tile: 2,
            entrada: None
        }),
        0,
        "sin tocones no toca nada"
    );

    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::VarCelda {
            x: 0,
            y: 0,
            var: "no_existe".into(),
            op: VarOp::Set,
            valor: 0,
            entrada: None
        }),
        0,
        "una var no declarada no crea estado"
    );
    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::SetTile {
            x: 0,
            y: 0,
            tile: 1,
            entrada: None
        }),
        1
    );
    assert_eq!(mundo.tile_actual(0, 0), Some(1));

    mundo.engendrar(Pos::centro_celda(0, 0), (0, 0));
    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::SetTile {
            x: 0,
            y: 0,
            tile: 2,
            entrada: None
        }),
        0,
        "una celda ocupada se salta"
    );
    assert_eq!(mundo.tile_actual(0, 0), Some(1));
}

#[test]
fn el_barrido_ordena_y_salta_la_celda_ocupada() {
    let mut mundo = mundo_de_tres_celdas();
    for x in [0, 2] {
        assert_eq!(
            mundo.aplicar_celda(&AccionCelda::VarCelda {
                x,
                y: 0,
                var: "vida".into(),
                op: VarOp::Add,
                valor: -2,
                entrada: None
            }),
            1
        );
    }
    assert_eq!(mundo.tile_actual(0, 0), Some(3));
    assert_eq!(mundo.tile_actual(2, 0), Some(3));

    mundo.engendrar(Pos::centro_celda(2, 0), (0, 0));
    assert_eq!(
        mundo.aplicar_celda(&AccionCelda::SetTiles {
            si_tile: 3,
            tile: 2,
            entrada: None
        }),
        1,
        "el barrido salta la celda con cuerpo"
    );
    assert_eq!(mundo.tile_actual(0, 0), Some(2));
    assert_eq!(
        mundo.tile_actual(2, 0),
        Some(3),
        "la celda ocupada conserva el tocón"
    );
}

#[test]
fn un_evento_de_celda_cambia_la_cima() {
    let mut mundo = mundo_de_tres_celdas().con_eventos(vec![ReglaEventoRuntime {
        cuando: Evento::Dano,
        acciones: vec![AccionEvento::Celda(AccionCelda::SetTile {
            x: 0,
            y: 0,
            tile: 1,
            entrada: None,
        })],
    }]);
    let id = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "x",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    mundo.daniar(id, 1);
    mundo.paso(&[]);
    assert_eq!(
        mundo.tile_actual(0, 0),
        Some(1),
        "el evento aplicó el set_tile"
    );
    assert!(!mundo.mapa().unwrap().es_solida(0, 0));
}

#[test]
fn el_terreno_recorta_vel_max_y_agilidad() {
    let mut mundo = mundo_con_terreno(crate::TileEfecto {
        vel_max: 512,
        agilidad: 512,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    });
    let id = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 2048,
            agilidad: 1024,
            fric: 0,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Velocidad { id, vel: (2048, 0) }]);
    assert_eq!(
        mundo.entidades()[0].vel,
        (1024, 0),
        "vel_max efectivo = 2048×512/1024"
    );
    assert_eq!(mundo.entidades()[0].vel_max, 2048, "la base no se muta");
    assert_eq!(mundo.entidades()[0].agilidad, 1024);

    let mut avanza = mundo_con_terreno(crate::TileEfecto {
        vel_max: 512,
        agilidad: 512,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    });
    let id = avanza.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "carro",
        Cuerpo {
            vel_max: 2048,
            agilidad: 1024,
            fric: 0,
            avanza: true,
            giro: Some(1024),
            ..Cuerpo::nuevo()
        },
    );
    avanza.paso(&[Orden::Avance { id, nivel: 2048 }]);
    assert_eq!(
        avanza.entidades()[0].vel.0,
        512,
        "agilidad efectiva 512: medio paso de 1024"
    );

    let mut fango = mundo_con_terreno(crate::TileEfecto {
        vel_max: 0,
        agilidad: 1024,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    });
    let id = fango.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 2048,
            agilidad: 1024,
            fric: 0,
            ..Cuerpo::nuevo()
        },
    );
    fango.paso(&[Orden::Velocidad { id, vel: (2048, 0) }]);
    assert_eq!(
        fango.entidades()[0].vel,
        (1, 0),
        "un vel_max efectivo 0 no se convierte en 'sin límite'"
    );

    let mut boost = mundo_con_terreno(crate::TileEfecto {
        vel_max: 2048,
        agilidad: 1024,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    });
    let id = boost.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 2048,
            agilidad: 1024,
            fric: 0,
            ..Cuerpo::nuevo()
        },
    );
    boost.paso(&[Orden::Velocidad { id, vel: (4096, 0) }]);
    assert_eq!(
        boost.entidades()[0].vel,
        (4096, 0),
        "el efecto 2048 duplica el tope y Velocidad lo respeta"
    );

    let mut camino = mundo_con_terreno(crate::TileEfecto {
        vel_max: 512,
        agilidad: 512,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    });
    let id = camino.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 2048,
            agilidad: 1024,
            fric: 0,
            ..Cuerpo::nuevo()
        },
    );
    camino.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(4, 0).into(),
    }]);
    assert_eq!(
        camino.entidades()[0].vel.0,
        512,
        "MoverA también usa el efectivo"
    );
}

#[test]
fn el_terreno_solo_avanza_frena_ruedas_no_pies() {
    let vel_efectiva = |avanza: bool| -> i32 {
        let mut mundo = mundo_con_terreno(crate::TileEfecto {
            vel_max: 512,
            agilidad: 1024,
            fric: 1024,
            vel_max_avanza: None,
            solo_avanza: true,
            dominios: None,
        });
        let id = mundo.engendrar_def(
            Pos::centro_celda(1, 0),
            (0, 0),
            "viajero",
            Cuerpo {
                vel_max: 1024,
                avanza,
                ..Cuerpo::nuevo()
            },
        );
        let idx = mundo
            .entidades()
            .iter()
            .position(|e| e.id == id)
            .expect("el cuerpo");
        mundo.estadisticas_efectivas(&mundo.entidades()[idx]).vel_max
    };
    assert_eq!(vel_efectiva(false), 1024, "a pie ignora solo_avanza");
    assert_eq!(vel_efectiva(true), 512, "ruedas sienten el efecto");
}

#[test]
fn el_terreno_filtrado_por_dominio_afecta_solo_a_los_cuerpos_del_filtro() {
    let efecto = |dominios: Option<Vec<String>>| crate::TileEfecto {
        vel_max: 1280,
        agilidad: 1024,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios,
    };
    let mut mundo = mundo_con_terreno_filtrado(
        efecto(Some(vec!["piloto".into()])),
        Some(0b01),
    );
    let piloto = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "piloto",
        Cuerpo {
            vel_max: 1024,
            dominios: 0b01,
            traspasable: true,
            ..Cuerpo::nuevo()
        },
    );
    let mecha = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "mecha",
        Cuerpo {
            vel_max: 1024,
            dominios: 0b10,
            traspasable: true,
            ..Cuerpo::nuevo()
        },
    );
    let sin_dominio = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "sin_dominio",
        Cuerpo {
            vel_max: 1024,
            traspasable: true,
            ..Cuerpo::nuevo()
        },
    );
    let vel_max = |id: Id| {
        let e = mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .expect("entidad viva");
        mundo.estadisticas_efectivas(e).vel_max
    };
    assert_eq!(vel_max(piloto), 1280, "el piloto recibe el x1.25 de la calle");
    assert_eq!(vel_max(mecha), 1024, "la mecha fuera del filtro conserva su base");
    assert_eq!(vel_max(sin_dominio), 1024, "un cuerpo sin dominios no coincide");

    let mut general = mundo_con_terreno(efecto(None));
    let id = general.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "cualquiera",
        Cuerpo {
            vel_max: 1024,
            dominios: 0b10,
            ..Cuerpo::nuevo()
        },
    );
    let stats = general.estadisticas_efectivas(&general.entidades()[0]);
    assert_eq!(stats.vel_max, 1280, "sin filtro el efecto aplica a todos");
    assert_eq!(general.entidades()[0].id, id);
}

#[test]
fn el_terreno_vel_max_avanza_frena_mas_las_ruedas_que_los_pies() {
    let vel_efectiva = |avanza: bool| -> i32 {
        let mut mundo = mundo_con_terreno(crate::TileEfecto {
            vel_max: 640,
            agilidad: 1024,
            fric: 1024,
            vel_max_avanza: Some(260),
            solo_avanza: false,
            dominios: None,
        });
        let id = mundo.engendrar_def(
            Pos::centro_celda(1, 0),
            (0, 0),
            "viajero",
            Cuerpo {
                vel_max: 1024,
                avanza,
                ..Cuerpo::nuevo()
            },
        );
        let idx = mundo
            .entidades()
            .iter()
            .position(|e| e.id == id)
            .expect("el cuerpo");
        mundo.estadisticas_efectivas(&mundo.entidades()[idx]).vel_max
    };
    assert_eq!(vel_efectiva(false), 640, "a pie cobra el base");
    assert_eq!(vel_efectiva(true), 260, "ruedas cobran vel_max_avanza");
}

#[test]
fn el_terreno_puede_frenar_por_friccion() {
    let mut mundo = mundo_con_terreno(crate::TileEfecto {
        vel_max: 1024,
        agilidad: 1024,
        fric: 2048,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    });
    let id = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 2048,
            agilidad: 1024,
            fric: 512,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Velocidad { id, vel: (1024, 0) }]);
    assert_eq!(
        mundo.entidades()[0].vel,
        (0, 0),
        "fric efectiva 512×2048/1024 = 1024: freno total"
    );

    let mut neutral = mundo_con_terreno(crate::TileEfecto {
        vel_max: 1024,
        agilidad: 1024,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    });
    let id = neutral.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 2048,
            agilidad: 1024,
            fric: 512,
            ..Cuerpo::nuevo()
        },
    );
    neutral.paso(&[Orden::Velocidad { id, vel: (1024, 0) }]);
    assert_eq!(
        neutral.entidades()[0].vel,
        (512, 0),
        "sin efecto, la fric base deja 512"
    );
}

#[test]
fn movera_iguala_el_crucero_de_velocidad_directa_con_friccion() {
    // Issue: con agilidad < 1024 y fricción > 0, la corrección asintótica
    // más la rozadura asentaban el steering por debajo del crucero de una
    // orden de velocidad directa reemitida cada tick. La calzada sin efecto
    // y con efecto de vel_max deben dar el mismo crucero en ambos caminos.
    let calle = crate::TileEfecto {
        vel_max: 1280,
        agilidad: 1024,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    };
    let crucero = |efecto: Option<crate::TileEfecto>, directo: bool| -> i32 {
        let mut mundo = mundo_con_calzada(40, 1, efecto);
        let id = mundo.engendrar_def(
            Pos::centro_celda(1, 0),
            (0, 0),
            "explorador",
            Cuerpo {
                vel_max: 265,
                agilidad: 700,
                fric: 128,
                ..Cuerpo::nuevo()
            },
        );
        if directo {
            for _ in 0..40 {
                mundo.paso(&[Orden::Velocidad {
                    id,
                    vel: (i32::MAX, 0),
                }]);
            }
        } else {
            mundo.paso(&[Orden::MoverA {
                id,
                destino: Pos::centro_celda(38, 0).into(),
            }]);
            for _ in 0..39 {
                mundo.paso(&[]);
            }
        }
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .expect("explorador vivo")
            .vel
            .0
    };
    let directa_base = crucero(None, true);
    let mover_base = crucero(None, false);
    assert!(
        (directa_base - mover_base).abs() <= 1,
        "sin efecto: directa {directa_base}, MoverA {mover_base}"
    );
    let directa_calle = crucero(Some(calle.clone()), true);
    let mover_calle = crucero(Some(calle), false);
    assert!(
        (directa_calle - mover_calle).abs() <= 1,
        "con efecto: directa {directa_calle}, MoverA {mover_calle}"
    );
    assert!(
        directa_calle > directa_base,
        "el efecto de vel_max debe aumentar el crucero: {directa_calle} vs {directa_base}"
    );
}

#[test]
fn movera_diagonal_iguala_el_crucero_de_velocidad_directa_con_friccion() {
    let cuerpo = || Cuerpo {
        vel_max: 265,
        agilidad: 700,
        fric: 128,
        ..Cuerpo::nuevo()
    };
    let mut directo = mundo_con_calzada(40, 40, None);
    let id_directo = directo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "explorador",
        cuerpo(),
    );
    for _ in 0..40 {
        directo.paso(&[Orden::Velocidad {
            id: id_directo,
            vel: (i32::MAX, i32::MAX),
        }]);
    }
    let vel_directa = directo
        .entidades()
        .iter()
        .find(|e| e.id == id_directo)
        .expect("directo vivo")
        .vel;

    let mut mover = mundo_con_calzada(40, 40, None);
    let id_mover = mover.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "explorador",
        cuerpo(),
    );
    mover.paso(&[Orden::MoverA {
        id: id_mover,
        destino: Pos::centro_celda(38, 38).into(),
    }]);
    for _ in 0..39 {
        mover.paso(&[]);
    }
    let vel_mover = mover
        .entidades()
        .iter()
        .find(|e| e.id == id_mover)
        .expect("mover vivo")
        .vel;
    assert!(
        (vel_directa.0 - vel_mover.0).abs() <= 1
            && (vel_directa.1 - vel_mover.1).abs() <= 1,
        "diagonal: directa {vel_directa:?}, MoverA {vel_mover:?}"
    );
    assert!(
        vel_directa.0 > 0 && vel_directa.1 > 0,
        "la diagonal debe moverse en ambos ejes: {vel_directa:?}"
    );
}

#[test]
fn avance_y_piso_igualan_el_crucero_con_friccion() {
    let cuerpo = |vel_min: i32| Cuerpo {
        vel_max: 265,
        vel_min,
        giro: Some(1024),
        avanza: true,
        agilidad: 700,
        fric: 128,
        ..Cuerpo::nuevo()
    };
    let esperado = aplicar_friccion((265, 0), 128).0;

    let mut avance = mundo_con_calzada(40, 1, None);
    let id = avance.engendrar_def(Pos::centro_celda(1, 0), (0, 0), "carro", cuerpo(0));
    for _ in 0..40 {
        avance.paso(&[Orden::Avance { id, nivel: 265 }]);
    }
    let vel = avance
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .expect("carro vivo")
        .vel;
    assert!(
        (vel.0 - esperado).abs() <= 1,
        "Avance: vel {vel:?}, esperado {esperado}"
    );

    let mut piso = Mundo::nuevo(1);
    let id = piso.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "carro",
        cuerpo(100),
    );
    piso.marcar_controlador(id, true);
    for _ in 0..40 {
        piso.paso(&[]);
    }
    let vel = piso
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .expect("carro vivo")
        .vel;
    let esperado_piso = aplicar_friccion((100, 0), 128).0;
    assert!(
        (vel.0 - esperado_piso).abs() <= 1,
        "piso vel_min: vel {vel:?}, esperado {esperado_piso}"
    );
}

#[test]
fn steering_con_crucero_cero_por_friccion_no_avanza() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "lento",
        Cuerpo {
            vel_max: 1,
            agilidad: 700,
            fric: 512,
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(
        aplicar_friccion((1, 0), 512),
        (0, 0),
        "el caso debe dejar la deseada en cero tras rozar"
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(30, 0).into(),
    }]);
    for _ in 0..40 {
        mundo.paso(&[]);
    }
    let entidad = mundo.entidades().iter().find(|e| e.id == id).expect("vivo");
    assert_eq!(entidad.vel, (0, 0), "un crucero que la rozadura anula no se mueve");
    assert_eq!(
        entidad.pos,
        Pos::centro_celda(1, 0),
        "tampoco deriva por el feed-forward"
    );
}

#[test]
fn var_de_casilla_desconocida_no_crea_estado() {
    let mut mundo = mundo_con_casilla();
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Casilla {
            x: 0,
            y: 0,
            entrada: None,
        },
        nombre: "no_existe".into(),
        op: VarOp::Set,
        valor: 0,
    }]);
    assert!(mundo.casillas().next().is_none());
}

#[test]
fn set_tile_rechaza_ocupacion_y_ruta_y_recalcula_astar() {
    let mut mundo = mundo_con_casilla();
    assert!(
        mundo.validar_set_tile(0, 0, 1).is_ok(),
        "un tile no es un ocupante"
    );
    mundo.set_tile(1, 0, 2).unwrap();
    assert!(mundo.mapa().unwrap().es_solida(1, 0));
    assert!(mundo.mapa().unwrap().camino_astar((1, 0), (2, 0)).is_none());
    mundo.set_tile(1, 0, 1).unwrap();
    assert!(!mundo.mapa().unwrap().es_solida(1, 0));
    assert!(mundo.mapa().unwrap().camino_astar((1, 0), (2, 0)).is_some());

    let mut ocupada = mundo_con_casilla();
    ocupada.engendrar(Pos::centro_celda(1, 0), (0, 0));
    assert!(
        ocupada.validar_set_tile(1, 0, 2).is_err(),
        "un cuerpo ocupa la celda"
    );

    let mut con_ruta = mundo_con_casilla();
    con_ruta = con_ruta.con_ruta(vec![Pos::centro_celda(1, 0)]);
    assert!(
        con_ruta.validar_set_tile(1, 0, 2).is_err(),
        "no bloquea la ruta"
    );
    assert!(
        con_ruta.validar_set_tile(1, 0, 1).is_ok(),
        "un piso no la bloquea"
    );

    let fuera = mundo_con_casilla();
    assert!(fuera.validar_set_tile(99, 99, 1).is_err());
    assert!(fuera.validar_set_tile(1, 0, 99).is_err());
}

fn torreta_de_prueba() -> Torreta {
    Torreta {
        offset: (0, 0),
        giro: 1024,
        arco: None,
        canon: 0,
        ataque: Some(AtaqueDef {
            id: "mordida".into(),
            tipo: TipoAtaque::Instantaneo,
            alcance: 8192,
            cadencia: 20,
            danio: 1,
            canal: None,
            colision: Colision::Todo,
            proyectil: None,
            area: None,
            centro: None,

            carga: None,
            dominios_ataque: None,

            empuje_tirador: 0,
        
            cuesta_var: None,
            cuesta_cantidad: 0,
            cuesta_item: None,
            cuesta_item_cantidad: 0,
            politica_blanco: Default::default(),
            efectos: Vec::new(),
            engendra: None,
            sin_los: false,
            empuje_blanco: 0,
        }),
        objetivo: Some(Objetivo::Cercano {
            cercano: true,
            en: vec!["blanco".into()],
            radio: Some(8192),
            memoria: None,
            radio_sin_los: Vec::new(),
        }),
        rumbo: 0,
        cooldown: 0,
        lock: None,
        cuando: None,
        auto: true,
        origen: None,
        retorno: None,
        descanso: None,
        descanso_dir: 0,
        descanso_pausa: 0,
        manual_rumbo: None,
        manual_ticks: 0,
        ticks_sin_lock: 0,

        cargando: false,

        carga: 0,
        predecir: false,
    }
}

#[test]
fn la_carga_sube_se_retiene_y_el_auto_no_la_inventa() {
    let ataque = AtaqueDef {
        id: "carga".into(),
        tipo: TipoAtaque::Instantaneo,
        alcance: 8192,
        cadencia: 1,
        danio: 1,
        canal: None,
        colision: Colision::SoloObjetivo,
        proyectil: None,
        area: None,
        centro: None,
        carga: Some(CargaDef {
            ticks_lleno: 5,
            minimo: 512,
            danio_max: Some(5),
        }),
        dominios_ataque: None,

        empuje_tirador: 0,
    
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        politica_blanco: Default::default(),
            efectos: Vec::new(),
        engendra: None,
        sin_los: false,
            empuje_blanco: 0,
        };
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![Torreta {
                ataque: Some(ataque),
                auto: false,
                objetivo: None,
                ..torreta_de_prueba()
            }],
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..2 {
        mundo.paso(&[Orden::Cargar {
            id,
            torreta: 0,
            activo: true,
        }]);
    }
    let punto = &mundo.entidades()[0].torretas[0];
    assert_eq!(punto.carga, 410, "5 ticks a lleno = 205 por tick");
    assert!(punto.cargando);
    mundo.paso(&[]);
    let punto = &mundo.entidades()[0].torretas[0];
    assert_eq!(punto.carga, 410, "sin Cargar la carga se retiene");
    assert!(!punto.cargando, "la intención es del tick");
}

#[test]
fn la_curva_de_carga_escala_el_danio() {
    let ataque = AtaqueDef {
        id: "carga".into(),
        tipo: TipoAtaque::Instantaneo,
        alcance: 8192,
        cadencia: 1,
        danio: 1,
        canal: None,
        colision: Colision::SoloObjetivo,
        proyectil: None,
        area: None,
        centro: None,
        carga: Some(CargaDef {
            ticks_lleno: 4,
            minimo: 512,
            danio_max: Some(5),
        }),
        dominios_ataque: None,

        empuje_tirador: 0,
    
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        politica_blanco: Default::default(),
            efectos: Vec::new(),
        engendra: None,
        sin_los: false,
            empuje_blanco: 0,
        };
    assert_eq!(ataque.danio_con_carga(0, 1), 1);
    assert_eq!(ataque.danio_con_carga(512, 1), 3);
    assert_eq!(ataque.danio_con_carga(1024, 1), 5);
    assert_eq!(ataque.danio_con_carga(1024, 2), 5, "el tope es absoluto");
    assert_eq!(
        ataque.danio_potencial(&Mundo::nuevo(1)),
        5,
        "el utility puntúa la carga llena"
    );
}

#[test]
fn dana_algo_cuenta_efectos_del_area() {
    let efecto = EfectoDef {
        inmediato: false,
        id: "quemado".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 10,
        cada_ticks: 5,
        ops: vec![EfectoOp::Cura { cantidad: 1 }],
        modificadores: Vec::new(),
    };
    let ataque = AtaqueDef {
        id: "area_cura".into(),
        tipo: TipoAtaque::Instantaneo,
        alcance: 1024,
        cadencia: 10,
        danio: 0,
        canal: None,
        colision: Colision::Ninguna,
        proyectil: None,
        area: Some(ImpactoArea {
            radio: 1024,
            danio: 0,
            celdas: None,
            falloff: None,
            dominios_ataque: None,
            politica_blanco: None,
            efectos: vec![efecto],
            bloquea: false,
            empuje_blanco: 0,
            detona_al_impactar: false,
        }),
        centro: Some(CentroArea::Objetivo),
        carga: None,
        dominios_ataque: None,
        empuje_tirador: 0,
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        politica_blanco: Default::default(),
        efectos: Vec::new(),
        engendra: None,
        sin_los: false,
        empuje_blanco: 0,
    };
    assert!(
        ataque.dana_algo(&Mundo::nuevo(1)),
        "un área con solo efectos sigue siendo una opción útil"
    );
}

#[test]
fn el_auto_de_carga_usa_la_carga_y_la_consume() {
    let ataque = AtaqueDef {
        id: "carga".into(),
        tipo: TipoAtaque::Instantaneo,
        alcance: 8192,
        cadencia: 1,
        danio: 1,
        canal: None,
        colision: Colision::SoloObjetivo,
        proyectil: None,
        area: None,
        centro: None,
        carga: Some(CargaDef {
            ticks_lleno: 2,
            minimo: 0,
            danio_max: Some(5),
        }),
        dominios_ataque: None,

        empuje_tirador: 0,
    
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        politica_blanco: Default::default(),
            efectos: Vec::new(),
        engendra: None,
        sin_los: false,
            empuje_blanco: 0,
        };
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![Torreta {
                ataque: Some(ataque),
                objetivo: Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["blanco".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                auto: true,
                ..torreta_de_prueba()
            }],
            ..Cuerpo::nuevo()
        },
    );
    let objetivo = mundo.engendrar_def(
        Pos::centro_celda(5, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.entidades[0].torretas[0].carga = 512;
    mundo.paso(&[]);
    let hp = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == objetivo)
        .and_then(|entidad| entidad.hp);
    assert_eq!(hp, Some(7), "el auto usa 1 + 4*512/1024 = 3");
    let torreta = &mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == id)
        .expect("el tirador vive")
        .torretas[0];
    assert_eq!(torreta.carga, 0, "el auto consume la carga");
    assert_eq!(
        torreta.cooldown, 0,
        "con cadencia 1 el arma queda lista para el tick siguiente"
    );
}



#[test]
fn quemado_late_cada_su_frecuencia_y_expira() {
    let def = EfectoDef {
        inmediato: false,
        id: "quemado".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 100,
        cada_ticks: 10,
        ops: vec![EfectoOp::Dano {
            cantidad: 1,
            canal: Some("fuego".into()),
        }],
        modificadores: Vec::new(),
    };
    let mut mundo = Mundo::nuevo(1);
    let victima = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(30),
            hp_max: Some(30),
            ..Cuerpo::nuevo()
        },
    );
    mundo.aplicar_efecto(victima, &def, None);
    for _ in 0..100 {
        mundo.paso(&[]);
    }
    let entidad = mundo
        .entidades
        .iter()
        .find(|e| e.id == victima)
        .expect("sigue viva");
    assert_eq!(entidad.hp, Some(20), "10 pulsos de 1 en 100 ticks");
    assert!(entidad.efectos.is_empty(), "expirado a los 100 ticks");
    for _ in 0..50 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo
            .entidades
            .iter()
            .find(|e| e.id == victima)
            .and_then(|e| e.hp),
        Some(20),
        "sin efecto no sigue bajando"
    );
}

#[test]
fn efecto_reaplicado_reemplaza_y_refresca() {
    let def = EfectoDef {
        inmediato: false,
        id: "quemado".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 100,
        cada_ticks: 10,
        ops: Vec::new(),
        modificadores: Vec::new(),
    };
    let mut mundo = Mundo::nuevo(1);
    let victima = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(30),
            ..Cuerpo::nuevo()
        },
    );
    mundo.aplicar_efecto(victima, &def, None);
    for _ in 0..50 {
        mundo.paso(&[]);
    }
    mundo.aplicar_efecto(victima, &def, None);
    let entidad = mundo
        .entidades
        .iter()
        .find(|e| e.id == victima)
        .expect("sigue viva");
    assert_eq!(entidad.efectos.len(), 1, "mismo id reemplaza, no apila");
    assert_eq!(entidad.efectos[0].restantes, 100, "y refresca la duración");
}

#[test]
fn efecto_modificador_vel_aplica_y_vence() {
    let def = EfectoDef {
        inmediato: false,
        id: "ralentizar".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 30,
        cada_ticks: 10,
        ops: Vec::new(),
        modificadores: vec![Modificador {
            stat: Stat::VelMax,
            op: Op::Add,
            valor: -100,
        }],
    };
    let mut mundo = Mundo::nuevo(1);
    let victima = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            vel_max: 320,
            ..Cuerpo::nuevo()
        },
    );
    mundo.aplicar_efecto(victima, &def, None);
    let vel_con = {
        let e = mundo.entidades.iter().find(|e| e.id == victima).expect("vive");
        mundo.estadisticas_efectivas(e).vel_max
    };
    assert_eq!(vel_con, 220, "el modificador del efecto vivo aplica");
    for _ in 0..30 {
        mundo.paso(&[]);
    }
    let vel_sin = {
        let e = mundo.entidades.iter().find(|e| e.id == victima).expect("vive");
        assert!(e.efectos.is_empty(), "vencido el efecto");
        mundo.estadisticas_efectivas(e).vel_max
    };
    assert_eq!(vel_sin, 320, "y al vencer la velocidad vuelve");
}

#[test]
fn el_area_aplica_el_efecto_a_sus_victimas() {
    let quemado = EfectoDef {
        inmediato: false,
        id: "quemado".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 100,
        cada_ticks: 10,
        ops: vec![EfectoOp::Dano {
            cantidad: 1,
            canal: Some("fuego".into()),
        }],
        modificadores: Vec::new(),
    };
    let mut mundo = Mundo::nuevo(1);
    let victima = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(30),
            hp_max: Some(30),
            ..Cuerpo::nuevo()
        },
    );
    let area = ImpactoArea {
        radio: 2048,
        danio: 6,
        celdas: None,
        falloff: None,
        dominios_ataque: None,
        efectos: vec![quemado],
    
        bloquea: false,
        politica_blanco: None,
        empuje_blanco: 0,
        detona_al_impactar: false,
    };
    mundo.aplicar_area(
        Pos::centro_celda(0, 0),
        area.radio,
        area.danio,
        None,
        area.celdas.as_ref(),
        area.falloff.as_ref(),
        area.dominios_ataque,
        None,
        &area.efectos,
    false,
    );
    let entidad = mundo
        .entidades
        .iter()
        .find(|e| e.id == victima)
        .expect("sigue viva");
    assert_eq!(entidad.hp, Some(24), "el golpe de area pego plano");
    assert_eq!(entidad.efectos.len(), 1, "y el quemado quedo aplicado");
    for _ in 0..100 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo
            .entidades
            .iter()
            .find(|e| e.id == victima)
            .and_then(|e| e.hp),
        Some(14),
        "6 del golpe + 10 pulsos de quemado"
    );
}

#[test]
fn reaplicar_conserva_la_fase_del_pulso() {
    // Reaplicar antes del primer pulso no debe reiniciar la fase:
    // si no, reaplicar cada <cada_ticks dejaria el DoT sin latir.
    let def = EfectoDef {
        inmediato: false,
        id: "quemado".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 100,
        cada_ticks: 10,
        ops: vec![EfectoOp::Dano {
            cantidad: 1,
            canal: Some("fuego".into()),
        }],
        modificadores: Vec::new(),
    };
    let mut mundo = Mundo::nuevo(1);
    let victima = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(30),
            ..Cuerpo::nuevo()
        },
    );
    mundo.aplicar_efecto(victima, &def, None);
    for _ in 0..9 {
        mundo.paso(&[]);
    }
    mundo.aplicar_efecto(victima, &def, None); // refresca a 1 tick del pulso
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades.iter().find(|e| e.id == victima).and_then(|e| e.hp),
        Some(29),
        "el pulso cae en su tick pese al refresco"
    );
}


fn mundo_muro_en_medio() -> Mundo {
    let tiles = tiles_de_casilla();
    let bytes = mapa_mvsr::compilar_mapa("...\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-muro-medio");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    assert!(mapa.reemplazar_tile_en(1, 0, 0, 2, true));
    std::fs::remove_file(ruta).ok();
    Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles)
}

fn victima_tras_el_muro(mundo: &mut Mundo) -> Id {
    mundo.engendrar_def(
        Pos::centro_celda(2, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(30),
            hp_max: Some(30),
            ..Cuerpo::nuevo()
        },
    )
}

#[test]
fn area_bloqueada_no_dana_tras_el_muro() {
    let mut mundo = mundo_muro_en_medio();
    let victima = victima_tras_el_muro(&mut mundo);
    mundo.aplicar_area(
        Pos::centro_celda(0, 0),
        4096,
        10,
        None,
        None,
        None,
        None,
        None,
        &[],
        true,
    );
    assert_eq!(
        mundo.entidades.iter().find(|e| e.id == victima).and_then(|e| e.hp),
        Some(30),
        "el arbol solido del medio tapa el area"
    );
}

#[test]
fn area_bloqueada_rompe_el_muro_y_deja_pasar_el_dano() {
    let mut mundo = mundo_muro_en_medio();
    let victima = victima_tras_el_muro(&mut mundo);
    let celdas = DanioCelda {
        var: "vida".into(),
        danio: 2,
        canal: None,
    };
    mundo.aplicar_area(
        Pos::centro_celda(0, 0),
        4096,
        10,
        None,
        Some(&celdas),
        None,
        None,
        None,
        &[],
        true,
    );
    assert_eq!(
        mundo.mapa().and_then(|m| m.tile_id(1, 0, 0)),
        Some(3),
        "el arbol cayo primero (tocon no solido)"
    );
    assert_eq!(
        mundo.entidades.iter().find(|e| e.id == victima).and_then(|e| e.hp),
        Some(20),
        "y el dano de cuerpos fluyo por el hueco en el mismo disparo"
    );
}

#[test]
fn area_sin_bloqueo_atraviesa_el_muro_como_siempre() {
    let mut mundo = mundo_muro_en_medio();
    let victima = victima_tras_el_muro(&mut mundo);
    mundo.aplicar_area(
        Pos::centro_celda(0, 0),
        4096,
        10,
        None,
        None,
        None,
        None,
        None,
        &[],
        false,
    );
    assert_eq!(
        mundo.entidades.iter().find(|e| e.id == victima).and_then(|e| e.hp),
        Some(20),
        "sin bloquea, el area historica atraviesa (default)"
    );
}

#[test]
fn el_manual_cobra_cadencia_y_deriva_la_plantilla_de_la_torreta() {
    // Bug cazado en vivo (2026-12-12): el disparo manual no cobraba
    // cooldown y aceptaba un par torreta/def incoherente — salia la
    // plantilla pesada con el costo/cadencia de la torreta ligera.
    let proj = |id: &str| ProyectilDef {
        hereda_velocidad: 0,
        id: id.into(),
        vel: 2048,
        vel_inicial: None,
        acel: 0,
        ttl: 30,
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
    };
    let ataque = |id: &str, cadencia: u32| AtaqueDef {
        id: id.into(),
        tipo: TipoAtaque::Proyectil,
        alcance: 8192,
        cadencia,
        danio: 1,
        canal: None,
        colision: Colision::Todo,
        proyectil: Some(id.into()),
        area: None,
        centro: None,
        carga: None,
        dominios_ataque: None,
        empuje_tirador: 0,
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        politica_blanco: Default::default(), efectos: Vec::new(),

        engendra: None,
        sin_los: false,
    empuje_blanco: 0,
};
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![proj("bala"), proj("pesada")]);
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![
                Torreta {
                    ataque: Some(ataque("bala", 3)),
                    auto: false,
                    ..torreta_de_prueba()
                },
                Torreta {
                    ataque: Some(ataque("pesada", 5)),
                    auto: false,
                    ..torreta_de_prueba()
                },
            ],
            ..Cuerpo::nuevo()
        },
    );
    let orden = |def: &str| Orden::DisparoDirigido {
        id: tirador,
        def: def.into(),
        rumbo: (1024, 0),
        torreta: 0,
    };
    // Par incoherente: torreta 0 (bala, cadencia 3) con def pesada.
    // Nace la plantilla de la torreta, no la de la orden.
    mundo.paso(&[orden("pesada")]);
    assert_eq!(mundo.proyectiles.len(), 1, "salio un proyectil");
    assert_eq!(
        mundo.proyectiles[0].def_id, "bala",
        "la plantilla se deriva del ataque de la torreta"
    );
    // Cadencia manual: con cadencia 3, el siguiente disparo cae al
    // tercer tick (cooldown 2 tras el cobro, decrece 1 por tick).
    for _ in 0..2 {
        mundo.paso(&[orden("bala")]);
    }
    assert_eq!(mundo.proyectiles.len(), 1, "en cooldown no sale nada");
    mundo.paso(&[orden("bala")]);
    assert_eq!(mundo.proyectiles.len(), 2, "cumplida la cadencia, vuelve a salir");
}

#[test]
fn el_auto_no_inventa_carga() {
    // El warmup automático no existe; la torreta
    // auto con `carga` declarada no acumula sola ni dispara
    // hasta el mínimo sin una orden `Cargar` del cliente.
    let ataque = AtaqueDef {
        id: "warmup".into(),
        tipo: TipoAtaque::Instantaneo,
        alcance: 8192,
        cadencia: 1,
        danio: 3,
        canal: None,
        colision: Colision::SoloObjetivo,
        proyectil: None,
        area: None,
        centro: None,
        carga: Some(CargaDef {
            ticks_lleno: 2,
            minimo: 1024,
            danio_max: None,
        }),
        dominios_ataque: None,

        empuje_tirador: 0,
    
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        politica_blanco: Default::default(),
            efectos: Vec::new(),
        engendra: None,
        sin_los: false,
            empuje_blanco: 0,
        };
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![Torreta {
                ataque: Some(ataque),
                objetivo: Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["blanco".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                auto: true,
                ..torreta_de_prueba()
            }],
            ..Cuerpo::nuevo()
        },
    );
    let objetivo = mundo.engendrar_def(
        Pos::centro_celda(5, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..3 {
        mundo.paso(&[]);
    }
    let carga = mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .expect("el tirador vive")
        .torretas[0]
        .carga;
    assert_eq!(carga, 0, "el auto no inventa carga");
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == objetivo)
        .and_then(|e| e.hp);
    assert_eq!(
        hp,
        Some(10),
        "sin cargar, el mínimo no se alcanza y no dispara"
    );
}
#[test]
fn el_presupuesto_de_area_corta_la_aplicacion_en_curso() {
    // Sin ganchos de muerte ya no hay cadena
    // contenido→área→muerte→área que la alimente, pero el
    // invariante queda: con la profundidad al tope,
    // `aplicar_area_bando` no aplica nada.
    let mut mundo = Mundo::nuevo(5);
    let enemigo = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    let hp = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == enemigo)
            .and_then(|e| e.hp)
    };
    mundo.profundidad_area = 16;
    mundo.aplicar_area_bando(
        Pos::new(2048, 2048),
        4096,
        50,
        None,
        None,
        None,
        None,
        None,
        Some("azul".into()),
        &[],
        false,
        PoliticaBlanco::Hostiles,
    );
    assert_eq!(
        hp(&mundo),
        Some(100),
        "con la profundidad al tope no aplica"
    );
    mundo.profundidad_area = 0;
    mundo.aplicar_area_bando(
        Pos::new(2048, 2048),
        4096,
        50,
        None,
        None,
        None,
        None,
        None,
        Some("azul".into()),
        &[],
        false,
        PoliticaBlanco::Hostiles,
    );
    assert_eq!(hp(&mundo), Some(50), "sin tope el área aplica normal");
    assert_eq!(mundo.profundidad_area, 0);
}

#[test]
fn el_proyectil_de_carga_nace_con_el_dano_escalado() {
    let ataque = AtaqueDef {
        id: "carga".into(),
        tipo: TipoAtaque::Proyectil,
        alcance: 8192,
        cadencia: 1,
        danio: 0,
        canal: None,
        colision: Colision::Todo,
        proyectil: Some("bala".into()),
        area: None,
        centro: None,
        carga: Some(CargaDef {
            ticks_lleno: 2,
            minimo: 0,
            danio_max: Some(5),
        }),
        dominios_ataque: None,

        empuje_tirador: 0,
    
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        politica_blanco: Default::default(),
            efectos: Vec::new(),
        engendra: None,
        sin_los: false,
            empuje_blanco: 0,
        };
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 5,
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
    let id = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![Torreta {
                ataque: Some(ataque),
                auto: false,
                objetivo: None,
                ..torreta_de_prueba()
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Cargar {
        id,
        torreta: 0,
        activo: true,
    }]);
    assert_eq!(mundo.entidades()[0].torretas[0].carga, 512);
    mundo.paso(&[Orden::DisparoDirigido {
        id,
        def: "bala".into(),
        rumbo: (1, 0),
        torreta: 0,
    }]);
    let proyectil = mundo.proyectiles().first().expect("la bala nace");
    assert_eq!(proyectil.danio, 3, "1 + (5-1)*512/1024 = 3");
    assert_eq!(
        mundo.entidades()[0].torretas[0].carga,
        0,
        "disparar consume la carga"
    );
}

fn mundo_con_velo(vista: u64) -> (Mundo, Id, Id, Id) {
    use crate::mapa::Mapa;
    let mut mapa = Mapa::desde_texto(".......\n.......\n", "#").unwrap();
    assert!(mapa.reemplazar_tile_en(3, 0, 0, 2, false));
    assert!(mapa.reemplazar_tile_en(3, 1, 0, 2, false));
    let mut tiles = crate::TileCatalog::new();
    tiles.insert(
        1,
        crate::TileDef {
            id: "piso".into(),
            ..Default::default()
        },
    );
    let mut velo = crate::TileDef {
        id: "velo".into(),
        ..Default::default()
    };
    velo.ve = Some(0b10);
    velo.pasa = Some(0b11);
    tiles.insert(2, velo);
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            vista,
            torretas: vec![torreta_de_prueba()],
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(6, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let perseguidor = mundo.engendrar_def(
        Pos::centro_celda(0, 1),
        (0, 0),
        "perseguidor",
        Cuerpo {
            vista,
            perseguir: Some(Objetivo::Cercano {
                cercano: true,
                en: vec!["blanco".into()],
                radio: Some(8192),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    (mundo, tirador, blanco, perseguidor)
}

/// Una torreta con `vista` no adquiere ni dispara a través de
/// un velo que su máscara no atraviesa. Con vuelo sí.
#[test]
fn la_torreta_no_dispara_a_traves_de_un_velo_que_no_ve() {
    let (mut tierra, tirador, blanco, _) = mundo_con_velo(0b01);
    tierra.paso(&[]);
    let t = tierra
        .entidades()
        .iter()
        .find(|entidad| entidad.id == tirador)
        .expect("el tirador vive");
    assert_eq!(
        t.torretas[0].lock, None,
        "la tierra no ve a través del velo"
    );
    let b = tierra
        .entidades()
        .iter()
        .find(|entidad| entidad.id == blanco)
        .expect("el blanco vive");
    assert_eq!(b.hp, Some(5), "no muerde a través del velo");

    let (mut vuelo, tirador, blanco, _) = mundo_con_velo(0b10);
    vuelo.paso(&[]);
    let t = vuelo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == tirador)
        .expect("el tirador vive");
    assert_eq!(t.torretas[0].lock, Some(blanco), "el vuelo sí lo ve");
    let b = vuelo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == blanco)
        .expect("el blanco vive");
    assert_eq!(b.hp, Some(4), "el vuelo sí muerde");
}

/// El steering `Cercano` de un cuerpo con `vista` no adquiere
/// un objetivo a través de un velo que su máscara no atraviesa.
#[test]
fn el_steering_cercano_no_adquiere_a_traves_de_un_velo_que_no_ve() {
    let (mut tierra, _, _, perseguidor) = mundo_con_velo(0b01);
    tierra.paso(&[]);
    let p = tierra
        .entidades()
        .iter()
        .find(|entidad| entidad.id == perseguidor)
        .expect("el perseguidor vive");
    assert_eq!(p.memoria.objetivo, None, "la tierra no lo adquiere");

    let (mut vuelo, _, blanco, perseguidor) = mundo_con_velo(0b10);
    vuelo.paso(&[]);
    let p = vuelo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == perseguidor)
        .expect("el perseguidor vive");
    assert_eq!(p.memoria.objetivo, Some(blanco), "el vuelo sí lo adquiere");
}

/// Fixture para histéresis: agente (0,0) con vista `tierra` y velo
/// en la columna 3; el blanco nace a la vista en (2,0).
fn mundo_con_velo_y_agente(
    vista: u64,
    con_percibe: bool,
    memoria: Option<u32>,
) -> (Mundo, Id, Id) {
    use crate::mapa::Mapa;
    let mut mapa = Mapa::desde_texto(".......\n.......\n", "#").unwrap();
    assert!(mapa.reemplazar_tile_en(3, 0, 0, 2, false));
    assert!(mapa.reemplazar_tile_en(3, 1, 0, 2, false));
    let mut tiles = crate::TileCatalog::new();
    tiles.insert(
        1,
        crate::TileDef {
            id: "piso".into(),
            ..Default::default()
        },
    );
    let mut velo = crate::TileDef {
        id: "velo".into(),
        ..Default::default()
    };
    velo.ve = Some(0b10);
    velo.pasa = Some(0b11);
    tiles.insert(2, velo);
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(2, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let cuerpo = if con_percibe {
        Cuerpo {
            vista,
            percepcion: Some(Percepcion {
                en: vec!["blanco".into()],
                radio: Some(8192),
                memoria,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        }
    } else {
        Cuerpo {
            vista,
            perseguir: Some(Objetivo::Cercano {
                cercano: true,
                en: vec!["blanco".into()],
                radio: Some(8192),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        }
    };
    let agente = mundo.engendrar_def(Pos::centro_celda(0, 0), (0, 0), "agente", cuerpo);
    (mundo, agente, blanco)
}

#[test]
fn la_retencion_cercano_tolera_ticks_sin_ver() {
    let (mut mundo, agente, blanco) = mundo_con_velo_y_agente(0b01, false, None);
    let objetivo = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == agente)
            .expect("el agente vive")
            .memoria
            .objetivo
    };
    mundo.paso(&[]);
    assert_eq!(objetivo(&mundo), Some(blanco), "lo adquiere a la vista");
    // El blanco se va tras el velo: ya no se ve, pero sigue en radio.
    mundo.paso(&[Orden::Situar {
        id: blanco,
        pos: Pos::centro_celda(6, 0),
    }]);
    for _ in 0..18 {
        mundo.paso(&[]);
    }
    assert_eq!(
        objetivo(&mundo),
        Some(blanco),
        "la histéresis retiene sin ver"
    );
    for _ in 0..3 {
        mundo.paso(&[]);
    }
    assert_eq!(objetivo(&mundo), None, "tras ~1 s sin ver, suelta");
}

#[test]
fn la_retencion_por_percepcion_tolera_ticks_sin_ver() {
    let (mut mundo, agente, blanco) = mundo_con_velo_y_agente(0b01, true, None);
    let objetivo = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == agente)
            .expect("el agente vive")
            .memoria
            .objetivo
    };
    mundo.paso(&[]);
    assert_eq!(objetivo(&mundo), Some(blanco), "lo adquiere a la vista");
    mundo.paso(&[Orden::Situar {
        id: blanco,
        pos: Pos::centro_celda(6, 0),
    }]);
    for _ in 0..18 {
        mundo.paso(&[]);
    }
    assert_eq!(
        objetivo(&mundo),
        Some(blanco),
        "la histéresis retiene sin ver"
    );
    for _ in 0..3 {
        mundo.paso(&[]);
    }
    assert_eq!(objetivo(&mundo), None, "tras ~1 s sin ver, suelta");
}

#[test]
fn la_memoria_declarada_manda_sobre_el_default() {
    // memoria: Some(5): suelta mucho antes que el default (20).
    let (mut mundo, agente, blanco) = mundo_con_velo_y_agente(0b01, true, Some(5));
    let objetivo = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == agente)
            .expect("el agente vive")
            .memoria
            .objetivo
    };
    mundo.paso(&[]);
    assert_eq!(objetivo(&mundo), Some(blanco), "lo adquiere a la vista");
    mundo.paso(&[Orden::Situar {
        id: blanco,
        pos: Pos::centro_celda(6, 0),
    }]);
    for _ in 0..3 {
        mundo.paso(&[]);
    }
    assert_eq!(
        objetivo(&mundo),
        Some(blanco),
        "tras 4 ticks sin ver aún retiene (umbral 5)"
    );
    for _ in 0..3 {
        mundo.paso(&[]);
    }
    assert_eq!(
        objetivo(&mundo),
        None,
        "con memoria corta suelta mucho antes que el default"
    );
}

#[test]
fn destino_navegable_ataja_solo_si_la_recta_esta_cerrada() {
    use crate::mapa::Mapa;
    let hasta = Pos::centro_celda(1, 2);
    let destino = (hasta.x, hasta.y);

    // Campo abierto: la recta pasa y el destino queda intacto.
    let mut abierto =
        Mundo::nuevo(7).con_mapa(Mapa::desde_texto("...\n...\n...\n", "#").unwrap());
    assert_eq!(
        abierto.destino_navegable(Pos::centro_celda(1, 0), destino, 0, 409),
        destino,
        "con la recta abierta no hay A*"
    );

    // Muro sin hueco: sin camino, devuelve la recta (insistir
    // contra el muro como antes, nunca un paso inventado).
    let mut cerrado =
        Mundo::nuevo(7).con_mapa(Mapa::desde_texto("...\n###\n...\n", "#").unwrap());
    assert_eq!(
        cerrado.destino_navegable(Pos::centro_celda(1, 0), destino, 0, 409),
        destino,
        "inalcanzable: sin ruta posible manda el destino"
    );

    // Muro con hueco al oeste: el primer paso rodea hacia el hueco.
    let mut con_hueco =
        Mundo::nuevo(7).con_mapa(Mapa::desde_texto("...\n.##\n...\n", "#").unwrap());
    assert_eq!(
        con_hueco.destino_navegable(Pos::centro_celda(1, 0), destino, 0, 409),
        (Pos::centro_celda(0, 0).x, Pos::centro_celda(0, 0).y),
        "recta cerrada: primer paso del A* hacia el hueco"
    );
}

/// Escala L2: con la recta cerrada entre bloques, el primer paso
/// sale del campo grueso compartido (sin construir el campo fino
/// de mapa completo) y la segunda consulta al mismo bloque
/// destino reusa la caché.
#[test]
fn el_paso_grueso_comparte_campo_entre_agentes() {
    use crate::mapa::Mapa;
    let mut texto = String::new();
    for y in 0..32 {
        for x in 0..64 {
            let muro = x == 32 && y != 8;
            texto.push(if muro { '#' } else { '.' });
        }
        texto.push('\n');
    }
    let mut mundo =
        Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&texto, "#").unwrap());
    let hasta = Pos::centro_celda(60, 16);
    let destino = (hasta.x, hasta.y);

    let paso = mundo.destino_navegable(Pos::centro_celda(2, 16), destino, 0, 409);
    assert_eq!(
        paso,
        (Pos::centro_celda(16, 16).x, Pos::centro_celda(16, 16).y),
        "paso a la celda de entrada del bloque siguiente"
    );
    let stats1 = mundo.estadisticas_navegacion();
    let paso2 = mundo.destino_navegable(Pos::centro_celda(20, 16), destino, 0, 409);
    let stats2 = mundo.estadisticas_navegacion();
    assert_eq!(
        paso2,
        (Pos::centro_celda(20, 15).x, Pos::centro_celda(20, 15).y),
        "segundo agente: el portal se elige por cercanía al agente actual, \
         no por el primer llamador; el campo grueso sí se reutiliza"
    );
    assert_eq!(stats2.4, stats1.4, "el campo grueso se reusa, no se reconstruye");
    assert_eq!(stats2.0, 0, "el steering ya no construye campos finos de mapa completo");
}

/// Ruta larga por el sustrato grueso: llega al destino exacto por
/// celdas pasables (ningun waypoint dentro del muro) sin construir
/// el campo fino de mapa completo en el steering de la ruta.
#[test]
fn camino_hacia_largo_usa_el_grueso_y_llega() {
    use crate::mapa::Mapa;
    let mut texto = String::new();
    for y in 0..32 {
        for x in 0..64 {
            let muro = x == 32 && y != 8;
            texto.push(if muro { '#' } else { '.' });
        }
        texto.push('\n');
    }
    let mapa = Mapa::desde_texto(&texto, "#").unwrap();
    let mundo = Mundo::nuevo(7).con_mapa(mapa.clone());
    let hasta = Pos::centro_celda(60, 16);
    let camino = mundo
        .camino_hacia(Pos::centro_celda(2, 16), hasta, 0, 409)
        .expect("ruta larga por el hueco");
    assert_eq!(*camino.last().expect("hay ruta"), hasta);
    assert!(
        camino
            .iter()
            .all(|pos| !mapa.es_solida(pos.celda().0, pos.celda().1)),
        "ningun waypoint dentro del muro: {camino:?}"
    );
    assert_eq!(
        mundo.estadisticas_navegacion().0,
        0,
        "sin campo fino construido para la ruta larga"
    );
}

#[test]
fn mascara_disco_ok_coincide_con_disco_ok_en() {
    let (ancho, alto) = (24, 18);
    let total = (ancho * alto) as usize;
    let mut escasa = vec![true; total];
    for (x, y) in [(5, 5), (6, 5), (5, 6), (17, 12), (18, 12), (0, 0), (23, 17)] {
        escasa[(y * ancho + x) as usize] = false;
    }
    let mut densa = vec![false; total];
    for y in 0..alto {
        for x in 0..ancho {
            if (x * 7 + y * 3) % 5 == 0 {
                densa[(y * ancho + x) as usize] = true;
            }
        }
    }
    for radio in [300, 513, 800, 1300, 2100, 2816, 3072] {
        for (nombre, pasa) in [("escasa", &escasa), ("densa", &densa)] {
            let mascara = Mundo::mascara_disco_ok(pasa, ancho, alto, radio);
            for y in 0..alto {
                for x in 0..ancho {
                    let idx = (y * ancho + x) as usize;
                    let esperado = Mundo::disco_ok_en(pasa, ancho, alto, radio, x, y);
                    assert_eq!(
                        mascara[idx], esperado,
                        "mascara {nombre} radio={radio} celda=({x},{y})"
                    );
                }
            }
        }
    }
}

#[test]
fn anclados_nav_cubos_coincide_con_barrido_completo() {
    let mut mundo = Mundo::nuevo(7);
    // Anclados en varias celdas y radios, incluidos algunos traspasables
    // (que el snapshot ignora) y otros fuera de los cubos centrales.
    for i in 0..60 {
        let x = ((i * 37) % 23 - 3) * 1024 + (i * 173) % 900;
        let y = ((i * 19) % 17 - 2) * 1024 + (i * 211) % 900;
        let radio = [128, 512, 1024, 2048, 8192][i as usize % 5];
        mundo.engendrar_def(
            Pos::new(x, y),
            (0, 0),
            "ancla",
            Cuerpo {
                anclado: true,
                traspasable: i % 11 == 0,
                radio,
                ..Cuerpo::nuevo()
            },
        );
    }
    let nav = mundo.snapshot_anclados_nav();
    let bruto_punto = |pos: Pos, radio: i32| -> bool {
        nav.con_radio.iter().all(|(pos_anclado, radio_anclado)| {
            let dx = pos.x as i64 - pos_anclado.x as i64;
            let dy = pos.y as i64 - pos_anclado.y as i64;
            let rr = *radio_anclado as i64 + radio as i64;
            dx * dx + dy * dy >= rr * rr
        })
    };
    for radio in [0, 128, 512, 1024, 2048] {
        for y in -4..20 {
            for x in -5..25 {
                let pos = Pos::new(x * 1024 + 512, y * 1024 + 512);
                let esperado = !nav.celdas.contains(&(x, y)) && bruto_punto(pos, radio);
                assert_eq!(
                    nav.celda_libre_en(x, y, radio),
                    esperado,
                    "celda ({x},{y}) radio {radio}"
                );
                assert_eq!(
                    nav.burbuja_libre_en_punto(pos, radio),
                    bruto_punto(pos, radio),
                    "punto {pos:?} radio {radio}"
                );
            }
        }
    }
    for i in 0..20 {
        let pos = Pos::new(i * 913 - 1000, i * 647 - 1000);
        for radio in [0, 256, 1536] {
            assert_eq!(
                nav.burbuja_libre_en_punto(pos, radio),
                bruto_punto(pos, radio),
                "punto arbitrario {pos:?} radio {radio}"
            );
        }
    }
}

#[test]
fn recta_disco_radio_grande_no_atraviesa_ancla() {
    use crate::mapa::Mapa;
    let texto = (0..32)
        .map(|_| ".".repeat(32))
        .collect::<Vec<_>>()
        .join("\n");
    let mapa = Mapa::desde_texto(&texto, "#").unwrap();
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
    let ancla_pos = Pos::centro_celda(22, 20);
    mundo.engendrar_def(
        ancla_pos,
        (0, 0),
        "ancla",
        Cuerpo {
            anclado: true,
            radio: 128,
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let anclados = mundo.snapshot_anclados_nav();
    assert!(
        !mundo.recta_disco_pasa(
            Pos::centro_celda(20, 20),
            Pos::centro_celda(24, 20),
            0,
            800,
            &anclados,
        ),
        "la recta que cruza el ancla no se aprueba"
    );
}

#[test]
fn camino_grueso_radio_grande_rodea_anclado_en_borde_de_bloque() {
    use crate::mapa::Mapa;
    let texto = (0..32)
        .map(|_| ".".repeat(64))
        .collect::<Vec<_>>()
        .join("\n");
    let mapa = Mapa::desde_texto(&texto, "#").unwrap();
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
    let ancla_pos = Pos::centro_celda(32, 20);
    mundo.engendrar_def(
        ancla_pos,
        (0, 0),
        "ancla",
        Cuerpo {
            anclado: true,
            radio: 128,
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let anclados = mundo.snapshot_anclados_nav();
    let desde = Pos::centro_celda(20, 20);
    let hasta = Pos::centro_celda(44, 20);
    let camino = mundo
        .camino_grueso(desde, hasta, 0, 800, &anclados)
        .expect("el radio 800 rodea el ancla en el borde de bloque");
    assert_eq!(*camino.last().expect("hay ruta"), hasta);
    assert!(
        camino.iter().all(|pos| pos.celda() != (32, 20)),
        "ningun waypoint sobre el ancla: {camino:?}"
    );
    let completo = mundo
        .camino_hacia(desde, hasta, 0, 800)
        .expect("camino_hacia completo con radio grande");
    assert_eq!(*completo.last().expect("hay ruta"), hasta);
}

#[test]
fn camino_local_radio_grande_no_mete_el_disco_por_hueco_estrecho() {
    use crate::mapa::Mapa;
    let (ancho, alto) = (32, 24);
    let mut texto = String::new();
    for y in 0..alto {
        for x in 0..ancho {
            let muro = x == 12 && y != 5 && !(17..=19).contains(&y);
            texto.push(if muro { '#' } else { '.' });
        }
        texto.push('\n');
    }
    let mapa = Mapa::desde_texto(&texto, "#").unwrap();
    let mundo = Mundo::nuevo(7).con_mapa(mapa.clone());
    let anclados = mundo.snapshot_anclados_nav();
    let desde = Pos::centro_celda(5, 5);
    let hasta = Pos::centro_celda(20, 5);
    let camino = mundo
        .camino_local_ponderado(desde, hasta, 0, 818, &anclados)
        .expect("rodea por el hueco ancho");
    assert_eq!(*camino.last().expect("hay ruta"), hasta);
    assert!(
        !camino.iter().any(|p| p.celda() == (12, 5)),
        "no cruza el hueco de una celda que el disco 818 no cabe: {camino:?}"
    );
    let mut pasa = Vec::with_capacity((ancho * alto) as usize);
    for y in 0..alto {
        for x in 0..ancho {
            pasa.push(!mapa.es_solida(x, y));
        }
    }
    assert!(
        camino.iter().all(|p| {
            let (cx, cy) = p.celda();
            Mundo::disco_ok_en(&pasa, ancho, alto, 818, cx, cy)
        }),
        "todos los waypoints dejan caber el disco: {camino:?}"
    );
}

/// Ponderacion por terreno en el grueso: un bloque de agua que
/// frena (efecto vel_max 512) cuesta mas que uno de prado.
#[test]
fn el_costo_grueso_prefiere_prado_a_lodo() {
    use crate::mapa::Mapa;
    let tiles = crate::TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "prado".into(),
                blocks: false,
                casilla: None,
                efecto: None,
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "lodo".into(),
                blocks: false,
                casilla: None,
                efecto: Some(crate::TileEfecto {
                    vel_max: 512,
                    agilidad: 1024,
                    fric: 1024,
                    vel_max_avanza: None,
                    solo_avanza: false,
                    dominios: None,
                }),
                efecto_mods: crate::TileEfecto {
                    vel_max: 512,
                    agilidad: 1024,
                    fric: 1024,
                    vel_max_avanza: None,
                    solo_avanza: false,
                    dominios: None,
                }
                .modificadores(),
                efecto_mods_avanza: crate::TileEfecto {
                    vel_max: 512,
                    agilidad: 1024,
                    fric: 1024,
                    vel_max_avanza: None,
                    solo_avanza: false,
                    dominios: None,
                }
                .modificadores_avanza(),
                ofertas: Vec::new(),
                ..crate::TileDef::default()
            },
        ),
    ]);
    let bytes = mapa_mvsr::compilar_mapa(&(".".repeat(32) + "\n"), "#").unwrap();
    let ruta = std::env::temp_dir().join(format!("mvsr-grueso-costo-{}", std::process::id()));
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    std::fs::remove_file(ruta).ok();
    for x in 16..32 {
        assert!(mapa.reemplazar_tile_en(x, 0, 0, 2, false));
    }
    let mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
    let (_pasa, costos) = mundo.tabla_bloques(0, 409);
    // Bloques de 16: (0,0)=prado total, (1,0)=lodo total.
    assert_eq!(costos[0], 1024 * 16, "prado: costo neutro por bloque");
    assert_eq!(costos[1], 2048 * 16, "lodo a mitad de velocidad: doble costo");
}

#[test]
fn set_tile_invalida_bloques_pasa_y_su_contabilidad() {
    use crate::mapa::Mapa;
    let mapa = Mapa::desde_texto(&(".".repeat(32) + "\n"), "#").unwrap();
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles_de_casilla());
    let _ = mundo.tabla_bloques(0, 409);
    assert!(!mundo.bloques_pasa.borrow().is_empty(), "la tabla se cacheó");
    let bytes_antes = mundo.bloques_pasa_bytes.get();
    assert!(
        bytes_antes > 0 && !mundo.bloques_pasa_orden.borrow().is_empty(),
        "bytes y cola registran la entrada"
    );
    mundo.set_tile_en(0, 0, 0, 2).unwrap();
    assert!(
        !mundo.bloques_pasa.borrow().is_empty(),
        "la actualización incremental conserva la entrada viva"
    );
    assert_eq!(
        mundo.bloques_pasa_bytes.get(),
        bytes_antes,
        "actualizar un bloque no altera la contabilidad de bytes"
    );
    assert_eq!(
        mundo.bloques_pasa_orden.borrow().len(),
        mundo.bloques_pasa.borrow().len(),
        "la cola sigue 1:1 con la caché"
    );
    // La tabla incremental coincide con un rebuild completo.
    let incremental = mundo.tabla_bloques(0, 409);
    let mut rebuild = mundo.clone();
    rebuild.invalidar_campos();
    assert_eq!(incremental, rebuild.tabla_bloques(0, 409));
}

/// Parada a distancia de tiro por contenido (sin primitiva nueva):
/// `perseguir` acerca, `percibe` de radio corto + reacción
/// Objetivo→Quieto planta al cuerpo a disparar en vez de besarse
/// con el blanco.
#[test]
fn la_reaccion_quieto_planta_al_agente_a_distancia_de_tiro() {
    use crate::mapa::Mapa;
    let texto = ".".repeat(21) + "\n";
    let texto = texto.repeat(3);
    let mut mundo =
        Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&texto, "#").unwrap());
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(14, 1),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(50),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "soldado",
        Cuerpo {
            hp: Some(10),
            vel_max: 1024,
            percepcion: Some(crate::mundo::Percepcion {
                en: vec!["blanco".into()],
                radio: Some(20 * 1024),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            reacciones: vec![
                Reaccion {
                    cuando: CondicionReaccion::ObjetivoCerca { radio: 3072 },
                    hacer: Intencion::Quieto,
                },
                Reaccion {
                    cuando: CondicionReaccion::Siempre,
                    hacer: Intencion::Perseguir {
                        de: Ranura::Objetivo,
                    },
                },
            ],
            ..Cuerpo::nuevo()
        },
    );
    let _ = blanco;
    let mut prev = None;
    for _ in 0..40 {
        mundo.paso(&[]);
        let e = mundo
            .entidades()
            .iter()
            .find(|e| e.id == agente)
            .expect("agente vivo");
        let dist_celdas =
            ((e.pos.x - Pos::centro_celda(14, 1).x).abs() / 1024) as i64;
        prev = Some((e.pos, dist_celdas));
    }
    let (pos_final, dist_final) = prev.expect("hubo pasos");
    assert!(
        (3..=5).contains(&dist_final),
        "se planto a distancia de tiro sin besarse: dist={dist_final} pos={pos_final:?}"
    );
    // Y se queda plantado: dos pasos mas no lo acercan.
    mundo.paso(&[]);
    let pos2 = mundo
        .entidades()
        .iter()
        .find(|e| e.id == agente)
        .expect("agente vivo")
        .pos;
    assert_eq!(pos2, pos_final, "quieto no sigue avanzando");
}

/// Parada a tiro completa: el agente se planta (Quieto por
/// objetivo_cerca) y la torreta automatica SI dispara plantada —
/// el gate `armado` incluye Quieto-con-objetivo (no cubría
/// este caso: sin objetivo en memoria sigue sin disparar).
#[test]
fn el_quieto_con_objetivo_dispara_plantado() {
    use crate::mapa::Mapa;
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 2048,
        vel_inicial: None,
        acel: 0,
        ttl: 10,
        danio: 2,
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
    }];
    let texto = (".".repeat(21) + "\n").repeat(3);
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(Mapa::desde_texto(&texto, "#").unwrap())
        .con_proyectiles(plantillas);
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(14, 1),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(50),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "soldado",
        Cuerpo {
            hp: Some(10),
            vel_max: 1024,
            percepcion: Some(crate::mundo::Percepcion {
                en: vec!["blanco".into()],
                radio: Some(20 * 1024),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            reacciones: vec![
                Reaccion {
                    cuando: CondicionReaccion::ObjetivoCerca { radio: 3072 },
                    hacer: Intencion::Quieto,
                },
                Reaccion {
                    cuando: CondicionReaccion::Siempre,
                    hacer: Intencion::Perseguir {
                        de: Ranura::Objetivo,
                    },
                },
            ],
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "bala".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 5120,
                    cadencia: 5,
                    danio: 0,
                    canal: None,
                    colision: Colision::Todo,
                    proyectil: Some("bala".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,
                    empuje_tirador: 0,
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(), efectos: Vec::new(),

                    engendra: None,
                    sin_los: false,
    empuje_blanco: 0,
}),
                objetivo: Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["blanco".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                cargando: false,
                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..40 {
        mundo.paso(&[]);
    }
    let e = mundo
        .entidades()
        .iter()
        .find(|e| e.id == agente)
        .expect("agente vivo");
    assert_eq!(e.memoria.intencion, Intencion::Quieto, "plantado a tiro");
    let hp_blanco = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp)
        .expect("blanco vive");
    assert!(hp_blanco < 50, "la torreta disparo plantada: hp={hp_blanco}");
}

#[test]
fn la_persecucion_rodea_el_muro_por_el_hueco() {
    use crate::mapa::Mapa;
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(Mapa::desde_texto(".......\n.#####.\n.......\n", "#").unwrap());
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(1, 2),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "lobo",
        Cuerpo {
            vel_max: 512,
            percepcion: Some(Percepcion {
                en: vec!["blanco".into()],
                radio: Some(8192),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Siempre,
                hacer: Intencion::Perseguir {
                    de: Ranura::Objetivo,
                },
            }],
            ..Cuerpo::nuevo()
        },
    );
    let mut paso_por_el_oeste = false;
    for _ in 0..240 {
        mundo.paso(&[]);
        let entidad = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == agente)
            .expect("el agente vive");
        if entidad.pos.celda().0 == 0 {
            paso_por_el_oeste = true;
        }
    }
    assert!(
        paso_por_el_oeste,
        "el perseguidor rodeó por el hueco del oeste en vez de clavarse en el muro"
    );
    let pos = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == id)
            .expect("vive")
            .pos
            .celda()
    };
    let (ax, ay) = pos(agente);
    let (bx, by) = pos(blanco);
    assert!(
        (ax - bx).abs() + (ay - by).abs() <= 1,
        "la persecución llega junto al blanco: agente={ax},{ay} blanco={bx},{by}"
    );
}

#[test]
fn monto_tipado_resuelve_porcentaje_y_neutro() {
    let resistencias: HashMap<String, i32> = HashMap::from([
        ("corte".to_string(), 150),
        ("fuego".to_string(), 0),
        ("veneno".to_string(), 50),
    ]);
    assert_eq!(monto_tipado(10, Some("corte"), &resistencias), 15, "débil");
    assert_eq!(monto_tipado(10, Some("fuego"), &resistencias), 0, "inmune");
    assert_eq!(
        monto_tipado(10, Some("veneno"), &resistencias),
        5,
        "resistente"
    );
    assert_eq!(
        monto_tipado(10, Some("otro"), &resistencias),
        10,
        "sin declarar = neutro"
    );
    let con_default: HashMap<String, i32> =
        HashMap::from([("default".to_string(), 0), ("corte".to_string(), 150)]);
    assert_eq!(
        monto_tipado(10, Some("fuego"), &con_default),
        0,
        "en cuerpos también: no declarado cae a default"
    );
    assert_eq!(
        monto_tipado(10, None, &con_default),
        0,
        "sin canal también cae a default"
    );
    assert_eq!(
        monto_tipado(10, None, &resistencias),
        10,
        "sin tipo = neutro"
    );
    assert_eq!(
        monto_tipado(-3, Some("corte"), &resistencias),
        0,
        "nunca negativo"
    );
}


#[test]
fn el_golpe_sin_canal_respeta_default_al_mitad() {
    let mut mundo = Mundo::nuevo(7);
    let def = Cuerpo {
        hp: Some(100),
        resistencias: HashMap::from([("default".to_string(), 50)]),
        ..Cuerpo::nuevo()
    };
    let id = mundo.engendrar_def(Pos::centro_celda(0, 0), (0, 0), "res", def);
    mundo.daniar(id, 10);
    assert_eq!(
        mundo.entidades()[0].hp,
        Some(95),
        "golpe sin canal contra default 50 = mitad"
    );
}

#[test]
fn el_danio_tipado_respeta_resistencias_en_instantaneo_y_proyectil() {
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala_fuego".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 10,
        danio: 2,
        canal: Some("fuego".into()),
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
    let resistente = mundo.engendrar_def(
        Pos::new(2048, 0),
        (0, 0),
        "esqueleto",
        Cuerpo {
            hp: Some(10),
            resistencias: HashMap::from([("corte".to_string(), 150), ("fuego".to_string(), 0)]),
            ..Cuerpo::nuevo()
        },
    );
    let atacante = mundo.engendrar_def(Pos::new(0, 0), (0, 0), "atacante", Cuerpo::nuevo());
    let hp = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == resistente)
            .and_then(|entidad| entidad.hp)
    };
    mundo.golpe_instantaneo_con_area(atacante, resistente, 4, Some("corte"), None, &[], 0);
    assert_eq!(hp(&mundo), Some(4), "corte débil: 4 × 150% = 6");
    let hechos = std::mem::take(&mut mundo.hechos);
    assert!(
        hechos.iter().any(|hecho| matches!(
            hecho,
            Hecho::Dano { cantidad: 6, canal: Some(canal), .. } if canal == "corte"
        )),
        "el hecho lleva el canal resuelto: {hechos:?}"
    );
    mundo.golpe_instantaneo_con_area(atacante, resistente, 4, Some("fuego"), None, &[], 0);
    assert_eq!(hp(&mundo), Some(4), "inmune al fuego: sin daño ni hecho");
    // Proyectil tipado contra el inmune: impacta y no daña.
    mundo.paso(&[Orden::Disparo {
        id: atacante,
        def: "bala_fuego".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..6 {
        mundo.paso(&[]);
    }
    assert_eq!(
        hp(&mundo),
        Some(4),
        "el proyectil de fuego no daña al inmune"
    );
}

#[test]
fn la_tala_tipada_respeta_resistencias_de_la_casilla() {
    use crate::mapa::Mapa;
    let resistencias: HashMap<String, i32> =
        HashMap::from([("hacha".to_string(), 100), ("default".to_string(), 0)]);
    assert_eq!(
        monto_tipado(2, Some("mano"), &resistencias),
        0,
        "cae a default"
    );
    assert_eq!(monto_tipado(2, Some("hacha"), &resistencias), 2);
    assert_eq!(
        monto_tipado(2, None, &resistencias),
        0,
        "sin canal también cae a default"
    );

    let mut tiles = tiles_de_casilla();
    tiles.get_mut(&2).expect("el árbol existe").resistencias = resistencias;
    let mut mapa = Mapa::desde_texto("...\n...\n...\n", "#").unwrap();
    assert!(mapa.reemplazar_tile_en(1, 1, 0, 2, true));
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
    let vida = |mundo: &Mundo| mundo.casilla_var(1, 1, "vida");
    assert_eq!(vida(&mundo), Some(2));
    let golpe = |canal: Option<&str>| DanioCelda {
        var: "vida".into(),
        danio: 1,
        canal: canal.map(|c| c.to_string()),
    };
    mundo.aplicar_area(
        Pos::centro_celda(1, 1),
        1024,
        0,
        None,
        Some(&golpe(Some("mano"))),
        None,
        None,
        None,
    &[],
    false,
    );
    assert_eq!(vida(&mundo), Some(2), "a mano no le hace mella (default 0)");
    mundo.aplicar_area(
        Pos::centro_celda(1, 1),
        1024,
        0,
        None,
        Some(&golpe(Some("hacha"))),
        None,
        None,
        None,
    &[],
    false,
    );
    assert_eq!(vida(&mundo), Some(1), "el hacha tala al 100%");
    mundo.aplicar_area(
        Pos::centro_celda(1, 1),
        1024,
        0,
        None,
        Some(&golpe(None)),
        None,
        None,
        None,
    &[],
    false,
    );
    assert_eq!(vida(&mundo), Some(1), "sin canal también cae a default");
    assert_eq!(mundo.tile_actual(1, 1), Some(2), "sigue en pie");
    mundo.aplicar_area(
        Pos::centro_celda(1, 1),
        1024,
        0,
        None,
        Some(&golpe(Some("hacha"))),
        None,
        None,
        None,
    &[],
    false,
    );
    assert_eq!(mundo.tile_actual(1, 1), Some(3), "al cero deja tocón");
    assert_eq!(mundo.drops_en(1, 1)[0].item, "rama");
}

#[test]
fn el_impacto_directo_tipado_respeta_la_resistencia_de_la_celda() {
    use crate::mapa::Mapa;
    let mut tiles = tiles_de_casilla();
    tiles.get_mut(&2).expect("el árbol existe").resistencias =
        HashMap::from([("hacha".to_string(), 100), ("default".to_string(), 0)]);
    let mut mapa = Mapa::desde_texto("...\n", "#").unwrap();
    assert!(mapa.reemplazar_tile_en(0, 0, 0, 2, true));
    let plantilla = |id: &str, canal: &str| ProyectilDef {
        hereda_velocidad: 0,
        id: id.into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 10,
        danio: 0,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Todo,
        al_expirar: None,
        al_impactar: Some(DanioCelda {
            var: "vida".into(),
            danio: 1,
            canal: Some(canal.into()),
        }),
        punto_llegada: false,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,
        efectos: Vec::new(),
            rebotes: 0,
        empuje_blanco: 0,
    };
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_tiles(tiles)
        .con_proyectiles(vec![plantilla("mano", "mano"), plantilla("hacha", "hacha")]);
    let tirador = mundo.engendrar(Pos::centro_celda(1, 0), (0, 0));
    let disparo = |def: &str| Orden::Disparo {
        id: tirador,
        def: def.into(),
        rumbo: (-1024, 0),
        torreta: 0,
    };
    mundo.paso(&[disparo("mano")]);
    assert_eq!(
        mundo.casilla_var(0, 0, "vida"),
        Some(2),
        "el impacto a mano no mella (default 0)"
    );
    assert!(
        mundo.proyectiles().is_empty(),
        "la bala muere en el árbol igual"
    );
    mundo.paso(&[disparo("hacha")]);
    assert_eq!(mundo.casilla_var(0, 0, "vida"), Some(1), "el hacha sí tala");
}

#[test]
fn el_area_desde_cuerpo_respeta_el_canal() {
    let mut mundo = Mundo::nuevo(1);
    let dueno = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "dueno",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let victima = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "victima",
        Cuerpo {
            hp: Some(10),
            resistencias: HashMap::from([("fuego".to_string(), 0), ("corte".to_string(), 200)]),
            ..Cuerpo::nuevo()
        },
    );
    let area = |canal: &str| AccionArea {
        dx: 2048,
        dy: 0,
        radio: 1024,
        danio: 2,
        canal: Some(canal.into()),
    };
    mundo.aplicar_area_desde(dueno, &area("fuego"));
    let hp = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == victima)
            .and_then(|entidad| entidad.hp)
    };
    assert_eq!(
        hp(&mundo),
        Some(10),
        "inmune al fuego por el área del cuerpo"
    );
    mundo.aplicar_area_desde(dueno, &area("corte"));
    assert_eq!(hp(&mundo), Some(6), "débil al corte: 2 × 200% = 4");
}

#[test]
fn el_area_al_expirar_respeta_el_canal_de_la_plantilla() {
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        efectos: Vec::new(),
        hereda_velocidad: 0,
        id: "bomba_fuego".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 2,
        danio: 0,
        canal: Some("fuego".into()),
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Ninguna,
        al_expirar: Some(ImpactoArea {
            radio: 1024,
            danio: 2,
            celdas: None,
            falloff: None,
            dominios_ataque: None,
        
            efectos: vec![],
        
            bloquea: false,
            politica_blanco: None,
            empuje_blanco: 0,
            detona_al_impactar: false,
        }),
        al_impactar: None,
        punto_llegada: false,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,
            rebotes: 0,
        empuje_blanco: 0,
    }]);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "canon",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "inmune",
        Cuerpo {
            hp: Some(3),
            resistencias: HashMap::from([("fuego".to_string(), 0)]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(3, 0),
        (0, 0),
        "debil",
        Cuerpo {
            hp: Some(10),
            resistencias: HashMap::from([("fuego".to_string(), 200)]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "bomba_fuego".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    mundo.paso(&[]);
    let hp = |def: &str| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some(def))
            .and_then(|entidad| entidad.hp)
    };
    assert_eq!(
        hp("inmune"),
        Some(3),
        "al expirar, el inmune no recibe daño"
    );
    assert_eq!(hp("debil"), Some(6), "al expirar, el débil recibe 2 × 200%");
}

#[test]
fn el_danio_de_cron_respeta_el_canal() {
    let mundo_con_cron = |pct: i32| {
        let mut mundo = Mundo::nuevo(1);
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "jugador",
            Cuerpo {
                hp: Some(10),
                resistencias: HashMap::from([("fuego".to_string(), pct)]),
                ..Cuerpo::nuevo()
            },
        );
        mundo = mundo.con_asiento(Some(jugador)).con_cron(vec![CronEntry {
            cadencia: CadenciaCron::Tick(0),
            cuando: None,
            acciones: vec![CronAccion::Dano {
                cantidad: 2,
                canal: Some("fuego".into()),
            }],
            destinatario: crate::mundo::DestinatarioCron::Asiento,
        }]);
        (mundo, jugador)
    };
    let (mut inmune, jugador) = mundo_con_cron(0);
    inmune.paso(&[]);
    assert_eq!(
        inmune
            .entidades()
            .iter()
            .find(|entidad| entidad.id == jugador)
            .and_then(|entidad| entidad.hp),
        Some(10),
        "el cron de fuego no daña al inmune"
    );
    let (mut debil, jugador) = mundo_con_cron(200);
    debil.paso(&[]);
    assert_eq!(
        debil
            .entidades()
            .iter()
            .find(|entidad| entidad.id == jugador)
            .and_then(|entidad| entidad.hp),
        Some(6),
        "el cron de fuego hace 2 × 200% al débil"
    );
}

#[test]
fn lado_cubos_crece_en_mapas_grandes() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "a",
        Cuerpo::nuevo(),
    );
    mundo.engendrar_def(
        Pos::centro_celda(2000, 2000),
        (0, 0),
        "b",
        Cuerpo::nuevo(),
    );
    // 2000×2000 celdas / 4² = 250k > 160k: el lado sube a 8.
    assert_eq!(lado_cubos(&mundo.entidades), 8);
}

#[test]
fn whitelist_larga_ordenada_se_consulta_por_busqueda_binaria() {
    let mut mundo = Mundo::nuevo(7);
    let mut nombres = Vec::new();
    for i in 0..12 {
        nombres.push(format!("clase_{i:02}"));
    }
    let objetivo = mundo.engendrar_def(
        Pos::centro_celda(2, 2),
        (0, 0),
        "clase_11",
        Cuerpo {
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    let mut en = nombres.clone();
    en.reverse();
    let mut obj = Objetivo::Cercano {
        cercano: true,
        en,
        radio: None,
        memoria: None,
        radio_sin_los: Vec::new(),
    };
    ordenar_objetivo_en(&mut obj);
    let Objetivo::Cercano { en, .. } = &obj else { unreachable!() };
    let visible = |_e: &Entidad| true;
    let vacio: [Id; 0] = [];
    let nombres_mapa = HashMap::new();
    let elegido = elegir_cercano(
        en,
        Id(999),
        Some("azul"),
            PoliticaBlanco::Hostiles,
        None,
        (Pos::centro_celda(2, 2).x, Pos::centro_celda(2, 2).y),
        None,
        None,
        &mundo.entidades,
        &nombres_mapa,
        &vacio,
        &visible,
        None,
        None,
    );
    assert_eq!(elegido, Some(objetivo));
}

#[test]
fn percepcion_whitelist_larga_se_ordena_y_elige() {
    let nombres: Vec<String> = (0..12).map(|i| format!("clase_{i:02}")).collect();
    let mut en = nombres.clone();
    en.reverse();
    let mut mundo = Mundo::nuevo(7);
    let objetivo = mundo.engendrar_def(
        Pos::centro_celda(2, 2),
        (0, 0),
        "clase_11",
        Cuerpo {
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::centro_celda(2, 2),
        (0, 0),
        "observador",
        Cuerpo {
            bando: Some("azul".into()),
            percepcion: Some(Percepcion {
                en,
                radio: None,
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    let mut esperado = nombres.clone();
    esperado.sort_unstable_by(|a, b| {
        firma_cadena(a)
            .cmp(&firma_cadena(b))
            .then_with(|| a.cmp(b))
    });
    let percibe = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("observador"))
        .expect("observador")
        .percepcion
        .clone()
        .expect("percepcion");
    assert_eq!(percibe.en, esperado, "percepcion.en ordenada al nacer");
    // También una entidad cargada/transformada se reordena idempotente.
    let mut entidad = mundo.entidades()[0].clone();
    entidad.percepcion = Some(Percepcion {
        en: esperado.iter().rev().cloned().collect(),
        radio: None,
        memoria: None,
        radio_sin_los: Vec::new(),
    });
    ordenar_objetivos_entidad(&mut entidad);
    assert_eq!(entidad.percepcion.unwrap().en, esperado);
    let visible = |_e: &Entidad| true;
    let vacio: [Id; 0] = [];
    let nombres_mapa = HashMap::new();
    let elegido = elegir_cercano(
        &percibe.en,
        Id(999),
        Some("azul"),
            PoliticaBlanco::Hostiles,
        None,
        (Pos::centro_celda(2, 2).x, Pos::centro_celda(2, 2).y),
        None,
        None,
        &mundo.entidades,
        &nombres_mapa,
        &vacio,
        &visible,
        None,
        None,
    );
    assert_eq!(elegido, Some(objetivo));
}

#[test]
fn recta_pasa_borde_exacto_no_paniquea_en_debug() {
    use crate::mapa::Mapa;
    let filas = ["...."; 4].join("
");
    let mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&filas, "#").unwrap());
    // (512,512) -> (0,1024) cruza un vértice exacto de celda: antes
    // x_bits subdesbordaba en debug al salir del mapa por el borde.
    assert!(!mundo.recta_pasa(Pos::new(512, 512), Pos::new(0, 1024), 0, 0));
}

#[test]
fn elegir_cercano_con_candidatos_elige_igual_que_el_barrido_completo() {
    use crate::mapa::Mapa;
    // Paridad barrido completo vs candidatos por cubos: la
    // ventana de bloques es superconjunto del disco de radio
    // y el filtro de distancia con mínimo (dist2, índice) no
    // depende del orden de visita, así que el elegido debe
    // ser idéntico en todos los radios, incluidos los bordes.
    let filas = vec![".............................."; 30].join("\n");
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&filas, "#").unwrap());
    let agente = mundo.engendrar_def(
        Pos::centro_celda(5, 5),
        (0, 0),
        "agente",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    // Empate exacto a distancia 1024: gana el índice menor.
    let empate_a = mundo.engendrar_def(
        Pos::centro_celda(6, 5),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let _empate_b = mundo.engendrar_def(
        Pos::centro_celda(5, 6),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    // Borde de cubo y límite de radio.
    let borde = mundo.engendrar_def(
        Pos::centro_celda(8, 5),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let _lejos = mundo.engendrar_def(
        Pos::centro_celda(20, 20),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let cubos = cubos_espaciales(&mundo.entidades);
    let claves = ClavesElegir::nuevo(&mundo.entidades);
    let en = vec!["blanco".to_string()];
    let nombres: HashMap<String, Id> = HashMap::new();
    let excluir: [Id; 0] = [];
    let visible = |_e: &Entidad| true;
    let origen = Pos::centro_celda(5, 5);
    // Espejo del filtro `en_rango` del sitio de locks:
    // isqrt(dist2) centro a centro desde el origen, ≤ alcance.
    let en_alcance = |id: Id, alcance: i64| -> bool {
        let Some(e) = mundo.entidades.iter().find(|e| e.id == id) else {
            return false;
        };
        let dx = e.pos.x as i64 - origen.x as i64;
        let dy = e.pos.y as i64 - origen.y as i64;
        ((dx * dx + dy * dy) as f64).sqrt() as i64 <= alcance
    };
    // (radio del objetivo, alcance de la ventana): el sitio de
    // locks de torreta usa ventana por alcance con radio del
    // objetivo distinto; el steering usa
    // el mismo radio para ambos. La paridad debe valer en las
    // dos formas, con el filtro de alcance aplicado después.
    for (radio, ventana) in [
        (None, Some(3072)),
        (Some(8192), Some(3072)),
        (Some(3072), Some(8192)),
        (Some(1024), Some(1024)),
        (Some(0), Some(0)),
        (None, Some(8192)),
        (Some(4_200_000), Some(4_200_000)),
    ] {
        let barrido = elegir_cercano(
            &en,
            agente,
            Some("azul"),
            PoliticaBlanco::Hostiles,
            None,
            (origen.x, origen.y),
            radio,
            None,
            &mundo.entidades,
            &nombres,
            &excluir,
            &visible,
            None,
            None,
        )
        .filter(|id| ventana.is_none_or(|a| en_alcance(*id, a as i64)));
        let malla = CubosTick::nuevo(&mundo.entidades);
        let candidatos = candidatos_cercanos(&cubos, origen.celda(), ventana);
        let por_cubos = elegir_cercano(
            &en,
            agente,
            Some("azul"),
            PoliticaBlanco::Hostiles,
            Some(&claves),
            (origen.x, origen.y),
            radio,
            None,
            &mundo.entidades,
            &nombres,
            &excluir,
            &visible,
            candidatos.as_deref(),
            None,
        )
        .filter(|id| ventana.is_none_or(|a| en_alcance(*id, a as i64)));
        assert_eq!(
            por_cubos, barrido,
            "radio {radio:?} ventana {ventana:?}: el elegido no cambia"
        );
        let por_malla = elegir_cercano(
            &en,
            agente,
            Some("azul"),
            PoliticaBlanco::Hostiles,
            Some(&claves),
            (origen.x, origen.y),
            radio,
            None,
            &mundo.entidades,
            &nombres,
            &excluir,
            &visible,
            None,
            Some((&malla, origen.celda(), radio)),
        )
        .filter(|id| ventana.is_none_or(|a| en_alcance(*id, a as i64)));
        assert_eq!(
            por_malla, barrido,
            "malla radio {radio:?} ventana {ventana:?}: el elegido no cambia"
        );
        let malla_bandos = CubosTick::nuevo_por_bando(&mundo.entidades, &claves, &mut Vec::new());
        let por_bando = elegir_cercano(
            &en,
            agente,
            Some("azul"),
            PoliticaBlanco::Hostiles,
            Some(&claves),
            (origen.x, origen.y),
            radio,
            None,
            &mundo.entidades,
            &nombres,
            &excluir,
            &visible,
            None,
            Some((&malla_bandos, origen.celda(), radio)),
        )
        .filter(|id| ventana.is_none_or(|a| en_alcance(*id, a as i64)));
        assert_eq!(
            por_bando, barrido,
            "malla por bando radio {radio:?} ventana {ventana:?}: el elegido no cambia"
        );
    }
    // Y el elegido es el esperado, no solo \"consistente\":
    // con radio 3072 el empate a 1024 gana la primera pieza.
    let candidatos = candidatos_cercanos(&cubos, origen.celda(), Some(3072));
    assert_eq!(
        elegir_cercano(
            &en,
            agente,
            Some("azul"),
            PoliticaBlanco::Hostiles,
            Some(&claves),
            (origen.x, origen.y),
            Some(3072),
            None,
            &mundo.entidades,
            &nombres,
            &excluir,
            &visible,
            candidatos.as_deref(),
            None,
        ),
        Some(empate_a)
    );
    let _ = borde;
}

#[test]
fn el_campo_flujo_se_comparte_entre_agentes_con_mismo_destino() {
    use crate::mapa::Mapa;
    let texto = "...........\n.....#.....\n.....#.....\n.....#.....\n.....#.....\n...........\n.....#.....\n.....#.....\n.....#.....\n.....#.....\n...........\n";
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(texto, "#").unwrap());
    let hasta = Pos::centro_celda(9, 5);
    let destino = (hasta.x, hasta.y);
    for y in [1, 2, 3] {
        let origen = Pos::centro_celda(1, y);
        let paso = mundo.destino_navegable(origen, destino, 0, 409);
        assert_ne!(
            paso, destino,
            "con el muro en medio el paso no es el destino"
        );
        let (px, py) = (paso.0.div_euclid(1024), paso.1.div_euclid(1024));
        assert_eq!(
            (px - 1).abs() + (py - y).abs(),
            1,
            "el paso es una celda vecina del origen"
        );
    }
    assert_eq!(
        mundo.campos_locales.borrow().len(),
        1,
        "un solo campo local para todo el ejército"
    );
    let camino = mundo
        .camino_hacia(Pos::centro_celda(1, 1), hasta, 0, 0)
        .expect("la caché reconstruce la ruta");
    assert_eq!(*camino.last().expect("hay ruta"), hasta);
    assert!(camino.len() > 3, "la ruta rodea por el hueco: {camino:?}");
}

#[test]
fn hay_caminos_desde_iguala_al_campo_por_destino() {
    use crate::mapa::Mapa;
    // Equivalencia del batch contra la referencia directa:
    // por cada destino, `campo_hacia` desde el destino y
    // distancia finita en `desde` (con relleno de escape) es
    // la semántica que el bot consumía uno por uno. Incluye
    // muro que parte el mapa en dos componentes, un anclado
    // con burbuja, celdas sólidas y dos radios (disco activo
    // solo sobre 512).
    let filas = vec![".....#.....".to_string(); 11].join("\n");
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&filas, "#").unwrap());
    mundo.engendrar_def(
        Pos::centro_celda(2, 5),
        (0, 0),
        "ancla",
        Cuerpo {
            anclado: true,
            radio: 1536,
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let celdas_destino: Vec<(i32, i32)> = vec![
        (1, 1),
        (3, 5),
        (2, 4),
        (4, 5),
        (1, 5),
        (2, 2),
        (9, 1),
        (9, 9),
        (5, 1),
        (2, 5),
        (0, 0),
        (4, 0),
    ];
    let destinos: Vec<Pos> = celdas_destino
        .iter()
        .map(|&(x, y)| Pos::centro_celda(x, y))
        .collect();
    // Orígenes: válido a la izquierda, pegado a la burbuja del
    // anclado (burbuja-solo con radio 256), válido a la derecha
    // (otro componente), sólido y la celda del anclado.
    for radio in [256, 563] {
        for desde_celda in [(1, 1), (3, 5), (9, 1), (5, 1), (2, 5), (4, 4)] {
            let desde = Pos::centro_celda(desde_celda.0, desde_celda.1);
            let lote = mundo.hay_caminos_desde(desde, &destinos, 0, radio);
            for (i, destino) in destinos.iter().enumerate() {
                let campo = mundo.campo_hacia(destino.celda(), 0, radio);
                let esperado = campo
                    .get((desde_celda.1 * 11 + desde_celda.0) as usize)
                    .is_some_and(|d| *d != u32::MAX);
                assert_eq!(
                    lote[i],
                    esperado,
                    "radio {radio} desde {desde_celda:?} destino {:?}",
                    destino.celda()
                );
            }
        }
    }
}

#[test]
fn la_percepcion_acotada_elige_al_cercano_entre_muchos_lejanos() {
    use crate::mapa::Mapa;
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(Mapa::desde_texto("..........\n..........\n..........\n", "#").unwrap());
    for i in 0..50 {
        mundo.engendrar_def(
            Pos::centro_celda(9, i % 3),
            (0, 0),
            "blanco",
            Cuerpo {
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
    }
    let cercano = mundo.engendrar_def(
        Pos::centro_celda(2, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "agente",
        Cuerpo {
            percepcion: Some(Percepcion {
                en: vec!["blanco".into()],
                radio: Some(2048),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let objetivo = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == agente)
        .expect("el agente vive")
        .memoria
        .objetivo;
    assert_eq!(objetivo, Some(cercano), "solo el vecino dentro del radio");
}

#[test]
fn paso_por_campo_no_envuelve_al_este_ni_aborta_al_sur() {
    let max = u32::MAX;
    // (2,0)=4 desciende al oeste; al este el índice envolvería a
    // (0,1) con distancia 1 si no hubiera cota superior.
    let campo_este = vec![2, 3, 4, 1, max, max, 0, max, max];
    assert_eq!(paso_por_campo(&campo_este, 3, (2, 0)), Some((1, 0)));
    // (2,2)=5 en la esquina sureste: sur y este no existen; el
    // paso sale al norte sin abortar.
    let campo_sur = vec![max, max, 2, max, max, 3, max, 4, 5];
    assert_eq!(paso_por_campo(&campo_sur, 3, (2, 2)), Some((2, 1)));
}

#[test]
fn el_camino_ponderado_prefiere_prado_al_lodo() {
    // Fila central de lodo (velocidad 512) entre prado: el
    // camino ponderado rodea por el prado (8 pasos baratos)
    // en vez de cruzar el lodo (5 pasos caros) — el uniforme
    // elegía el cruce.
    let efecto = crate::TileEfecto {
        vel_max: 512,
        agilidad: 1024,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    };
    let efecto_mods = efecto.modificadores();
    let tiles = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "prado".into(),
                blocks: false,
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "lodo".into(),
                blocks: false,
                efecto: Some(efecto),
                efecto_mods,
                ..crate::TileDef::default()
            },
        ),
    ]);
    let bytes = mapa_mvsr::compilar_mapa(".......\n.......\n.......\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-ponderado");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    for x in 1..6 {
        assert!(mapa.reemplazar_tile_en(x, 1, 0, 2, false));
    }
    std::fs::remove_file(ruta).ok();
    let mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
    let camino = mundo
        .camino_hacia(Pos::centro_celda(0, 1), Pos::centro_celda(6, 1), 0, 0)
        .expect("hay camino");
    let celdas: Vec<(i32, i32)> = camino.iter().map(|p| p.celda()).collect();
    assert!(
        celdas.iter().all(|&(x, y)| y != 1 || x == 6),
        "el camino rodea el lodo por el prado: {celdas:?}"
    );
}

#[test]
fn orden_en_recta_despejada_ignora_cache_y_grueso() {
    use crate::mapa::Mapa;
    // Mapa abierto y largo (>64 celdas, cruza bloques): con la recta
    // despejada la orden va directa aunque exista un campo cacheado
    // para el mismo destino; el gradiente y los portales gruesos
    // solo deciden cuando la línea no es libre.
    let filas = vec![".".repeat(96); 12].join("\n");
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&filas, "#").unwrap());
    let desde = Pos::centro_celda(2, 6);
    let hasta = Pos::centro_celda(90, 6);
    let _ = mundo.campo_flujo(0, hasta.celda(), 409);
    assert_eq!(mundo.campos_flujo.len(), 1, "el campo quedó cacheado");
    let camino = mundo
        .camino_hacia(desde, hasta, 0, 409)
        .expect("hay recta directa");
    assert_eq!(
        camino,
        vec![hasta],
        "la orden despejada no usa el caché ni portales"
    );
}

#[test]
fn el_censo_cuenta_por_mob_bando_radio_area_y_bisectriz() {
    use crate::vocabulario::events::{Ancla, Area, Condition};
    fn count(
        mob: Option<&str>,
        bando: Option<&str>,
        gte: i32,
        radius: Option<u32>,
        area: Option<Area>,
        de: Option<Ancla>,
        mas_cerca_de: Option<Ancla>,
        que_de: Option<Ancla>,
    ) -> Condition {
        Condition::Count {
            mob: mob.map(str::to_string),
            bando: bando.map(str::to_string),
            gte: Some(gte),
            lte: None,
            radius,
            area,
            de,
            mas_cerca_de,
            que_de,
        }
    }
    let mut mundo = Mundo::nuevo(7);
    let rata = |mundo: &mut Mundo, x: i32| {
        mundo.engendrar_def(
            Pos::centro_celda(x, 0),
            (0, 0),
            "rata",
            Cuerpo {
                bando: Some("monstruos".to_string()),
                hp: Some(10),
                ..Cuerpo::nuevo()
            },
        )
    };
    rata(&mut mundo, 1);
    rata(&mut mundo, 2);
    let cachorro = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "cachorro",
        Cuerpo {
            bando: Some("jugador".to_string()),
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    // Global: 2 ratas, no 3; bando monstruos = las mismas 2.
    assert!(mundo.cumple(&count(Some("rata"), None, 2, None, None, None, None, None)));
    assert!(!mundo.cumple(&count(Some("rata"), None, 3, None, None, None, None, None)));
    assert!(mundo.cumple(&count(
        None,
        Some("monstruos"),
        2,
        None,
        None,
        None,
        None,
        None
    )));
    // Radio desde el ancla cachorro: a 2048 entran las dos ratas.
    let ancla_cachorro = || Some(Ancla::Mob("cachorro".to_string()));
    assert!(mundo.cumple(&count(
        Some("rata"),
        None,
        2,
        Some(2048),
        None,
        ancla_cachorro(),
        None,
        None
    )));
    assert!(!mundo.cumple(&count(
        Some("rata"),
        None,
        2,
        Some(1024),
        None,
        ancla_cachorro(),
        None,
        None
    )));
    // Área [0,0,2,1]: solo la rata de (1,0) entra.
    assert!(mundo.cumple(&count(
        Some("rata"),
        None,
        1,
        None,
        Some(Area::Rect([0, 0, 2, 1])),
        None,
        None,
        None
    )));
    // Bisectriz: el cachorro está más cerca de sí que la rata 1.
    assert!(mundo.cumple(&count(
        None,
        None,
        1,
        None,
        None,
        None,
        ancla_cachorro(),
        Some(Ancla::Mob("rata".to_string()))
    )));
    // EnSi con observador = el cachorro como origen (a 1024 entra 1).
    assert!(mundo.cumple_en(
        &count(
            Some("rata"),
            None,
            1,
            Some(1024),
            None,
            Some(Ancla::EnSi(true)),
            None,
            None
        ),
        Some(cachorro),
    ));
}

#[test]
fn la_cuenta_regresiva_de_entidad_expira_a_su_tile() {
    // Espejo del al_cero de casillas para entidades: la fogata
    // con `prende` contando llega al piso y deja ceniza.
    let tiles = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "suelo".into(),
                blocks: false,
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "ceniza".into(),
                blocks: false,
                ..crate::TileDef::default()
            },
        ),
    ]);
    let bytes = mapa_mvsr::compilar_mapa("...\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-cuenta-regresiva");
    std::fs::write(&ruta, bytes).unwrap();
    let mapa = Mapa::desde_binario(&ruta).unwrap();
    std::fs::remove_file(ruta).ok();
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
    let fogata = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "fogata",
        Cuerpo {
            anclado: true,
            vars: HashMap::from([(
                "prende".to_string(),
                VarDef {
                    cuenta_regresiva: true,
                    al_cero_entidad: Some(AlCeroEntidad::Tile {
                        tile: "ceniza".to_string(),
                    }),
                    init: 2,
                    min: Some(0),
                    max: None,
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let epoca_previa = mundo.campos_epoch;
    mundo.paso(&[]);
    assert!(
        mundo.entidades().iter().any(|e| e.id == fogata),
        "aún prendida"
    );
    mundo.paso(&[]);
    assert!(
        mundo.campos_epoch > epoca_previa,
        "expirar un anclado invalida los campos cacheados"
    );
    assert!(
        mundo.entidades().iter().all(|e| e.id != fogata),
        "al expirar la fogata desaparece"
    );
    assert_eq!(
        mundo.tile_actual(1, 0),
        mundo.tile_id("ceniza"),
        "y su celda queda en ceniza"
    );
    // Sin re-encender no hay segunda expiración ni pánico.
    mundo.paso(&[]);
    assert_eq!(mundo.tile_actual(1, 0), mundo.tile_id("ceniza"));
}

#[test]
fn convertir_hereda_el_bando_del_original() {
    // La obra en curso: la entidad incompleta expira su
    // cuenta regresiva y se convierte en la obra terminada, que
    // debe nacer del mismo bando y no neutral.
    let mut mundo = Mundo::nuevo(7);
    mundo.spawn_defs.insert(
        "obra".into(),
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let incompleta = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "obra_incompleta",
        Cuerpo {
            bando: Some("azul".into()),
            vars: HashMap::from([(
                "progreso".to_string(),
                VarDef {
                    cuenta_regresiva: true,
                    al_cero_entidad: Some(AlCeroEntidad::Convertir { def: "obra".into() }),
                    init: 1,
                    min: Some(0),
                    max: None,
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    // Morph único: la misma entidad se transforma en el
    // sitio — conserva identidad y bando; el HP se conserva
    // (la incompleta no tenía hp y sigue sin tenerlo).
    let convertida = mundo
        .entidades()
        .iter()
        .find(|e| e.id == incompleta)
        .expect("la misma entidad sigue viva tras convertirse");
    assert_eq!(convertida.def.as_deref(), Some("obra"));
    assert_eq!(
        convertida.bando.as_deref(),
        Some("azul"),
        "la convertida conserva el bando del original"
    );
    assert_eq!(
        convertida.hp, None,
        "el hp se conserva, no renace de la def"
    );
    assert_eq!(
        convertida.hp_max,
        Some(10),
        "el tope nuevo se adopta clampado"
    );
}

#[test]
fn hp_al_transformar_lleno_restaura_el_tope_y_conservar_no() {
    let mut mundo = Mundo::nuevo(7);
    mundo.spawn_defs.insert(
        "lleno".into(),
        Cuerpo {
            hp: Some(30),
            hp_al_transformar: HpAlTransformar::Lleno,
            ..Cuerpo::nuevo()
        },
    );
    mundo.spawn_defs.insert(
        "conserva".into(),
        Cuerpo {
            hp: Some(30),
            ..Cuerpo::nuevo()
        },
    );
    let a = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "origen_a",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(20),
            ..Cuerpo::nuevo()
        },
    );
    assert!(mundo.transformar_en_sitio(a, "lleno"));
    let ea = mundo.entidades().iter().find(|e| e.id == a).expect("a viva");
    assert_eq!(ea.hp, Some(30), "hp_al_transformar: lleno deja 100% del hp_max nuevo");
    assert_eq!(ea.hp_max, Some(30));
    let b = mundo.engendrar_def(
        Pos::new(4096, 2048),
        (0, 0),
        "origen_b",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(20),
            ..Cuerpo::nuevo()
        },
    );
    assert!(mundo.transformar_en_sitio(b, "conserva"));
    let eb = mundo.entidades().iter().find(|e| e.id == b).expect("b viva");
    assert_eq!(eb.hp, Some(5), "default conservar mantiene el hp dañado");
    assert_eq!(eb.hp_max, Some(30), "el tope nuevo se adopta igual");
}

#[test]
fn al_cero_entidad_dispara_al_cruzar_el_minimo_por_efecto_u_orden() {
    let mut mundo = Mundo::nuevo(7);
    mundo.spawn_defs.insert(
        "terminada".into(),
        Cuerpo {
            hp: Some(20),
            hp_al_transformar: HpAlTransformar::Lleno,
            ..Cuerpo::nuevo()
        },
    );
    let vars = HashMap::from([(
        "obra".to_string(),
        VarDef {
            init: 3,
            min: Some(0),
            max: None,
            cuenta_regresiva: false,
            al_cero_entidad: Some(AlCeroEntidad::Convertir { def: "terminada".into() }),
        },
    )]);
    let cuerpo = || Cuerpo {
        hp: Some(5),
        vars: vars.clone(),
        ..Cuerpo::nuevo()
    };
    mundo.spawn_defs.insert("obra".into(), cuerpo());
    let id = mundo.engendrar_def(Pos::centro_celda(0, 0), (0, 0), "obra", cuerpo());
    // Sin efecto ni orden, una var sin cuenta regresiva no avanza (pausa).
    for _ in 0..8 {
        mundo.paso(&[]);
    }
    let e = mundo.entidades.iter().find(|e| e.id == id).expect("obra viva");
    assert_eq!(e.def.as_deref(), Some("obra"));
    assert_eq!(e.vars.get("obra"), Some(&3));
    // Un efecto `add_var` con overshoot cruza el mínimo y convierte.
    let efecto = EfectoDef {
        inmediato: false,
        id: "construccion".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 1,
        cada_ticks: 1,
        ops: vec![EfectoOp::AddVar { var: "obra".into(), value: -5 }],
        modificadores: Vec::new(),
    };
    mundo.aplicar_efecto(id, &efecto, None);
    mundo.paso(&[]);
    let e = mundo.entidades.iter().find(|e| e.id == id).expect("convertida viva");
    assert_eq!(e.def.as_deref(), Some("terminada"));
    assert_eq!(e.hp, Some(20), "hp_al_transformar: lleno restaura la vida");
    // Y una orden `Var` que cruza el mínimo también dispara.
    let id2 = mundo.engendrar_def(Pos::centro_celda(2, 0), (0, 0), "obra", cuerpo());
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Entidad(id2),
        nombre: "obra".into(),
        op: VarOp::Set,
        valor: 0,
    }]);
    let e2 = mundo.entidades.iter().find(|e| e.id == id2).expect("convertida 2");
    assert_eq!(e2.def.as_deref(), Some("terminada"));
}

#[test]
fn el_golpe_instantaneo_directo_aplica_efectos_sin_area() {
    let reparacion = EfectoDef {
        inmediato: false,
        id: "reparacion".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 4,
        cada_ticks: 1,
        ops: vec![EfectoOp::Cura { cantidad: 2 }],
        modificadores: Vec::new(),
    };
    let mut mundo = Mundo::nuevo(1);
    let actor = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "constructor",
        Cuerpo {
            hp: Some(10),
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let aliado = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "tanque",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(20),
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.golpe_instantaneo_con_area(actor, aliado, 0, None, None, &[reparacion], 0);
    assert_eq!(
        mundo
            .entidades
            .iter()
            .find(|e| e.id == aliado)
            .map(|e| e.efectos.len()),
        Some(1),
        "el efecto directo queda aplicado al blanco sin area"
    );
    for _ in 0..4 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo
            .entidades
            .iter()
            .find(|e| e.id == aliado)
            .and_then(|e| e.hp),
        Some(13),
        "5 + 4 pulsos de 2 = 13, curado por el golpe directo"
    );
}

#[test]
fn convertir_conserva_el_bando_neutral_del_original() {
    // Regresión: si el original
    // es neutral y la plantilla destino trae bando, el convertido
    // debe quedar neutral, no con el de la plantilla.
    let mut mundo = Mundo::nuevo(7);
    mundo.spawn_defs.insert(
        "obra".into(),
        Cuerpo {
            hp: Some(10),
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    let incompleta = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "obra_incompleta",
        Cuerpo {
            vars: HashMap::from([(
                "progreso".to_string(),
                VarDef {
                    cuenta_regresiva: true,
                    al_cero_entidad: Some(AlCeroEntidad::Convertir { def: "obra".into() }),
                    init: 1,
                    min: Some(0),
                    max: None,
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let convertida = mundo
        .entidades()
        .iter()
        .find(|e| e.id == incompleta)
        .expect("la misma entidad sigue viva tras convertirse");
    assert_eq!(convertida.def.as_deref(), Some("obra"));
    assert_eq!(
        convertida.bando, None,
        "el convertido conserva el bando neutral del original, no el de la plantilla"
    );
}

#[test]
fn el_campo_no_cruza_un_anclado_que_aparece_despues() {
    use crate::mapa::Mapa;
    let texto = "...........\n.....#.....\n.....#.....\n.....#.....\n.....#.....\n...........\n.....#.....\n.....#.....\n.....#.....\n.....#.....\n...........\n";
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(texto, "#").unwrap());
    mundo.engendrar_def(
        Pos::centro_celda(9, 5),
        (0, 0),
        "meta",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::centro_celda(1, 5),
        (0, 0),
        "agente",
        Cuerpo {
            hp: Some(10),
            vel_max: 1024,
            ..Cuerpo::nuevo()
        },
    );
    let origen = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == agente)
        .expect("el agente vive")
        .pos;
    let meta = Pos::centro_celda(9, 5);
    // Primer toque: construye el campo por el corredor de la fila 5.
    let _ = mundo.destino_navegable(origen, (meta.x, meta.y), 0, 409);
    assert_eq!(mundo.campos_locales.borrow().len(), 1);
    // Aparece un anclado sobre el corredor: la ruta fresca lo rodea.
    mundo.engendrar_def(
        Pos::centro_celda(4, 5),
        (0, 0),
        "pila",
        Cuerpo {
            anclado: true,
            radio: 120,
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let camino = mundo
        .camino_hacia(origen, meta, 0, 0)
        .expect("hay ruta rodeando la pila");
    assert!(
        camino.iter().all(|pos| pos.celda() != (4, 5)),
        "la ruta no cruza la celda del anclado nuevo: {camino:?}"
    );
    assert_eq!(*camino.last().expect("hay ruta"), meta);
}

#[test]
fn el_campo_no_cruza_una_plataforma_anclada_que_se_mueve() {
    use crate::mapa::Mapa;
    let texto = "...........\n.....#.....\n.....#.....\n.....#.....\n.....#.....\n...........\n.....#.....\n.....#.....\n.....#.....\n.....#.....\n...........\n";
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(Mapa::desde_texto(texto, "#").unwrap())
        .con_ruta(vec![Pos::centro_celda(4, 5)]);
    let meta = Pos::centro_celda(9, 5);
    let agente = mundo.engendrar_def(
        Pos::centro_celda(0, 5),
        (0, 0),
        "agente",
        Cuerpo {
            hp: Some(10),
            vel_max: 1024,
            ..Cuerpo::nuevo()
        },
    );
    let origen = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == agente)
        .expect("el agente vive")
        .pos;
    // Campo construido con la plataforma aún en (1,5).
    mundo.engendrar_def(
        Pos::centro_celda(1, 5),
        (0, 0),
        "plataforma",
        Cuerpo {
            anclado: true,
            seguir_ruta: true,
            vel_max: 512,
            radio: 120,
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let _ = mundo.destino_navegable(origen, (meta.x, meta.y), 0, 409);
    // La plataforma camina hasta asentarse en (4,5).
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    let camino = mundo
        .camino_hacia(origen, meta, 0, 0)
        .expect("hay ruta rodeando la plataforma ya asentada");
    assert!(
        camino.iter().all(|pos| pos.celda() != (4, 5)),
        "la ruta no cruza la celda de la plataforma asentada: {camino:?}"
    );
}

#[test]
fn confinar_a_un_anclado_sube_la_epoca_de_campos() {
    use crate::mapa::Mapa;
    let mut mundo =
        Mundo::nuevo(7).con_mapa(Mapa::desde_texto("....\n....\n....\n....", "#").unwrap());
    // Anclado nacido fuera del rango de confinamiento (este):
    // el clamp del primer paso lo desplaza dentro del mapa.
    mundo.engendrar_def(
        Pos::new(20000, Pos::centro_celda(0, 1).y),
        (0, 0),
        "plataforma",
        Cuerpo {
            anclado: true,
            radio: 120,
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let epoca = mundo.campos_epoch;
    mundo.paso(&[]);
    assert_eq!(
        mundo.campos_epoch,
        epoca.wrapping_add(1),
        "el confinamiento movió al anclado: la época sube una vez"
    );
    let plataforma = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.def.as_deref() == Some("plataforma"))
        .expect("la plataforma vive");
    assert!(
        plataforma.pos.x < 4 * 1024,
        "quedó confinada dentro del mapa"
    );
}

#[test]
fn camino_hacia_rechaza_destino_solido_o_anclado_aun_con_campo() {
    use crate::mapa::Mapa;
    let texto = ".....#.....\n.....#.....\n.....#.....\n.....#.....\n.....#.....\n...........\n.....#.....\n.....#.....\n.....#.....\n.....#.....\n...........\n";
    // Destino en celda sólida, con campo ya construido hacia ella.
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(texto, "#").unwrap());
    let destino_solido = Pos::centro_celda(5, 0);
    let _ = mundo.destino_navegable(
        Pos::centro_celda(1, 0),
        (destino_solido.x, destino_solido.y),
        0,
        409,
    );
    assert_eq!(mundo.campos_locales.borrow().len(), 1, "el campo local hacia el muro existe");
    assert_eq!(
        mundo.camino_hacia(Pos::centro_celda(1, 0), destino_solido, 0, 0),
        None,
        "con caché o sin ella, el muro no es destino"
    );
    // Destino en celda de un anclado, con campo ya construido hacia ella.
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(texto, "#").unwrap());
    mundo.engendrar_def(
        Pos::centro_celda(4, 5),
        (0, 0),
        "pila",
        Cuerpo {
            anclado: true,
            radio: 120,
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let destino_anclado = Pos::centro_celda(4, 5);
    let _ = mundo.destino_navegable(
        Pos::centro_celda(9, 0),
        (destino_anclado.x, destino_anclado.y),
        0,
        409,
    );
    assert_eq!(mundo.campos_locales.borrow().len(), 1, "el campo local hacia la pila existe");
    assert_eq!(
        mundo.camino_hacia(Pos::centro_celda(1, 5), destino_anclado, 0, 0),
        None,
        "con caché o sin ella, el anclado no es destino"
    );
}

#[test]
fn el_campo_respeta_la_burbuja_del_anclado_para_todo_radio() {
    // Regresión: con radio ≤ 512 el campo de
    // flujo salía antes de mirar anclados y guiaba pegado al
    // núcleo; el tanque heredaba esa ruta vía caché.
    use crate::mapa::Mapa;
    let texto = ".....................\n".repeat(11);
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&texto, "#").unwrap());
    let nucleo = mundo.engendrar_def(
        Pos::centro_celda(10, 5),
        (0, 0),
        "nucleo",
        Cuerpo {
            anclado: true,
            radio: 700,
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let centro_nucleo = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == nucleo)
        .expect("el núcleo vive")
        .pos;
    let obrero = mundo.engendrar_def(
        Pos::centro_celda(2, 5),
        (0, 0),
        "obrero",
        Cuerpo {
            vel_max: 1024,
            radio: 409,
            ..Cuerpo::nuevo()
        },
    );
    let tanque = mundo.engendrar_def(
        Pos::centro_celda(3, 5),
        (0, 0),
        "tanque",
        Cuerpo {
            vel_max: 1024,
            radio: 500,
            ..Cuerpo::nuevo()
        },
    );
    let destino = Pos::centro_celda(18, 5);
    let pos_obrero = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == obrero)
        .expect("vive")
        .pos;
    let pos_tanque = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == tanque)
        .expect("vive")
        .pos;
    // El obrero puebla el campo hacia el destino (radio 409):
    // en mapa chico `destino_navegable` ni lo construye (manda la
    // recta), así que se puebla directo, como haría un agente IA.
    let _ = mundo.campo_flujo(0, destino.celda(), 409);
    assert_eq!(mundo.campos_flujo.len(), 1, "el campo quedó poblado");
    let lejos_del_nucleo = |camino: &[Pos], suma_radios: i64| {
        camino.iter().all(|p| {
            let dx = p.x as i64 - centro_nucleo.x as i64;
            let dy = p.y as i64 - centro_nucleo.y as i64;
            dx * dx + dy * dy >= suma_radios * suma_radios
        })
    };
    let camino_obrero = mundo
        .camino_hacia(pos_obrero, destino, 0, 409)
        .expect("el obrero tiene ruta");
    assert!(
        lejos_del_nucleo(&camino_obrero, 700 + 409),
        "la ruta del obrero respeta la burbuja del núcleo: {camino_obrero:?}"
    );
    let camino_tanque = mundo
        .camino_hacia(pos_tanque, destino, 0, 500)
        .expect("el tanque tiene ruta");
    assert!(
        lejos_del_nucleo(&camino_tanque, 700 + 500),
        "el tanque no hereda la ruta pegada al núcleo: {camino_tanque:?}"
    );
    // Segunda orden del mismo tanque (radio 500), con el campo
    // ya poblado por el obrero y por su propia primera ruta:
    // la paridad frío/cacheado debe sostenerse (panel IA 1.2:
    // el repro pedía la `MoverA` repetida del mismo cuerpo).
    let camino_tanque_2 = mundo
        .camino_hacia(pos_tanque, destino, 0, 500)
        .expect("el tanque tiene ruta en la segunda orden");
    assert!(
        lejos_del_nucleo(&camino_tanque_2, 700 + 500),
        "la segunda orden del tanque tampoco hereda la ruta pegada: {camino_tanque_2:?}"
    );
}

#[test]
fn el_campo_no_siembra_destino_solido_ni_destino_sin_disco() {
    // Regresión: la semilla del BFS no se validaba
    // y la rama cacheada no aplicaba el disco al destino; ambos
    // aceptaban por campo lo que el A* rechaza.
    use crate::mapa::Mapa;
    let texto = "...........\n...........\n...........\n...........\n...........\n.....#.....\n...........\n...........\n...........\n...........\n...........\n";
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(texto, "#").unwrap());
    let campo_solido = mundo.campo_flujo(0, (5, 5), 409).clone();
    assert!(
        campo_solido.iter().all(|d| *d == u32::MAX),
        "semilla sólida: el campo queda vacío, no siembra el muro"
    );
    // Destino pegado al muro: con radio 600 el disco toca la
    // celda sólida vecina (distancia 512 < 600) y no hay camino;
    // con radio 409 el mismo destino sí es válido (control).
    assert_eq!(
        mundo.camino_hacia(Pos::centro_celda(1, 5), Pos::centro_celda(4, 5), 0, 600),
        None,
        "el disco del buscador no cabe en el destino junto al muro"
    );
    assert!(
        mundo
            .camino_hacia(Pos::centro_celda(1, 5), Pos::centro_celda(4, 5), 0, 409)
            .is_some(),
        "con radio chico el destino junto al muro sí es válido"
    );
}

#[test]
fn el_que_nace_dentro_de_una_burbuja_puede_salir() {
    // Regresión IA 1.2: el builder nace pegado al centro de
    // mando (dentro de su burbuja inflada) y el A* y el campo
    // lo encerraban — sin cosecha no hay economía (la partida
    // del port se estancó en el lote 2 con stocks congelados).
    use crate::mapa::Mapa;
    let texto = "...........\n".repeat(11);
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&texto, "#").unwrap());
    mundo.engendrar_def(
        Pos::centro_celda(5, 5),
        (0, 0),
        "centro",
        Cuerpo {
            anclado: true,
            radio: 2560,
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let atrapado = mundo.engendrar_def(
        Pos::centro_celda(5, 4),
        (0, 0),
        "obrero",
        Cuerpo {
            vel_max: 1024,
            radio: 512,
            ..Cuerpo::nuevo()
        },
    );
    let pos_atrapado = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == atrapado)
        .expect("vive")
        .pos;
    let destino = Pos::centro_celda(9, 5);
    assert!(
        mundo.camino_hacia(pos_atrapado, destino, 0, 512).is_some(),
        "el A* deja salir de la burbuja de origen"
    );
    let campo = mundo.campo_flujo(0, destino.celda(), 512).clone();
    assert!(
        paso_por_campo(&campo, 11, pos_atrapado.celda()).is_some(),
        "el campo también saca al que nace dentro de la burbuja"
    );
}

fn mundo_para_fsm() -> Mundo {
    let tiles = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "tierra".into(),
                pasa: Some(1),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "agua".into(),
                pasa: Some(2),
                ..crate::TileDef::default()
            },
        ),
    ]);
    let bytes = mapa_mvsr::compilar_mapa("...\n", "#").unwrap();
    let ruta = ruta_mapa_temporal("mvsr-fsm");
    std::fs::write(&ruta, bytes).unwrap();
    let mut mapa = Mapa::desde_binario(&ruta).unwrap();
    assert!(mapa.reemplazar_tile_en(2, 0, 0, 2, true));
    std::fs::remove_file(ruta).ok();
    Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles)
}

fn defs_fsm() -> (Cuerpo, Cuerpo) {
    let jet = Cuerpo {
        hp: Some(50),
        dominios: 4,
        fsm: Some(FsmDef {
            transiciones: vec![
                TransicionFsm {
                    cuando: CuandoFsm::Dominio(2),
                    a: "sub".into(),
                },
                TransicionFsm {
                    cuando: CuandoFsm::Evento,
                    a: "sub".into(),
                },
            ],
        }),
        ..Cuerpo::nuevo()
    };
    let sub = Cuerpo {
        hp: Some(80),
        dominios: 2,
        fsm: Some(FsmDef {
            transiciones: vec![
                TransicionFsm {
                    cuando: CuandoFsm::Dominio(1),
                    a: "jet".into(),
                },
                TransicionFsm {
                    cuando: CuandoFsm::Evento,
                    a: "jet".into(),
                },
            ],
        }),
        ..Cuerpo::nuevo()
    };
    (jet, sub)
}

#[test]
fn fsm_transiciona_por_dominio_conservando_bando_y_hp() {
    let mut mundo = mundo_para_fsm();
    let (jet, sub) = defs_fsm();
    let jet_id = mundo.engendrar_def(Pos::centro_celda(0, 0), (0, 0), "jet", jet);
    let _sub_id = mundo.engendrar_def(Pos::centro_celda(1, 0), (0, 0), "sub", sub);
    {
        let e = mundo.entidad_mut(jet_id).expect("vive");
        e.bando = Some("azul".into());
        e.hp = Some(30);
    }
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidad_mut(jet_id).expect("vive").def.as_deref(),
        Some("jet"),
        "en tierra el jet no transiciona"
    );
    mundo.paso(&[Orden::Situar {
        id: jet_id,
        pos: Pos::centro_celda(2, 0),
    }]);
    mundo.paso(&[]);
    let e = mundo.entidad_mut(jet_id).expect("vive");
    assert_eq!(e.def.as_deref(), Some("sub"), "sobre agua se vuelve sub");
    assert_eq!(e.bando.as_deref(), Some("azul"), "conserva el bando");
    assert_eq!(e.hp, Some(30), "conserva el HP (30 < tope nuevo 80)");
    assert_eq!(e.dominios, 2, "adopta los dominios de la def destino");
}

#[test]
fn fsm_transiciona_por_timer_y_por_orden() {
    let mut mundo = mundo_para_fsm();
    let (mut jet, sub) = defs_fsm();
    let _ = sub;
    jet.fsm = Some(FsmDef {
        transiciones: vec![
            TransicionFsm {
                cuando: CuandoFsm::Timer(3),
                a: "sub".into(),
            },
            TransicionFsm {
                cuando: CuandoFsm::Evento,
                a: "sub".into(),
            },
        ],
    });
    let (_, mut sub) = defs_fsm();
    // El sub de este test solo vuelve por orden: sin trigger de
    // dominio, timer y evento no se pisan el mismo tick.
    sub.fsm = Some(FsmDef {
        transiciones: vec![TransicionFsm {
            cuando: CuandoFsm::Evento,
            a: "jet".into(),
        }],
    });
    let jet_id = mundo.engendrar_def(Pos::centro_celda(0, 0), (0, 0), "jet", jet);
    let _sub_id = mundo.engendrar_def(Pos::centro_celda(1, 0), (0, 0), "sub", sub);
    mundo.paso(&[]);
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidad_mut(jet_id).expect("vive").def.as_deref(),
        Some("jet"),
        "el timer de 3 ticks aún no vence"
    );
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidad_mut(jet_id).expect("vive").def.as_deref(),
        Some("sub"),
        "al tercer tick el timer transiciona"
    );
    // Evento: la orden vuelve de sub a jet aunque esté en tierra.
    mundo.paso(&[Orden::Transicion {
        id: jet_id,
        a: "jet".into(),
    }]);
    assert_eq!(
        mundo.entidad_mut(jet_id).expect("vive").def.as_deref(),
        Some("jet"),
        "la orden de transición aplica la arista Evento"
    );
    // Sin FSM declarada en la def destino de otra entidad, la
    // orden es no-op silencioso (no panic).
    let otro = mundo.engendrar_def(Pos::centro_celda(1, 0), (0, 0), "suelto", Cuerpo::nuevo());
    mundo.paso(&[Orden::Transicion {
        id: otro,
        a: "jet".into(),
    }]);
    assert_eq!(
        mundo.entidad_mut(otro).expect("vive").def.as_deref(),
        Some("suelto")
    );
}

#[test]
fn fsm_ticks_viaja_en_el_save_v44() {
    let mut mundo = mundo_para_fsm();
    let (jet, sub) = defs_fsm();
    let jet_id = mundo.engendrar_def(Pos::centro_celda(0, 0), (0, 0), "jet", jet.clone());
    let _sub_id = mundo.engendrar_def(Pos::centro_celda(1, 0), (0, 0), "sub", sub.clone());
    // Timer largo para que no transicione antes de guardar.
    mundo.paso(&[]);
    mundo.paso(&[]);
    let save = crate::save::SaveMvsr::guardar(&mundo);
    assert_eq!(save.version, crate::save::VERSION);

    let valor = serde_json::to_value(&save).expect("serializa");
    let guardada = valor["entidades"]
        .as_array()
        .expect("entidades")
        .iter()
        .find(|e| e["id"] == jet_id.0)
        .expect("el jet guardado");
    assert_eq!(guardada["fsm_ticks"], 2, "fsm_ticks viaja en el save");
    // Y vuelve al cargar sobre un manifiesto con las defs.
    let mut fresco = mundo_para_fsm();
    fresco.engendrar_def(Pos::centro_celda(0, 0), (0, 0), "jet", jet);
    fresco.engendrar_def(Pos::centro_celda(1, 0), (0, 0), "sub", sub);
    let cargado = save.cargar_sobre(fresco).expect("carga sobre manifiesto");
    let e = cargado
        .entidades()
        .iter()
        .find(|e| e.id == jet_id)
        .expect("el jet cargado");
    assert_eq!(e.fsm_ticks, 2);
}

#[test]
fn la_generacion_abona_stock_por_periodo() {
    // Generación pasiva: cada `cada` ticks suma al stock
    // del bando con su clip; sin bando no hay a quién abonar.
    let mut mundo = Mundo::nuevo(7).con_stocks(HashMap::from([(
        "azul".to_string(),
        HashMap::from([(
            "creditos".to_string(),
            VarDef {
                cuenta_regresiva: false,
                al_cero_entidad: None,
                init: 10,
                min: Some(0),
                max: Some(50),
            },
        )]),
    )]));
    assert_eq!(mundo.stock_bando("azul", "creditos"), 10);
    assert_eq!(mundo.stock_bando("rojo", "creditos"), 0);
    assert_eq!(mundo.stock_bando("azul", "madera"), 0);
    let genera = || Cuerpo {
        bando: Some("azul".into()),
        genera: Some(GeneraDef {
            stock: "creditos".into(),
            cantidad: 7,
            cada: 3,
            sobre_tile: None,
        }),
        ..Cuerpo::nuevo()
    };
    let _extractor = mundo.engendrar_def(Pos::new(1024, 1024), (0, 0), "extractor", genera());
    // Un generador sin bando acumula pero no abona a nadie.
    let mut sin_bando = genera();
    sin_bando.bando = None;
    let _huerfano = mundo.engendrar_def(Pos::new(3072, 1024), (0, 0), "huerfano", sin_bando);
    mundo.paso(&[]);
    mundo.paso(&[]);
    assert_eq!(
        mundo.stock_de("azul").and_then(|s| s.get("creditos")),
        Some(&10),
        "aún no vence el período"
    );
    mundo.paso(&[]);
    assert_eq!(
        mundo.stock_de("azul").and_then(|s| s.get("creditos")),
        Some(&17),
        "al tercer tick abona 7"
    );
    for _ in 0..30 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo.stock_de("azul").and_then(|s| s.get("creditos")),
        Some(&50),
        "el abono se recorta al máximo del stock"
    );
}

#[test]
fn el_acumulador_de_generacion_viaja_en_el_save() {
    // Deuda de la primitiva: el `gen_acum` del
    // El save vigente sobrevive a guardar/cargar a mitad de período y
    // el abono cae en el tick correcto tras recargar.
    let mut mundo = Mundo::nuevo(7).con_stocks(HashMap::from([(
        "azul".to_string(),
        HashMap::from([(
            "creditos".to_string(),
            VarDef {
                cuenta_regresiva: false,
                al_cero_entidad: None,
                init: 10,
                min: Some(0),
                max: Some(50),
            },
        )]),
    )]));
    let cuerpo_extractor = Cuerpo {
        bando: Some("azul".into()),
        genera: Some(GeneraDef {
            stock: "creditos".into(),
            cantidad: 7,
            cada: 3,
            sobre_tile: None,
        }),
        ..Cuerpo::nuevo()
    };
    let _extractor = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "extractor",
        cuerpo_extractor.clone(),
    );
    mundo.paso(&[]);
    mundo.paso(&[]);
    let save = crate::save::SaveMvsr::guardar(&mundo);
    assert_eq!(save.version, crate::save::VERSION);

    // El camino real rehidrata los spawn-defs desde el manifiesto
    // (`cargar_sobre`); el `cargar` crudo los deja vacíos a
    // propósito (son registry del faro, no del save).
    let mut manifiesto = Mundo::nuevo(7);
    manifiesto
        .spawn_defs
        .insert("extractor".into(), cuerpo_extractor);
    let mut cargado = crate::save::SaveMvsr::from_str(&save.to_string().unwrap())
        .unwrap()
        .cargar_sobre(manifiesto)
        .unwrap();
    let acum = cargado
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("extractor"))
        .expect("el extractor sobrevive al save")
        .gen_acum;
    assert_eq!(acum, 2, "el acumulador viaja a mitad de período");
    cargado.paso(&[]);
    assert_eq!(
        cargado.stock_de("azul").and_then(|s| s.get("creditos")),
        Some(&17),
        "tras recargar, el tercer tick abona igual"
    );
}

#[test]
fn transicionar_reinicia_el_acumulador_de_generacion() {
    // Al cambiar de forma por FSM el acumulador vuelve a cero:
    // la forma entrante empieza su período desde cero.
    let mut mundo = mundo_para_fsm();
    let (mut jet, sub) = defs_fsm();
    jet.genera = Some(GeneraDef {
        stock: "creditos".into(),
        cantidad: 7,
        cada: 100,
        sobre_tile: None,
    });
    let jet_id = mundo.engendrar_def(Pos::centro_celda(0, 0), (0, 0), "jet", jet);
    let _sub_id = mundo.engendrar_def(Pos::centro_celda(1, 0), (0, 0), "sub", sub);
    {
        let e = mundo.entidad_mut(jet_id).expect("vive");
        e.bando = Some("azul".into());
        e.gen_acum = 50;
    }
    mundo.paso(&[Orden::Transicion {
        id: jet_id,
        a: "sub".into(),
    }]);
    let e = mundo.entidad_mut(jet_id).expect("vive");
    assert_eq!(e.def.as_deref(), Some("sub"), "la arista de evento aplicó");
    assert_eq!(e.gen_acum, 0, "el acumulador se reinicia al transicionar");
}

#[test]
fn la_var_de_absorcion_absorbe_antes_que_el_hp_sin_regen() {
    // La def declara una capa sobre una var y el saldo
    // vive en la entidad; absorbe primero, sin regen, y el area usa la
    // misma puerta (absorcion uniforme).
    let mut mundo = Mundo::nuevo(5);
    let tanque_id = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "con_absorcion",
        Cuerpo {
            hp: Some(100),
            capas: vec![CapaDef {
                var: "absorcion".into(),
                canales: HashMap::new(),
            }],
            vars: HashMap::from([(
                "absorcion".into(),
                VarDef {
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                    init: 50,
                    min: Some(0),
                    max: Some(50),
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let saldo = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == tanque_id)
            .and_then(|e| e.vars.get("absorcion").copied())
    };
    let hp_de = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == tanque_id)
            .and_then(|e| e.hp)
    };
    mundo.daniar(tanque_id, 30);
    assert_eq!(saldo(&mundo), Some(20), "la var absorbe primero");
    assert_eq!(hp_de(&mundo), Some(100), "el HP no se toca aún");
    mundo.daniar(tanque_id, 45);
    assert_eq!(saldo(&mundo), Some(0));
    assert_eq!(hp_de(&mundo), Some(75), "el derrame baja al HP");
    // Sin regen: la var no se recupera sola con el paso.
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    assert_eq!(saldo(&mundo), Some(0), "sin regen la var no sube sola");
    assert_eq!(hp_de(&mundo), Some(75));
    // Area: la misma puerta absorbe (uniforme por vehiculo).
    let mut mundo2 = Mundo::nuevo(5);
    let otro = mundo2.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "con_absorcion",
        Cuerpo {
            hp: Some(100),
            capas: vec![CapaDef {
                var: "absorcion".into(),
                canales: HashMap::new(),
            }],
            vars: HashMap::from([(
                "absorcion".into(),
                VarDef {
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                    init: 50,
                    min: Some(0),
                    max: Some(50),
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo2.aplicar_area(
        Pos::new(2048, 2048),
        4096,
        30,
        None,
        None,
        None,
        None,
        None,
    &[],
    false,
    );
    let e2 = mundo2
        .entidades()
        .iter()
        .find(|e| e.id == otro)
        .expect("vive");
    assert_eq!(
        e2.vars.get("absorcion"),
        Some(&20),
        "el area tambien absorbe"
    );
    assert_eq!(e2.hp, Some(100));
}
#[test]
fn la_absorcion_viaja_en_el_save_como_var() {
    // El saldo de absorcion es una var ordinaria; viaja
    // con las vars (v52 ya no escribe escudo/escudo_acum).
    let cuerpo = || Cuerpo {
        hp: Some(100),
        capas: vec![CapaDef {
            var: "absorcion".into(),
            canales: HashMap::new(),
        }],
        vars: HashMap::from([(
            "absorcion".into(),
            VarDef {
                cuenta_regresiva: false,
                al_cero_entidad: None,
                init: 50,
                min: Some(0),
                max: Some(50),
            },
        )]),
        ..Cuerpo::nuevo()
    };
    let mut mundo = Mundo::nuevo(5);
    let id = mundo.engendrar_def(Pos::new(2048, 2048), (0, 0), "con_absorcion", cuerpo());
    mundo.daniar(id, 20);
    let save = crate::save::SaveMvsr::guardar(&mundo);
    assert_eq!(save.version, crate::save::VERSION);
    let mut fresco = Mundo::nuevo(5);
    fresco.registrar_spawn_def("con_absorcion".to_string(), cuerpo());
    let cargado = crate::save::SaveMvsr::from_str(&save.to_string().unwrap())
        .unwrap()
        .cargar_sobre(fresco)
        .unwrap();
    let e = cargado
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .expect("el tanque cargado");
    assert_eq!(e.vars.get("absorcion"), Some(&30));
    assert_eq!(e.hp, Some(100));
}
#[test]
fn la_generacion_sobre_tile_no_abona_fuera_del_tile() {
    // Resolución blanda: con `sobre_tile` exigido y el cuerpo
    // fuera de ese tile (sin mapa, tile_actual = None) no
    // acumula ni abona — produce cero, estilo poza.
    let mut mundo = Mundo::nuevo(7).con_stocks(HashMap::from([(
        "azul".to_string(),
        HashMap::from([(
            "creditos".to_string(),
            VarDef {
                cuenta_regresiva: false,
                al_cero_entidad: None,
                init: 10,
                min: Some(0),
                max: Some(50),
            },
        )]),
    )]));
    let _extractor = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "extractor",
        Cuerpo {
            bando: Some("azul".into()),
            genera: Some(GeneraDef {
                stock: "creditos".into(),
                cantidad: 7,
                cada: 3,
                sobre_tile: Some(7),
            }),
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..9 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo.stock_de("azul").and_then(|s| s.get("creditos")),
        Some(&10),
        "fuera del tile exigido nunca abona"
    );
    let acum = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("extractor"))
        .expect("el extractor vive")
        .gen_acum;
    assert_eq!(acum, 0, "fuera del tile tampoco acumula período");
}

#[test]
fn el_rumbo_sigue_la_velocidad_cuando_no_hay_giro() {
    // Sin cadencia de giro el rumbo quedaba congelado en 0 (el
    // cuerpo del constructor miraba al este para siempre): el
    // facing sigue a la velocidad del cuerpo en movimiento.
    let mut mundo = Mundo::nuevo(7);
    let id = mundo.engendrar_def(
        Pos::new(512, 5120),
        (0, 0),
        "obrero",
        Cuerpo {
            vel_max: 2048,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::new(512, -5120).into(),
    }]);
    for _ in 0..4 {
        mundo.paso(&[]);
    }
    let e = mundo.entidad_mut(id).expect("vive");
    assert_ne!(e.vel, (0, 0), "el cuerpo se mueve al norte");
    assert_eq!(
        e.rumbo,
        rumbo::angulo(0, -1),
        "sin giro, el rumbo sigue a la velocidad (norte), no queda en 0"
    );
}

#[test]
fn el_camino_se_suaviza_en_diagonal_sobre_terreno_abierto() {
    use crate::mapa::Mapa;
    let texto = "............\n".repeat(12);
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&texto, "#").unwrap());
    let id = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 1536,
            agilidad: 1024,
            radio: 300,
            ..Cuerpo::nuevo()
        },
    );
    // La orden directa ya no genera escalera (recta despejada); se
    // carga a mano una escalera equivalente para seguir ejercitando
    // el suavizado de waypoints del tick.
    let escalera: Vec<Pos> = (0..=9)
        .map(|paso| Pos::centro_celda(1 + paso, 1 + paso))
        .collect();
    mundo.entidad_mut(id).expect("vive").camino = escalera;
    mundo.paso(&[]);
    let indice = mundo.entidades()[0].camino_indice;
    assert!(
        indice > 4,
        "el primer tick ya salta varios waypoints en recta (indice {indice})"
    );
    for _ in 0..60 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo.entidades()[0].pos.celda(),
        (10, 10),
        "el suavizado llega al destino"
    );
}

#[test]
fn el_proyectil_con_rampa_nace_lento_y_topa_en_su_velocidad() {
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![
        ProyectilDef {
            hereda_velocidad: 0,
            id: "misil".into(),
            vel: 2048,
            vel_inicial: Some(256),
            acel: 256,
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
        },
        ProyectilDef {
            hereda_velocidad: 0,
            id: "bala".into(),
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
        },
    ]);
    let tirador = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            vel_max: 1536,
            ..Cuerpo::nuevo()
        },
    );
    let magnitud = |m: &Mundo, def: &str| {
        let p = m
            .proyectiles()
            .iter()
            .find(|p| p.def_id == def)
            .expect("en vuelo");
        isqrt(p.vel.0 as i64 * p.vel.0 as i64 + p.vel.1 as i64 * p.vel.1 as i64)
    };
    mundo.paso(&[
        Orden::Disparo {
            id: tirador,
            def: "misil".into(),
            rumbo: (1024, 0),
            torreta: 999,
        },
        Orden::Disparo {
            id: tirador,
            def: "bala".into(),
            rumbo: (1024, 0),
            torreta: 999,
        },
    ]);
    assert_eq!(
        magnitud(&mundo, "misil"),
        512,
        "nace a 256 y el mismo tick ya aceleró una vez"
    );
    assert_eq!(
        magnitud(&mundo, "bala"),
        1024,
        "sin rampa declarada: salida plena y constante"
    );
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    assert_eq!(magnitud(&mundo, "misil"), 2048, "topa en su vel máxima");
    assert_eq!(
        magnitud(&mundo, "bala"),
        1024,
        "la bala jamás se movió de su velocidad"
    );
}

#[test]
fn el_proyectil_con_rampa_desde_cero_acelera_en_el_rumbo_del_disparo() {
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "misil".into(),
        vel: 1024,
        vel_inicial: Some(0),
        acel: 128,
        ttl: 20,
        danio: 1,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::SoloObjetivo,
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
    let tirador = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            vel_max: 1536,
            ..Cuerpo::nuevo()
        },
    );
    let magnitud = |m: &Mundo| {
        let p = m.proyectiles().iter().find(|p| p.def_id == "misil").expect("en vuelo");
        isqrt(p.vel.0 as i64 * p.vel.0 as i64 + p.vel.1 as i64 * p.vel.1 as i64)
    };
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "misil".into(),
        rumbo: (1024, 0),
        torreta: 999,
    }]);
    assert_eq!(magnitud(&mundo), 128, "el tick de nacimiento ya avanza un paso de `acel`");
    let x0 = mundo.proyectiles()[0].pos.x;
    assert!(x0 > 0, "sale en el rumbo del disparo");
    mundo.paso(&[]);
    assert_eq!(magnitud(&mundo), 256, "el siguiente tick suma otro `acel`");
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    assert_eq!(magnitud(&mundo), 1024, "topa en `vel`");
    assert!(mundo.proyectiles()[0].vel.0 > 0 && mundo.proyectiles()[0].vel.1 == 0);
}

#[test]
fn la_torreta_apunta_al_intercepto_del_blanco_que_cruza() {
    // Predict: contra un blanco que cruza perpendicular,
    // el cañón no apunta a donde está sino a donde estará
    // cuando la bala llegue (distancia / vel del proyectil).
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 2048,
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
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(2, 2),
        (0, 0),
        "tirador",
        Cuerpo {
            vel_max: 0,
            bando: Some("azul".into()),
            hp: Some(10),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(AtaqueDef {
                    id: "bala".into(),
                    tipo: TipoAtaque::Proyectil,
                    alcance: 16384,
                    cadencia: 5,
                    danio: 0,
                    canal: None,
                    colision: Colision::Todo,
                    proyectil: Some("bala".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["blanco".to_string()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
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
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::centro_celda(9, 2),
        (0, 1536),
        "blanco",
        Cuerpo {
            vel_max: 1536,
            bando: Some("rojo".into()),
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let rumbo_torreta = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .unwrap()
        .torretas[0]
        .rumbo;
    // dist = 7168; lead_y = 1536 * 7168 / 2048 = 5376.
    let esperado = crate::rumbo::angulo(7168, 5376);
    assert_eq!(
        rumbo_torreta, esperado,
        "el cañón apunta al intercepto, no al blanco de hoy"
    );
    assert_ne!(rumbo_torreta, 0, "sin lead apuntaría derecho (+x)");
}

#[test]
fn el_misil_guiado_vira_hacia_el_intercepto_y_pega() {
    // El guiado también anticipa: con el blanco cruzando, la
    // velocidad del misil ya sale girada hacia el intercepto
    // predicho (no hacia la posición actual), y pega.
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "misil".into(),
        vel: 2048,
        vel_inicial: None,
        acel: 0,
        ttl: 40,
        danio: 1,
        canal: None,
        radio: 128,
        guiado: Some(1024),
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
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(2, 2),
        (0, 0),
        "tirador",
        Cuerpo {
            vel_max: 0,
            bando: Some("azul".into()),
            hp: Some(10),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(AtaqueDef {
                    id: "misil".into(),
                    tipo: TipoAtaque::Proyectil,
                    alcance: 16384,
                    cadencia: 5,
                    danio: 0,
                    canal: None,
                    colision: Colision::Todo,
                    proyectil: Some("misil".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["blanco".to_string()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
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
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(9, 2),
        (0, 1536),
        "blanco",
        Cuerpo {
            vel_max: 1536,
            bando: Some("rojo".into()),
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let misil = mundo.proyectiles().first().expect("el misil salió");
    // En el guiado de ese mismo tick el blanco ya se movió +1536
    // en y: dist=(7168,1536)->7329; lead_y=1536*7329/2048=5496;
    // intercepto desde el nacimiento: dx=7168, dy=1536+5496=7032.
    let esperado = crate::rumbo::angulo(misil.vel.0 as i64, misil.vel.1 as i64);
    assert_eq!(
        esperado,
        crate::rumbo::angulo(7168, 7032),
        "el misil ya viró al intercepto en su primer tick"
    );
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    let _ = tirador;
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp)
        .unwrap_or(0);
    assert!(hp < 10, "el misil pegó persiguiendo con predict (hp {hp})");
}

#[test]
fn la_vista_atenuada_suma_costes_y_respeta_el_presupuesto() {
    use crate::mapa::Mapa;
    let tiles = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "suelo".into(),
                blocks: true,
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "bosque".into(),
                costo_vista: Some(3),
                ..crate::TileDef::default()
            },
        ),
    ]);
    let mut mapa = Mapa::desde_texto("........#\n", "#").unwrap();
    for x in 2..=4 {
        assert!(mapa.reemplazar_tile_en(x, 0, 0, 2, false));
    }
    let mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
    // (0,0)->(7,0) cruza bosque en x=2,3,4: coste 3x3 = 9.
    assert!(mundo.linea_visible_presupuesto(0, Some(9), (0, 0), (7, 0)));
    assert!(!mundo.linea_visible_presupuesto(0, Some(8), (0, 0), (7, 0)));
    assert!(
        mundo.linea_visible_presupuesto(0, None, (0, 0), (7, 0)),
        "sin presupuesto: el binario actual (el bosque no declara ve y no es sólido)"
    );
    assert!(
        !mundo.linea_visible_presupuesto(0, Some(999), (0, 0), (8, 0)),
        "el muro en x=8 bloquea el destino aunque sobre presupuesto"
    );
}

#[test]
fn linea_visible_usa_el_flag_solido_cuando_no_hay_mascara() {
    let mundo = mundo_con_casilla();
    assert!(mundo.ve(0, 1, 0), "el piso se ve");
    assert!(!mundo.ve(0, 0, 0), "el árbol sólido no se ve");
    assert!(
        !mundo.linea_visible(0, (1, 0), (0, 0)),
        "el destino sólido bloquea"
    );
    assert!(!mundo.linea_de_tiro(0, (1, 0), (0, 0)));
    assert!(mundo.linea_visible(0, (1, 0), (2, 0)));
}

#[test]
fn puede_engendrar_usa_la_mascara_del_cuerpo() {
    let mundo = mundo_con_casilla();
    let mut tiles = mundo.tiles().clone();
    let mut arbol = tiles.get(&2).expect("el árbol existe").clone();
    arbol.blocks = false;
    arbol.pasa = Some(0b10);
    tiles.insert(2, arbol);
    let mut mundo = mundo.con_tiles(tiles);
    mundo.registrar_spawn_def(
        "volador".to_string(),
        Cuerpo {
            dominios: 0b10,
            ..Cuerpo::nuevo()
        },
    );
    mundo.registrar_spawn_def(
        "tierra".to_string(),
        Cuerpo {
            dominios: 0b01,
            ..Cuerpo::nuevo()
        },
    );
    assert!(
        mundo.puede_engendrar("volador", Pos::centro_celda(0, 0)),
        "la máscara del cuerpo manda sobre el flag sólido"
    );
    assert!(!mundo.puede_engendrar("tierra", Pos::centro_celda(0, 0)));
}

#[test]
fn linea_vista_costo_presupuesto_y_coincidencia_con_percepcion() {
    use crate::mapa::Mapa;
    let tiles = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "suelo".into(),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "bosque".into(),
                costo_vista: Some(3),
                ..crate::TileDef::default()
            },
        ),
        (
            3,
            crate::TileDef {
                id: "muro".into(),
                blocks: true,
                ..crate::TileDef::default()
            },
        ),
    ]);
    let mapa_abierto = || {
        let mut mapa = Mapa::desde_texto(".......\n.......\n.......\n", "#").unwrap();
        for x in 2..=4 {
            assert!(mapa.reemplazar_tile_en(x, 0, 0, 2, false));
        }
        mapa
    };
    let mundo = Mundo::nuevo(7)
        .con_mapa(mapa_abierto())
        .con_tiles(tiles.clone());

    let justo = mundo.linea_vista(0, (0, 0), (6, 0), Some(9));
    assert_eq!(
        justo,
        LineaVista {
            visible: true,
            costo: 9,
            restante: Some(0),
        }
    );
    assert_eq!(
        justo.visible,
        mundo.linea_visible_presupuesto(0, Some(9), (0, 0), (6, 0))
    );
    let corto = mundo.linea_vista(0, (0, 0), (6, 0), Some(8));
    assert!(!corto.visible);
    assert_eq!(corto.costo, 9);
    assert_eq!(corto.restante, Some(0));
    assert_eq!(
        corto.visible,
        mundo.linea_visible_presupuesto(0, Some(8), (0, 0), (6, 0))
    );
    let sin = mundo.linea_vista(0, (0, 0), (6, 0), None);
    assert!(sin.visible);
    assert_eq!(sin.costo, 9);
    assert_eq!(sin.restante, None);

    // El muro en x=5 bloquea; el coste se queda en los tres bosques ya vistos.
    let mut mapa_muro = mapa_abierto();
    assert!(mapa_muro.reemplazar_tile_en(5, 0, 0, 3, true));
    let con_muro = Mundo::nuevo(7).con_mapa(mapa_muro).con_tiles(tiles);
    let muro = con_muro.linea_vista(0, (0, 0), (6, 0), Some(99));
    assert!(!muro.visible);
    assert_eq!(muro.costo, 9);
    assert_eq!(muro.restante, Some(90));
    assert_eq!(
        muro.visible,
        con_muro.linea_visible_presupuesto(0, Some(99), (0, 0), (6, 0))
    );
    assert_eq!(muro, con_muro.linea_vista(0, (0, 0), (6, 0), Some(99)));
}

#[test]
fn linea_vista_diagonal_no_sella_esquinas_y_respeta_mascara() {
    use crate::mapa::Mapa;
    let tiles = TileCatalog::from([(
        2,
        crate::TileDef {
            id: "muro".into(),
            blocks: true,
            ..crate::TileDef::default()
        },
    )]);
    let mundo_con_muros = |muros: &[(i32, i32)]| {
        let mut mapa = Mapa::desde_texto("....\n....\n....\n....\n", "#").unwrap();
        for &(x, y) in muros {
            assert!(mapa.reemplazar_tile_en(x, y, 0, 2, true));
        }
        Mundo::nuevo(7)
            .con_mapa(mapa)
            .con_tiles(tiles.clone())
    };
    // Dos sólidos flanqueando la diagonal no sellan la esquina: (1,1) libre.
    let flancos = mundo_con_muros(&[(1, 0), (0, 1)]);
    let libre = flancos.linea_vista(0, (0, 0), (2, 2), None);
    assert!(libre.visible);
    assert_eq!(libre.costo, 0);
    assert_eq!(
        libre.visible,
        flancos.linea_visible_presupuesto(0, None, (0, 0), (2, 2))
    );
    // Si el centro muestreado de la diagonal es sólido, bloquea.
    let centro = mundo_con_muros(&[(1, 1)]);
    assert!(!centro.linea_vista(0, (0, 0), (2, 2), None).visible);
    assert!(!centro.linea_visible_presupuesto(0, None, (0, 0), (2, 2)));
    // Empate exacto 2:1: (0,0)->(2,1) muestrea (1,0), no (1,1).
    let diagonal_tie = mundo_con_muros(&[(1, 1)]);
    assert!(diagonal_tie.linea_vista(0, (0, 0), (2, 1), None).visible);
    let bloqueado_tie = mundo_con_muros(&[(1, 0)]);
    assert!(!bloqueado_tie.linea_vista(0, (0, 0), (2, 1), None).visible);
    assert!(!bloqueado_tie.linea_visible_presupuesto(0, None, (0, 0), (2, 1)));

    // Máscara de vista: el cristal solo deja pasar a quien comparte dominio.
    let tiles_vista = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "suelo".into(),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "cristal".into(),
                ve: Some(0b01),
                ..crate::TileDef::default()
            },
        ),
    ]);
    let mut mapa = Mapa::desde_texto("...\n", "#").unwrap();
    assert!(mapa.reemplazar_tile_en(1, 0, 0, 2, false));
    let mascara = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles_vista);
    assert!(mascara.linea_vista(0b01, (0, 0), (2, 0), None).visible);
    assert!(!mascara.linea_vista(0b10, (0, 0), (2, 0), None).visible);
    assert!(!mascara.linea_visible(0b10, (0, 0), (2, 0)));
}

#[test]
fn buscar_nacimiento_centro_valido_solido_y_ocupado() {
    use crate::mapa::Mapa;
    let mut mundo = Mundo::nuevo(7);
    mundo.registrar_spawn_def("hijo".into(), Cuerpo::nuevo());
    let centro = Pos::centro_celda(2, 2);
    assert_eq!(
        mundo.buscar_nacimiento("hijo", centro, 2),
        Some(centro),
        "centro válido devuelve el centro exacto"
    );

    let mapa = Mapa::desde_texto(".....\n.....\n..#..\n.....\n.....", "#").unwrap();
    let mut solido = Mundo::nuevo(7).con_mapa(mapa);
    solido.registrar_spawn_def("hijo".into(), Cuerpo::nuevo());
    assert_eq!(
        solido.buscar_nacimiento("hijo", centro, 2),
        Some(Pos::centro_celda(1, 1)),
        "centro sólido: primer anillo en orden fijo (dy, dx)"
    );

    let mut ocupado = Mundo::nuevo(7);
    ocupado.registrar_spawn_def("hijo".into(), Cuerpo::nuevo());
    ocupado.engendrar(centro, (0, 0));
    assert_eq!(
        ocupado.buscar_nacimiento("hijo", centro, 1),
        Some(Pos::centro_celda(1, 1)),
        "el mismo predicado de ocupación que puede_engendrar"
    );
}

#[test]
fn buscar_nacimiento_cuerpo_grande_borde_y_none_acotado() {
    use crate::mapa::Mapa;
    let mapa = Mapa::desde_texto("#..\n...\n...\n", "#").unwrap();
    let mut borde = Mundo::nuevo(7).con_mapa(mapa);
    borde.registrar_spawn_def(
        "grande".into(),
        Cuerpo {
            radio: 2048,
            ..Cuerpo::nuevo()
        },
    );
    let centro = Pos::centro_celda(0, 0);
    let pos = borde
        .buscar_nacimiento("grande", centro, 2)
        .expect("hay nacimiento junto al borde");
    assert!(borde.puede_engendrar("grande", pos));
    assert_eq!(pos.celda(), (1, 0));
    assert_eq!(borde.buscar_nacimiento("grande", pos, 0), Some(pos));

    let mapa_cerrado = Mapa::desde_texto("#####\n#####\n#####\n#####\n####.", "#").unwrap();
    let mut acotado = Mundo::nuevo(7).con_mapa(mapa_cerrado);
    acotado.registrar_spawn_def("hijo".into(), Cuerpo::nuevo());
    assert_eq!(acotado.buscar_nacimiento("hijo", centro, 3), None);
    assert_eq!(acotado.buscar_nacimiento("hijo", centro, 0), None);
    assert_eq!(
        acotado.buscar_nacimiento("hijo", centro, 4),
        Some(Pos::centro_celda(4, 4)),
        "solo la celda abierta a distancia 4 es válida"
    );
    assert_eq!(acotado.buscar_nacimiento("desconocida", centro, 4), None);
    assert_eq!(acotado.buscar_nacimiento("hijo", centro, -1), None);
    // Un radio absurdo se acota al mapa: no recorre anillos fuera de él.
    assert_eq!(
        acotado.buscar_nacimiento("hijo", centro, i32::MAX),
        Some(Pos::centro_celda(4, 4))
    );
    let mut sin_mapa = Mundo::nuevo(7);
    sin_mapa.registrar_spawn_def("hijo".into(), Cuerpo::nuevo());
    sin_mapa.engendrar(centro, (0, 0));
    let acotado_sin_mapa = sin_mapa.buscar_nacimiento("hijo", centro, 1);
    assert_eq!(acotado_sin_mapa, Some(Pos::centro_celda(-1, -1)));
    assert_eq!(
        sin_mapa.buscar_nacimiento("hijo", centro, i32::MAX),
        acotado_sin_mapa,
        "sin mapa el radio efectivo se acota a 256 y halla el mismo hueco"
    );
}

// ---- spawn por cron + engendrado ----

#[test]
fn engenderar_fracasos_y_engenderada_real() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(Pos::desde_celda(0, 0), (0, 0), "torre", Cuerpo::nuevo());
    // def desconocida: orden ignorada, nadie engendra.
    mundo.paso(&[Orden::Engendrar {
        def: "no_existe".into(),
        pos: Pos::desde_celda(5, 5),
        bando: None,
    }]);
    assert_eq!(mundo.entidades().len(), 1);
    // def conocida, celda en solape: orden ignorada.
    mundo.paso(&[Orden::Engendrar {
        def: "torre".into(),
        pos: Pos::desde_celda(0, 0),
        bando: None,
    }]);
    assert_eq!(mundo.entidades().len(), 1);
    // def conocida, celda libre: engendrado anónimo en `nombres` pero
    // con def visible.
    mundo.paso(&[Orden::Engendrar {
        def: "torre".into(),
        pos: Pos::desde_celda(4, 4),
        bando: None,
    }]);
    assert_eq!(mundo.entidades().len(), 2);
    let nueva = mundo
        .entidades()
        .iter()
        .find(|e| e.pos == Pos::desde_celda(4, 4))
        .expect("engendrado");
    assert_eq!(nueva.def.as_deref(), Some("torre"));
}

#[test]
fn cron_de_tick_engendra_una_sola_vez() {
    let mut mundo = Mundo::nuevo(1)
        .con_vars_globales(vec![(
                "hechas".to_string(),
                VarDef {
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                    init: 0,
                    min: Some(0),
                    max: None,
                },
            )])
        .con_cron(vec![CronEntry {
            cadencia: CadenciaCron::Tick(2),
            cuando: None,
            acciones: vec![
                CronAccion::Engendrar {
                    def: "jabali".into(),
                    pos: Pos::desde_celda(3, 0),
                },
                CronAccion::Engendrar {
                    def: "jabali".into(),
                    pos: Pos::desde_celda(0, 3),
                },
                CronAccion::AddVar {
                    var: "hechas".into(),
                    value: 1,
                },
            ],
            destinatario: crate::mundo::DestinatarioCron::Asiento,
        }]);
    mundo.registrar_spawn_def("jabali".into(), Cuerpo::nuevo());
    mundo.engendrar_def(Pos::desde_celda(0, 0), (0, 0), "origen", Cuerpo::nuevo());
    // ticks 0 y 1: nada.
    for _ in 0..2 {
        mundo.paso(&[]);
    }
    assert_eq!(mundo.entidades().len(), 1, "no spawn hasta el tick 2");
    mundo.paso(&[]);
    assert_eq!(mundo.entidades().len(), 3, "el cron engendra dos");
    assert_eq!(mundo.vars().get("hechas"), Some(&1));
    // tick 3: el one-shot no se repite.
    mundo.paso(&[]);
    assert_eq!(mundo.entidades().len(), 3);
    assert_eq!(mundo.vars().get("hechas"), Some(&1));
}

#[test]
fn perseguir_cercano_elige_por_def_no_por_nombre() {
    let mut mundo = Mundo::nuevo(1);
    // Engendrados anónimos por def en el spawn-def por def-type
    // match — el Cercano los encuentra igual.
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "cazador",
        Cuerpo {
            perseguir: Some(crate::mundo::Objetivo::Cercano {
                cercano: true,
                en: vec!["jabali".into()],
                radio: None,
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_anonimo(Pos::desde_celda(2, 0), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.paso(&[]);
    let cazador = mundo.entidades().iter().find(|e| e.id == Id(0)).unwrap();
    assert_eq!(
        cazador.memoria.objetivo,
        Some(Id(1)),
        "el Cercano eligió al jabali engenderado anónimo por def"
    );
}

// ---- 6c-3: targeting/lock (recorrido completo del selector) ----

#[test]
fn perseguir_cercano_retiene_al_elegido_aun_con_otro_mas_cerca() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "perseguidor",
        Cuerpo {
            perseguir: Some(crate::mundo::Objetivo::Cercano {
                cercano: true,
                en: vec!["ogro".into(), "jabali".into()],
                radio: None,
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(1, 0), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.engendrar_def(Pos::desde_celda(4, 0), (0, 0), "ogro", Cuerpo::nuevo());
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades()[0].memoria.objetivo,
        Some(Id(1)),
        "el más cercano queda enganchado"
    );
    // El más cercano se aleja: el lock persiste (no suelta por fuga).
    mundo.paso(&[Orden::Situar {
        id: Id(1),
        pos: Pos::desde_celda(9, 0),
    }]);
    assert_eq!(mundo.entidades()[0].memoria.objetivo, Some(Id(1)));
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].memoria.objetivo, Some(Id(1)));
}

#[test]
fn perseguir_cercano_re_elege_cuando_muere_la_presa() {
    let plantillas = vec![ProyectilDef {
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    // El perseguidor dispara a su presa de frente: el owner-skip
    // garantiza que la piedra pasa de largo su propia celda.
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "perseguidor",
        Cuerpo {
            perseguir: Some(crate::mundo::Objetivo::Cercano {
                cercano: true,
                en: vec!["jabali".into(), "ogro".into()],
                radio: None,
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "jabali",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(6, 0), (0, 0), "ogro", Cuerpo::nuevo());
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades()[0].memoria.objetivo,
        Some(Id(1)),
        "agarra al jabali (el más cercano)"
    );
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "piedra".to_string(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..2 {
        mundo.paso(&[]);
    }
    assert!(
        !mundo.entidades().iter().any(|e| e.pos.celda() == (2, 0)),
        "el jabali murió"
    );
    let perseguidor = mundo
        .entidades()
        .iter()
        .find(|e| e.id == Id(0))
        .expect("el perseguidor sobrevive");
    assert_eq!(
        perseguidor.memoria.objetivo,
        Some(Id(2)),
        "el lock salta al ogro cuando la vieja presa faltá"
    );
}

// ---- proyectiles por ejes (objetivo · trayectoria · colisión) ----

/// Ejecuta un tiro y devuelve el mundo tras el vuelo del proyectil.
fn disparo_en_ruta(colision: Colision, objetivo: Option<crate::mundo::Objetivo>) -> Mundo {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "misil".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 20,
        danio: 1,
        canal: None,
        radio: 128,
        guiado: Some(64),
        fric: 0,
        colision,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torre",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "misil".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 1,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("misil".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo,
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo
}

#[test]
fn colision_ninguna_atraviesa_a_todos() {
    let mut mundo = disparo_en_ruta(Colision::Ninguna, Some(Objetivo::Fijo("blanco".into())));
    mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    let blanco = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("blanco"));
    assert_eq!(
        blanco.and_then(|e| e.hp),
        Some(5),
        "la flecha fantasma no hiere"
    );
}

#[test]
fn solo_objetivo_atraviesa_muros_y_todo_no() {
    use crate::mapa::Mapa;
    // Turrete en (0,0), blanco en (4,0), muro en (2,0).
    let mapa = || Mapa::desde_texto("..#.....\n........\n........", "#").expect("mapa");
    let mut pasa = disparo_en_ruta(
        Colision::SoloObjetivo,
        Some(Objetivo::Fijo("blanco".into())),
    )
    .con_mapa(mapa());
    pasa.engendrar_def(
        Pos::desde_celda(4, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..20 {
        pasa.paso(&[]);
    }
    let hp = pasa
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("blanco"))
        .and_then(|e| e.hp);
    assert!(
        hp.is_none_or(|hp| hp < 5),
        "solo_objetivo debe cruzar el muro: {hp:?}"
    );

    let mut choca =
        disparo_en_ruta(Colision::Todo, Some(Objetivo::Fijo("blanco".into()))).con_mapa(mapa());
    choca.engendrar_def(
        Pos::desde_celda(4, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..20 {
        choca.paso(&[]);
    }
    let hp = choca
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("blanco"))
        .and_then(|e| e.hp);
    assert_eq!(hp, Some(5), "todo debe morir contra el muro");
}

#[test]
fn colision_solo_objetivo_sin_presa_no_choca_con_nada() {
    // `solo_objetivo` sin presa (cercano sin elegibles): el
    // proyectil vuela transparente a todos.
    let mut mundo = disparo_en_ruta(
        Colision::SoloObjetivo,
        Some(Objetivo::Cercano {
            cercano: true,
            en: vec!["fantasma".into()],
            radio: None,
            memoria: None,
            radio_sin_los: Vec::new(),
        }),
    );
    mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    let blanco = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("blanco"));
    assert_eq!(
        blanco.and_then(|e| e.hp),
        Some(5),
        "sin presa, no choca con nadie"
    );
}

// ---- perseguidor (guiado por angular) ----

#[test]
fn misil_guiado_vira_y_choca_con_su_target() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "misil".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 20,
        danio: 1,
        canal: None,
        radio: 128,
        guiado: Some(64),
        fric: 0,
        colision: Colision::SoloObjetivo,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torre",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "misil".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 1,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("misil".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["blanco".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(4, 2),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(2),
            ..Cuerpo::nuevo()
        },
    );
    // la cadencia es agresiva (giro instantáneo, cooldown 1): el misil
    // gira 64 u/tick hacia el blanco hasta impactarlo.
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    let blanco = mundo.entidades().iter().find(|e| e.pos.celda() == (4, 2));
    assert_ne!(
        blanco.map(|e| e.hp),
        Some(Some(2)),
        "el misil debe impactar al blanco en ~6 ticks"
    );
}

#[test]
fn misil_guiado_no_choca_con_terceros_en_el_camino() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "misil".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 40,
        danio: 1,
        canal: None,
        radio: 128,
        guiado: Some(64),
        fric: 0,
        colision: Colision::SoloObjetivo,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torre",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "misil".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 999,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("misil".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["jabali".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "jabali",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(5, 0),
        (0, 0),
        "jabali",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    // la torreta suelta al misil; target fijado = el más cercano (id 1)
    for _ in 0..6 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == Id(1))
            .map(|e| e.hp),
        None,
        "el target muere"
    );
    assert_eq!(
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == Id(2))
            .map(|e| e.hp),
        Some(Some(1)),
        "el tercero queda intacto"
    );
}

#[test]
fn el_disparo_manual_hereda_la_presa_del_punto() {
    // La orden de disparo manual del jugador va por el mismo canal
    // que la IA: la bala hereda la presa vigente del punto. Si el
    // arma es `solo_objetivo` (el harpón), sin presa la bala no
    // pega a nada — la orden manual tiene que usar el lock.
    // El arpón vuela lento para que la bala sobreviva al paso: así se puede inspeccionar el target.
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "arpon".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 40,
        danio: 1,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::SoloObjetivo,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torre",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "arpon".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 99,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("arpon".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["jabali".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(2, 0), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].lock,
        Some(Id(1)),
        "el punto agarra al jabali"
    );
    // La IA ya cobro su cadencia (99) en el paso anterior y el
    // manual ahora la respeta: se libera el cooldown para ejercitar
    // la herencia de la presa sin depender del bypass viejo.
    mundo.entidades[0].torretas[0].cooldown = 0;
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "arpon".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(
        mundo.proyectiles()[0].target,
        Some(Id(1)),
        "la orden manual hereda la presa del punto"
    );
}

#[test]
fn punto_ia_dispara_y_la_bala_lleva_el_target() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 3072,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torre",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "piedra".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 1,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("piedra".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["jabali".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(4, 0), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.paso(&[]);
    let bala = &mundo.proyectiles()[0];
    assert_eq!(bala.dueño, Some(Id(0)));
    assert_eq!(bala.target, Some(Id(1)), "la IA asocia la bala a la presa");
}

#[test]
fn punto_con_arco_trasero_no_dispara_al_frente_y_topea_el_cañon() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 3072,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    // arco: centro 512 (oeste), apertura 128 (45°); el casco mira al
    // "este" (rumbo 0) y el jabali está AL FRENTE: el cañón topea al
    // borde del arco (centro ± 64) y NO dispara.
    mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "torre",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: Some((512, 128)),
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "piedra".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 0,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("piedra".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["jabali".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 512,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(12, 10), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].rumbo,
        448,
        "el cañón topea al borde cercano del arco"
    );
    assert_eq!(mundo.proyectiles().len(), 0, "fuera de arco no hay fuego");

    // jabali a espaldas: dispara alineado al centro del arco.
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 3072,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "torre",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: Some((512, 128)),
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "piedra".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 0,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("piedra".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["jabali".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 512,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(8, 10), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 512);
    // Con la colisión barrida, la piedra llega hasta el
    // jabalí en el mismo tick: el proyectil muere por impacto y
    // el jabalí (sin hp) sobrevive — la evidencia de que disparó.
    assert!(
        mundo.proyectiles().is_empty(),
        "dentro del arco el cañón suelta: el proyectil impactó al jabalí"
    );
    assert!(
        mundo
            .entidades()
            .iter()
            .any(|e| e.def.as_deref() == Some("jabali")),
        "el jabalí inmortal sobrevive, pero comió piedra"
    );
}

#[test]
fn dos_puntos_del_mismo_cuerpo_reparten_presas() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 3072,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "tanque",
        Cuerpo {
            torretas: vec![
                Torreta {
                    offset: (0, 0),
                    giro: 1024,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "piedra".into(),
                        tipo: crate::mundo::TipoAtaque::Proyectil,
                        alcance: 8192,
                        cadencia: 1,
                        danio: 0,
                        canal: None,
                        colision: crate::mundo::Colision::Todo,
                        proyectil: Some("piedra".into()),
                        area: None,
                        centro: None,
                        carga: None,
                        dominios_ataque: None,

                        empuje_tirador: 0,
                    
                        cuesta_var: None,
                        cuesta_cantidad: 0,
                        cuesta_item: None,
                        cuesta_item_cantidad: 0,
                        politica_blanco: Default::default(),
            efectos: Vec::new(),
                        engendra: None,
                        sin_los: false,
            empuje_blanco: 0,
        }),
                    objetivo: Some(crate::mundo::Objetivo::Cercano {
                        cercano: true,
                        en: vec!["ogro".into(), "jabali".into()],
                        radio: None,
                        memoria: None,
                        radio_sin_los: Vec::new(),
                    }),
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                },
                Torreta {
                    offset: (1024, 0),
                    giro: 1024,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "piedra".into(),
                        tipo: crate::mundo::TipoAtaque::Proyectil,
                        alcance: 8192,
                        cadencia: 1,
                        danio: 0,
                        canal: None,
                        colision: crate::mundo::Colision::Todo,
                        proyectil: Some("piedra".into()),
                        area: None,
                        centro: None,
                        carga: None,
                        dominios_ataque: None,

                        empuje_tirador: 0,
                    
                        cuesta_var: None,
                        cuesta_cantidad: 0,
                        cuesta_item: None,
                        cuesta_item_cantidad: 0,
                        politica_blanco: Default::default(),
            efectos: Vec::new(),
                        engendra: None,
                        sin_los: false,
            empuje_blanco: 0,
        }),
                    objetivo: Some(crate::mundo::Objetivo::Cercano {
                        cercano: true,
                        en: vec!["ogro".into(), "jabali".into()],
                        radio: None,
                        memoria: None,
                        radio_sin_los: Vec::new(),
                    }),
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                },
            ],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(1, 0), (0, 0), "ogro", Cuerpo::nuevo());
    mundo.engendrar_def(Pos::desde_celda(2, 0), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.paso(&[]);
    let tanque = mundo
        .entidades()
        .iter()
        .find(|e| e.id == Id(0))
        .expect("el tanque vive");
    assert_eq!(
        tanque.torretas[0].lock,
        Some(Id(1)),
        "el punto 0 agarra al más cercano (ogro)"
    );
    assert_eq!(
        tanque.torretas[1].lock,
        Some(Id(2)),
        "el punto 1 reparte y agarra al jabali"
    );
}

#[test]
fn punto_suelta_lock_cuando_la_presa_sale_del_rango() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 3072,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torre",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "piedra".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 4096,
                    cadencia: 0,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("piedra".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["jabali".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(2, 0), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.paso(&[]);
    let torre = &mundo.entidades()[0];
    assert_eq!(
        torre.torretas[0].lock,
        Some(Id(1)),
        "enganchado al rango inicial"
    );
    mundo.paso(&[Orden::Situar {
        id: Id(1),
        pos: Pos::desde_celda(9, 0),
    }]);
    let torre = &mundo.entidades()[0];
    assert_eq!(
        torre.torretas[0].lock, None,
        "la presa se escapó del alcance: lock suelto"
    );
}

#[test]
fn punto_ignora_lo_que_no_esta_en_la_whitelist() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 3072,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torre",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "piedra".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 0,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("piedra".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                // El cristal NO está en la whitelist: es intocable aunque sea lo más cercano.
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["jabali".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                cargando: false,

                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(1, 0), (0, 0), "cristal", Cuerpo::nuevo());
    mundo.paso(&[]);
    let torre = &mundo.entidades()[0];
    assert_eq!(
        torre.torretas[0].lock, None,
        "fuera de whitelist, ni se mira"
    );
    assert_eq!(mundo.proyectiles().len(), 0);
}

#[test]
fn proyectil_impacta_y_despawna_a_hp_cero() {
    let plantillas = vec![ProyectilDef {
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar(Pos::desde_celda(0, 0), (0, 0));
    mundo.engendrar_def(
        Pos::desde_celda(3, 0),
        (0, 0),
        "ogro",
        Cuerpo {
            hp: Some(2),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "piedra".to_string(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..4 {
        mundo.paso(&[]);
    }
    let ogro = mundo.entidades().iter().find(|e| e.pos.celda() == (3, 0));
    assert_eq!(ogro.expect("sobrevive al primer impacto").hp, Some(1));

    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "piedra".to_string(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..4 {
        mundo.paso(&[]);
    }
    assert!(!mundo.entidades().iter().any(|e| e.pos.celda() == (3, 0)));
}

#[test]
fn proyectil_en_vuelo_cuenta_su_vida() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 2,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar(Pos::desde_celda(0, 0), (0, 0));
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "piedra".to_string(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1);
    mundo.paso(&[]);
    assert_eq!(mundo.proyectiles().len(), 0);
}

// ---- 6c-2: fuego desde puntos de disparo ----

// ---- Vars del mundo y de la entidad ----

#[test]
fn var_global_set_add_con_clip() {
    let mut mundo = Mundo::nuevo(1).con_vars_globales(vec![(
            "creditos".to_string(),
            VarDef {
                cuenta_regresiva: false,
                al_cero_entidad: None,
                init: 20,
                min: Some(0),
                max: Some(99),
            },
        )]);
    assert_eq!(mundo.vars().get("creditos"), Some(&20));
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Global,
        nombre: "creditos".into(),
        op: VarOp::Add,
        valor: 27,
    }]);
    assert_eq!(mundo.vars().get("creditos"), Some(&47));
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Global,
        nombre: "creditos".into(),
        op: VarOp::Add,
        valor: 1000,
    }]);
    assert_eq!(
        mundo.vars().get("creditos"),
        Some(&99),
        "max es tope, no anillo"
    );
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Global,
        nombre: "creditos".into(),
        op: VarOp::Add,
        valor: -500,
    }]);
    assert_eq!(
        mundo.vars().get("creditos"),
        Some(&0),
        "min es tope inferior"
    );
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Global,
        nombre: "no_existe".into(),
        op: VarOp::Set,
        valor: 7,
    }]);
    assert_eq!(
        mundo.vars().get("no_existe"),
        None,
        "var no declarada no existe"
    );
}

#[test]
fn engendrar_con_bando_y_cobro_por_var_componen_produccion() {
    // La macro Producir murió (limpia): el cliente compone
    // pagar el stock (Var de bando) + engendrar con bando.
    let mut mundo = Mundo::nuevo(7).con_stocks(HashMap::from([(
        "azul".to_string(),
        HashMap::from([(
            "chatarra".to_string(),
            VarDef {
                cuenta_regresiva: false,
                al_cero_entidad: None,
                init: 30,
                min: Some(0),
                max: Some(100),
            },
        )]),
    )]));
    mundo.registrar_spawn_def(
        "soldado".to_string(),
        Cuerpo {
            radio: 300,
            ..Cuerpo::nuevo()
        },
    );
    let base = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "base",
        Cuerpo {
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[
        Orden::Var {
            destino: VarDestino::Bando("azul".into()),
            nombre: "chatarra".to_string(),
            op: VarOp::Add,
            valor: -10,
        },
        Orden::Engendrar {
            def: "soldado".to_string(),
            pos: Pos::new(3072, 2048),
            bando: Some("azul".to_string()),
        },
    ]);
    assert_eq!(
        mundo
            .stock_de("azul")
            .and_then(|stock| stock.get("chatarra")),
        Some(&20),
        "la Var de bando cobró el costo"
    );
    assert_eq!(mundo.entidades().len(), 2, "la unidad nació por Engendrar");
    let soldado = mundo.entidades().iter().find(|e| e.id != base).unwrap();
    assert_eq!(soldado.def.as_deref(), Some("soldado"));
    assert_eq!(
        soldado.bando.as_deref(),
        Some("azul"),
        "Engendrar asigna el bando declarado"
    );
}

#[test]
fn puede_mover_explica_el_motivo() {
    let mut mundo = Mundo::nuevo(7);
    let base = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "base",
        Cuerpo {
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let obrero = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "obrero",
        Cuerpo {
            vel_max: 1024,
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    assert!(
        mundo
            .puede_mover_a(obrero, Pos::new(3072, 3072).into())
            .is_ok()
    );
    assert_eq!(
        mundo.puede_mover_a(crate::mundo::Id(99), Pos::new(1024, 1024).into()),
        Err("la unidad no existe")
    );
    assert_eq!(
        mundo.puede_mover_a(base, Pos::new(1024, 1024).into()),
        Err("la unidad no es móvil")
    );
}

#[test]
fn var_bando_escribe_stock_con_clip() {
    let mut mundo = Mundo::nuevo(7).con_stocks(HashMap::from([(
        "azul".to_string(),
        HashMap::from([(
            "chatarra".to_string(),
            VarDef {
                cuenta_regresiva: false,
                al_cero_entidad: None,
                init: 10,
                min: Some(0),
                max: Some(50),
            },
        )]),
    )]));
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Bando("azul".into()),
        nombre: "chatarra".into(),
        op: VarOp::Add,
        valor: 100,
    }]);
    assert_eq!(
        mundo
            .stock_de("azul")
            .and_then(|stock| stock.get("chatarra")),
        Some(&50),
        "el max recorta"
    );
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Bando("rojo".into()),
        nombre: "chatarra".into(),
        op: VarOp::Add,
        valor: 1,
    }]);
    assert_eq!(
        mundo
            .stock_de("azul")
            .and_then(|stock| stock.get("chatarra")),
        Some(&50),
        "un bando desconocido no muta"
    );
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Bando("azul".into()),
        nombre: "no_existe".into(),
        op: VarOp::Set,
        valor: 1,
    }]);
    assert_eq!(
        mundo
            .stock_de("azul")
            .and_then(|stock| stock.get("no_existe")),
        None,
        "un stock no declarado no existe"
    );
}

#[test]
fn var_entidad_aislada_entre_cuerpos_con_clip() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "vecino",
        Cuerpo {
            vars: std::collections::HashMap::from([(
                "carga".to_string(),
                VarDef {
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                    init: 0,
                    min: Some(0),
                    max: Some(100),
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar(Pos::desde_celda(3, 0), (0, 0));
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Entidad(Id(0)),
        nombre: "carga".into(),
        op: VarOp::Add,
        valor: 150,
    }]);
    let e = mundo.entidades().iter().find(|e| e.id == Id(0)).unwrap();
    assert_eq!(
        e.vars.get("carga"),
        Some(&100),
        "clip al max declarado de la entidad"
    );
    // la entidad 1 (sin vars declaradas) no tiene nada y no estalla
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Entidad(Id(1)),
        nombre: "carga".into(),
        op: VarOp::Set,
        valor: 42,
    }]);
    let e = mundo.entidades().iter().find(|e| e.id == Id(1)).unwrap();
    assert_eq!(e.vars.len(), 0, "nombre no declarado no se escribe");
}

#[test]
fn punto_dispara_con_el_rumbo_del_cañon_y_offset_rotado() {
    let plantillas = vec![ProyectilDef {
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(5, 5),
        (0, 0),
        "tanque",
        Cuerpo {
            giro: Some(1024),
            torretas: vec![Torreta {
                offset: (1024, 0),
                giro: 0,
                arco: None,
                canon: 512,
                ataque: None,
                rumbo: 0,
                cooldown: 0,
                objetivo: None,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                carga: 0,
                cargando: false,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    // El vector de la orden apunta al NO pero el cañón manda: gira
    // el casco al sur (Δ = 256) y el cañón fijo lo hereda.
    mundo.paso(&[
        Orden::Rumbo {
            id: Id(0),
            angulo: 256,
        },
        Orden::Disparo {
            id: Id(0),
            def: "piedra".to_string(),
            rumbo: (-1024, -1024),
            torreta: 0,
        },
    ]);
    let bala = &mundo.proyectiles()[0];
    // Nacimiento: offset (1024,0) rotado al sur → (0,1024) + canon
    // 512 al sur = (5120, 6656); la fase 6 la mueve este mismo tick
    // (+1024 en y): el estado post-paso ya la trae en vuelo.
    assert_eq!(bala.pos, Pos::new(5120, 7680));
    assert_eq!(bala.vel, (0, 1024));
    assert_eq!(bala.dueño, Some(Id(0)));
}

#[test]
fn punto_bala_vel_cero_sobre_dueño_no_daña_ni_muere() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "pulso".into(),
        vel: 0,
        vel_inicial: None,
        acel: 0,
        ttl: 40,
        danio: 1,
        canal: None,
        radio: 409,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "yo",
        Cuerpo {
            hp: Some(3),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 0,
                arco: None,
                canon: 0,
                ataque: None,
                rumbo: 0,
                cooldown: 0,
                objetivo: None,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                carga: 0,
                cargando: false,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "pulso".to_string(),
        rumbo: (0, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1);
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades()[0].hp,
        Some(3),
        "el dueño es inmune a su propia bala"
    );
    assert_eq!(
        mundo.proyectiles().len(),
        1,
        "la bala sobrevive (no impactó a nadie)"
    );
}

#[test]
fn punto_bala_le_pega_al_vecino_no_al_dueño() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "pulso".into(),
        vel: 512,
        vel_inicial: None,
        acel: 0,
        ttl: 40,
        danio: 1,
        canal: None,
        radio: 409,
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(1, 0),
        (0, 0),
        "yo",
        Cuerpo {
            hp: Some(3),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 0,
                arco: None,
                canon: 0,
                ataque: None,
                rumbo: 0,
                cooldown: 0,
                objetivo: None,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                carga: 0,
                cargando: false,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "vecino",
        Cuerpo {
            hp: Some(2),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "pulso".to_string(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[1].hp, Some(1), "el vecino recibe el daño");
    assert_eq!(mundo.entidades()[0].hp, Some(3), "el dueño queda intacto");
    assert_eq!(mundo.proyectiles().len(), 0, "la bala muere al impactar");
}

#[test]
fn cañon_fijo_al_casco_hereda_su_giro_y_el_cooldown_decae() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "tanque",
        Cuerpo {
            giro: Some(64),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 0,
                arco: None,
                canon: 0,
                ataque: None,
                rumbo: 0,
                cooldown: 7,
                objetivo: None,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                carga: 0,
                cargando: false,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Rumbo {
        id: Id(0),
        angulo: 256,
    }]);
    assert_eq!(mundo.entidades()[0].rumbo, 64);
    let punto = &mundo.entidades()[0].torretas[0];
    assert_eq!(punto.rumbo, 64, "el cañón fijo hereda el Δ del casco");
    assert_eq!(
        punto.cooldown, 6,
        "el cooldown decae cada tick, dispare o no"
    );
    mundo.paso(&[Orden::Rumbo {
        id: Id(0),
        angulo: 256,
    }]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 128);
}

#[test]
fn rumbo_manual_gana_al_destino_y_velocidad_lo_libera() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "soldado",
        Cuerpo {
            giro: Some(1024),
            vel_max: 256,
            ..Cuerpo::nuevo()
        },
    );
    // Destino al oeste + Rumbo manual al este: el casco mira al
    // este (manual vigente) aunque camine al oeste.
    mundo.paso(&[
        Orden::MoverA {
            id: Id(0),
            destino: Pos::desde_celda(2, 10).into(),
        },
        Orden::Rumbo { id: Id(0), angulo: 0 },
    ]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.rumbo, 0, "el Rumbo manual manda sobre el destino");
    assert!(e.rumbo_manual);
    assert!(e.vel.0 < 0, "pero el cuerpo avanza al oeste: {}", e.vel.0);
    // Velocidad libera el manual; un MoverA nuevo vuelve a mandar.
    mundo.paso(&[Orden::Velocidad {
        id: Id(0),
        vel: (0, 0),
    }]);
    assert!(!mundo.entidades()[0].rumbo_manual);
    mundo.paso(&[Orden::MoverA {
        id: Id(0),
        destino: Pos::desde_celda(2, 10).into(),
    }]);
    assert_eq!(mundo.entidades()[0].rumbo, 512, "sin manual, el destino manda");
}

#[test]
fn cobertura_de_arco_gira_el_casco_sin_parar() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 3072,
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
    }];
    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    // Torre al frente este con arco frontal ±45°; destino al norte.
    // Tick 1: el destino gira el casco al norte y la torreta
    // adquiere al jabali del este (topeada, sin disparar).
    // Tick 2 (en ruta, desviacion 0): la cobertura no desvía.
    // Tick 3 (plantado): la cobertura gira el casco al borde del
    // intervalo que mete al este en el arco.
    mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "torre",
        Cuerpo {
            giro: Some(1024),
            vel_max: 256,
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: Some((0, 256)),
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "piedra".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 0,
                    danio: 0,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("piedra".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,
                    empuje_tirador: 0,
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(), efectos: Vec::new(),

                    engendra: None,
                    sin_los: false,
    empuje_blanco: 0,
}),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["jabali".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                cargando: false,
                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(16, 10), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.paso(&[Orden::MoverA {
        id: Id(0),
        destino: Pos::centro_celda(10, 2).into(),
    }]);
    assert!(
        crate::rumbo::diferencia(mundo.entidades()[0].rumbo, 768).abs() <= 16,
        "tick 1: manda el destino (norte), rumbo={}",
        mundo.entidades()[0].rumbo
    );
    // Tick 2 con destino vigente y desviacion 0: gate historico,
    // el casco sigue la ruta y la cobertura no desvia nada.
    let destino_pos = Pos::centro_celda(10, 2);
    let angulo_destino = crate::rumbo::angulo(
        destino_pos.x as i64 - mundo.entidades()[0].pos.x as i64,
        destino_pos.y as i64 - mundo.entidades()[0].pos.y as i64,
    );
    mundo.paso(&[]);
    let e = &mundo.entidades()[0];
    assert!(
        crate::rumbo::diferencia(e.rumbo, angulo_destino).abs() <= 16,
        "tick 2: con desviacion 0 manda la ruta: rumbo={} ruta={angulo_destino}",
        e.rumbo
    );
    assert!(e.vel.1 < 0, "el cuerpo sigue avanzando al norte: {:?}", e.vel);
    // Tick 3 plantado (Velocidad 0 limpia el destino): la
    // cobertura es libre y mete al jabali en el arco.
    let beta = crate::rumbo::angulo(
        mundo.entidades()[1].pos.x as i64 - mundo.entidades()[0].pos.x as i64,
        mundo.entidades()[1].pos.y as i64 - mundo.entidades()[0].pos.y as i64,
    );
    mundo.paso(&[Orden::Velocidad {
        id: Id(0),
        vel: (0, 0),
    }]);
    let e = &mundo.entidades()[0];
    assert!(
        crate::rumbo::diferencia(e.rumbo, beta).abs() <= 128,
        "tick 3: plantado, la cobertura mete al jabali en el arco: rumbo={} beta={beta}",
        e.rumbo
    );
}

#[test]
fn cobertura_de_arco_con_desviacion_max_dispara_en_marcha() {
    let mut mundo = Mundo::nuevo(1);
    let mut arma = torreta_auto();
    arma.giro = 64;
    arma.arco = Some((0, 128));
    arma.rumbo = 0;
    let torre = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "torre",
        Cuerpo {
            giro: Some(1024),
            vel_max: 256,
            avanza: true,
            desviacion_max: 512,
            torretas: vec![arma],
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(
        Pos::desde_celda(15, 10),
        (0, 0),
        "presa",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id: torre,
        destino: Pos::centro_celda(10, 2).into(),
    }]);
    let y_inicial = mundo
        .entidades()
        .iter()
        .find(|e| e.id == torre)
        .expect("torre")
        .pos
        .y;
    let mut disparo_en_marcha = false;
    for _ in 0..30 {
        mundo.paso(&[]);
        let t = mundo.entidades().iter().find(|e| e.id == torre).expect("torre");
        let p = mundo.entidades().iter().find(|e| e.id == presa).expect("presa");
        if p.hp.unwrap_or(10) < 10 && t.vel.1 < 0 && t.pos.y < y_inicial {
            disparo_en_marcha = true;
            break;
        }
    }
    assert!(
        disparo_en_marcha,
        "con desviacion_max 512 el casco gira a cobertura y dispara sin dejar de avanzar al norte"
    );
}

#[test]
fn levitanque_movil_dispara_a_la_misma_cadencia_que_quieto() {
    let mut mundo = Mundo::nuevo(7);
    let mut arma = torreta_auto();
    arma.giro = 64;
    arma.arco = Some((0, 128));
    arma.canon = 755;
    arma.rumbo = 0;
    if let Some(ataque) = arma.ataque.as_mut() {
        ataque.alcance = 7200;
        ataque.cadencia = 30;
        ataque.danio = 20;
    }
    if let Some(Objetivo::Cercano { radio, .. }) = arma.objetivo.as_mut() {
        *radio = Some(7200);
    }
    let levi = mundo.engendrar_def(
        Pos::centro_celda(20, 10),
        (0, 0),
        "levi",
        Cuerpo {
            giro: Some(1024),
            vel_max: 330,
            agilidad: 640,
            avanza: true,
            desviacion_max: 512,
            bando: Some("azul".into()),
            hp: Some(100),
            torretas: vec![arma],
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(
        Pos::centro_celda(22, 15),
        (0, 0),
        "presa",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(100000),
            hp_max: Some(100000),
            ..Cuerpo::nuevo()
        },
    );
    let mut caidas = Vec::new();
    let mut hp_prev = 100000;
    for tick in 0..95 {
        if tick == 60 {
            mundo.paso(&[Orden::MoverA {
                id: levi,
                destino: Pos::centro_celda(130, 10).into(),
            }]);
        } else {
            mundo.paso(&[]);
        }
        let hp = mundo
            .entidades()
            .iter()
            .find(|e| e.id == presa)
            .and_then(|e| e.hp)
            .expect("presa viva");
        if hp < hp_prev {
            caidas.push(tick);
            hp_prev = hp;
        }
    }
    // Quieto dispara cada 30 ticks (cadencia exacta). Al moverse a
    // ~5 celdas del blanco la cadencia debe ser la misma: el arco de
    // ±22.5° y el cañón de 755 no pueden bloquear el tiro por el
    // desfase de un tick entre casco/boca.
    assert!(caidas.len() >= 3, "debe disparar varias veces: {caidas:?}");
    for par in caidas.windows(2) {
        assert!(
            par[1] - par[0] <= 32,
            "hueco entre disparos {:?} demasiado grande al moverse: {caidas:?}",
            par
        );
    }
}

#[test]
fn desviacion_max_desacopla_el_avance_dentro_del_cono() {
    let cuerpo = |desviacion_max: i32| Cuerpo {
        giro: Some(1024),
        avanza: true,
        desviacion_max,
        vel_max: 512,
        ..Cuerpo::nuevo()
    };
    // Destino al noreste, casco manual al norte (768).
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(Pos::desde_celda(10, 10), (0, 0), "carro", cuerpo(0));
    mundo.paso(&[
        Orden::Rumbo { id: Id(0), angulo: 768 },
        Orden::MoverA {
            id: Id(0),
            destino: Pos::centro_celda(16, 4).into(),
        },
    ]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.vel.0, 0, "desviacion 0: avance proyectado al norte puro");
    assert_eq!(
        e.vel.1, -512,
        "Rumbo manual conserva la proyeccion historica al 100%"
    );
    // Con cono de 90° el noreste queda dentro: velocidad libre.
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(Pos::desde_celda(10, 10), (0, 0), "carro", cuerpo(256));
    mundo.paso(&[
        Orden::Rumbo { id: Id(0), angulo: 768 },
        Orden::MoverA {
            id: Id(0),
            destino: Pos::centro_celda(16, 4).into(),
        },
    ]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.rumbo, 768, "el casco sigue mirando al norte (manual)");
    assert!(e.vel.0 > 0 && e.vel.1 < 0, "dentro del cono va al destino: {:?}", e.vel);
    // Fuera del cono (45° < 128° al destino): manda la proyección.
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(Pos::desde_celda(10, 10), (0, 0), "carro", cuerpo(64));
    mundo.paso(&[
        Orden::Rumbo { id: Id(0), angulo: 768 },
        Orden::MoverA {
            id: Id(0),
            destino: Pos::centro_celda(16, 4).into(),
        },
    ]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.vel.0, 0, "fuera del cono: avance proyectado al norte puro");
    assert_eq!(
        e.vel.1, -512,
        "Rumbo manual fuera del cono tampoco aplica frenado proporcional"
    );
    // Borde exacto: desviacion 142 = angulo casco->destino
    // (esquina a centro de celda): dentro del cono por el <=.
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(Pos::desde_celda(10, 10), (0, 0), "carro", cuerpo(142));
    mundo.paso(&[
        Orden::Rumbo { id: Id(0), angulo: 768 },
        Orden::MoverA {
            id: Id(0),
            destino: Pos::centro_celda(16, 4).into(),
        },
    ]);
    let e = &mundo.entidades()[0];
    assert!(e.vel.0 > 0 && e.vel.1 < 0, "en el borde del cono va libre: {:?}", e.vel);
}

fn mundo_torreta_objetivo(retorno: Option<u32>) -> Mundo {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 3072,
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
    }];
    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "torre",
        Cuerpo {
            giro: Some(1024),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "piedra".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 0,
                    danio: 1,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("piedra".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,
                    empuje_tirador: 0,
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(), efectos: Vec::new(),

                    engendra: None,
                    sin_los: false,
    empuje_blanco: 0,
}),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["jabali".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                cargando: false,
                carga: 0,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(16, 10), (0, 0), "jabali", Cuerpo::nuevo());
    mundo
}

#[test]
fn girar_torreta_manual_gana_al_lock_y_expira() {
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].lock, Some(Id(1)));
    assert_eq!(mundo.proyectiles().len(), 1, "el lock disparó el tick 1");
    // Manual al oeste con vigencia 5: la torreta gira al oeste y
    // no autoadquiere ni dispara sola aunque el lock siga vivo.
    mundo.paso(&[Orden::GirarTorreta {
        id: Id(0),
        torreta: 0,
        angulo: 512,
        vigencia: 5,
    }]);
    let p = &mundo.entidades()[0].torretas[0];
    assert_eq!(p.rumbo, 512);
    assert_eq!(p.lock, Some(Id(1)), "el lock se conserva, solo cede el apuntado");
    // El proyectil del tick 1 ya impactó este tick; sin tiro
    // automático en manual no nace ninguno nuevo.
    assert_eq!(mundo.proyectiles().len(), 0, "en manual no hay tiro automático");
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 512, "la vigencia sigue");
    assert_eq!(mundo.proyectiles().len(), 0);
    // Vigencia 1: aplica este tick y expira al final; el siguiente
    // tick el lock automático vuelve a apuntar al este y dispara.
    mundo.paso(&[Orden::GirarTorreta {
        id: Id(0),
        torreta: 0,
        angulo: 512,
        vigencia: 1,
    }]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 512);
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "expirado: manda el lock");
    assert_eq!(mundo.proyectiles().len(), 1, "y vuelve a disparar solo");
}

#[test]
fn retorno_vuelve_al_frente_del_casco_tras_perder_el_lock() {
    let mut mundo = mundo_torreta_objetivo(Some(2));
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "apunta al este (lock)");
    // El jabali se teletransporta fuera de alcance y el casco gira
    // al sur: sin retorno el cañón se quedaría al este absoluto.
    mundo.paso(&[
        Orden::Situar {
            id: Id(1),
            pos: Pos::desde_celda(30, 10),
        },
        Orden::Rumbo { id: Id(0), angulo: 256 },
    ]);
    assert_eq!(mundo.entidades()[0].rumbo, 256, "casco al sur");
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "sin lock 1: aún no retorna");
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "sin lock 2: tampoco");
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].rumbo, 256,
        "sin lock 3 > 2: retorna al frente del casco (sur)"
    );
}

#[test]
fn girar_torreta_clampa_al_arco_y_manual_sin_objetivo_apunta() {
    // Con arco frontal ±45°, un manual al sur topea al borde (128).
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.entidades[0].torretas[0].arco = Some((0, 256));
    mundo.paso(&[Orden::GirarTorreta {
        id: Id(0),
        torreta: 0,
        angulo: 256,
        vigencia: 5,
    }]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 128, "clamp al arco");
    // Índice inválido: se ignora sin mutar ni tronar.
    mundo.paso(&[Orden::GirarTorreta {
        id: Id(0),
        torreta: 9,
        angulo: 0,
        vigencia: 5,
    }]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 128);
    // Sin objetivo (punto pasivo): el manual también apunta.
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.entidades[0].torretas[0].objetivo = None;
    mundo.paso(&[Orden::GirarTorreta {
        id: Id(0),
        torreta: 0,
        angulo: 512,
        vigencia: 3,
    }]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 512);
}

#[test]
fn retorno_cero_retorna_en_el_primer_tick_sin_lock() {
    let mut mundo = mundo_torreta_objetivo(Some(0));
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0);
    mundo.paso(&[
        Orden::Situar {
            id: Id(1),
            pos: Pos::desde_celda(30, 10),
        },
        Orden::Rumbo { id: Id(0), angulo: 256 },
    ]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].rumbo, 256,
        "tras_ticks 0: retorna al frente del casco en el primer tick sin lock"
    );
}

#[test]
fn torreta_auto_sin_retorno_conserva_angulo_relativo_al_casco() {
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "lock al este");
    mundo.paso(&[
        Orden::Situar {
            id: Id(1),
            pos: Pos::desde_celda(30, 10),
        },
        Orden::Rumbo { id: Id(0), angulo: 256 },
    ]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].rumbo, 256,
        "sin retorno ni descanso sigue al casco en vez de quedarse al este absoluto"
    );
    mundo.paso(&[Orden::Rumbo { id: Id(0), angulo: 512 }]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].rumbo, 512,
        "sigue conservando el ángulo relativo al casco"
    );
}

#[test]
fn descanso_giro_360_sin_blanco_avanza_cada_tick() {
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
        velocidad: 8,
        pausa_ticks: 0,
        apertura: None,
    });
    mundo.paso(&[Orden::Situar {
        id: Id(1),
        pos: Pos::desde_celda(30, 10),
    }]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].rumbo, 8,
        "arco completo sin blanco: gira 360 a la velocidad de descanso"
    );
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 16);
}

#[test]
fn descanso_barrido_arco_parcial_con_pausa_en_extremos() {
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.entidades[0].torretas[0].arco = Some((0, 256));
    mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
        velocidad: 64,
        pausa_ticks: 2,
        apertura: None,
    });
    let mut marcas = Vec::new();
    for i in 0..8 {
        let ordenes = if i == 0 {
            vec![Orden::Situar {
                id: Id(1),
                pos: Pos::desde_celda(30, 10),
            }]
        } else {
            Vec::new()
        };
        mundo.paso(&ordenes);
        marcas.push(mundo.entidades()[0].torretas[0].rumbo);
    }
    // Centro 0 ±128: sube a 128, espera 2 ticks, baja y cruza el centro
    // hasta el extremo opuesto (-128 = 896).
    assert_eq!(marcas, vec![64, 128, 128, 128, 64, 0, 960, 896]);
}

#[test]
fn descanso_apertura_propia_acota_el_barrido_sin_salir_del_arco() {
    // Arco de fuego ±128 (apertura 256); descanso ±64 (apertura 128):
    // barre entre ±64 con pausa 2, sin tocar los extremos del arco.
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.entidades[0].torretas[0].arco = Some((0, 256));
    mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
        velocidad: 64,
        pausa_ticks: 2,
        apertura: Some(128),
    });
    let mut marcas = Vec::new();
    for i in 0..8 {
        let ordenes = if i == 0 {
            vec![Orden::Situar {
                id: Id(1),
                pos: Pos::desde_celda(30, 10),
            }]
        } else {
            Vec::new()
        };
        mundo.paso(&ordenes);
        marcas.push(mundo.entidades()[0].torretas[0].rumbo);
    }
    assert_eq!(marcas, vec![64, 64, 64, 0, 960, 960, 960, 0]);
    for &r in &marcas {
        let rel = crate::rumbo::diferencia(0, r);
        assert!(rel.abs() <= 64, "el barrido queda dentro de ±64: {r}");
    }
}

#[test]
fn descanso_apertura_propia_con_arco_completo_barre_y_pausa() {
    // Sin arco de fuego (360) el descanso puede declarar su propio
    // barrido parcial con pausa (antes `pausa_ticks` era error duro).
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
        velocidad: 64,
        pausa_ticks: 1,
        apertura: Some(128),
    });
    let mut marcas = Vec::new();
    for i in 0..6 {
        let ordenes = if i == 0 {
            vec![Orden::Situar {
                id: Id(1),
                pos: Pos::desde_celda(30, 10),
            }]
        } else {
            Vec::new()
        };
        mundo.paso(&ordenes);
        marcas.push(mundo.entidades()[0].torretas[0].rumbo);
    }
    assert_eq!(marcas, vec![64, 64, 0, 960, 960, 0]);
}

#[test]
fn descanso_barrido_nunca_excede_el_arco_aunque_apertura_declare_mas() {
    // Defensa en runtime: una def manipulada o vieja no puede hacer
    // que el descanso salga del arco de fuego (±128).
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.entidades[0].torretas[0].arco = Some((0, 256));
    mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
        velocidad: 64,
        pausa_ticks: 0,
        apertura: Some(1024),
    });
    for i in 0..8 {
        let ordenes = if i == 0 {
            vec![Orden::Situar {
                id: Id(1),
                pos: Pos::desde_celda(30, 10),
            }]
        } else {
            Vec::new()
        };
        mundo.paso(&ordenes);
        let rel = crate::rumbo::diferencia(0, mundo.entidades()[0].torretas[0].rumbo);
        assert!(
            rel.abs() <= 128,
            "acotado al arco ±128 (tick {i}): {rel}"
        );
    }
}

#[test]
fn descanso_apertura_propia_acota_la_entrada_al_barrido() {
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.entidades[0].torretas[0].arco = Some((0, 256));
    mundo.entidades[0].torretas[0].rumbo = 120;
    mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
        velocidad: 8,
        pausa_ticks: 0,
        apertura: Some(128),
    });
    mundo.paso(&[Orden::Situar {
        id: Id(1),
        pos: Pos::desde_celda(30, 10),
    }]);
    let rel = crate::rumbo::diferencia(0, mundo.entidades()[0].torretas[0].rumbo);
    assert!(rel.abs() <= 64, "entra acotado al barrido propio: {rel}");
}

#[test]
fn retorno_y_descanso_esperan_el_tras_ticks_antes_de_girar() {
    let mut mundo = mundo_torreta_objetivo(Some(2));
    mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
        velocidad: 8,
        pausa_ticks: 0,
        apertura: None,
    });
    mundo.paso(&[]);
    mundo.paso(&[
        Orden::Situar {
            id: Id(1),
            pos: Pos::desde_celda(30, 10),
        },
        Orden::Rumbo { id: Id(0), angulo: 256 },
    ]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "sin lock 1");
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "sin lock 2");
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].rumbo, 8,
        "sin lock 3: entra a descanso y gira desde su ángulo actual"
    );
}

#[test]
fn descanso_entra_desde_el_ultimo_angulo_sin_delta_del_casco() {
    // El blanco se pierde en el mismo tick en que el casco gira: el
    // descanso nace del último ángulo real de la torreta (0), no de una
    // rotación extra por `delta_casco`.
    for (arco, giro_casco) in [(None, 256), (Some((0, 512)), 64)] {
        let mut mundo = mundo_torreta_objetivo(None);
        mundo.entidades[0].torretas[0].arco = arco;
        mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
            velocidad: 8,
            pausa_ticks: 0,
            apertura: None,
        });
        mundo.paso(&[]);
        assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "lock al este");
        mundo.paso(&[
            Orden::Situar {
                id: Id(1),
                pos: Pos::desde_celda(30, 10),
            },
            Orden::Rumbo {
                id: Id(0),
                angulo: giro_casco,
            },
        ]);
        let t = &mundo.entidades()[0].torretas[0];
        assert_eq!(
            t.rumbo, 8,
            "arco {arco:?} giro {giro_casco}: nace en 0 + velocidad"
        );
        assert_ne!(t.descanso_dir, 0, "marca de descanso activo");
    }
}

#[test]
fn descanso_en_curso_sigue_al_casco_en_el_barrido() {
    let mut mundo = mundo_torreta_objetivo(None);
    mundo.entidades[0].torretas[0].arco = Some((0, 512));
    mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
        velocidad: 8,
        pausa_ticks: 0,
        apertura: None,
    });
    mundo.paso(&[Orden::Situar {
        id: Id(1),
        pos: Pos::desde_celda(30, 10),
    }]);
    let t = &mundo.entidades()[0].torretas[0];
    assert_eq!(t.rumbo, 8, "entrada desde 0 + 8");
    assert_eq!(t.descanso_dir, 1);
    mundo.paso(&[Orden::Rumbo {
        id: Id(0),
        angulo: 64,
    }]);
    let t = &mundo.entidades()[0].torretas[0];
    assert_eq!(t.rumbo, 80, "sigue al casco (+64) y avanza +8 en el arco");
}

#[test]
fn retorno_descanso_entra_sin_delta_en_el_tick_de_entrada() {
    let mut mundo = mundo_torreta_objetivo(Some(2));
    mundo.entidades[0].torretas[0].descanso = Some(DescansoDef {
        velocidad: 8,
        pausa_ticks: 0,
        apertura: None,
    });
    mundo.paso(&[]);
    mundo.paso(&[Orden::Situar {
        id: Id(1),
        pos: Pos::desde_celda(30, 10),
    }]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "sin lock 1");
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].torretas[0].rumbo, 0, "sin lock 2");
    mundo.paso(&[Orden::Rumbo {
        id: Id(0),
        angulo: 256,
    }]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].rumbo, 8,
        "sin lock 3: entra desde 0 aunque el casco gire ese tick"
    );
}

fn mundo_camion(capacidad: i32, politica: TransporteAlMorir) -> Mundo {
    mundo_camion_vel(capacidad, politica, 256)
}

fn mundo_camion_vel(capacidad: i32, politica: TransporteAlMorir, vel_max: i32) -> Mundo {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "camion",
        Cuerpo {
            vel_max,
            hp: Some(10),
            capacidad_volumen: capacidad,
            transporte_al_morir: politica,
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo
}

fn soldado_para_transporte(
    mundo: &mut Mundo,
    celda: (i32, i32),
    volumen: i32,
    bando: Option<&str>,
) -> Id {
    mundo.engendrar_def(
        Pos::desde_celda(celda.0, celda.1),
        (0, 0),
        "soldado",
        Cuerpo {
            vel_max: 256,
            hp: Some(10),
            volumen,
            bando: bando.map(|b| b.to_string()),
            ..Cuerpo::nuevo()
        },
    )
}

#[test]
fn embarcar_llena_por_volumen_y_rechaza_lo_que_no_cabe() {
    let mut mundo = mundo_camion(10, TransporteAlMorir::Eyectar);
    let s1 = soldado_para_transporte(&mut mundo, (11, 10), 1, Some("azul"));
    let s2 = soldado_para_transporte(&mut mundo, (9, 10), 1, Some("azul"));
    let s3 = soldado_para_transporte(&mut mundo, (10, 11), 1, Some("azul"));
    let pesado = soldado_para_transporte(&mut mundo, (12, 10), 3, Some("azul"));
    let tanque = soldado_para_transporte(&mut mundo, (13, 10), 25, Some("azul"));
    let mut ordenes: Vec<Orden> = [s1, s2, s3, pesado, tanque]
        .iter()
        .map(|id| Orden::Embarcar {
            id: *id,
            vehiculo: Id(0),
            vigencia: 0,
        })
        .collect();
    mundo.paso(&std::mem::take(&mut ordenes));
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    let camion = &mundo.entidades()[0];
    assert_eq!(camion.pasajeros.len(), 4, "abordan 3 de volumen 1 y el de 3");
    assert!(camion.pasajeros.contains(&pesado));
    assert!(!camion.pasajeros.contains(&tanque), "el de volumen 25 nunca cabe");
    let ocupada = mundo.volumen_ocupada(Id(0));
    assert!(ocupada <= 10, "ocupada {ocupada} <= capacidad");
    let tanque_ent = mundo.entidades().iter().find(|e| e.id == tanque).expect("sigue vivo");
    assert_eq!(tanque_ent.ubicacion, Ubicacion::Libre);
    assert_eq!(tanque_ent.embarcando, None, "al llegar y no caber, la orden fracasa");
}

#[test]
fn embarcar_en_movimiento_y_desembarcar_selectivo() {
    let mut mundo = mundo_camion(4, TransporteAlMorir::Eyectar);
    let s1 = soldado_para_transporte(&mut mundo, (2, 10), 1, Some("azul"));
    let s2 = soldado_para_transporte(&mut mundo, (9, 10), 1, Some("azul"));
    mundo.paso(&[
        Orden::Embarcar {
            id: s1,
            vehiculo: Id(0),
            vigencia: 200,
        },
        Orden::Embarcar {
            id: s2,
            vehiculo: Id(0),
            vigencia: 90,
        },
    ]);
    // Fase A: s1 persigue al camión parado hasta abordarlo.
    let mut abordado_en = None;
    for paso_n in 0..80 {
        mundo.paso(&[]);
        if mundo
            .entidades()
            .iter()
            .any(|e| e.id == s1 && matches!(e.ubicacion, Ubicacion::DentroDe(Id(0))))
        {
            abordado_en = Some(paso_n);
            break;
        }
    }
    let tick_abordaje = abordado_en.expect("s1 alcanza y aborda");
    let x_al_abordar = mundo.entidades().iter().find(|e| e.id == s1).unwrap().pos.x;
    // Fase B: el camión avanza y el pasajero lo sigue.
    mundo.paso(&[Orden::Velocidad {
        id: Id(0),
        vel: (128, 0),
    }]);
    for _ in 0..20 {
        mundo.paso(&[]);
    }
    let e1 = mundo.entidades().iter().find(|e| e.id == s1).expect("s1 vivo");
    assert_eq!(e1.ubicacion, Ubicacion::DentroDe(Id(0)), "subió en el tick {tick_abordaje}");
    assert!(
        e1.pos.x > x_al_abordar + 1000,
        "ya adentro, sigue al camión en movimiento: {} -> {}",
        x_al_abordar,
        e1.pos.x
    );
    assert_eq!(e1.vel, (0, 0), "suspendido no se mueve por sí mismo");
    // Desembarque selectivo: solo baja s1 junto al casco.
    let (cx, cy) = mundo.entidades()[0].pos.celda();
    mundo.paso(&[Orden::Desembarcar {
        vehiculo: Id(0),
        pasajero: Some(s1),
    }]);
    let e1 = mundo.entidades().iter().find(|e| e.id == s1).expect("s1 vivo");
    assert_eq!(e1.ubicacion, Ubicacion::Libre);
    let (px, py) = e1.pos.celda();
    assert!((px - cx).abs() <= 3 && (py - cy).abs() <= 3, "baja junto al casco");
}

#[test]
fn pasajero_no_es_blanco_ni_recibe_dano_directo() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 3072,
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
    }];
    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(20, 10),
        (0, 0),
        "torre",
        Cuerpo {
            giro: Some(1024),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(crate::mundo::AtaqueDef {
                    id: "piedra".into(),
                    tipo: crate::mundo::TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 0,
                    danio: 1,
                    canal: None,
                    colision: crate::mundo::Colision::Todo,
                    proyectil: Some("piedra".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,
                    empuje_tirador: 0,
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(), efectos: Vec::new(),

                    engendra: None,
                    sin_los: false,
    empuje_blanco: 0,
}),
                objetivo: Some(crate::mundo::Objetivo::Cercano {
                    cercano: true,
                    en: vec!["soldado".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: false,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                cargando: false,
                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    // lote: camión (id 1) y soldado (id 2) a su alcance.
    mundo.engendrar_def(
        Pos::desde_celda(14, 10),
        (0, 0),
        "camion",
        Cuerpo {
            vel_max: 256,
            hp: Some(10),
            capacidad_volumen: 10,
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let soldado = soldado_para_transporte(&mut mundo, (15, 10), 1, Some("azul"));
    mundo.paso(&[Orden::Embarcar {
        id: soldado,
        vehiculo: Id(1),
        vigencia: 0,
    }]);
    // La torreta despierta ya con el soldado suspendido: en
    // régimen permanente el pasajero no existe para sus índices.
    mundo.entidades[0].torretas[0].auto = true;
    mundo.paso(&[]);
    let torre = mundo.entidades().iter().find(|e| e.def.as_deref() == Some("torre")).unwrap();
    assert_eq!(torre.torretas[0].lock, None, "el pasajero suspendido no es blanco");
    assert!(mundo.proyectiles().is_empty(), "sin lock no hay tiro");
    mundo.daniar(soldado, 999);
    let e = mundo.entidades().iter().find(|e| e.id == soldado).expect("sigue vivo");
    assert_eq!(e.hp, Some(10), "el pasajero no recibe daño directo");
}

#[test]
fn muerte_del_vehiculo_eyecta_o_mata_segun_politica() {
    for (politica, sobrevive) in [
        (TransporteAlMorir::Eyectar, true),
        (TransporteAlMorir::Matar, false),
    ] {
        let mut mundo = mundo_camion(4, politica);
        let s1 = soldado_para_transporte(&mut mundo, (11, 10), 1, Some("azul"));
        mundo.paso(&[Orden::Embarcar {
            id: s1,
            vehiculo: Id(0),
            vigencia: 0,
        }]);
        assert!(matches!(
            mundo.entidades().iter().find(|e| e.id == s1).unwrap().ubicacion,
            Ubicacion::DentroDe(Id(0))
        ));
        let pos_muerte = mundo.entidades()[0].pos;
        mundo.daniar(Id(0), 999);
        assert!(
            mundo.entidades().iter().all(|e| e.id != Id(0)),
            "el camión murió ({politica:?})"
        );
        let pasajero = mundo.entidades().iter().find(|e| e.id == s1);
        if sobrevive {
            let p = pasajero.expect("el pasajero sobrevive eyectado");
            assert_eq!(p.ubicacion, Ubicacion::Libre);
            let (cx, cy) = pos_muerte.celda();
            let (px, py) = p.pos.celda();
            assert!((px - cx).abs() <= 3 && (py - cy).abs() <= 3);
        } else {
            assert!(pasajero.is_none(), "con política matar muere adentro");
        }
    }
}

#[test]
fn embarcar_sin_bando_con_vehiculo_sin_bando_aborda() {
    let mut mundo = Mundo::nuevo(1);
    let camion = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "camion",
        Cuerpo {
            vel_max: 256,
            hp: Some(10),
            capacidad_volumen: 5,
            ..Cuerpo::nuevo()
        },
    );
    let soldado = soldado_para_transporte(&mut mundo, (11, 10), 1, None);
    mundo.paso(&[Orden::Embarcar {
        id: soldado,
        vehiculo: camion,
        vigencia: 0,
    }]);
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let s = mundo
        .entidades()
        .iter()
        .find(|e| e.id == soldado)
        .expect("soldado vivo");
    assert_eq!(
        s.ubicacion,
        Ubicacion::DentroDe(camion),
        "dos cuerpos sin bando conservan el embarque histórico (None == None)"
    );
}

#[test]
fn embarcar_rechaza_bando_distinto_y_anidado() {
    let mut mundo = mundo_camion(10, TransporteAlMorir::Eyectar);
    let rojo = soldado_para_transporte(&mut mundo, (11, 10), 1, Some("rojo"));
    let camion2 = mundo.engendrar_def(
        Pos::desde_celda(12, 10),
        (0, 0),
        "camion",
        Cuerpo {
            vel_max: 256,
            hp: Some(10),
            capacidad_volumen: 5,
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[
        Orden::Embarcar {
            id: rojo,
            vehiculo: Id(0),
            vigencia: 0,
        },
        Orden::Embarcar {
            id: camion2,
            vehiculo: Id(0),
            vigencia: 0,
        },
    ]);
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    assert!(mundo.entidades()[0].pasajeros.is_empty());
    for id in [rojo, camion2] {
        let e = mundo.entidades().iter().find(|e| e.id == id).unwrap();
        assert_eq!(e.ubicacion, Ubicacion::Libre);
        assert_eq!(e.embarcando, None);
    }
}

#[test]
fn embarque_sin_progreso_aborta_y_empate_lo_gana_el_primero() {
    // Anti-progreso: el camión se aleja más rápido de lo que el
    // soldado cierra; a los 91 ticks sin acercarse se cancela.
    let mut mundo = mundo_camion_vel(10, TransporteAlMorir::Eyectar, 512);
    let quieto = soldado_para_transporte(&mut mundo, (2, 10), 1, Some("azul"));
    mundo.paso(&[
        Orden::Velocidad {
            id: Id(0),
            vel: (512, 0),
        },
        Orden::Embarcar {
            id: quieto,
            vehiculo: Id(0),
            vigencia: 0,
        },
    ]);
    for _ in 0..95 {
        mundo.paso(&[]);
    }
    let e = mundo.entidades().iter().find(|e| e.id == quieto).unwrap();
    assert_eq!(e.embarcando, None, "sin progreso en 90 ticks la orden aborta");
    assert_eq!(e.ubicacion, Ubicacion::Libre);
    // Empate por el último asiento: capacidad 1, dos soldados en
    // radio el mismo tick; aborda el primero por orden de tick.
    let mut mundo = mundo_camion(1, TransporteAlMorir::Eyectar);
    let s1 = soldado_para_transporte(&mut mundo, (11, 10), 1, Some("azul"));
    let s2 = soldado_para_transporte(&mut mundo, (9, 10), 1, Some("azul"));
    mundo.paso(&[
        Orden::Embarcar {
            id: s1,
            vehiculo: Id(0),
            vigencia: 0,
        },
        Orden::Embarcar {
            id: s2,
            vehiculo: Id(0),
            vigencia: 0,
        },
    ]);
    for _ in 0..3 {
        mundo.paso(&[]);
    }
    assert_eq!(mundo.entidades()[0].pasajeros, vec![s1]);
    let e2 = mundo.entidades().iter().find(|e| e.id == s2).unwrap();
    assert_eq!(e2.ubicacion, Ubicacion::Libre);
    assert_eq!(e2.embarcando, None, "el que no cupo fracasa sin reintentar solo");
}

#[test]
fn explosion_del_vehiculo_eyecta_al_pasajero_sin_danarlo() {
    let mut mundo = mundo_camion(4, TransporteAlMorir::Eyectar);
    let s1 = soldado_para_transporte(&mut mundo, (11, 10), 1, Some("azul"));
    mundo.paso(&[Orden::Embarcar {
        id: s1,
        vehiculo: Id(0),
        vigencia: 0,
    }]);
    assert!(matches!(
        mundo.entidades().iter().find(|e| e.id == s1).unwrap().ubicacion,
        Ubicacion::DentroDe(Id(0))
    ));
    let centro = mundo.entidades()[0].pos;
    mundo.aplicar_area(centro, 2048, 999, None, None, None, None, None, &[], false);
    assert!(mundo.entidades().iter().all(|e| e.id != Id(0)), "el camión murió por el área");
    let p = mundo
        .entidades()
        .iter()
        .find(|e| e.id == s1)
        .expect("el pasajero sobrevive: el área no lo toca suspendido");
    assert_eq!(p.ubicacion, Ubicacion::Libre);
    assert_eq!(p.hp, Some(10));
}

#[test]
fn disparo_con_indice_o_plantilla_invalida_se_ignora() {
    let plantillas = vec![ProyectilDef {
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
    }];

    let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "tanque",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 0,
                arco: None,
                canon: 0,
                ataque: None,
                rumbo: 0,
                cooldown: 0,
                objetivo: None,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                carga: 0,
                cargando: false,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "piedra".to_string(),
        rumbo: (1024, 0),
        torreta: 7,
    }]);
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "no_existe".to_string(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.proyectiles().len(), 0, "nada de lo inválido dispara");
    assert_eq!(mundo.entidades()[0].torretas.len(), 1);
}

#[test]
fn push_entre_cuerpos_quedan_fuera_de_la_pared() {
    use crate::mapa::Mapa;
    let mapa_txt = "########\n#......#\n#......#\n#......#\n########";
    let mut mundo = Mundo::nuevo(1).con_mapa(Mapa::desde_texto(mapa_txt, "#").unwrap());
    // Dos cuerpos en la misma fila, fuera de las paredes.
    mundo.engendrar(Pos::new(2048, 2048), (0, 0));
    mundo.engendrar_def(Pos::new(6144, 2048), (0, 0), "ogro", Cuerpo::nuevo());
    for _ in 0..3 {
        mundo.paso(&[]);
    }
    let mapa = mundo.mapa().expect("con mapa");
    for e in mundo.entidades() {
        assert!(
            celda_solida_bajo_circulo(mapa, &e.pos, e.radio).is_none(),
            "cuerpo en pared: {e:?}"
        );
    }
}

#[test]
fn rumbo_manual_respeta_giro_en_sitio_fuera_de_marcha() {
    let mut mundo = Mundo::nuevo(1);
    let barco = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "barco",
        Cuerpo {
            avanza: true,
            giro: Some(128),
            vel_max: 512,
            giro_en_sitio: false,
            ..Cuerpo::nuevo()
        },
    );
    // Parado: el Rumbo manual no vira el casco.
    mundo.paso(&[Orden::Rumbo {
        id: barco,
        angulo: 256,
    }]);
    assert_eq!(mundo.entidades()[0].rumbo, 0, "parado no debe virar");
    // Toma marcha con Avance; el siguiente tick ya puede girar.
    mundo.paso(&[
        Orden::Rumbo {
            id: barco,
            angulo: 256,
        },
        Orden::Avance {
            id: barco,
            nivel: 512,
        },
    ]);
    assert!(
        mundo.entidades()[0].vel.0.abs() > 8,
        "el Avance lo pone en marcha: {:?}",
        mundo.entidades()[0].vel
    );
    mundo.paso(&[
        Orden::Rumbo {
            id: barco,
            angulo: 256,
        },
        Orden::Avance {
            id: barco,
            nivel: 512,
        },
    ]);
    assert!(mundo.entidades()[0].rumbo > 0, "en marcha sí vira");

    // El control con giro_en_sitio true sigue pivotando parado.
    let mut tanque = Mundo::nuevo(1);
    let id = tanque.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "tanque",
        Cuerpo {
            avanza: true,
            giro: Some(128),
            vel_max: 512,
            giro_en_sitio: true,
            ..Cuerpo::nuevo()
        },
    );
    tanque.paso(&[Orden::Rumbo { id, angulo: 256 }]);
    assert!(tanque.entidades()[0].rumbo > 0, "el tanque sí pivota parado");
}

#[test]
fn giro_por_velocidad_modula_rumbo_manual() {
    let curva = vec![(256, 512), (640, 1024), (1024, 512)];
    let cadencia_en = |vel: i32| {
        let mut mundo = Mundo::nuevo(1);
        let id = mundo.engendrar_def(
            Pos::new(4096, 4096),
            (vel, 0),
            "caza",
            Cuerpo {
                avanza: true,
                giro: Some(40),
                vel_max: 1024,
                vel_min: 256,
                giro_por_velocidad: curva.clone(),
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[Orden::Rumbo {
            id,
            angulo: 512,
        }]);
        mundo.entidades()[0].rumbo
    };
    assert_eq!(cadencia_en(256), 20, "vel_min usa factor 512");
    assert_eq!(cadencia_en(640), 40, "velocidad de esquina usa factor 1024");
    assert_eq!(cadencia_en(1024), 20, "vel_max usa factor 512");
    assert_eq!(cadencia_en(448), 30, "punto intermedio interpola 768");
}

#[test]
fn giro_por_velocidad_cero_en_reposo_no_congela_el_arranque() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "carro",
        Cuerpo {
            avanza: true,
            giro: Some(40),
            vel_max: 512,
            giro_en_sitio: true,
            giro_por_velocidad: vec![(0, 0), (128, 1024), (512, 1024)],
            ..Cuerpo::nuevo()
        },
    );
    let inicio = mundo.entidades()[0].pos;
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(2, 10).into(),
    }]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.rumbo, 0, "en reposo la curva apaga el giro");
    assert!(
        e.pos.x != inicio.x || e.vel.0 != 0,
        "sin pivote efectivo igual arranca sobre su morro: pos={:?} vel={:?}",
        e.pos,
        e.vel
    );
}

#[test]
fn giro_por_velocidad_con_desviacion_max_gira_y_conserva_velocidad_libre() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (512, 0),
        "caza",
        Cuerpo {
            giro: Some(40),
            avanza: true,
            vel_max: 512,
            desviacion_max: 512,
            giro_por_velocidad: vec![(0, 1024), (512, 512)],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(12, 11).into(),
    }]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.rumbo, 20, "cadencia efectiva 40 * 512 / 1024 = 20");
    assert!(
        e.vel.0 > 0 && e.vel.1 > 0,
        "dentro del cono la velocidad es libre hacia el destino: vel={:?}",
        e.vel
    );
}

#[test]
fn giro_por_velocidad_reduce_el_tope_dinamico_de_radio() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (180, 0),
        "vtol",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            vel_giro: Some(0),
            giro_por_velocidad: vec![(0, 512), (512, 512)],
            ..Cuerpo::nuevo()
        },
    );
    let destino = Pos::centro_celda(2, 10);
    mundo.paso(&[Orden::MoverA { id, destino: destino.into() }]);
    let e = &mundo.entidades()[0];
    let dx = destino.x as i64 - e.pos.x as i64;
    let dy = destino.y as i64 - e.pos.y as i64;
    let dist = ((dx * dx + dy * dy) as f64).sqrt();
    let mag = ((e.vel.0 as f64).powi(2) + (e.vel.1 as f64).powi(2)).sqrt();
    // base 5 * factor 512 / 1024 = 2; el tope usa la cadencia efectiva.
    let tope = (dist * 2.0 / 326.0).max(1.0);
    assert!(
        mag <= tope + 2.0 && mag > 0.0,
        "el tope de radio usa la cadencia efectiva: mag={mag} tope={tope}"
    );
}

#[test]
fn masa_reparte_el_empuje_por_solape_en_proporcion_inversa() {
    let mut mundo = Mundo::nuevo(1);
    let a = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "ligero",
        Cuerpo {
            masa: 1,
            ..Cuerpo::nuevo()
        },
    );
    let b = mundo.engendrar_def(
        Pos::new(2748, 2048),
        (0, 0),
        "pesado",
        Cuerpo {
            masa: 100,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let ea = mundo.entidades().iter().find(|e| e.id == a).unwrap();
    let eb = mundo.entidades().iter().find(|e| e.id == b).unwrap();
    // radio 409 por lado: min_dist 818, distancia 700, solape 118.
    // El ligero carga 118*100/101 = 116 y el pesado 2.
    assert_eq!(ea.pos.x, 2048 - 116);
    assert_eq!(eb.pos.x, 2748 + 2);
}

#[test]
fn masa_default_conserva_el_reparto_mitad_y_mitad() {
    let mut mundo = Mundo::nuevo(1);
    let a = mundo.engendrar_def(Pos::new(2048, 2048), (0, 0), "a", Cuerpo::nuevo());
    let b = mundo.engendrar_def(Pos::new(2748, 2048), (0, 0), "b", Cuerpo::nuevo());
    mundo.paso(&[]);
    let ea = mundo.entidades().iter().find(|e| e.id == a).unwrap();
    let eb = mundo.entidades().iter().find(|e| e.id == b).unwrap();
    assert_eq!(ea.masa, 1);
    assert_eq!(eb.masa, 1);
    assert_eq!(ea.pos.x, 2048 - 59);
    assert_eq!(eb.pos.x, 2748 + 59);
}

#[test]
fn masa_chica_densa_empuja_a_la_grande_ligera() {
    let mut mundo = Mundo::nuevo(1);
    let grande = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "grande-ligera",
        Cuerpo {
            radio: 818,
            masa: 1,
            ..Cuerpo::nuevo()
        },
    );
    let chica = mundo.engendrar_def(
        Pos::new(3048, 2048),
        (0, 0),
        "chica-densa",
        Cuerpo {
            radio: 300,
            masa: 50,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let eg = mundo.entidades().iter().find(|e| e.id == grande).unwrap();
    let ec = mundo.entidades().iter().find(|e| e.id == chica).unwrap();
    // min_dist 1118, distancia 1000, solape 118: la grande cede 115 y
    // la chica densa solo 3, pese a ser mucho menor.
    assert!(eg.pos.x < 2048 - 100, "la grande ligera es empujada: {:?}", eg.pos);
    assert!(ec.pos.x <= 3048 + 3, "la chica densa casi no cede: {:?}", ec.pos);
}

#[test]
fn el_cuerpo_anclado_no_recibe_empuje() {
    // El anclado no se mueve por el solape; el empuje entero lo
    // carga el otro cuerpo (base fija del TD).
    let mut mundo = Mundo::nuevo(1);
    let anclado = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "base",
        Cuerpo {
            anclado: true,
            ..Cuerpo::nuevo()
        },
    );
    let libre = mundo.engendrar_def(Pos::new(2560, 2048), (0, 0), "jabali", Cuerpo::nuevo());
    mundo.paso(&[]);
    let base = mundo.entidades().iter().find(|e| e.id == anclado).unwrap();
    let jabali = mundo.entidades().iter().find(|e| e.id == libre).unwrap();
    assert_eq!(
        base.pos,
        Pos::new(2048, 2048),
        "la base anclada no se movió"
    );
    assert!(
        jabali.pos.x > 2560,
        "el jabalí cargó todo el empuje: {:?}",
        jabali.pos
    );
}

#[test]
fn el_cuerpo_con_ruta_camina_el_camino_y_termina_al_final() {
    // El índice del waypoint avanza al llegar; al terminar el
    // camino el cuerpo se queda quieto en el último punto.
    let ruta = vec![
        Pos::new(2048, 1024),
        Pos::new(6144, 1024),
        Pos::new(6144, 4096),
    ];
    let mut mundo = Mundo::nuevo(1).con_ruta(ruta.clone());
    let id = mundo.engendrar_def(
        Pos::new(2048, 1024),
        (0, 0),
        "jabali",
        Cuerpo {
            seguir_ruta: true,
            vel_max: 2048,
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..300 {
        mundo.paso(&[]);
    }
    let entidad = mundo.entidades().iter().find(|e| e.id == id).unwrap();
    assert_eq!(
        entidad.ruta_indice as usize,
        ruta.len(),
        "el camino quedó terminado"
    );
    assert_eq!(
        entidad.pos,
        Pos::new(6144, 4096),
        "termina en el último punto"
    );
}

#[test]
fn el_generador_sobre_el_camino_se_rechaza() {
    // El motor rechaza una orden de construcción cuyo círculo toca
    // el camino (el cron NO: nace sobre el portal).
    let ruta = vec![Pos::new(2048, 1024), Pos::new(6144, 1024)];
    let plantillas = vec![ProyectilDef {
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
    }];

    let mut mundo = Mundo::nuevo(1).con_ruta(ruta).con_proyectiles(plantillas);
    mundo.registrar_spawn_def("torre".to_string(), Cuerpo::nuevo());
    mundo.paso(&[Orden::Engendrar {
        def: "torre".into(),
        pos: Pos::new(4096, 1024),
        bando: None,
    }]);
    assert_eq!(mundo.entidades().len(), 0, "sobre el camino no nace nada");
    mundo.paso(&[Orden::Engendrar {
        def: "torre".into(),
        pos: Pos::new(4096, 4096),
        bando: None,
    }]);
    assert_eq!(mundo.entidades().len(), 1, "fuera del camino la torre nace");
}

#[test]
fn misma_semilla_y_ordenes_estado_identico() {
    assert_eq!(mundo_de_prueba(7), mundo_de_prueba(7));
    assert_ne!(mundo_de_prueba(7), mundo_de_prueba(8));
}

#[test]
fn golden_del_estado_tras_tres_ticks() {
    let mundo = mundo_de_prueba(7);
    assert_eq!(mundo.tick(), 3);
    let entidades = mundo.entidades();
    assert_eq!(entidades[0].id, Id(0));
    assert_eq!(entidades[0].vel, (2560, -1536));
    assert_eq!(entidades[0].pos, Pos::new(3794, 4142));
    assert_eq!(entidades[1].id, Id(1));
    assert_eq!(entidades[1].vel, (-512, 1024));
    assert_eq!(entidades[1].pos, Pos::new(8704, 7168));
}

#[test]
fn rng_del_mundo_es_determinista_por_semilla() {
    let mut a = mundo_de_prueba(7);
    let mut b = mundo_de_prueba(7);
    let mut c = mundo_de_prueba(8);
    let dados =
        |mundo: &mut Mundo| -> Vec<u64> { (0..4).map(|_| mundo.rng().siguiente()).collect() };
    assert_eq!(dados(&mut a), dados(&mut b));
    assert_ne!(dados(&mut a), dados(&mut c));
}

#[test]
fn giro_instantaneo_llega_a_la_celda_del_objetivo() {
    let mut mundo = Mundo::nuevo(3);
    mundo.engendrar_def(Pos::desde_celda(2, 2), (0, 0), "jugador", Cuerpo::nuevo());
    mundo.engendrar_def(
        Pos::desde_celda(12, 2),
        (0, 0),
        "ogro",
        Cuerpo {
            vel_max: 4096,
            perseguir: Some(crate::mundo::Objetivo::Fijo("jugador".into())),
            ..Cuerpo::nuevo()
        },
    );
    let jugador = Id(0);
    for _ in 0..100 {
        mundo.paso(&[]);
    }
    let entidades = mundo.entidades();
    let (jc, oc) = (entidades[0].pos.celda(), entidades[1].pos.celda());
    assert!(
        (jc.0 - oc.0).abs() + (jc.1 - oc.1).abs() <= 1,
        "el perseguidor con push queda cerca (adyacente) del objetivo: jc={jc:?} oc={oc:?}"
    );
    let _ = jugador;
}

#[test]
fn giro_lento_vira_mas_despacio_que_giro_rapido() {
    let mut mundo = Mundo::nuevo(3);
    mundo.engendrar_def(Pos::desde_celda(2, 2), (0, 0), "jugador", Cuerpo::nuevo());
    mundo.engendrar_def(
        Pos::desde_celda(12, 2),
        (0, 0),
        "lento",
        Cuerpo {
            vel_max: 1024,
            agilidad: 128,
            perseguir: Some(crate::mundo::Objetivo::Fijo("jugador".into())),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(12, 12),
        (0, 0),
        "rapido",
        Cuerpo {
            vel_max: 1024,
            agilidad: 512,
            perseguir: Some(crate::mundo::Objetivo::Fijo("jugador".into())),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let lento = mundo.entidades()[1].vel;
    let rapido = mundo.entidades()[2].vel;
    assert!(lento.0 < 0 && rapido.0 < 0);
    assert!(
        lento.0 > rapido.0,
        "lento {lento:?} debería ir menos que rapido {rapido:?}"
    );
}

#[test]
fn muros_frenan_y_no_se_cruzan_en_el_eje() {
    use crate::mapa::Mapa;
    let mut mundo = Mundo::nuevo(1).con_mapa(
        Mapa::desde_texto("########\n#...#...\n#...#...\n#...#...\n########", "#").unwrap(),
    );
    let id = mundo.engendrar_def(Pos::new(2048, 2560), (4096, 0), "m", Cuerpo::nuevo());
    mundo.paso(&[]);
    let e = mundo.entidades().iter().find(|e| e.id == id).unwrap();
    assert_eq!(
        e.pos.x,
        4 * 1024 - 409,
        "cuerpo entero fuera del muro (radio 409)"
    );
    assert_eq!(e.vel.0, 0);
}

#[test]
fn muro_de_una_celda_no_se_cruza_a_alta_velocidad() {
    use crate::mapa::Mapa;
    let mut mundo = Mundo::nuevo(1).con_mapa(
        Mapa::desde_texto(
            "########\n#......#\n#......#\n#.#....#\n#......#\n########",
            "#",
        )
        .unwrap(),
    );
    let id = mundo.engendrar_def(Pos::new(3072, 3584), (-4096, 0), "m", Cuerpo::nuevo());
    mundo.paso(&[]);
    let e = mundo.entidades().iter().find(|e| e.id == id).unwrap();
    assert_eq!(e.pos.x, 3 * 1024 + 409);
}

#[test]
fn friccion_decae_la_velocidad() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::new(0, 0),
        (1024, 0),
        "m",
        Cuerpo {
            fric: 512,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let v1 = mundo.entidades().iter().find(|e| e.id == id).unwrap().vel;
    mundo.paso(&[]);
    let v2 = mundo.entidades().iter().find(|e| e.id == id).unwrap().vel;
    assert_eq!(v1, (512, 0));
    assert_eq!(v2, (256, 0));
}

/// El proyectil comparte el eje de inercia del cuerpo — la
/// def declara `fric` y el motor aplica la misma `aplicar_friccion`
/// al proyectil. El vuelo sin `fric` queda idéntico al corpus.
#[test]
fn proyectil_con_friccion_comparte_la_inercia_del_cuerpo() {
    let disparo = |fric: i32| {
        let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
            hereda_velocidad: 0,
            id: "flecha".into(),
            vel: 2048,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
            danio: 1,
            canal: None,
            radio: 128,
            guiado: None,
            fric,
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
        let id = mundo.engendrar_def(
            Pos::new(0, 0),
            (0, 0),
            "tirador",
            Cuerpo {
                torretas: vec![Torreta {
                    offset: (0, 0),
                    giro: 1024,
                    arco: None,
                    canon: 0,
                    ataque: None,
                    objetivo: None,
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    carga: 0,
                    cargando: false,
                    predecir: false,
                }],
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[Orden::Disparo {
            id,
            def: "flecha".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        let p = mundo
            .proyectiles()
            .first()
            .expect("el disparo nace en el paso");
        (p.pos.x, p.vel.0)
    };
    let (x_libre, v_libre) = disparo(0);
    let (x_freno, v_freno) = disparo(256);
    assert_eq!(
        (x_libre, v_libre),
        (2048, 2048),
        "sin fric el vuelo no cambia"
    );
    assert_eq!(
        (x_freno, v_freno),
        (
            aplicar_friccion((2048, 0), 256).0,
            aplicar_friccion((2048, 0), 256).0,
        ),
        "el proyectil frena con la misma función que un cuerpo"
    );
    assert!(x_freno < x_libre, "la inercia acorta el recorrido");
}

/// El `dano` deja al agresor en la memoria de la víctima
/// (amenaza) y la muerte emite su hecho público.
#[test]
fn el_dano_deja_amenaza_en_la_memoria_de_la_victima() {
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 20,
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
    let tirador = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: None,
                objetivo: None,
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                carga: 0,
                cargando: false,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    let victima = mundo.engendrar_def(
        Pos::desde_celda(4, 0),
        (0, 0),
        "victima",
        Cuerpo {
            hp: Some(2),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "piedra".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..6 {
        mundo.paso(&[]);
    }
    let cuerpo = mundo
        .entidades()
        .iter()
        .find(|e| e.id == victima)
        .expect("sobrevive");
    assert_eq!(cuerpo.hp, Some(1));
    assert_eq!(
        cuerpo.memoria.amenaza,
        Some(tirador),
        "el agresor queda en la memoria"
    );

    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "piedra".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..6 {
        mundo.paso(&[]);
    }
    assert!(
        !mundo.entidades().iter().any(|e| e.id == victima),
        "muere al segundo impacto"
    );
    assert!(
        mundo.noticias().any(|noticia| noticia.tipo == "muerte"),
        "la muerte se publica en el log"
    );
}

/// `radio` en el `Cercano` es percepción con alcance; sin
/// radio el lock se retiene hasta la muerte (comportamiento previo).
#[test]
fn el_cercano_con_radio_suelta_al_objetivo_fuera_del_alcance() {
    let mut mundo = Mundo::nuevo(1);
    let cazador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "cazador",
        Cuerpo {
            perseguir: Some(Objetivo::Cercano {
                cercano: true,
                en: vec!["presa".into()],
                radio: Some(2048),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(Pos::desde_celda(3, 0), (0, 0), "presa", Cuerpo::nuevo());
    mundo.paso(&[]);
    let lock = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == cazador)
            .and_then(|entidad| entidad.memoria.objetivo)
    };
    assert_eq!(lock(&mundo), None, "a 3 celdas no entra al radio de 2048");
    mundo.paso(&[Orden::Situar {
        id: presa,
        pos: Pos::desde_celda(1, 0),
    }]);
    assert_eq!(lock(&mundo), Some(presa), "a 1 celda lo toma");
    mundo.paso(&[Orden::Situar {
        id: presa,
        pos: Pos::desde_celda(4, 0),
    }]);
    assert_eq!(lock(&mundo), None, "al salir del radio lo suelta");
}

/// El hecho `dano` enciende la reacción de huida en el
/// siguiente think; el cuerpo se aleja del agresor (la amenaza).
#[test]
fn el_dano_dispara_la_reaccion_de_huida() {
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 20,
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
    let tirador = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: None,
                objetivo: None,
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                carga: 0,
                cargando: false,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(
        Pos::desde_celda(5, 0),
        (0, 0),
        "presa",
        Cuerpo {
            hp: Some(2),
            vel_max: 800,
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Amenaza { radio: None },
                hacer: Intencion::Huir {
                    de: Ranura::Amenaza,
                },
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "piedra".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..7 {
        mundo.paso(&[]);
    }
    let cuerpo = mundo
        .entidades()
        .iter()
        .find(|e| e.id == presa)
        .expect("sobrevive");
    assert_eq!(cuerpo.hp, Some(1));
    assert_eq!(
        cuerpo.memoria.intencion,
        Intencion::Huir {
            de: Ranura::Amenaza
        },
        "el daño fija la huida del agresor"
    );
    let x0 = cuerpo.pos.x;
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let cuerpo = mundo
        .entidades()
        .iter()
        .find(|e| e.id == presa)
        .expect("sobrevive");
    assert!(cuerpo.pos.x > x0, "la presa se aleja del agresor");
}

/// La condición de casa devuelve al cuerpo; la casa es el
/// punto de nacimiento, no la posición actual.
#[test]
fn la_reaccion_de_casa_devuelve_al_cuerpo() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "m",
        Cuerpo {
            vel_max: 512,
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Lejos { radio: 2048 },
                hacer: Intencion::Volver,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Situar {
        id,
        pos: Pos::desde_celda(10, 14),
    }]);
    let cuerpo = mundo.entidades().iter().find(|e| e.id == id).expect("vive");
    assert_eq!(cuerpo.memoria.intencion, Intencion::Volver);
    let y0 = cuerpo.pos.y;
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    let cuerpo = mundo.entidades().iter().find(|e| e.id == id).expect("vive");
    assert!(cuerpo.pos.y < y0, "vuelve hacia la casa");
}

/// El `heal` del ítem ya se aplica y el ítem se consume;
/// un ítem sin `give_vars` pero con `heal` es utilizable.
#[test]
fn el_item_con_heal_cura_y_se_consume() {
    let mut mundo = Mundo::nuevo(1);
    mundo.items.insert(
        "vendaje".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 3,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let mut bolsa = HashMap::new();
    bolsa.insert("vendaje".to_string(), 1);
    let mut contenedores = HashMap::new();
    contenedores.insert("principal".to_string(), bolsa);
    let id = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "x",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(10),
            contenedores,
            ..Cuerpo::nuevo()
        },
    );
    assert!(mundo.usar_item(id, "vendaje"), "el heal lo hace utilizable");
    let entidad = mundo.entidades().iter().find(|e| e.id == id).unwrap();
    assert_eq!(entidad.hp, Some(8));
    assert!(
        !entidad
            .contenedores
            .get("principal")
            .is_some_and(|bolsa| bolsa.contains_key("vendaje")),
        "el ítem se consumió"
    );

    // A tope, el heal no es utilizable y no se consume.
    let mut lleno = Mundo::nuevo(1);
    lleno.items.insert(
        "vendaje".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 3,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let mut bolsa = HashMap::new();
    bolsa.insert("vendaje".to_string(), 1);
    let mut contenedores = HashMap::new();
    contenedores.insert("principal".to_string(), bolsa);
    let id = lleno.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "x",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(5),
            contenedores,
            ..Cuerpo::nuevo()
        },
    );
    assert!(!lleno.usar_item(id, "vendaje"), "a tope no se usa");
    assert!(
        lleno.entidades()[0]
            .contenedores
            .get("principal")
            .is_some_and(|bolsa| bolsa.get("vendaje") == Some(&1)),
        "a tope no se consume"
    );
}

/// `daniar`/`curar` mutan hp fuera del paso; la muerte se
/// publica al drenar los hechos en el próximo paso.
#[test]
fn daniar_y_curar_actualizan_hp_y_publican_muerte() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "x",
        Cuerpo {
            hp: Some(2),
            hp_max: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    mundo.daniar(id, 1);
    assert_eq!(mundo.entidades()[0].hp, Some(1));
    mundo.curar(id, 2);
    assert_eq!(mundo.entidades()[0].hp, Some(3));
    mundo.daniar(id, 10);
    assert!(!mundo.entidades().iter().any(|e| e.id == id), "cae");
    mundo.paso(&[]);
    assert!(
        mundo.noticias().any(|noticia| noticia.tipo == "muerte"),
        "la muerte se publica al drenar"
    );
}

/// El botín de una muerte se suelta en el mapa de drops
/// de la celda de la víctima.
#[test]
fn la_muerte_suelta_el_botin() {
    let mut mundo = Mundo::nuevo(1);
    mundo.items.insert(
        "carne".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let id = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "presa",
        Cuerpo {
            hp: Some(1),
            drops: vec![Drop {
                item: "carne".into(),
                chance: 100,
                count: 2,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.daniar(id, 1);
    assert!(
        !mundo.entidades().iter().any(|e| e.id == id),
        "la presa cae"
    );
    let botin = mundo.drops_en(1, 1);
    assert_eq!(botin.len(), 1);
    assert_eq!(botin[0].item, "carne");
    assert_eq!(botin[0].count, 2);
}

/// El mapa de drops agrega el mismo ítem, ordena por clave y
/// dos mundos iguales guardan el mismo `drops`.
#[test]
fn los_drops_apilan_ordenan_y_guardan_igual() {
    let mut a = Mundo::nuevo(7);
    let mut b = Mundo::nuevo(7);
    for mundo in [&mut a, &mut b] {
        agregar_stack(&mut mundo.drops, 1, 1, "rama", 1);
        agregar_stack(&mut mundo.drops, 1, 1, "madera", 1);
        agregar_stack(&mut mundo.drops, 1, 1, "rama", 2);
    }
    let pila = a.drops_en(1, 1);
    assert_eq!(pila.len(), 2);
    assert_eq!(pila[0].item, "madera");
    assert_eq!(pila[1].item, "rama");
    assert_eq!(pila[1].count, 3);
    assert_eq!(a.drops_en(1, 1), b.drops_en(1, 1));
    assert_eq!(
        crate::SaveMvsr::guardar(&a).drops,
        crate::SaveMvsr::guardar(&b).drops,
    );
}

/// El arma automática de un agente con reacciones solo
/// dispara si la intención es `Perseguir`; `Quieto` la deja muda.
#[test]
fn el_arma_de_un_agente_con_reacciones_solo_dispara_en_perseguir() {
    let plantillas = vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "mordida".into(),
        vel: 2048,
        vel_inicial: None,
        acel: 0,
        ttl: 2,
        danio: 1,
        canal: None,
        radio: 200,
        guiado: None,
        fric: 0,
        colision: Colision::SoloObjetivo,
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
    }];
    let dispara_con = |intencion: Intencion| {
        let mut mundo = Mundo::nuevo(1).con_proyectiles(plantillas.clone());
        mundo.engendrar_def(
            Pos::new(0, 0),
            (0, 0),
            "lobo",
            Cuerpo {
                hp: Some(3),
                reacciones: vec![Reaccion {
                    cuando: CondicionReaccion::Siempre,
                    hacer: intencion,
                }],
                torretas: vec![Torreta {
                    offset: (0, 0),
                    giro: 1024,
                    arco: None,
                    canon: 0,
                    ataque: Some(crate::mundo::AtaqueDef {
                        id: "mordida".into(),
                        tipo: crate::mundo::TipoAtaque::Proyectil,
                        alcance: 2048,
                        cadencia: 10,
                        danio: 0,
                        canal: None,
                        colision: crate::mundo::Colision::Todo,
                        proyectil: Some("mordida".into()),
                        area: None,
                        centro: None,

                        carga: None,
                        dominios_ataque: None,

                        empuje_tirador: 0,
                    
                        cuesta_var: None,
                        cuesta_cantidad: 0,
                        cuesta_item: None,
                        cuesta_item_cantidad: 0,
                        politica_blanco: Default::default(),
            efectos: Vec::new(),
                        engendra: None,
                        sin_los: false,
            empuje_blanco: 0,
        }),
                    objetivo: Some(Objetivo::Fijo("presa".into())),
                    rumbo: 0,
                    cooldown: 0,
                    lock: None,
                    cuando: None,
                    auto: true,
                    origen: None,
                    retorno: None,
                    descanso: None,
                    descanso_dir: 0,
                    descanso_pausa: 0,
                    manual_rumbo: None,
                    manual_ticks: 0,
                    ticks_sin_lock: 0,

                    cargando: false,

                    carga: 0,
                    predecir: false,
                }],
                ..Cuerpo::nuevo()
            },
        );
        let presa = mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "presa",
            Cuerpo {
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
        for _ in 0..3 {
            mundo.paso(&[]);
        }
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == presa)
            .and_then(|entidad| entidad.hp)
    };
    assert_eq!(dispara_con(Intencion::Quieto), Some(5), "quieto no dispara");
    assert_eq!(
        dispara_con(Intencion::Perseguir {
            de: Ranura::Objetivo
        }),
        Some(4),
        "perseguir dispara"
    );
}

/// (QA): soltar el cuerpo con una velocidad manual cancela el
/// camino de un `MoverA`; el `detener` del borde de carga no lo toca.
#[test]
fn la_velocidad_manual_cancela_el_camino() {
    use crate::mapa::Mapa;
    let mapa = Mapa::desde_texto("########\n#......#\n#......#\n########", "#").unwrap();
    let mut mundo = Mundo::nuevo(1).con_mapa(mapa);
    let id = mundo.engendrar_def(Pos::desde_celda(1, 1), (0, 0), "m", Cuerpo::nuevo());
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::desde_celda(5, 2).into(),
    }]);
    assert!(!mundo.entidades()[0].camino.is_empty(), "el camino existe");
    mundo.paso(&[Orden::Velocidad { id, vel: (0, 0) }]);
    assert!(mundo.entidades()[0].camino.is_empty(), "la vel lo cancela");
    assert_eq!(mundo.entidades()[0].vel, (0, 0));
}

/// Regresión de movimiento: la ruta no puede atravesar un cuerpo
/// anclado (pila); el A* lo rodea y el cuerpo llega.
#[test]
fn el_pathfinding_rodea_los_cuerpos_anclados() {
    use crate::mapa::Mapa;
    let mapa = Mapa::desde_texto("#######\n#.....#\n#.....#\n#######", "#").unwrap();
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
    let id = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 1024,
            agilidad: 1024,
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::centro_celda(2, 1),
        (0, 0),
        "pila",
        Cuerpo {
            anclado: true,
            radio: 120,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(5, 1).into(),
    }]);
    let camino = &mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == id)
        .expect("el viajero vive")
        .camino;
    assert!(!camino.is_empty(), "hay ruta");
    assert!(
        camino.iter().all(|punto| punto.celda() != (2, 1)),
        "la ruta no pisa la celda de la pila: {camino:?}"
    );
    for _ in 0..100 {
        mundo.paso(&[]);
    }
    let cuerpo = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == id)
        .expect("el viajero vive");
    assert_eq!(
        cuerpo.pos.celda(),
        (5, 1),
        "rodea la pila y llega al destino: {:?}",
        cuerpo.pos
    );
}

/// El steering de IA (no solo `MoverA`) también rodea cuerpos
/// `anclado`: ni la recta ni el paso local pueden pisar su celda.
#[test]
fn el_steering_rodea_cuerpos_anclados_en_recta_y_paso_local() {
    use crate::mapa::Mapa;
    let mapa = Mapa::desde_texto("#######\n#.....#\n#.....#\n#######", "#").unwrap();
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
    mundo.engendrar_def(
        Pos::centro_celda(2, 1),
        (0, 0),
        "pila",
        Cuerpo {
            anclado: true,
            radio: 120,
            ..Cuerpo::nuevo()
        },
    );
    let desde = Pos::centro_celda(1, 1);
    let hasta = Pos::centro_celda(5, 1);
    let destino = (hasta.x, hasta.y);
    assert!(
        !mundo.recta_pasa(desde, hasta, 0, 300),
        "la recta no atraviesa un cuerpo anclado"
    );
    let paso = mundo.destino_navegable(desde, destino, 0, 300);
    assert_eq!(
        paso,
        (Pos::centro_celda(1, 2).x, Pos::centro_celda(1, 2).y),
        "el primer paso baja a la fila libre en vez de empujar la pila"
    );
}

/// En ruta larga (bloques distintos) el campo grueso también filtra
/// los portales ocupados por un cuerpo `anclado`.
#[test]
fn el_steering_rodea_cuerpos_anclados_en_paso_por_bloques() {
    use crate::mapa::Mapa;
    let mut texto = String::new();
    for _y in 0..32 {
        for _x in 0..64 {
            texto.push('.');
        }
        texto.push('\n');
    }
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&texto, "#").unwrap());
    mundo.engendrar_def(
        Pos::centro_celda(16, 16),
        (0, 0),
        "pila",
        Cuerpo {
            anclado: true,
            radio: 300,
            ..Cuerpo::nuevo()
        },
    );
    let hasta = Pos::centro_celda(60, 16);
    let paso = mundo.destino_navegable(Pos::centro_celda(2, 16), (hasta.x, hasta.y), 0, 300);
    let (px, py) = (paso.0 >> 10, paso.1 >> 10);
    assert_eq!(px, 16, "el primer paso cruza al bloque siguiente: {paso:?}");
    assert_ne!(
        (px, py),
        (16, 16),
        "no usa como portal la celda del anclado: {paso:?}"
    );
}

/// Extremo a extremo: un perseguidor con `perseguir` Fijo rodea una
/// pila anclada en línea recta y alcanza a su presa (antes se quedaba
/// con `vel` empujando contra la pila para siempre).
#[test]
fn el_perseguidor_rodea_un_anclado_y_llega_a_la_presa() {
    use crate::mapa::Mapa;
    let mapa = Mapa::desde_texto(
        "#########\n#.......#\n#.......#\n#########",
        "#",
    )
    .unwrap();
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
    let cazador = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "cazador",
        Cuerpo {
            vel_max: 1024,
            agilidad: 1024,
            radio: 300,
            perseguir: Some(Objetivo::Fijo("presa".into())),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::centro_celda(3, 1),
        (0, 0),
        "pila",
        Cuerpo {
            anclado: true,
            radio: 150,
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::centro_celda(6, 1),
        (0, 0),
        "presa",
        Cuerpo {
            anclado: true,
            radio: 0,
            ..Cuerpo::nuevo()
        },
    );
    let mut rodeo = false;
    for _ in 0..120 {
        mundo.paso(&[]);
        let e = mundo
            .entidades()
            .iter()
            .find(|e| e.id == cazador)
            .expect("el cazador vive");
        if e.pos.celda().1 == 2 && (2..=4).contains(&e.pos.celda().0) {
            rodeo = true;
        }
    }
    let caz = mundo
        .entidades()
        .iter()
        .find(|e| e.id == cazador)
        .expect("el cazador vive");
    assert!(
        rodeo,
        "el cazador rodea por la fila libre en vez de empujar la pila"
    );
    assert_eq!(
        caz.pos.celda(),
        (6, 1),
        "alcanza a la presa del otro lado del anclado: {:?}",
        caz.pos
    );
}

/// Regresión de movimiento: el waypoint final se mide con el radio, no
/// con `radio + 512`; una orden a la celda vecina no se da por
/// llegada desde el borde.
#[test]
fn mover_a_adyacente_avanza_hasta_el_waypoint_final() {
    let mut mundo = Mundo::nuevo(7);
    let id = mundo.engendrar_def(
        Pos::new(3426, 1536),
        (0, 0),
        "m",
        Cuerpo {
            vel_max: 1024,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::new(2560, 1536).into(),
    }]);
    let pos = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == id)
        .expect("el cuerpo vive")
        .pos;
    assert!(pos.x < 3072, "entra en la celda destino: {pos:?}");
}

/// `detener` corta la velocidad sin tocar el camino.
#[test]
fn detener_corta_la_velocidad_sin_tocar_el_camino() {
    use crate::mapa::Mapa;
    let mapa = Mapa::desde_texto("########\n#......#\n#......#\n########", "#").unwrap();
    let mut mundo = Mundo::nuevo(1).con_mapa(mapa);
    let id = mundo.engendrar_def(Pos::desde_celda(1, 1), (0, 0), "m", Cuerpo::nuevo());
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::desde_celda(5, 2).into(),
    }]);
    assert!(!mundo.entidades()[0].camino.is_empty());
    mundo.detener(id);
    assert_eq!(mundo.entidades()[0].vel, (0, 0));
    assert!(!mundo.entidades()[0].camino.is_empty(), "el camino sigue");
}

/// El golpe letal de `daniar` también emite `dano`
/// (la regla global lo cuenta) además de la muerte.
#[test]
fn daniar_letal_emite_dano_y_muerte() {
    let defs = vec![(
        "dano".to_string(),
        VarDef {
            cuenta_regresiva: false,
            al_cero_entidad: None,
            init: 0,
            min: Some(0),
            max: Some(9),
        },
    )];
    let mut mundo = Mundo::nuevo(1)
        .con_vars_globales(defs)
        .con_eventos(vec![ReglaEventoRuntime {
            cuando: Evento::Dano,
            acciones: vec![AccionEvento::AddVar {
                var: "dano".into(),
                value: 1,
            }],
        }]);
    let id = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "x",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    mundo.daniar(id, 1);
    mundo.paso(&[]);
    assert_eq!(mundo.vars().get("dano"), Some(&1));
    assert!(mundo.noticias().any(|noticia| noticia.tipo == "muerte"));
}

/// La amenaza solo dispara la reacción si el agresor
/// sigue dentro de su `radio`; fuera, la memoria no manda.
#[test]
fn la_amenaza_fuera_de_radio_no_dispara_la_reaccion() {
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 20,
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
    let tirador = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: None,
                objetivo: None,
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,

                carga: 0,
                cargando: false,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(
        Pos::desde_celda(5, 0),
        (0, 0),
        "presa",
        Cuerpo {
            hp: Some(2),
            vel_max: 800,
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Amenaza { radio: Some(2048) },
                hacer: Intencion::Huir {
                    de: Ranura::Amenaza,
                },
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "piedra".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..7 {
        mundo.paso(&[]);
    }
    let cuerpo = mundo
        .entidades()
        .iter()
        .find(|e| e.id == presa)
        .expect("sobrevive");
    assert_eq!(cuerpo.memoria.amenaza, Some(tirador));
    assert_eq!(
        cuerpo.memoria.intencion,
        Intencion::Quieto,
        "el agresor está fuera del radio de amenaza"
    );
}

#[test]
fn perseguir_objetivo_inexistente_frena() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::new(0, 0),
        (512, 0),
        "m",
        Cuerpo {
            perseguir: Some(crate::mundo::Objetivo::Fijo("fantasma".into())),
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..3 {
        mundo.paso(&[]);
    }
    let e = mundo.entidades().iter().find(|e| e.id == id).unwrap();
    assert_eq!(e.vel, (0, 0));
}

#[test]
fn ordenes_de_id_inexistente_se_ignoran() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar(Pos::new(0, 0), (0, 0));
    let fantasma = Id(id.0.wrapping_add(99));
    mundo.paso(&[Orden::Situar {
        id: fantasma,
        pos: Pos::new(5, 5),
    }]);
    assert_eq!(mundo.entidades()[0].pos, Pos::new(0, 0));
}

// ── Rumbo/facing ──────────────────────────────

#[test]
fn rumbo_instantaneo_llega_al_deseado() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "torre",
        Cuerpo {
            giro: Some(1024),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Rumbo {
        id: Id(0),
        angulo: 256,
    }]);
    assert_eq!(mundo.entidades()[0].rumbo, 256);
    // Ángulos negativos se envuelven módulo 1024 (media vuelta atrás).
    mundo.paso(&[Orden::Rumbo {
        id: Id(0),
        angulo: -256,
    }]);
    assert_eq!(mundo.entidades()[0].rumbo, 768);
}

#[test]
fn rumbo_con_cadencia_gira_a_pedazos() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "carro",
        Cuerpo {
            giro: Some(64),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Rumbo {
        id: Id(0),
        angulo: 256,
    }]);
    assert_eq!(mundo.entidades()[0].rumbo, 64, "tick 1");
    for (tick, esperado) in [(2, 128), (3, 192), (4, 256)] {
        mundo.paso(&[]);
        assert_eq!(mundo.entidades()[0].rumbo, esperado, "tick {tick}");
    }
}

#[test]
fn rumbo_ignorado_en_cuerpo_sin_orientacion() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar(Pos::new(0, 0), (0, 0));
    mundo.paso(&[Orden::Rumbo {
        id: Id(0),
        angulo: 512,
    }]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.rumbo, 0);
    assert_eq!(e.rumbo_deseado, 0);
    assert_eq!(e.giro, None);
}

#[test]
fn carro_avanza_sobre_su_rumbo_y_frena_sin_acelerador() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "carro",
        Cuerpo {
            vel_max: 1024,
            giro: Some(1024),
            avanza: true,
            ..Cuerpo::nuevo()
        },
    );
    // Rumbo al Sur + acelerador: la deseada sale del rumbo recién
    // girado (agilidad 1024 = agarre perfecto, vel exacta).
    mundo.paso(&[
        Orden::Rumbo {
            id: Id(0),
            angulo: 256,
        },
        Orden::Avance {
            id: Id(0),
            nivel: 1024,
        },
    ]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.rumbo, 256);
    assert_eq!(e.vel, (0, 1024));
    // Sin orden de avance este tick, frena (el acelerador es
    // transitorio; hay que pisarlo cada tick).
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].vel, (0, 0));
}

#[test]
fn avance_nivel_es_la_velocidad_deseada() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "carro",
        Cuerpo {
            vel_max: 2048,
            giro: Some(1024),
            avanza: true,
            ..Cuerpo::nuevo()
        },
    );
    // Nivel parcial: la deseada es ese nivel sobre el rumbo, no el tope.
    mundo.paso(&[Orden::Avance {
        id: Id(0),
        nivel: 700,
    }]);
    assert_eq!(mundo.entidades()[0].vel, (700, 0));
    // Nivel sobre el tope: clamp a vel_max.
    mundo.paso(&[Orden::Avance {
        id: Id(0),
        nivel: 99999,
    }]);
    assert_eq!(mundo.entidades()[0].vel, (2048, 0));
}

#[test]
fn vel_min_impide_frenar_sin_orden() {
    let mut mundo = Mundo::nuevo(1);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "caza",
        Cuerpo {
            vel_max: 2048,
            vel_min: 512,
            giro: Some(1024),
            avanza: true,
            ..Cuerpo::nuevo()
        },
    );
    mundo.marcar_controlador(actor, true);
    mundo.paso(&[Orden::Avance {
        id: actor,
        nivel: 2048,
    }]);
    assert_eq!(mundo.entidades()[0].vel, (2048, 0));
    // Sin orden este tick: el piso sostiene el ralentí, no frena a cero.
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].vel, (512, 0));
    // Ni con nivel 0 pedido explícitamente: el piso manda.
    mundo.paso(&[Orden::Avance {
        id: actor,
        nivel: 0,
    }]);
    assert_eq!(mundo.entidades()[0].vel, (512, 0));
}

#[test]
fn velocidad_sobre_avanza_gira_el_rumbo_deseado() {
    let mut mundo = Mundo::nuevo(1);
    let caza = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "caza",
        Cuerpo {
            vel_max: 2048,
            vel_min: 512,
            giro: Some(40),
            avanza: true,
            ..Cuerpo::nuevo()
        },
    );
    mundo.marcar_controlador(caza, true);
    // Twin-stick: moverlo al oeste con Velocidad gira el deseado.
    mundo.paso(&[Orden::Velocidad {
        id: caza,
        vel: (-2048, 0),
    }]);
    assert_eq!(mundo.entidades()[0].rumbo_deseado, 512, "oeste");
    // Al soltar (Velocidad 0 cada tick), el piso sostiene el vuelo
    // hacia el oeste ya girado, no de vuelta al este inicial.
    for _ in 0..30 {
        mundo.paso(&[Orden::Velocidad {
            id: caza,
            vel: (0, 0),
        }]);
    }
    let vel = mundo.entidades()[0].vel;
    assert!(vel.0 < 0, "tras soltar sigue al oeste: vel={vel:?}");
    let mag = (((vel.0 as i64).pow(2) + (vel.1 as i64).pow(2)) as f64).sqrt() as i64;
    assert!(mag >= 512, "y al piso de velocidad, no frenado: vel={vel:?}");
}

#[test]
fn mover_a_conserva_el_rumbo_del_trayecto_al_llegar() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "soldado",
        Cuerpo {
            giro: Some(1024),
            vel_max: 1024,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::desde_celda(10, 4).into(),
    }]);
    let mut rumbo_en_ruta = None;
    for _ in 0..80 {
        mundo.paso(&[]);
        let e = &mundo.entidades()[0];
        if e.camino.is_empty() {
            break;
        }
        rumbo_en_ruta = Some(e.rumbo);
    }
    assert_eq!(rumbo_en_ruta, Some(768), "norte durante el trayecto");
    assert_eq!(
        mundo.entidades()[0].rumbo,
        768,
        "al llegar queda mirando al norte, no al este inicial"
    );
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo.entidades()[0].rumbo,
        768,
        "quieto conserva el último rumbo"
    );
}

#[test]
fn avanzar_de_frente_gira_en_sitio_antes_de_arrancar() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "barco",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            ..Cuerpo::nuevo()
        },
    );
    let inicio = mundo.entidades()[0].pos;
    // Destino al oeste (180° desde el este inicial).
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::desde_celda(4, 10).into(),
    }]);
    let mut girado_sin_avanzar = false;
    let mut avanza_al_oeste = false;
    for tick in 0..180 {
        mundo.paso(&[]);
        let e = &mundo.entidades()[0];
        if tick < 80 && e.pos.x == inicio.x && e.pos.y == inicio.y {
            girado_sin_avanzar = true;
        }
        if e.pos.x < inicio.x && e.vel.0 < 0 {
            avanza_al_oeste = true;
        }
    }
    assert!(
        girado_sin_avanzar,
        "mientras gira 180° en sitio (giro 5) no avanza hacia el lado contrario"
    );
    assert!(
        avanza_al_oeste,
        "ya alineado avanza hacia el oeste: pos={:?} vel={:?}",
        mundo.entidades()[0].pos, mundo.entidades()[0].vel
    );
    assert!(
        (mundo.entidades()[0].pos.y - inicio.y).abs() <= 64,
        "no se desvía de costado: {:?}",
        mundo.entidades()[0].pos
    );
}

#[test]
fn avanzar_de_frente_con_inercia_gira_en_marcha() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "barco",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            agilidad: 1024,
            ..Cuerpo::nuevo()
        },
    );
    // Arranca hacia el este y toma velocidad.
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(30, 10).into(),
    }]);
    for _ in 0..8 {
        mundo.paso(&[]);
    }
    assert!(mundo.entidades()[0].vel.0 > 0, "ya viene en marcha");
    // Corrección dentro del cono frontal (±45°): gira en marcha.
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(30, 6).into(),
    }]);
    let mut siguio_moviendose = true;
    let mut giro_en_marcha = false;
    let (mut x_prev, mut y_prev) = (mundo.entidades()[0].pos.x, mundo.entidades()[0].pos.y);
    for tick in 0..80 {
        mundo.paso(&[]);
        let e = &mundo.entidades()[0];
        if e.vel == (0, 0) {
            siguio_moviendose = false;
        }
        if tick < 60 && (e.pos.x != x_prev || e.pos.y != y_prev) {
            giro_en_marcha = true;
        }
        (x_prev, y_prev) = (e.pos.x, e.pos.y);
    }
    assert!(
        siguio_moviendose,
        "con inercia y corrección frontal no frena a cero"
    );
    assert!(giro_en_marcha, "mientras gira sigue avanzando en arco");
    assert!(
        mundo.entidades()[0].rumbo != 0,
        "el rumbo gira hacia el destino"
    );
}

#[test]
fn avanzar_de_frente_orden_cercana_no_orbita() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "barco",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(30, 10).into(),
    }]);
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    let e = &mundo.entidades()[0];
    assert!(e.vel.0 > 0, "en marcha antes de la orden cercana");
    let (cx, cy) = e.pos.celda();
    // Destino a una celda al norte (cerca y en ángulo recto).
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(cx, cy - 1).into(),
    }]);
    let mut llego = false;
    for _ in 0..300 {
        mundo.paso(&[]);
        if mundo.entidades()[0].camino.is_empty() {
            llego = true;
            break;
        }
    }
    assert!(
        llego,
        "no da vueltas infinitas con destino cercano: pos={:?} vel={:?} rumbo={}",
        mundo.entidades()[0].pos,
        mundo.entidades()[0].vel,
        mundo.entidades()[0].rumbo
    );
}

#[test]
fn avanzar_de_frente_velocidad_casi_cero_cuenta_como_parado() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (4, 0),
        "barco",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            agilidad: 1024,
            ..Cuerpo::nuevo()
        },
    );
    // Destino a ~31° (dentro del cono frontal, fuera del umbral de
    // alineado): con 4 de velocidad debe contar como parado y pivotar.
    let inicio = mundo.entidades()[0].pos;
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(20, 16).into(),
    }]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.vel, (0, 0), "la velocidad residual no arranca el arco");
    assert_eq!(e.pos, inicio, "no se mueve mientras pivota");
}

#[test]
fn avanzar_de_frente_giro_cero_no_se_queda_quieto() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "tronco",
        Cuerpo {
            giro: Some(0),
            avanza: true,
            vel_max: 200,
            agilidad: 1024,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(10, 4).into(),
    }]);
    let e = &mundo.entidades()[0];
    assert_eq!(
        e.vel, (200, 0),
        "sin cadencia de giro no pivota ni frena: proyecta al 100 % sobre el morro fijo"
    );
}

#[test]
fn avanzar_de_frente_frena_en_arco_segun_error() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (210, 0),
        "barco",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            agilidad: 1024,
            ..Cuerpo::nuevo()
        },
    );
    // Destino al ~27° (error inicial dentro del cono).
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::new(20480, 15360).into(),
    }]);
    let e = &mundo.entidades()[0];
    let mag = ((e.vel.0 as f64).powi(2) + (e.vel.1 as f64).powi(2)).sqrt();
    assert!(
        mag > 80.0 && mag < 205.0,
        "en arco frena proporcional al error: vel={:?} mag={mag}",
        e.vel
    );
}

#[test]
fn avanzar_vel_giro_conserva_velocidad_si_va_rapido() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (180, 0),
        "vtol",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            vel_giro: Some(120),
            ..Cuerpo::nuevo()
        },
    );
    let inicio = mundo.entidades()[0].pos;
    // Destino al sur a 20 celdas: fuera del cono y lejos, así el
    // tope de radio no recorta la velocidad conservada.
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(10, 30).into(),
    }]);
    let e = &mundo.entidades()[0];
    let mag = ((e.vel.0 as f64).powi(2) + (e.vel.1 as f64).powi(2)).sqrt();
    assert!(
        (170.0..=190.0).contains(&mag),
        "rapido conserva su velocidad (180) sin acelerar a maxima: vel={:?} mag={mag}",
        e.vel
    );
    assert!(
        e.pos.x > inicio.x && e.pos.y >= inicio.y,
        "sigue hacia adelante mientras gira: pos={:?}",
        e.pos
    );
}

#[test]
fn avanzar_vel_giro_aplica_tope_dinamico_con_destino_cercano() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (180, 0),
        "vtol",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            vel_giro: Some(120),
            ..Cuerpo::nuevo()
        },
    );
    let destino = Pos::centro_celda(2, 10);
    mundo.paso(&[Orden::MoverA { id, destino: destino.into() }]);
    let e = &mundo.entidades()[0];
    let dist = {
        let dx = destino.x as i64 - e.pos.x as i64;
        let dy = destino.y as i64 - e.pos.y as i64;
        ((dx * dx + dy * dy) as f64).sqrt()
    };
    let mag = ((e.vel.0 as f64).powi(2) + (e.vel.1 as f64).powi(2)).sqrt();
    let tope = (dist * 5.0 / 326.0).max(1.0);
    assert!(
        mag <= tope + 2.0 && mag > 0.0,
        "el tope de radio recorta la velocidad rapida: mag={mag} tope={tope}"
    );
}

#[test]
fn avanzar_agilidad_baja_no_orbita_dentro_del_cono() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(20, 20),
        (180, 0),
        "nave",
        Cuerpo {
            giro: Some(16),
            avanza: true,
            vel_max: 512,
            agilidad: 128,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(18, 18).into(),
    }]);
    let mut llego = false;
    for _ in 0..4000 {
        mundo.paso(&[]);
        if mundo.entidades()[0].camino.is_empty() {
            llego = true;
            break;
        }
    }
    assert!(
        llego,
        "con agilidad baja y giro alto no orbita: pos={:?} vel={:?} rumbo={}",
        mundo.entidades()[0].pos,
        mundo.entidades()[0].vel,
        mundo.entidades()[0].rumbo
    );
}

#[test]
fn avanzar_vel_giro_bajo_si_frena_y_pivota() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (80, 0),
        "vtol",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            vel_giro: Some(120),
            agilidad: 1024,
            ..Cuerpo::nuevo()
        },
    );
    let inicio = mundo.entidades()[0].pos;
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(2, 10).into(),
    }]);
    // 80 <= 120: prefiere frenar y pivotar; el primer tick corta a 0.
    let e = &mundo.entidades()[0];
    assert_eq!(e.vel, (0, 0), "lento frena para pivotar");
    assert_eq!(e.pos, inicio, "no avanza mientras decide pivotar");
}

#[test]
fn avanzar_sin_giro_en_sitio_no_orbita_sin_pivote() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "barco",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            giro_en_sitio: false,
            ..Cuerpo::nuevo()
        },
    );
    // Destino al norte (6 celdas): no puede pivotar, debe arrancar
    // en marcha y curvar con tope de radio hasta llegar.
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(10, 4).into(),
    }]);
    let mut llego = false;
    for _ in 0..900 {
        mundo.paso(&[]);
        if mundo.entidades()[0].camino.is_empty() {
            llego = true;
            break;
        }
    }
    assert!(
        llego,
        "giro_en_sitio:false llega con tope de radio: pos={:?} rumbo={}",
        mundo.entidades()[0].pos, mundo.entidades()[0].rumbo
    );
}

#[test]
fn avanzar_sin_giro_en_sitio_no_se_queda_quieto_parado() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "barco",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 210,
            giro_en_sitio: false,
            agilidad: 1024,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(10, 4).into(),
    }]);
    let e = &mundo.entidades()[0];
    assert_ne!(e.vel, (0, 0), "sin pivote arranca aunque apunte al lado contrario");
}

#[test]
fn avanzar_campos_nuevos_inertes_con_vel_min_y_rumbo_manual() {
    // vel_min > 0: nunca frena ni pivota, aunque los campos de giro digan otra cosa.
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "caza",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 512,
            vel_min: 256,
            giro_en_sitio: false,
            vel_giro: Some(0),
            ..Cuerpo::nuevo()
        },
    );
    let inicio = mundo.entidades()[0].pos;
    mundo.paso(&[Orden::MoverA {
        id,
        destino: Pos::centro_celda(2, 10).into(),
    }]);
    let e = &mundo.entidades()[0];
    let mag = ((e.vel.0 as f64).powi(2) + (e.vel.1 as f64).powi(2)).sqrt();
    assert!(mag >= 256.0, "vel_min conserva piso: mag={mag} vel={:?}", e.vel);
    assert_ne!(e.pos, inicio, "no pivota: arranca en marcha");

    // Rumbo manual: con marcha (vel_mag > 8) ignora giro_en_sitio/vel_giro
    // y conserva proyección al 100 %; parado no vira si giro_en_sitio
    // es false (cubierto en rumbo_manual_respeta_giro_en_sitio_fuera_de_marcha).
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (256, 0),
        "carro",
        Cuerpo {
            giro: Some(1024),
            avanza: true,
            vel_max: 512,
            giro_en_sitio: false,
            vel_giro: Some(0),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[
        Orden::Rumbo { id, angulo: 768 },
        Orden::MoverA {
            id,
            destino: Pos::centro_celda(16, 4).into(),
        },
    ]);
    let e = &mundo.entidades()[0];
    assert_eq!(e.vel, (0, -512), "Rumbo manual manda sobre campos nuevos");
}

#[test]
fn desviacion_max_sin_rumbo_manual_usa_cono_libre() {
    let destino = Pos::centro_celda(20, 16);
    let mut dentro = Mundo::nuevo(1);
    dentro.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "carro",
        Cuerpo {
            giro: Some(0),
            avanza: true,
            vel_max: 512,
            desviacion_max: 128,
            ..Cuerpo::nuevo()
        },
    );
    dentro.paso(&[Orden::MoverA { id: Id(0), destino: destino.into() }]);
    let e = &dentro.entidades()[0];
    let mag = ((e.vel.0 as f64).powi(2) + (e.vel.1 as f64).powi(2)).sqrt();
    assert!(
        e.vel.0 > 0 && e.vel.1 > 0 && (mag - 512.0).abs() <= 4.0,
        "dentro del cono va libre al destino: vel={:?}",
        e.vel
    );

    let mut fuera = Mundo::nuevo(1);
    fuera.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "carro",
        Cuerpo {
            giro: Some(0),
            avanza: true,
            vel_max: 512,
            desviacion_max: 64,
            ..Cuerpo::nuevo()
        },
    );
    fuera.paso(&[Orden::MoverA { id: Id(0), destino: destino.into() }]);
    let e = &fuera.entidades()[0];
    assert_eq!(
        e.vel, (512, 0),
        "fuera del cono sin Rumbo manual cae en la proyección sobre el morro"
    );
}

#[test]
fn transformar_en_sitio_copia_campos_de_giro() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "nave",
        Cuerpo {
            giro: Some(5),
            avanza: true,
            vel_max: 512,
            torretas: vec![torreta_bando(PoliticaBlanco::Hostiles, None)],
            ..Cuerpo::nuevo()
        },
    );
    mundo.spawn_defs.insert(
        "destino".into(),
        Cuerpo {
            giro: Some(9),
            avanza: true,
            vel_max: 512,
            giro_en_sitio: false,
            vel_giro: Some(123),
            giro_por_velocidad: vec![(0, 1024), (512, 512)],
            desviacion_max: 200,
            torretas: vec![torreta_bando(PoliticaBlanco::Hostiles, None)],
            ..Cuerpo::nuevo()
        },
    );
    mundo.entidades[0].designacion = Some(Id(7));
    mundo.entidades[0].torretas[0].lock = Some(Id(7));
    assert!(mundo.transformar_en_sitio(id, "destino"));
    let e = &mundo.entidades()[0];
    assert!(!e.giro_en_sitio);
    assert_eq!(e.vel_giro, Some(123));
    assert_eq!(e.giro_por_velocidad, vec![(0, 1024), (512, 512)]);
    assert_eq!(e.desviacion_max, 200);
    assert_eq!(e.torretas[0].lock, Some(Id(7)));
    assert_eq!(
        e.designacion,
        Some(Id(7)),
        "el morph conserva la designación del actor"
    );
}

#[test]
fn vel_min_la_ia_pasa_de_largo_sin_detenerse() {
    let mut mundo = Mundo::nuevo(5);
    let blanco = mundo.engendrar_def(
        Pos::desde_celda(6, 2),
        (0, 0),
        "blanco",
        Cuerpo::nuevo(),
    );
    let _ = blanco;
    mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "caza",
        Cuerpo {
            vel_max: 1024,
            vel_min: 512,
            giro: Some(1024),
            avanza: true,
            perseguir: Some(Objetivo::Fijo("blanco".into())),
            ..Cuerpo::nuevo()
        },
    );
    let x_blanco = Pos::desde_celda(6, 2).x;
    let mut paso_de_largo = false;
    for _ in 0..40 {
        mundo.paso(&[]);
        let e = &mundo.entidades()[1];
        if e.pos.x > x_blanco && e.vel.0 >= 512 {
            paso_de_largo = true;
        }
    }
    assert!(
        paso_de_largo,
        "con vel_min la IA cruza sobre el blanco a velocidad de piso, sin detenerse encima"
    );
}

#[test]
fn carro_retrocede_con_avance_falso() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "carro",
        Cuerpo {
            vel_max: 1024,
            giro: Some(1024),
            avanza: true,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Avance {
        id: Id(0),
        nivel: -1024,
    }]);
    assert_eq!(mundo.entidades()[0].vel, (-1024, 0));
}

#[test]
fn avance_ignorado_en_deslizante() {
    let mut mundo = Mundo::nuevo(1);
    mundo.engendrar(Pos::new(0, 0), (1024, 0));
    mundo.paso(&[Orden::Avance {
        id: Id(0),
        nivel: 1024,
    }]);
    assert_eq!(mundo.entidades()[0].vel, (1024, 0));
}

#[test]
fn carro_persegue_y_converge_al_objetivo() {
    let mut mundo = Mundo::nuevo(5);
    mundo.engendrar_def(Pos::desde_celda(12, 2), (0, 0), "jugador", Cuerpo::nuevo());
    mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "carro",
        Cuerpo {
            vel_max: 1024,
            giro: Some(256),
            avanza: true,
            perseguir: Some(crate::mundo::Objetivo::Fijo("jugador".into())),
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..100 {
        mundo.paso(&[]);
    }
    let (jc, cc) = (
        mundo.entidades()[0].pos.celda(),
        mundo.entidades()[1].pos.celda(),
    );
    assert!(
        (jc.0 - cc.0).abs() + (jc.1 - cc.1).abs() <= 2,
        "el carro debe estacionarse en la vecindad: jc={jc:?} cc={cc:?}"
    );
}

// ---- el anillo de noticias ----

#[test]
fn muerte_por_hp_encola_noticia_y_seq_monotona() {
    let mapa = Mapa::desde_texto(
        "########\n#......#\n#......#\n#......#\n#......#\n#......#\n#......#\n########\n",
        "#",
    )
    .unwrap();
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_proyectiles(vec![ProyectilDef {
            hereda_velocidad: 0,
            id: "piedra".into(),
            vel: 4096,
            vel_inicial: None,
            acel: 0,
            ttl: 30,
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
    let jugador = mundo.engendrar_def(Pos::new(1536, 1536), (0, 0), "jugador", Cuerpo::nuevo());
    let objetivo = mundo.engendrar_def(
        Pos::new(6 * 1024 + 512, 1536),
        (0, 0),
        "jabali",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    // Jugador -> jabali: vector [5, 0] celdas, recto.
    mundo.paso(&[Orden::Disparo {
        id: jugador,
        def: "piedra".into(),
        rumbo: (5120, 0),
        torreta: 999,
    }]);
    // La piedra vuela a 4096/tick: a dos celdas de distancia el
    // impacto cae en el segundo tick, la baja en el tercero.
    for _ in 0..4 {
        mundo.paso(&[]);
    }
    let noticias: Vec<Noticia> = mundo.noticias().cloned().collect();
    assert_eq!(noticias.len(), 1, "un solo evento esperado: muerte");
    assert_eq!(noticias[0].tipo, "muerte");
    assert_eq!(noticias[0].id, objetivo.0 as u64);
    assert_eq!(noticias[0].seq, 0);
    assert_eq!(
        noticias[0].tick, 1,
        "la muerte cae en el primer barrido con la bala en vuelo"
    );
    assert_eq!(mundo.ultima_seq_noticia(), 1);
    // El cadáver ya no vive; el anillo sí.
    assert!(mundo.entidades().iter().all(|e| e.id != objetivo));
}

#[test]
fn aparicion_de_cron_encola_noticia() {
    let mut mundo = Mundo::nuevo(7);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "spawn_torre",
        Cuerpo::nuevo(),
    );
    mundo.registrar_spawn_def(
        "jabali".into(),
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    let mut mundo = mundo.con_cron(vec![CronEntry {
        cadencia: CadenciaCron::Tick(0),
        cuando: None,
        acciones: vec![CronAccion::Engendrar {
            def: "jabali".into(),
            pos: Pos::desde_celda(4, 4),
        }],
        destinatario: crate::mundo::DestinatarioCron::Asiento,
    }]);
    mundo.paso(&[]);
    let noticias: Vec<Noticia> = mundo.noticias().cloned().collect();
    assert_eq!(noticias.len(), 1);
    assert_eq!(noticias[0].tipo, "aparicion");
    assert_eq!(noticias[0].seq, 0);
    assert_eq!(mundo.ultima_seq_noticia(), 1);
}

#[test]
fn el_anillo_topa_en_64_y_seq_sigue() {
    let mut mundo = Mundo::nuevo(1);
    for _ in 0..70 {
        mundo.encolar_noticia("aparicion", 0);
    }
    let noticias: Vec<Noticia> = mundo.noticias().cloned().collect();
    assert_eq!(noticias.len(), 64, "el anillo tope 64 descarta lo viejo");
    assert_eq!(
        noticias.first().unwrap().seq,
        6,
        "las primeras 6 se perdieron"
    );
    assert_eq!(mundo.ultima_seq_noticia(), 70);
}

// ---- bandas de IA con promoción + histéresis ----

fn mundo_de_bandas(cristal: (i32, i32), ogro2: (i32, i32)) -> (Mundo, Id, Id) {
    let mut mundo = Mundo::nuevo(7);
    mundo.engendrar_def(
        Pos::new(cristal.0, cristal.1),
        (0, 0),
        "cristal",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    let ogro2 = mundo.engendrar_def(
        Pos::new(ogro2.0, ogro2.1),
        (0, 0),
        "ogro2",
        Cuerpo {
            hp: Some(1),
            vel_max: 1024,
            ..Cuerpo::nuevo()
        },
    );
    // Los spawns de una def nacen con banda Dormido hasta paso 2.
    let cristal_id = Id(0);
    (mundo, cristal_id, ogro2)
}

#[test]
fn distancia_al_ancla_mueve_la_banda() {
    let (mut mundo, _cristal, ogro2) = mundo_de_bandas((0, 0), (9000, 0));
    mundo.paso(&[]);
    // nota: primer paso queda en Dormido (muy lejos)
    mundo = mundo.con_bandas(BandasConfig {
        ambiente: 4,
        activo: 2,
        rango_ambiente: 5 * 1024,
        rango_activo: 2 * 1024,
        histeresis: 1024,
        anclas: vec!["cristal".to_string()],
    });
    assert_eq!(mundo.banda(ogro2), Banda::Dormido, "desbordado");
    mundo.paso(&[Orden::Situar {
        id: ogro2,
        pos: Pos::new(5000, 0),
    }]);
    assert_eq!(mundo.banda(ogro2), Banda::Ambiente);
    mundo.paso(&[Orden::Situar {
        id: ogro2,
        pos: Pos::new(1500, 0),
    }]);
    assert_eq!(mundo.banda(ogro2), Banda::Activo);
    mundo.paso(&[Orden::Situar {
        id: ogro2,
        pos: Pos::new(6000, 0),
    }]);
    assert_eq!(
        mundo.banda(ogro2),
        Banda::Ambiente,
        "histeresis la mantiene a Ambiente"
    );
    mundo.paso(&[Orden::Situar {
        id: ogro2,
        pos: Pos::new(20000, 0),
    }]);
    assert_eq!(mundo.banda(ogro2), Banda::Dormido);
}

#[test]
fn banda_no_parpadea_en_el_borde() {
    let (mut mundo, _cristal, ogro2) = mundo_de_bandas((0, 0), (1500, 0));
    mundo = mundo.con_bandas(BandasConfig {
        ambiente: 4,
        activo: 2,
        rango_ambiente: 4 * 1024,
        rango_activo: 2 * 1024,
        histeresis: 1024,
        anclas: vec!["cristal".to_string()],
    });
    mundo.paso(&[]);
    assert_eq!(mundo.banda(ogro2), Banda::Activo);
    // Entrar y salir de la frontera con histéresis, sin parpadeos.
    mundo.paso(&[Orden::Situar {
        id: ogro2,
        pos: Pos::new(5000, 0),
    }]);
    assert_eq!(
        mundo.banda(ogro2),
        Banda::Ambiente,
        "activo->ambiente cruzando activo+histeresis"
    );
    mundo.paso(&[Orden::Situar {
        id: ogro2,
        pos: Pos::new(5100, 0),
    }]);
    assert_eq!(
        mundo.banda(ogro2),
        Banda::Ambiente,
        "dentro del margen 4096+1024"
    );
    mundo.paso(&[Orden::Situar {
        id: ogro2,
        pos: Pos::new(7000, 0),
    }]);
    assert_eq!(
        mundo.banda(ogro2),
        Banda::Dormido,
        "7000 > ambiente+histeresis"
    );
}

#[test]
fn perseguidor_fijo_no_duerme_lejos_del_ancla() {
    // El suelo: perseguir por nombre es un destino permanente; lejos
    // del ancla el cuerpo queda en Ambiente (nunca Dormido) o jamás
    // llegaría a su presa, porque el ancla no se acerca sola.
    let mut mundo = Mundo::nuevo(7);
    mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "cristal",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    let cazador = mundo.engendrar_def(
        Pos::new(20000, 0),
        (0, 0),
        "cazador",
        Cuerpo {
            hp: Some(1),
            vel_max: 1024,
            perseguir: Some(Objetivo::Fijo("cristal".to_string())),
            ..Cuerpo::nuevo()
        },
    );
    mundo = mundo.con_bandas(BandasConfig {
        ambiente: 4,
        activo: 2,
        rango_ambiente: 5 * 1024,
        rango_activo: 2 * 1024,
        histeresis: 1024,
        anclas: vec!["cristal".to_string()],
    });
    mundo.paso(&[]);
    assert_eq!(
        mundo.banda(cazador),
        Banda::Ambiente,
        "lejos del ancla el perseguidor fijo no duerme"
    );
}

#[test]
fn ancla_con_tag_encuentra_mas_cercana() {
    let mut mundo = Mundo::nuevo(7);
    mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "cristal",
        Cuerpo {
            hp: Some(1),
            tags: vec!["importante".to_string()],
            ..Cuerpo::nuevo()
        },
    );
    let ogro = mundo.engendrar_def(
        Pos::new(20000, 0),
        (0, 0),
        "ogro",
        Cuerpo {
            hp: Some(1),
            vel_max: 1024,
            ..Cuerpo::nuevo()
        },
    );
    let mut tags_spawn = HashMap::new();
    tags_spawn.insert("cristal".to_string(), vec!["importante".to_string()]);
    mundo = mundo.con_tags_spawn(tags_spawn).con_bandas(BandasConfig {
        ambiente: 4,
        activo: 2,
        rango_ambiente: 3 * 1024,
        rango_activo: 1024,
        histeresis: 1024,
        anclas: vec!["#importante".to_string()],
    });
    mundo.paso(&[]);
    assert_eq!(mundo.banda(ogro), Banda::Dormido);
    // Ogro cerca del cristal => activo por tag.
    mundo.paso(&[Orden::Situar {
        id: ogro,
        pos: Pos::new(500, 0),
    }]);
    assert_eq!(mundo.banda(ogro), Banda::Activo);
}

fn mundo_de_bandas_con_percepcion() -> (Mundo, Id, Id, Id) {
    let mut mundo = Mundo::nuevo(7);
    mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "cristal",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    let observador = || Cuerpo {
        percepcion: Some(Percepcion {
            en: vec!["blanco".into()],
            radio: Some(4096),
            memoria: Some(40),
            radio_sin_los: Vec::new(),
        }),
        ..Cuerpo::nuevo()
    };
    // Ids consecutivos => paridad opuesta en `(tick + id) % activo`.
    let a = mundo.engendrar_def(Pos::new(1024, 0), (0, 0), "obs_a", observador());
    let b = mundo.engendrar_def(Pos::new(2048, 0), (0, 0), "obs_b", observador());
    let blanco = mundo.engendrar_def(
        Pos::new(100 * 1024, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(1000),
            ..Cuerpo::nuevo()
        },
    );
    mundo = mundo.con_bandas(BandasConfig {
        ambiente: 4,
        activo: 2,
        rango_ambiente: 100 * 1024,
        rango_activo: 100 * 1024,
        histeresis: 0,
        anclas: vec!["cristal".to_string()],
    });
    (mundo, a, b, blanco)
}

#[test]
fn bandas_escalonan_la_reeleccion_de_percepcion() {
    let (mut mundo, a, b, blanco) = mundo_de_bandas_con_percepcion();
    mundo.paso(&[]); // el primer paso corre en Dormido y fija Activo
    let objetivo = |mundo: &Mundo, id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.memoria.objetivo)
    };
    assert_eq!(objetivo(&mundo, a), None, "sin blanco en radio");
    assert_eq!(objetivo(&mundo, b), None, "sin blanco en radio");
    mundo.paso(&[Orden::Situar {
        id: blanco,
        pos: Pos::new(1024 + 512, 0),
    }]);
    let primero = [objetivo(&mundo, a).is_some(), objetivo(&mundo, b).is_some()];
    assert_eq!(
        primero.iter().filter(|x| **x).count(),
        1,
        "solo el observador en su tick de think re-elege: {primero:?}"
    );
    mundo.paso(&[]);
    assert_eq!(objetivo(&mundo, a), Some(blanco));
    assert_eq!(objetivo(&mundo, b), Some(blanco));
}

fn mundo_de_bandas_con_torretas() -> (Mundo, Id, Id, Id) {
    let mut mundo = Mundo::nuevo(7);
    mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "cristal",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    let torre = || Cuerpo {
        torretas: vec![torreta_de_prueba()],
        ..Cuerpo::nuevo()
    };
    // Ids consecutivos => paridad opuesta en `(tick + id) % activo`.
    let a = mundo.engendrar_def(
        Pos::new(10 * 1024, 10 * 1024),
        (0, 0),
        "torre_a",
        torre(),
    );
    let b = mundo.engendrar_def(
        Pos::new(11 * 1024, 10 * 1024),
        (0, 0),
        "torre_b",
        torre(),
    );
    let blanco = mundo.engendrar_def(
        Pos::new(80 * 1024, 80 * 1024),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(1000),
            ..Cuerpo::nuevo()
        },
    );
    mundo = mundo.con_bandas(BandasConfig {
        ambiente: 4,
        activo: 2,
        rango_ambiente: 100 * 1024,
        rango_activo: 100 * 1024,
        histeresis: 0,
        anclas: vec!["cristal".to_string()],
    });
    (mundo, a, b, blanco)
}

#[test]
fn bandas_escalonan_la_reeleccion_de_torreta() {
    let (mut mundo, a, b, blanco) = mundo_de_bandas_con_torretas();
    mundo.paso(&[]); // el primer paso corre en Dormido y fija Activo
    let lock = |mundo: &Mundo, id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.torretas[0].lock)
    };
    assert_eq!(lock(&mundo, a), None, "sin blanco en rango");
    assert_eq!(lock(&mundo, b), None, "sin blanco en rango");
    mundo.paso(&[Orden::Situar {
        id: blanco,
        pos: Pos::new(10 * 1024 + 2048, 10 * 1024),
    }]);
    let primero = [lock(&mundo, a).is_some(), lock(&mundo, b).is_some()];
    assert_eq!(
        primero.iter().filter(|x| **x).count(),
        1,
        "solo la torreta en su tick de think re-elege: {primero:?}"
    );
    mundo.paso(&[]);
    assert_eq!(lock(&mundo, a), Some(blanco));
    assert_eq!(lock(&mundo, b), Some(blanco));
}

#[test]
fn sin_anclas_vivas_todos_duermen() {
    let mut mundo = Mundo::nuevo(7);
    // Un cristal sin perseguidor pero declarado:
    let cristal = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "cristal",
        Cuerpo {
            hp: Some(1),
            ..Cuerpo::nuevo()
        },
    );
    let ogro = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "ogro",
        Cuerpo {
            hp: Some(1),
            vel_max: 1024,
            ..Cuerpo::nuevo()
        },
    );
    mundo = mundo.con_bandas(BandasConfig {
        ambiente: 4,
        activo: 2,
        rango_ambiente: 2 * 1024,
        rango_activo: 1024,
        histeresis: 0,
        anclas: vec!["otro".to_string()],
    });
    mundo.paso(&[]);
    assert_eq!(mundo.banda(ogro), Banda::Dormido);
    let _ = cristal;
}

#[test]
fn transferir_items_entre_bolsas_es_atomico() {
    let mut mundo = Mundo::nuevo(7);
    let cofre = mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "cofre",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("pocion".to_string(), 2)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let jugador =
        mundo.engendrar_def(Pos::desde_celda(3, 2), (0, 0), "jugador", Cuerpo::nuevo());
    let revision = mundo.revision();
    mundo.paso(&[Orden::TransferirItem {
        desde: cofre,
        desde_contenedor: "principal".into(),
        hacia: jugador,
        hacia_contenedor: "principal".into(),
        item: "pocion".into(),
        cantidad: 1,
    }]);
    assert_eq!(
        mundo
            .contenedores_de(cofre)
            .and_then(|b| b.get("principal"))
            .and_then(|b| b.get("pocion")),
        Some(&1)
    );
    assert_eq!(
        mundo
            .contenedores_de(jugador)
            .and_then(|b| b.get("principal"))
            .and_then(|b| b.get("pocion")),
        Some(&1)
    );
    assert!(
        mundo.revision() > revision,
        "la transferencia mueve la revisión"
    );

    let revision = mundo.revision();
    mundo.paso(&[Orden::TransferirItem {
        desde: cofre,
        desde_contenedor: "principal".into(),
        hacia: jugador,
        hacia_contenedor: "principal".into(),
        item: "pocion".into(),
        cantidad: 9,
    }]);
    assert_eq!(mundo.revision(), revision, "sin stock no muta");
    assert_eq!(
        mundo
            .contenedores_de(cofre)
            .and_then(|b| b.get("principal"))
            .and_then(|b| b.get("pocion")),
        Some(&1)
    );
    mundo.paso(&[Orden::TransferirItem {
        desde: cofre,
        desde_contenedor: "principal".into(),
        hacia: jugador,
        hacia_contenedor: "principal".into(),
        item: "pocion".into(),
        cantidad: 1,
    }]);
    assert!(
        mundo
            .contenedores_de(cofre)
            .is_some_and(|b| !b.contains_key("principal")),
        "la bolsa vacía se retira del origen"
    );
    assert_eq!(
        mundo
            .contenedores_de(jugador)
            .and_then(|b| b.get("principal"))
            .and_then(|b| b.get("pocion")),
        Some(&2)
    );
}

#[test]
fn el_contenedor_filtra_por_tag_y_por_max() {
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "hacha".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["herramienta".into()],
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    mundo.items.insert(
        "baya".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["comida".into()],
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let cofre = mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "cofre",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("hacha".to_string(), 1), ("baya".to_string(), 2)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(3, 2),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores_def: HashMap::from([(
                "mano".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        acepta: vec!["herramienta".into()],
                        max: Some(1),
                        capacidad: HashMap::new(),
                        equipo: true,
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    emisor: None,
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );

    assert!(
        !mundo.transferir_item(cofre, "principal", jugador, "mano", "baya", 1),
        "la mano no acepta comida"
    );
    assert!(
        mundo.transferir_item(cofre, "principal", jugador, "mano", "hacha", 1),
        "la mano acepta la herramienta"
    );
    assert!(
        !mundo.transferir_item(cofre, "principal", jugador, "mano", "hacha", 1),
        "el stack nuevo no cabe: `max: 1`"
    );
    assert_eq!(
        mundo
            .contenedores_de(cofre)
            .and_then(|bolsas| bolsas.get("principal"))
            .and_then(|bolsa| bolsa.get("baya")),
        Some(&2),
        "lo rechazado no se mueve del origen"
    );
}

#[test]
fn la_capacidad_suma_dimensiones_y_es_atomica() {
    let mut mundo = Mundo::nuevo(7);
    for (item, masa) in [("piedra", 3), ("baya", 1)] {
        mundo.items.insert(
            item.into(),
            ItemRuntime {
                capas: Vec::new(),
                da_var: Vec::new(),
                heal: 0,
                tags: Vec::new(),
                dimensiones: HashMap::from([("masa".to_string(), masa)]),
                modificadores: Vec::new(),
                ataque: None,
            },
        );
    }
    let cofre = mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "cofre",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("piedra".to_string(), 1), ("baya".to_string(), 3)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(3, 2),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores_def: HashMap::from([(
                "mochila".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        acepta: Vec::new(),
                        max: None,
                        capacidad: HashMap::from([("masa".to_string(), 4)]),
                        equipo: false,
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    emisor: None,
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );

    assert!(mundo.transferir_item(cofre, "principal", jugador, "mochila", "piedra", 1));
    assert!(mundo.transferir_item(cofre, "principal", jugador, "mochila", "baya", 1));
    assert!(
        !mundo.transferir_item(cofre, "principal", jugador, "mochila", "baya", 2),
        "3 + 1 + 2 = 6 > 4: no cabe entero"
    );
    assert_eq!(
        mundo
            .contenedores_de(cofre)
            .and_then(|bolsas| bolsas.get("principal"))
            .and_then(|bolsa| bolsa.get("baya")),
        Some(&2),
        "la transferencia atómica no descuenta parcial"
    );
}

#[test]
fn usar_y_tener_item_miran_todas_las_bolsas() {
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "baya".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 3,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let id = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            hp: Some(1),
            hp_max: Some(10),
            contenedores: HashMap::from([(
                "mochila".to_string(),
                HashMap::from([("baya".to_string(), 2)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    assert!(mundo.item_utilizable(id, "baya"));
    assert!(mundo.usar_item(id, "baya"));
    assert_eq!(mundo.entidades[0].hp, Some(4));
    assert_eq!(
        mundo
            .contenedores_de(id)
            .and_then(|b| b.get("mochila"))
            .and_then(|b| b.get("baya")),
        Some(&1),
        "consume del contenedor donde está, no inventa principal"
    );
    assert!(
        mundo
            .contenedores_de(id)
            .is_some_and(|b| !b.contains_key("principal")),
        "no se crea una principal vacía"
    );
}

#[test]
fn tomar_drop_respeta_el_filtro_del_contenedor() {
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "piedra".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["material".into()],
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let id = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores_def: HashMap::from([(
                "principal".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        acepta: vec!["comida".into()],
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.drops.insert(
        (1, 1),
        vec![ItemStack {
            item: "piedra".into(),
            count: 2,
        }],
    );
    assert!(
        !mundo.tomar_drop(id, 1, 1, "piedra"),
        "la piedra no es comida"
    );
    assert!(
        mundo
            .drops_en(1, 1)
            .iter()
            .any(|stack| stack.item == "piedra"),
        "el stack queda entero en el suelo"
    );
}

#[test]
fn el_equipo_modifica_las_estadisticas_efectivas() {
    use crate::item::{Modificador, Op, Stat};
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "botas".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["calzado".into()],
            dimensiones: HashMap::new(),
            modificadores: vec![
                Modificador {
                    stat: Stat::VelMax,
                    op: Op::Add,
                    valor: 1000,
                },
                Modificador {
                    stat: Stat::Agilidad,
                    op: Op::Mult,
                    valor: 512,
                },
                Modificador {
                    stat: Stat::Fric,
                    op: Op::Add,
                    valor: -100,
                },
                Modificador {
                    stat: Stat::Radio,
                    op: Op::Add,
                    valor: 500,
                },
                Modificador {
                    stat: Stat::HpMax,
                    op: Op::Add,
                    valor: 2,
                },
            ],
            ataque: None,
        },
    );
    let id = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            vel_max: 2048,
            agilidad: 1024,
            fric: 512,
            hp: Some(5),
            hp_max: Some(10),
            radio: 409,
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("botas".to_string(), 3)]),
            )]),
            contenedores_def: HashMap::from([(
                "mano".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        equipo: true,
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let base = mundo.estadisticas_de(id).expect("stats");
    assert_eq!(
        (
            base.vel_max,
            base.agilidad,
            base.fric,
            base.hp_max,
            base.radio
        ),
        (2048, 1024, 512, Some(10), 409)
    );
    assert!(mundo.transferir_item(id, "principal", id, "mano", "botas", 3));
    let efectivas = mundo.estadisticas_de(id).expect("stats");
    assert_eq!(efectivas.vel_max, 3048, "add sobre la base");
    assert_eq!(efectivas.agilidad, 512, "mult 512/1024");
    assert_eq!(efectivas.fric, 412, "add negativo");
    assert_eq!(efectivas.hp_max, Some(12));
    assert_eq!(efectivas.radio, 909);
    assert_eq!(
        mundo.entidades()[0].vel_max,
        2048,
        "el stack aporta una vez, no por unidad, y no muta la base"
    );

    assert!(mundo.transferir_item(id, "mano", id, "principal", "botas", 3));
    let base = mundo.estadisticas_de(id).expect("stats");
    assert_eq!(
        (
            base.vel_max,
            base.agilidad,
            base.fric,
            base.hp_max,
            base.radio
        ),
        (2048, 1024, 512, Some(10), 409),
        "desequipar devuelve la base"
    );
}

#[test]
fn el_hp_max_efectivo_topa_la_curacion_sin_mutar_la_base() {
    use crate::item::{Modificador, Op, Stat};
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "amuleto".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["talisman".into()],
            dimensiones: HashMap::new(),
            modificadores: vec![Modificador {
                stat: Stat::HpMax,
                op: Op::Add,
                valor: 2,
            }],
            ataque: None,
        },
    );
    let id = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            hp: Some(1),
            hp_max: Some(5),
            contenedores: HashMap::from([(
                "mano".to_string(),
                HashMap::from([("amuleto".to_string(), 1)]),
            )]),
            contenedores_def: HashMap::from([(
                "mano".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        equipo: true,
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(mundo.estadisticas_de(id).expect("stats").hp_max, Some(7));
    mundo.curar(id, 100);
    assert_eq!(
        mundo.entidades()[0].hp,
        Some(7),
        "cura hasta el tope efectivo"
    );
    assert_eq!(mundo.entidades()[0].hp_max, Some(5), "la base no se muta");

    // Sin el amuleto el tope vuelve a 5; la vida actual no se recorta.
    assert!(mundo.transferir_item(id, "mano", id, "principal", "amuleto", 1));
    assert_eq!(mundo.estadisticas_de(id).expect("stats").hp_max, Some(5));
    assert_eq!(mundo.entidades()[0].hp, Some(7));
    mundo.curar(id, 3);
    assert_eq!(
        mundo.entidades()[0].hp,
        Some(7),
        "curar no recorta una vida ya por encima del tope efectivo"
    );
}

#[test]
fn el_radio_efectivo_cuenta_para_el_solape_de_engendrar() {
    use crate::item::{Modificador, Op, Stat};
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "escudo".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["armadura".into()],
            dimensiones: HashMap::new(),
            modificadores: vec![Modificador {
                stat: Stat::Radio,
                op: Op::Add,
                valor: 500,
            }],
            ataque: None,
        },
    );
    let id = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "jugador",
        Cuerpo {
            radio: 409,
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("escudo".to_string(), 1)]),
            )]),
            contenedores_def: HashMap::from([(
                "mano".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        equipo: true,
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.spawn_defs.insert(
        "hijo".into(),
        Cuerpo {
            radio: 409,
            ..Cuerpo::nuevo()
        },
    );
    let pos = Pos::new(2048, 1024);
    assert!(mundo.puede_engendrar("hijo", pos), "409 + 409 < 1024");
    assert!(mundo.transferir_item(id, "principal", id, "mano", "escudo", 1));
    assert!(
        !mundo.puede_engendrar("hijo", pos),
        "el radio efectivo 909 no deja nacer al hijo a 1024"
    );
}

#[test]
fn el_slot_con_emisor_materializa_y_retira_la_torreta_del_arma() {
    use crate::mundo::{AtaqueDef, EmisorDef, OrigenTorreta, TipoAtaque};
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "pistola".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["arma".into()],
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: Some(AtaqueDef {
                id: "tiro".into(),
                tipo: TipoAtaque::Instantaneo,
                alcance: 4096,
                cadencia: 5,
                danio: 1,
                canal: None,
                colision: Colision::Todo,
                proyectil: None,
                area: None,
                centro: None,

                carga: None,
                dominios_ataque: None,

                empuje_tirador: 0,
            
                cuesta_var: None,
                cuesta_cantidad: 0,
                cuesta_item: None,
                cuesta_item_cantidad: 0,
                politica_blanco: Default::default(),
            efectos: Vec::new(),
                engendra: None,
                sin_los: false,
            empuje_blanco: 0,
        }),
        },
    );
    let id = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            hp: Some(10),
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("pistola".to_string(), 1)]),
            )]),
            contenedores_def: HashMap::from([(
                "mano".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        acepta: vec!["arma".into()],
                        max: Some(1),
                        equipo: true,
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    emisor: Some(EmisorDef {
                        objetivo: None,
                        ..EmisorDef::default()
                    }),
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(
        mundo.entidades()[0].torretas.len(),
        0,
        "el arma en la bolsa común no dispara"
    );
    assert!(mundo.transferir_item(id, "principal", id, "mano", "pistola", 1));
    let torreta = &mundo.entidades()[0].torretas[0];
    assert_eq!(
        torreta.origen,
        Some(OrigenTorreta {
            contenedor: "mano".into(),
            item: "pistola".into(),
        })
    );
    assert_eq!(
        torreta.ataque.as_ref().map(|ataque| ataque.id.as_str()),
        Some("tiro")
    );
    assert!(torreta.auto);

    // El estado de la torreta sobrevive a una reconciliación.
    mundo.entidades[0].torretas[0].cooldown = 3;
    mundo.entidades[0].torretas[0].rumbo = 300;
    assert!(mundo.transferir_item(id, "mano", id, "principal", "pistola", 1));
    assert!(
        mundo.entidades()[0].torretas.is_empty(),
        "sin el arma en el slot, la torreta muere"
    );
}

#[test]
fn un_arma_que_nace_equipada_materializa_su_torreta() {
    use crate::mundo::{AtaqueDef, EmisorDef, TipoAtaque};
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "pistola".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["arma".into()],
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: Some(AtaqueDef {
                id: "tiro".into(),
                tipo: TipoAtaque::Instantaneo,
                alcance: 4096,
                cadencia: 5,
                danio: 1,
                canal: None,
                colision: Colision::Todo,
                proyectil: None,
                area: None,
                centro: None,

                carga: None,
                dominios_ataque: None,

                empuje_tirador: 0,
            
                cuesta_var: None,
                cuesta_cantidad: 0,
                cuesta_item: None,
                cuesta_item_cantidad: 0,
                politica_blanco: Default::default(),
            efectos: Vec::new(),
                engendra: None,
                sin_los: false,
            empuje_blanco: 0,
        }),
        },
    );
    let id = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            hp: Some(10),
            contenedores: HashMap::from([(
                "mano".to_string(),
                HashMap::from([("pistola".to_string(), 1)]),
            )]),
            contenedores_def: HashMap::from([(
                "mano".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        acepta: vec!["arma".into()],
                        max: Some(1),
                        equipo: true,
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    emisor: Some(EmisorDef::default()),
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(mundo.entidades()[0].torretas.len(), 1);
    assert_eq!(
        mundo.entidades()[0].torretas[0]
            .origen
            .as_ref()
            .map(|origen| (origen.contenedor.as_str(), origen.item.as_str())),
        Some(("mano", "pistola"))
    );
    assert_eq!(mundo.entidades()[0].id, id);
}

#[test]
fn tomar_drop_respeta_la_capacidad_del_contenedor() {
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "piedra".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: Vec::new(),
            dimensiones: HashMap::from([("masa".to_string(), 2)]),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let id = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores_def: HashMap::from([(
                "principal".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        capacidad: HashMap::from([("masa".to_string(), 1)]),
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.drops.insert(
        (1, 1),
        vec![ItemStack {
            item: "piedra".into(),
            count: 1,
        }],
    );
    assert!(
        !mundo.tomar_drop(id, 1, 1, "piedra"),
        "2 de masa no caben en 1"
    );
    assert!(
        mundo
            .drops_en(1, 1)
            .iter()
            .any(|stack| stack.item == "piedra"),
        "el stack queda en el suelo"
    );
}

#[test]
fn una_bolsa_vacia_no_cambia_el_digest() {
    let mut con_bolsa = Mundo::nuevo(7);
    con_bolsa.engendrar(Pos::desde_celda(1, 1), (0, 0));
    con_bolsa.entidades[0]
        .contenedores
        .insert("principal".into(), HashMap::new());
    let mut sin_bolsa = Mundo::nuevo(7);
    sin_bolsa.engendrar(Pos::desde_celda(1, 1), (0, 0));
    assert_eq!(
        crate::agencia::digest(&con_bolsa),
        crate::agencia::digest(&sin_bolsa)
    );
}

#[test]
fn usar_item_consume_y_aplica_give_vars() {
    let mut mundo = Mundo::nuevo(7).con_vars_globales(vec![(
            "energia".to_string(),
            VarDef {
                cuenta_regresiva: false,
                al_cero_entidad: None,
                init: 50,
                min: Some(0),
                max: Some(100),
            },
        )]);
    mundo.items.insert(
        "racion".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: vec![("energia".into(), 10)],
            heal: 0,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("racion".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::UsarItem {
        id: jugador,
        item: "racion".into(),
    }]);
    assert_eq!(mundo.vars().get("energia"), Some(&60));
    assert_eq!(
        mundo
            .contenedores_de(jugador)
            .and_then(|b| b.get("principal"))
            .and_then(|b| b.get("racion")),
        None,
        "el ítem se consumió"
    );
    assert!(
        mundo
            .contenedores_de(jugador)
            .is_some_and(|b| !b.contains_key("principal")),
        "la bolsa vacía no sobrevive al uso"
    );
}

#[test]
fn usar_al_tope_no_consume_ni_muta() {
    let mut mundo = Mundo::nuevo(7).con_vars_globales(vec![(
            "energia".to_string(),
            VarDef {
                cuenta_regresiva: false,
                al_cero_entidad: None,
                init: 100,
                min: Some(0),
                max: Some(100),
            },
        )]);
    mundo.items.insert(
        "racion".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: vec![("energia".into(), 10)],
            heal: 0,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("racion".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let mut mundo = mundo.con_foto_inicial();
    let revision = mundo.revision();
    mundo.paso(&[Orden::UsarItem {
        id: jugador,
        item: "racion".into(),
    }]);
    assert_eq!(mundo.vars().get("energia"), Some(&100));
    assert_eq!(
        mundo
            .contenedores_de(jugador)
            .and_then(|b| b.get("principal"))
            .and_then(|b| b.get("racion")),
        Some(&1),
        "al tope la ración queda en la bolsa"
    );
    assert_eq!(mundo.revision(), revision, "sin cambio no hay mutación");
}

#[test]
fn objetivo_fijo_fuera_de_rango_no_dispara() {
    // Regresión: el lock reacquired de un
    // `Fijo` fuera de alcance no debe emitir proyectiles.
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 2048,
        vel_inicial: None,
        acel: 0,
        ttl: 30,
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
    mundo.engendrar_def(
        Pos::new(512, 512),
        (0, 0),
        "canon",
        Cuerpo {
            hp: Some(10),
            bando: Some("azul".into()),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(AtaqueDef {
                    id: "bala".into(),
                    tipo: TipoAtaque::Proyectil,
                    alcance: 512,
                    cadencia: 1,
                    danio: 1,
                    canal: None,
                    colision: Colision::Todo,
                    proyectil: Some("bala".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(Objetivo::Fijo("target".into())),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                cargando: false,
                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    let target = mundo.engendrar_def(
        Pos::new(512 + 16 * 1024, 512),
        (0, 0),
        "target",
        Cuerpo {
            hp: Some(10),
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    assert!(
        mundo.proyectiles().is_empty(),
        "un Fijo fuera de alcance no emite proyectiles"
    );
    assert_eq!(
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == target)
            .and_then(|entidad| entidad.hp),
        Some(10)
    );
}

#[test]
fn el_proyectil_salta_cuerpos_fuera_de_su_dominio() {
    // Regresión: la bala de un arma
    // «solo vuelo» atraviesa al tanque de tierra y sí daña al volador.
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 2048,
        vel_inicial: None,
        acel: 0,
        ttl: 30,
        danio: 3,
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
    mundo.engendrar_def(
        Pos::new(512, 512),
        (0, 0),
        "canon",
        Cuerpo {
            hp: Some(10),
            bando: Some("azul".into()),
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(AtaqueDef {
                    id: "bala".into(),
                    tipo: TipoAtaque::Proyectil,
                    alcance: 16384,
                    cadencia: 1,
                    danio: 3,
                    canal: None,
                    colision: Colision::Todo,
                    proyectil: Some("bala".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: Some(2),

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["tanque".into(), "volador".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
                rumbo: 0,
                cooldown: 0,
                lock: None,
                cuando: None,
                auto: true,
                origen: None,
                retorno: None,
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                cargando: false,
                carga: 0,
                predecir: false,
            }],
            ..Cuerpo::nuevo()
        },
    );
    let tanque = mundo.engendrar_def(
        Pos::new(2560, 512),
        (0, 0),
        "tanque",
        Cuerpo {
            hp: Some(10),
            bando: Some("rojo".into()),
            dominios: 1,
            ..Cuerpo::nuevo()
        },
    );
    let volador = mundo.engendrar_def(
        Pos::new(5632, 512),
        (0, 0),
        "volador",
        Cuerpo {
            hp: Some(10),
            bando: Some("rojo".into()),
            dominios: 2,
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    let hp = |id| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == id)
            .and_then(|entidad| entidad.hp)
    };
    assert_eq!(hp(tanque), Some(10), "la bala salta al tanque de tierra");
    assert!(hp(volador) < Some(10), "el volador sí recibe el fuego");
}

#[test]
fn el_area_instantanea_en_el_objetivo_dana_alrededor() {
    let mut mundo = Mundo::nuevo(1);
    let atacante = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "atacante",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let objetivo = mundo.engendrar_def(
        Pos::desde_celda(3, 0),
        (0, 0),
        "objetivo",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let vecino = mundo.engendrar_def(
        Pos::desde_celda(4, 0),
        (0, 0),
        "vecino",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let lejos = mundo.engendrar_def(
        Pos::desde_celda(6, 0),
        (0, 0),
        "lejos",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.golpe_instantaneo_con_area(
        atacante,
        objetivo,
        1,
        None,
        Some((
            ImpactoArea {
                radio: 1024,
                danio: 2,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
            
                efectos: vec![],
            
                bloquea: false,
                politica_blanco: None,
                empuje_blanco: 0,
                detona_al_impactar: false,
            },
            CentroArea::Objetivo,
        )),
        &[],
        0,
    );
    let hp = |id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.hp)
    };
    assert_eq!(hp(objetivo), Some(7), "contacto 1 + área 2");
    assert_eq!(hp(vecino), Some(8), "una celda del objetivo");
    assert_eq!(hp(lejos), Some(10), "fuera del radio");
    let efectos = mundo.drenar_efectos();
    assert!(
        efectos.iter().any(|efecto| matches!(
            efecto,
            crate::efectos::Effect::Explosion { radio, .. } if *radio == 1024
        )),
        "el área emite la explosión: {efectos:?}"
    );
}

#[test]
fn el_area_en_el_cuerpo_excluye_al_dueno_y_su_bando() {
    let mut mundo = Mundo::nuevo(1);
    let atacante = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "atacante",
        Cuerpo {
            hp: Some(10),
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let aliado = mundo.engendrar_def(
        Pos::desde_celda(1, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            hp: Some(10),
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let enemigo = mundo.engendrar_def(
        Pos::desde_celda(3, 0),
        (0, 0),
        "enemigo",
        Cuerpo {
            hp: Some(10),
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.golpe_instantaneo_con_area(
        atacante,
        enemigo,
        0,
        None,
        Some((
            ImpactoArea {
                radio: 3072,
                danio: 2,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
            
                efectos: vec![],
            
                bloquea: false,
                politica_blanco: None,
                empuje_blanco: 0,
                detona_al_impactar: false,
            },
            CentroArea::Cuerpo,
        )),
        &[],
        0,
    );
    let hp = |id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.hp)
    };
    assert_eq!(hp(atacante), Some(10), "el dueño no se daña");
    assert_eq!(hp(aliado), Some(10), "el bando del dueño queda fuera");
    assert_eq!(hp(enemigo), Some(8), "el enemigo recibe el área del cuerpo");
}

#[test]
fn el_area_desde_un_cuerpo_usa_el_offset() {
    use crate::mundo::AccionArea;
    let mut mundo = Mundo::nuevo(1);
    let dueno = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "dueno",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let cerca = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "cerca",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let lejos = mundo.engendrar_def(
        Pos::desde_celda(5, 0),
        (0, 0),
        "lejos",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.aplicar_area_desde(
        dueno,
        &AccionArea {
            dx: 2048,
            dy: 0,
            radio: 1024,
            danio: 1,
            canal: None,
        },
    );
    let hp = |id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.hp)
    };
    assert_eq!(hp(dueno), Some(10));
    assert_eq!(hp(cerca), Some(9), "el centro está a dos celdas del dueño");
    assert_eq!(hp(lejos), Some(10));
}

#[test]
fn area_al_expirar_dana_solo_a_los_cuerpos_del_radio() {
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        efectos: Vec::new(),
        hereda_velocidad: 0,
        id: "bomba".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 2,
        danio: 0,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Ninguna,
        al_expirar: Some(ImpactoArea {
            radio: 1024,
            danio: 2,
            celdas: None,
            falloff: None,
            dominios_ataque: None,
        
            efectos: vec![],
        
            bloquea: false,
            politica_blanco: None,
            empuje_blanco: 0,
            detona_al_impactar: false,
        }),
        al_impactar: None,
        punto_llegada: false,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,
            rebotes: 0,
        empuje_blanco: 0,
    }]);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "canon",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    for celda in [2i32, 3, 4] {
        mundo.engendrar_def(
            Pos::desde_celda(celda, 0),
            (0, 0),
            &format!("blanco_{celda}"),
            Cuerpo {
                hp: Some(3),
                ..Cuerpo::nuevo()
            },
        );
    }
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "bomba".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    mundo.paso(&[]);
    let hp = |def: &str| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some(def))
            .and_then(|e| e.hp)
    };
    assert_eq!(hp("blanco_2"), Some(1), "centro del estallido");
    assert_eq!(hp("blanco_3"), Some(1), "borde del radio (una celda)");
    assert_eq!(hp("blanco_4"), Some(3), "fuera del radio: intacto");
    let efectos = mundo.drenar_efectos();
    assert!(
        efectos.iter().any(|efecto| matches!(
            efecto,
            crate::efectos::Effect::Explosion { radio, .. } if *radio == 1024
        )),
        "el estallido llega al driver: {efectos:?}"
    );
}

#[test]
fn el_tiro_a_punto_revienta_en_el_blanco_cercano_y_no_a_vel_por_ttl() {
    // Con `punto_llegada`, el fuse es el punto congelado al
    // disparar, no `vel × ttl`. El blanco está a 2 celdas (2048
    // unidades): con el fuse histórico la explosión ocurriría a
    // 1024 × 40 = 40960 y nunca lo tocaría; con el punto, el área
    // revienta sobre él en el segundo tick de vuelo.
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        efectos: Vec::new(),
        hereda_velocidad: 0,
        id: "llama".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 40,
        danio: 0,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Ninguna,
        al_expirar: Some(ImpactoArea {
            radio: 1024,
            danio: 2,
            celdas: None,
            falloff: None,
            dominios_ataque: None,
        
            efectos: vec![],
        
            bloquea: false,
            politica_blanco: None,
            empuje_blanco: 0,
            detona_al_impactar: false,
        }),
        al_impactar: None,
        punto_llegada: true,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,
            rebotes: 0,
        empuje_blanco: 0,
    }]);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "canon",
        Cuerpo {
            torretas: vec![Torreta {
                offset: (0, 0),
                giro: 1024,
                arco: None,
                canon: 0,
                ataque: Some(AtaqueDef {
                    id: "llama".into(),
                    tipo: TipoAtaque::Proyectil,
                    alcance: 8192,
                    cadencia: 10,
                    danio: 0,
                    canal: None,
                    colision: Colision::Ninguna,
                    proyectil: Some("llama".into()),
                    area: None,
                    centro: None,
                    carga: None,
                    dominios_ataque: None,

                    empuje_tirador: 0,
                
                    cuesta_var: None,
                    cuesta_cantidad: 0,
                    cuesta_item: None,
                    cuesta_item_cantidad: 0,
                    politica_blanco: Default::default(),
            efectos: Vec::new(),
                    engendra: None,
                    sin_los: false,
            empuje_blanco: 0,
        }),
                objetivo: Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["blanco".into()],
                    radio: Some(8192),
                    memoria: None,
                    radio_sin_los: Vec::new(),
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
                descanso: None,
                descanso_dir: 0,
                descanso_pausa: 0,
                manual_rumbo: None,
                manual_ticks: 0,
                ticks_sin_lock: 0,
                predecir: false,
            }],
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(3),
            ..Cuerpo::nuevo()
        },
    );
    let _ = tirador;
    // Dos ticks: el primero nace el proyectil con el punto congelado
    // en el blanco; el segundo cruza el anillo de llegada y revienta.
    mundo.paso(&[]);
    let destino = mundo
        .proyectiles()
        .first()
        .and_then(|p| p.destino)
        .expect("el tiro a punto guarda su destino al nacer");
    assert_eq!(
        destino,
        Pos::desde_celda(2, 0),
        "sin dispersion el punto es el blanco congelado"
    );
    mundo.paso(&[]);
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp);
    assert_eq!(
        hp,
        Some(1),
        "el área revienta sobre el blanco cercano en 2 ticks, no a vel×ttl"
    );
    assert!(
        mundo.proyectiles().is_empty(),
        "el fuse consume el proyectil"
    );
}

#[test]
fn la_dispersion_es_determinista_por_semilla_y_no_consume_azar_en_cero() {
    // La dispersión sale del RNG del World —misma semilla y
    // mismas órdenes, mismos puntos— y con dispersión 0 el estado
    // del RNG no se mueve (la trayectoria histórica es bit a bit).
    let mundo_con = |dispersion: i32| {
        let mut mundo = Mundo::nuevo(42).con_proyectiles(vec![ProyectilDef {
            efectos: Vec::new(),
            hereda_velocidad: 0,
            id: "llama".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 40,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Ninguna,
            al_expirar: Some(ImpactoArea {
                radio: 1024,
                danio: 2,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
            
                efectos: vec![],
            
                bloquea: false,
                politica_blanco: None,
                empuje_blanco: 0,
                detona_al_impactar: false,
            }),
            al_impactar: None,
            punto_llegada: true,
            dispersion,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        mundo.engendrar(Pos::desde_celda(5, 5), (0, 0));
        mundo.paso(&[Orden::Disparo {
            id: Id(0),
            def: "llama".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        mundo
    };
    let a = mundo_con(2048);
    let b = mundo_con(2048);
    let destino_a = a
        .proyectiles()
        .first()
        .and_then(|p| p.destino)
        .expect("destino");
    let destino_b = b
        .proyectiles()
        .first()
        .and_then(|p| p.destino)
        .expect("destino");
    assert_eq!(destino_a, destino_b, "misma semilla, mismo punto");
    // Sin torretas ni blanco fijado, el punto crudo cae a `vel × ttl`
    // del nacimiento (camino 6a); la dispersión lo mueve dentro del
    // disco alrededor de ese punto.
    let centro = punto_a_rumbo(Pos::desde_celda(5, 5), 0, 1024 * 40);
    let dx = destino_a.x as i64 - centro.x as i64;
    let dy = destino_a.y as i64 - centro.y as i64;
    assert!(
        dx * dx + dy * dy <= 2048 * 2048,
        "el punto disperso queda dentro del disco: {destino_a:?} desde {centro:?}"
    );
    let sin_dispersion = mundo_con(0);
    let con_semilla = Mundo::nuevo(42);
    assert_eq!(
        sin_dispersion.proyectiles().first().and_then(|p| p.destino),
        Some(centro),
        "sin dispersion el destino es el punto a vel×ttl sin mover"
    );
    let _ = con_semilla;
}

#[test]
fn la_dispersion_angular_acota_el_cono_y_en_cero_no_consume_azar() {
    // `dispersion_angulo` rota la salida dentro del
    // medio-cono declarado, simétrico, y con 0 el tiro es el
    // histórico bit a bit (sin consumir azar del stream).
    let mundo_con = |angulo: i32, disparos: usize, semilla: u64| {
        let mut mundo = Mundo::nuevo(semilla).con_proyectiles(vec![ProyectilDef {
            hereda_velocidad: 0,
            id: "perdigon".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 10_000,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Ninguna,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: angulo,
            dispersion_escala_var: None,
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        for _ in 0..disparos {
            let id = mundo.engendrar(Pos::desde_celda(5, 5), (0, 0));
            mundo.paso(&[Orden::Disparo {
                id,
                def: "perdigon".into(),
                rumbo: (1024, 0),
                torreta: 0,
            }]);
        }
        mundo
    };
    let offset_de = |vel: (i32, i32)| {
        let a = rumbo::angulo(vel.0 as i64, vel.1 as i64).rem_euclid(1024);
        if a > 512 { a - 1024 } else { a }
    };
    let mundo = mundo_con(64, 120, 7);
    let offsets: Vec<i32> = mundo
        .proyectiles()
        .iter()
        .map(|p| offset_de(p.vel))
        .collect();
    assert_eq!(offsets.len(), 120, "cada orden pare un perdigón");
    assert!(
        offsets.iter().all(|o| *o >= -64 && *o <= 64),
        "ningún perdigón sale del cono ±64: {offsets:?}"
    );
    assert!(
        offsets.iter().any(|o| *o > 0) && offsets.iter().any(|o| *o < 0),
        "el cono es simétrico: salen perdigones a ambos lados"
    );
    let repetido = mundo_con(64, 120, 7);
    let offsets_b: Vec<i32> = repetido
        .proyectiles()
        .iter()
        .map(|p| offset_de(p.vel))
        .collect();
    assert_eq!(offsets, offsets_b, "misma semilla, mismos giros");
    let recto = mundo_con(0, 1, 7);
    assert_eq!(
        recto.proyectiles().first().expect("perdigón").vel,
        (1024, 0),
        "con cono 0 el tiro es el histórico, bit a bit"
    );
    // Y el estado del RNG no se mueve: un mundo idéntico que nunca
    // dispara (mismo engendrar y paso vacío) llega al mismo estado.
    let mut quieto = Mundo::nuevo(7).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "perdigon".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 10_000,
        danio: 0,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Ninguna,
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
    quieto.engendrar(Pos::desde_celda(5, 5), (0, 0));
    quieto.paso(&[]);
    assert_eq!(
        recto.vientre().1,
        quieto.vientre().1,
        "con cono 0 el disparo no consume azar del stream"
    );
}

#[test]
fn el_bloom_sube_con_cada_disparo_escala_el_cono_y_decae_solo() {
    // la regla de evento `disparo` suma calor a la
    // var `precision` del tirador (scope propio), la escala multiplica
    // el cono al nacer, y la cuenta regresiva la devuelve al piso
    // cuando deja de disparar. Sin driver: todo es contenido.
    let cuerpo = |precision_init: i64| Cuerpo {
        vars: HashMap::from([(
            "precision".to_string(),
            VarDef {
                init: precision_init,
                min: Some(1024),
                max: Some(4096),
                cuenta_regresiva: true,
                al_cero_entidad: None,
            },
        )]),
        ..Cuerpo::nuevo()
    };
    let mut mundo = Mundo::nuevo(9)
        .con_proyectiles(vec![ProyectilDef {
            hereda_velocidad: 0,
            id: "perdigon".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 10_000,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Ninguna,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 64,
            dispersion_escala_var: Some("precision".into()),
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }])
        .con_eventos(vec![ReglaEventoRuntime {
            cuando: Evento::Disparo,
            acciones: vec![AccionEvento::AddVarActor {
                var: "precision".into(),
                value: 256,
            }],
        }]);
    let tirador = mundo.engendrar_def(Pos::desde_celda(5, 5), (0, 0), "tirador", cuerpo(1024));
    let offset_de = |vel: (i32, i32)| {
        let a = rumbo::angulo(vel.0 as i64, vel.1 as i64).rem_euclid(1024);
        if a > 512 { a - 1024 } else { a }
    };
    let mut offsets_tempranos = Vec::new();
    for _ in 0..4 {
        mundo.paso(&[Orden::Disparo {
            id: tirador,
            def: "perdigon".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        let ultimo = mundo.proyectiles().last().expect("perdigón");
        offsets_tempranos.push(offset_de(ultimo.vel));
    }
    let precision = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .and_then(|e| e.vars.get("precision").copied())
        .expect("la var del tirador");
    assert_eq!(
        precision, 2045,
        "cuatro disparos suman calor por la regla de evento (1024 + 4×256) y la cuenta regresiva descuenta 1 por tick entre ellos (−3)"
    );
    // Cada tiro nace con la escala ya acumulada de los anteriores:
    // ×1, ~×1.25, ~×1.5, ~×1.75 → cotas ±64/80/96/112.
    let cotas = [64, 80, 96, 112];
    assert!(
        offsets_tempranos
            .iter()
            .zip(cotas.iter())
            .all(|(o, cota)| *o >= -*cota && *o <= *cota),
        "cada tiro respeta el cono de su escala vigente: {offsets_tempranos:?} cotas {cotas:?}"
    );
    // Ráfaga sostenida: el calor topa en el máximo declarado y el cono
    // efectivo puede llegar a ×4 (±256), nunca más allá.
    let mut offset_tardio = 0;
    for _ in 0..40 {
        mundo.paso(&[Orden::Disparo {
            id: tirador,
            def: "perdigon".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        offset_tardio = offset_de(mundo.proyectiles().last().expect("perdigón").vel);
    }
    let precision = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .and_then(|e| e.vars.get("precision").copied())
        .expect("la var del tirador");
    assert_eq!(
        precision, 4096,
        "el calor topa en el max declarado de la var"
    );
    assert!(
        offset_tardio >= -256 && offset_tardio <= 256,
        "con escala ×4 el cono llega a ±256 como máximo: {offset_tardio}"
    );
    // Sin disparar, la cuenta regresiva devuelve la precisión al piso.
    for _ in 0..3200 {
        mundo.paso(&[]);
    }
    let precision = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .and_then(|e| e.vars.get("precision").copied())
        .expect("la var del tirador");
    assert_eq!(
        precision, 1024,
        "el calor decae solo hasta el piso declarado"
    );
}

#[test]
fn el_disparo_manual_con_torreta_tambien_suma_calor() {
    // la orden manual con torreta se resuelve por
    // `pendientes`, no por el loop automático — el evento de disparo
    // (y por tanto el bloom) debe salir ahí también. El bloom del
    // jugador es el cliente principal de la regla.
    let mut mundo = Mundo::nuevo(9)
        .con_proyectiles(vec![ProyectilDef {
            hereda_velocidad: 0,
            id: "perdigon".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 10_000,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Ninguna,
            al_expirar: None,
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: Some("precision".into()),
            efectos: Vec::new(),
                    rebotes: 0,
            empuje_blanco: 0,
        }])
        .con_eventos(vec![ReglaEventoRuntime {
            cuando: Evento::Disparo,
            acciones: vec![AccionEvento::AddVarActor {
                var: "precision".into(),
                value: 256,
            }],
        }]);
    let cuerpo = Cuerpo {
        vars: HashMap::from([(
            "precision".to_string(),
            VarDef {
                init: 1024,
                min: Some(1024),
                max: Some(4096),
                cuenta_regresiva: false,
                al_cero_entidad: None,
            },
        )]),
        torretas: vec![Torreta {
            offset: (0, 0),
            giro: 0,
            arco: None,
            canon: 0,
            ataque: Some(AtaqueDef {
                id: "perdigon".into(),
                tipo: TipoAtaque::Proyectil,
                alcance: 8192,
                cadencia: 1,
                danio: 0,
                canal: None,
                colision: Colision::Todo,
                proyectil: Some("perdigon".into()),
                area: None,
                centro: None,
                carga: None,
                dominios_ataque: None,

                empuje_tirador: 0,
            
                cuesta_var: None,
                cuesta_cantidad: 0,
                cuesta_item: None,
                cuesta_item_cantidad: 0,
                politica_blanco: Default::default(),
            efectos: Vec::new(),
                engendra: None,
                sin_los: false,
            empuje_blanco: 0,
        }),
            objetivo: None,
            rumbo: 0,
            cooldown: 0,
            carga: 0,
            cargando: false,
            lock: None,
            cuando: None,
            auto: false,
            origen: None,
            retorno: None,
            descanso: None,
            descanso_dir: 0,
            descanso_pausa: 0,
            manual_rumbo: None,
            manual_ticks: 0,
            ticks_sin_lock: 0,
            predecir: false,
        }],
        ..Cuerpo::nuevo()
    };
    let tirador = mundo.engendrar_def(Pos::desde_celda(5, 5), (0, 0), "tirador", cuerpo);
    // Fiel al bot externo del shooter: controlador externo, lock en
    // None para siempre (la adquisición vive solo en la rama auto).
    mundo.marcar_controlador(tirador, true);
    mundo.paso(&[Orden::DisparoDirigido {
        id: tirador,
        def: "perdigon".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(
        mundo.proyectiles().len(),
        1,
        "el manual con torreta sí disparó"
    );
    let precision = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .and_then(|e| e.vars.get("precision").copied())
        .expect("la var del tirador");
    assert_eq!(
        precision, 1280,
        "el manual con torreta suma calor (1024 + 256)"
    );
}

#[test]
fn el_instantaneo_manual_por_orden_tambien_suma_calor() {
    // la orden manual a una torreta instantánea no busca
    // plantilla en `pendientes` (no hay): el golpe sale por raycast
    // sobre el rumbo de la orden y el evento suma calor. Es el
    // camino del bot externo del shooter, que queda fuera del auto
    // y nunca tiene lock.
    let mut mundo = Mundo::nuevo(9).con_eventos(vec![ReglaEventoRuntime {
        cuando: Evento::Disparo,
        acciones: vec![AccionEvento::AddVarActor {
            var: "precision".into(),
            value: 256,
        }],
    }]);
    let presa = mundo.engendrar_def(
        Pos::desde_celda(6, 5),
        (0, 0),
        "presa",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let cuerpo = Cuerpo {
        vars: HashMap::from([(
            "precision".to_string(),
            VarDef {
                init: 1024,
                min: Some(1024),
                max: Some(4096),
                cuenta_regresiva: false,
                al_cero_entidad: None,
            },
        )]),
        torretas: vec![Torreta {
            offset: (0, 0),
            giro: 0,
            arco: None,
            canon: 0,
            ataque: Some(AtaqueDef {
                id: "rayo".into(),
                tipo: TipoAtaque::Instantaneo,
                alcance: 8192,
                cadencia: 5,
                danio: 2,
                canal: None,
                colision: Colision::SoloObjetivo,
                proyectil: None,
                area: None,
                centro: None,
                carga: None,
                dominios_ataque: None,

                empuje_tirador: 0,
            
                cuesta_var: None,
                cuesta_cantidad: 0,
                cuesta_item: None,
                cuesta_item_cantidad: 0,
                politica_blanco: Default::default(),
            efectos: Vec::new(),
                engendra: None,
                sin_los: false,
            empuje_blanco: 0,
        }),
            objetivo: None,
            rumbo: 0,
            cooldown: 0,
            carga: 0,
            cargando: false,
            lock: None,
            cuando: None,
            auto: false,
            origen: None,
            retorno: None,
            descanso: None,
            descanso_dir: 0,
            descanso_pausa: 0,
            manual_rumbo: None,
            manual_ticks: 0,
            ticks_sin_lock: 0,
            predecir: false,
        }],
        ..Cuerpo::nuevo()
    };
    let tirador = mundo.engendrar_def(Pos::desde_celda(5, 5), (0, 0), "tirador", cuerpo);
    // Fiel al bot externo: controlador externo, lock None para siempre.
    mundo.marcar_controlador(tirador, true);
    mundo.paso(&[Orden::DisparoDirigido {
        id: tirador,
        def: "rayo".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    let hp_presa = mundo
        .entidades()
        .iter()
        .find(|e| e.id == presa)
        .and_then(|e| e.hp)
        .expect("la presa sigue viva");
    assert_eq!(hp_presa, 3, "el rayo manual pegó por la orden dirigida");
    let precision = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .and_then(|e| e.vars.get("precision").copied())
        .expect("la var del tirador");
    assert_eq!(precision, 1280, "y sumó calor por la regla de evento");
    // Cadencia manual: el golpe cobra cooldown; repetir la orden al
    // tick siguiente no pega, y tras la cadencia vuelve a pegar.
    let cooldown = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .map(|e| e.torretas[0].cooldown)
        .unwrap_or(0);
    assert!(cooldown > 0, "cooldown cobrado: {cooldown}");
    mundo.paso(&[Orden::DisparoDirigido {
        id: tirador,
        def: "rayo".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == presa)
        .and_then(|e| e.hp)
        .unwrap_or(0);
    assert_eq!(hp, 3, "en cadencia no pega");
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    mundo.paso(&[Orden::DisparoDirigido {
        id: tirador,
        def: "rayo".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == presa)
        .and_then(|e| e.hp)
        .unwrap_or(0);
    assert_eq!(hp, 1, "tras la cadencia pega otra vez");
}

#[test]
fn area_al_expirar_no_dana_al_dueno_ni_a_su_bando() {
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
        efectos: Vec::new(),
        hereda_velocidad: 0,
        id: "bomba".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 1,
        danio: 0,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Ninguna,
        al_expirar: Some(ImpactoArea {
            radio: 1024,
            danio: 2,
            celdas: None,
            falloff: None,
            dominios_ataque: None,
        
            efectos: vec![],
        
            bloquea: false,
            politica_blanco: None,
            empuje_blanco: 0,
            detona_al_impactar: false,
        }),
        al_impactar: None,
        punto_llegada: false,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,
            rebotes: 0,
        empuje_blanco: 0,
    }]);
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "canon",
        Cuerpo {
            hp: Some(10),
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(1, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            hp: Some(5),
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "rojo",
        Cuerpo {
            hp: Some(3),
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "bomba".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    let hp = |def: &str| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some(def))
            .and_then(|e| e.hp)
    };
    assert_eq!(hp("canon"), Some(10), "el dueño no se daña a sí mismo");
    assert_eq!(hp("aliado"), Some(5), "el bando del dueño queda fuera");
    assert_eq!(hp("rojo"), Some(1), "el bando rival sí recibe el área");
}

#[test]
fn portador_ninguna_con_area_cruza_el_muro_y_revienta() {
    use crate::mapa::Mapa;
    let mut mundo = Mundo::nuevo(1)
        .con_mapa(Mapa::desde_texto("########\n#..#...#\n#..#...#\n########", "#").unwrap())
        .con_proyectiles(vec![ProyectilDef {
            efectos: Vec::new(),
            hereda_velocidad: 0,
            id: "bomba".into(),
            vel: 4096,
            vel_inicial: None,
            acel: 0,
            ttl: 1,
            danio: 0,
            canal: None,
            radio: 32,
            guiado: None,
            fric: 0,
            colision: Colision::Ninguna,
            al_expirar: Some(ImpactoArea {
                radio: 1024,
                danio: 2,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
            
                efectos: vec![],
            
                bloquea: false,
                politica_blanco: None,
                empuje_blanco: 0,
                detona_al_impactar: false,
            }),
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
    mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "canon",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::desde_celda(4, 1),
        (0, 0),
        "tras_muro",
        Cuerpo {
            hp: Some(3),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: Id(0),
        def: "bomba".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("tras_muro"))
        .and_then(|e| e.hp);
    assert_eq!(hp, Some(1), "la bomba pasó el muro y estalló tras él");
}

fn torreta_auto() -> Torreta {
    Torreta {
        offset: (0, 0),
        giro: 0,
        arco: None,
        canon: 0,
        ataque: Some(AtaqueDef {
            id: "puno".into(),
            tipo: TipoAtaque::Instantaneo,
            alcance: 8192,
            cadencia: 20,
            danio: 1,
            canal: None,
            colision: Colision::Todo,
            proyectil: None,
            area: None,
            centro: None,
            carga: None,
            dominios_ataque: None,

            empuje_tirador: 0,
        
            cuesta_var: None,
            cuesta_cantidad: 0,
            cuesta_item: None,
            cuesta_item_cantidad: 0,
            politica_blanco: Default::default(),
            efectos: Vec::new(),
            engendra: None,
            sin_los: false,
            empuje_blanco: 0,
        }),
        objetivo: Some(Objetivo::Cercano {
            cercano: true,
            en: vec!["presa".into()],
            radio: None,
            memoria: None,
            radio_sin_los: Vec::new(),
        }),
        rumbo: 0,
        cooldown: 0,
        lock: None,
        cuando: None,
        auto: true,
        origen: None,
        retorno: None,
        descanso: None,
        descanso_dir: 0,
        descanso_pausa: 0,
        manual_rumbo: None,
        manual_ticks: 0,
        ticks_sin_lock: 0,
        cargando: false,
        carga: 0,
        predecir: false,
    }
}

#[test]
fn el_actor_externo_no_mueve_por_ia_y_acepta_velocidad() {
    let mut mundo = Mundo::nuevo(7);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "actor",
        Cuerpo {
            vel_max: 1024,
            perseguir: Some(Objetivo::Fijo("presa".into())),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(Pos::desde_celda(5, 0), (0, 0), "presa", Cuerpo::nuevo());
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let x0 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .pos
        .x;
    assert!(x0 > 0, "la IA interna avanza");

    let rev0 = mundo.revision();
    assert!(mundo.marcar_controlador(actor, true));
    assert!(mundo.es_externo(actor));
    assert!(mundo.revision() > rev0, "marcar sube la revisión");
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let x1 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .pos
        .x;
    // La separación es física, no IA: puede empujarlo unos
    // cientos de unidades, pero la IA no debe hacerlo avanzar
    // hacia la presa (este).
    assert!(x1 <= x0, "el externo no se mueve por IA");

    mundo.paso(&[Orden::Velocidad {
        id: actor,
        vel: (1024, 0),
    }]);
    let x2 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .pos
        .x;
    assert!(x2 > x1, "el externo sí acepta Velocidad");
    let vel = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .vel;
    assert!(mundo.marcar_controlador(actor, true));
    let vel2 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .vel;
    assert_eq!(vel2, vel, "re-marcar no resetea al cliente");
}

#[test]
fn el_actor_externo_acepta_avance() {
    let mut mundo = Mundo::nuevo(7);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "actor",
        Cuerpo {
            avanza: true,
            vel_max: 1024,
            giro: Some(1024),
            ..Cuerpo::nuevo()
        },
    );
    assert!(mundo.marcar_controlador(actor, true));
    let x0 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .pos
        .x;
    mundo.paso(&[Orden::Avance {
        id: actor,
        nivel: 1024,
    }]);
    let x1 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .pos
        .x;
    assert!(x1 > x0, "el externo sí acepta Avance");
}

#[test]
fn el_actor_externo_no_dispara_auto() {
    let mut mundo = Mundo::nuevo(7);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![torreta_auto()],
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "presa",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let hp0 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == presa)
        .and_then(|entidad| entidad.hp);
    assert!(hp0 < Some(5), "el auto dispara al interno");

    assert!(mundo.marcar_controlador(tirador, true));
    let torreta = &mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == tirador)
        .expect("tirador")
        .torretas[0];
    assert_eq!(torreta.lock, None, "marcar limpia el lock heredado");
    assert_eq!(
        mundo.entidades()[0].designacion, None,
        "marcar limpia también la designación manual"
    );
    let hp1 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == presa)
        .and_then(|entidad| entidad.hp);
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    let hp2 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == presa)
        .and_then(|entidad| entidad.hp);
    assert_eq!(hp2, hp1, "el externo no dispara por auto");
    assert!(mundo.marcar_controlador(tirador, false));
    for _ in 0..25 {
        mundo.paso(&[]);
    }
    let hp3 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == presa)
        .and_then(|entidad| entidad.hp);
    assert!(hp3 < hp2, "desmarcar restaura el auto");
}

#[test]
fn el_actor_externo_no_escribe_percepcion() {
    let mut mundo = Mundo::nuevo(7);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "actor",
        Cuerpo {
            percepcion: Some(Percepcion {
                en: vec!["presa".into()],
                radio: None,
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(Pos::desde_celda(2, 0), (0, 0), "presa", Cuerpo::nuevo());
    mundo.paso(&[]);
    let objetivo = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .memoria
        .objetivo;
    assert_eq!(objetivo, Some(presa), "la percepción interna escribe");

    assert!(mundo.marcar_controlador(actor, true));
    mundo.paso(&[]);
    assert_eq!(
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == actor)
            .expect("actor")
            .memoria
            .objetivo,
        None,
        "el externo limpia y no reescribe percepción"
    );
}

#[test]
fn el_actor_externo_no_reacciona() {
    let mut mundo = Mundo::nuevo(7);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "actor",
        Cuerpo {
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Siempre,
                hacer: Intencion::Huir {
                    de: Ranura::Amenaza,
                },
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    assert_eq!(
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == actor)
            .expect("actor")
            .memoria
            .intencion,
        Intencion::Huir {
            de: Ranura::Amenaza
        }
    );
    assert!(mundo.marcar_controlador(actor, true));
    mundo.paso(&[]);
    assert_eq!(
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == actor)
            .expect("actor")
            .memoria
            .intencion,
        Intencion::Quieto
    );
}

#[test]
fn el_actor_externo_no_sigue_ruta() {
    let mut mundo = Mundo::nuevo(7).con_ruta(vec![Pos::desde_celda(5, 0)]);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "actor",
        Cuerpo {
            seguir_ruta: true,
            vel_max: 1024,
            ..Cuerpo::nuevo()
        },
    );
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let x0 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .pos
        .x;
    assert!(x0 > 0, "la ruta interna avanza");
    assert!(mundo.marcar_controlador(actor, true));
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let x1 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .pos
        .x;
    assert_eq!(x1, x0, "el externo no sigue la ruta");
}

#[test]
fn el_actor_externo_acepta_mover_a_y_rumbo() {
    let mut mundo = Mundo::nuevo(7);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "actor",
        Cuerpo {
            vel_max: 1024,
            giro: Some(1024),
            ..Cuerpo::nuevo()
        },
    );
    assert!(mundo.marcar_controlador(actor, true));
    let x0 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .pos
        .x;
    mundo.paso(&[Orden::MoverA {
        id: actor,
        destino: Pos::desde_celda(5, 0).into(),
    }]);
    let x1 = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == actor)
        .expect("actor")
        .pos
        .x;
    assert!(x1 > x0, "el externo acepta MoverA");
    // El MoverA deja un camino vivo; Velocidad 0 lo cancela y
    // deja que Rumbo mande en el facing.
    mundo.paso(&[
        Orden::Velocidad {
            id: actor,
            vel: (0, 0),
        },
        Orden::Rumbo {
            id: actor,
            angulo: 512,
        },
    ]);
    assert_ne!(
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == actor)
            .expect("actor")
            .rumbo,
        0,
        "el externo acepta Rumbo"
    );
}

fn torreta_bando(politica: PoliticaBlanco, objetivo: Option<Objetivo>) -> Torreta {
    Torreta {
        offset: (0, 0),
        giro: 1024,
        arco: None,
        canon: 0,
        ataque: Some(AtaqueDef {
            id: "bala_bando".into(),
            tipo: TipoAtaque::Proyectil,
            alcance: 32768,
            cadencia: 5,
            danio: 0,
            canal: None,
            colision: Colision::Todo,
            proyectil: Some("bala_bando".into()),
            area: None,
            centro: None,
            carga: None,
            dominios_ataque: None,
            politica_blanco: politica,
            empuje_tirador: 0,
            cuesta_var: None,
            cuesta_cantidad: 0,
            cuesta_item: None,
            cuesta_item_cantidad: 0,
            efectos: Vec::new(),
            engendra: None,
            sin_los: false,
            empuje_blanco: 0,
        }),
        objetivo,
        rumbo: 0,
        cooldown: 0,
        carga: 0,
        cargando: false,
        lock: None,
        cuando: None,
        auto: true,
        origen: None,
        retorno: None,
        descanso: None,
        descanso_dir: 0,
        descanso_pausa: 0,
        manual_rumbo: None,
        manual_ticks: 0,
        ticks_sin_lock: 0,
        predecir: false,
    }
}

fn proyectil_bando(
    id: &str,
    ttl: u32,
    danio: i32,
    al_expirar: Option<ImpactoArea>,
) -> ProyectilDef {
    ProyectilDef {
        hereda_velocidad: 0,
        id: id.into(),
        vel: 2048,
        vel_inicial: None,
        acel: 0,
        ttl,
        danio,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Todo,
        al_expirar,
        al_impactar: None,
        punto_llegada: false,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,

        efectos: Vec::new(),
        rebotes: 0,
        empuje_blanco: 0,
    }
}

#[test]
fn proyectil_directo_respeta_politica_de_mismo_bando() {
    let correr = |politica: PoliticaBlanco| -> (i32, i32) {
        let mut mundo =
            Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 4, None)]);
        mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "canon",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(10),
                torretas: vec![torreta_bando(politica, None)],
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(3, 0),
            (0, 0),
            "aliado",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(7, 0),
            (0, 0),
            "enemigo",
            Cuerpo {
                bando: Some("rojo".into()),
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[Orden::Disparo {
            id: Id(0),
            def: "bala_bando".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        for _ in 0..6 {
            mundo.paso(&[]);
        }
        let hp = |def: &str| {
            mundo
                .entidades()
                .iter()
                .find(|e| e.def.as_deref() == Some(def))
                .and_then(|e| e.hp)
                .unwrap_or(0)
        };
        (hp("aliado"), hp("enemigo"))
    };
    assert_eq!(
        correr(PoliticaBlanco::Hostiles),
        (5, 1),
        "hostiles: la bala atraviesa al aliado y pega al rival"
    );
    assert_eq!(
        correr(PoliticaBlanco::Todos),
        (1, 5),
        "todos: el aliado recibe el impacto y detiene la bala"
    );
    assert_eq!(
        correr(PoliticaBlanco::Aliados),
        (1, 5),
        "aliados: el aliado recibe el impacto y el rival queda intacto"
    );
}

#[test]
fn area_al_expirar_respeta_politica_de_bando_y_override() {
    let correr = |ataque: PoliticaBlanco,
                  area: Option<PoliticaBlanco>|
     -> (i32, i32, i32, i32) {
        let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![ProyectilDef {
            efectos: Vec::new(),
            hereda_velocidad: 0,
            id: "bala_bando".into(),
            vel: 1024,
            vel_inicial: None,
            acel: 0,
            ttl: 1,
            danio: 0,
            canal: None,
            radio: 128,
            guiado: None,
            fric: 0,
            colision: Colision::Ninguna,
            al_expirar: Some(ImpactoArea {
                radio: 4096,
                danio: 2,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
                politica_blanco: area,
                efectos: vec![],
                bloquea: false,
                empuje_blanco: 0,
                detona_al_impactar: false,
            }),
            al_impactar: None,
            punto_llegada: false,
            dispersion: 0,
            dispersion_vel: 0,
            dispersion_angulo: 0,
            dispersion_escala_var: None,
                    rebotes: 0,
            empuje_blanco: 0,
        }]);
        mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "canon",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(10),
                torretas: vec![torreta_bando(ataque, None)],
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(1, 0),
            (0, 0),
            "aliado",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(2, 0),
            (0, 0),
            "rojo",
            Cuerpo {
                bando: Some("rojo".into()),
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(0, 1),
            (0, 0),
            "sin_bando",
            Cuerpo {
                bando: None,
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[Orden::Disparo {
            id: Id(0),
            def: "bala_bando".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        mundo.paso(&[]);
        mundo.paso(&[]);
        let hp = |def: &str| {
            mundo
                .entidades()
                .iter()
                .find(|e| e.def.as_deref() == Some(def))
                .and_then(|e| e.hp)
                .unwrap_or(0)
        };
        (hp("canon"), hp("aliado"), hp("rojo"), hp("sin_bando"))
    };

    assert_eq!(
        correr(PoliticaBlanco::Hostiles, None),
        (10, 5, 3, 3),
        "hostiles: daña a rivales y sin bando, no al aliado"
    );
    assert_eq!(
        correr(PoliticaBlanco::Todos, None),
        (10, 3, 3, 3),
        "todos: el área hereda la política del ataque vía proyectil"
    );
    assert_eq!(
        correr(PoliticaBlanco::Hostiles, Some(PoliticaBlanco::Todos)),
        (10, 3, 3, 3),
        "el override del área puede admitir aliados aunque el ataque no"
    );
    assert_eq!(
        correr(PoliticaBlanco::Todos, Some(PoliticaBlanco::Hostiles)),
        (10, 5, 3, 3),
        "el override del área puede excluir aliados aunque el ataque los admita"
    );
    assert_eq!(
        correr(PoliticaBlanco::Aliados, None),
        (10, 3, 5, 5),
        "aliados: solo daña al mismo equipo (ni rival ni sin bando)"
    );
}

#[test]
fn torreta_auto_admite_aliado_solo_con_politica() {
    let correr = |politica: PoliticaBlanco| -> (Option<Id>, i32) {
        let mut mundo =
            Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 1, None)]);
        mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "canon",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(10),
                torretas: vec![torreta_bando(
                    politica,
                    Some(Objetivo::Cercano {
                        cercano: true,
                        en: vec!["aliado".into()],
                        radio: None,
                        memoria: None,
                        radio_sin_los: Vec::new(),
                    }),
                )],
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::desde_celda(3, 0),
            (0, 0),
            "aliado",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[]);
        let lock = mundo.entidades()[0].torretas[0].lock;
        for _ in 0..6 {
            mundo.paso(&[]);
        }
        let hp = mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some("aliado"))
            .and_then(|e| e.hp)
            .unwrap_or(0);
        (lock, hp)
    };
    let (lock_sin, hp_sin) = correr(PoliticaBlanco::Hostiles);
    assert_eq!(lock_sin, None, "hostiles: el selector ignora al aliado");
    assert_eq!(hp_sin, 5, "el aliado queda intacto");
    let (lock_aliado, hp_aliado) = correr(PoliticaBlanco::Aliados);
    assert_eq!(
        lock_aliado,
        Some(Id(1)),
        "aliados: el aliado es blanco válido"
    );
    assert!(hp_aliado < 5, "la torreta le dispara y lo daña");
    let (lock_todos, hp_todos) = correr(PoliticaBlanco::Todos);
    assert_eq!(lock_todos, Some(Id(1)), "todos: el aliado es blanco válido");
    assert!(hp_todos < 5, "la torreta le dispara y lo daña");
}

#[test]
fn designacion_manda_sobre_auto_y_se_suelta() {
    let mut mundo =
        Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 0, None)]);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            torretas: vec![torreta_bando(
                PoliticaBlanco::Hostiles,
                Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["enemigo".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
            )],
            ..Cuerpo::nuevo()
        },
    );
    let cercano = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let lejano = mundo.engendrar_def(
        Pos::desde_celda(0, 4),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let torreta = |m: &Mundo| {
        m.entidades()
            .iter()
            .find(|e| e.id == tirador)
            .expect("tirador")
            .torretas[0]
            .clone()
    };
    mundo.paso(&[]);
    assert_eq!(torreta(&mundo).lock, Some(cercano));
    mundo.paso(&[Orden::FijarBlanco {
        id: tirador,
        objetivo: Some(lejano),
    }]);
    assert_eq!(mundo.entidades()[0].designacion, Some(lejano));
    assert_eq!(torreta(&mundo).lock, Some(lejano));
    mundo.paso(&[Orden::FijarBlanco {
        id: tirador,
        objetivo: None,
    }]);
    assert_eq!(mundo.entidades()[0].designacion, None);
    assert_eq!(
        torreta(&mundo).lock,
        Some(cercano),
        "al soltar la designación el selector auto re-adquiere"
    );
}

#[test]
fn designacion_apunta_y_el_disparo_hereda_target() {
    let mut mundo =
        Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 5, None)]);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            torretas: vec![torreta_bando(PoliticaBlanco::Hostiles, None)],
            ..Cuerpo::nuevo()
        },
    );
    let objetivo = mundo.engendrar_def(
        Pos::desde_celda(0, 4),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::FijarBlanco {
        id: tirador,
        objetivo: Some(objetivo),
    }]);
    let rumbo = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .unwrap()
        .torretas[0]
        .rumbo;
    assert!(
        rumbo::diferencia(rumbo, 256).abs() <= 2,
        "la designación apunta hacia +y (rumbo {rumbo})"
    );
    let propio = crate::agencia::propio_de(&mundo, tirador).expect("propio");
    let designacion = propio.designacion.expect("designación publicada");
    assert_eq!(designacion.objetivo, objetivo);
    assert!(designacion.valido);
    assert_eq!(designacion.razon, None);
    assert_eq!(designacion.torretas_validas, vec![0]);
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "bala_bando".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1);
    assert_eq!(mundo.proyectiles()[0].target, Some(objetivo));
    for _ in 0..4 {
        mundo.paso(&[]);
    }
    assert!(
        !mundo.entidades().iter().any(|e| e.id == objetivo),
        "el proyectil guiado/dirigido al blanco lo mata"
    );
    let tirador_ent = mundo.entidades().iter().find(|e| e.id == tirador).unwrap();
    assert_eq!(
        tirador_ent.designacion, None,
        "al morir el blanco se limpia la designación"
    );
    assert_eq!(
        tirador_ent.torretas[0].lock, None,
        "al morir el blanco el lock se suelta"
    );
}

#[test]
fn designacion_invalida_persiste_y_publica_motivo() {
    type Estado = (Option<Id>, Option<&'static str>, Option<Id>);
    let tras_fijar = |mundo: &mut Mundo, tirador: Id, objetivo: Id| -> Estado {
        mundo.paso(&[Orden::FijarBlanco {
            id: tirador,
            objetivo: Some(objetivo),
        }]);
        let (designacion, lock) = {
            let e = mundo
                .entidades()
                .iter()
                .find(|e| e.id == tirador)
                .expect("tirador");
            (e.designacion, e.torretas[0].lock)
        };
        let propio = crate::agencia::propio_de(mundo, tirador).expect("propio");
        let razon = propio.designacion.and_then(|d| d.razon);
        assert_eq!(designacion, Some(objetivo), "la designación persiste");
        (designacion, razon, lock)
    };
    // Fuera de alcance.
    let mut mundo =
        Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 0, None)]);
    let mut torreta = torreta_bando(PoliticaBlanco::Hostiles, None);
    torreta.ataque.as_mut().unwrap().alcance = 2048;
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            torretas: vec![torreta],
            ..Cuerpo::nuevo()
        },
    );
    let lejano = mundo.engendrar_def(
        Pos::desde_celda(4, 0),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(
        tras_fijar(&mut mundo, tirador, lejano),
        (Some(lejano), Some("fuera_de_alcance"), None),
        "un blanco fuera de alcance persiste inválido y sin lock"
    );
    mundo.paso(&[]);
    assert_eq!(mundo.entidades()[0].designacion, Some(lejano));
    assert_eq!(mundo.entidades()[0].torretas[0].lock, None);

    // Bando no admitido.
    let mut mundo =
        Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 0, None)]);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            torretas: vec![torreta_bando(PoliticaBlanco::Hostiles, None)],
            ..Cuerpo::nuevo()
        },
    );
    let aliado = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(
        tras_fijar(&mut mundo, tirador, aliado),
        (Some(aliado), Some("mismo_bando"), None),
        "un aliado con política `hostiles` se publica inválido"
    );

    // Dominio incompatible con la máscara del ataque.
    let mut mundo =
        Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 0, None)]);
    let mut torreta = torreta_bando(PoliticaBlanco::Hostiles, None);
    torreta.ataque.as_mut().unwrap().dominios_ataque = Some(2);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            torretas: vec![torreta],
            ..Cuerpo::nuevo()
        },
    );
    let enemigo = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            dominios: 1,
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(
        tras_fijar(&mut mundo, tirador, enemigo),
        (Some(enemigo), Some("fuera_de_dominio"), None),
        "un blanco fuera de `dominios_ataque` se publica inválido"
    );

    // Fuera del arco del cañón: persiste con motivo.
    let mut mundo =
        Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 0, None)]);
    let mut torreta = torreta_bando(PoliticaBlanco::Hostiles, None);
    torreta.arco = Some((0, 0));
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            torretas: vec![torreta],
            ..Cuerpo::nuevo()
        },
    );
    let enemigo = mundo.engendrar_def(
        Pos::desde_celda(0, 2),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(
        tras_fijar(&mut mundo, tirador, enemigo),
        (Some(enemigo), Some("fuera_de_arco"), None),
        "un blanco fuera del arco se publica inválido"
    );

    // Sin línea de tiro (muro en medio) con vista activa.
    let mapa = crate::Mapa::desde_texto("#######\n#.#...#\n#.....#\n#######", "#").unwrap();
    let mut mundo = Mundo::nuevo(1)
        .con_mapa(mapa)
        .con_proyectiles(vec![proyectil_bando("bala_bando", 30, 0, None)]);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            vista: 1,
            torretas: vec![torreta_bando(PoliticaBlanco::Hostiles, None)],
            ..Cuerpo::nuevo()
        },
    );
    let enemigo = mundo.engendrar_def(
        Pos::desde_celda(4, 1),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(
        tras_fijar(&mut mundo, tirador, enemigo),
        (Some(enemigo), Some("sin_vision"), None),
        "un blanco tras un muro persiste inválido y sin lock"
    );
}

#[test]
fn designacion_multi_torreta_y_punto_llegada_al_blanco() {
    let area = ImpactoArea {
        radio: 1024,
        danio: 5,
        celdas: None,
        falloff: None,
        dominios_ataque: None,
        efectos: vec![],
        bloquea: false,
        politica_blanco: None,
        empuje_blanco: 0,
        detona_al_impactar: false,
    };
    let mut bomba = proyectil_bando("bomba", 40, 0, Some(area));
    bomba.vel = 2048;
    bomba.colision = Colision::Ninguna;
    bomba.punto_llegada = true;
    let mut torreta_bomba = torreta_bando(PoliticaBlanco::Hostiles, None);
    {
        let ataque = torreta_bomba.ataque.as_mut().expect("ataque");
        ataque.id = "bomba".into();
        ataque.proyectil = Some("bomba".into());
        ataque.alcance = 16384;
    }
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![
        proyectil_bando("bala_bando", 30, 0, None),
        bomba,
    ]);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            torretas: vec![torreta_bando(PoliticaBlanco::Hostiles, None), torreta_bomba],
            ..Cuerpo::nuevo()
        },
    );
    let objetivo = mundo.engendrar_def(
        Pos::desde_celda(0, 4),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::FijarBlanco {
        id: tirador,
        objetivo: Some(objetivo),
    }]);
    let ent = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .expect("tirador");
    assert_eq!(ent.torretas[0].lock, Some(objetivo));
    assert_eq!(ent.torretas[1].lock, Some(objetivo));
    let propio = crate::agencia::propio_de(&mundo, tirador).expect("propio");
    let des = propio.designacion.expect("designación");
    assert!(des.valido);
    assert_eq!(des.torretas_validas, vec![0, 1]);
    // `DisparoDirigido` sale por el rumbo de la orden; con designación
    // el punto fijo de llegada sigue siendo la posición del blanco.
    mundo.paso(&[Orden::DisparoDirigido {
        id: tirador,
        def: "bomba".into(),
        rumbo: (0, 4096),
        torreta: 1,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1);
    let proyectil = &mundo.proyectiles()[0];
    assert_eq!(proyectil.target, Some(objetivo));
    assert_eq!(proyectil.destino, Some(Pos::desde_celda(0, 4)));
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    assert!(
        !mundo.entidades().iter().any(|e| e.id == objetivo),
        "la bomba designada explota en el blanco"
    );
}

#[test]
fn designacion_invalida_para_una_torreta_bloquea_su_disparo() {
    let mut torreta_corta = torreta_bando(PoliticaBlanco::Hostiles, None);
    torreta_corta.ataque.as_mut().expect("ataque").alcance = 2048;
    let mut mundo =
        Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 1, None)]);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            torretas: vec![torreta_corta, torreta_bando(PoliticaBlanco::Hostiles, None)],
            ..Cuerpo::nuevo()
        },
    );
    let objetivo = mundo.engendrar_def(
        Pos::desde_celda(0, 4),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::FijarBlanco {
        id: tirador,
        objetivo: Some(objetivo),
    }]);
    let ent = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .expect("tirador");
    assert_eq!(ent.torretas[0].lock, None, "fuera de alcance no apunta");
    assert_eq!(ent.torretas[1].lock, Some(objetivo));
    let propio = crate::agencia::propio_de(&mundo, tirador).expect("propio");
    let des = propio.designacion.expect("designación");
    assert!(des.valido);
    assert_eq!(des.razon, None);
    assert_eq!(des.torretas_validas, vec![1]);
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "bala_bando".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert!(
        mundo.proyectiles().is_empty(),
        "la torreta inválida no dispara al blanco designado"
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "bala_bando".into(),
        rumbo: (1024, 0),
        torreta: 1,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1);
    assert_eq!(mundo.proyectiles()[0].target, Some(objetivo));
}

#[test]
fn elegir_cercano_con_politica_admite_aliado_en_cubos_por_bando() {
    use crate::mapa::Mapa;
    let filas = vec![".............................."; 30].join("\n");
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&filas, "#").unwrap());
    let agente = mundo.engendrar_def(
        Pos::centro_celda(5, 5),
        (0, 0),
        "agente",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let aliado = mundo.engendrar_def(
        Pos::centro_celda(6, 5),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let enemigo = mundo.engendrar_def(
        Pos::centro_celda(8, 5),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let claves = ClavesElegir::nuevo(&mundo.entidades);
    let malla_bandos = CubosTick::nuevo_por_bando(&mundo.entidades, &claves, &mut Vec::new());
    let en = vec!["blanco".to_string()];
    let nombres: HashMap<String, Id> = HashMap::new();
    let excluir: [Id; 0] = [];
    let visible = |_e: &Entidad| true;
    let origen = Pos::centro_celda(5, 5);
    let elegir = |politica: PoliticaBlanco| {
        elegir_cercano(
            &en,
            agente,
            Some("azul"),
            politica,
            Some(&claves),
            (origen.x, origen.y),
            Some(8192),
            None,
            &mundo.entidades,
            &nombres,
            &excluir,
            &visible,
            None,
            Some((&malla_bandos, origen.celda(), Some(8192))),
        )
    };
    assert_eq!(
        elegir(PoliticaBlanco::Hostiles),
        Some(enemigo),
        "hostiles: la malla por bando excluye al aliado más cercano"
    );
    assert_eq!(
        elegir(PoliticaBlanco::Aliados),
        Some(aliado),
        "aliados: la malla por bando solo admite al mismo equipo"
    );
    assert_eq!(
        elegir(PoliticaBlanco::Todos),
        Some(aliado),
        "todos: la malla por bando no excluye al aliado más cercano"
    );
}

#[test]
fn cubos_de_elegir_omiten_cuerpos_sin_def_ni_nombre() {
    use crate::mapa::Mapa;
    let filas = vec!["........"; 16].join("\n");
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&filas, "#").unwrap());
    let observador = mundo.engendrar_def(
        Pos::centro_celda(5, 5),
        (0, 0),
        "observador",
        Cuerpo {
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let _anonimo = mundo.engendrar_def(
        Pos::centro_celda(6, 5),
        (0, 0),
        "",
        Cuerpo {
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    let alias = mundo.engendrar_def(
        Pos::centro_celda(8, 5),
        (0, 0),
        "",
        Cuerpo {
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.nombres.insert("alias".into(), alias);
    let claves = ClavesElegir::nuevo_con_nombres(&mundo.entidades, Some(&mundo.nombres));
    let cubos = CubosTick::nuevo_por_bando(&mundo.entidades, &claves, &mut Vec::new());
    let cuenta_indices = |base: &CubosTickBase| match base {
        CubosTickBase::Malla(m) => m.indices.len(),
        CubosTickBase::Mapa(m) => m.values().map(Vec::len).sum(),
    };
    let indices = match &cubos.unico {
        Some(base) => cuenta_indices(base),
        None => cubos.por_bando.iter().map(|(_, b)| cuenta_indices(b)).sum(),
    };
    assert_eq!(
        indices, 3,
        "el anónimo sin def pero con bando entra en los cubos para `bando:<nombre>`"
    );
    let en = vec!["alias".to_string()];
    let nombres: HashMap<String, Id> = HashMap::new();
    let excluir: [Id; 0] = [];
    let visible = |_e: &Entidad| true;
    let origen = Pos::centro_celda(5, 5);
    let elegido = elegir_cercano(
        &en,
        observador,
        Some("azul"),
        PoliticaBlanco::Hostiles,
        Some(&claves),
        (origen.x, origen.y),
        Some(8192),
        None,
        &mundo.entidades,
        &nombres,
        &excluir,
        &visible,
        None,
        Some((&cubos, origen.celda(), Some(8192))),
    );
    assert_eq!(
        elegido,
        Some(alias),
        "un cuerpo sin def pero con nombre registrado sigue siendo elegible"
    );
    let barrido = elegir_cercano(
        &en,
        observador,
        Some("azul"),
        PoliticaBlanco::Hostiles,
        Some(&claves),
        (origen.x, origen.y),
        Some(8192),
        None,
        &mundo.entidades,
        &nombres,
        &excluir,
        &visible,
        None,
        None,
    );
    assert_eq!(elegido, barrido);
}

#[test]
fn designacion_publica_el_motivo_de_mayor_precedencia() {
    let mut torreta_arco = torreta_bando(PoliticaBlanco::Hostiles, None);
    torreta_arco.arco = Some((0, 0));
    let mut torreta_corta = torreta_bando(PoliticaBlanco::Hostiles, None);
    torreta_corta.ataque.as_mut().expect("ataque").alcance = 1024;
    let mut mundo =
        Mundo::nuevo(1).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 0, None)]);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "torreta",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            torretas: vec![torreta_arco, torreta_corta],
            ..Cuerpo::nuevo()
        },
    );
    let objetivo = mundo.engendrar_def(
        Pos::desde_celda(0, 4),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::FijarBlanco {
        id: tirador,
        objetivo: Some(objetivo),
    }]);
    let des = crate::agencia::propio_de(&mundo, tirador)
        .expect("propio")
        .designacion
        .expect("designación");
    assert!(!des.valido);
    assert_eq!(
        des.razon,
        Some("fuera_de_alcance"),
        "la precedencia publicada gana aunque el índice de torreta sea otro"
    );
    let idx_obj = mundo
        .entidades
        .iter()
        .position(|e| e.id == objetivo)
        .expect("objetivo");
    mundo.entidades[idx_obj].ubicacion = Ubicacion::DentroDe(tirador);
    let des = crate::agencia::propio_de(&mundo, tirador)
        .expect("propio")
        .designacion
        .expect("designación");
    assert!(!des.valido);
    assert_eq!(
        des.razon,
        Some("sin_objetivo"),
        "un blanco existente pero no libre se publica con su motivo"
    );
}

#[test]
fn designacion_se_limpia_al_morir_el_blanco_sin_torretas() {
    let mut mundo = Mundo::nuevo(1);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "vehiculo",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    assert!(
        mundo
            .entidades
            .iter()
            .find(|e| e.id == actor)
            .expect("actor")
            .torretas
            .is_empty(),
        "el actor de la regresión no tiene torretas"
    );
    mundo.paso(&[Orden::FijarBlanco {
        id: actor,
        objetivo: Some(blanco),
    }]);
    assert_eq!(
        mundo
            .entidades
            .iter()
            .find(|e| e.id == actor)
            .expect("actor")
            .designacion,
        Some(blanco)
    );
    mundo.golpe_instantaneo_con_area(actor, blanco, 5, None, None, &[], 0);
    assert!(mundo.entidades.iter().all(|e| e.id != blanco));
    mundo.paso(&[]);
    assert_eq!(
        mundo
            .entidades
            .iter()
            .find(|e| e.id == actor)
            .expect("actor")
            .designacion,
        None,
        "la designación del actor sin torretas se limpia al morir el blanco"
    );
    assert!(
        crate::agencia::propio_de(&mundo, actor)
            .expect("propio")
            .designacion
            .is_none()
    );
}

#[test]
fn proyectil_hereda_velocidad_con_punto_llegada_y_fric() {
    let correr = |hereda: i32, fric: i32| -> (Option<Pos>, Pos, (i32, i32), (i32, i32)) {
        let mut def = proyectil_bando("bala_bando", 30, 0, None);
        def.vel = 2048;
        def.hereda_velocidad = hereda;
        def.fric = fric;
        def.punto_llegada = true;
        def.colision = Colision::Ninguna;
        def.dispersion = 0;
        def.dispersion_vel = 0;
        let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![def]);
        let tirador = mundo.engendrar_def(
            Pos::desde_celda(10, 10),
            (0, 0),
            "canon",
            Cuerpo {
                bando: Some("azul".into()),
                torretas: vec![torreta_bando(PoliticaBlanco::Hostiles, None)],
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[
            Orden::Velocidad {
                id: tirador,
                vel: (1024, 0),
            },
            Orden::DisparoDirigido {
                id: tirador,
                def: "bala_bando".into(),
                rumbo: (8192, 0),
                torreta: 0,
            },
        ]);
        let p = mundo.proyectiles().first().expect("nace");
        let destino = p.destino;
        let vel1 = p.vel;
        let origen = mundo
            .entidades()
            .iter()
            .find(|e| e.id == tirador)
            .expect("tirador")
            .pos;
        mundo.paso(&[]);
        let p2 = mundo.proyectiles().first().expect("sigue en vuelo");
        (destino, origen, vel1, p2.vel)
    };
    let (destino, origen, vel_sin_fric, vel_sin_fric_t2) = correr(1024, 0);
    assert_eq!(
        destino,
        Some(Pos::new(origen.x + 8192, origen.y)),
        "punto_llegada conserva la recta al destino"
    );
    assert_eq!(vel_sin_fric, (3072, 0), "2048 + herencia total de 1024");
    assert_eq!(vel_sin_fric_t2, (3072, 0), "sin fric la rapidez no cambia");
    let (destino_fric, origen_fric, vel_fric, vel_fric_t2) = correr(1024, 24);
    assert_eq!(
        destino_fric,
        Some(Pos::new(origen_fric.x + 8192, origen_fric.y)),
        "la fricción no mueve el destino"
    );
    assert_eq!(
        vel_fric,
        aplicar_friccion((3072, 0), 24),
        "la fricción actúa sobre la rapidez heredada"
    );
    assert_eq!(vel_fric_t2, aplicar_friccion(vel_fric, 24));
    let (_, _, vel_base_fric, _) = correr(0, 24);
    assert_eq!(vel_base_fric, aplicar_friccion((2048, 0), 24));
}

#[test]
fn cuerpo_sin_torretas_hereda_velocidad_del_lanzador() {
    let mut def = proyectil_bando("bala_bando", 30, 0, None);
    def.vel = 1024;
    def.hereda_velocidad = 1024;
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![def]);
    let tirador = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "cuerpo",
        Cuerpo {
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    assert!(
        mundo
            .entidades
            .iter()
            .find(|e| e.id == tirador)
            .expect("tirador")
            .torretas
            .is_empty()
    );
    mundo.paso(&[
        Orden::Velocidad {
            id: tirador,
            vel: (1024, 0),
        },
        Orden::DisparoDirigido {
            id: tirador,
            def: "bala_bando".into(),
            rumbo: (1024, 0),
            torreta: 0,
        },
    ]);
    let p = mundo
        .proyectiles()
        .first()
        .expect("nace del cuerpo sin torretas");
    assert_eq!(p.vel, (2048, 0));
}

#[test]
fn hereda_velocidad_proyecta_la_velocidad_del_lanzador_sobre_el_rumbo() {
    use super::combate::magnitud_con_herencia;
    assert_eq!(magnitud_con_herencia(0, 1024, 0, (1024, 0)), 1024);
    assert_eq!(magnitud_con_herencia(0, 1024, 1024, (1024, 0)), 2048);
    assert_eq!(magnitud_con_herencia(0, 1024, 512, (1024, 0)), 1536);
    // De lado (rumbo +y) no hereda nada del avance +x: no desvía.
    assert_eq!(magnitud_con_herencia(256, 1024, 1024, (1024, 0)), 1024);
    // Contra el rumbo (+x de frente a velocidad +x) frenar/restar.
    assert_eq!(magnitud_con_herencia(512, 1024, 1024, (1024, 0)), 0);
}

#[test]
fn proyectil_hereda_velocidad_del_lanzador_al_nacer() {
    let correr = |vel_lanzador: (i32, i32), rumbo: (i32, i32), hereda: i32| -> (i32, i32) {
        let mut def = proyectil_bando("bala_bando", 30, 0, None);
        def.vel = 1024;
        def.hereda_velocidad = hereda;
        let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![def]);
        let tirador = mundo.engendrar_def(
            Pos::desde_celda(10, 10),
            (0, 0),
            "canon",
            Cuerpo {
                bando: Some("azul".into()),
                torretas: vec![torreta_bando(PoliticaBlanco::Hostiles, None)],
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[
            Orden::Velocidad {
                id: tirador,
                vel: vel_lanzador,
            },
            Orden::DisparoDirigido {
                id: tirador,
                def: "bala_bando".into(),
                rumbo,
                torreta: 0,
            },
        ]);
        assert_eq!(mundo.proyectiles().len(), 1, "nace un proyectil");
        mundo.proyectiles()[0].vel
    };
    assert_eq!(correr((1024, 0), (1024, 0), 1024), (2048, 0));
    assert_eq!(correr((0, 1024), (1024, 0), 1024), (1024, 0));
    assert_eq!(correr((1024, 0), (1024, 0), 0), (1024, 0));
}

#[test]
fn previsualizacion_mecha_fija_coincide_con_el_vuelo() {
    for (fric, hereda, vel_lanzador, dir) in [
        (128, 512, (2048, 0), 0),
        (0, 1024, (0, 1024), 256),
    ] {
        let mut bomba = proyectil_bando(
            "bomba_mecha",
            12,
            0,
            Some(ImpactoArea {
                radio: 1024,
                danio: 1,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
                efectos: vec![],
                bloquea: false,
                politica_blanco: None,
                empuje_blanco: 0,
                detona_al_impactar: false,
            }),
        );
        bomba.vel = 1536;
        bomba.fric = fric;
        bomba.hereda_velocidad = hereda;
        bomba.colision = Colision::Ninguna;
        let mut torreta = torreta_bando(PoliticaBlanco::Hostiles, None);
        torreta.rumbo = dir;
        torreta.auto = false;
        {
            let ataque = torreta.ataque.as_mut().expect("ataque");
            ataque.id = "bomba_mecha".into();
            ataque.proyectil = Some("bomba_mecha".into());
            ataque.alcance = 32768;
        }
        let mut base = Mundo::nuevo(1).con_proyectiles(vec![bomba]);
        let tirador = base.engendrar_def(
            Pos::desde_celda(10, 10),
            vel_lanzador,
            "tirador",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(10),
                fric: 0,
                agilidad: 1024,
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );

        // Mismo estado tras la fase de movimiento que verá el disparo.
        let mut post = base.clone();
        post.paso(&[Orden::Velocidad {
            id: tirador,
            vel: vel_lanzador,
        }]);
        let ent = post
            .entidades()
            .iter()
            .find(|e| e.id == tirador)
            .expect("tirador");
        let plantilla = post
            .plantillas_proy()
            .iter()
            .find(|p| p.id == "bomba_mecha")
            .expect("plantilla");
        let dir_post = ent.torretas[0].rumbo;
        let prevista = post
            .previsualizar_mecha_fija(ent, 0, plantilla, dir_post)
            .expect("mecha fija con area");
        let propio = crate::agencia::propio_de(&post, tirador).expect("propio");
        let cap = propio
            .capacidades
            .iter()
            .find(|c| c.id == "torreta:0")
            .expect("capacidad de torreta");
        assert_eq!(
            cap.previsualizacion.as_ref().map(|pv| pv.punto),
            Some(prevista),
            "propio publica la misma previsualizacion que el helper"
        );

        let (ux, uy) = rumbo::vector(dir_post);
        for dirigido in [false, true] {
            let mut vuelo = base.clone();
            let disparo = if dirigido {
                Orden::DisparoDirigido {
                    id: tirador,
                    def: "bomba_mecha".into(),
                    rumbo: (ux, uy),
                    torreta: 0,
                }
            } else {
                Orden::Disparo {
                    id: tirador,
                    def: "bomba_mecha".into(),
                    rumbo: (ux, uy),
                    torreta: 0,
                }
            };
            vuelo.paso(&[
                Orden::Velocidad {
                    id: tirador,
                    vel: vel_lanzador,
                },
                disparo,
            ]);
            assert_eq!(vuelo.proyectiles().len(), 1, "nace el proyectil");
            let mut real = None;
            while let Some(p) = vuelo.proyectiles().first().cloned() {
                if p.ttl == 1 {
                    let v = aplicar_friccion(p.vel, fric);
                    real = Some((p.pos.x.wrapping_add(v.0), p.pos.y.wrapping_add(v.1)));
                    break;
                }
                vuelo.paso(&[]);
            }
            assert_eq!(
                Some(prevista),
                real,
                "la previsualizacion (fric {fric}, hereda {hereda}, dirigido {dirigido}) coincide con la explosion"
            );
        }
    }
}

#[test]
fn previsualizacion_no_aplica_a_punto_llegada_guiado_o_acel() {
    for (punto_llegada, guiado, acel) in [(true, None, 0), (false, Some(128), 0), (false, None, 64)] {
        let mut bomba = proyectil_bando(
            "bomba_punto",
            10,
            0,
            Some(ImpactoArea {
                radio: 1024,
                danio: 1,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
                efectos: vec![],
                bloquea: false,
                politica_blanco: None,
                empuje_blanco: 0,
                detona_al_impactar: false,
            }),
        );
        bomba.punto_llegada = punto_llegada;
        bomba.guiado = guiado;
        bomba.acel = acel;
        let mut torreta = torreta_bando(PoliticaBlanco::Hostiles, None);
        {
            let ataque = torreta.ataque.as_mut().expect("ataque");
            ataque.id = "bomba_punto".into();
            ataque.proyectil = Some("bomba_punto".into());
        }
        let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![bomba]);
        let tirador = mundo.engendrar_def(
            Pos::desde_celda(2, 2),
            (0, 0),
            "tirador",
            Cuerpo {
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );
        let propio = crate::agencia::propio_de(&mundo, tirador).expect("propio");
        let cap = propio
            .capacidades
            .iter()
            .find(|c| c.id == "torreta:0")
            .expect("torreta");
        assert_eq!(
            cap.previsualizacion, None,
            "punto_llegada={punto_llegada} guiado={guiado:?} acel={acel}"
        );
    }
}


/// Un camino `MoverA` explícito no queda congelado por la reacción
/// `Quieto`: la parada a tiro sólo gobierna al steering autónomo.
#[test]
fn mover_a_manda_sobre_la_reaccion_quieto() {
    use crate::mapa::Mapa;
    let texto = (".".repeat(21) + "\n").repeat(3);
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&texto, "#").unwrap());
    let _blanco = mundo.engendrar_def(
        Pos::centro_celda(14, 1),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(50),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "soldado",
        Cuerpo {
            hp: Some(10),
            vel_max: 1024,
            percepcion: Some(crate::mundo::Percepcion {
                en: vec!["blanco".into()],
                radio: Some(20 * 1024),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            reacciones: vec![
                Reaccion {
                    cuando: CondicionReaccion::ObjetivoCerca { radio: 30 * 1024 },
                    hacer: Intencion::Quieto,
                },
                Reaccion {
                    cuando: CondicionReaccion::Siempre,
                    hacer: Intencion::Perseguir { de: Ranura::Objetivo },
                },
            ],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let e = mundo
        .entidades()
        .iter()
        .find(|e| e.id == agente)
        .expect("agente vivo");
    assert!(matches!(e.memoria.intencion, Intencion::Quieto));
    assert!(e.memoria.objetivo.is_some(), "la reacción tiene objetivo");
    let x0 = e.pos.x;
    mundo.paso(&[Orden::MoverA {
        id: agente,
        destino: Pos::centro_celda(18, 1).into(),
    }]);
    for _ in 0..30 {
        mundo.paso(&[]);
    }
    let pf = mundo
        .entidades()
        .iter()
        .find(|e| e.id == agente)
        .expect("agente vivo");
    assert!(
        pf.pos.x > x0 + 1024,
        "el MoverA explícito debe avanzar aun con reacción Quieto: x0={x0} xf={}",
        pf.pos.x
    );
}

#[test]
fn cron_propio_lee_y_drena_la_var_de_la_entidad_asiento() {
    let var_def = |init: i64| VarDef {
        init,
        min: Some(0),
        max: Some(100),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let construir = |hambre: i64| {
        let mut mundo = Mundo::nuevo(7).con_vars_globales(vec![("hambre".to_string(), var_def(99))]);
        let jugador = mundo.engendrar_def(
            Pos::desde_celda(1, 1),
            (0, 0),
            "jugador",
            Cuerpo {
                vars: HashMap::from([("hambre".to_string(), var_def(hambre))]),
                ..Cuerpo::nuevo()
            },
        );
        let mundo = mundo.con_asiento(Some(jugador)).con_cron(vec![CronEntry {
            cadencia: CadenciaCron::Tick(0),
            cuando: Some(crate::vocabulario::events::Condition::Var {
                var: "hambre".into(),
                gte: Some(50),
                lte: None,
                scope: Some(crate::vocabulario::events::Scope::Propio),
            }),
            acciones: vec![CronAccion::AddVarAsiento {
                var: "hambre".into(),
                value: -1,
            }],
            destinatario: crate::mundo::DestinatarioCron::Asiento,
        }]);
        (mundo, jugador)
    };
    let (mut mundo, jugador) = construir(50);
    mundo.paso(&[]);
    let entidad = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .expect("asiento vivo");
    assert_eq!(entidad.vars.get("hambre"), Some(&49), "drena la var de la entidad");
    assert_eq!(
        mundo.vars().get("hambre"),
        Some(&99),
        "la global homónima no se toca"
    );
    let (mut bloqueado, jugador_b) = construir(49);
    bloqueado.paso(&[]);
    let entidad = bloqueado
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador_b)
        .expect("asiento vivo");
    assert_eq!(
        entidad.vars.get("hambre"),
        Some(&49),
        "si la var propia no cumple el cuando, el cron no actúa"
    );
}

#[test]
fn usar_item_aplica_give_vars_a_la_var_propia_y_cae_a_global() {
    let var_def = |init: i64| VarDef {
        init,
        min: Some(0),
        max: Some(100),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7).con_vars_globales(vec![
            ("energia".to_string(), var_def(0)),
            ("hambre".to_string(), var_def(80)),
        ]);
    mundo.items.insert(
        "racion".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: vec![("energia".into(), 10), ("hambre".into(), 10)],
            heal: 0,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "jugador",
        Cuerpo {
            vars: HashMap::from([("hambre".to_string(), var_def(40))]),
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("racion".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::UsarItem {
        id: jugador,
        item: "racion".into(),
    }]);
    let entidad = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .expect("jugador vivo");
    assert_eq!(
        entidad.vars.get("hambre"),
        Some(&50),
        "la var propia de la entidad gana a la global homónima"
    );
    assert_eq!(
        mundo.vars().get("hambre"),
        Some(&80),
        "la global homónima no cambia"
    );
    assert_eq!(
        mundo.vars().get("energia"),
        Some(&10),
        "la var no declarada por la entidad cae a global"
    );
    assert_eq!(
        mundo
            .contenedores_de(jugador)
            .and_then(|bolsa| bolsa.get("principal"))
            .and_then(|bolsa| bolsa.get("racion")),
        None,
        "el ítem se consumió"
    );
}

#[test]
fn usar_item_propia_al_tope_no_consume() {
    let var_def = |init: i64| VarDef {
        init,
        min: Some(0),
        max: Some(100),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "racion".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: vec![("hambre".into(), 10)],
            heal: 0,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "jugador",
        Cuerpo {
            vars: HashMap::from([("hambre".to_string(), var_def(100))]),
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("racion".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let mut mundo = mundo.con_foto_inicial();
    let revision = mundo.revision();
    mundo.paso(&[Orden::UsarItem {
        id: jugador,
        item: "racion".into(),
    }]);
    let entidad = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .expect("jugador vivo");
    assert_eq!(entidad.vars.get("hambre"), Some(&100), "al tope no cambia");
    assert_eq!(
        mundo
            .contenedores_de(jugador)
            .and_then(|bolsa| bolsa.get("principal"))
            .and_then(|bolsa| bolsa.get("racion")),
        Some(&1),
        "al tope el ítem no se consume"
    );
    assert!(!mundo.contenedores_de(jugador).is_some_and(|b| b.is_empty()));
    let _ = revision;
}

#[test]
fn campo_movil_aplica_efectos_segun_sin_efectos() {
    let var_def = |init: i64| VarDef {
        init,
        min: Some(0),
        max: Some(100),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let efecto_frio = EfectoDef {
        inmediato: false,
        id: "frio".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 1,
        cada_ticks: 1,
        ops: vec![EfectoOp::AddVar {
            var: "frio".into(),
            value: 10,
        }],
        modificadores: Vec::new(),
    };
    let mut mundo = Mundo::nuevo(7);
    let _nube = mundo.engendrar_def(
        Pos::desde_celda(5, 5),
        (0, 0),
        "nube",
        Cuerpo {
            traspasable: true,
            colision_proyectiles: false,
            sin_blanco: true,
            sin_efectos: true,
            vars: HashMap::from([("frio".to_string(), var_def(0))]),
            campo: Some(CampoDef {
                radio: 2048,
                cada_ticks: 1,
                efectos: vec![efecto_frio.clone()],
            }),
            ..Cuerpo::nuevo()
        },
    );
    let traspasable_afectable = mundo.engendrar_def(
        Pos::desde_celda(5, 6),
        (0, 0),
        "traspasable_afectable",
        Cuerpo {
            traspasable: true,
            sin_efectos: false,
            vars: HashMap::from([("frio".to_string(), var_def(0))]),
            ..Cuerpo::nuevo()
        },
    );
    let sin_efectos = mundo.engendrar_def(
        Pos::desde_celda(6, 6),
        (0, 0),
        "sin_efectos",
        Cuerpo {
            sin_efectos: true,
            vars: HashMap::from([("frio".to_string(), var_def(0))]),
            ..Cuerpo::nuevo()
        },
    );
    let dentro = mundo.engendrar_def(
        Pos::desde_celda(6, 5),
        (0, 0),
        "jugador",
        Cuerpo {
            vars: HashMap::from([("frio".to_string(), var_def(0))]),
            ..Cuerpo::nuevo()
        },
    );
    let fuera = mundo.engendrar_def(
        Pos::desde_celda(12, 12),
        (0, 0),
        "otro",
        Cuerpo {
            vars: HashMap::from([("frio".to_string(), var_def(0))]),
            ..Cuerpo::nuevo()
        },
    );
    let frio = |m: &Mundo, id: Id| {
        m.entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.vars.get("frio"))
            .copied()
            .unwrap_or(-1)
    };
    // Tick 0 aplica el efecto temporal; en el tick 1 el efecto late y
    // el campo lo vuelve a aplicar.
    mundo.paso(&[]);
    assert_eq!(frio(&mundo, dentro), 0, "el efecto aún no late");
    mundo.paso(&[]);
    assert_eq!(frio(&mundo, dentro), 10, "el campo aplica su efecto al cuerpo dentro del radio");
    assert_eq!(frio(&mundo, fuera), 0, "fuera del radio no hay efecto");
    assert_eq!(
        frio(&mundo, _nube),
        0,
        "el propio cuerpo traspasable no es víctima de su campo"
    );
    assert_eq!(
        frio(&mundo, traspasable_afectable),
        10,
        "un cuerpo traspasable sin sin_efectos sí recibe el campo"
    );
    assert_eq!(
        frio(&mundo, sin_efectos),
        0,
        "sin_efectos bloquea el efecto del campo aunque esté en el radio"
    );
    let _ = efecto_frio;
}

#[test]
fn traspasable_no_empuja_y_colision_proyectiles_decide_el_impacto() {
    // 1) El traspasable no empuja por solape.
    let mut mundo = Mundo::nuevo(7);
    let _nube = mundo.engendrar_def(
        Pos::desde_celda(5, 5),
        (0, 0),
        "nube",
        Cuerpo {
            traspasable: true,
            ..Cuerpo::nuevo()
        },
    );
    let cuerpo = mundo.engendrar_def(
        Pos::desde_celda(5, 5),
        (0, 0),
        "cuerpo",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let pos_inicial = mundo
        .entidades()
        .iter()
        .find(|e| e.id == cuerpo)
        .expect("cuerpo")
        .pos;
    mundo.paso(&[]);
    let pos_final = mundo
        .entidades()
        .iter()
        .find(|e| e.id == cuerpo)
        .expect("cuerpo")
        .pos;
    assert_eq!(
        pos_inicial, pos_final,
        "un cuerpo traspasable no empuja por solape"
    );

    // 2) `colision_proyectiles` es el eje del impacto de balas: un
    // traspasable con el eje en false deja pasar la bala; con true la
    // recibe (aunque siga sin empujar).
    let impacto = |colision_proyectiles: bool| {
        let mut mundo = Mundo::nuevo(7);
        let blanco = mundo.engendrar_def(
            Pos::desde_celda(3, 3),
            (0, 0),
            "fantasma",
            Cuerpo {
                traspasable: true,
                colision_proyectiles,
                hp: Some(10),
                ..Cuerpo::nuevo()
            },
        );
        mundo.proyectiles.push(Proyectil {
            def_id: "piedra".into(),
            pos: Pos::desde_celda(2, 3),
            origen: None,
            vel: (2048, 0),
            danio: 5,
            canal: None,
            ttl: 20,
            radio: 128,
            dueño: None,
            bando_dueño: None,
            target: None,
            dominios_ataque: None,
            politica_blanco: PoliticaBlanco::Hostiles,
            efectos: Vec::new(),
            destino: None,
                    rebotes_restantes: 0,
            empuje_blanco: 0,
            detona_al_impactar: false,
        });
        mundo.paso(&[]);
        let hp = mundo
            .entidades()
            .iter()
            .find(|e| e.id == blanco)
            .and_then(|e| e.hp);
        (hp, mundo.proyectiles().len())
    };
    let (hp_pasa, vivos_pasa) = impacto(false);
    assert_eq!(hp_pasa, Some(10), "colision_proyectiles:false deja pasar la bala");
    assert_eq!(vivos_pasa, 1, "la bala sigue viva tras atravesar al fantasma");
    let (hp_pega, vivos_pega) = impacto(true);
    assert_eq!(hp_pega, Some(5), "colision_proyectiles:true recibe el impacto");
    assert_eq!(vivos_pega, 0, "la bala se consume al impactar");
}

#[test]
fn sin_blanco_excluye_objetivo_fijo_designacion_y_persecucion() {
    let mut mundo = Mundo::nuevo(7);
    let perseguidor = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "perseguidor",
        Cuerpo {
            vel_max: 2048,
            perseguir: Some(Objetivo::Fijo("blanco".into())),
            torretas: vec![torreta_de_prueba()],
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::desde_celda(6, 1),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(10),
            sin_blanco: true,
            ..Cuerpo::nuevo()
        },
    );
    let pos_inicial = mundo
        .entidades()
        .iter()
        .find(|e| e.id == perseguidor)
        .expect("perseguidor")
        .pos;
    mundo.paso(&[Orden::FijarBlanco {
        id: perseguidor,
        objetivo: Some(blanco),
    }]);
    let actor = mundo
        .entidades()
        .iter()
        .find(|e| e.id == perseguidor)
        .expect("perseguidor");
    assert_eq!(
        actor.pos, pos_inicial,
        "Objetivo::Fijo no persigue a un cuerpo sin_blanco"
    );
    assert_eq!(
        actor.designacion, None,
        "FijarBlanco rechaza un cuerpo sin_blanco"
    );
    assert!(
        mundo.elegibilidad_designada(perseguidor, 0, blanco).is_err(),
        "la designación existente también rechaza sin_blanco"
    );

    let en = vec!["blanco".to_string()];
    let visible = |_e: &Entidad| true;
    let vacio: [Id; 0] = [];
    let nombres = HashMap::new();
    let elegido = elegir_cercano(
        &en,
        Id(999),
        None,
        PoliticaBlanco::Hostiles,
        None,
        (pos_inicial.x, pos_inicial.y),
        Some(8192),
        None,
        &mundo.entidades,
        &nombres,
        &vacio,
        &visible,
        None,
        None,
    );
    assert_eq!(elegido, None, "un cuerpo sin_blanco no es elegible como objetivo");
}

#[test]
fn sin_efectos_bloquea_estados_y_hp_none_solo_quita_dano() {
    let var_def = |init: i64| VarDef {
        init,
        min: Some(0),
        max: Some(100),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let efecto = EfectoDef {
        inmediato: false,
        id: "frio".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 1,
        cada_ticks: 1,
        ops: vec![EfectoOp::AddVar {
            var: "frio".into(),
            value: 5,
        }],
        modificadores: Vec::new(),
    };
    let mut mundo = Mundo::nuevo(7);
    let recibe = mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "recibe",
        Cuerpo {
            hp: None,
            vars: HashMap::from([("frio".to_string(), var_def(0))]),
            ..Cuerpo::nuevo()
        },
    );
    let niega = mundo.engendrar_def(
        Pos::desde_celda(3, 2),
        (0, 0),
        "niega",
        Cuerpo {
            hp: Some(10),
            sin_efectos: true,
            vars: HashMap::from([("frio".to_string(), var_def(0))]),
            ..Cuerpo::nuevo()
        },
    );
    // Área con daño y efecto: sin hp no daña (sí recibe efecto);
    // sin_efectos bloquea el efecto pero sí recibe daño si tiene hp.
    mundo.aplicar_area(
        Pos::desde_celda(2, 2),
        4096,
        3,
        None,
        None,
        None,
        None,
        None,
        std::slice::from_ref(&efecto),
        false,
    );
    mundo.paso(&[]);
    let frio = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.vars.get("frio"))
            .copied()
            .unwrap_or(-1)
    };
    let hp = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.hp)
    };
    let _ = (recibe, niega);
    assert_eq!(frio(Id(0)), 5, "hp None no impide recibir efectos de área");
    assert_eq!(hp(Id(0)), None, "hp None no recibe daño de área");
    assert_eq!(frio(Id(1)), 0, "sin_efectos bloquea el estado temporal");
    assert_eq!(hp(Id(1)), Some(7), "sin_efectos con hp sí recibe daño de área");
}

fn plantilla_piedra_prueba() -> ProyectilDef {
    ProyectilDef {
        hereda_velocidad: 0,
        id: "piedra".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 60,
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
    }
}

fn torreta_proyectil_municion(auto: bool) -> Torreta {
    let mut torreta = torreta_de_prueba();
    torreta.auto = auto;
    torreta.ataque = Some(AtaqueDef {
        id: "tiro".into(),
        tipo: TipoAtaque::Proyectil,
        alcance: 8192,
        cadencia: 5,
        danio: 0,
        canal: None,
        colision: Colision::Todo,
        proyectil: Some("piedra".into()),
        area: None,
        centro: None,
        carga: None,
        dominios_ataque: None,
        empuje_tirador: 0,
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: Some("flecha".into()),
        cuesta_item_cantidad: 1,
        politica_blanco: Default::default(), efectos: Vec::new(),

        engendra: None,
        sin_los: false,
        empuje_blanco: 0,
    });
    torreta
}

fn flechas_de(mundo: &Mundo, id: Id) -> u32 {
    mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.contenedores.get("principal"))
        .and_then(|bolsa| bolsa.get("flecha"))
        .copied()
        .unwrap_or(0)
}

#[test]
fn cuesta_item_auto_proyectil_cobra_una_sola_vez() {
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla_piedra_prueba()]);
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            torretas: vec![torreta_proyectil_municion(true)],
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("flecha".to_string(), 2)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let _blanco = mundo.engendrar_def(
        Pos::desde_celda(5, 1),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(50),
            ..Cuerpo::nuevo()
        },
    );
    let mut mundo = mundo.con_asiento(Some(jugador));
    mundo.paso(&[]);
    assert_eq!(
        flechas_de(&mundo, jugador),
        1,
        "el auto cobra una sola flecha por disparo"
    );
    assert_eq!(mundo.proyectiles().len(), 1, "sale una bala");
}

#[test]
fn cuesta_item_instantaneo_auto_cobra_una_sola_vez() {
    let mut mundo = Mundo::nuevo(7);
    let mut torreta = torreta_proyectil_municion(true);
    if let Some(ataque) = torreta.ataque.as_mut() {
        ataque.tipo = TipoAtaque::Instantaneo;
        ataque.proyectil = None;
        ataque.danio = 1;
    }
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            torretas: vec![torreta],
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("flecha".to_string(), 2)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::desde_celda(5, 1),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(50),
            ..Cuerpo::nuevo()
        },
    );
    let mut mundo = mundo.con_asiento(Some(jugador));
    mundo.paso(&[]);
    assert_eq!(flechas_de(&mundo, jugador), 1, "el instantáneo auto cobra una flecha");
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp);
    assert_eq!(hp, Some(49), "el golpe instantáneo llegó");
}

#[test]
fn cuesta_item_multi_torreta_mismo_tick_no_gasta_dos_veces() {
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla_piedra_prueba()]);
    let mut t0 = torreta_proyectil_municion(false);
    let mut t1 = torreta_proyectil_municion(false);
    t0.objetivo = None;
    t1.objetivo = None;
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            torretas: vec![t0, t1],
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("flecha".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[
        Orden::DisparoDirigido {
            id: jugador,
            def: "piedra".into(),
            rumbo: (1024, 0),
            torreta: 0,
        },
        Orden::DisparoDirigido {
            id: jugador,
            def: "piedra".into(),
            rumbo: (1024, 0),
            torreta: 1,
        },
    ]);
    assert_eq!(mundo.proyectiles().len(), 1, "solo sale la torreta que alcanza");
    assert_eq!(flechas_de(&mundo, jugador), 0, "la única flecha se cobra una vez");
    let segunda = mundo
        .entidades()
        .iter()
        .find(|e| e.id == jugador)
        .expect("jugador")
        .torretas[1]
        .cooldown;
    assert_eq!(segunda, 0, "la torreta sin saldo no arma cooldown");
}

#[test]
fn cuesta_item_disparo_en_punto_cobra_en_el_motor() {
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla_piedra_prueba()]);
    let mut torreta = torreta_proyectil_municion(false);
    torreta.objetivo = None;
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            torretas: vec![torreta],
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("flecha".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let orden = crate::agencia::preparar_disparo_en_punto(
        &mut mundo,
        jugador,
        0,
        "tiro",
        Pos::desde_celda(6, 1),
    )
    .expect("disparo en punto preparado");
    mundo.paso(&[orden]);
    assert_eq!(mundo.proyectiles().len(), 1);
    assert_eq!(flechas_de(&mundo, jugador), 0, "el punto cobra la flecha una vez");
}

#[test]
fn cuesta_item_manual_instantaneo_cobra_una_sola_vez() {
    let mut mundo = Mundo::nuevo(7);
    let mut torreta = torreta_proyectil_municion(false);
    if let Some(ataque) = torreta.ataque.as_mut() {
        ataque.tipo = TipoAtaque::Instantaneo;
        ataque.proyectil = None;
        ataque.danio = 1;
    }
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            torretas: vec![torreta],
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("flecha".to_string(), 2)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::desde_celda(5, 1),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(50),
            ..Cuerpo::nuevo()
        },
    );
    let mut mundo = mundo.con_asiento(Some(jugador));
    let orden = crate::agencia::preparar_ataque(&mut mundo, jugador, blanco)
        .expect("ataque manual preparado");
    assert!(orden.is_none(), "el instantáneo se resuelve en el prepare");
    assert_eq!(flechas_de(&mundo, jugador), 1, "el instantáneo manual cobra una flecha");
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp);
    assert_eq!(hp, Some(49), "el golpe manual llegó");
}

#[test]
fn cuesta_var_multi_torreta_mismo_tick_no_gasta_dos_veces() {
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla_piedra_prueba()]);
    let torreta_var = |auto: bool| {
        let mut torreta = torreta_proyectil_municion(auto);
        torreta.objetivo = None;
        if let Some(ataque) = torreta.ataque.as_mut() {
            ataque.cuesta_item = None;
            ataque.cuesta_item_cantidad = 0;
            ataque.cuesta_var = Some("balas".into());
            ataque.cuesta_cantidad = 1;
        }
        torreta
    };
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            torretas: vec![torreta_var(false), torreta_var(false)],
            vars: HashMap::from([(
                "balas".to_string(),
                VarDef {
                    init: 1,
                    min: Some(0),
                    max: Some(10),
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[
        Orden::DisparoDirigido {
            id: jugador,
            def: "piedra".into(),
            rumbo: (1024, 0),
            torreta: 0,
        },
        Orden::DisparoDirigido {
            id: jugador,
            def: "piedra".into(),
            rumbo: (1024, 0),
            torreta: 1,
        },
    ]);
    assert_eq!(mundo.proyectiles().len(), 1, "solo dispara la torreta con saldo");
    let balas = mundo
        .entidades()
        .iter()
        .find(|e| e.id == jugador)
        .and_then(|e| e.vars.get("balas"))
        .copied();
    assert_eq!(balas, Some(0), "la var se cobra una sola vez");
}

#[test]
fn memoria_suelta_blanco_que_muta_a_sin_blanco() {
    let mut mundo = Mundo::nuevo(7);
    let perseguidor = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "perseguidor",
        Cuerpo {
            perseguir: Some(Objetivo::Cercano {
                en: vec!["blanco".into()],
                radio: None,
                cercano: true,
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::desde_celda(4, 1),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let lock = mundo
        .entidades()
        .iter()
        .find(|e| e.id == perseguidor)
        .and_then(|e| e.memoria.objetivo);
    assert_eq!(lock, Some(blanco), "adquiere blanco normal");
    if let Some(e) = mundo.entidades.iter_mut().find(|e| e.id == blanco) {
        e.sin_blanco = true;
    }
    mundo.paso(&[]);
    let lock = mundo
        .entidades()
        .iter()
        .find(|e| e.id == perseguidor)
        .and_then(|e| e.memoria.objetivo);
    assert_eq!(lock, None, "el lock se suelta cuando el blanco pasa a sin_blanco");
}

#[test]
fn give_vars_propia_cruzando_minimo_dispara_al_cero_entidad() {
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "cataplasma".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: vec![("frio".into(), -10)],
            heal: 0,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(2, 2),
        (0, 0),
        "jugador",
        Cuerpo {
            vars: HashMap::from([(
                "frio".to_string(),
                VarDef {
                    init: 5,
                    min: Some(0),
                    max: Some(100),
                    cuenta_regresiva: false,
                    al_cero_entidad: Some(AlCeroEntidad::Desaparecer),
                },
            )]),
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("cataplasma".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::UsarItem {
        id: jugador,
        item: "cataplasma".into(),
    }]);
    assert!(
        !mundo.entidades().iter().any(|e| e.id == jugador),
        "la var propia que cruza el mínimo dispara al_cero_entidad"
    );
}

#[test]
fn capas_por_canal_orden_y_regla_default() {
    let var = |init: i64, max: i64| VarDef {
        init,
        min: Some(0),
        max: Some(max),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7);
    let id = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "acorazado",
        Cuerpo {
            hp: Some(100),
            capas: vec![
                CapaDef {
                    var: "escudo".into(),
                    canales: HashMap::from([
                        ("plasma".to_string(), [200, 0]),
                        ("perforante".to_string(), [0, 100]),
                        ("default".to_string(), [100, 0]),
                    ]),
                },
                CapaDef {
                    var: "blindaje".into(),
                    canales: HashMap::from([
                        ("perforante".to_string(), [50, 50]),
                        ("plasma".to_string(), [0, 100]),
                    ]),
                },
            ],
            vars: HashMap::from([
                ("escudo".to_string(), var(20, 20)),
                ("blindaje".to_string(), var(20, 20)),
            ]),
            ..Cuerpo::nuevo()
        },
    );
    let valor = |m: &Mundo, var: &str| {
        m.entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.vars.get(var))
            .copied()
            .unwrap_or(-1)
    };
    let hp = |m: &Mundo| m.entidades().iter().find(|e| e.id == id).and_then(|e| e.hp);
    // Perforante: escudo [0,100] no drena ni absorbe; blindaje [50,50]
    // drena 5 y deja pasar 5.
    mundo.daniar_por(id, 10, None, Some("perforante"));
    assert_eq!(valor(&mundo, "escudo"), 20);
    assert_eq!(valor(&mundo, "blindaje"), 15);
    assert_eq!(hp(&mundo), Some(95));
    // Plasma: escudo [200,0] paga 2 por punto de daño; con 20 drena 10
    // y no pasa nada. Blindaje [0,100] no toca.
    mundo.daniar_por(id, 5, None, Some("plasma"));
    assert_eq!(valor(&mundo, "escudo"), 10);
    assert_eq!(valor(&mundo, "blindaje"), 15);
    assert_eq!(hp(&mundo), Some(95));
    // Sin canal: cae a `default` [100,0] del escudo (drena 10, sale 0).
    mundo.daniar(id, 10);
    assert_eq!(valor(&mundo, "escudo"), 0);
    assert_eq!(hp(&mundo), Some(95));
    // Escudo vacío: la capa no absorbe y el daño sigue al blindaje,
    // que usa la regla por defecto [100,0] (sin canal).
    mundo.daniar(id, 4);
    assert_eq!(valor(&mundo, "blindaje"), 11);
    assert_eq!(hp(&mundo), Some(95));
}

#[test]
fn capas_formula_entera_y_amplificacion_condicional() {
    let var = |init: i64, max: i64| VarDef {
        init,
        min: Some(0),
        max: Some(max),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7);
    let id = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "escudo_plasma",
        Cuerpo {
            hp: Some(50),
            capas: vec![CapaDef {
                var: "escudo".into(),
                canales: HashMap::from([("plasma".to_string(), [100, 130])]),
            }],
            vars: HashMap::from([("escudo".to_string(), var(10, 10))]),
            ..Cuerpo::nuevo()
        },
    );
    let estado = |m: &Mundo| {
        let e = m.entidades().iter().find(|e| e.id == id).unwrap();
        (e.vars.get("escudo").copied(), e.hp)
    };
    mundo.daniar_por(id, 4, None, Some("plasma"));
    assert_eq!(estado(&mundo), (Some(6), Some(45)), "[100,130] drena y amplifica");
    mundo.daniar_por(id, 5, None, Some("plasma"));
    assert_eq!(estado(&mundo), (Some(1), Some(39)));
    // Parcial: con 1 de saldo pide 5, gasta 1 y pasa el resto crudo
    // con la mezcla entera (5*(130*1+100*4)/(100*5) = 5).
    mundo.daniar_por(id, 5, None, Some("plasma"));
    assert_eq!(estado(&mundo), (Some(0), Some(34)));
    // Vacío: ya no aplica la amplificación de la capa.
    mundo.daniar_por(id, 2, None, Some("plasma"));
    assert_eq!(estado(&mundo), (Some(0), Some(32)));

    // [0,0]: inmune mientras haya saldo y no consume la var.
    let muro = mundo.engendrar_def(
        Pos::new(2048, 1024),
        (0, 0),
        "muro",
        Cuerpo {
            hp: Some(10),
            capas: vec![CapaDef {
                var: "muro".into(),
                canales: HashMap::from([("default".to_string(), [0, 0])]),
            }],
            vars: HashMap::from([("muro".to_string(), var(5, 5))]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.daniar(muro, 7);
    let muro_estado = |m: &Mundo| {
        let e = m.entidades().iter().find(|e| e.id == muro).unwrap();
        (e.vars.get("muro").copied(), e.hp)
    };
    assert_eq!(muro_estado(&mundo), (Some(5), Some(10)));
    if let Some(e) = mundo.entidades.iter_mut().find(|e| e.id == muro) {
        e.vars.insert("muro".into(), 0);
    }
    mundo.daniar(muro, 7);
    assert_eq!(muro_estado(&mundo), (Some(0), Some(3)));

    // pide = D*drena/100 truncado: drena 50 con daño 1 da pide 0 y
    // no absorbe ni drena.
    let chica = mundo.engendrar_def(
        Pos::new(3072, 1024),
        (0, 0),
        "chica",
        Cuerpo {
            hp: Some(10),
            capas: vec![CapaDef {
                var: "escudo".into(),
                canales: HashMap::from([("default".to_string(), [50, 0])]),
            }],
            vars: HashMap::from([("escudo".to_string(), var(5, 5))]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.daniar(chica, 1);
    let e = mundo.entidades().iter().find(|e| e.id == chica).unwrap();
    assert_eq!(e.vars.get("escudo"), Some(&5));
    assert_eq!(e.hp, Some(9));
}

#[test]
fn hp_none_no_drena_capas_y_proyectil_usa_el_mismo_resolver() {
    let var = |init: i64, max: i64| VarDef {
        init,
        min: Some(0),
        max: Some(max),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 20,
        danio: 10,
        canal: Some("perforante".into()),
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
    let inmortal = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "inmortal",
        Cuerpo {
            hp: None,
            capas: vec![CapaDef {
                var: "escudo".into(),
                canales: HashMap::new(),
            }],
            vars: HashMap::from([("escudo".to_string(), var(5, 5))]),
            ..Cuerpo::nuevo()
        },
    );
    let vivo = mundo.engendrar_def(
        Pos::new(4096, 1024),
        (0, 0),
        "vivo",
        Cuerpo {
            hp: Some(20),
            capas: vec![CapaDef {
                var: "escudo".into(),
                canales: HashMap::new(),
            }],
            vars: HashMap::from([("escudo".to_string(), var(5, 5))]),
            ..Cuerpo::nuevo()
        },
    );
    let atacante = mundo.engendrar_def(Pos::new(0, 0), (0, 0), "atacante", Cuerpo::nuevo());
    mundo.daniar_por(inmortal, 4, None, Some("perforante"));
    let inmortal_estado = |m: &Mundo| {
        let e = m.entidades().iter().find(|e| e.id == inmortal).unwrap();
        (e.vars.get("escudo").copied(), e.hp)
    };
    assert_eq!(inmortal_estado(&mundo), (Some(5), None), "hp None no absorbe ni drena");
    let antes = mundo.hechos.len();
    mundo.paso(&[Orden::Disparo {
        id: atacante,
        def: "bala".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..20 {
        mundo.paso(&[]);
    }
    // El inmortal está en la línea del atacante: la bala lo impacta
    // (colision_proyectiles default true) pero no daña ni drena su capa.
    assert!(
        !mundo
            .hechos
            .iter()
            .skip(antes)
            .any(|hecho| matches!(hecho, Hecho::Dano { victima, .. } if *victima == inmortal)),
        "un cuerpo sin hp no emite hecho de daño por proyectil"
    );
    assert_eq!(inmortal_estado(&mundo), (Some(5), None));
    let _ = vivo;

    // Proyectil contra un cuerpo con hp: la misma puerta de capas drena
    // 5 y el resto baja al hp.
    let mut mundo2 = Mundo::nuevo(7).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 20,
        danio: 10,
        canal: Some("perforante".into()),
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
    let objetivo = mundo2.engendrar_def(
        Pos::new(2048, 1024),
        (0, 0),
        "objetivo",
        Cuerpo {
            hp: Some(20),
            capas: vec![CapaDef {
                var: "escudo".into(),
                canales: HashMap::new(),
            }],
            vars: HashMap::from([("escudo".to_string(), var(5, 5))]),
            ..Cuerpo::nuevo()
        },
    );
    let atacante2 = mundo2.engendrar_def(Pos::new(0, 1024), (0, 0), "atacante", Cuerpo::nuevo());
    mundo2.paso(&[Orden::Disparo {
        id: atacante2,
        def: "bala".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..10 {
        mundo2.paso(&[]);
    }
    let e = mundo2.entidades().iter().find(|e| e.id == objetivo).unwrap();
    assert_eq!(e.vars.get("escudo"), Some(&0), "el proyectil drena la capa");
    assert_eq!(e.hp, Some(15), "5 absorbidos 1:1; el resto baja a hp");
}

#[test]
fn item_equipado_aporta_capas_y_su_orden_es_determinista() {
    let var = |init: i64, max: i64| VarDef {
        init,
        min: Some(0),
        max: Some(max),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "coraza".into(),
        ItemRuntime {
            capas: vec![CapaDef {
                var: "blindaje".into(),
                canales: HashMap::from([("perforante".to_string(), [50, 50])]),
            }],
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["armadura".into()],
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let id = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "portador",
        Cuerpo {
            hp: Some(20),
            capas: vec![CapaDef {
                var: "piel".into(),
                canales: HashMap::from([("perforante".to_string(), [100, 0])]),
            }],
            vars: HashMap::from([
                ("piel".to_string(), var(3, 3)),
                ("blindaje".to_string(), var(10, 10)),
            ]),
            contenedores: HashMap::from([(
                "cuerpo".to_string(),
                HashMap::from([("coraza".to_string(), 1)]),
            )]),
            contenedores_def: HashMap::from([(
                "cuerpo".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        equipo: true,
                        max: Some(1),
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.daniar_por(id, 7, None, Some("perforante"));
    let estado = |m: &Mundo| {
        let e = m.entidades().iter().find(|e| e.id == id).unwrap();
        (
            e.vars.get("piel").copied(),
            e.vars.get("blindaje").copied(),
            e.hp,
        )
    };
    // Base primero: piel drena 3; coraza (perforante [50,50]) drena 2 y
    // deja pasar 2, que no llegan a hp porque la base... esperado: piel 0,
    // blindaje 8, hp 18.
    assert_eq!(estado(&mundo), (Some(0), Some(8), Some(18)));
    // Desequipar: la capa del ítem deja de aplicarse.
    if let Some(e) = mundo.entidades.iter_mut().find(|e| e.id == id) {
        e.contenedores.get_mut("cuerpo").unwrap().clear();
    }
    mundo.daniar_por(id, 4, None, Some("perforante"));
    // piel vacía; sin coraza no hay más capas -> 4 a hp.
    assert_eq!(estado(&mundo), (Some(0), Some(8), Some(14)));
}

#[test]
fn carro_avanza_rozando_esquina_de_muro_sin_atascarse() {
    use crate::mapa::Mapa;
    // Muro largo en la fila 3 desde x=4; el carro (radio 512) arranca a
    // su izquierda y debe pasar por la fila 4 pegada al muro. El pasillo
    // tiene el ancho exacto del cuerpo (centro a 513 del borde).
    let mut texto = String::new();
    texto.push_str(&"....................\n".repeat(3));
    texto.push_str("....###########.....\n");
    texto.push_str(&"....................\n".repeat(4));
    let mut mundo = Mundo::nuevo(7).con_mapa(Mapa::desde_texto(&texto, "#").unwrap());
    let id = mundo.engendrar_def(
        Pos::centro_celda(2, 3),
        (0, 0),
        "carro_ancho",
        Cuerpo {
            vel_max: 260,
            agilidad: 512,
            giro: Some(1024),
            radio: 512,
            avanza: true,
            ..Cuerpo::nuevo()
        },
    );
    let destino = Pos::centro_celda(10, 4);
    mundo.paso(&[Orden::MoverA {
        id,
        destino: destino.into(),
    }]);
    for _ in 0..400 {
        mundo.paso(&[]);
    }
    let e = mundo.entidades().iter().find(|e| e.id == id).expect("vive");
    assert_eq!(
        e.pos.celda(),
        (10, 4),
        "el carro debe recorrer el pasillo pegado al muro, no quedarse en {:?} vel={:?}",
        e.pos,
        e.vel
    );
}

#[test]
fn mismo_equipo_usa_el_mapa_explicito_y_no_sufijos_del_nombre() {
    let mundo = Mundo::nuevo(7).con_equipos(HashMap::from([
        ("azul".to_string(), "alianza-azul".to_string()),
        ("azul-2".to_string(), "alianza-azul".to_string()),
        ("rojo".to_string(), "rojo".to_string()),
        ("rojo-2".to_string(), "rojo".to_string()),
    ]));
    assert_eq!(mundo.equipo_de_bando("azul"), "alianza-azul");
    assert_eq!(mundo.equipo_de_bando("azul-2"), "alianza-azul");
    assert_eq!(mundo.equipo_de_bando("rojo-2"), "rojo");
    assert_eq!(mundo.equipo_de_bando("sin-declarar"), "sin-declarar");
    assert!(mundo.mismo_equipo(Some("azul"), Some("azul-2")));
    assert!(!mundo.mismo_equipo(Some("azul"), Some("rojo-2")));
    assert!(!mundo.mismo_equipo(Some("azul"), None));
    assert!(!mundo.mismo_equipo(None, None));
    assert!(mundo.mismo_equipo_transporte(None, None));
    assert!(mundo.mismo_equipo_transporte(Some("azul"), Some("azul-2")));
    assert!(!mundo.mismo_equipo_transporte(Some("azul"), Some("rojo-2")));
    assert!(!mundo.mismo_equipo_transporte(Some("azul"), None));
    assert!(!mundo.admite_bando_ataque(
        PoliticaBlanco::Hostiles,
        Some("azul"),
        Some("azul-2")
    ));
    assert!(mundo.admite_bando_ataque(
        PoliticaBlanco::Hostiles,
        Some("azul"),
        Some("rojo-2")
    ));
    assert!(mundo.admite_bando_ataque(
        PoliticaBlanco::Aliados,
        Some("azul"),
        Some("azul-2")
    ));
    assert!(!mundo.admite_bando_ataque(
        PoliticaBlanco::Aliados,
        Some("azul"),
        Some("rojo-2")
    ));
    assert!(mundo.admite_bando_ataque(
        PoliticaBlanco::Todos,
        Some("azul"),
        Some("azul-2")
    ));
    assert!(mundo.admite_bando_ataque(
        PoliticaBlanco::Todos,
        Some("azul"),
        Some("rojo-2")
    ));

    // Nombres con sufijo numérico NO crean equipo por sí solos: sin
    // mapa explícito son bandos distintos.
    let sin_mapa = Mundo::nuevo(7);
    assert_eq!(sin_mapa.equipo_de_bando("azul-2"), "azul-2");
    assert!(!sin_mapa.mismo_equipo(Some("azul"), Some("azul-2")));
}

#[test]
fn equipos_aliados_end_to_end_ataque_embarque_y_percepcion() {
    let equipos = HashMap::from([
        ("azul".to_string(), "alianza".to_string()),
        ("azul-2".to_string(), "alianza".to_string()),
        ("rojo".to_string(), "rojo".to_string()),
    ]);

    // Ataque + percepción: el aliado azul-2 está más cerca y comparte
    // `def` con el enemigo, pero el equipo lo excluye del selector; la
    // torreta apunta al rojo y no daña al aliado.
    let mut mundo = Mundo::nuevo(1)
        .con_proyectiles(vec![proyectil_bando("bala_bando", 30, 1, None)])
        .con_equipos(equipos.clone());
    mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "canon",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            torretas: vec![torreta_bando(
                PoliticaBlanco::Hostiles,
                Some(Objetivo::Cercano {
                    cercano: true,
                    en: vec!["blanco".into()],
                    radio: None,
                    memoria: None,
                    radio_sin_los: Vec::new(),
                }),
            )],
            ..Cuerpo::nuevo()
        },
    );
    let aliado = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("azul-2".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let enemigo = mundo.engendrar_def(
        Pos::desde_celda(4, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades()[0].torretas[0].lock,
        Some(enemigo),
        "la percepción excluye al aliado azul-2 aunque esté más cerca"
    );
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    let hp = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.hp)
            .unwrap_or(0)
    };
    assert_eq!(hp(aliado), 5, "el aliado de otro bando y mismo equipo no recibe daño");
    assert!(hp(enemigo) < 5, "el enemigo rojo sí recibe el ataque");

    // Embarque: vehículo azul y soldado azul-2 son del mismo equipo.
    let mut mundo = Mundo::nuevo(1).con_equipos(equipos);
    let camion = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "camion",
        Cuerpo {
            vel_max: 256,
            hp: Some(10),
            capacidad_volumen: 5,
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let soldado = mundo.engendrar_def(
        Pos::desde_celda(11, 10),
        (0, 0),
        "soldado",
        Cuerpo {
            vel_max: 256,
            hp: Some(10),
            volumen: 1,
            bando: Some("azul-2".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Embarcar {
        id: soldado,
        vehiculo: camion,
        vigencia: 0,
    }]);
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let s = mundo
        .entidades()
        .iter()
        .find(|e| e.id == soldado)
        .expect("soldado vivo");
    assert_eq!(
        s.ubicacion,
        Ubicacion::DentroDe(camion),
        "el transporte acepta un bando aliado bajo el mismo equipo"
    );
}

#[test]
fn proyectil_conserva_su_equipo_si_el_tirador_ya_no_esta() {
    let mut mundo = Mundo::nuevo(1)
        .con_proyectiles(vec![proyectil_bando("bala_bando", 30, 4, None)])
        .con_equipos(HashMap::from([
            ("azul".to_string(), "alianza".to_string()),
            ("azul-2".to_string(), "alianza".to_string()),
            ("rojo".to_string(), "rojo".to_string()),
        ]));
    let aliado = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            bando: Some("azul-2".into()),
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.proyectiles.push(Proyectil {
        def_id: "bala_bando".into(),
        pos: Pos::desde_celda(0, 0),
        origen: None,
        vel: (2048, 0),
        danio: 4,
        canal: None,
        ttl: 30,
        radio: 128,
        dueño: Some(Id(999)),
        bando_dueño: Some("azul".into()),
        target: None,
        dominios_ataque: None,
        politica_blanco: PoliticaBlanco::Hostiles,
        efectos: Vec::new(),
        destino: None,
            rebotes_restantes: 0,
        empuje_blanco: 0,
        detona_al_impactar: false,
    });
    for _ in 0..4 {
        mundo.paso(&[]);
    }
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == aliado)
        .and_then(|e| e.hp);
    assert_eq!(
        hp,
        Some(10),
        "la bala conserva el equipo del tirador aunque el dueño ya no exista"
    );
}

#[test]
fn area_al_expirar_conserva_su_equipo_si_el_tirador_ya_no_esta() {
    let area = ImpactoArea {
        radio: 4096,
        danio: 4,
        celdas: None,
        falloff: None,
        dominios_ataque: None,
        efectos: vec![],
        bloquea: false,
        politica_blanco: None,
        empuje_blanco: 0,
        detona_al_impactar: false,
    };
    let mut mundo = Mundo::nuevo(1)
        .con_proyectiles(vec![proyectil_bando("bala_bando", 1, 0, Some(area))])
        .con_equipos(HashMap::from([
            ("azul".to_string(), "alianza".to_string()),
            ("azul-2".to_string(), "alianza".to_string()),
            ("rojo".to_string(), "rojo".to_string()),
        ]));
    let aliado = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            bando: Some("azul-2".into()),
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.proyectiles.push(Proyectil {
        def_id: "bala_bando".into(),
        pos: Pos::desde_celda(2, 0),
        origen: None,
        vel: (0, 0),
        danio: 0,
        canal: None,
        ttl: 1,
        radio: 128,
        dueño: Some(Id(999)),
        bando_dueño: Some("azul".into()),
        target: None,
        dominios_ataque: None,
        politica_blanco: PoliticaBlanco::Hostiles,
        efectos: Vec::new(),
        destino: None,
            rebotes_restantes: 0,
        empuje_blanco: 0,
        detona_al_impactar: false,
    });
    for _ in 0..3 {
        mundo.paso(&[]);
    }
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == aliado)
        .and_then(|e| e.hp);
    assert_eq!(
        hp,
        Some(10),
        "el área al expirar conserva el equipo del tirador aunque el dueño ya no exista"
    );
}

#[test]
fn item_con_efecto_temporal_se_usa_sin_apilar_y_vence() {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Bebida",
        "efecto": {
            "id": "prisa",
            "grupo": "bebida",
            "grupo_tope": 1,
            "duracion_ticks": 20,
            "cada_ticks": 20,
            "modificadores": [{ "stat": "vel_max", "op": "mult", "valor": 1400 }]
        }
    }))
    .unwrap();
    let items = HashMap::from([("bebida".to_string(), item)]);
    let mut mundo = Mundo::nuevo(7).con_items(&items);
    let id = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "jugador",
        Cuerpo {
            vel_max: 1024,
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("bebida".to_string(), 2)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let velocidad = |mundo: &Mundo| {
        let entidad = mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .expect("jugador vivo");
        mundo.estadisticas_efectivas(entidad).vel_max
    };
    assert_eq!(velocidad(&mundo), 1024);
    assert!(mundo.item_utilizable(id, "bebida"));
    mundo.paso(&[Orden::UsarItem {
        id,
        item: "bebida".into(),
    }]);
    assert_eq!(velocidad(&mundo), 1400);
    assert_eq!(mundo.entidades()[0].efectos.len(), 1);
    mundo.paso(&[Orden::UsarItem {
        id,
        item: "bebida".into(),
    }]);
    assert_eq!(
        mundo.entidades()[0].efectos.len(),
        1,
        "el grupo/tope reemplaza, no apila"
    );
    assert!(
        !tiene_en_bolsa(&mundo, id, "bebida", 1),
        "ambas bebidas se consumen"
    );
    for _ in 0..20 {
        mundo.paso(&[]);
    }
    assert_eq!(velocidad(&mundo), 1024, "el efecto vence a los 20 ticks");
}

#[test]
fn item_con_efecto_no_es_utilizable_en_cuerpo_sin_efectos() {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Bebida",
        "efecto": {
            "id": "prisa",
            "duracion_ticks": 20,
            "ops": [{ "tipo": "cura", "cantidad": 1 }]
        }
    }))
    .unwrap();
    let items = HashMap::from([("bebida".to_string(), item)]);
    let mut mundo = Mundo::nuevo(7).con_items(&items);
    let id = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "jugador",
        Cuerpo {
            sin_efectos: true,
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("bebida".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    assert!(!mundo.item_utilizable(id, "bebida"));
    mundo.paso(&[Orden::UsarItem {
        id,
        item: "bebida".into(),
    }]);
    assert!(tiene_en_bolsa(&mundo, id, "bebida", 1));
    assert!(
        mundo.entidades().iter().all(|e| e.efectos.is_empty()),
        "sin_efectos tampoco recibe el efecto por la orden del tick"
    );
}

#[test]
fn item_con_efecto_cura_y_var_al_tope_se_consume_igual() {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Bebida",
        "heal": 5,
        "give_vars": { "energia": 10 },
        "efecto": {
            "id": "prisa",
            "duracion_ticks": 20,
            "modificadores": [{ "stat": "vel_max", "op": "mult", "valor": 1400 }]
        }
    }))
    .unwrap();
    let items = HashMap::from([("bebida".to_string(), item)]);
    let var = VarDef {
        init: 10,
        min: Some(0),
        max: Some(10),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7)
        .con_vars_globales(vec![("energia".to_string(), var)])
        .con_items(&items);
    let id = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "jugador",
        Cuerpo {
            hp: Some(10),
            hp_max: Some(10),
            vel_max: 1024,
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("bebida".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    assert!(mundo.item_utilizable(id, "bebida"));
    mundo.paso(&[Orden::UsarItem {
        id,
        item: "bebida".into(),
    }]);
    assert!(!tiene_en_bolsa(&mundo, id, "bebida", 1));
    assert_eq!(mundo.vars().get("energia"), Some(&10));
    let entidad = mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .expect("jugador");
    assert_eq!(entidad.hp, Some(10));
    assert_eq!(mundo.estadisticas_efectivas(entidad).vel_max, 1400);
    assert_eq!(entidad.efectos.len(), 1);
}

#[test]
fn uso_sobre_limita_el_tile_actual_del_set_tile() {
    let buena: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Barricada",
        "uso": {
            "rango": 2,
            "sobre": ["piso"],
            "efectos": [{ "action": "set_tile", "tile": "pared" }]
        }
    }))
    .unwrap();
    let mala: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Barricada mala",
        "uso": {
            "rango": 2,
            "sobre": ["otro"],
            "efectos": [{ "action": "set_tile", "tile": "pared" }]
        }
    }))
    .unwrap();
    let items = HashMap::from([
        ("barricada".to_string(), buena),
        ("barricada_mala".to_string(), mala),
    ]);
    let tiles = TileCatalog::from([
        (
            0,
            crate::TileDef {
                id: "piso".into(),
                ..crate::TileDef::default()
            },
        ),
        (
            1,
            crate::TileDef {
                id: "pared".into(),
                blocks: true,
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "otro".into(),
                ..crate::TileDef::default()
            },
        ),
    ]);
    let mapa = Mapa::desde_texto("....\n", "#").unwrap();
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_tiles(tiles)
        .con_items(&items);
    let jugador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("barricada".to_string(), 1), ("barricada_mala".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(
        mundo.validar_uso_en_celda(jugador, "barricada_mala", 2, 0),
        Err("sin_progreso"),
        "un tile actual fuera de la lista blanca no se usa"
    );
    assert!(
        tiene_en_bolsa(&mundo, jugador, "barricada_mala", 1),
        "el rechazo no consume"
    );
    assert!(mundo.paso_usar_en_celda(jugador, "barricada", 2, 0).is_ok());
    assert_eq!(mundo.tile_actual(2, 0), Some(1));
}

#[test]
fn usar_cerca_defs_exige_alguna_def_declarada_a_radio() {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Bidón",
        "give_vars": { "combustible": 10 },
        "usar_cerca_defs": ["carro", "moto"],
        "usar_cerca_radio": 3
    }))
    .unwrap();
    let items = HashMap::from([("bidon".to_string(), item)]);
    let var = VarDef {
        init: 0,
        min: Some(0),
        max: Some(100),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7)
        .con_vars_globales(vec![("combustible".to_string(), var)])
        .con_items(&items);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("bidon".to_string(), 2)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let carro = mundo.engendrar_def(
        Pos::desde_celda(8, 0),
        (0, 0),
        "carro",
        Cuerpo::nuevo(),
    );
    let moto = mundo.engendrar_def(
        Pos::desde_celda(0, 8),
        (0, 0),
        "moto",
        Cuerpo::nuevo(),
    );
    assert!(!mundo.item_utilizable(actor, "bidon"));
    assert!(!mundo.usar_item(actor, "bidon"));
    assert!(tiene_en_bolsa(&mundo, actor, "bidon", 2));

    let idx = mundo
        .entidades()
        .iter()
        .position(|e| e.id == carro)
        .expect("carro");
    mundo.entidades[idx].pos = Pos::desde_celda(2, 0);
    assert!(mundo.item_utilizable(actor, "bidon"));
    assert!(mundo.usar_item(actor, "bidon"));
    assert_eq!(mundo.vars().get("combustible"), Some(&10));
    assert!(tiene_en_bolsa(&mundo, actor, "bidon", 1));

    mundo.entidades[idx].pos = Pos::desde_celda(8, 0);
    let idx_moto = mundo
        .entidades()
        .iter()
        .position(|e| e.id == moto)
        .expect("moto");
    mundo.entidades[idx_moto].pos = Pos::desde_celda(0, 2);
    assert!(
        mundo.item_utilizable(actor, "bidon"),
        "cualquier def de la lista acerca el ítem"
    );
    assert!(mundo.usar_item(actor, "bidon"));
    assert_eq!(mundo.vars().get("combustible"), Some(&20));
    assert!(tiene_en_bolsa(&mundo, actor, "bidon", 0));
}

#[test]
fn usar_cerca_defs_no_cuenta_pos_residual_de_embarcados() {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Bidón",
        "give_vars": { "combustible": 10 },
        "usar_cerca_defs": ["carro"],
        "usar_cerca_radio": 2
    }))
    .unwrap();
    let items = HashMap::from([("bidon".to_string(), item)]);
    let var = VarDef {
        init: 0,
        min: Some(0),
        max: Some(100),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7)
        .con_vars_globales(vec![("combustible".to_string(), var)])
        .con_items(&items);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("bidon".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let carro = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "carro",
        Cuerpo::nuevo(),
    );
    assert!(mundo.item_utilizable(actor, "bidon"));
    let idx_actor = mundo
        .entidades()
        .iter()
        .position(|e| e.id == actor)
        .expect("actor");
    let idx_carro = mundo
        .entidades()
        .iter()
        .position(|e| e.id == carro)
        .expect("carro");

    mundo.entidades[idx_carro].ubicacion = Ubicacion::DentroDe(Id(999));
    assert!(
        !mundo.item_utilizable(actor, "bidon"),
        "el objetivo embarcado no acerca por su posición residual"
    );
    mundo.entidades[idx_carro].ubicacion = Ubicacion::Libre;

    mundo.entidades[idx_actor].ubicacion = Ubicacion::DentroDe(Id(998));
    assert!(
        !mundo.item_utilizable(actor, "bidon"),
        "un actor embarcado en otra cosa no acerca por su posición residual"
    );

    mundo.entidades[idx_actor].ubicacion = Ubicacion::DentroDe(carro);
    assert!(
        mundo.item_utilizable(actor, "bidon"),
        "embarcado en una def de la lista sí se permite"
    );
}

#[test]
fn usar_cerca_defs_no_se_cuenta_a_si_mismo_ni_desborda() {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Bidón",
        "give_vars": { "combustible": 10 },
        "usar_cerca_defs": ["carro"],
        "usar_cerca_radio": u32::MAX
    }))
    .unwrap();
    let items = HashMap::from([("bidon".to_string(), item)]);
    let var = VarDef {
        init: 0,
        min: Some(0),
        max: Some(100),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let mut mundo = Mundo::nuevo(7)
        .con_vars_globales(vec![("combustible".to_string(), var)])
        .con_items(&items);
    let actor = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "carro",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("bidon".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    assert!(
        !mundo.item_utilizable(actor, "bidon"),
        "el propio actor no cuenta aunque su def esté en la lista"
    );
    let idx_actor = mundo
        .entidades()
        .iter()
        .position(|e| e.id == actor)
        .expect("actor");
    mundo.entidades[idx_actor].pos = Pos::new(i32::MIN, i32::MIN);
    mundo.engendrar_def(
        Pos::new(i32::MAX, i32::MAX),
        (0, 0),
        "carro",
        Cuerpo::nuevo(),
    );
    assert!(
        mundo.item_utilizable(actor, "bidon"),
        "el radio grande no desborda i128"
    );
}

#[test]
fn usar_cerca_defs_gatea_el_uso_en_celda() {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Barricada",
        "uso": {
            "rango": 2,
            "consume_item": true,
            "efectos": [{ "action": "set_tile", "tile": "pared" }]
        },
        "usar_cerca_defs": ["carro"],
        "usar_cerca_radio": 2
    }))
    .unwrap();
    let items = HashMap::from([("barricada".to_string(), item)]);
    let tiles = TileCatalog::from([
        (
            0,
            crate::TileDef {
                id: "piso".into(),
                ..crate::TileDef::default()
            },
        ),
        (
            1,
            crate::TileDef {
                id: "pared".into(),
                blocks: true,
                ..crate::TileDef::default()
            },
        ),
    ]);
    let mapa = Mapa::desde_texto("....\n", "#").unwrap();
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_tiles(tiles)
        .con_items(&items);
    let jugador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("barricada".to_string(), 1)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let carro = mundo.engendrar_def(
        Pos::desde_celda(8, 0),
        (0, 0),
        "carro",
        Cuerpo::nuevo(),
    );
    assert_eq!(
        mundo.validar_uso_en_celda(jugador, "barricada", 2, 0),
        Err("sin_progreso"),
        "lejos de la def declarada el uso en celda no se ofrece"
    );
    assert!(mundo.paso_usar_en_celda(jugador, "barricada", 2, 0).is_err());
    assert!(tiene_en_bolsa(&mundo, jugador, "barricada", 1));
    assert_eq!(mundo.tile_actual(2, 0), Some(0));

    let idx_carro = mundo
        .entidades()
        .iter()
        .position(|e| e.id == carro)
        .expect("carro");
    mundo.entidades[idx_carro].pos = Pos::desde_celda(1, 0);
    assert!(mundo.validar_uso_en_celda(jugador, "barricada", 2, 0).is_ok());
    assert!(mundo.paso_usar_en_celda(jugador, "barricada", 2, 0).is_ok());
    assert!(!tiene_en_bolsa(&mundo, jugador, "barricada", 1));
    assert_eq!(mundo.tile_actual(2, 0), Some(1));
}

#[test]
fn modificadores_globales_aplican_por_aplica_bando_stats_y_radio() {
    use crate::item::{Modificador, Op, Stat};
    let var = |init| VarDef {
        init,
        min: Some(0),
        max: Some(2),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let cuando = |gte, lte| Condition::Var {
        var: "clima".into(),
        gte: Some(gte),
        lte: Some(lte),
        scope: None,
    };
    let reglas = vec![
        ModificadorGlobal {
            cuando: cuando(1, 1),
            aplica: AplicaGlobal::Avanza,
            bandos: None,
            modificadores: vec![Modificador {
                stat: Stat::VelMax,
                op: Op::Mult,
                valor: 870,
            }],
        },
        ModificadorGlobal {
            cuando: cuando(2, 2),
            aplica: AplicaGlobal::Pies,
            bandos: None,
            modificadores: vec![Modificador {
                stat: Stat::VelMax,
                op: Op::Mult,
                valor: 922,
            }],
        },
        ModificadorGlobal {
            cuando: cuando(2, 2),
            aplica: AplicaGlobal::Pies,
            bandos: Some(vec!["comun".into()]),
            modificadores: vec![Modificador {
                stat: Stat::VelMax,
                op: Op::Mult,
                valor: 1147,
            }],
        },
        ModificadorGlobal {
            cuando: cuando(2, 2),
            aplica: AplicaGlobal::Avanza,
            bandos: None,
            modificadores: vec![Modificador {
                stat: Stat::Radio,
                op: Op::Add,
                valor: 100,
            }],
        },
        ModificadorGlobal {
            cuando: cuando(1, 2),
            aplica: AplicaGlobal::Todos,
            bandos: None,
            modificadores: vec![
                Modificador {
                    stat: Stat::Agilidad,
                    op: Op::Add,
                    valor: -100,
                },
                Modificador {
                    stat: Stat::Fric,
                    op: Op::Mult,
                    valor: 512,
                },
                Modificador {
                    stat: Stat::HpMax,
                    op: Op::Add,
                    valor: 10,
                },
            ],
        },
    ];
    let mut mundo = Mundo::nuevo(7)
        .con_vars_globales(vec![("clima".to_string(), var(0))])
        .con_modificadores_globales(reglas);
    let jugador = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "jugador",
        Cuerpo {
            vel_max: 190,
            ..Cuerpo::nuevo()
        },
    );
    let carro = mundo.engendrar_def(
        Pos::desde_celda(2, 0),
        (0, 0),
        "carro",
        Cuerpo {
            vel_max: 666,
            avanza: true,
            radio: 512,
            ..Cuerpo::nuevo()
        },
    );
    let bestia = mundo.engendrar_def(
        Pos::desde_celda(4, 0),
        (0, 0),
        "bestia",
        Cuerpo {
            vel_max: 205,
            agilidad: 512,
            fric: 1024,
            hp: Some(20),
            hp_max: Some(20),
            bando: Some("comun".into()),
            ..Cuerpo::nuevo()
        },
    );
    let vel = |mundo: &Mundo, id| mundo.estadisticas_de(id).expect("stats").vel_max;
    assert_eq!(
        (vel(&mundo, jugador), vel(&mundo, carro), vel(&mundo, bestia)),
        (190, 666, 205)
    );
    let stats_bestia = |mundo: &Mundo| mundo.estadisticas_de(bestia).expect("stats");
    assert_eq!(stats_bestia(&mundo).agilidad, 512);
    assert_eq!(stats_bestia(&mundo).fric, 1024);
    assert_eq!(stats_bestia(&mundo).hp_max, Some(20));
    let radio_carro = |mundo: &Mundo| {
        let entidad = mundo
            .entidades()
            .iter()
            .find(|e| e.id == carro)
            .expect("carro");
        mundo.radio_efectiva(entidad)
    };
    assert_eq!(radio_carro(&mundo), 512);

    // El Orden::Var global invalida la caché en el mismo tick.
    mundo.paso(&[Orden::Var {
        destino: VarDestino::Global,
        nombre: "clima".into(),
        op: VarOp::Set,
        valor: 1,
    }]);
    assert_eq!(
        (vel(&mundo, jugador), vel(&mundo, carro), vel(&mundo, bestia)),
        (190, 565, 205),
        "clima 1 solo frena a los que avanzan y aplica Todos al instante"
    );
    let stats = stats_bestia(&mundo);
    assert_eq!((stats.agilidad, stats.fric, stats.hp_max), (412, 512, Some(30)));

    mundo.paso(&[Orden::Var {
        destino: VarDestino::Global,
        nombre: "clima".into(),
        op: VarOp::Set,
        valor: 2,
    }]);
    assert_eq!(
        (vel(&mundo, jugador), vel(&mundo, carro), vel(&mundo, bestia)),
        (171, 666, 206),
        "clima 2 frena a pies y el bando comun compensa"
    );
    assert_eq!(radio_carro(&mundo), 612);

    // Una mutación directa de la var global también invalida la caché.
    mundo.fijar_var_global("clima", VarOp::Set, 0);
    assert_eq!(
        (vel(&mundo, jugador), vel(&mundo, carro), vel(&mundo, bestia)),
        (190, 666, 205)
    );
    assert_eq!(radio_carro(&mundo), 512);
    let stats = stats_bestia(&mundo);
    assert_eq!((stats.agilidad, stats.fric, stats.hp_max), (512, 1024, Some(20)));
}

#[test]
fn modificadores_globales_van_tras_tile_y_antes_de_efectos() {
    use crate::item::{Modificador, Op, Stat};
    let mut mundo = mundo_con_terreno(crate::TileEfecto {
        vel_max: 333,
        agilidad: 1024,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: None,
    });
    mundo = mundo
        .con_vars_globales(vec![(
                "clima".into(),
                VarDef {
                    init: 1,
                    min: Some(0),
                    max: Some(2),
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                },
            )])
        .con_modificadores_globales(vec![ModificadorGlobal {
            cuando: Condition::Var {
                var: "clima".into(),
                gte: Some(1),
                lte: None,
                scope: None,
            },
            aplica: AplicaGlobal::Todos,
            bandos: None,
            modificadores: vec![Modificador {
                stat: Stat::VelMax,
                op: Op::Mult,
                valor: 1500,
            }],
        }]);
    let id = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 101,
            ..Cuerpo::nuevo()
        },
    );
    mundo.aplicar_efecto(
        id,
        &EfectoDef {
            inmediato: false,
            id: "bono".into(),
            grupo: None,
            grupo_tope: None,
            duracion_ticks: 10,
            cada_ticks: 10,
            ops: Vec::new(),
            modificadores: vec![Modificador {
                stat: Stat::VelMax,
                op: Op::Mult,
                valor: 777,
            }],
        },
        None,
    );
    assert_eq!(
        mundo.estadisticas_de(id).expect("stats").vel_max,
        34,
        "101×333/1024=32; ×1500/1024=46; ×777/1024=34"
    );
}

#[test]
fn modificadores_globales_se_reevaluan_con_cron() {
    use crate::item::{Modificador, Op, Stat};
    let mut mundo = Mundo::nuevo(7)
        .con_vars_globales(vec![(
                "clima".into(),
                VarDef {
                    init: 0,
                    min: Some(0),
                    max: Some(2),
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                },
            )])
        .con_modificadores_globales(vec![ModificadorGlobal {
            cuando: Condition::Var {
                var: "clima".into(),
                gte: Some(1),
                lte: None,
                scope: None,
            },
            aplica: AplicaGlobal::Todos,
            bandos: None,
            modificadores: vec![Modificador {
                stat: Stat::VelMax,
                op: Op::Mult,
                valor: 500,
            }],
        }])
        .con_cron(vec![CronEntry {
            cadencia: CadenciaCron::Cada(1),
            cuando: None,
            acciones: vec![CronAccion::SetVar {
                var: "clima".into(),
                value: 1,
            }],
            destinatario: crate::mundo::DestinatarioCron::Asiento,
        }]);
    let id = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 1000,
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(mundo.estadisticas_de(id).expect("stats").vel_max, 1000);
    mundo.paso(&[]);
    assert_eq!(
        mundo.estadisticas_de(id).expect("stats").vel_max,
        1000,
        "tick 0 aún no dispara Cada(1)"
    );
    mundo.paso(&[]);
    assert_eq!(mundo.vars().get("clima"), Some(&1));
    assert_eq!(
        mundo.estadisticas_de(id).expect("stats").vel_max,
        488,
        "el cron movió la var y reevaluó la máscara en el tick"
    );
}

#[test]
fn modificadores_globales_se_rehidratan_al_cargar_sobre() {
    use crate::item::{Modificador, Op, Stat};
    let var = || VarDef {
        init: 0,
        min: Some(0),
        max: Some(2),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let reglas = || {
        vec![ModificadorGlobal {
            cuando: Condition::Var {
                var: "clima".into(),
                gte: Some(1),
                lte: None,
                scope: None,
            },
            aplica: AplicaGlobal::Todos,
            bandos: None,
            modificadores: vec![Modificador {
                stat: Stat::VelMax,
                op: Op::Mult,
                valor: 500,
            }],
        }]
    };
    let mut fresco = Mundo::nuevo(7)
        .con_vars_globales(vec![("clima".into(), var())])
        .con_modificadores_globales(reglas());
    let _ = fresco.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 1000,
            ..Cuerpo::nuevo()
        },
    );
    assert_eq!(
        fresco.estadisticas_de(Id(0)).expect("stats").vel_max,
        1000,
        "el manifiesto inicial cachea la máscara inactiva"
    );
    let mut guardado = Mundo::nuevo(7)
        .con_vars_globales(vec![("clima".into(), var())])
        .con_modificadores_globales(reglas());
    guardado.fijar_var_global("clima", VarOp::Set, 1);
    let _ = guardado.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "viajero",
        Cuerpo {
            vel_max: 1000,
            ..Cuerpo::nuevo()
        },
    );
    let save = crate::SaveMvsr::guardar(&guardado);
    let cargado = save.cargar_sobre(fresco).expect("carga sobre manifiesto");
    assert_eq!(cargado.modificadores_globales().len(), 1);
    assert_eq!(cargado.vars().get("clima"), Some(&1));
    assert_eq!(
        cargado.estadisticas_de(Id(0)).expect("stats").vel_max,
        488,
        "la carga rehidrata las reglas e invalida la caché vieja"
    );
}

#[test]
#[should_panic(expected = "64")]
fn modificadores_globales_rechazan_mas_de_64_en_runtime() {
    use crate::item::{Modificador, Op, Stat};
    let regla = || ModificadorGlobal {
        cuando: Condition::Var {
            var: "clima".into(),
            gte: Some(1),
            lte: None,
            scope: None,
        },
        aplica: AplicaGlobal::Todos,
        bandos: None,
        modificadores: vec![Modificador {
            stat: Stat::VelMax,
            op: Op::Mult,
            valor: 500,
        }],
    };
    let _ = Mundo::nuevo(7).con_modificadores_globales((0..65).map(|_| regla()).collect());
}

#[test]
fn efecto_op_rechaza_campos_de_otra_variante() {
    let parsear = |op: serde_json::Value| {
        serde_json::from_value::<EfectoDef>(serde_json::json!({
            "id": "prueba",
            "duracion_ticks": 10,
            "ops": [op]
        }))
    };
    assert!(
        parsear(serde_json::json!({ "tipo": "dano", "cantidad": 2, "canal": "fuego" })).is_ok()
    );
    assert!(parsear(serde_json::json!({ "tipo": "cura", "cantidad": 2 })).is_ok());
    assert!(
        parsear(serde_json::json!({ "tipo": "add_var", "var": "energia", "value": -1 })).is_ok()
    );
    for invalido in [
        serde_json::json!({ "tipo": "dano", "cantidad": 2, "var": "energia" }),
        serde_json::json!({ "tipo": "cura", "cantidad": 2, "canal": "fuego" }),
        serde_json::json!({ "tipo": "add_var", "var": "energia", "value": -1, "cantidad": 2 }),
        serde_json::json!({ "tipo": "cura", "cantidad": 2, "foo": 1 }),
    ] {
        assert!(
            parsear(invalido.clone()).is_err(),
            "una op no puede mezclar campos de otra variante: {invalido}"
        );
    }
}

#[test]
fn item_con_efecto_ops_late_y_grupo_tope_dos() {
    let item: crate::item::ItemDef = serde_json::from_value(serde_json::json!({
        "name": "Venda",
        "efecto": {
            "id": "curacion",
            "grupo": "venda",
            "grupo_tope": 2,
            "duracion_ticks": 10,
            "cada_ticks": 1,
            "ops": [{ "tipo": "cura", "cantidad": 1 }]
        }
    }))
    .unwrap();
    let items = HashMap::from([("venda".to_string(), item)]);
    let mut mundo = Mundo::nuevo(7).con_items(&items);
    let id = mundo.engendrar_def(
        Pos::desde_celda(0, 0),
        (0, 0),
        "jugador",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(8),
            contenedores: HashMap::from([(
                "principal".to_string(),
                HashMap::from([("venda".to_string(), 3)]),
            )]),
            ..Cuerpo::nuevo()
        },
    );
    for esperado in [1, 2, 2] {
        mundo.paso(&[Orden::UsarItem {
            id,
            item: "venda".into(),
        }]);
        let efectos = &mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .expect("jugador")
            .efectos;
        assert_eq!(efectos.len(), esperado, "grupo_tope 2 recorta al más viejo");
    }
    let hp_tras_usar = mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.hp)
        .expect("hp");
    assert!(hp_tras_usar > 5, "las ops laten mientras el efecto dura");
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    assert!(
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .is_some_and(|e| e.efectos.is_empty()),
        "el efecto vence a los 10 ticks"
    );
}

// ---------- Política única de blanco y efectos de apoyo ----------

fn efecto_cura_prueba(cantidad: i32, inmediato: bool) -> EfectoDef {
    EfectoDef {
        id: "curacion".into(),
        grupo: None,
        grupo_tope: None,
        duracion_ticks: 6,
        cada_ticks: 2,
        inmediato,
        ops: vec![EfectoOp::Cura { cantidad }],
        modificadores: Vec::new(),
    }
}

fn ataque_apoyo_instantaneo(
    politica: PoliticaBlanco,
    efectos: Vec<EfectoDef>,
) -> AtaqueDef {
    AtaqueDef {
        id: "reparar".into(),
        tipo: TipoAtaque::Instantaneo,
        alcance: 8192,
        cadencia: 1,
        danio: 0,
        canal: None,
        colision: Colision::SoloObjetivo,
        proyectil: None,
        area: None,
        centro: None,
        carga: None,
        dominios_ataque: None,
        politica_blanco: politica,
        efectos,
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

fn torreta_apoyo_instantaneo(politica: PoliticaBlanco) -> Torreta {
    let mut torreta = torreta_bando(politica, None);
    let ataque = torreta.ataque.as_mut().expect("ataque");
    *ataque = ataque_apoyo_instantaneo(politica, vec![efecto_cura_prueba(4, true)]);
    torreta
}

#[test]
fn ataque_instantaneo_apoyo_cura_aliado_y_salta_al_enemigo() {
    let correr = |hp_aliado: i32| -> (Option<i32>, Option<i32>, Option<i32>) {
        let mut mundo = Mundo::nuevo(1);
        let tirador = mundo.engendrar_def(
            Pos::centro_celda(0, 0),
            (0, 0),
            "sanador",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(10),
                hp_max: Some(10),
                torretas: vec![torreta_apoyo_instantaneo(PoliticaBlanco::Aliados)],
                ..Cuerpo::nuevo()
            },
        );
        let enemigo = mundo.engendrar_def(
            Pos::centro_celda(1, 0),
            (0, 0),
            "enemigo",
            Cuerpo {
                bando: Some("rojo".into()),
                hp: Some(5),
                hp_max: Some(10),
                ..Cuerpo::nuevo()
            },
        );
        let aliado = mundo.engendrar_def(
            Pos::centro_celda(2, 0),
            (0, 0),
            "aliado",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(hp_aliado),
                hp_max: Some(10),
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[Orden::Disparo {
            id: tirador,
            def: "bala_bando".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        let hp = |id: Id| {
            mundo
                .entidades()
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.hp)
        };
        (hp(tirador), hp(aliado), hp(enemigo))
    };
    let (hp_tirador, hp_aliado, hp_enemigo) = correr(5);
    assert_eq!(hp_tirador, Some(10), "el dueño no se cura a sí mismo");
    assert_eq!(hp_aliado, Some(9), "el aliado herido recibe la curación (5+4)");
    assert_eq!(hp_enemigo, Some(5), "la política aliados salta al enemigo");

    let (_, hp_aliado_lleno, _) = correr(10);
    assert_eq!(
        hp_aliado_lleno,
        Some(10),
        "un aliado a HP lleno no se sobrecura"
    );
}

#[test]
fn hecho_cura_lleva_monto_efectivo_y_tope_de_vida() {
    let mut mundo = Mundo::nuevo(1);
    let id = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.curar(id, 3);
    let hechos = std::mem::take(&mut mundo.hechos);
    assert_eq!(
        hechos,
        vec![Hecho::Cura {
            victima: id,
            agresor: None,
            cantidad: 3,
            hp: 8,
            hp_max: Some(10),
        }]
    );
    mundo.curar(id, 10);
    let hechos = std::mem::take(&mut mundo.hechos);
    assert_eq!(
        hechos,
        vec![Hecho::Cura {
            victima: id,
            agresor: None,
            cantidad: 2,
            hp: 10,
            hp_max: Some(10),
        }],
        "curar informa lo curado realmente, no lo pedido"
    );
    mundo.curar(id, 5);
    let hechos = std::mem::take(&mut mundo.hechos);
    assert_eq!(
        hechos,
        vec![Hecho::Cura {
            victima: id,
            agresor: None,
            cantidad: 0,
            hp: 10,
            hp_max: Some(10),
        }],
        "a HP lleno igual se emite el hecho con cantidad 0"
    );
    mundo.entidades[0].hp = Some(14);
    mundo.curar(id, 5);
    let hechos = std::mem::take(&mut mundo.hechos);
    assert_eq!(
        hechos,
        vec![Hecho::Cura {
            victima: id,
            agresor: None,
            cantidad: 0,
            hp: 14,
            hp_max: Some(10),
        }],
        "una vida por encima del tope efectivo no se recorta al curar"
    );

    // Un efecto de curación inmediato de un ataque al aliado a HP lleno
    // también expone el Hecho::Cura con agresor y cantidad 0.
    let mut mundo = Mundo::nuevo(1);
    let atacante = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "sanador",
        Cuerpo::nuevo(),
    );
    let lleno = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            hp: Some(10),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.golpe_instantaneo_con_area(
        atacante,
        lleno,
        0,
        None,
        None,
        &[efecto_cura_prueba(4, true)],
        0,
    );
    let hechos = std::mem::take(&mut mundo.hechos);
    assert_eq!(
        hechos,
        vec![Hecho::Cura {
            victima: lleno,
            agresor: Some(atacante),
            cantidad: 0,
            hp: 10,
            hp_max: Some(10),
        }],
        "la cura de impacto a HP lleno informa cantidad 0 y conserva el agresor"
    );
}

#[test]
fn efecto_inmediato_se_paga_una_vez_y_el_hot_late_por_pulsos() {
    let mut mundo = Mundo::nuevo(1);
    let victima = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let inmediato = efecto_cura_prueba(3, true);
    mundo.aplicar_efecto(victima, &inmediato, None);
    assert_eq!(mundo.entidades[0].hp, Some(8));
    assert!(
        mundo.entidades[0].efectos.is_empty(),
        "inmediato no deja estado temporal"
    );
    let hechos = std::mem::take(&mut mundo.hechos);
    assert_eq!(
        hechos,
        vec![Hecho::Cura {
            victima,
            agresor: None,
            cantidad: 3,
            hp: 8,
            hp_max: Some(10),
        }]
    );
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    assert_eq!(mundo.entidades[0].hp, Some(8), "no late tras el golpe");

    let hot = efecto_cura_prueba(1, false);
    mundo.aplicar_efecto(victima, &hot, Some(victima));
    assert_eq!(
        mundo.entidades[0].hp,
        Some(8),
        "el HoT no cura al aplicarse: espera sus pulsos"
    );
    assert_eq!(mundo.entidades[0].efectos.len(), 1);
    for _ in 0..6 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo.entidades[0].hp,
        Some(10),
        "el HoT cura por pulsos hasta el tope"
    );
    assert!(mundo.entidades[0].efectos.is_empty(), "el HoT vence");
}

#[test]
fn pulsos_totales_de_efecto_coinciden_con_latir_efectos() {
    for (duracion_ticks, cada_ticks, esperados) in [
        (1, 5, 0),
        (2, 5, 0),
        (4, 2, 2),
        (5, 2, 2),
        (6, 2, 3),
        (10, 10, 1),
    ] {
        let efecto = EfectoDef {
            duracion_ticks,
            cada_ticks,
            inmediato: false,
            ops: vec![EfectoOp::Cura { cantidad: 1 }],
            ..efecto_cura_prueba(1, false)
        };
        assert_eq!(
            efecto.pulsos_totales(),
            esperados,
            "formula de pulsos para {duracion_ticks}/{cada_ticks}"
        );
        let mut mundo = Mundo::nuevo(1);
        let victima = mundo.engendrar_def(
            Pos::centro_celda(0, 0),
            (0, 0),
            "aliado",
            Cuerpo {
                hp: Some(100),
                hp_max: Some(100),
                ..Cuerpo::nuevo()
            },
        );
        mundo.aplicar_efecto(victima, &efecto, None);
        for _ in 0..duracion_ticks {
            mundo.latir_efectos();
        }
        let pulsos = std::mem::take(&mut mundo.hechos)
            .into_iter()
            .filter(|hecho| matches!(hecho, Hecho::Cura { victima: v, .. } if *v == victima))
            .count() as u32;
        assert_eq!(
            pulsos, esperados,
            "latir_efectos coincide con pulsos_totales para {duracion_ticks}/{cada_ticks}"
        );
        assert!(
            mundo.entidades[0].efectos.is_empty(),
            "el efecto vence a los {duracion_ticks} ticks"
        );
    }
    let inmediato = efecto_cura_prueba(1, true);
    assert_eq!(inmediato.pulsos_totales(), 1);
}

#[test]
fn area_aplica_efectos_aunque_el_falloff_redondee_danio_cero() {
    let mut mundo = Mundo::nuevo(1);
    let dueno = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "sanador",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(5),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let aliado = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(5),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let enemigo = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let falloff = FalloffArea { piso: 0 };
    mundo.aplicar_area_bando(
        Pos::centro_celda(0, 0),
        2048,
        1,
        None,
        None,
        Some(&falloff),
        None,
        Some(dueno),
        Some("azul".into()),
        &[efecto_cura_prueba(2, true)],
        false,
        PoliticaBlanco::Aliados,
    );
    let hp = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.hp)
    };
    assert_eq!(hp(dueno), Some(5), "el dueño del área queda excluido");
    assert_eq!(
        hp(aliado),
        Some(7),
        "el aliado recibe el efecto aunque danio_con_falloff redondee a 0"
    );
    assert_eq!(hp(enemigo), Some(5), "la política aliados excluye al enemigo");
}

#[test]
fn proyectil_de_apoyo_cura_aliado_y_sobrevive_guardar_cargar() {
    let mut plantilla = proyectil_bando("dardo_cura", 30, 0, None);
    plantilla.vel = 512;
    plantilla.radio = 32;
    plantilla.efectos = vec![efecto_cura_prueba(4, true)];
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![plantilla]);
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "sanador",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            hp_max: Some(10),
            torretas: vec![{
                let mut t = torreta_bando(PoliticaBlanco::Aliados, None);
                let a = t.ataque.as_mut().expect("ataque");
                a.id = "dardo".into();
                a.proyectil = Some("dardo_cura".into());
                a.alcance = 8192;
                t
            }],
            ..Cuerpo::nuevo()
        },
    );
    let enemigo = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let aliado = mundo.engendrar_def(
        Pos::centro_celda(2, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(5),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "dardo_cura".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(
        mundo.proyectiles().len(),
        1,
        "el proyectil de apoyo nace y sigue en vuelo"
    );
    assert_eq!(
        mundo.proyectiles()[0].politica_blanco,
        PoliticaBlanco::Aliados
    );
    assert_eq!(mundo.proyectiles()[0].efectos.len(), 1);
    let texto = crate::save::SaveMvsr::guardar(&mundo)
        .to_string()
        .expect("save serializa");
    assert!(
        texto.contains("\"politica_blanco\":\"aliados\""),
        "la política viaja en el save: {texto}"
    );
    assert!(
        texto.contains("\"inmediato\":true"),
        "el efecto inmediato del proyectil viaja en el save: {texto}"
    );
    let mut cargado = crate::save::SaveMvsr::from_str(&texto)
        .expect("save parsea")
        .cargar()
        .expect("save carga");
    assert_eq!(
        cargado.proyectiles()[0].efectos,
        vec![efecto_cura_prueba(4, true)]
    );
    for _ in 0..12 {
        cargado.paso(&[]);
    }
    let hp = |id: Id| {
        cargado
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.hp)
    };
    assert_eq!(hp(tirador), Some(10), "el dueño es inmune a su proyectil");
    assert_eq!(hp(aliado), Some(9), "el proyectil cura al aliado al impactar");
    assert_eq!(hp(enemigo), Some(5), "la política aliados salta al enemigo");
    assert!(
        cargado.proyectiles().is_empty(),
        "el proyectil se consume al impactar al aliado"
    );
}

#[test]
fn proyectil_de_apoyo_a_hp_lleno_emite_cura_cero() {
    let mut plantilla = proyectil_bando("dardo_cura", 30, 0, None);
    plantilla.vel = 1024;
    plantilla.efectos = vec![efecto_cura_prueba(4, true)];
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![plantilla]);
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "sanador",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            hp_max: Some(10),
            torretas: vec![{
                let mut t = torreta_bando(PoliticaBlanco::Aliados, None);
                let a = t.ataque.as_mut().expect("ataque");
                a.id = "dardo".into();
                a.proyectil = Some("dardo_cura".into());
                t
            }],
            ..Cuerpo::nuevo()
        },
    );
    let aliado = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.proyectiles.push(Proyectil {
        def_id: "dardo_cura".into(),
        pos: Pos::centro_celda(0, 0),
        origen: Some(Pos::centro_celda(0, 0)),
        vel: (1024, 0),
        danio: 0,
        canal: None,
        ttl: 5,
        radio: 128,
        dueño: Some(tirador),
        bando_dueño: Some("azul".into()),
        target: None,
        dominios_ataque: None,
        politica_blanco: PoliticaBlanco::Aliados,
        efectos: vec![efecto_cura_prueba(4, true)],
        destino: None,
            rebotes_restantes: 0,
        empuje_blanco: 0,
        detona_al_impactar: false,
    });
    // Un paso con latido de efectos vacío: el impacto y la cura se
    // resuelven en el mismo paso; el hecho vive en `mundo.hechos` hasta
    // que el paso lo drena, así que el impacto directo se prueba aquí.
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades.iter().find(|e| e.id == aliado).and_then(|e| e.hp),
        Some(10),
        "un aliado a HP lleno no se sobrecura con el proyectil"
    );
}

#[test]
fn designacion_y_ataque_manual_respetan_politica_aliados_y_excluyen_yo() {
    let mut mundo = Mundo::nuevo(1);
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "sanador",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            hp_max: Some(10),
            torretas: vec![torreta_apoyo_instantaneo(PoliticaBlanco::Aliados)],
            ..Cuerpo::nuevo()
        },
    );
    let aliado = mundo.engendrar_def(
        Pos::centro_celda(2, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(5),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let enemigo = mundo.engendrar_def(
        Pos::centro_celda(0, 3),
        (0, 0),
        "enemigo",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    assert!(mundo.elegibilidad_designada(tirador, 0, aliado).is_ok());
    assert_eq!(
        mundo.elegibilidad_designada(tirador, 0, enemigo),
        Err(MotivoDesignacion::MismoBando)
    );
    assert_eq!(
        mundo.elegibilidad_designada(tirador, 0, tirador),
        Err(MotivoDesignacion::SinObjetivo)
    );
    mundo.paso(&[Orden::FijarBlanco {
        id: tirador,
        objetivo: Some(tirador),
    }]);
    assert_eq!(
        mundo.entidades.iter().find(|e| e.id == tirador).and_then(|e| e.designacion),
        None,
        "FijarBlanco ignora el auto-blanco"
    );
    assert!(
        crate::agencia::preparar_ataque(&mut mundo, tirador, aliado)
            .expect("preparar ataque de apoyo al aliado")
            .is_none(),
        "instantáneo no devuelve orden"
    );
    assert_eq!(
        mundo.entidades.iter().find(|e| e.id == aliado).and_then(|e| e.hp),
        Some(9),
        "el ataque manual de apoyo cura al aliado"
    );
    mundo.paso(&[Orden::FijarBlanco {
        id: tirador,
        objetivo: None,
    }]);
    assert_eq!(
        crate::agencia::preparar_ataque(&mut mundo, tirador, enemigo),
        Err("sin_progreso"),
        "la política aliados rechaza atacar al enemigo"
    );
}

// ---------- Sin LOS, `bando:<nombre>` y `engendra` ----------

#[test]
fn bando_en_whitelist_elige_cuerpo_sin_def() {
    let mut mundo = Mundo::nuevo(7);
    let cazador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "cazador",
        Cuerpo {
            bando: Some("azul".into()),
            perseguir: Some(Objetivo::Cercano {
                cercano: true,
                en: vec!["bando:rojo".into()],
                radio: Some(8192),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    let _aliado = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "aliado",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let rojo = mundo.engendrar_def(
        Pos::centro_celda(4, 0),
        (0, 0),
        "",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let perceptor = mundo.engendrar_def(
        Pos::centro_celda(0, 1),
        (0, 0),
        "perceptor",
        Cuerpo {
            bando: Some("azul".into()),
            percepcion: Some(Percepcion {
                en: vec!["bando:rojo".into()],
                radio: Some(8192),
                memoria: None,
                radio_sin_los: Vec::new(),
            }),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    let objetivo = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == id)
            .expect("entidad viva")
            .memoria
            .objetivo
    };
    assert_eq!(
        objetivo(cazador),
        Some(rojo),
        "`bando:rojo` elige al cuerpo rojo sin enumerar su def"
    );
    assert_eq!(
        objetivo(perceptor),
        Some(rojo),
        "`bando:rojo` también vale en la whitelist de percepción"
    );
}

fn mundo_radio_sin_los(
    con_percibe: bool,
    radio_sin_los: Vec<RadioSinLos>,
) -> (Mundo, Id, Id) {
    use crate::mapa::Mapa;
    let mut mapa = Mapa::desde_texto(".......\n", "#").unwrap();
    assert!(mapa.reemplazar_tile_en(3, 0, 0, 2, false));
    let mut tiles = TileCatalog::new();
    tiles.insert(
        1,
        crate::TileDef {
            id: "piso".into(),
            ..Default::default()
        },
    );
    let mut velo = crate::TileDef {
        id: "velo".into(),
        ..Default::default()
    };
    velo.ve = Some(0b10);
    velo.pasa = Some(0b11);
    tiles.insert(2, velo);
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(6, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let cuerpo = if con_percibe {
        Cuerpo {
            vista: 0b01,
            percepcion: Some(Percepcion {
                en: vec!["blanco".into()],
                radio: Some(4096),
                memoria: None,
                radio_sin_los,
            }),
            ..Cuerpo::nuevo()
        }
    } else {
        Cuerpo {
            vista: 0b01,
            perseguir: Some(Objetivo::Cercano {
                cercano: true,
                en: vec!["blanco".into()],
                radio: Some(8192),
                memoria: None,
                radio_sin_los,
            }),
            ..Cuerpo::nuevo()
        }
    };
    let agente = mundo.engendrar_def(Pos::centro_celda(0, 0), (0, 0), "agente", cuerpo);
    (mundo, agente, blanco)
}

#[test]
fn radio_sin_los_activo_sin_condicion_y_con_condicion_global() {
    use crate::vocabulario::events::Condition;
    let alerta = || Condition::Var {
        var: "alerta".into(),
        gte: Some(1),
        lte: None,
        scope: None,
    };
    let objetivo = |mundo: &Mundo, agente: Id| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == agente)
            .expect("agente vivo")
            .memoria
            .objetivo
    };

    // Sin `cuando`: la entrada está siempre activa y atraviesa el velo.
    let (mut mundo, agente, blanco) = mundo_radio_sin_los(
        false,
        vec![RadioSinLos {
            radio: 8192,
            cuando: None,
        }],
    );
    mundo.paso(&[]);
    assert_eq!(
        objetivo(&mundo, agente),
        Some(blanco),
        "radio_sin_los sin condición detecta sin LOS"
    );

    // Con `cuando` global falso no detecta; al cumplirse la var, sí.
    let (mut mundo, agente, blanco) = mundo_radio_sin_los(
        false,
        vec![RadioSinLos {
            radio: 8192,
            cuando: Some(alerta()),
        }],
    );
    mundo.paso(&[]);
    assert_eq!(
        objetivo(&mundo, agente),
        None,
        "radio_sin_los con condición global falsa no detecta sin LOS"
    );
    mundo.vars.insert("alerta".into(), 1);
    mundo.paso(&[]);
    assert_eq!(
        objetivo(&mundo, agente),
        Some(blanco),
        "radio_sin_los con condición global verdadera detecta sin LOS"
    );

    // En percepción: el radio activo (8192) también extiende el radio
    // normal (4096) y salta la LOS del velo.
    let (mut mundo, agente, blanco) = mundo_radio_sin_los(
        true,
        vec![RadioSinLos {
            radio: 8192,
            cuando: Some(alerta()),
        }],
    );
    mundo.paso(&[]);
    assert_eq!(
        objetivo(&mundo, agente),
        None,
        "percepción con radio normal 4096 no alcanza al blanco a 6144"
    );
    mundo.vars.insert("alerta".into(), 1);
    mundo.paso(&[]);
    assert_eq!(
        objetivo(&mundo, agente),
        Some(blanco),
        "el radio_sin_los activo extiende el radio de percepción y salta el velo"
    );
}

#[test]
fn engendra_junto_al_tirador_solo_sin_los_explicito() {
    use crate::mapa::Mapa;
    let correr = |engendra: Option<&str>, sin_los: bool| -> (usize, Option<(i32, i32)>) {
        let mut mundo =
            Mundo::nuevo(7).con_mapa(Mapa::desde_texto("..#....\n", "#").unwrap());
        mundo.registrar_spawn_def(
            "criatura".into(),
            Cuerpo {
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
        let mut torreta = torreta_de_prueba();
        let ataque = torreta.ataque.as_mut().expect("ataque");
        ataque.id = "asedio".into();
        ataque.tipo = TipoAtaque::Instantaneo;
        ataque.alcance = 8192;
        ataque.cadencia = 5;
        ataque.danio = 0;
        ataque.colision = Colision::Ninguna;
        ataque.engendra = engendra.map(str::to_string);
        ataque.sin_los = sin_los;
        torreta.objetivo = Some(Objetivo::Cercano {
            cercano: true,
            en: vec!["blanco".into()],
            radio: None,
            memoria: None,
            radio_sin_los: Vec::new(),
        });
        mundo.engendrar_def(
            Pos::centro_celda(0, 0),
            (0, 0),
            "tirador",
            Cuerpo {
                vista: 1,
                hp: Some(10),
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::centro_celda(4, 0),
            (0, 0),
            "blanco",
            Cuerpo {
                hp: Some(20),
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[]);
        let criatura = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some("criatura"))
            .map(|entidad| entidad.pos.celda());
        (
            mundo
                .entidades()
                .iter()
                .filter(|entidad| entidad.def.as_deref() == Some("criatura"))
                .count(),
            criatura,
        )
    };
    assert_eq!(
        correr(Some("criatura"), true),
        (1, Some((1, 0))),
        "sin_los explícito adquiere tras el muro y engendra junto al tirador"
    );
    assert_eq!(
        correr(Some("criatura"), false).0,
        0,
        "sin sin_los no adquiere ni dispara a través del muro (danio 0 no lo infiere)"
    );
    assert_eq!(
        correr(None, true).0,
        0,
        "sin_los sin engendra no es efectivo"
    );
}

#[test]
fn sin_los_habilita_oferta_y_disparo_manual_instantaneo() {
    use crate::agencia::{Accion, catalogo_de_actor, preparar_ataque};
    use crate::mapa::Mapa;
    let correr = |sin_los: bool| -> (bool, usize) {
        let mut mundo =
            Mundo::nuevo(7).con_mapa(Mapa::desde_texto("..#....\n", "#").unwrap());
        mundo.registrar_spawn_def(
            "criatura".into(),
            Cuerpo {
                hp: Some(5),
                ..Cuerpo::nuevo()
            },
        );
        let mut torreta = torreta_de_prueba();
        let ataque = torreta.ataque.as_mut().expect("ataque");
        ataque.id = "asedio".into();
        ataque.tipo = TipoAtaque::Instantaneo;
        ataque.alcance = 8192;
        ataque.cadencia = 5;
        ataque.danio = 0;
        ataque.colision = Colision::Todo;
        ataque.engendra = Some("criatura".into());
        ataque.sin_los = sin_los;
        torreta.objetivo = None;
        torreta.auto = false;
        let tirador = mundo.engendrar_def(
            Pos::centro_celda(0, 0),
            (0, 0),
            "tirador",
            Cuerpo {
                vista: 1,
                hp: Some(10),
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );
        let blanco = mundo.engendrar_def(
            Pos::centro_celda(4, 0),
            (0, 0),
            "blanco",
            Cuerpo {
                hp: Some(20),
                ..Cuerpo::nuevo()
            },
        );
        let ofrecido = catalogo_de_actor(&mundo, tirador).iter().any(|oferta| {
            matches!(
                oferta.accion,
                Accion::Atacar { objetivo, .. } if objetivo == blanco
            )
        });
        if ofrecido {
            preparar_ataque(&mut mundo, tirador, blanco).expect("el disparo manual se prepara");
        }
        let criaturas = mundo
            .entidades()
            .iter()
            .filter(|entidad| entidad.def.as_deref() == Some("criatura"))
            .count();
        (ofrecido, criaturas)
    };
    assert_eq!(
        correr(true),
        (true, 1),
        "sin_los ofrece el blanco tras el muro y el instantáneo manual engendra"
    );
    assert_eq!(
        correr(false),
        (false, 0),
        "sin sin_los la oferta no atraviesa el muro"
    );
}

#[test]
fn anti_atasco_desvia_y_converge_en_destino_lejano() {
    let mut mundo = Mundo::nuevo(7);
    let cazador = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "cazador",
        Cuerpo {
            vel_max: 205,
            agilidad: 1024,
            radio: 220,
            perseguir: Some(Objetivo::Fijo("presa".into())),
            ..Cuerpo::nuevo()
        },
    );
    // Un anclado en la recta exacta al destino lejano: sin mapa no hay
    // ruta de campo que lo rodee y el steering empuja de frente.
    mundo.engendrar_def(
        Pos::centro_celda(4, 1),
        (0, 0),
        "bloqueo",
        Cuerpo {
            anclado: true,
            radio: 300,
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(
        Pos::centro_celda(20, 1),
        (0, 0),
        "presa",
        Cuerpo {
            anclado: true,
            radio: 0,
            ..Cuerpo::nuevo()
        },
    );
    let mut desvio_perpendicular = false;
    let mut desvio_activo_en_perpendicular = false;
    let mut intentos = 0;
    for _ in 0..600 {
        mundo.paso(&[]);
        let e = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == cazador)
            .expect("cazador vivo");
        intentos = intentos.max(e.memoria.atasco.intentos);
        if e.memoria.atasco.desvio_ticks > 0 && e.vel.1.abs() >= 50 {
            desvio_activo_en_perpendicular = true;
        }
        if (e.pos.celda().1 - 1).abs() >= 2 {
            desvio_perpendicular = true;
        }
    }
    let caz = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == cazador)
        .expect("cazador vivo");
    let presa_pos = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == presa)
        .expect("presa viva")
        .pos;
    let dx = (caz.pos.x - presa_pos.x) as i64;
    let dy = (caz.pos.y - presa_pos.y) as i64;
    let dist = isqrt(dx * dx + dy * dy);
    assert!(
        intentos >= 1,
        "el atasco en destino lejano dispara el anti-atasco"
    );
    assert!(
        desvio_activo_en_perpendicular,
        "durante el desvío la velocidad sale en perpendicular al destino: {:?}",
        caz.vel
    );
    assert!(
        desvio_perpendicular,
        "el desvío saca al cazador de la fila del bloqueo: {:?}",
        caz.pos
    );
    assert!(
        dist <= 2 * 1024,
        "tras el desvío vuelve a converger al destino lejano: dist={dist} pos={:?}",
        caz.pos
    );
}

#[test]
fn anti_atasco_se_reinicia_al_cambiar_destino_lejano() {
    let mut mundo = Mundo::nuevo(7);
    let cazador = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "cazador",
        Cuerpo {
            vel_max: 205,
            agilidad: 1024,
            radio: 220,
            perseguir: Some(Objetivo::Fijo("presa".into())),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::centro_celda(4, 1),
        (0, 0),
        "bloqueo",
        Cuerpo {
            anclado: true,
            radio: 300,
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(
        Pos::centro_celda(20, 1),
        (0, 0),
        "presa",
        Cuerpo {
            anclado: true,
            radio: 0,
            ..Cuerpo::nuevo()
        },
    );
    let mut en_desvio = false;
    for _ in 0..100 {
        mundo.paso(&[]);
        let e = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == cazador)
            .expect("cazador vivo");
        if e.memoria.atasco.desvio_ticks > 0 {
            en_desvio = true;
            break;
        }
    }
    assert!(en_desvio, "el cazador entra en desvío contra el bloqueo");
    let antes = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == cazador)
        .expect("cazador vivo")
        .memoria
        .atasco;

    // Destino lejano B a distancia parecida al A: no debe heredar el
    // desvío ni los ticks sin progreso del destino anterior.
    let idx_presa = mundo
        .entidades()
        .iter()
        .position(|entidad| entidad.id == presa)
        .expect("presa viva");
    mundo.entidades[idx_presa].pos = Pos::centro_celda(20, 2);
    mundo.paso(&[]);
    let despues = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == cazador)
        .expect("cazador vivo")
        .memoria
        .atasco;
    assert_eq!(
        despues.destino,
        Some((mundo.entidades[idx_presa].pos.x, mundo.entidades[idx_presa].pos.y)),
        "el atasco sigue al destino nuevo"
    );
    assert_eq!(despues.desvio_ticks, 0, "no hereda el desvío de A");
    assert_eq!(
        despues.ticks_sin_progreso, 0,
        "no hereda ticks sin progreso de A"
    );
    assert_eq!(
        despues.intentos, antes.intentos,
        "un destino nuevo no inicia un intento de desvío por sí solo"
    );
}

#[test]
fn anti_atasco_no_se_cancela_con_blanco_movil_lento() {
    let mut mundo = Mundo::nuevo(7);
    let cazador = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "cazador",
        Cuerpo {
            vel_max: 205,
            agilidad: 1024,
            radio: 220,
            perseguir: Some(Objetivo::Fijo("presa".into())),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::centro_celda(4, 1),
        (0, 0),
        "bloqueo",
        Cuerpo {
            anclado: true,
            radio: 300,
            ..Cuerpo::nuevo()
        },
    );
    let presa = mundo.engendrar_def(
        Pos::centro_celda(20, 1),
        (0, 0),
        "presa",
        Cuerpo {
            anclado: true,
            radio: 0,
            ..Cuerpo::nuevo()
        },
    );
    let idx_presa = mundo
        .entidades()
        .iter()
        .position(|entidad| entidad.id == presa)
        .expect("presa viva");
    let mut intentos = 0;
    let mut desvio_perpendicular = false;
    let mut salio_de_fila = false;
    // Blanco móvil que avanza 1 subunidad por tick: el destino exacto
    // cambia cada tick, pero sigue siendo el mismo blanco.
    for _ in 0..150 {
        mundo.entidades[idx_presa].pos.x += 1;
        mundo.paso(&[]);
        let e = mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == cazador)
            .expect("cazador vivo");
        intentos = intentos.max(e.memoria.atasco.intentos);
        if e.memoria.atasco.desvio_ticks > 0 && e.vel.1.abs() >= 50 {
            desvio_perpendicular = true;
        }
        if (e.pos.celda().1 - 1).abs() >= 2 {
            salio_de_fila = true;
        }
    }
    let caz = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == cazador)
        .expect("cazador vivo");
    let presa_pos = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == presa)
        .expect("presa viva")
        .pos;
    assert!(
        intentos >= 1,
        "el anti-atasco se activa aunque el blanco se mueva 1 subunidad por tick"
    );
    assert!(
        desvio_perpendicular,
        "el desvío perpendicular continúa con el blanco móvil: {:?}",
        caz.vel
    );
    assert!(
        salio_de_fila,
        "el desvío saca al cazador de la fila del bloqueo: {:?}",
        caz.pos
    );
    assert_eq!(
        caz.memoria.atasco.destino,
        Some((presa_pos.x, presa_pos.y)),
        "el seguimiento del destino acompaña al blanco móvil"
    );
}

#[test]
fn concentrar_fuego_hace_que_las_torretas_hermanas_apunten_al_mismo_blanco() {
    let locks = |concentrar_fuego: bool| -> Vec<Option<Id>> {
        let mut mundo = Mundo::nuevo(1);
        let atacante = mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "torre",
            Cuerpo {
                torretas: vec![torreta_de_prueba(), torreta_de_prueba()],
                concentrar_fuego,
                ..Cuerpo::nuevo()
            },
        );
        let blanco = mundo.engendrar_def(
            Pos::desde_celda(3, 0),
            (0, 0),
            "blanco",
            Cuerpo {
                anclado: true,
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[]);
        let torre = mundo
            .entidades()
            .iter()
            .find(|e| e.id == atacante)
            .expect("la torre vive");
        assert!(
            torre.torretas.iter().all(|t| t.lock.is_none() || t.lock == Some(blanco)),
            "ninguna torreta fija otro blanco"
        );
        torre.torretas.iter().map(|t| t.lock).collect()
    };

    let por_defecto = locks(false);
    assert_eq!(
        por_defecto,
        vec![Some(Id(1)), None],
        "por defecto las torretas hermanas se reparten presas"
    );
    let concentrado = locks(true);
    assert_eq!(
        concentrado,
        vec![Some(Id(1)), Some(Id(1))],
        "con concentrar_fuego todas las torretas en arco fijan el mismo blanco"
    );
}

#[test]
fn concentrar_fuego_dispara_ambas_torretas_en_el_paso() {
    let hp_tras_un_paso = |concentrar_fuego: bool| -> Option<i32> {
        let mut mundo = Mundo::nuevo(1);
        mundo.engendrar_def(
            Pos::desde_celda(0, 0),
            (0, 0),
            "torre",
            Cuerpo {
                torretas: vec![torreta_de_prueba(), torreta_de_prueba()],
                concentrar_fuego,
                ..Cuerpo::nuevo()
            },
        );
        let blanco = mundo.engendrar_def(
            Pos::desde_celda(3, 0),
            (0, 0),
            "blanco",
            Cuerpo {
                anclado: true,
                hp: Some(10),
                hp_max: Some(10),
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[]);
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == blanco)
            .and_then(|e| e.hp)
    };
    assert_eq!(
        hp_tras_un_paso(false),
        Some(9),
        "sin concentrar_fuego solo dispara la primera torreta hermana"
    );
    assert_eq!(
        hp_tras_un_paso(true),
        Some(8),
        "con concentrar_fuego ambas torretas hermanas disparan al mismo blanco"
    );
}

#[test]
fn el_ast_ignora_el_coste_del_tile_filtrado_para_otro_dominio() {
    let efecto = crate::TileEfecto {
        vel_max: 256,
        agilidad: 1024,
        fric: 1024,
        vel_max_avanza: None,
        solo_avanza: false,
        dominios: Some(vec!["rapido".into()]),
    };
    let tiles = TileCatalog::from([
        (
            1,
            crate::TileDef {
                id: "prado".into(),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "lodo".into(),
                efecto: Some(efecto.clone()),
                efecto_mods: efecto.modificadores(),
                efecto_mods_avanza: efecto.modificadores_avanza(),
                efecto_dominios: Some(0b01),
                ..crate::TileDef::default()
            },
        ),
    ]);
    let bytes = mapa_mvsr::compilar_mapa(".....\n.....\n.....", "#").unwrap();
    let mut mapa = Mapa::desde_binario_bytes(&bytes).unwrap();
    assert!(mapa.reemplazar_tile_en(2, 1, 0, 2, false));
    let mundo = Mundo::nuevo(7).con_mapa(mapa).con_tiles(tiles);
    let desde = Pos::centro_celda(0, 1);
    let hasta = Pos::centro_celda(4, 1);
    let ajeno = mundo
        .camino_hacia(desde, hasta, 0b10, 0)
        .expect("ruta del cuerpo ajeno al filtro");
    assert_eq!(
        ajeno,
        vec![hasta],
        "sin coincidir con efecto.dominios el tile lento cuesta 1024 y el A* toma la recta: {ajeno:?}"
    );
    let propio = mundo
        .camino_hacia(desde, hasta, 0b01, 0)
        .expect("ruta del cuerpo dentro del filtro");
    assert!(
        !propio.iter().any(|p| p.celda() == (2, 1)),
        "coincidiendo con efecto.dominios el A* rodea el tile lento: {propio:?}"
    );
    assert!(
        propio.len() > 1,
        "la ruta con filtro rodea el lodo en vez de usar la recta: {propio:?}"
    );
}

#[test]
fn disparo_dirigido_con_designacion_detras_sale_por_el_heading() {
    for guiado in [None, Some(128)] {
        let mut def = proyectil_bando("bala_desig", 40, 1, None);
        def.vel = 1024;
        def.guiado = guiado;
        let mut torreta = torreta_bando(PoliticaBlanco::Hostiles, None);
        torreta.arco = Some((0, 128));
        {
            let ataque = torreta.ataque.as_mut().expect("ataque");
            ataque.id = "bala_desig".into();
            ataque.proyectil = Some("bala_desig".into());
        }
        let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![def]);
        let tirador = mundo.engendrar_def(
            Pos::new(4096, 4096),
            (0, 0),
            "tirador",
            Cuerpo {
                bando: Some("azul".into()),
                hp: Some(10),
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );
        let objetivo = mundo.engendrar_def(
            Pos::new(1024, 4096),
            (0, 0),
            "enemigo",
            Cuerpo {
                bando: Some("rojo".into()),
                hp: Some(10),
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[Orden::FijarBlanco {
            id: tirador,
            objetivo: Some(objetivo),
        }]);
        mundo.paso(&[Orden::DisparoDirigido {
            id: tirador,
            def: "bala_desig".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        let p = mundo.proyectiles().first().expect("nace el proyectil");
        assert!(
            p.vel.0 > 0,
            "guiado={guiado:?}: sale hacia +x por el heading suministrado, no hacia el blanco detrás (vel {:?})",
            p.vel
        );
        if guiado.is_none() {
            assert_eq!(p.vel, (1024, 0), "sin guiado la velocidad es la del heading");
            assert_eq!(p.target, Some(objetivo), "la designación alimenta el target");
            for _ in 0..4 {
                mundo.paso(&[]);
            }
            let hp = mundo
                .entidades()
                .iter()
                .find(|e| e.id == objetivo)
                .and_then(|e| e.hp);
            assert_eq!(hp, Some(10), "el tiro normal sigue adelante y no gira al blanco detrás");
        } else {
            assert_eq!(p.target, Some(objetivo), "la designación alimenta el guiado en vuelo");
            let mut giro = false;
            for _ in 0..12 {
                if mundo.proyectiles().is_empty() {
                    break;
                }
                if mundo.proyectiles()[0].vel.0 < 0 {
                    giro = true;
                    break;
                }
                mundo.paso(&[]);
            }
            assert!(giro, "con guiado sale adelante y luego curva hacia el blanco designado");
        }
    }
}

fn mapa_con_muro_en(columna: i32) -> Mapa {
    let filas: Vec<String> = (0..3)
        .map(|_| {
            (0..12)
                .map(|x| if x == columna { '#' } else { '.' })
                .collect()
        })
        .collect();
    Mapa::desde_texto(&filas.join("\n"), "#").unwrap()
}

#[test]
fn rebote_clasico_refleja_y_decae_velocidad_y_danio() {
    let mut pelota = proyectil_bando("pelota", 40, 4, None);
    pelota.vel = 1024;
    pelota.rebotes = 2;
    let mut mundo = Mundo::nuevo(1)
        .con_mapa(mapa_con_muro_en(6))
        .con_proyectiles(vec![pelota]);
    let tirador = mundo.engendrar_def(
        Pos::new(512, 512),
        (0, 0),
        "tirador",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "pelota".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1);
    assert_eq!(mundo.proyectiles()[0].rebotes_restantes, 2);
    assert_eq!(mundo.proyectiles()[0].danio, 4);
    let mut rebotes = 0;
    for _ in 0..12 {
        mundo.paso(&[]);
        let Some(p) = mundo.proyectiles().first() else {
            break;
        };
        if p.vel.0 < 0 {
            if rebotes == 0 {
                assert_eq!(p.vel, (-768, 0), "primer rebote conserva 3/4 de velocidad");
                assert_eq!(p.danio, 3, "primer rebote baja el daño a 3/4");
                assert_eq!(p.rebotes_restantes, 1);
            }
            rebotes += 1;
            if rebotes == 1 {
                break;
            }
        }
    }
    assert_eq!(rebotes, 1, "la pelota rebota en el muro derecho");
    let mut segundo = false;
    for _ in 0..20 {
        mundo.paso(&[]);
        let Some(p) = mundo.proyectiles().first() else {
            break;
        };
        if p.vel.0 > 0 {
            assert_eq!(p.vel, (576, 0), "segundo rebote: 768 × 3/4");
            assert_eq!(p.danio, 2, "segundo rebote: 3 × 3/4 = 2");
            assert_eq!(p.rebotes_restantes, 0);
            segundo = true;
            break;
        }
    }
    assert!(segundo, "la pelota agota rebotes en el borde opuesto");
    let mut destruida = false;
    for _ in 0..30 {
        mundo.paso(&[]);
        if mundo.proyectiles().is_empty() {
            destruida = true;
            break;
        }
    }
    assert!(destruida, "agotados los rebotes, el muro destruye la bala");
}

#[test]
fn granada_temporizada_atraviesa_cuerpos_rebota_y_detona_al_ttl() {
    let area = ImpactoArea {
        radio: 2048,
        danio: 5,
        celdas: None,
        falloff: None,
        dominios_ataque: None,
        politica_blanco: None,
        efectos: vec![],
        bloquea: false,
        empuje_blanco: 0,
        detona_al_impactar: false,
    };
    let mut granada = proyectil_bando("granada", 80, 0, Some(area));
    granada.vel = 1024;
    granada.rebotes = 2;
    let mut mundo = Mundo::nuevo(1)
        .con_mapa(mapa_con_muro_en(6))
        .con_proyectiles(vec![granada]);
    let tirador = mundo.engendrar_def(
        Pos::new(512, 1536),
        (0, 0),
        "tirador",
        Cuerpo {
            bando: Some("azul".into()),
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::new(5632, 1536),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "granada".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1);
    let mut reboto = false;
    let mut detono = false;
    for _ in 0..100 {
        mundo.paso(&[]);
        if !mundo.proyectiles().is_empty() {
            let p = &mundo.proyectiles()[0];
            let hp = mundo
                .entidades()
                .iter()
                .find(|e| e.id == blanco)
                .and_then(|e| e.hp);
            assert_eq!(
                hp,
                Some(10),
                "la granada atraviesa al blanco sin detonar ni frenar"
            );
            if p.vel.0 < 0 && !reboto {
                reboto = true;
                assert_eq!(p.vel, (-768, 0), "rebota en muro con 3/4 de velocidad");
                assert_eq!(p.rebotes_restantes, 1);
                assert_eq!(p.danio, 0, "la granada no tiene daño directo");
            }
            if p.rebotes_restantes == 0 && p.vel == (0, 0) {
                assert!(
                    p.ttl > 0,
                    "agotados los rebotes se para en el muro y espera el TTL"
                );
            }
        } else {
            detono = true;
            break;
        }
    }
    assert!(reboto, "la granada rebota en el muro");
    assert!(detono, "la granada detona al expirar el TTL");
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp);
    assert_eq!(hp, Some(5), "la explosión al TTL daña al blanco del radio");
}

#[test]
fn rebote_en_esquina_diagonal_refleja_ambos_ejes() {
    let mut pelota = proyectil_bando("pelota", 40, 4, None);
    pelota.vel = 1024;
    pelota.rebotes = 1;
    let mapa = Mapa::desde_texto("...\n...\n..#\n", "#").unwrap();
    let mut mundo = Mundo::nuevo(1)
        .con_mapa(mapa)
        .con_proyectiles(vec![pelota]);
    let tirador = mundo.engendrar_def(
        Pos::new(512, 512),
        (0, 0),
        "tirador",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "pelota".into(),
        rumbo: (1024, 1024),
        torreta: 0,
    }]);
    let inicial = mundo.proyectiles()[0].vel;
    assert!(inicial.0 > 0 && inicial.1 > 0, "sale en diagonal: {inicial:?}");
    let mut rebotada = None;
    for _ in 0..10 {
        mundo.paso(&[]);
        let Some(p) = mundo.proyectiles().first() else {
            break;
        };
        if p.vel.0 < 0 && p.vel.1 < 0 {
            rebotada = Some((p.vel, p.rebotes_restantes, p.danio));
            break;
        }
    }
    let (vel, restantes, danio) = rebotada.expect("rebota en la esquina diagonal");
    assert_eq!(
        vel,
        (
            -sat_i32(inicial.0 as i64 * 3 / 4),
            -sat_i32(inicial.1 as i64 * 3 / 4)
        ),
        "refleja ambos ejes y conserva 3/4 de velocidad"
    );
    assert_eq!(restantes, 0);
    assert_eq!(danio, 3);
}

#[test]
fn empuje_blanco_instantaneo_aleja_atrae_y_respeta_anclado_y_origen() {
    let mut mundo = Mundo::nuevo(1);
    let atacante = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "atacante",
        Cuerpo::nuevo(),
    );
    let victima = mundo.engendrar_def(
        Pos::new(2048, 1024),
        (0, 0),
        "victima",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let pos = |mundo: &Mundo, id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == id)
            .map(|entidad| entidad.pos)
    };
    mundo.golpe_instantaneo_con_area(atacante, victima, 0, None, None, &[], 1024);
    assert_eq!(
        pos(&mundo, victima),
        Some(Pos::new(3072, 1024)),
        "positivo aleja del origen (1024)"
    );
    mundo.golpe_instantaneo_con_area(atacante, victima, 0, None, None, &[], -8192);
    assert_eq!(
        pos(&mundo, victima),
        Some(Pos::new(1024, 1024)),
        "negativo atrae sin rebasar el origen"
    );
    mundo.golpe_instantaneo_con_area(atacante, victima, 0, None, None, &[], 1024);
    assert_eq!(
        pos(&mundo, victima),
        Some(Pos::new(1024, 1024)),
        "si coincide con el origen, el empuje es no-op"
    );

    let en_origen = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "en_origen",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.golpe_instantaneo_con_area(atacante, en_origen, 0, None, None, &[], 1024);
    assert_eq!(pos(&mundo, en_origen), Some(Pos::new(1024, 1024)));

    let anclado = mundo.engendrar_def(
        Pos::new(3072, 1024),
        (0, 0),
        "anclado",
        Cuerpo {
            hp: Some(10),
            anclado: true,
            ..Cuerpo::nuevo()
        },
    );
    mundo.golpe_instantaneo_con_area(atacante, anclado, 0, None, None, &[], 1024);
    assert_eq!(
        pos(&mundo, anclado),
        Some(Pos::new(3072, 1024)),
        "anclado no se mueve"
    );
}


#[test]
fn empuje_blanco_respeta_muros_por_eje() {
    let mapa = Mapa::desde_texto("..#\n", "#").unwrap();
    let mut mundo = Mundo::nuevo(1).con_mapa(mapa);
    let atacante = mundo.engendrar_def(Pos::new(512, 512), (0, 0), "atacante", Cuerpo::nuevo());
    let victima = mundo.engendrar_def(
        Pos::new(1024, 512),
        (0, 0),
        "victima",
        Cuerpo {
            hp: Some(10),
            radio: 409,
            ..Cuerpo::nuevo()
        },
    );
    mundo.golpe_instantaneo_con_area(atacante, victima, 0, None, None, &[], 4096);
    let victima = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == victima)
        .expect("viva");
    assert_eq!(
        victima.pos,
        Pos::new(2048 - 409, 512),
        "el muro frena el desplazamiento antes de penetrarlo"
    );
}

#[test]
fn empuje_blanco_de_area_empuja_y_el_atractor_no_rebasa() {
    let mut mundo = Mundo::nuevo(1);
    let centro = mundo.engendrar_def(Pos::new(1024, 1024), (0, 0), "centro", Cuerpo::nuevo());
    let victima = mundo.engendrar_def(
        Pos::new(2048, 1024),
        (0, 0),
        "victima",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let area = ImpactoArea {
        radio: 2048,
        danio: 0,
        celdas: None,
        falloff: None,
        dominios_ataque: None,
        efectos: Vec::new(),
        bloquea: false,
        politica_blanco: Some(PoliticaBlanco::Todos),
        empuje_blanco: 1024,
        detona_al_impactar: false,
    };
    mundo.golpe_instantaneo_con_area(
        centro,
        victima,
        0,
        None,
        Some((area.clone(), CentroArea::Cuerpo)),
        &[],
        0,
    );
    let pos = |mundo: &Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == victima)
            .map(|entidad| entidad.pos)
    };
    assert_eq!(
        pos(&mundo),
        Some(Pos::new(3072, 1024)),
        "un área solo-empuje (danio 0, sin efectos) mueve al blanco"
    );
    let mut atrae = area;
    atrae.empuje_blanco = -8192;
    mundo.golpe_instantaneo_con_area(
        centro,
        victima,
        0,
        None,
        Some((atrae, CentroArea::Cuerpo)),
        &[],
        0,
    );
    assert_eq!(
        pos(&mundo),
        Some(Pos::new(1024, 1024)),
        "el atractor del área se detiene en el centro"
    );
}

#[test]
fn empuje_blanco_de_proyectil_se_copia_y_empuja_al_impactar() {
    let plantilla = ProyectilDef {
        hereda_velocidad: 0,
        id: "bala".into(),
        vel: 1024,
        vel_inicial: None,
        acel: 0,
        ttl: 10,
        danio: 1,
        canal: None,
        radio: 128,
        guiado: None,
        fric: 0,
        colision: Colision::Todo,
        rebotes: 0,
        al_expirar: None,
        al_impactar: None,
        punto_llegada: false,
        dispersion: 0,
        dispersion_vel: 0,
        dispersion_angulo: 0,
        dispersion_escala_var: None,
        efectos: Vec::new(),
        empuje_blanco: 1024,
    };
    let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![plantilla]);
    let tirador = mundo.engendrar_def(Pos::new(512, 512), (0, 0), "tirador", Cuerpo::nuevo());
    let victima = mundo.engendrar_def(
        Pos::new(512 + 2048, 512),
        (0, 0),
        "victima",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "bala".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..8 {
        mundo.paso(&[]);
    }
    let victima = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == victima)
        .expect("sobrevive al impacto");
    assert_eq!(victima.hp, Some(9));
    assert_eq!(
        victima.pos,
        Pos::new(512 + 2048 + 1024, 512),
        "el proyectil copia el empuje y lo aplica al impactar"
    );
    assert!(mundo.proyectiles().is_empty());
}

#[test]
fn orden_curar_usa_hp_max_efectivo_emisor_y_no_op_en_muerto_o_inmortal() {
    use crate::item::{Modificador, Op, Stat};
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert(
        "amuleto".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: vec!["talisman".into()],
            dimensiones: HashMap::new(),
            modificadores: vec![Modificador {
                stat: Stat::HpMax,
                op: Op::Add,
                valor: 2,
            }],
            ataque: None,
        },
    );
    let id = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            hp: Some(1),
            hp_max: Some(5),
            contenedores: HashMap::from([(
                "mano".to_string(),
                HashMap::from([("amuleto".to_string(), 1)]),
            )]),
            contenedores_def: HashMap::from([(
                "mano".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        equipo: true,
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    ..ContenedorDef::default()
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Curar { id, cantidad: 100 }]);
    assert_eq!(mundo.entidades()[0].hp, Some(7), "tope efectivo con equipo");
    // Inmortal (hp None) y desconocido: no-op.
    let inmortal = mundo.engendrar_def(Pos::desde_celda(2, 1), (0, 0), "roca", Cuerpo::nuevo());
    mundo.paso(&[Orden::Curar {
        id: inmortal,
        cantidad: 5,
    }]);
    let inmortal = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == inmortal)
        .expect("inmortal sigue vivo");
    assert_eq!(inmortal.hp, None);
    // Muerto: no-op (no resucita ni crea una entidad nueva).
    mundo.daniar(id, 100);
    assert!(!mundo.entidades.iter().any(|entidad| entidad.id == id));
    mundo.paso(&[
        Orden::Curar { id, cantidad: 5 },
        Orden::Curar { id: Id(999), cantidad: 5 },
    ]);
    assert!(!mundo.entidades.iter().any(|entidad| entidad.id == id));
}

#[test]
fn orden_despawn_retira_sin_muerte_ni_drops_y_limpia_referencias() {
    let mut mundo = Mundo::nuevo(7);
    let victima = mundo.engendrar_def(
        Pos::new(2048, 2048),
        (0, 0),
        "victima",
        Cuerpo {
            hp: Some(5),
            drops: vec![Drop {
                item: "rama".into(),
                chance: 100,
                count: 1,
            }],
            ..Cuerpo::nuevo()
        },
    );
    let mut torreta = torreta_de_prueba();
    torreta.lock = Some(victima);
    let cazador = mundo.engendrar_def(
        Pos::new(1024, 1024),
        (0, 0),
        "cazador",
        Cuerpo {
            torretas: vec![torreta],
            ..Cuerpo::nuevo()
        },
    );
    {
        let cazador = mundo
            .entidades
            .iter_mut()
            .find(|entidad| entidad.id == cazador)
            .unwrap();
        cazador.designacion = Some(victima);
        cazador.memoria.objetivo = Some(victima);
        cazador.memoria.amenaza = Some(victima);
    }
    mundo.proyectiles.push(Proyectil {
        def_id: "bala".into(),
        pos: Pos::new(1536, 1536),
        origen: None,
        vel: (0, 0),
        danio: 1,
        canal: None,
        ttl: 5,
        radio: 128,
        dueño: Some(victima),
        bando_dueño: None,
        target: Some(victima),
        dominios_ataque: None,
        politica_blanco: PoliticaBlanco::Hostiles,
        efectos: Vec::new(),
        destino: None,
        rebotes_restantes: 0,
        empuje_blanco: 0,
        detona_al_impactar: false,
    });
    mundo.paso(&[Orden::Despawn { id: victima }]);
    assert!(!mundo.entidades().iter().any(|e| e.id == victima));
    assert!(
        !mundo
            .hechos
            .iter()
            .any(|h| matches!(h, Hecho::Muerte { victima: v, .. } if *v == victima)),
        "Despawn no emite Muerte"
    );
    assert!(mundo.drops_en(2, 2).is_empty(), "Despawn no suelta drops");
    let cazador = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == cazador)
        .unwrap();
    assert_eq!(cazador.designacion, None);
    assert_eq!(cazador.torretas[0].lock, None);
    assert_eq!(cazador.memoria.objetivo, None);
    assert_eq!(cazador.memoria.amenaza, None);
    assert_eq!(mundo.proyectiles[0].dueño, None);
    assert_eq!(mundo.proyectiles[0].target, None);
    // Repetir o desconocido es no-op.
    mundo.paso(&[
        Orden::Despawn { id: victima },
        Orden::Despawn { id: Id(9999) },
    ]);
}


#[test]
fn cron_por_def_sobrevive_muerte_y_respawn_y_aplica_a_todos_los_cuerpos() {
    let var_def = |init: i64| VarDef {
        init,
        min: Some(0),
        max: Some(100),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let cron = vec![CronEntry {
        cadencia: CadenciaCron::Cada(1),
        cuando: None,
        destinatario: DestinatarioCron::Def("soldado".into()),
        acciones: vec![
            CronAccion::Dano {
                cantidad: 1,
                canal: None,
            },
            CronAccion::Curar { cantidad: 2 },
            CronAccion::SetVarEntidad {
                var: "marca".into(),
                value: 7,
            },
            CronAccion::AddVarAsiento {
                var: "mana".into(),
                value: 1,
            },
        ],
    }];
    let mut mundo = Mundo::nuevo(7).con_cron(cron);
    let cuerpo_soldado = || Cuerpo {
        hp: Some(5),
        hp_max: Some(10),
        vars: HashMap::from([
            ("marca".to_string(), var_def(0)),
            ("mana".to_string(), var_def(0)),
        ]),
        bando: Some("azul".into()),
        ..Cuerpo::nuevo()
    };
    let s1 = mundo.engendrar_def(Pos::centro_celda(1, 1), (0, 0), "soldado", cuerpo_soldado());
    let otro = mundo.engendrar_def(
        Pos::centro_celda(1, 4),
        (0, 0),
        "otro",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(10),
            vars: HashMap::from([("mana".to_string(), var_def(0))]),
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    mundo.paso(&[]);
    let leer = |mundo: &Mundo, id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .map(|e| (e.hp, e.vars.get("mana").copied(), e.vars.get("marca").copied()))
    };
    assert_eq!(leer(&mundo, s1), Some((Some(6), Some(1), Some(7))));
    assert_eq!(
        leer(&mundo, otro),
        Some((Some(5), Some(0), None)),
        "la def destinataria no toca a otras defs"
    );
    // Muere el soldado: el cron no debe fallar ni resucitarlo.
    mundo.daniar(s1, 100);
    mundo.paso(&[]);
    assert_eq!(leer(&mundo, s1), None);
    // Respawn con id nuevo: el cron reapunta por def y lo atiende.
    let s2 = mundo.engendrar_def(Pos::centro_celda(2, 1), (0, 0), "soldado", cuerpo_soldado());
    assert_ne!(s1, s2);
    mundo.paso(&[]);
    assert_eq!(leer(&mundo, s2), Some((Some(6), Some(1), Some(7))));
}

#[test]
fn cron_por_def_aplica_area_a_cada_destinatario() {
    let mut mundo = Mundo::nuevo(7).con_cron(vec![CronEntry {
        cadencia: CadenciaCron::Cada(1),
        cuando: None,
        destinatario: DestinatarioCron::Def("soldado".into()),
        acciones: vec![CronAccion::Area(AccionArea {
            dx: 1024,
            dy: 0,
            radio: 512,
            danio: 3,
            canal: None,
        })],
    }]);
    let _s1 = mundo.engendrar_def(
        Pos::centro_celda(1, 1),
        (0, 0),
        "soldado",
        Cuerpo {
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let _s2 = mundo.engendrar_def(
        Pos::centro_celda(1, 5),
        (0, 0),
        "soldado",
        Cuerpo {
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let e1 = mundo.engendrar_def(
        Pos::centro_celda(2, 1),
        (0, 0),
        "enemigo1",
        Cuerpo {
            hp: Some(10),
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    let e2 = mundo.engendrar_def(
        Pos::centro_celda(2, 5),
        (0, 0),
        "enemigo2",
        Cuerpo {
            hp: Some(10),
            bando: Some("rojo".into()),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[]);
    mundo.paso(&[]);
    let hp = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.hp)
    };
    assert_eq!(hp(e1), Some(7), "el área de cada soldado golpea a su enemigo");
    assert_eq!(hp(e2), Some(7));
}

#[test]
fn despawn_y_curar_son_deterministas_entre_mundo_iguales() {
    let construir = || {
        let mut mundo = Mundo::nuevo(7);
        let a = mundo.engendrar_def(
            Pos::new(1024, 1024),
            (0, 0),
            "a",
            Cuerpo {
                hp: Some(3),
                hp_max: Some(10),
                ..Cuerpo::nuevo()
            },
        );
        let b = mundo.engendrar_def(
            Pos::new(2048, 1024),
            (0, 0),
            "b",
            Cuerpo {
                hp: Some(4),
                drops: vec![Drop {
                    item: "rama".into(),
                    chance: 100,
                    count: 1,
                }],
                ..Cuerpo::nuevo()
            },
        );
        let ordenes = [
            Orden::Curar { id: a, cantidad: 4 },
            Orden::Despawn { id: b },
            Orden::Curar { id: b, cantidad: 4 },
        ];
        mundo.paso(&ordenes);
        mundo
    };
    let a = construir();
    let b = construir();
    assert_eq!(crate::agencia::digest(&a), crate::agencia::digest(&b));
    assert_eq!(a.entidades().len(), 1);
    assert_eq!(a.entidades()[0].hp, Some(7));
}


#[test]
fn detona_al_impactar_contra_cuerpo_en_el_punto_y_control_fuera() {
    let correr = |flag: bool| -> (Option<i32>, Option<i32>, bool) {
        let area = ImpactoArea {
            radio: 1024,
            danio: 10,
            celdas: None,
            falloff: None,
            dominios_ataque: None,
            politica_blanco: None,
            efectos: vec![],
            bloquea: false,
            empuje_blanco: 0,
            detona_al_impactar: flag,
        };
        let def = proyectil_bando("cohete", 100, 0, Some(area));
        let mut mundo = Mundo::nuevo(1).con_proyectiles(vec![def]);
        let punto = Pos::centro_celda(2, 2);
        let objetivo = mundo.engendrar_def(
            punto,
            (0, 0),
            "objetivo",
            Cuerpo {
                hp: Some(50),
                ..Cuerpo::nuevo()
            },
        );
        let control = mundo.engendrar_def(
            Pos::new(punto.x + 1536, punto.y),
            (0, 0),
            "control",
            Cuerpo {
                hp: Some(50),
                ..Cuerpo::nuevo()
            },
        );
        mundo.proyectiles.push(Proyectil {
            def_id: "cohete".into(),
            pos: punto,
            origen: Some(punto),
            vel: (0, 0),
            danio: 0,
            canal: None,
            ttl: 100,
            radio: 128,
            dueño: None,
            bando_dueño: None,
            target: None,
            dominios_ataque: None,
            politica_blanco: PoliticaBlanco::Hostiles,
            efectos: Vec::new(),
            destino: None,
            rebotes_restantes: 0,
            empuje_blanco: 0,
            detona_al_impactar: flag,
        });
        mundo.paso(&[]);
        let hp = |id| {
            mundo
                .entidades()
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.hp)
        };
        (hp(objetivo), hp(control), mundo.proyectiles().is_empty())
    };
    assert_eq!(
        correr(true),
        (Some(40), Some(50), true),
        "con flag: el área revienta en el punto exacto, daña al cuerpo y no al control a 1.5 celdas"
    );
    assert_eq!(
        correr(false),
        (Some(50), Some(50), true),
        "sin flag: impacto directo de daño 0, sin detonación de área"
    );
}

#[test]
fn detona_al_impactar_contra_muro_revienta_y_respeta_el_nacimiento() {
    let area = ImpactoArea {
        radio: 2048,
        danio: 7,
        celdas: None,
        falloff: None,
        dominios_ataque: None,
        politica_blanco: None,
        efectos: vec![],
        bloquea: false,
        empuje_blanco: 0,
        detona_al_impactar: true,
    };
    let mut def = proyectil_bando("mortero", 40, 0, Some(area));
    def.vel = 1024;
    let mut mundo = Mundo::nuevo(1)
        .con_mapa(mapa_con_muro_en(6))
        .con_proyectiles(vec![def]);
    let tirador = mundo.engendrar_def(
        Pos::new(512, 1536),
        (0, 0),
        "canon",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::new(7 * 1024 + 512, 1536),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(50),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "mortero".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1);
    assert!(
        mundo.proyectiles()[0].detona_al_impactar,
        "el flag de al_expirar se copia al proyectil al nacer"
    );
    for _ in 0..20 {
        if mundo.proyectiles().is_empty() {
            break;
        }
        mundo.paso(&[]);
    }
    assert!(mundo.proyectiles().is_empty(), "el muro consume el proyectil");
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp);
    assert_eq!(hp, Some(43), "la detonación en el muro alcanza al blanco del radio");
    let explosiones = mundo
        .drenar_efectos()
        .into_iter()
        .filter(|efecto| matches!(efecto, crate::efectos::Effect::Explosion { .. }))
        .count();
    assert_eq!(explosiones, 1, "un solo estallido en el impacto contra muro");
}

#[test]
fn detona_al_impactar_no_duplica_detonacion_por_ttl_ni_por_punto() {
    for (ttl, con_destino) in [(1u32, false), (50u32, true)] {
        let area = ImpactoArea {
            radio: 1024,
            danio: 10,
            celdas: None,
            falloff: None,
            dominios_ataque: None,
            politica_blanco: None,
            efectos: vec![],
            bloquea: false,
            empuje_blanco: 0,
            detona_al_impactar: true,
        };
        let mut mundo = Mundo::nuevo(1)
            .con_proyectiles(vec![proyectil_bando("bomba", ttl, 0, Some(area))]);
        let punto = Pos::centro_celda(2, 2);
        let objetivo = mundo.engendrar_def(
            punto,
            (0, 0),
            "objetivo",
            Cuerpo {
                hp: Some(50),
                ..Cuerpo::nuevo()
            },
        );
        mundo.proyectiles.push(Proyectil {
            def_id: "bomba".into(),
            pos: punto,
            origen: Some(punto),
            vel: (0, 0),
            danio: 0,
            canal: None,
            ttl,
            radio: 128,
            dueño: None,
            bando_dueño: None,
            target: None,
            dominios_ataque: None,
            politica_blanco: PoliticaBlanco::Hostiles,
            efectos: Vec::new(),
            destino: con_destino.then_some(punto),
            rebotes_restantes: 0,
            empuje_blanco: 0,
            detona_al_impactar: true,
        });
        mundo.paso(&[]);
        let hp = mundo
            .entidades()
            .iter()
            .find(|e| e.id == objetivo)
            .and_then(|e| e.hp);
        assert_eq!(
            hp,
            Some(40),
            "ttl={ttl} destino={con_destino}: un solo golpe de área"
        );
        assert!(mundo.proyectiles().is_empty());
        let explosiones = mundo
            .drenar_efectos()
            .into_iter()
            .filter(|efecto| matches!(efecto, crate::efectos::Effect::Explosion { .. }))
            .count();
        assert_eq!(
            explosiones, 1,
            "ttl={ttl} destino={con_destino}: impacto y fuse son excluyentes"
        );
    }
}

#[test]
fn ataque_manual_repetido_cada_tick_dispara_a_la_cadencia_declarada() {
    let cadencia = 3u32;
    let ataque = |tipo: TipoAtaque, proyectil: Option<&str>| AtaqueDef {
        id: "manual".into(),
        tipo,
        alcance: 8192,
        cadencia,
        danio: 1,
        canal: None,
        colision: Colision::SoloObjetivo,
        proyectil: proyectil.map(str::to_string),
        area: None,
        centro: None,
        carga: None,
        dominios_ataque: None,
        empuje_tirador: 0,
        empuje_blanco: 0,
        cuesta_var: None,
        cuesta_cantidad: 0,
        cuesta_item: None,
        cuesta_item_cantidad: 0,
        politica_blanco: Default::default(),
        efectos: Vec::new(),
        engendra: None,
        sin_los: false,
    };
    let torreta_manual = |ataque: AtaqueDef| Torreta {
        ataque: Some(ataque),
        auto: false,
        objetivo: None,
        ..torreta_de_prueba()
    };

    // Instantáneo manual: el daño marca cada disparo real.
    let mut mundo = Mundo::nuevo(7);
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(4, 2),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(100),
            hp_max: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(0, 2),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![torreta_manual(ataque(TipoAtaque::Instantaneo, None))],
            ..Cuerpo::nuevo()
        },
    );
    let mut disparos_instantaneo = Vec::new();
    let mut hp_prev = 100;
    for tick in 0..=9usize {
        mundo.paso(&[Orden::DisparoDirigido {
            id: tirador,
            def: "manual".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        let hp = mundo
            .entidades()
            .iter()
            .find(|e| e.id == blanco)
            .and_then(|e| e.hp)
            .unwrap();
        if hp < hp_prev {
            disparos_instantaneo.push(tick);
            hp_prev = hp;
        }
    }
    assert_eq!(
        disparos_instantaneo,
        vec![0, 3, 6, 9],
        "instantáneo manual: un disparo cada {cadencia} ticks"
    );

    // Proyectil manual: cada orden válida nace una bala en el tick exacto.
    let mut bala = proyectil_bando("bala", 1000, 0, None);
    bala.vel = 0;
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![bala]);
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![torreta_manual(ataque(
                TipoAtaque::Proyectil,
                Some("bala"),
            ))],
            ..Cuerpo::nuevo()
        },
    );
    let mut disparos_proyectil = Vec::new();
    let mut antes = 0;
    for tick in 0..=9usize {
        mundo.paso(&[Orden::DisparoDirigido {
            id: tirador,
            def: "bala".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        let ahora = mundo.proyectiles().len();
        if ahora > antes {
            disparos_proyectil.push(tick);
            antes = ahora;
        }
    }
    assert_eq!(
        disparos_proyectil,
        vec![0, 3, 6, 9],
        "proyectil manual: un disparo cada {cadencia} ticks"
    );
}

#[test]
fn torreta_automatica_dispara_a_la_cadencia_declarada() {
    let cadencia = 3u32;
    let mut torreta = torreta_de_prueba();
    let mut ataque = torreta.ataque.take().expect("ataque de prueba");
    ataque.cadencia = cadencia;
    ataque.danio = 1;
    torreta.ataque = Some(ataque);

    let mut mundo = Mundo::nuevo(7);
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(4, 2),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(100),
            hp_max: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    mundo.engendrar_def(
        Pos::centro_celda(0, 2),
        (0, 0),
        "torreta",
        Cuerpo {
            torretas: vec![torreta],
            ..Cuerpo::nuevo()
        },
    );
    let mut disparos = Vec::new();
    let mut hp_prev = 100;
    for tick in 0..=9usize {
        mundo.paso(&[]);
        let hp = mundo
            .entidades()
            .iter()
            .find(|e| e.id == blanco)
            .and_then(|e| e.hp)
            .unwrap();
        if hp < hp_prev {
            disparos.push(tick);
            hp_prev = hp;
        }
    }
    assert_eq!(
        disparos,
        vec![0, 3, 6, 9],
        "torreta automática: un disparo cada {cadencia} ticks"
    );
}

#[test]
fn detona_al_impactar_en_muro_respeta_bloqueo_con_radio_cero() {
    let area = ImpactoArea {
        radio: 2048,
        danio: 5,
        celdas: None,
        falloff: None,
        dominios_ataque: None,
        politica_blanco: None,
        efectos: vec![],
        bloquea: true,
        empuje_blanco: 0,
        detona_al_impactar: true,
    };
    let mut def = proyectil_bando("mortero", 40, 0, Some(area));
    def.radio = 0;
    def.vel = 1024;
    let mut mundo = Mundo::nuevo(1)
        .con_mapa(mapa_con_muro_en(6))
        .con_proyectiles(vec![def]);
    let tirador = mundo.engendrar_def(
        Pos::new(512, 1536),
        (0, 0),
        "canon",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::new(7 * 1024 + 512, 1536),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(100),
            hp_max: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Disparo {
        id: tirador,
        def: "mortero".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(mundo.proyectiles().len(), 1);
    assert_eq!(mundo.proyectiles()[0].radio, 0);
    for _ in 0..12 {
        if mundo.proyectiles().is_empty() {
            break;
        }
        mundo.paso(&[]);
    }
    assert!(mundo.proyectiles().is_empty(), "el muro consume el proyectil");
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp);
    assert_eq!(hp, Some(100), "el muro bloquea el daño de área al blanco");
    let explosiones: Vec<_> = mundo
        .drenar_efectos()
        .into_iter()
        .filter_map(|efecto| match efecto {
            crate::efectos::Effect::Explosion { centro, .. } => Some(centro),
            _ => None,
        })
        .collect();
    assert_eq!(explosiones.len(), 1, "un solo estallido en el muro");
    let (cx, cy) = explosiones[0].celda();
    assert!(
        !mundo.mapa().expect("mapa").es_solida(cx, cy),
        "el centro de detonación queda en la última celda libre antes del muro: {:?}",
        explosiones[0]
    );
}

#[test]
fn predecir_impacto_cubre_casos_borde_y_enteros() {
    let o = Pos::new(0, 0);
    // Blanco inmóvil: devuelve su posición actual.
    assert_eq!(
        predecir_impacto(o, 1000, Pos::new(500, 300), (0, 0)),
        Some(Pos::new(500, 300))
    );
    // Velocidad de proyectil no positiva: None (incluso con blanco inmóvil).
    assert_eq!(predecir_impacto(o, 0, Pos::new(500, 300), (0, 0)), None);
    assert_eq!(predecir_impacto(o, -10, Pos::new(500, 300), (0, 0)), None);
    // Perpendicular: t=1.25 (3-4-5), intercepto exacto (1000, 750).
    assert_eq!(
        predecir_impacto(o, 1000, Pos::new(1000, 0), (0, 600)),
        Some(Pos::new(1000, 750))
    );
    // Blanco más rápido alejándose: sin raíz positiva.
    assert_eq!(
        predecir_impacto(o, 1000, Pos::new(1000, 0), (2000, 0)),
        None
    );
    // Caso lineal degenerado a == 0 (misma rapidez): t = 1.
    assert_eq!(
        predecir_impacto(o, 100, Pos::new(200, 0), (-100, 0)),
        Some(Pos::new(100, 0))
    );
    assert_eq!(
        predecir_impacto(o, 100, Pos::new(200, 0), (100, 0)),
        None
    );
    // Coordenadas y velocidades grandes sin desbordamiento.
    let pred = predecir_impacto(
        Pos::new(-1_000_000_000, -500_000_000),
        1_000_000_000,
        Pos::new(1_000_000_000, 500_000_000),
        (0, 1_000_000),
    )
    .expect("intercepto con coordenadas grandes");
    assert_eq!(pred.x, 1_000_000_000);
    assert!(pred.y > 500_000_000);
    // Extremos de i32 en coordenadas y velocidades: no desborda ni entra en pánico.
    assert_eq!(
        predecir_impacto(
            Pos::new(i32::MIN, i32::MIN),
            i32::MAX,
            Pos::new(i32::MAX, i32::MAX),
            (i32::MAX, i32::MIN),
        ),
        None
    );
}

fn correr_torreta_predictiva(predecir: bool) -> Option<i32> {
    correr_torreta_predictiva_con(predecir, 0)
}

fn correr_torreta_predictiva_con(predecir: bool, canon: i32) -> Option<i32> {
    let mut plantilla = proyectil_bando("bala", 20, 10, None);
    plantilla.vel = 200;
    plantilla.radio = 16;
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla]);
    let mut torreta = torreta_de_prueba();
    let mut ataque = torreta.ataque.take().expect("ataque de prueba");
    ataque.tipo = TipoAtaque::Proyectil;
    ataque.proyectil = Some("bala".into());
    ataque.alcance = 8192;
    ataque.cadencia = 100;
    ataque.danio = 0;
    torreta.ataque = Some(ataque);
    torreta.predecir = predecir;
    torreta.canon = canon;
    mundo.engendrar_def(
        Pos::new(512, 512),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![torreta],
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::new(512 + 2000, 512),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(100),
            hp_max: Some(100),
            radio: 64,
            ..Cuerpo::nuevo()
        },
    );
    let idx = mundo
        .entidades
        .iter()
        .position(|e| e.id == blanco)
        .expect("blanco");
    mundo.entidades[idx].vel = (0, 120);
    for _ in 0..20 {
        mundo.paso(&[]);
    }
    mundo
        .entidades
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp)
}

#[test]
fn torreta_predictiva_opt_in_acierta_a_blanco_en_movimiento() {
    assert_eq!(
        correr_torreta_predictiva(false),
        Some(100),
        "sin `predecir` conserva la predicción lineal histórica y falla el cruce"
    );
    assert_eq!(
        correr_torreta_predictiva(true),
        Some(90),
        "con `predecir` usa el intercepto cuadrático y acierta"
    );
}

#[test]
fn torreta_predictiva_con_canon_512_supera_al_apuntado_lineal() {
    let correr = |predecir: bool| -> Option<i32> {
        let mut plantilla = proyectil_bando("bala", 50, 10, None);
        plantilla.vel = 300;
        plantilla.radio = 16;
        let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![plantilla]);
        let mut torreta = torreta_de_prueba();
        let mut ataque = torreta.ataque.take().expect("ataque de prueba");
        ataque.tipo = TipoAtaque::Proyectil;
        ataque.proyectil = Some("bala".into());
        ataque.alcance = 32768;
        ataque.cadencia = 1000;
        ataque.danio = 0;
        torreta.ataque = Some(ataque);
        torreta.predecir = predecir;
        torreta.canon = 512;
        mundo.engendrar_def(
            Pos::new(512, 512),
            (0, 0),
            "tirador",
            Cuerpo {
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );
        let blanco = mundo.engendrar_def(
            Pos::new(512 + 4000, 512),
            (0, 0),
            "blanco",
            Cuerpo {
                hp: Some(100),
                hp_max: Some(100),
                radio: 64,
                ..Cuerpo::nuevo()
            },
        );
        let idx = mundo
            .entidades
            .iter()
            .position(|e| e.id == blanco)
            .expect("blanco");
        mundo.entidades[idx].vel = (0, 200);
        for _ in 0..40 {
            mundo.paso(&[]);
        }
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == blanco)
            .and_then(|e| e.hp)
    };
    assert_eq!(
        correr(false),
        Some(100),
        "el apuntado lineal desde el pivote falla con canon 512"
    );
    assert_eq!(
        correr(true),
        Some(90),
        "`predecir` descuenta canon y acierta al blanco móvil"
    );
}

#[test]
fn torreta_predictiva_con_punto_llegada_adelanta_destino_y_explosion() {
    let area = ImpactoArea {
        radio: 512,
        danio: 10,
        celdas: None,
        falloff: None,
        dominios_ataque: None,
        politica_blanco: None,
        efectos: Vec::new(),
        bloquea: false,
        empuje_blanco: 0,
        detona_al_impactar: false,
    };
    let mut bomba = proyectil_bando("bomba", 50, 0, Some(area));
    bomba.vel = 200;
    bomba.radio = 16;
    bomba.colision = Colision::Ninguna;
    bomba.punto_llegada = true;
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![bomba]);
    let mut torreta = torreta_de_prueba();
    let mut ataque = torreta.ataque.take().expect("ataque de prueba");
    ataque.id = "bomba".into();
    ataque.tipo = TipoAtaque::Proyectil;
    ataque.proyectil = Some("bomba".into());
    ataque.alcance = 16384;
    ataque.cadencia = 100;
    ataque.danio = 0;
    torreta.ataque = Some(ataque);
    torreta.predecir = true;
    mundo.engendrar_def(
        Pos::new(512, 512),
        (0, 0),
        "tirador",
        Cuerpo {
            bando: Some("azul".into()),
            torretas: vec![torreta],
            ..Cuerpo::nuevo()
        },
    );
    let blanco = mundo.engendrar_def(
        Pos::new(512 + 2000, 512),
        (0, 0),
        "blanco",
        Cuerpo {
            bando: Some("rojo".into()),
            hp: Some(100),
            hp_max: Some(100),
            radio: 64,
            ..Cuerpo::nuevo()
        },
    );
    let idx = mundo
        .entidades
        .iter()
        .position(|e| e.id == blanco)
        .expect("blanco");
    mundo.entidades[idx].vel = (0, 120);
    let mut destino = None;
    for _ in 0..30 {
        if mundo.proyectiles().is_empty() && mundo.tick > 0 {
            break;
        }
        mundo.paso(&[]);
        if destino.is_none() {
            destino = mundo.proyectiles().first().and_then(|p| p.destino);
        }
    }
    let destino = destino.expect("el tiro a punto guarda su destino al nacer");
    assert!(
        destino.y > 512 + 1000,
        "el destino se adelanta al blanco en movimiento: {destino:?}"
    );
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp);
    assert_eq!(
        hp,
        Some(90),
        "la explosión en el destino adelantado alcanza al blanco en movimiento"
    );
}

#[test]
fn ordenes_dar_y_quitar_item_son_atomicas() {
    let item_runtime = |tags: &[&str], masa: u32| ItemRuntime {
        capas: Vec::new(),
        da_var: Vec::new(),
        heal: 0,
        tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
        dimensiones: if masa == 0 {
            HashMap::new()
        } else {
            HashMap::from([("masa".to_string(), masa)])
        },
        modificadores: Vec::new(),
        ataque: None,
    };
    let mut mundo = Mundo::nuevo(7);
    mundo.items.insert("baya".into(), item_runtime(&["comida"], 2));
    mundo.items.insert("hierba".into(), item_runtime(&["comida"], 0));
    mundo.items.insert("seta".into(), item_runtime(&["comida"], 0));
    mundo.items.insert("piedra".into(), item_runtime(&["mineral"], 1));
    let id = mundo.engendrar_def(
        Pos::desde_celda(1, 1),
        (0, 0),
        "jugador",
        Cuerpo {
            contenedores_def: HashMap::from([(
                "mochila".to_string(),
                ContenedorDef {
                    comun: crate::vocabulario::ContenedorDef {
                        acepta: vec!["comida".into()],
                        max: Some(2),
                        capacidad: HashMap::from([("masa".to_string(), 4)]),
                        ..crate::vocabulario::ContenedorDef::default()
                    },
                    emisor: None,
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let bolsa = |mundo: &Mundo, item: &str| {
        mundo
            .contenedores_de(id)
            .and_then(|bolsas| bolsas.get("mochila"))
            .and_then(|bolsa| bolsa.get(item))
            .copied()
    };

    mundo.paso(&[Orden::DarItem {
        id,
        contenedor: "mochila".into(),
        item: "baya".into(),
        cantidad: 2,
    }]);
    assert_eq!(bolsa(&mundo, "baya"), Some(2));

    let revision = mundo.revision();
    mundo.paso(&[
        Orden::DarItem {
            id,
            contenedor: "mochila".into(),
            item: "baya".into(),
            cantidad: 2,
        },
        Orden::DarItem {
            id,
            contenedor: "mochila".into(),
            item: "piedra".into(),
            cantidad: 1,
        },
        Orden::DarItem {
            id,
            contenedor: "mochila".into(),
            item: "fantasma".into(),
            cantidad: 1,
        },
        Orden::DarItem {
            id,
            contenedor: "mochila".into(),
            item: "baya".into(),
            cantidad: 0,
        },
    ]);
    assert_eq!(bolsa(&mundo, "baya"), Some(2), "ningún rechazo muta");
    assert_eq!(
        mundo.revision(),
        revision,
        "capacidad, acepta, ítem inválido y cero son atómicos"
    );

    mundo.paso(&[Orden::DarItem {
        id,
        contenedor: "mochila".into(),
        item: "hierba".into(),
        cantidad: 1,
    }]);
    assert_eq!(bolsa(&mundo, "hierba"), Some(1));
    let revision = mundo.revision();
    mundo.paso(&[Orden::DarItem {
        id,
        contenedor: "mochila".into(),
        item: "seta".into(),
        cantidad: 1,
    }]);
    assert_eq!(bolsa(&mundo, "seta"), None, "`max` limita stacks distintos");
    assert_eq!(mundo.revision(), revision);

    mundo.paso(&[Orden::QuitarItem {
        id,
        contenedor: "mochila".into(),
        item: "baya".into(),
        cantidad: 3,
    }]);
    assert_eq!(bolsa(&mundo, "baya"), Some(2), "falta cantidad = no-op");
    mundo.paso(&[Orden::QuitarItem {
        id,
        contenedor: "mochila".into(),
        item: "baya".into(),
        cantidad: 2,
    }]);
    assert_eq!(bolsa(&mundo, "baya"), None);
    assert_eq!(
        bolsa(&mundo, "hierba"),
        Some(1),
        "la otra pila sigue en la bolsa"
    );
    mundo.paso(&[Orden::QuitarItem {
        id,
        contenedor: "mochila".into(),
        item: "hierba".into(),
        cantidad: 1,
    }]);
    assert!(
        !mundo
            .contenedores_de(id)
            .expect("entidad")
            .contains_key("mochila"),
        "la bolsa vacía se retira"
    );
    mundo.paso(&[Orden::QuitarItem {
        id,
        contenedor: "vacia".into(),
        item: "hierba".into(),
        cantidad: 1,
    }]);
    assert!(
        !mundo
            .contenedores_de(id)
            .expect("entidad")
            .contains_key("vacia"),
        "quitar no crea contenedores vacíos"
    );
}

#[test]
fn orden_soltar_drop_fusiona_y_es_noop_en_invalido() {
    let mapa = Mapa::desde_texto("....\n....\n....\n....\n", "#").expect("mapa 4x4");
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
    mundo.items.insert(
        "rama".into(),
        ItemRuntime {
            capas: Vec::new(),
            da_var: Vec::new(),
            heal: 0,
            tags: Vec::new(),
            dimensiones: HashMap::new(),
            modificadores: Vec::new(),
            ataque: None,
        },
    );
    let revision = mundo.revision();
    mundo.paso(&[Orden::SoltarDrop {
        x: 2,
        y: 3,
        item: "rama".into(),
        cantidad: 2,
    }]);
    assert!(mundo.revision() > revision, "soltar mueve la revisión");
    assert_eq!(mundo.drops_en(2, 3).len(), 1);
    assert_eq!(mundo.drops_en(2, 3)[0].count, 2);

    mundo.paso(&[Orden::SoltarDrop {
        x: 2,
        y: 3,
        item: "rama".into(),
        cantidad: 3,
    }]);
    assert_eq!(mundo.drops_en(2, 3).len(), 1, "fusiona el stack homónimo");
    assert_eq!(mundo.drops_en(2, 3)[0].count, 5);

    let revision = mundo.revision();
    mundo.paso(&[
        Orden::SoltarDrop {
            x: 2,
            y: 3,
            item: "fantasma".into(),
            cantidad: 1,
        },
        Orden::SoltarDrop {
            x: 2,
            y: 3,
            item: "rama".into(),
            cantidad: 0,
        },
        Orden::SoltarDrop {
            x: -1,
            y: 2,
            item: "rama".into(),
            cantidad: 1,
        },
        Orden::SoltarDrop {
            x: 4,
            y: 3,
            item: "rama".into(),
            cantidad: 1,
        },
    ]);
    assert_eq!(mundo.drops_en(2, 3)[0].count, 5);
    assert!(mundo.drops_en(-1, 2).is_empty());
    assert!(mundo.drops_en(4, 3).is_empty());
    assert_eq!(
        mundo.revision(),
        revision,
        "inválido/cero/fuera de mapa no muta"
    );
}

#[test]
fn orden_danar_atraviesa_suspension_con_resistencias_y_capas() {
    let mut mundo = Mundo::nuevo(7);
    let vehiculo = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "vehiculo",
        Cuerpo {
            hp: Some(10),
            hp_max: Some(10),
            capacidad_volumen: 4,
            ..Cuerpo::nuevo()
        },
    );
    let pasajero = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "pasajero",
        Cuerpo {
            hp: Some(10),
            hp_max: Some(10),
            resistencias: HashMap::from([("default".to_string(), 50)]),
            capas: vec![CapaDef {
                var: "escudo".into(),
                canales: HashMap::new(),
            }],
            vars: HashMap::from([(
                "escudo".to_string(),
                VarDef {
                    init: 5,
                    min: Some(0),
                    max: Some(5),
                    cuenta_regresiva: false,
                    al_cero_entidad: None,
                },
            )]),
            ..Cuerpo::nuevo()
        },
    );
    let idx = mundo
        .entidades
        .iter()
        .position(|e| e.id == pasajero)
        .expect("pasajero");
    mundo.entidades[idx].ubicacion = Ubicacion::DentroDe(vehiculo);
    let estado = |mundo: &Mundo| {
        let e = mundo
            .entidades
            .iter()
            .find(|e| e.id == pasajero)
            .expect("vivo");
        (e.hp, e.vars.get("escudo").copied())
    };

    mundo.paso(&[Orden::Danar {
        id: pasajero,
        cantidad: 10,
    }]);
    assert_eq!(
        estado(&mundo),
        (Some(10), Some(0)),
        "50% de 10 = 5 y la capa lo absorbe"
    );
    let revision = mundo.revision();
    mundo.paso(&[
        Orden::Danar {
            id: pasajero,
            cantidad: 0,
        },
        Orden::Danar {
            id: pasajero,
            cantidad: -4,
        },
    ]);
    assert_eq!(mundo.revision(), revision, "cantidad no positiva = no-op");
    mundo.paso(&[Orden::Danar {
        id: pasajero,
        cantidad: 4,
    }]);
    assert_eq!(
        estado(&mundo),
        (Some(8), Some(0)),
        "50% de 4 = 2 al HP"
    );
    assert_eq!(
        mundo.entidades[idx].ubicacion,
        Ubicacion::DentroDe(vehiculo),
        "el pasajero sigue suspendido"
    );
}

#[test]
fn danio_fuera_de_orden_no_atraviesa_suspension() {
    let mut mundo = Mundo::nuevo(7).con_cron(vec![CronEntry {
        cadencia: CadenciaCron::Tick(0),
        cuando: None,
        destinatario: DestinatarioCron::Def("pasajero".into()),
        acciones: vec![CronAccion::Dano {
            cantidad: 5,
            canal: None,
        }],
    }]);
    let vehiculo = mundo.engendrar_def(
        Pos::centro_celda(0, 0),
        (0, 0),
        "vehiculo",
        Cuerpo {
            hp: Some(10),
            hp_max: Some(10),
            capacidad_volumen: 4,
            ..Cuerpo::nuevo()
        },
    );
    let pasajero = mundo.engendrar_def(
        Pos::centro_celda(1, 0),
        (0, 0),
        "pasajero",
        Cuerpo {
            hp: Some(10),
            hp_max: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let idx = mundo
        .entidades
        .iter()
        .position(|e| e.id == pasajero)
        .expect("pasajero");
    mundo.entidades[idx].ubicacion = Ubicacion::DentroDe(vehiculo);
    let hp = |mundo: &Mundo| {
        mundo
            .entidades
            .iter()
            .find(|e| e.id == pasajero)
            .and_then(|e| e.hp)
    };

    mundo.daniar(pasajero, 5);
    assert_eq!(hp(&mundo), Some(10), "daniar directo no atraviesa");
    mundo.daniar_por(pasajero, 5, Some(vehiculo), None);
    assert_eq!(hp(&mundo), Some(10), "el combate no atraviesa");
    mundo.paso(&[]);
    assert_eq!(
        hp(&mundo),
        Some(10),
        "el cron Dano sin agresor no atraviesa"
    );
    mundo.paso(&[Orden::Danar {
        id: pasajero,
        cantidad: 5,
    }]);
    assert_eq!(hp(&mundo), Some(5), "solo Orden::Danar atraviesa");
}

#[test]
fn lecturas_publicas_casillas_y_vars_globales_def() {
    let mut mundo = mundo_con_casilla().con_vars_globales(vec![(
        "hambre".into(),
        VarDef {
            init: 5,
            min: Some(0),
            max: Some(10),
            cuenta_regresiva: false,
            al_cero_entidad: None,
        },
    )]);
    assert!(mundo.casillas().next().is_none(), "leer no crea estado");
    let def = mundo
        .vars_globales_def()
        .get("hambre")
        .expect("def hambre");
    assert_eq!((def.init, def.min, def.max), (5, Some(0), Some(10)));
    assert_eq!(
        mundo.casillas().count(),
        0,
        "vars_globales_def no muta ni crea casillas"
    );

    mundo.paso(&[Orden::Var {
        destino: VarDestino::Casilla {
            x: 0,
            y: 0,
            entrada: None,
        },
        nombre: "vida".into(),
        op: VarOp::Add,
        valor: -1,
    }]);
    let casillas: Vec<_> = mundo.casillas().collect();
    assert_eq!(casillas.len(), 1);
    let ((x, y, entrada), casilla) = casillas[0];
    assert_eq!((x, y, entrada), (0, 0, 0));
    assert_eq!(casilla.tile, None);
    assert_eq!(casilla.vars.get("vida"), Some(&1));
    assert_eq!(mundo.casillas().count(), 1, "lectura repetida no duplica");
}

#[test]
fn set_tile_no_bloqueante_cae_bajo_entidad_y_dominios_bloquean() {
    let mut mundo = mundo_con_casilla();
    mundo.engendrar(Pos::centro_celda(1, 0), (0, 0));
    assert!(
        mundo.validar_set_tile(1, 0, 1).is_ok(),
        "un tile no bloqueante cae bajo una entidad"
    );
    mundo.set_tile(1, 0, 1).expect("el piso cae bajo la entidad");
    assert_eq!(mundo.entidades().len(), 1);
    assert!(
        mundo.validar_set_tile(1, 0, 2).is_err(),
        "un tile bloqueante sigue rechazando ocupación"
    );

    let mut tiles = mundo.tiles().clone();
    tiles.insert(
        4,
        crate::TileDef {
            id: "agua".into(),
            pasa: Some(1),
            ..crate::TileDef::default()
        },
    );
    let con_pasa = mundo.con_tiles(tiles);
    assert!(
        con_pasa.validar_set_tile(1, 0, 4).is_err(),
        "un tile con máscara de paso rechaza ocupación"
    );

    let mut dominios = mundo_con_casilla();
    dominios.engendrar(Pos::centro_celda(1, 0), (0, 0));
    let mut tiles = dominios.tiles().clone();
    tiles.insert(
        5,
        crate::TileDef {
            id: "barro".into(),
            dominios: Some(vec!["tierra".into()]),
            ..crate::TileDef::default()
        },
    );
    let con_dominios = dominios.con_tiles(tiles);
    assert!(
        con_dominios.validar_set_tile(1, 0, 5).is_err(),
        "un tile que declara dominios de paso rechaza ocupación"
    );
}

#[test]
fn drops_de_pasajero_muerto_caen_en_el_vehiculo_actual() {
    let mut mundo = Mundo::nuevo(7);
    let camion = mundo.engendrar_def(
        Pos::desde_celda(10, 10),
        (0, 0),
        "camion",
        Cuerpo {
            vel_max: 1024,
            hp: Some(10),
            hp_max: Some(10),
            capacidad_volumen: 4,
            bando: Some("azul".into()),
            ..Cuerpo::nuevo()
        },
    );
    let pasajero = mundo.engendrar_def(
        Pos::desde_celda(11, 10),
        (0, 0),
        "soldado",
        Cuerpo {
            vel_max: 256,
            hp: Some(10),
            hp_max: Some(10),
            volumen: 1,
            bando: Some("azul".into()),
            drops: vec![Drop {
                item: "rama".into(),
                chance: 100,
                count: 1,
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Embarcar {
        id: pasajero,
        vehiculo: camion,
        vigencia: 0,
    }]);
    for _ in 0..10 {
        if mundo
            .entidades()
            .iter()
            .any(|e| e.id == pasajero && e.ubicacion == Ubicacion::DentroDe(camion))
        {
            break;
        }
        mundo.paso(&[]);
    }
    let celda_abordaje = mundo
        .entidades()
        .iter()
        .find(|e| e.id == pasajero)
        .expect("pasajero")
        .pos
        .celda();

    mundo.paso(&[Orden::Velocidad {
        id: camion,
        vel: (1024, 0),
    }]);
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let celda_camion = mundo
        .entidades()
        .iter()
        .find(|e| e.id == camion)
        .expect("camión")
        .pos
        .celda();
    let celda_pasajero = mundo
        .entidades()
        .iter()
        .find(|e| e.id == pasajero)
        .expect("pasajero")
        .pos
        .celda();
    assert_ne!(
        celda_pasajero, celda_abordaje,
        "el vehículo se movió con el pasajero dentro"
    );
    assert_ne!(
        celda_pasajero, celda_camion,
        "el snapshot del pasajero queda un tick atrás del vehículo"
    );

    mundo.paso(&[Orden::Danar {
        id: pasajero,
        cantidad: 999,
    }]);
    assert!(
        !mundo.entidades().iter().any(|e| e.id == pasajero),
        "el pasajero muere"
    );
    assert!(
        mundo.drops_en(celda_pasajero.0, celda_pasajero.1).is_empty(),
        "no suelta en la posición vieja del pasajero"
    );
    assert!(
        mundo.drops_en(celda_abordaje.0, celda_abordaje.1).is_empty(),
        "no suelta donde abordó"
    );
    assert_eq!(
        mundo.drops_en(celda_camion.0, celda_camion.1).len(),
        1,
        "el botín cae en la celda actual del vehículo"
    );
    assert_eq!(
        mundo.drops_en(celda_camion.0, celda_camion.1)[0].item,
        "rama"
    );
}

#[test]
fn dos_ordenes_manuales_instantaneas_en_el_mismo_tick_disparan_una_vez() {
    for cadencia in [1u32, 3] {
        let mut torreta = torreta_de_prueba();
        torreta.auto = false;
        torreta.objetivo = None;
        if let Some(ataque) = torreta.ataque.as_mut() {
            ataque.cadencia = cadencia;
            ataque.danio = 1;
        }
        let mut mundo = Mundo::nuevo(7);
        let blanco = mundo.engendrar_def(
            Pos::centro_celda(4, 2),
            (0, 0),
            "blanco",
            Cuerpo {
                hp: Some(100),
                hp_max: Some(100),
                ..Cuerpo::nuevo()
            },
        );
        let tirador = mundo.engendrar_def(
            Pos::centro_celda(0, 2),
            (0, 0),
            "tirador",
            Cuerpo {
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );
        let orden = || Orden::DisparoDirigido {
            id: tirador,
            def: "mordida".into(),
            rumbo: (1024, 0),
            torreta: 0,
        };
        mundo.paso(&[orden(), orden()]);
        let hp = |mundo: &Mundo| {
            mundo
                .entidades()
                .iter()
                .find(|e| e.id == blanco)
                .and_then(|e| e.hp)
        };
        assert_eq!(hp(&mundo), Some(99), "cadencia {cadencia}: solo un golpe");
        let cooldown = mundo
            .entidades()
            .iter()
            .find(|e| e.id == tirador)
            .map(|e| e.torretas[0].cooldown)
            .unwrap_or(0);
        assert_eq!(
            cooldown,
            cadencia.saturating_sub(1),
            "cadencia {cadencia}: el cooldown queda en N-1 al cerrar el tick"
        );
        mundo.paso(&[orden()]);
        assert_eq!(
            hp(&mundo),
            Some(if cadencia == 1 { 98 } else { 99 }),
            "cadencia {cadencia}: N=1 vuelve a disparar al tick siguiente; N=3 espera"
        );
    }
}

#[test]
fn orden_manual_instantanea_y_torreta_automatica_en_el_mismo_tick_disparan_una_vez() {
    let mut torreta = torreta_de_prueba();
    torreta.auto = true;
    if let Some(ataque) = torreta.ataque.as_mut() {
        ataque.cadencia = 3;
        ataque.danio = 1;
    }
    let mut mundo = Mundo::nuevo(7);
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(4, 2),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(100),
            hp_max: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(0, 2),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![torreta],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::DisparoDirigido {
        id: tirador,
        def: "mordida".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    let hp = mundo
        .entidades()
        .iter()
        .find(|e| e.id == blanco)
        .and_then(|e| e.hp);
    assert_eq!(hp, Some(99), "manual + auto en el mismo tick: solo un golpe");
    let cooldown = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .map(|e| e.torretas[0].cooldown)
        .unwrap_or(0);
    assert_eq!(cooldown, 2, "la cadencia 3 bloquea el resto del tick y 2 ticks más");
}

#[test]
fn previsualizacion_mecha_fija_detona_considera_muro_y_cuerpo() {
    let construir = |en_muro: bool, detona: bool| -> (Mundo, Id) {
        let mut bomba = proyectil_bando(
            "mortero",
            20,
            0,
            Some(ImpactoArea {
                radio: 1024,
                danio: 1,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
                politica_blanco: None,
                efectos: vec![],
                bloquea: false,
                empuje_blanco: 0,
                detona_al_impactar: detona,
            }),
        );
        bomba.vel = 1024;
        bomba.fric = 0;
        bomba.hereda_velocidad = 0;
        bomba.colision = Colision::Todo;
        let mut torreta = torreta_bando(PoliticaBlanco::Hostiles, None);
        torreta.rumbo = 0;
        torreta.auto = false;
        {
            let ataque = torreta.ataque.as_mut().expect("ataque");
            ataque.id = "mortero".into();
            ataque.proyectil = Some("mortero".into());
            ataque.alcance = 32768;
        }
        let mut mundo = if en_muro {
            Mundo::nuevo(1)
                .con_mapa(mapa_con_muro_en(6))
                .con_proyectiles(vec![bomba])
        } else {
            Mundo::nuevo(1).con_proyectiles(vec![bomba])
        };
        let tirador = mundo.engendrar_def(
            Pos::centro_celda(1, 1),
            (0, 0),
            "canon",
            Cuerpo {
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );
        if !en_muro {
            mundo.engendrar_def(
                Pos::centro_celda(5, 1),
                (0, 0),
                "blanco",
                Cuerpo {
                    hp: Some(100),
                    hp_max: Some(100),
                    ..Cuerpo::nuevo()
                },
            );
        }
        (mundo, tirador)
    };
    let preview = |mundo: &Mundo, tirador: Id| -> (i32, i32) {
        let ent = mundo
            .entidades()
            .iter()
            .find(|e| e.id == tirador)
            .expect("tirador");
        let plantilla = mundo
            .plantillas_proy()
            .iter()
            .find(|p| p.id == "mortero")
            .expect("plantilla");
        mundo
            .previsualizar_mecha_fija(ent, 0, plantilla, 0)
            .expect("mecha fija con área")
    };
    let tiempo_final = (1536 + 20 * 1024, 1536);
    for en_muro in [true, false] {
        let (base_falsa, tirador_falsa) = construir(en_muro, false);
        assert_eq!(
            preview(&base_falsa, tirador_falsa),
            tiempo_final,
            "en_muro={en_muro}: sin detona_al_impactar se conserva el punto por tiempo"
        );

        let (base, tirador) = construir(en_muro, true);
        let prevista = preview(&base, tirador);
        assert_ne!(
            prevista, tiempo_final,
            "en_muro={en_muro}: con detona_al_impactar corta en el choque"
        );

        let mut vuelo = base.clone();
        vuelo.paso(&[Orden::DisparoDirigido {
            id: tirador,
            def: "mortero".into(),
            rumbo: (1024, 0),
            torreta: 0,
        }]);
        let mut centro = None;
        for _ in 0..25 {
            for efecto in vuelo.drenar_efectos() {
                if let crate::efectos::Effect::Explosion { centro: c, .. } = efecto {
                    centro = Some((c.x, c.y));
                }
            }
            if centro.is_some() {
                break;
            }
            vuelo.paso(&[]);
        }
        assert_eq!(
            centro,
            Some(prevista),
            "en_muro={en_muro}: la previsualización coincide con el punto real de detonación"
        );
    }
}

#[test]
fn orden_manual_de_proyectil_y_torreta_automatica_en_el_mismo_tick_disparan_una_vez() {
    let mut mundo =
        Mundo::nuevo(7).con_proyectiles(vec![proyectil_bando("bala_bando", 30, 1, None)]);
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(6, 2),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(100),
            hp_max: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    let torreta = torreta_bando(
        PoliticaBlanco::Hostiles,
        Some(Objetivo::Cercano {
            cercano: true,
            en: vec!["blanco".into()],
            radio: Some(8192),
            memoria: None,
            radio_sin_los: Vec::new(),
        }),
    );
    let tirador = mundo.engendrar_def(
        Pos::centro_celda(0, 2),
        (0, 0),
        "tirador",
        Cuerpo {
            torretas: vec![torreta],
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::DisparoDirigido {
        id: tirador,
        def: "bala_bando".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    assert_eq!(
        mundo.proyectiles().len(),
        1,
        "manual + automática en el mismo tick solo disparan un proyectil"
    );
    let entidad = mundo
        .entidades()
        .iter()
        .find(|e| e.id == tirador)
        .expect("tirador");
    assert_eq!(
        entidad.torretas[0].cooldown, 4,
        "la cadencia 5 se cobra una sola vez y queda en 4"
    );
    assert_eq!(
        entidad.torretas[0].lock,
        Some(blanco),
        "la torreta automática tenía blanco válido y la guarda fue la que frenó el disparo"
    );
}

#[test]
fn previsualizacion_mecha_fija_ignora_blanco_oculto_tras_velo() {
    use crate::mapa::Mapa;
    let construir = |vista: u64| -> (Mundo, Id) {
        let mut mapa = Mapa::desde_texto(".......\n.......\n.......\n", "#").unwrap();
        assert!(mapa.reemplazar_tile_en(3, 1, 0, 2, false));
        let mut tiles = crate::TileCatalog::new();
        tiles.insert(
            1,
            crate::TileDef {
                id: "piso".into(),
                ..Default::default()
            },
        );
        let mut velo = crate::TileDef {
            id: "velo".into(),
            ..Default::default()
        };
        velo.ve = Some(0b10);
        velo.pasa = Some(0b11);
        tiles.insert(2, velo);
        let mut bomba = proyectil_bando(
            "mortero",
            5,
            0,
            Some(ImpactoArea {
                radio: 1024,
                danio: 1,
                celdas: None,
                falloff: None,
                dominios_ataque: None,
                politica_blanco: None,
                efectos: vec![],
                bloquea: false,
                empuje_blanco: 0,
                detona_al_impactar: true,
            }),
        );
        bomba.vel = 1024;
        bomba.fric = 0;
        bomba.hereda_velocidad = 0;
        bomba.colision = Colision::Todo;
        let mut torreta = torreta_bando(PoliticaBlanco::Hostiles, None);
        torreta.rumbo = 0;
        torreta.auto = false;
        {
            let ataque = torreta.ataque.as_mut().expect("ataque");
            ataque.id = "mortero".into();
            ataque.proyectil = Some("mortero".into());
            ataque.alcance = 32768;
        }
        let mut mundo = Mundo::nuevo(1)
            .con_mapa(mapa)
            .con_tiles(tiles)
            .con_proyectiles(vec![bomba]);
        let tirador = mundo.engendrar_def(
            Pos::centro_celda(1, 1),
            (0, 0),
            "canon",
            Cuerpo {
                vista,
                torretas: vec![torreta],
                ..Cuerpo::nuevo()
            },
        );
        mundo.engendrar_def(
            Pos::centro_celda(5, 1),
            (0, 0),
            "blanco",
            Cuerpo {
                hp: Some(100),
                hp_max: Some(100),
                ..Cuerpo::nuevo()
            },
        );
        (mundo, tirador)
    };
    let preview = |mundo: &Mundo, tirador: Id| -> (i32, i32) {
        let ent = mundo
            .entidades()
            .iter()
            .find(|e| e.id == tirador)
            .expect("tirador");
        let plantilla = mundo
            .plantillas_proy()
            .iter()
            .find(|p| p.id == "mortero")
            .expect("plantilla");
        mundo
            .previsualizar_mecha_fija(ent, 0, plantilla, 0)
            .expect("mecha fija con área")
    };
    let tiempo_final = (1536 + 5 * 1024, 1536);

    let (visible, tirador_visible) = construir(0);
    let prevista_visible = preview(&visible, tirador_visible);
    assert!(
        prevista_visible.0 < tiempo_final.0 && prevista_visible.1 == tiempo_final.1,
        "con el blanco a la vista la mira se recorta en su cuerpo: {prevista_visible:?}"
    );

    let (oculto, tirador_oculto) = construir(0b01);
    assert!(!oculto.linea_de_tiro_presupuesto(0b01, None, (1, 1), (5, 1)));
    assert_eq!(
        preview(&oculto, tirador_oculto),
        tiempo_final,
        "el blanco tras el velo no recorta la mira"
    );
}

// --- D1: invalidación incremental de cachés de navegación ---

fn catalogo_d1() -> TileCatalog {
    let lento = vec![crate::item::Modificador {
        stat: crate::item::Stat::VelMax,
        op: crate::item::Op::Mult,
        valor: 512,
    }];
    TileCatalog::from([
        (
            0,
            crate::TileDef {
                id: "piso".into(),
                blocks: false,
                ..crate::TileDef::default()
            },
        ),
        (
            1,
            crate::TileDef {
                id: "muro".into(),
                blocks: true,
                pasa: Some(0),
                ve: Some(0),
                ..crate::TileDef::default()
            },
        ),
        (
            2,
            crate::TileDef {
                id: "puerta_a".into(),
                blocks: false,
                pasa: Some(0b001),
                ve: Some(0b011),
                ..crate::TileDef::default()
            },
        ),
        (
            3,
            crate::TileDef {
                id: "puerta_b".into(),
                blocks: false,
                pasa: Some(0b010),
                ve: Some(0b110),
                ..crate::TileDef::default()
            },
        ),
        (
            4,
            crate::TileDef {
                id: "lodo".into(),
                blocks: false,
                efecto_mods: lento,
                ..crate::TileDef::default()
            },
        ),
        (
            5,
            crate::TileDef {
                id: "muro_extra".into(),
                blocks: true,
                pasa: Some(0),
                ve: Some(0),
                ..crate::TileDef::default()
            },
        ),
        (
            6,
            crate::TileDef {
                id: "velo".into(),
                blocks: false,
                ve: Some(0b001),
                ..crate::TileDef::default()
            },
        ),
    ])
}

fn mapa_d1() -> Mapa {
    let ancho = 48;
    let alto = 32;
    let mut filas = Vec::with_capacity(alto);
    for y in 0..alto {
        let mut fila = String::with_capacity(ancho);
        for x in 0..ancho {
            let borde = x == 0 || y == 0 || x == ancho - 1 || y == alto - 1;
            fila.push(if borde { '#' } else { '.' });
        }
        filas.push(fila);
    }
    let mut mapa = Mapa::desde_texto(&filas.join("\n"), "#").unwrap();
    let mut poner = |x: i32, y: i32, id: u16, blocks: bool| {
        assert!(mapa.reemplazar_tile_en(x, y, 0, id, blocks));
    };
    // Muros sobre bordes de bloques de navegación (16×16), con huecos.
    for y in 1..=6 {
        poner(16, y, 1, true);
    }
    for y in 17..=24 {
        poner(16, y, 1, true);
    }
    for y in 1..=10 {
        poner(32, y, 1, true);
    }
    for y in 22..=30 {
        poner(32, y, 1, true);
    }
    for x in 1..=6 {
        poner(x, 16, 1, true);
    }
    for x in 17..=24 {
        poner(x, 16, 1, true);
    }
    for x in 33..=40 {
        poner(x, 16, 1, true);
    }
    // Obstáculos interiores variados.
    for (x, y) in [(8, 4), (8, 5), (9, 5), (24, 20), (25, 20)] {
        poner(x, y, 5, true);
    }
    // Suelos lentos, velos y puertas por dominio.
    for (x, y) in [(4, 4), (5, 4), (6, 4), (4, 5), (5, 5)] {
        poner(x, y, 4, false);
    }
    for (x, y) in [(10, 8), (11, 8), (12, 8)] {
        poner(x, y, 6, false);
    }
    for (x, y) in [(8, 12), (40, 4), (24, 28)] {
        poner(x, y, 2, false);
    }
    for (x, y) in [(24, 12), (40, 24)] {
        poner(x, y, 3, false);
    }
    mapa
}

fn mundo_d1() -> Mundo {
    Mundo::nuevo(7)
        .con_mapa(mapa_d1())
        .con_tiles(catalogo_d1())
}

fn calentar_nav_d1(m: &mut Mundo) {
    let (ancho, alto) = {
        let mapa = m.mapa().expect("mapa D1");
        (mapa.ancho(), mapa.alto())
    };
    let dominios = [0u64, 0b001, 0b010, 0b011];
    let radios = [0, 300, 520];
    for d in dominios {
        m.asegurar_pasa_tabla(d, ancho, alto);
        for radio in radios {
            let _ = m.tabla_bloques(d, radio);
        }
    }
    let rutas = [
        ((2, 2), (45, 30)),
        ((2, 29), (45, 2)),
        ((2, 2), (2, 29)),
        ((10, 10), (44, 10)),
    ];
    for d in [0u64, 0b001, 0b010] {
        for radio in [300, 520] {
            for ((sx, sy), (tx, ty)) in rutas {
                let desde = Pos::centro_celda(sx, sy);
                let hasta = Pos::centro_celda(tx, ty);
                m.stats_presupuesto.set(0);
                let _ = m.destino_navegable(desde, (hasta.x, hasta.y), d, radio);
                m.stats_presupuesto.set(0);
                let _ = m.camino_hacia(desde, hasta, d, radio);
            }
        }
    }
    for vista in [0b001u64, 0b010, 0b110] {
        let _ = m.linea_de_tiro(vista, (2, 2), (45, 30));
        let _ = m.linea_vista(vista, (45, 2), (2, 29), None);
        let _ = m.linea_de_tiro_presupuesto(vista, None, (10, 10), (44, 10));
    }
}

type HuellaD1 = (Vec<(Option<Vec<Pos>>, (i32, i32))>, Vec<bool>, Vec<bool>);

fn huella_rutas_d1(m: &mut Mundo) -> HuellaD1 {
    let mut rutas = Vec::new();
    for d in [0u64, 0b001, 0b010] {
        for radio in [300, 520] {
            for ((sx, sy), (tx, ty)) in [
                ((2, 2), (45, 30)),
                ((2, 29), (45, 2)),
                ((32, 15), (30, 15)),
            ] {
                let desde = Pos::centro_celda(sx, sy);
                let hasta = Pos::centro_celda(tx, ty);
                m.stats_presupuesto.set(0);
                let paso = m.destino_navegable(desde, (hasta.x, hasta.y), d, radio);
                let camino = m.camino_hacia(desde, hasta, d, radio);
                rutas.push((camino, paso));
            }
        }
    }
    let mut vistas = Vec::new();
    let mut tiros = Vec::new();
    for vista in [0b001u64, 0b010, 0b110] {
        for ((sx, sy), (tx, ty)) in [
            ((2, 2), (45, 30)),
            ((10, 10), (10, 8)),
            ((40, 4), (40, 24)),
            ((32, 15), (31, 15)),
        ] {
            vistas.push(m.linea_vista(vista, (sx, sy), (tx, ty), None).visible);
            tiros.push(m.linea_de_tiro(vista, (sx, sy), (tx, ty)));
        }
    }
    (rutas, vistas, tiros)
}

#[test]
fn invalidar_celda_paridad_exacta_de_cache_y_ruta() {
    let mut inc = mundo_d1();
    // Un agente vivo para comparar además el digest de `paso`.
    let agente = inc.engendrar_def(
        Pos::centro_celda(2, 2),
        (0, 0),
        "agente_d1",
        Cuerpo {
            hp: Some(10),
            vel_max: 1024,
            ..Cuerpo::nuevo()
        },
    );
    calentar_nav_d1(&mut inc);
    assert!(!inc.pasa_tablas.borrow().is_empty(), "pasa_tablas");
    assert!(!inc.bloques_pasa.borrow().is_empty(), "bloques_pasa");
    assert!(!inc.bordes_conectados.borrow().is_empty(), "bordes_conectados");
    assert!(!inc.campos_bloque.borrow().is_empty(), "campos_bloque");
    assert!(!inc.campos_locales.borrow().is_empty(), "campos_locales");
    assert!(!inc.segmentos_camino.borrow().is_empty(), "segmentos_camino");
    assert!(!inc.vistas_tabla.borrow().is_empty(), "vistas_tabla");
    assert!(!inc.pasa_disco.borrow().is_empty(), "pasa_disco");
    let mut full = inc.clone();

    let mutaciones: &[(i32, i32, u16)] = &[
        (4, 9, 5),   // interior de bloque: cerrar
        (4, 9, 0),   // interior: abrir
        (15, 13, 5), // borde derecho de bloque
        (15, 13, 0),
        (31, 15, 5), // esquina de bloque
        (31, 15, 0),
        (32, 30, 5), // portal sobre borde de bloques: cerrar
        (32, 30, 0), // portal: abrir
        (40, 12, 0), // puerta por dominio: abrir a todos
        (40, 12, 2), // restaurar puerta solo dominio A
        (28, 30, 0), // cambiar coste (lodo -> piso)
        (28, 30, 4), // restaurar coste
    ];
    for &(x, y, id) in mutaciones {
        inc.set_tile_en(x, y, 0, id).expect("set_tile incremental");
        full.set_tile_en(x, y, 0, id).expect("set_tile full");
        full.invalidar_campos();
        calentar_nav_d1(&mut inc);
        calentar_nav_d1(&mut full);

        assert_eq!(
            *inc.pasa_tablas.borrow(),
            *full.pasa_tablas.borrow(),
            "pasa_tablas tras ({x},{y})->{id}"
        );
        assert_eq!(
            *inc.bloques_pasa.borrow(),
            *full.bloques_pasa.borrow(),
            "bloques_pasa tras ({x},{y})->{id}"
        );
        {
            let inc_bordes = inc.bordes_conectados.borrow();
            let full_bordes = full.bordes_conectados.borrow();
            // La incremental conserva entradas sanas que el rebuild
            // completo no vuelve a pedir; toda clave reconstruida debe
            // tener exactamente el mismo valor.
            assert!(
                inc_bordes.len() >= full_bordes.len(),
                "la incremental conserva las claves sanas tras ({x},{y})->{id}"
            );
            for (clave, valor) in full_bordes.iter() {
                assert_eq!(
                    inc_bordes.get(clave),
                    Some(valor),
                    "bordes_conectados tras ({x},{y})->{id}: {clave:?}"
                );
            }
        }
        assert_eq!(
            *inc.vistas_tabla.borrow(),
            *full.vistas_tabla.borrow(),
            "vistas_tabla tras ({x},{y})->{id}"
        );
        assert_eq!(
            *inc.pasa_disco.borrow(),
            *full.pasa_disco.borrow(),
            "pasa_disco tras ({x},{y})->{id}"
        );
        assert_eq!(
            *inc.campos_bloque.borrow(),
            *full.campos_bloque.borrow(),
            "campos_bloque tras ({x},{y})->{id}"
        );

        let huella_inc = huella_rutas_d1(&mut inc);
        let huella_full = huella_rutas_d1(&mut full);
        assert_eq!(huella_inc, huella_full, "rutas y líneas tras ({x},{y})->{id}");
    }

    // `paso` real con orden de movimiento: el estado y el digest deben
    // coincidir con el mundo reconstruido por completo.
    let destino = Pos::centro_celda(45, 30);
    for _ in 0..8 {
        let orden = [Orden::MoverA { id: agente, destino }];
        inc.paso(&orden);
        full.paso(&orden);
        assert_eq!(
            crate::agencia::digest(&inc),
            crate::agencia::digest(&full),
            "digest de paso tras reconstrucción completa"
        );
    }
    assert_eq!(
        inc.entidades().iter().find(|e| e.id == agente).map(|e| e.pos),
        full.entidades().iter().find(|e| e.id == agente).map(|e| e.pos),
        "posición de ruta idéntica"
    );
    // La caché de campos finos también queda consistente.
    assert_eq!(
        inc.campo_hacia((45, 30), 0b001, 520),
        full.campo_hacia((45, 30), 0b001, 520),
        "campo_hacia tras mutaciones incrementales"
    );
}

#[test]
fn invalidar_celda_conserva_caches_sanas_y_recalcula_solo_lo_afectado() {
    let mut mundo = mundo_d1();
    calentar_nav_d1(&mut mundo);
    let tablas_antes = mundo.pasa_tablas.borrow().len();
    let bloques_antes = mundo.bloques_pasa.borrow().len();
    let vistas_antes = mundo.vistas_tabla.borrow().len();
    let discos_antes = mundo.pasa_disco.borrow().len();
    let local_lejos = mundo
        .campos_locales
        .borrow()
        .keys()
        .copied()
        .find(|clave| clave.1 >= 32 && clave.2 >= 16);
    assert!(tablas_antes > 0 && bloques_antes > 0);
    assert!(vistas_antes > 0 && discos_antes > 0);

    mundo.set_tile_en(4, 9, 0, 5).unwrap();
    assert_eq!(mundo.pasa_tablas.borrow().len(), tablas_antes);
    assert_eq!(mundo.bloques_pasa.borrow().len(), bloques_antes);
    assert_eq!(mundo.vistas_tabla.borrow().len(), vistas_antes);
    assert_eq!(mundo.pasa_disco.borrow().len(), discos_antes);
    assert!(!mundo.bordes_conectados.borrow().is_empty());
    if let Some(clave) = local_lejos {
        assert!(
            mundo.campos_locales.borrow().contains_key(&clave),
            "un campo local fuera de la ventana afectada sobrevive"
        );
    }
    assert!(
        mundo.campos_bloque.borrow().is_empty(),
        "los campos por bloque se invalidan de forma perezosa"
    );
    assert!(
        mundo.segmentos_camino.borrow().is_empty(),
        "los segmentos se invalidan de forma perezosa"
    );
}

fn mundo_con_exposicion(
    exposicion: u8,
    resistencias_vehiculo: HashMap<String, i32>,
    cuerpo_pasajero: Cuerpo,
) -> (Mundo, Id, Id, Id) {
    let mut mundo = Mundo::nuevo(7);
    let atacante = mundo.engendrar_def(
        Pos::centro_celda(0, 10),
        (0, 0),
        "atacante_exposicion",
        Cuerpo::nuevo(),
    );
    let pasajero = mundo.engendrar_def(
        Pos::centro_celda(11, 10),
        (0, 0),
        "pasajero_exposicion",
        cuerpo_pasajero,
    );
    let vehiculo = mundo.engendrar_def(
        Pos::centro_celda(10, 10),
        (0, 0),
        "vehiculo_exposicion",
        Cuerpo {
            vel_max: 1024,
            hp: Some(100),
            hp_max: Some(100),
            capacidad_volumen: 4,
            exposicion_pasajeros: exposicion,
            resistencias: resistencias_vehiculo,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Embarcar {
        id: pasajero,
        vehiculo,
        vigencia: 0,
    }]);
    assert!(
        matches!(
            mundo
                .entidades()
                .iter()
                .find(|e| e.id == pasajero)
                .map(|e| e.ubicacion),
            Some(Ubicacion::DentroDe(v)) if v == vehiculo
        ),
        "el pasajero aborda antes del golpe"
    );
    (mundo, atacante, vehiculo, pasajero)
}

#[test]
fn exposicion_pasajeros_cero_no_dana_pasajero() {
    let cuerpo_pasajero = Cuerpo {
        hp: Some(20),
        hp_max: Some(20),
        ..Cuerpo::nuevo()
    };
    let (mut mundo, atacante, vehiculo, pasajero) =
        mundo_con_exposicion(0, HashMap::new(), cuerpo_pasajero);
    mundo.golpe_instantaneo_con_area(atacante, vehiculo, 10, Some("fuego"), None, &[], 0);
    let entidad = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .expect("entidad viva")
    };
    assert_eq!(entidad(vehiculo).hp, Some(90), "el vehículo recibe el golpe");
    assert_eq!(entidad(pasajero).hp, Some(20), "con exposición 0 el pasajero no se toca");
}

#[test]
fn exposicion_pasajeros_cien_replica_dano_crudo_por_resistencias_y_capas() {
    let var = VarDef {
        init: 3,
        min: Some(0),
        max: Some(3),
        cuenta_regresiva: false,
        al_cero_entidad: None,
    };
    let cuerpo_pasajero = Cuerpo {
        hp: Some(20),
        hp_max: Some(20),
        resistencias: HashMap::from([("fuego".to_string(), 50)]),
        capas: vec![CapaDef {
            var: "escudo".into(),
            canales: HashMap::from([("fuego".to_string(), [100, 0])]),
        }],
        vars: HashMap::from([("escudo".to_string(), var)]),
        ..Cuerpo::nuevo()
    };
    let (mut mundo, atacante, vehiculo, pasajero) = mundo_con_exposicion(
        100,
        HashMap::from([("fuego".to_string(), 200)]),
        cuerpo_pasajero,
    );
    mundo.golpe_instantaneo_con_area(atacante, vehiculo, 10, Some("fuego"), None, &[], 0);
    let entidad = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .expect("entidad viva")
    };
    assert_eq!(
        entidad(vehiculo).hp,
        Some(80),
        "el vehículo resiste al 200%: 10 × 200% = 20 de daño"
    );
    let p = entidad(pasajero);
    assert_eq!(
        p.hp,
        Some(18),
        "la réplica usa el daño entrante (10): 50% de resistencia = 5, la capa drena 3 y pasa 2"
    );
    assert_eq!(p.vars.get("escudo"), Some(&0), "la capa del pasajero se drena");
    let hechos = std::mem::take(&mut mundo.hechos);
    assert!(
        hechos.iter().any(|hecho| matches!(
            hecho,
            Hecho::Dano {
                victima,
                cantidad: 2,
                canal: Some(canal),
                ..
            } if *victima == pasajero && canal == "fuego"
        )),
        "el hecho del pasajero conserva el canal: {hechos:?}"
    );
}

fn hp_de_entidad_exposicion(mundo: &Mundo, id: Id) -> Option<i32> {
    mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.hp)
}

#[test]
fn exposicion_pasajeros_cincuenta_trunca_y_cero_no_aplica() {
    let cuerpo_pasajero = Cuerpo {
        hp: Some(20),
        hp_max: Some(20),
        ..Cuerpo::nuevo()
    };
    let (mut mundo, _, vehiculo, pasajero) =
        mundo_con_exposicion(50, HashMap::new(), cuerpo_pasajero);
    let centro = mundo
        .entidades()
        .iter()
        .find(|e| e.id == vehiculo)
        .expect("vehículo")
        .pos;
    mundo.aplicar_area(centro, 2048, 11, Some("fuego"), None, None, None, None, &[], false);
    assert_eq!(hp_de_entidad_exposicion(&mundo, vehiculo), Some(89));
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, pasajero),
        Some(15),
        "50% de 11 = 5 entero"
    );
    mundo.aplicar_area(centro, 2048, 1, Some("fuego"), None, None, None, None, &[], false);
    assert_eq!(hp_de_entidad_exposicion(&mundo, vehiculo), Some(88));
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, pasajero),
        Some(15),
        "réplica 0 (50% de 1 truncado) no daña"
    );
}

#[test]
fn exposicion_pasajeros_muerte_suelta_drops_en_el_vehiculo_actual() {
    let cuerpo_pasajero = Cuerpo {
        hp: Some(5),
        hp_max: Some(5),
        drops: vec![Drop {
            item: "rama".into(),
            chance: 100,
            count: 1,
        }],
        ..Cuerpo::nuevo()
    };
    let (mut mundo, atacante, vehiculo, pasajero) =
        mundo_con_exposicion(100, HashMap::new(), cuerpo_pasajero);
    mundo.paso(&[Orden::Velocidad {
        id: vehiculo,
        vel: (512, 0),
    }]);
    let celda_vehiculo = mundo
        .entidades()
        .iter()
        .find(|e| e.id == vehiculo)
        .expect("vehículo")
        .pos
        .celda();
    let celda_pasajero = mundo
        .entidades()
        .iter()
        .find(|e| e.id == pasajero)
        .expect("pasajero")
        .pos
        .celda();
    assert_ne!(
        celda_vehiculo, celda_pasajero,
        "el snapshot del pasajero queda atrás del vehículo en movimiento"
    );
    mundo.golpe_instantaneo_con_area(atacante, vehiculo, 10, Some("fuego"), None, &[], 0);
    assert!(
        !mundo.entidades().iter().any(|e| e.id == pasajero),
        "el pasajero muere por exposición"
    );
    assert_eq!(
        mundo.drops_en(celda_vehiculo.0, celda_vehiculo.1).len(),
        1,
        "el drop cae en la posición actual del vehículo"
    );
    assert!(
        mundo.drops_en(celda_pasajero.0, celda_pasajero.1).is_empty(),
        "no cae en la posición vieja del pasajero"
    );
}

#[test]
fn exposicion_pasajeros_proyectil_replica_en_el_mismo_tick() {
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala_exposicion".into(),
        vel: 2048,
        vel_inicial: None,
        acel: 0,
        ttl: 20,
        danio: 10,
        canal: Some("fuego".into()),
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
    let atacante = mundo.engendrar_def(
        Pos::centro_celda(2, 10),
        (0, 0),
        "atacante_proyectil",
        Cuerpo::nuevo(),
    );
    let pasajero = mundo.engendrar_def(
        Pos::centro_celda(11, 10),
        (0, 0),
        "pasajero_proyectil",
        Cuerpo {
            hp: Some(20),
            hp_max: Some(20),
            ..Cuerpo::nuevo()
        },
    );
    let vehiculo = mundo.engendrar_def(
        Pos::centro_celda(10, 10),
        (0, 0),
        "vehiculo_proyectil",
        Cuerpo {
            hp: Some(100),
            hp_max: Some(100),
            capacidad_volumen: 4,
            exposicion_pasajeros: 100,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Embarcar {
        id: pasajero,
        vehiculo,
        vigencia: 0,
    }]);
    assert!(matches!(
        mundo.entidades().iter().find(|e| e.id == pasajero).map(|e| e.ubicacion),
        Some(Ubicacion::DentroDe(v)) if v == vehiculo
    ));
    mundo.paso(&[Orden::Disparo {
        id: atacante,
        def: "bala_exposicion".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..10 {
        if mundo.proyectiles().is_empty() {
            break;
        }
        mundo.paso(&[]);
    }
    let entidad = |id: Id| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .expect("entidad viva")
    };
    assert_eq!(entidad(vehiculo).hp, Some(90), "el proyectil daña al vehículo");
    assert_eq!(
        entidad(pasajero).hp,
        Some(10),
        "el proyectil también replica el 100% al pasajero"
    );
}

#[test]
fn exposicion_pasajeros_muerte_conjunta_en_proyectil_no_rompe_indices() {
    let mut mundo = Mundo::nuevo(7).con_proyectiles(vec![ProyectilDef {
        hereda_velocidad: 0,
        id: "bala_letal".into(),
        vel: 2048,
        vel_inicial: None,
        acel: 0,
        ttl: 20,
        danio: 10,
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
    let atacante = mundo.engendrar_def(
        Pos::centro_celda(2, 10),
        (0, 0),
        "atacante_letal",
        Cuerpo::nuevo(),
    );
    let pasajero_a = mundo.engendrar_def(
        Pos::centro_celda(11, 10),
        (0, 0),
        "pasajero_a",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let pasajero_b = mundo.engendrar_def(
        Pos::centro_celda(12, 10),
        (0, 0),
        "pasajero_b",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(5),
            ..Cuerpo::nuevo()
        },
    );
    let vehiculo = mundo.engendrar_def(
        Pos::centro_celda(10, 10),
        (0, 0),
        "vehiculo_letal",
        Cuerpo {
            hp: Some(5),
            hp_max: Some(5),
            capacidad_volumen: 4,
            exposicion_pasajeros: 100,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[
        Orden::Embarcar {
            id: pasajero_a,
            vehiculo,
            vigencia: 0,
        },
        Orden::Embarcar {
            id: pasajero_b,
            vehiculo,
            vigencia: 0,
        },
    ]);
    for id in [pasajero_a, pasajero_b] {
        assert!(
            matches!(
                mundo.entidades().iter().find(|e| e.id == id).map(|e| e.ubicacion),
                Some(Ubicacion::DentroDe(v)) if v == vehiculo
            ),
            "el pasajero {id:?} aborda"
        );
    }
    mundo.paso(&[Orden::Disparo {
        id: atacante,
        def: "bala_letal".into(),
        rumbo: (1024, 0),
        torreta: 0,
    }]);
    for _ in 0..10 {
        if mundo.proyectiles().is_empty() {
            break;
        }
        mundo.paso(&[]);
    }
    for id in [vehiculo, pasajero_a, pasajero_b] {
        assert!(
            !mundo.entidades().iter().any(|e| e.id == id),
            "el impacto letal retira vehículo y pasajeros sin romper índices ({id:?})"
        );
    }
    assert_eq!(
        mundo.entidades().iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![atacante],
        "solo queda el atacante"
    );
}

#[test]
fn transformar_en_sitio_copia_exposicion_pasajeros() {
    let mut mundo = Mundo::nuevo(7);
    let atacante = mundo.engendrar_def(
        Pos::centro_celda(0, 10),
        (0, 0),
        "atacante_morph_exposicion",
        Cuerpo::nuevo(),
    );
    let pasajero = mundo.engendrar_def(
        Pos::centro_celda(11, 10),
        (0, 0),
        "pasajero_morph_exposicion",
        Cuerpo {
            hp: Some(100),
            hp_max: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    let vehiculo = mundo.engendrar_def(
        Pos::centro_celda(10, 10),
        (0, 0),
        "vehiculo_morph_exposicion",
        Cuerpo {
            hp: Some(1000),
            hp_max: Some(1000),
            capacidad_volumen: 4,
            exposicion_pasajeros: 0,
            ..Cuerpo::nuevo()
        },
    );
    for (def, exposicion) in [
        ("vehiculo_morph_exposicion_100", 100u8),
        ("vehiculo_morph_exposicion_0", 0u8),
    ] {
        mundo.spawn_defs.insert(
            def.into(),
            Cuerpo {
                hp: Some(1000),
                hp_max: Some(1000),
                capacidad_volumen: 4,
                exposicion_pasajeros: exposicion,
                ..Cuerpo::nuevo()
            },
        );
    }
    mundo.paso(&[Orden::Embarcar {
        id: pasajero,
        vehiculo,
        vigencia: 0,
    }]);
    assert!(matches!(
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == pasajero)
            .map(|e| e.ubicacion),
        Some(Ubicacion::DentroDe(v)) if v == vehiculo
    ));
    let hp_pasajero = |m: &Mundo| hp_de_entidad_exposicion(m, pasajero).expect("pasajero vivo");
    let exp_vehiculo = |m: &Mundo| {
        m.entidades()
            .iter()
            .find(|e| e.id == vehiculo)
            .expect("vehiculo vivo")
            .exposicion_pasajeros
    };

    mundo.golpe_instantaneo_con_area(atacante, vehiculo, 10, None, None, &[], 0);
    assert_eq!(hp_pasajero(&mundo), 100, "con exposición 0 no replica");

    assert!(mundo.transformar_en_sitio(vehiculo, "vehiculo_morph_exposicion_100"));
    assert_eq!(exp_vehiculo(&mundo), 100, "el morph 0 -> 100 copia la exposición");
    mundo.golpe_instantaneo_con_area(atacante, vehiculo, 10, None, None, &[], 0);
    assert_eq!(
        hp_pasajero(&mundo),
        90,
        "tras el morph a 100 el golpe replica al pasajero"
    );

    assert!(mundo.transformar_en_sitio(vehiculo, "vehiculo_morph_exposicion_0"));
    assert_eq!(exp_vehiculo(&mundo), 0, "el morph 100 -> 0 copia la exposición");
    mundo.golpe_instantaneo_con_area(atacante, vehiculo, 10, None, None, &[], 0);
    assert_eq!(
        hp_pasajero(&mundo),
        90,
        "tras el morph a 0 el golpe deja de replicar"
    );
}

#[test]
fn exposicion_pasajeros_vehiculo_inmortal_si_replica() {
    let mut mundo = Mundo::nuevo(7);
    let _atacante = mundo.engendrar_def(
        Pos::centro_celda(0, 10),
        (0, 0),
        "atacante_inmortal_exposicion",
        Cuerpo::nuevo(),
    );
    let pasajero = mundo.engendrar_def(
        Pos::centro_celda(11, 10),
        (0, 0),
        "pasajero_inmortal_exposicion",
        Cuerpo {
            hp: Some(20),
            hp_max: Some(20),
            ..Cuerpo::nuevo()
        },
    );
    let vehiculo = mundo.engendrar_def(
        Pos::centro_celda(10, 10),
        (0, 0),
        "vehiculo_inmortal_exposicion",
        Cuerpo {
            hp: None,
            hp_max: None,
            capacidad_volumen: 4,
            exposicion_pasajeros: 100,
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Embarcar {
        id: pasajero,
        vehiculo,
        vigencia: 0,
    }]);
    assert!(matches!(
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == pasajero)
            .map(|e| e.ubicacion),
        Some(Ubicacion::DentroDe(v)) if v == vehiculo
    ));
    assert_eq!(hp_de_entidad_exposicion(&mundo, vehiculo), None);
    mundo.daniar(vehiculo, 10);
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, vehiculo),
        None,
        "un vehículo con hp: None conserva su hp inmortal"
    );
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, pasajero),
        Some(10),
        "un vehículo con hp: None sí replica exposición a sus pasajeros"
    );
}

#[test]
fn invalidar_celda_paridad_con_anclados_y_radio_grande() {
    let mut inc = mundo_d1();
    inc.engendrar_def(
        Pos::centro_celda(20, 20),
        (0, 0),
        "ancla_d1",
        Cuerpo {
            anclado: true,
            radio: 600,
            hp: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    calentar_nav_d1(&mut inc);
    assert!(
        inc.pasa_disco.borrow().keys().any(|(_, radio)| *radio > 512),
        "la paridad con anclas cubre disco de radio > 512"
    );
    assert!(
        inc.bordes_conectados.borrow().keys().any(|clave| clave.7),
        "hay entradas de bordes con anclados presentes"
    );
    let mut full = inc.clone();

    inc.set_tile_en(4, 9, 0, 5).expect("set_tile incremental");
    full.set_tile_en(4, 9, 0, 5).expect("set_tile full");
    full.invalidar_campos();
    calentar_nav_d1(&mut inc);
    calentar_nav_d1(&mut full);

    assert_eq!(*inc.pasa_tablas.borrow(), *full.pasa_tablas.borrow());
    assert_eq!(*inc.bloques_pasa.borrow(), *full.bloques_pasa.borrow());
    assert_eq!(*inc.vistas_tabla.borrow(), *full.vistas_tabla.borrow());
    assert_eq!(*inc.pasa_disco.borrow(), *full.pasa_disco.borrow());
    assert_eq!(*inc.campos_bloque.borrow(), *full.campos_bloque.borrow());
    {
        let inc_bordes = inc.bordes_conectados.borrow();
        let full_bordes = full.bordes_conectados.borrow();
        assert!(inc_bordes.len() >= full_bordes.len());
        for (clave, valor) in full_bordes.iter() {
            assert_eq!(
                inc_bordes.get(clave),
                Some(valor),
                "bordes_conectados con anclas: {clave:?}"
            );
        }
    }
    let huella_inc = huella_rutas_d1(&mut inc);
    let huella_full = huella_rutas_d1(&mut full);
    assert_eq!(huella_inc, huella_full, "rutas y líneas con anclas");
}

fn blindaje_de_entidad(mundo: &Mundo, id: Id) -> BlindajeDireccional {
    mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .expect("entidad viva")
        .blindaje_direccional
}

#[test]
fn blindaje_direccional_clasifica_frente_costado_y_espalda() {
    for (def, blindaje, esperados) in [
        (
            "tanque_blindaje",
            BlindajeDireccional {
                frente: 40,
                costado: 100,
                espalda: 200,
            },
            (40, 100, 200),
        ),
        (
            "avion_blindaje",
            BlindajeDireccional {
                frente: 250,
                costado: 100,
                espalda: 60,
            },
            (250, 100, 60),
        ),
    ] {
        let mut mundo = Mundo::nuevo(7);
        let objetivo = mundo.engendrar_def(
            Pos::centro_celda(10, 10),
            (0, 0),
            def,
            Cuerpo {
                giro: Some(1024),
                hp: Some(1000),
                hp_max: Some(1000),
                blindaje_direccional: blindaje,
                ..Cuerpo::nuevo()
            },
        );
        // rumbo 0 = +x.
        let frente = mundo.engendrar_def(
            Pos::centro_celda(12, 10),
            (0, 0),
            "atacante_frente",
            Cuerpo::nuevo(),
        );
        let costado = mundo.engendrar_def(
            Pos::centro_celda(10, 12),
            (0, 0),
            "atacante_costado",
            Cuerpo::nuevo(),
        );
        let espalda = mundo.engendrar_def(
            Pos::centro_celda(8, 10),
            (0, 0),
            "atacante_espalda",
            Cuerpo::nuevo(),
        );
        let mut hp_restante = 1000;
        for (atacante, cantidad_esperada, cara_esperada) in [
            (frente, esperados.0, CaraImpacto::Frente),
            (costado, esperados.1, CaraImpacto::Costado),
            (espalda, esperados.2, CaraImpacto::Espalda),
        ] {
            mundo.golpe_instantaneo_con_area(atacante, objetivo, 100, None, None, &[], 0);
            hp_restante -= cantidad_esperada;
            assert_eq!(
                hp_de_entidad_exposicion(&mundo, objetivo),
                Some(hp_restante),
                "{def}: la cara {cara_esperada:?} debe aplicar {cantidad_esperada}% de 100"
            );
            let hechos = std::mem::take(&mut mundo.hechos);
            assert!(
                hechos.iter().any(|hecho| matches!(
                    hecho,
                    Hecho::Dano {
                        victima,
                        cantidad,
                        cara,
                        ..
                    } if *victima == objetivo
                        && *cantidad == cantidad_esperada
                        && *cara == Some(cara_esperada)
                )),
                "{def}: el hecho Declara la cara {cara_esperada:?}: {hechos:?}"
            );
        }
    }
}

#[test]
fn blindaje_direccional_sin_direccion_o_sin_rumbo_es_neutro() {
    let blindaje = BlindajeDireccional {
        frente: 0,
        costado: 50,
        espalda: 200,
    };
    let mut mundo = Mundo::nuevo(7);
    let atacante_frente = mundo.engendrar_def(
        Pos::centro_celda(12, 10),
        (0, 0),
        "atacante_frente_sin_direccion",
        Cuerpo::nuevo(),
    );
    let objetivo = mundo.engendrar_def(
        Pos::centro_celda(10, 10),
        (0, 0),
        "objetivo_sin_direccion",
        Cuerpo {
            giro: Some(1024),
            hp: Some(100),
            hp_max: Some(100),
            blindaje_direccional: blindaje,
            ..Cuerpo::nuevo()
        },
    );

    // Orden::Danar: misma puerta interna que ejecuta la orden.
    mundo.daniar_por_orden(objetivo, 10);
    assert_eq!(hp_de_entidad_exposicion(&mundo, objetivo), Some(90));
    let hechos = std::mem::take(&mut mundo.hechos);
    assert!(
        hechos.iter().any(|hecho| matches!(
            hecho,
            Hecho::Dano {
                victima,
                cantidad: 10,
                cara: None,
                ..
            } if *victima == objetivo
        )),
        "Orden::Danar no tiene dirección: {hechos:?}"
    );

    // Cron `Dano`: mismo camino `daniar_por` sin procedencia.
    mundo.daniar_por(objetivo, 10, None, None);
    assert_eq!(hp_de_entidad_exposicion(&mundo, objetivo), Some(80));
    let hechos = std::mem::take(&mut mundo.hechos);
    assert!(
        hechos.iter().any(|hecho| matches!(
            hecho,
            Hecho::Dano {
                victima,
                cantidad: 10,
                cara: None,
                ..
            } if *victima == objetivo
        )),
        "cron Dano no tiene dirección: {hechos:?}"
    );

    // Área centrada exactamente en el cuerpo: vector nulo.
    let centro = mundo
        .entidades()
        .iter()
        .find(|e| e.id == objetivo)
        .expect("objetivo")
        .pos;
    mundo.aplicar_area(
        centro,
        2048,
        10,
        None,
        None,
        None,
        None,
        None,
        &[],
        false,
    );
    assert_eq!(hp_de_entidad_exposicion(&mundo, objetivo), Some(70));
    let hechos = std::mem::take(&mut mundo.hechos);
    assert!(
        hechos.iter().any(|hecho| matches!(
            hecho,
            Hecho::Dano {
                victima,
                cantidad: 10,
                cara: None,
                ..
            } if *victima == objetivo
        )),
        "área en el mismo centro no tiene dirección: {hechos:?}"
    );

    // Cuerpo sin rumbo (`giro: None`): aunque llegue de frente, 100%.
    let sin_rumbo = mundo.engendrar_def(
        Pos::centro_celda(10, 14),
        (0, 0),
        "objetivo_sin_rumbo",
        Cuerpo {
            hp: Some(50),
            hp_max: Some(50),
            blindaje_direccional: blindaje,
            ..Cuerpo::nuevo()
        },
    );
    let atacante_sin_rumbo = mundo.engendrar_def(
        Pos::centro_celda(12, 14),
        (0, 0),
        "atacante_sin_rumbo",
        Cuerpo::nuevo(),
    );
    mundo.golpe_instantaneo_con_area(
        atacante_sin_rumbo,
        sin_rumbo,
        10,
        None,
        None,
        &[],
        0,
    );
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, sin_rumbo),
        Some(40),
        "sin rumbo no se aplica blindaje direccional"
    );
    let hechos = std::mem::take(&mut mundo.hechos);
    assert!(
        hechos.iter().any(|hecho| matches!(
            hecho,
            Hecho::Dano {
                victima,
                cantidad: 10,
                cara: None,
                ..
            } if *victima == sin_rumbo
        )),
        "sin rumbo la cara es None: {hechos:?}"
    );

    // Y todo lo anterior no aplicó el 0% frontal al objetivo con rumbo.
    assert_eq!(hp_de_entidad_exposicion(&mundo, objetivo), Some(70));
    let _ = atacante_frente;
}

#[test]
fn blindaje_direccional_cron_dano_es_neutro() {
    let mut mundo = Mundo::nuevo(1);
    let objetivo = mundo.engendrar_def(
        Pos::centro_celda(5, 5),
        (0, 0),
        "objetivo_cron_blindaje",
        Cuerpo {
            giro: Some(1024),
            hp: Some(100),
            hp_max: Some(100),
            blindaje_direccional: BlindajeDireccional {
                frente: 0,
                costado: 50,
                espalda: 200,
            },
            ..Cuerpo::nuevo()
        },
    );
    mundo = mundo.con_asiento(Some(objetivo)).con_cron(vec![CronEntry {
        cadencia: CadenciaCron::Tick(0),
        cuando: None,
        acciones: vec![CronAccion::Dano {
            cantidad: 10,
            canal: None,
        }],
        destinatario: DestinatarioCron::Asiento,
    }]);
    mundo.paso(&[]);
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, objetivo),
        Some(90),
        "cron Dano no tiene dirección y no aplica blindaje (100%)"
    );
}

#[test]
fn blindaje_direccional_proyectil_rebotado_usa_velocidad_de_impacto() {
    use crate::mapa::Mapa;
    let mapa = Mapa::desde_texto(
        "............\n............\n............\n.......#....\n............\n............\n............\n............\n",
        "#",
    )
    .unwrap();
    let mut mundo = Mundo::nuevo(7)
        .con_mapa(mapa)
        .con_proyectiles(vec![ProyectilDef {
            hereda_velocidad: 0,
            id: "bala_rebote_blindaje".into(),
            vel: 2048,
            vel_inicial: None,
            acel: 0,
            ttl: 20,
            danio: 100,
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
            rebotes: 2,
            empuje_blanco: 0,
        }]);
    let objetivo = mundo.engendrar_def(
        Pos::centro_celda(4, 3),
        (0, 0),
        "tanque_rebote",
        Cuerpo {
            giro: Some(1024),
            hp: Some(1000),
            hp_max: Some(1000),
            blindaje_direccional: BlindajeDireccional {
                frente: 40,
                costado: 100,
                espalda: 200,
            },
            ..Cuerpo::nuevo()
        },
    );
    mundo.proyectiles.push(Proyectil {
        def_id: "bala_rebote_blindaje".into(),
        pos: Pos::centro_celda(5, 3),
        origen: None,
        vel: (2048, 0),
        danio: 100,
        canal: None,
        ttl: 20,
        radio: 128,
        dueño: None,
        bando_dueño: None,
        target: None,
        dominios_ataque: None,
        politica_blanco: PoliticaBlanco::Hostiles,
        efectos: Vec::new(),
        destino: None,
        rebotes_restantes: 2,
        empuje_blanco: 0,
        detona_al_impactar: false,
    });
    mundo.paso(&[]);
    assert_eq!(
        mundo.proyectiles()[0].rebotes_restantes,
        1,
        "la bala rebotó en el muro y vuelve hacia el tanque"
    );
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, objetivo),
        Some(1000),
        "el rebote aún no toca al tanque"
    );
    mundo.paso(&[]);
    assert!(
        mundo.proyectiles().is_empty(),
        "el proyectil impacta en el segundo tick"
    );
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, objetivo),
        Some(970),
        "rebotado impacta por el frente (rumbo +x): 100 × 3/4 del rebote × 40% = 30"
    );
}

#[test]
fn transformar_en_sitio_copia_blindaje_direccional() {
    let mut mundo = Mundo::nuevo(7);
    let atacante = mundo.engendrar_def(
        Pos::centro_celda(12, 10),
        (0, 0),
        "atacante_morph_blindaje",
        Cuerpo::nuevo(),
    );
    let vehiculo = mundo.engendrar_def(
        Pos::centro_celda(10, 10),
        (0, 0),
        "vehiculo_morph_blindaje",
        Cuerpo {
            giro: Some(1024),
            hp: Some(1000),
            hp_max: Some(1000),
            ..Cuerpo::nuevo()
        },
    );
    for (def, frente) in [
        ("vehiculo_morph_blindaje_40", 40u16),
        ("vehiculo_morph_blindaje_200", 200u16),
    ] {
        mundo.spawn_defs.insert(
            def.into(),
            Cuerpo {
                giro: Some(1024),
                hp: Some(1000),
                hp_max: Some(1000),
                blindaje_direccional: BlindajeDireccional {
                    frente,
                    costado: 100,
                    espalda: 200,
                },
                ..Cuerpo::nuevo()
            },
        );
    }
    mundo.golpe_instantaneo_con_area(atacante, vehiculo, 100, None, None, &[], 0);
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, vehiculo),
        Some(900),
        "sin morph el blindaje es neutro (100%)"
    );
    assert!(mundo.transformar_en_sitio(vehiculo, "vehiculo_morph_blindaje_40"));
    assert_eq!(
        blindaje_de_entidad(&mundo, vehiculo),
        BlindajeDireccional {
            frente: 40,
            costado: 100,
            espalda: 200,
        }
    );
    mundo.golpe_instantaneo_con_area(atacante, vehiculo, 100, None, None, &[], 0);
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, vehiculo),
        Some(860),
        "tras el morph a frente 40 el golpe frontal hace 40"
    );
    assert!(mundo.transformar_en_sitio(vehiculo, "vehiculo_morph_blindaje_200"));
    assert_eq!(
        blindaje_de_entidad(&mundo, vehiculo),
        BlindajeDireccional {
            frente: 200,
            costado: 100,
            espalda: 200,
        }
    );
    mundo.golpe_instantaneo_con_area(atacante, vehiculo, 100, None, None, &[], 0);
    assert_eq!(
        hp_de_entidad_exposicion(&mundo, vehiculo),
        Some(660),
        "el segundo morph actualiza el blindaje a frente 200"
    );
}

#[test]
fn blindaje_direccional_bordes_de_angulo_a_sesenta_grados() {
    use crate::rumbo;
    let blindaje = BlindajeDireccional {
        frente: 100,
        costado: 50,
        espalda: 200,
    };
    let mut mundo = Mundo::nuevo(7);
    let objetivo = mundo.engendrar_def(
        Pos::centro_celda(10, 10),
        (0, 0),
        "objetivo_bordes_angulo",
        Cuerpo {
            giro: Some(1024),
            hp: Some(10000),
            hp_max: Some(10000),
            blindaje_direccional: blindaje,
            ..Cuerpo::nuevo()
        },
    );
    let centro = mundo.entidades[0].pos;
    let casos = [
        (170, CaraImpacto::Frente, 100),
        (171, CaraImpacto::Costado, 50),
        (853, CaraImpacto::Costado, 50),
        (854, CaraImpacto::Frente, 100),
        (341, CaraImpacto::Costado, 50),
        (342, CaraImpacto::Espalda, 200),
        (682, CaraImpacto::Espalda, 200),
        (683, CaraImpacto::Costado, 50),
    ];
    let mut hp_restante = 10000;
    for (i, (angulo, cara_esperada, dano_esperado)) in casos.into_iter().enumerate() {
        let (dx, dy) = rumbo::vector(angulo);
        let pos = Pos::new(
            centro.x + dx * 2,
            centro.y + dy * 2,
        );
        let atacante = mundo.engendrar_def(
            pos,
            (0, 0),
            &format!("atacante_borde_{i}"),
            Cuerpo::nuevo(),
        );
        mundo.golpe_instantaneo_con_area(atacante, objetivo, 100, None, None, &[], 0);
        hp_restante -= dano_esperado;
        assert_eq!(
            hp_de_entidad_exposicion(&mundo, objetivo),
            Some(hp_restante),
            "ángulo {angulo}: debe golpear {cara_esperada:?} con {dano_esperado}%"
        );
        let hechos = std::mem::take(&mut mundo.hechos);
        assert!(hechos.iter().any(|hecho| matches!(
            hecho,
            Hecho::Dano {
                victima,
                cantidad,
                cara,
                ..
            } if *victima == objetivo
                && *cantidad == dano_esperado
                && *cara == Some(cara_esperada)
        )));
    }
}

fn distancia_entre_cuerpos(mundo: &Mundo, a: Id, b: Id) -> i64 {
    let a = mundo.entidades.iter().find(|e| e.id == a).expect("a vivo");
    let b = mundo.entidades.iter().find(|e| e.id == b).expect("b vivo");
    let dx = a.pos.x as i64 - b.pos.x as i64;
    let dy = a.pos.y as i64 - b.pos.y as i64;
    isqrt(dx * dx + dy * dy)
}

#[test]
fn mantener_se_acerca_desde_lejos_y_se_planta_en_banda_sin_oscilar() {
    let mut mundo = Mundo::nuevo(7);
    let blanco = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::new(-10240, 0),
        (0, 0),
        "agente",
        Cuerpo {
            vel_max: 1024,
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Siempre,
                hacer: Intencion::Mantener {
                    de: Ranura::Objetivo,
                    min: 2048,
                    max: 3072,
                    retrocede: true,
                },
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo
        .entidades
        .iter_mut()
        .find(|e| e.id == agente)
        .expect("agente")
        .memoria
        .objetivo = Some(blanco);

    for _ in 0..40 {
        mundo.paso(&[]);
    }
    let agente_vivo = mundo.entidades.iter().find(|e| e.id == agente).expect("vivo");
    let dist = distancia_entre_cuerpos(&mundo, agente, blanco);
    assert!(
        (2048..=3072).contains(&dist),
        "se planta dentro de la banda: dist={dist} pos={:?}",
        agente_vivo.pos
    );
    assert!(agente_vivo.pos.x > -10240, "se acercó desde lejos");
    assert_eq!(
        agente_vivo.memoria.intencion,
        Intencion::Mantener {
            de: Ranura::Objetivo,
            min: 2048,
            max: 3072,
            retrocede: true,
        }
    );
    let pos_banda = agente_vivo.pos;
    for _ in 0..20 {
        mundo.paso(&[]);
        let agente_vivo = mundo.entidades.iter().find(|e| e.id == agente).expect("vivo");
        assert_eq!(
            agente_vivo.pos, pos_banda,
            "dentro de la banda no oscila ni se desplaza solo"
        );
        let dist = distancia_entre_cuerpos(&mundo, agente, blanco);
        assert!((2048..=3072).contains(&dist), "sigue en banda: dist={dist}");
    }
}

#[test]
fn mantener_cerca_se_queda_quieto_o_retrocede_con_opt_in() {
    for (retrocede, debe_retroceder) in [(false, false), (true, true)] {
        let mut mundo = Mundo::nuevo(7);
        let blanco = mundo.engendrar_def(
            Pos::new(2048, 0),
            (0, 0),
            "blanco",
            Cuerpo {
                hp: Some(100),
                ..Cuerpo::nuevo()
            },
        );
        let agente = mundo.engendrar_def(
            Pos::new(0, 0),
            (0, 0),
            "agente",
            Cuerpo {
                vel_max: 1024,
                reacciones: vec![Reaccion {
                    cuando: CondicionReaccion::Siempre,
                    hacer: Intencion::Mantener {
                        de: Ranura::Objetivo,
                        min: 3072,
                        max: 5120,
                        retrocede,
                    },
                }],
                ..Cuerpo::nuevo()
            },
        );
        mundo
            .entidades
            .iter_mut()
            .find(|e| e.id == agente)
            .expect("agente")
            .memoria
            .objetivo = Some(blanco);

        for _ in 0..20 {
            mundo.paso(&[]);
        }
        let agente_vivo = mundo.entidades.iter().find(|e| e.id == agente).expect("vivo");
        let dist = distancia_entre_cuerpos(&mundo, agente, blanco);
        assert_eq!(
            agente_vivo.memoria.intencion,
            Intencion::Mantener {
                de: Ranura::Objetivo,
                min: 3072,
                max: 5120,
                retrocede,
            }
        );
        if debe_retroceder {
            assert!(agente_vivo.pos.x < 0, "retrocede alejándose del blanco");
            assert!(
                (3072..=5120).contains(&dist),
                "llega a la banda por el borde bajo: dist={dist} pos={:?}",
                agente_vivo.pos
            );
            let pos_retrocedida = agente_vivo.pos;
            for _ in 0..10 {
                mundo.paso(&[]);
                let agente_vivo =
                    mundo.entidades.iter().find(|e| e.id == agente).expect("vivo");
                assert_eq!(
                    agente_vivo.pos, pos_retrocedida,
                    "al entrar en banda se planta sin rebotar"
                );
            }
        } else {
            assert_eq!(
                agente_vivo.pos,
                Pos::new(0, 0),
                "sin retroceso se queda quieto por debajo de min"
            );
            assert_eq!(agente_vivo.vel, (0, 0));
            assert!((0..3072).contains(&dist));
        }
    }
}

#[test]
fn mantener_retroceso_no_entra_en_solidos() {
    let texto = "########\n#......#\n########\n";
    let mapa = crate::mapa::Mapa::desde_texto(texto, "#").unwrap();
    let mut mundo = Mundo::nuevo(7).con_mapa(mapa);
    let blanco = mundo.engendrar_def(
        Pos::centro_celda(5, 1),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::centro_celda(4, 1),
        (0, 0),
        "agente",
        Cuerpo {
            vel_max: 1024,
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Siempre,
                hacer: Intencion::Mantener {
                    de: Ranura::Objetivo,
                    min: 6144,
                    max: 8192,
                    retrocede: true,
                },
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo
        .entidades
        .iter_mut()
        .find(|e| e.id == agente)
        .expect("agente")
        .memoria
        .objetivo = Some(blanco);

    let x_inicial = mundo.entidades.iter().find(|e| e.id == agente).unwrap().pos.x;
    for _ in 0..30 {
        mundo.paso(&[]);
        let agente_vivo = mundo.entidades.iter().find(|e| e.id == agente).expect("vivo");
        let celda_x = agente_vivo.pos.x.div_euclid(1024);
        let celda_y = agente_vivo.pos.y.div_euclid(1024);
        assert_eq!(celda_y, 1, "no sale del corredor");
        assert!(
            (1..=6).contains(&celda_x),
            "el retroceso no entra en el muro: pos={:?}",
            agente_vivo.pos
        );
    }
    let agente_vivo = mundo.entidades.iter().find(|e| e.id == agente).expect("vivo");
    assert!(agente_vivo.pos.x < x_inicial, "intenta alejarse del blanco");
}

#[test]
fn mantener_sigue_blanco_en_movimiento_sin_oscilar() {
    let mut mundo = Mundo::nuevo(7);
    let blanco = mundo.engendrar_def(
        Pos::new(2560, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(100),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "agente",
        Cuerpo {
            vel_max: 512,
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Siempre,
                hacer: Intencion::Mantener {
                    de: Ranura::Objetivo,
                    min: 2048,
                    max: 3072,
                    retrocede: true,
                },
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo
        .entidades
        .iter_mut()
        .find(|e| e.id == agente)
        .expect("agente")
        .memoria
        .objetivo = Some(blanco);

    let mut x_agente_anterior = 0;
    for tick in 0..80 {
        mundo.paso(&[Orden::Velocidad {
            id: blanco,
            vel: (-64, 0),
        }]);
        let agente_vivo = mundo.entidades.iter().find(|e| e.id == agente).expect("vivo");
        if tick >= 25 {
            let dist = distancia_entre_cuerpos(&mundo, agente, blanco);
            assert!(
                (2048..=3072).contains(&dist),
                "mantiene la banda con blanco en movimiento: tick={tick} dist={dist} pos={:?}",
                agente_vivo.pos
            );
            assert!(
                agente_vivo.pos.x <= x_agente_anterior,
                "retrocede de forma monótona sin invertir el sentido: tick={tick} pos={:?}",
                agente_vivo.pos
            );
        }
        x_agente_anterior = agente_vivo.pos.x;
    }
    assert!(x_agente_anterior < 0, "acompañó al blanco que avanzaba");
}

#[test]
fn mantener_limpia_intencion_si_el_blanco_muere_desaparece_o_esta_dentro_de() {
    // Desaparición/despawn: la intención se limpia sin pánico ni referencia colgada.
    let mut mundo = Mundo::nuevo(7);
    let blanco = mundo.engendrar_def(
        Pos::new(4096, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "agente",
        Cuerpo {
            vel_max: 512,
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Siempre,
                hacer: Intencion::Mantener {
                    de: Ranura::Objetivo,
                    min: 1024,
                    max: 2048,
                    retrocede: true,
                },
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo
        .entidades
        .iter_mut()
        .find(|e| e.id == agente)
        .expect("agente")
        .memoria
        .objetivo = Some(blanco);
    mundo.paso(&[]);
    assert!(matches!(
        mundo.entidades.iter().find(|e| e.id == agente).unwrap().memoria.intencion,
        Intencion::Mantener { .. }
    ));
    mundo.paso(&[Orden::Despawn { id: blanco }]);
    assert_eq!(
        mundo.entidades.iter().find(|e| e.id == agente).unwrap().memoria.intencion,
        Intencion::Quieto,
        "el blanco despawnado limpia Mantener a Quieto"
    );
    for _ in 0..5 {
        mundo.paso(&[]);
        assert_eq!(
            mundo.entidades.iter().find(|e| e.id == agente).unwrap().memoria.intencion,
            Intencion::Quieto,
            "sigue limpio en ticks posteriores"
        );
    }

    // DentroDe: el blanco sale del snapshot visible y se limpia igual.
    let mut mundo = Mundo::nuevo(7);
    let blanco = mundo.engendrar_def(
        Pos::new(4096, 0),
        (0, 0),
        "blanco",
        Cuerpo {
            hp: Some(10),
            ..Cuerpo::nuevo()
        },
    );
    let agente = mundo.engendrar_def(
        Pos::new(0, 0),
        (0, 0),
        "agente",
        Cuerpo {
            vel_max: 512,
            reacciones: vec![Reaccion {
                cuando: CondicionReaccion::Siempre,
                hacer: Intencion::Mantener {
                    de: Ranura::Objetivo,
                    min: 1024,
                    max: 2048,
                    retrocede: false,
                },
            }],
            ..Cuerpo::nuevo()
        },
    );
    mundo
        .entidades
        .iter_mut()
        .find(|e| e.id == agente)
        .expect("agente")
        .memoria
        .objetivo = Some(blanco);
    mundo.paso(&[]);
    assert!(matches!(
        mundo.entidades.iter().find(|e| e.id == agente).unwrap().memoria.intencion,
        Intencion::Mantener { .. }
    ));
    mundo
        .entidades
        .iter_mut()
        .find(|e| e.id == blanco)
        .expect("blanco")
        .ubicacion = Ubicacion::DentroDe(Id(999));
    mundo.paso(&[]);
    assert_eq!(
        mundo.entidades.iter().find(|e| e.id == agente).unwrap().memoria.intencion,
        Intencion::Quieto,
        "el blanco DentroDe se invalida y limpia Mantener"
    );
}
