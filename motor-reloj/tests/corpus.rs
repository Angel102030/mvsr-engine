//! El corpus ata con el doc: cada lab de `contenido/labs/` tiene su fila
//! en `docs/CORPUS.md`, carga, y corre determinista (misma orden → mismo
//! estado cuantizado). Si entra un lab nuevo sin fila, falla; si diverge
//! el guion del faro, falla — los rojos se resuelven con
//! `engine`/contenido/docs, jamás re-baseándolo en silencio.

use std::path::PathBuf;
use std::sync::OnceLock;

static MAPAS: OnceLock<()> = OnceLock::new();

use serde_json::Value;

fn raiz_repo() -> PathBuf {
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("motor-reloj cuelga de la raíz del workspace")
        .to_path_buf();
    MAPAS.get_or_init(|| {
        mapa_mvsr::compilar_directorio(&raiz.join("contenido"))
            .map(|_| ())
                .expect("los mapas MVS-R se compilan antes del test")
    });
    raiz
}

/// Los ids de labs versionados con `engine: "mvsr"`.
fn ids_mvsr() -> Vec<String> {
    let mut ids = Vec::new();
    let dir = raiz_repo().join("contenido/labs");
    for entrada in std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("no se lee {}: {error}", dir.display()))
    {
        let entrada = entrada.expect("entrada legible");
        let ruta = entrada.path().join("manifest.json");
        if !ruta.is_file() {
            continue;
        }
        let crudo = std::fs::read_to_string(&ruta)
            .unwrap_or_else(|error| panic!("no se lee {}: {error}", ruta.display()));
        let valor: Value = serde_json::from_str(&crudo)
            .unwrap_or_else(|error| panic!("{} no es JSON: {error}", ruta.display()));
        if valor["engine"].as_str() == Some("mvsr") {
            ids.push(valor["id"].as_str().expect("sin id").to_string());
        }
    }
    ids.sort();
    ids
}

fn bloque_corpus() -> String {
    let doc = std::fs::read_to_string(raiz_repo().join("docs/CORPUS.md"))
        .expect("docs/CORPUS.md vive ahí");
    let inicio = doc
        .find("<!-- tabla:corpus -->")
        .expect("falta el marcador del corpus");
    let resto = &doc[inicio..];
    let fin = resto
        .find("<!-- /tabla:corpus -->")
        .expect("falta el cierre del corpus");
    resto[..fin].to_string()
}

fn ids_del_indice() -> Vec<String> {
    bloque_corpus()
        .lines()
        .filter_map(|linea| {
            let celdas: Vec<&str> = linea.split('|').map(str::trim).collect();
            let id = celdas.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
            Some(id.to_string())
        })
        .collect()
}

#[test]
fn mvsr_en_corpus_tiene_fila() {
    let indice = ids_del_indice();
    for id in ids_mvsr() {
        assert!(
            indice.contains(&id),
            "la entrada MVS-R `{id}` no tiene fila en docs/CORPUS.md"
        );
    }
}

#[test]
fn el_indice_habla_de_mvsr_honestamente() {
    let ids = ids_mvsr();
    if ids.is_empty() {
        return;
    }
    let texto = std::fs::read_to_string(raiz_repo().join("docs/CORPUS.md")).expect("CORPUS.md");
    for id in &ids {
        assert!(
            texto.contains(&format!("`{id}`")),
            "CORPUS.md no nombra `{id}`"
        );
    }
}

/// El faro es el ÚNICO cargador del motor: los parsers a mano
/// de estos tests murieron — si un lab deja de cargar por el faro,
/// no corre ni por aquí ni por el binario.
fn cargar_lab(id: &str) -> motor_reloj::Mundo {
    motor_reloj::faro::cargar(&raiz_repo().join("contenido"), id)
        .unwrap_or_else(|error| panic!("el faro no carga {id}: {error}"))
        .mundo
}

/// Guion canónico del faro: 5 ticks y el estado cuantizado es exacto.
/// El test binario pierde su utilidad si el formato del lab cambia sin
/// querer; que falle delata el drift.
#[test]
fn lab_wire_corre_determinista() {
    let mut mundo = cargar_lab("lab_wire");
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let estado = mundo.estado_cuantizado();
    assert_eq!(
        estado,
        vec![(0, (5, 0), (1024, 0), 0), (1, (10, 4), (0, 0), 0)]
    );
}

/// El cono angular rota cada perdigón dentro de
/// ±48/1024 de vuelta (≈17°) alrededor de la puntería, simétrico, en
/// tiro directo sin destino. Alguno cae a cada lado y ninguno sale
/// del cono (con holgura por el redondeo a enteros del vector).
#[test]
fn lab_dispersion_mvsr_abanico_acotado_y_simetrico() {
    let mut mundo = cargar_lab("lab_dispersion_mvsr");
    // Puntería del tirador al blanco más cercano, en el mismo sistema
    // de ejes que las velocidades (atan2).
    let tirador = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("tirador"))
        .expect("el tirador del lab");
    let (ox, oy) = (tirador.pos.x as f64, tirador.pos.y as f64);
    let blanco = mundo
        .entidades()
        .iter()
        .filter(|e| e.def.as_deref() == Some("blanco_lejos"))
        .min_by_key(|e| {
            (e.pos.x as i64 - tirador.pos.x as i64).abs()
                + (e.pos.y as i64 - tirador.pos.y as i64).abs()
        })
        .expect("el blanco del lab");
    let punteria = (blanco.pos.y as f64 - oy).atan2(blanco.pos.x as f64 - ox);
    let mut offsets: Vec<f64> = Vec::new();
    for _ in 0..45 {
        mundo.paso(&[]);
        for proy in mundo.proyectiles() {
            if proy.def_id == "perdigon_lab" {
                let ang = (proy.vel.1 as f64).atan2(proy.vel.0 as f64);
                let mut off = ang - punteria;
                while off > std::f64::consts::PI {
                    off -= 2.0 * std::f64::consts::PI;
                }
                while off < -std::f64::consts::PI {
                    off += 2.0 * std::f64::consts::PI;
                }
                offsets.push(off.to_degrees());
            }
        }
    }
    assert!(
        offsets.len() >= 8,
        "el tirador disparó durante la ventana: {} observaciones",
        offsets.len()
    );
    let peor = offsets
        .iter()
        .fold(0.0f64, |acc, o| acc.max(o.abs()));
    assert!(
        peor <= 20.0,
        "ningún perdigón sale del cono ±17° (holgura 20°): peor {peor:.1}°"
    );
    assert!(
        offsets.iter().any(|o| *o > 3.0) && offsets.iter().any(|o| *o < -3.0),
        "el abanico es simétrico: hay perdigones a ambos lados de la puntería"
    );
}

/// La regla de evento `disparo` suma calor a la var
/// del tirador (scope propio) sin órdenes del test, y la escala
/// abre el cono más allá del medio-cono declarado (24/1024 de
/// vuelta ≈ 8.4°) sin pasar del ×4 del máximo de la var.
#[test]
fn lab_bloom_mvsr_el_calor_abre_el_cono_sin_driver() {
    let mut mundo = cargar_lab("lab_bloom_mvsr");
    let tirador_antes = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("tirador"))
        .expect("el tirador del lab");
    let (ox, oy) = (tirador_antes.pos.x as f64, tirador_antes.pos.y as f64);
    let blanco = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("blanco_lejos"))
        .expect("el blanco del lab");
    let punteria = (blanco.pos.y as f64 - oy).atan2(blanco.pos.x as f64 - ox);
    let mut peor_temprano = 0.0f64;
    let mut peor_tardio = 0.0f64;
    for tick in 0..60 {
        mundo.paso(&[]);
        for proy in mundo.proyectiles() {
            if proy.def_id == "perdigon_bloom" {
                let ang = (proy.vel.1 as f64).atan2(proy.vel.0 as f64);
                let mut off = ang - punteria;
                while off > std::f64::consts::PI {
                    off -= 2.0 * std::f64::consts::PI;
                }
                while off < -std::f64::consts::PI {
                    off += 2.0 * std::f64::consts::PI;
                }
                if tick < 15 {
                    peor_temprano = peor_temprano.max(off.to_degrees().abs());
                } else {
                    peor_tardio = peor_tardio.max(off.to_degrees().abs());
                }
            }
        }
    }
    let precision = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("tirador"))
        .and_then(|e| e.vars.get("precision").copied())
        .expect("la var de escala del tirador");
    assert!(
        precision > 1024,
        "la regla de evento disparo sumó calor sin órdenes del test: precision={precision}"
    );
    assert!(
        peor_tardio > peor_temprano + 2.0 || peor_tardio > 12.0,
        "el cono se abrió con el calor (temprano {peor_temprano:.1}°, tardío {peor_tardio:.1}°)"
    );
    assert!(
        peor_tardio <= 24.0 * 4.0 * 360.0 / 1024.0 + 4.0,
        "ni con el calor al máximo el cono pasa de ±4× el declarado: {peor_tardio:.1}°"
    );
}

/// El rayo instantáneo exige línea de visión para
/// entrar en lock — el blanco detrás de la columna sólida sale ileso
/// y el visible por el hueco recibe el daño.
#[test]
fn lab_rayo_mvsr_el_muro_corta_el_laser() {
    let mut mundo = cargar_lab("lab_rayo_mvsr");
    for _ in 0..30 {
        mundo.paso(&[]);
    }
    let hp_de = |mundo: &motor_reloj::Mundo, def: &str| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some(def))
            .and_then(|e| e.hp)
            .unwrap_or(0)
    };
    assert_eq!(
        hp_de(&mundo, "blanco_detras"),
        10,
        "detrás del muro nunca hubo lock: el rayo no lo cruza"
    );
    assert!(
        hp_de(&mundo, "blanco_visible") < 10,
        "por el hueco el rayo sí pega: hp={}",
        hp_de(&mundo, "blanco_visible")
    );
}

/// Guion del faro de proyectiles: plantillas y def HP cargados por el
/// faro; el jugador lleva su punto de disparo; HP viaja en el save.
#[test]
fn lab_proyectiles_mvsr_carga_y_engendra_hp() {
    let mundo = cargar_lab("lab_proyectiles_mvsr");
    assert_eq!(mundo.proyectiles().len(), 0);
    assert_eq!(mundo.plantillas_proy().len(), 1);
    let guardado = motor_reloj::SaveMvsr::guardar(&mundo);
    assert!(guardado.entidades.iter().any(|e| e.hp == Some(2)));
    assert!(
        guardado.entidades.iter().any(|e| !e.torretas.is_empty()),
        "el jugador debe llevar su punto de disparo en el save"
    );
}

/// Lab de torretas (6c-3): carga, corre determinista, y tras suficientes
/// ticks el auto-fuego enciende (lock del punto viajaría en el save).
#[test]
fn lab_torretas_mvsr_carga_y_corre_determinista() {
    let mut a = cargar_lab("lab_torretas_mvsr");
    let mut b = cargar_lab("lab_torretas_mvsr");
    for _ in 0..200 {
        a.paso(&[]);
        b.paso(&[]);
    }
    assert_eq!(
        a.estado_torretas(),
        b.estado_torretas(),
        "dos corridas divergen"
    );
    // El lab engendra 6 cuerpos: torre, tanque (con 3 puntos),
    // jugador (con 1 punto twin-stick), ogro, jabali, ogro2.
    let mut total_puntos = 0;
    for (_, puntos) in a.estado_torretas() {
        total_puntos += puntos.len();
    }
    assert_eq!(total_puntos, 5, "torre (1) + tanque (3) + jugador (1)");
}

/// El hacha equipada nace como torreta; desequipar la retira y
/// equipar la devuelve, con la bolsa respetando masa.
#[test]
fn lab_equipo_mvsr_equipa_y_desequipa() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto =
        motor_reloj::faro::cargar(&raiz, "lab_equipo_mvsr").expect("carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let mut mundo = manifiesto.mundo;
    let torretas = |mundo: &motor_reloj::Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == jugador)
            .map(|entidad| entidad.torretas.len())
            .unwrap_or(0)
    };
    assert_eq!(torretas(&mundo), 1, "el hacha nace con torreta");

    let ofertas = motor_reloj::agencia::catalogo_de_actor(&mundo, jugador);
    assert!(
        ofertas.iter().any(|oferta| oferta.id.starts_with("atacar:")),
        "el hacha equipada publica atacar: {ofertas:?}"
    );
    let desequipar = ofertas
        .iter()
        .find(|oferta| oferta.id == "desequipar:mano:hacha")
        .expect("publica desequipar")
        .clone();
    let revision = mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut mundo, jugador, &desequipar.id, revision)
        .expect("desequipar ejecuta");
    assert_eq!(torretas(&mundo), 0, "sin arma no hay torreta");
    assert_eq!(
        mundo
            .contenedores_de(jugador)
            .and_then(|bolsas| bolsas.get("principal"))
            .and_then(|bolsa| bolsa.get("hacha")),
        Some(&1),
        "el hacha cabe en la bolsa (masa 2+2 de 6)"
    );

    let ofertas = motor_reloj::agencia::catalogo_de_actor(&mundo, jugador);
    let equipar = ofertas
        .iter()
        .find(|oferta| oferta.id == "equipar:mano:hacha")
        .expect("publica equipar")
        .clone();
    let revision = mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut mundo, jugador, &equipar.id, revision)
        .expect("equipar ejecuta");
    assert_eq!(torretas(&mundo), 1, "el hacha vuelve a la mano");

    let ofertas = motor_reloj::agencia::catalogo_de_actor(&mundo, jugador);
    let mover = ofertas
        .iter()
        .find(|oferta| {
            oferta.id == format!("depositar:cuerpo:{}:mochila:baya", jugador.0)
        })
        .expect("publica mover a la mochila")
        .clone();
    let revision = mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut mundo, jugador, &mover.id, revision)
        .expect("mueve a la mochila");
    assert_eq!(
        mundo
            .contenedores_de(jugador)
            .and_then(|bolsas| bolsas.get("mochila"))
            .and_then(|bolsa| bolsa.get("baya")),
        Some(&2),
        "la baya se suma a la que ya estaba"
    );
}

/// El catálogo viaja del manifiesto al mundo y el binario conserva
/// los IDs/flags. El runtime no vuelve a leer símbolos de autoría.
#[test]
fn lab_tiles_mvsr_carga_catalogo_ids_y_flags() {
    let mundo = cargar_lab("lab_tiles_mvsr");
    assert_eq!(mundo.tiles().len(), 3);
    assert_eq!(mundo.tile_def(1).map(|def| def.id.as_str()), Some("floor"));
    assert_eq!(mundo.tile_def(2).map(|def| def.id.as_str()), Some("tree"));
    assert_eq!(mundo.tile_def(3).map(|def| def.id.as_str()), Some("wall"));
    let mapa = mundo.mapa().expect("el lab trae mapa");
    assert_eq!(mapa.tile_id(0, 0, 0), Some(3));
    assert_eq!(mapa.tile_id(1, 1, 0), Some(1));
    assert_eq!(mapa.tile_id(2, 2, 0), Some(2));
    assert!(mapa.es_solida(0, 0));
    assert!(!mapa.es_solida(1, 1));
    assert!(mapa.es_solida(2, 2));
}

/// La casilla nace perezosa, se vuelve sparse al escribir y
/// `al_cero` cambia tile/drops una vez. El save v32 rehidrata el
/// override y el mapa de drops.
#[test]
fn lab_casillas_mvsr_ciclo_de_vida_y_save() {
    let raiz = raiz_repo().join("contenido");
    let mut mundo = cargar_lab("lab_casillas_mvsr");
    assert_eq!(mundo.casilla_var(2, 2, "vida"), Some(2));
    assert!(motor_reloj::SaveMvsr::guardar(&mundo).casillas.is_empty());

    let orden = motor_reloj::Orden::Var {
        destino: motor_reloj::VarDestino::Casilla { x: 2, y: 2, entrada: None },
        nombre: "vida".into(),
        op: motor_reloj::VarOp::Add,
        valor: -1,
    };
    mundo.paso(&[orden.clone()]);
    assert_eq!(mundo.casilla_var(2, 2, "vida"), Some(1));
    assert_eq!(mundo.tile_actual(2, 2), Some(3), "tree sigue vivo");
    mundo.paso(&[orden]);
    assert_eq!(mundo.tile_actual(2, 2), Some(2), "stump sustituye al árbol");
    assert!(!mundo.mapa().unwrap().es_solida(2, 2));
    assert_eq!(mundo.casilla_var(2, 2, "vida"), None);
    assert_eq!(mundo.entidades().len(), 0, "el drop va al mapa, no al censo");
    let pila = mundo.drops_en(2, 2);
    assert_eq!(pila.len(), 1);
    assert_eq!(pila[0].item, "rama");
    assert_eq!(pila[0].count, 1);

    let save = motor_reloj::SaveMvsr::guardar(&mundo);
    assert_eq!(save.version, motor_reloj::save::VERSION);

    assert_eq!(save.casillas.len(), 1);
    assert_eq!(save.casillas[0].tile, Some(2));
    assert!(save.casillas[0].vars.is_empty());
    assert_eq!(save.drops.len(), 1);
    assert_eq!(save.drops[0].items[0].item, "rama");
    let fresco = motor_reloj::faro::cargar(&raiz, "lab_casillas_mvsr")
        .expect("carga el lab fresco")
        .mundo;
    let recargado = save.cargar_sobre(fresco).expect("save v32 sobre manifiesto");
    assert_eq!(recargado.tile_actual(2, 2), Some(2));
    assert!(!recargado.mapa().unwrap().es_solida(2, 2));
    assert_eq!(recargado.entidades().len(), 0);
    assert_eq!(recargado.drops_en(2, 2)[0].item, "rama");

    let mut editable = cargar_lab("lab_tiles_mvsr");
    let pared = editable.tile_id("wall").unwrap();
    editable
        .set_tile(1, 1, pared)
        .expect("celda libre");
    assert!(editable.mapa().unwrap().es_solida(1, 1));
    assert!(editable.mapa().unwrap().camino_astar((1, 1), (3, 1)).is_none());
    let suelo = editable.tile_id("floor").unwrap();
    editable.set_tile(1, 1, suelo).unwrap();
    assert!(!editable.mapa().unwrap().es_solida(1, 1));
    assert!(editable.mapa().unwrap().camino_astar((1, 1), (3, 1)).is_some());
    let save = motor_reloj::SaveMvsr::guardar(&editable);
    assert_eq!(save.casillas.len(), 1);
    assert_eq!(save.casillas[0].tile, Some(suelo));
    let fresco = motor_reloj::faro::cargar(&raiz, "lab_tiles_mvsr")
        .expect("carga tiles fresco")
        .mundo;
    let recargado = save.cargar_sobre(fresco).unwrap();
    assert_eq!(recargado.tile_actual(1, 1), Some(suelo));
    assert!(!recargado.mapa().unwrap().es_solida(1, 1));
}

/// Cada entrada de la pila tiene su ficha; `al_cero` de la base no
/// colapsa la cima y el save v32 conserva la entrada.
#[test]
fn lab_pilas_mvsr_estado_por_entrada_y_save() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto = motor_reloj::faro::cargar(&raiz, "lab_pilas_mvsr").expect("carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let mut mundo = manifiesto.mundo;
    let nombre = |mundo: &motor_reloj::Mundo, entrada: u16| {
        mundo
            .tile_en(2, 2, entrada)
            .and_then(|id| mundo.tile_def(id))
            .map(|def| def.id.clone())
    };
    assert_eq!(mundo.entrada_cima(), Some(1));
    assert_eq!(nombre(&mundo, 1).as_deref(), Some("mirador"));
    assert_eq!(nombre(&mundo, 0).as_deref(), Some("arbol"));
    assert_eq!(mundo.casilla_var_en(2, 2, 0, "vida"), Some(2));
    assert_eq!(mundo.casilla_var(2, 2, "vida"), None, "la cima no declara vida");

    let ejecutar = |mundo: &mut motor_reloj::Mundo, oferta: &str| {
        let revision = mundo.revision();
        motor_reloj::agencia::ejecutar_oferta(mundo, jugador, oferta, revision)
    };
    ejecutar(&mut mundo, "celda:2:2:podar").expect("la primera poda escribe la base");
    assert_eq!(mundo.casilla_var_en(2, 2, 0, "vida"), Some(1));
    ejecutar(&mut mundo, "celda:2:2:podar").expect("la segunda poda agota la base");
    assert_eq!(nombre(&mundo, 0).as_deref(), Some("tocon"));
    assert_eq!(nombre(&mundo, 1).as_deref(), Some("mirador"), "la cima no se toca");

    ejecutar(&mut mundo, "celda:2:2:replantar").expect("replantar la base");
    assert_eq!(nombre(&mundo, 0).as_deref(), Some("arbol"));
    assert_eq!(mundo.casilla_var_en(2, 2, 0, "vida"), Some(2), "reset perezoso");

    ejecutar(&mut mundo, "celda:2:2:podar").expect("podar de nuevo");
    let save = motor_reloj::SaveMvsr::guardar(&mundo);
    assert_eq!(save.version, motor_reloj::save::VERSION);

    assert!(save.casillas.iter().any(|casilla| {
        casilla.x == 2 && casilla.y == 2 && casilla.entrada == Some(0)
    }));
    let fresco = motor_reloj::faro::cargar(&raiz, "lab_pilas_mvsr")
        .expect("carga el lab fresco")
        .mundo;
    let recargado = save.cargar_sobre(fresco).expect("save v32 sobre manifiesto");
    assert_eq!(recargado.casilla_var_en(2, 2, 0, "vida"), Some(1));
    assert_eq!(
        recargado
            .tile_actual(2, 2)
            .and_then(|id| recargado.tile_def(id))
            .map(|def| def.id.as_str()),
        Some("mirador")
    );
}

/// Un ítem con `uso` levanta terreno en una celda elegida, cobra y
/// conserva el plano; la oferta dirigida no viene del catálogo.
#[test]
fn lab_planos_mvsr_usa_item_en_celda() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto = motor_reloj::faro::cargar(&raiz, "lab_planos_mvsr").expect("carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let mut mundo = manifiesto.mundo;
    let oferta = motor_reloj::agencia::oferta_usar_en_celda(
        &mundo,
        jugador,
        "plano_muro",
        3,
        2,
    )
    .expect("la oferta dirigida se arma con la celda");
    assert_eq!(oferta.id, "usar:plano_muro:pos:3:2");
    let revision = mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut mundo, jugador, &oferta.id, revision)
        .expect("el plano se usa");
    let tile = mundo
        .tile_actual(3, 2)
        .and_then(|id| mundo.tile_def(id))
        .map(|def| def.id.as_str());
    assert_eq!(tile, Some("muro"));
    let cuerpo = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .expect("el jugador vive");
    assert!(cuerpo.tiene_item("plano_muro", 1), "el plano queda");
    assert_eq!(cuerpo.tiene_item("madera", 2), false, "la madera se cobra");
    assert!(
        motor_reloj::agencia::oferta_usar_en_celda(&mundo, jugador, "plano_muro", 5, 5)
            .is_none(),
        "fuera de rango no hay oferta"
    );
}

/// El foco es transitorio y multiplica `vel_max` mientras se
/// re-manda; sin la orden vuelve a la base. No toca el save.
#[test]
fn lab_enfocar_mvsr_cuesta_velocidad_mientras_se_mantiene() {
    let raiz = raiz_repo().join("contenido");
    let cargar = || {
        let manifiesto =
            motor_reloj::faro::cargar(&raiz, "lab_enfocar_mvsr").expect("carga el lab");
        let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
        (manifiesto.mundo, jugador)
    };
    let x_de = |mundo: &motor_reloj::Mundo, jugador| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == jugador)
            .expect("el jugador vive")
            .pos
            .x
    };

    let (mut sin_foco, jugador) = cargar();
    let inicio = x_de(&sin_foco, jugador);
    for _ in 0..5 {
        sin_foco.paso(&[motor_reloj::Orden::Velocidad {
            id: jugador,
            vel: (2048, 0),
        }]);
    }
    let recorrido_sin = x_de(&sin_foco, jugador) - inicio;
    assert_eq!(recorrido_sin, 5 * 2048);

    let (mut con_foco, jugador) = cargar();
    let inicio = x_de(&con_foco, jugador);
    for _ in 0..5 {
        con_foco.paso(&[
            motor_reloj::Orden::Enfocar {
                id: jugador,
                activo: true,
            },
            motor_reloj::Orden::Velocidad {
                id: jugador,
                vel: (2048, 0),
            },
        ]);
    }
    let recorrido_con = x_de(&con_foco, jugador) - inicio;
    assert_eq!(
        recorrido_con,
        5 * 1024,
        "512/1024 de 2048 = 1024 por tick"
    );
    assert!(
        recorrido_con < recorrido_sin,
        "enfocar cuesta movimiento: {recorrido_con} < {recorrido_sin}"
    );

    // El modo no viaja en el save; el def lo rehidrata al cargar.
    let save = motor_reloj::SaveMvsr::guardar(&con_foco);
    let fresco = motor_reloj::faro::cargar(&raiz, "lab_enfocar_mvsr")
        .expect("carga fresco")
        .mundo;
    let recargado = save.cargar_sobre(fresco).expect("save sobre manifiesto");
    let entidad = recargado
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .expect("el jugador vive");
    assert!(
        entidad.enfocar.is_some(),
        "el coste es contenido y se rehidrata por def"
    );
    assert!(!entidad.enfocando, "el modo transitorio no se guarda");
}

/// La arena FPS cala el disparo libre, el proyectil y el
/// enfriamiento; el blanco recibe daño y las cajas se rompen por
/// `al_impactar` + `al_cero`.
#[test]
fn lab_fps_mvsr_dispara_blancos_y_cajas() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto = motor_reloj::faro::cargar(&raiz, "lab_fps_mvsr").expect("carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let mut mundo = manifiesto.mundo;
    let blanco = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.def.as_deref() == Some("blanco_a"))
        .expect("el blanco norte vive")
        .id;

    let oferta = motor_reloj::agencia::oferta_disparo_en_celda(
        &mundo, jugador, 0, "pistola", 12, 3,
    )
    .expect("el blanco está en alcance");
    motor_reloj::agencia::ejecutar_oferta(&mut mundo, jugador, &oferta.id, oferta.revision)
        .expect("la bala sale");
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    assert_eq!(
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == blanco)
            .expect("el blanco sobrevive al primer tiro")
            .hp,
        Some(1),
        "un tiro descuenta 1 hp"
    );

    let caja = mundo.tile_id("caja").expect("el catálogo declara caja");
    assert_eq!(mundo.tile_actual(3, 2), Some(caja));
    for _ in 0..2 {
        let oferta = motor_reloj::agencia::oferta_disparo_en_celda(
            &mundo, jugador, 0, "pistola", 3, 2,
        )
        .expect("la caja está en alcance");
        motor_reloj::agencia::ejecutar_oferta(&mut mundo, jugador, &oferta.id, oferta.revision)
            .expect("la bala sale");
        for _ in 0..6 {
            mundo.paso(&[]);
        }
    }
    assert_eq!(
        mundo.tile_actual(3, 2),
        Some(
            mundo
                .tile_id("floor")
                .expect("el catálogo declara floor")
        ),
        "dos tiros rompen la caja a piso"
    );
    assert!(!mundo.mapa().unwrap().es_solida(3, 2));
}

/// El disparo libre a la celda del muro descuenta vida y, al cero,
/// el `al_cero` lo cambia a escombro y suelta el drop.
#[test]
fn lab_destruccion_mvsr_dispara_al_muro_y_lo_derrumba() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto =
        motor_reloj::faro::cargar(&raiz, "lab_destruccion_mvsr").expect("carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let mut mundo = manifiesto.mundo;
    let muro = mundo.tile_id("muro").expect("el catálogo declara muro");
    let escombro = mundo
        .tile_id("escombro")
        .expect("el catálogo declara escombro");
    assert_eq!(mundo.tile_actual(7, 3), Some(muro));
    assert!(mundo.mapa().unwrap().es_solida(7, 3));

    let disparar = |mundo: &mut motor_reloj::Mundo| {
        let oferta =
            motor_reloj::agencia::oferta_disparo_en_celda(mundo, jugador, 0, "bala", 7, 3)
                .expect("la celda del muro está en alcance");
        assert_eq!(oferta.id, "disparar:bala:0:px:7680:3584");
        motor_reloj::agencia::ejecutar_oferta(
            mundo,
            jugador,
            &oferta.id,
            oferta.revision,
        )
        .expect("el disparo libre se ejecuta");
        // La bala sale este tick y llega al muro en el siguiente.
        mundo.paso(&[]);
    };

    disparar(&mut mundo);
    assert_eq!(
        mundo.casilla_var(7, 3, "vida"),
        Some(1),
        "el primer disparo descuenta vida"
    );
    assert_eq!(mundo.tile_actual(7, 3), Some(muro), "el muro sigue en pie");

    for _ in 0..10 {
        mundo.paso(&[]);
    }
    disparar(&mut mundo);
    assert_eq!(
        mundo.tile_actual(7, 3),
        Some(escombro),
        "al cero el muro deja escombro"
    );
    assert!(!mundo.mapa().unwrap().es_solida(7, 3));
    assert_eq!(mundo.drops_en(7, 3)[0].item, "piedra");
}

/// La rata suelta rama/madera al mapa; el jugador los toma por
/// celda y el stack sobrevive a save v32.
#[test]
fn lab_drops_mvsr_pickup_y_save() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto = motor_reloj::faro::cargar(&raiz, "lab_drops_mvsr").expect("carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let mut mundo = manifiesto.mundo;
    let rata = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.def.as_deref() == Some("rata"))
        .expect("la rata existe")
        .id;
    mundo.daniar(rata, 1);
    assert!(
        mundo.entidades().iter().all(|entidad| entidad.id != rata),
        "la rata cae"
    );
    let pila = mundo.drops_en(2, 1);
    assert_eq!(pila.len(), 2, "rama y madera en la celda");
    assert_eq!(
        pila.iter().map(|stack| stack.item.as_str()).collect::<Vec<_>>(),
        vec!["madera", "rama"]
    );
    let oferta = motor_reloj::agencia::catalogo_de_actor(&mundo, jugador)
        .into_iter()
        .find(|oferta| oferta.id == "tomar:celda:2:1:rama")
        .expect("el drop de la celda vecina se publica");
    let rev = mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut mundo, jugador, &oferta.id, rev)
        .expect("la rama se toma");
    assert_eq!(
        mundo
            .contenedores_de(jugador)
            .and_then(|bolsas| bolsas.get("principal"))
            .and_then(|bolsa| bolsa.get("rama")),
        Some(&2)
    );
    assert_eq!(mundo.drops_en(2, 1).len(), 1, "queda la madera");
    let save = motor_reloj::SaveMvsr::guardar(&mundo);
    assert_eq!(save.version, motor_reloj::save::VERSION);

    assert_eq!(save.drops.len(), 1);
    let fresco = motor_reloj::faro::cargar(&raiz, "lab_drops_mvsr")
        .expect("carga el lab fresco")
        .mundo;
    let recargado = save.cargar_sobre(fresco).expect("save v32 sobre manifiesto");
    assert_eq!(
        recargado
            .contenedores_de(jugador)
            .and_then(|bolsas| bolsas.get("principal"))
            .and_then(|bolsa| bolsa.get("rama")),
        Some(&2)
    );
    assert_eq!(recargado.drops_en(2, 1)[0].item, "madera");
}

/// El río solo lo cruza quien comparte dominio con la celda; el
/// prado legacy sigue pasando a todos y la máscara del cuerpo se
/// rehidrata por def al cargar (no viaja en el save).
#[test]
fn lab_dominios_mvsr_pasa_por_mascara() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto =
        motor_reloj::faro::cargar(&raiz, "lab_dominios_mvsr").expect("carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let mut mundo = manifiesto.mundo;
    let ave = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.def.as_deref() == Some("ave"))
        .expect("el ave existe")
        .id;
    let dominios_de = |mundo: &motor_reloj::Mundo, id| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == id)
            .expect("la entidad vive")
            .dominios
    };
    let tierra = dominios_de(&mundo, jugador);
    let vuelo = dominios_de(&mundo, ave);
    assert_ne!(tierra, 0, "el caminante declara dominio");
    assert_ne!(vuelo, 0, "el ave declara dominio");
    assert_eq!(tierra & vuelo, 0, "los dominios no se solapan");
    // (2,2) es río; (0,0) es muro por blocks; (1,1) es prado legacy.
    assert!(!mundo.pasa(tierra, 2, 2), "el caminante no pisa el río");
    assert!(
        !mundo.pasa(0, 2, 2),
        "un cuerpo legacy (máscara 0) no cruza una celda con máscara"
    );
    assert!(mundo.pasa(vuelo, 2, 2), "el ave vuela sobre el río");
    assert!(!mundo.pasa(vuelo, 0, 0), "el muro legacy bloquea al ave");
    assert!(mundo.pasa(0, 1, 1), "el prado no declara máscara: pasa legacy");
    assert!(
        mundo
            .puede_mover_a(ave, motor_reloj::Pos::centro_celda(2, 3).into())
            .is_ok(),
        "el ave cruza el río"
    );
    assert!(
        mundo
            .puede_mover_a(jugador, motor_reloj::Pos::centro_celda(1, 3).into())
            .is_err(),
        "el caminante no tiene camino al otro lado"
    );
    mundo.paso(&[motor_reloj::Orden::MoverA {
        id: ave,
        destino: motor_reloj::Pos::centro_celda(2, 3).into(),
    }]);
    assert!(
        !mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == ave)
            .expect("el ave vive")
            .camino
            .is_empty(),
        "el ave recibe el camino que cruza el agua"
    );
    // La máscara es contenido: se rehidrata por def sobre el manifiesto.
    let save = motor_reloj::SaveMvsr::guardar(&mundo);
    assert_eq!(save.version, motor_reloj::save::VERSION, "la versión vigente del sobre");

    let fresco = motor_reloj::faro::cargar(&raiz, "lab_dominios_mvsr")
        .expect("carga fresco")
        .mundo;
    let recargado = save.cargar_sobre(fresco).expect("save v32 sobre manifiesto");
    assert_eq!(dominios_de(&recargado, ave), vuelo);
    assert_eq!(dominios_de(&recargado, jugador), tierra);
}

/// El ataque con `dominios_ataque` solo daña blancos cuyo
/// dominio intersecta; el tanque de tierra (más cerca) sale ileso y
/// el volador (más lejos) recibe el fuego.
#[test]
fn lab_dominios_ataque_mvsr_solo_dana_su_dominio() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto =
        motor_reloj::faro::cargar(&raiz, "lab_dominios_ataque_mvsr").expect("carga el lab");
    let mut mundo = manifiesto.mundo;
    let hp_de = |mundo: &motor_reloj::Mundo, def: &str| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some(def))
            .expect("la entidad existe")
            .hp
    };
    assert_eq!(hp_de(&mundo, "tanque_rojo"), Some(10));
    assert_eq!(hp_de(&mundo, "volador_rojo"), Some(10));
    for _ in 0..12 {
        mundo.paso(&[]);
    }
    assert_eq!(
        hp_de(&mundo, "tanque_rojo"),
        Some(10),
        "el tanque de tierra no es blanco del AA"
    );
    assert!(
        hp_de(&mundo, "volador_rojo") < Some(10),
        "el volador sí recibe el fuego"
    );
}

/// El lab de generación pasiva abona al bando del molino cada
/// `cada` ticks; el molino sin bando acumula pero no abona a nadie y
/// el rojo se queda en su init.
#[test]
fn lab_genera_mvsr_abona_solo_al_bando() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto = motor_reloj::faro::cargar(&raiz, "lab_genera_mvsr").expect("carga el lab");
    let mut mundo = manifiesto.mundo;
    let creditos = |mundo: &motor_reloj::Mundo, bando: &str| {
        mundo
            .stock_de(bando)
            .and_then(|stocks| stocks.get("creditos"))
            .copied()
    };
    assert_eq!(creditos(&mundo, "azul"), Some(10));
    mundo.paso(&[]);
    mundo.paso(&[]);
    assert_eq!(creditos(&mundo, "azul"), Some(10), "aún no vence el período");
    mundo.paso(&[]);
    assert_eq!(
        creditos(&mundo, "azul"),
        Some(17),
        "al tercer tick el molino azul abona 7"
    );
    assert_eq!(
        creditos(&mundo, "rojo"),
        Some(10),
        "el huérfano sin bando no abona a nadie"
    );
}

/// La niebla es pasable por ambos dominios pero solo la vista de
/// vuelo la atraviesa; la percepción con máscara exige LOS y el legacy
/// (máscara 0) conserva el radio.
#[test]
fn lab_los_mvsr_percibe_por_vista() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto = motor_reloj::faro::cargar(&raiz, "lab_los_mvsr").expect("carga el lab");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let mut mundo = manifiesto.mundo;
    let id_de = |mundo: &motor_reloj::Mundo, def: &str| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some(def))
            .unwrap_or_else(|| panic!("el def '{def}' existe"))
            .id
    };
    let ave = id_de(&mundo, "ave");
    let blanco = id_de(&mundo, "blanco");
    let vigia = id_de(&mundo, "vigia");
    let vigia_vuelo = id_de(&mundo, "vigia_vuelo");
    let vista_de = |mundo: &motor_reloj::Mundo, id| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == id)
            .expect("la entidad vive")
            .vista
    };
    let tierra = vista_de(&mundo, jugador);
    let vuelo = vista_de(&mundo, ave);
    assert_ne!(tierra, 0, "el jugador declara vista");
    assert_ne!(vuelo, 0, "el ave declara vista");
    // La niebla de (4,2) tapa la vista de tierra y no la de vuelo.
    assert!(!mundo.ve(tierra, 4, 2));
    assert!(mundo.ve(vuelo, 4, 2));
    assert!(mundo.ve(tierra, 1, 2), "el prado legacy se ve");
    assert!(!mundo.ve(tierra, 0, 0), "el muro legacy no se ve");
    assert!(
        !mundo.linea_visible(tierra, (1, 2), (7, 2)),
        "el jugador no ve al blanco a través de la niebla"
    );
    assert!(
        mundo.linea_visible(vuelo, (2, 1), (7, 2)),
        "el ave ve al blanco"
    );
    // La niebla no es sólida y los dos dominios la pisan: la parada es
    // de vista, no de `blocks` ni de `dominios`.
    assert!(!mundo.mapa().unwrap().es_solida(4, 2));
    assert!(mundo.pasa(tierra, 4, 2));
    assert!(mundo.pasa(vuelo, 4, 2));
    // Ofertas: el jugador no puede apuntar a nadie al este; el ave sí.
    let objetivo_blanco = format!(":cuerpo:{}", blanco.0);
    let ofertas_jugador = motor_reloj::agencia::catalogo_de_actor(&mundo, jugador);
    assert!(
        ofertas_jugador.iter().all(|oferta| {
            !(oferta.id.starts_with("atacar:") && oferta.id.ends_with(&objetivo_blanco))
        }),
        "la oferta contra el blanco no se publica sin LOS: {:?}",
        ofertas_jugador.iter().map(|oferta| &oferta.id).collect::<Vec<_>>()
    );
    let ofertas_ave = motor_reloj::agencia::catalogo_de_actor(&mundo, ave);
    assert!(
        ofertas_ave.iter().any(|oferta| {
            oferta.id.starts_with("atacar:") && oferta.id.ends_with(&objetivo_blanco)
        }),
        "el ave sí publica el ataque contra el blanco"
    );
    // Percepción: el vigía de tierra no adquiere; el de vuelo sí.
    mundo.paso(&[]);
    let objetivo = |mundo: &motor_reloj::Mundo, id| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == id)
            .expect("la entidad vive")
            .memoria
            .objetivo
    };
    assert_eq!(objetivo(&mundo, vigia), None, "la tierra no ve al jugador");
    assert_eq!(
        objetivo(&mundo, vigia_vuelo),
        Some(jugador),
        "el vuelo sí lo ve"
    );
    // La máscara de vista es contenido: se rehidrata al cargar.
    let save = motor_reloj::SaveMvsr::guardar(&mundo);
    let fresco = motor_reloj::faro::cargar(&raiz, "lab_los_mvsr")
        .expect("carga fresco")
        .mundo;
    let recargado = save.cargar_sobre(fresco).expect("save v32 sobre manifiesto");
    assert_eq!(vista_de(&recargado, jugador), tierra);
    assert_eq!(vista_de(&recargado, ave), vuelo);
    assert!(!recargado.ve(tierra, 4, 2));
    assert!(recargado.ve(vuelo, 4, 2));
}

/// El lab del cuerpo prueba la inercia compartida. Dos tiradores
/// idénticos disparan a 10 celdas: la bala `recto` mata su blanco; la
/// bala con `fric: 256` se queda corta y el blanco sobrevive. La
/// plantilla con fric viaja en el save v20.
#[test]
fn lab_cuerpo_mvsr_la_inercia_acorta_el_vuelo() {
    let mut mundo = cargar_lab("lab_cuerpo_mvsr");
    for _ in 0..80 {
        mundo.paso(&[]);
    }
    let vivo = |def: &str| {
        mundo
            .entidades()
            .iter()
            .any(|entidad| entidad.def.as_deref() == Some(def))
    };
    assert!(!vivo("blanco_recto"), "la bala sin fric llega al blanco");
    assert!(vivo("blanco_freno"), "la bala con fric se queda corta");

    let guardado = motor_reloj::SaveMvsr::guardar(&mundo);
    assert!(guardado.version >= 20, "el save ya lleva la plantilla con fric");
    // (purga): las defs nunca viajan en el save; la fricción
    // de la plantilla se lee del manifiesto al cargar sobre él.
    assert!(
        guardado.plantillas_proy.is_empty(),
        "Las defs nunca viajan en el save"
    );
    let cargado = guardado
        .cargar_sobre(cargar_lab("lab_cuerpo_mvsr"))
        .expect("carga sobre el manifiesto del lab");
    assert!(
        cargado
            .plantillas_proy()
            .iter()
            .any(|plantilla| plantilla.id == "con_fric" && plantilla.fric == 256),
        "la fricción de la plantilla viene del manifiesto"
    );
}

/// El bus de hechos alimenta las reglas globales del manifiesto.
/// Un impacto cuenta `dano`, la muerte cuenta `muerte` y el spawn del
/// cron cuenta `aparicion`. `oleadas_hechas` es una var de contenido,
/// no un contador interno del motor.
#[test]
fn lab_eventos_mvsr_cuenta_dano_muerte_y_aparicion() {
    let mut mundo = cargar_lab("lab_eventos_mvsr");
    for _ in 0..30 {
        mundo.paso(&[]);
    }
    assert_eq!(mundo.vars().get("impactos"), Some(&1), "un impacto");
    assert_eq!(mundo.vars().get("muertes"), Some(&1), "una muerte");
    assert_eq!(mundo.vars().get("apariciones"), Some(&1), "una aparición");
    assert!(
        !mundo
            .entidades()
            .iter()
            .any(|entidad| entidad.def.as_deref() == Some("blanco")),
        "el blanco murió"
    );
    let mapa = mundo.mapa().expect("el lab trae mapa");
    assert!(
        (0..mapa.alto()).any(|y| {
            (0..mapa.ancho()).any(|x| {
                mundo
                    .drops_en(x, y)
                    .iter()
                    .any(|stack| stack.item == "chapa" && stack.count == 1)
            })
        }),
        "el blanco suelta su chapa (drops)"
    );
}

/// Recetas de estación. La mesa publica `elaborar` solo si el
/// actor puede pagar; el ejecutor cobra de la bolsa `principal`, produce
/// en ella y aplica las vars de la receta.
#[test]
fn lab_recetas_mvsr_cobra_y_produce() {
    let mut manifiesto = motor_reloj::faro::cargar(&raiz_repo().join("contenido"), "lab_recetas_mvsr")
        .expect("el faro carga el lab de recetas");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let oferta = motor_reloj::agencia::catalogo_de_actor(&manifiesto.mundo, jugador)
        .into_iter()
        .find(|oferta| oferta.id.ends_with(":antorcha"))
        .expect("la antorcha se oferta");
    let revision = manifiesto.mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut manifiesto.mundo, jugador, &oferta.id, revision)
        .expect("la antorcha se elabora");
    let bolsa = manifiesto
        .mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .expect("el jugador vive")
        .contenedores["principal"]
        .clone();
    assert_eq!(bolsa.get("antorcha"), Some(&1));
    assert!(!bolsa.contains_key("rama"), "la rama se cobró");
    assert!(!bolsa.contains_key("fibra"), "la fibra se cobró");

    let oferta = motor_reloj::agencia::catalogo_de_actor(&manifiesto.mundo, jugador)
        .into_iter()
        .find(|oferta| oferta.id.ends_with(":calentarse"))
        .expect("calentarse se oferta con la madera restante");
    let revision = manifiesto.mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut manifiesto.mundo, jugador, &oferta.id, revision)
        .expect("calentarse se ejecuta");
    assert_eq!(manifiesto.mundo.vars().get("frio"), Some(&0));

    // hp_max: el vendaje cura 3 pero el tope es 5; la vida no se recorta
    // por debajo del tope ni lo supera.
    let oferta = motor_reloj::agencia::catalogo_de_actor(&manifiesto.mundo, jugador)
        .into_iter()
        .find(|oferta| oferta.id == "usar:vendaje")
        .expect("el vendaje se oferta");
    let revision = manifiesto.mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut manifiesto.mundo, jugador, &oferta.id, revision)
        .expect("el vendaje se usa");
    let hp = manifiesto
        .mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .and_then(|entidad| entidad.hp);
    assert_eq!(hp, Some(5), "heal con tope");
}

/// El cron con condición y acciones. `n` sube de 0 a 2 y se
/// apaga; `hora` incrementa y al llegar a 23 hace wrap a 0 sumando día.
#[test]
fn lab_cron_mvsr_condiciones_y_wrap() {
    let mut manifiesto = motor_reloj::faro::cargar(&raiz_repo().join("contenido"), "lab_cron_mvsr")
        .expect("el faro carga el lab de cron");
    // El tick 0 no dispara (contrato previo del cron); el primer tick
    // con reglas es el 1.
    for _ in 0..5 {
        let ordenes = manifiesto.aplicar_cron();
        manifiesto.mundo.paso(&ordenes);
    }
    let vars = manifiesto.mundo.vars();
    assert_eq!(vars.get("n"), Some(&3), "la condición apaga la regla");
    assert_eq!(vars.get("dia"), Some(&1), "el wrap sumó un día");
    assert_eq!(vars.get("hora"), Some(&2), "el reloj sigue tras el wrap");
    // CronAccion damage/heal: 3 daños (n 0..2) y 1 cura (n 3) en los
    // 5 ticks efectivos (el tick 0 no dispara).
    let hp = manifiesto
        .mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.def.as_deref() == Some("jugador"))
        .and_then(|entidad| entidad.hp);
    assert_eq!(hp, Some(8), "damage/heal del cron al asiento");
}

/// Percepción + reacciones. Las dos fieras perciben al jugador
/// en el mismo motor; la tabla del ciervo fija `huir` y la del lobo
/// `perseguir`. Sin verbos de juego: la intención mueve el steering.
#[test]
fn lab_reacciones_mvsr_huye_y_persigue() {
    let mut mundo = cargar_lab("lab_reacciones_mvsr");
    for _ in 0..20 {
        mundo.paso(&[]);
    }
    let x = |def: &str| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some(def))
            .map(|entidad| entidad.pos.x)
            .unwrap_or_else(|| panic!("{def} vive"))
    };
    assert!(x("ciervo") < 6656, "el ciervo huye hacia la izquierda");
    assert!(x("lobo") > 3584, "el lobo persigue hacia la derecha");
}

/// El utility puntúa el catálogo real y el consumidor ejecuta la
/// oferta ganadora. El tirador elige el blanco más cercano; el golpe
/// entra por el mismo `ejecutar_oferta` del humano.
#[test]
fn lab_utilidad_mvsr_elige_el_blanco_mas_cercano() {
    let manifiesto = motor_reloj::faro::cargar(&raiz_repo().join("contenido"), "lab_utilidad_mvsr")
        .expect("el faro carga el lab de utility");
    let tirador = manifiesto.jugador_vivo().expect("el lab declara tirador");
    let oferta = motor_reloj::agencia::mejor_oferta(&manifiesto.mundo, tirador)
        .expect("hay una oferta que puntúa");
    let blanco = |def: &str| {
        manifiesto
            .mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some(def))
            .unwrap_or_else(|| panic!("{def} vive"))
            .id
    };
    assert!(
        matches!(
            &oferta.accion,
            motor_reloj::agencia::Accion::Atacar { objetivo, .. }
                if *objetivo == blanco("blanco_a")
        ),
        "el más cercano gana"
    );

    let revision = manifiesto.mundo.revision();
    let mut mundo = manifiesto.mundo.clone();
    motor_reloj::agencia::ejecutar_oferta(&mut mundo, tirador, &oferta.id, revision)
        .expect("la oferta ganadora se ejecuta");
    for _ in 0..5 {
        mundo.paso(&[]);
    }
    let hp = |def: &str| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.def.as_deref() == Some(def))
            .and_then(|entidad| entidad.hp)
    };
    assert_eq!(hp("blanco_a"), Some(1), "el cercano recibe el golpe");
    assert_eq!(hp("blanco_b"), Some(2), "el resto no se toca");
    assert_eq!(hp("blanco_c"), Some(2), "el resto no se toca");
}

/// El utility general puntúa ofertas con rasgos reales. El agente
/// herido elige `Usar` (venda), y ya curado elige `Atacar`; el `verbo`
/// filtra y las ofertas sin rasgo no ganan.
#[test]
fn lab_utilidad_general_elige_usar_y_luego_atacar() {
    let manifiesto = motor_reloj::faro::cargar(
        &raiz_repo().join("contenido"),
        "lab_utilidad_general_mvsr",
    )
    .expect("el faro carga el utility general");
    let agente = manifiesto.jugador_vivo().expect("el lab declara agente");
    let mut mundo = manifiesto.mundo.clone();
    let oferta = motor_reloj::agencia::mejor_oferta(&mundo, agente)
        .expect("hay una oferta que puntúa");
    assert!(
        matches!(
            &oferta.accion,
            motor_reloj::agencia::Accion::Usar { item } if item == "venda"
        ),
        "herido elige curarse: {:?}",
        oferta.accion
    );
    let revision = mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut mundo, agente, &oferta.id, revision)
        .expect("la venda se usa");
    let hp = |mundo: &motor_reloj::Mundo| {
        mundo
            .entidades()
            .iter()
            .find(|entidad| entidad.id == agente)
            .and_then(|entidad| entidad.hp)
    };
    assert_eq!(hp(&mundo), Some(5), "2 + 3 de la venda");

    let oferta = motor_reloj::agencia::mejor_oferta(&mundo, agente)
        .expect("curado hay ataque");
    assert!(
        matches!(
            &oferta.accion,
            motor_reloj::agencia::Accion::Atacar { .. }
        ),
        "curado elige atacar: {:?}",
        oferta.accion
    );
    let revision = mundo.revision();
    motor_reloj::agencia::ejecutar_oferta(&mut mundo, agente, &oferta.id, revision)
        .expect("el ataque se ejecuta");
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    let blanco = mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.def.as_deref() == Some("blanco"))
        .and_then(|entidad| entidad.hp);
    assert_eq!(blanco, Some(9), "la piedra llega al blanco");
}

/// Guion del chase: carga el def completo (vel_max/giro/fric/perseguir),
/// ancla el mapa sólido, y en 30 ticks el perseguidor se acerca al
/// jugador; otro pase idéntico produce el mismo estado (determinismo).
#[test]
fn lab_chase_corre_determinista() {
    let mut a = cargar_lab("lab_chase");
    let mut b = cargar_lab("lab_chase");
    for _ in 0..30 {
        a.paso(&[]);
        b.paso(&[]);
    }
    assert_eq!(
        a.estado_cuantizado(),
        b.estado_cuantizado(),
        "dos corridas divergen"
    );

    let estado = a.estado_cuantizado();
    let manhattan = |id: usize| {
        let jugador = estado[0].1;
        let mob = estado[id].1;
        (jugador.0 - mob.0).abs() + (jugador.1 - mob.1).abs()
    };
    assert!(
        manhattan(1) < (30 - 4) + (17 - 5),
        "el ogro no se acerca: {estado:?}"
    );
    assert!(
        manhattan(2) < (23 - 4) + (19 - 17),
        "el jabalí no se acerca: {estado:?}"
    );
}

/// Lab TD: carga y corrida determinista; tras un par de oleadas
/// engenderadas (~500 ticks) el mundo sigue produciendo estado idéntico.
#[test]
fn lab_td_mvsr_engendra_oleadas_y_corre_determinista() {
    let mut a = cargar_lab("lab_td_mvsr");
    let mut b = cargar_lab("lab_td_mvsr");
    for _ in 0..600 {
        a.paso(&[]);
        b.paso(&[]);
    }
    assert_eq!(
        a.estado_cuantizado(),
        b.estado_cuantizado(),
        "dos corridas divergen"
    );
    assert_eq!(
        a.vars().get("oleadas_hechas").copied(),
        b.vars().get("oleadas_hechas").copied(),
    );
    // W1 (tick 120) y W2 (tick 480) engenderaron en ambos mundos.
    assert_eq!(
        a.vars().get("oleadas_hechas"),
        Some(&2),
        "dos oleadas engenderadas por tick 500"
    );
    // Entidades vivas: cristal (1) + spawns w1+w2 (menos las que ya impactó nada).
    assert!(
        a.entidades().len() >= 4,
        "mínimo cristal + jabalíes W1 + W2"
    );
}

/// Contrato de agencia (Content 3f): toda oferta que el catálogo publica
/// para el jugador declarado se puede ejecutar en el mismo estado. Si el
/// catálogo promete algo que el ejecutor rechaza, este test lo delata.
#[test]
fn toda_oferta_publicada_se_ejecuta() {
    for id in ids_mvsr() {
        let manifiesto = motor_reloj::faro::cargar(&raiz_repo().join("contenido"), &id)
            .unwrap_or_else(|error| panic!("el faro no carga {id}: {error}"));
        let Some(jugador) = manifiesto.jugador_vivo() else {
            continue;
        };
        let revision = manifiesto.mundo.revision();
        for oferta in motor_reloj::agencia::catalogo_de_actor(&manifiesto.mundo, jugador) {
            let mut mundo = manifiesto.mundo.clone();
            let resultado = motor_reloj::agencia::ejecutar_oferta(
                &mut mundo,
                jugador,
                &oferta.id,
                revision,
            );
            assert!(
                resultado.is_ok(),
                "{id}: la oferta `{}` no se ejecuta: {resultado:?}",
                oferta.id
            );
        }
    }
}

/// Equipos explícitos: el lab declara dos bandos aliados bajo `alianza`
/// y un bando ajeno; el mundo publica el mapa y respeta la alianza.
#[test]
fn lab_equipos_mvsr_expone_el_mapa_explicito() {
    let manifiesto =
        motor_reloj::faro::cargar(&raiz_repo().join("contenido"), "lab_equipos_mvsr")
            .expect("el faro carga el lab de equipos");
    let mundo = &manifiesto.mundo;
    assert!(mundo.mismo_equipo(Some("azul"), Some("azul-2")));
    assert!(!mundo.mismo_equipo(Some("azul"), Some("rojo")));
    let equipos = mundo.equipos_por_bando();
    assert_eq!(equipos.get("azul").map(String::as_str), Some("alianza"));
    assert_eq!(equipos.get("azul-2").map(String::as_str), Some("alianza"));
    assert_eq!(equipos.get("rojo").map(String::as_str), Some("rojo"));
}

/// C1: el lab de bandos carga con stocks por bando y el jugador
/// lleva el bando declarado; el estado ya puede publicar ambos.
#[test]
fn lab_rts_bandos_carga_stocks_y_bando() {
    let manifiesto = motor_reloj::faro::cargar(&raiz_repo().join("contenido"), "lab_rts_bandos")
        .expect("el faro carga el lab de bandos");
    assert_eq!(
        manifiesto
            .mundo
            .stock_de("azul")
            .and_then(|stock| stock.get("chatarra")),
        Some(&10)
    );
    assert_eq!(
        manifiesto
            .mundo
            .stock_de("rojo")
            .and_then(|stock| stock.get("chatarra")),
        Some(&5)
    );
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let bando = manifiesto
        .mundo
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .and_then(|entidad| entidad.bando.as_deref());
    assert_eq!(bando, Some("azul"));
}

/// C2: A* determinista y seguidor de camino. La unidad debe rodear
/// los muros, llegar a la meta y soltar el camino; dos corridas
/// idénticas terminan en el mismo estado.
#[test]
fn lab_rts_path_camina_con_astar() {
    let raiz = raiz_repo().join("contenido");
    let manifiesto = motor_reloj::faro::cargar(&raiz, "lab_rts_path")
        .expect("el faro carga el lab de pathfinding");
    let jugador = manifiesto.jugador_vivo().expect("el lab declara jugador");
    let meta = motor_reloj::Pos::new(8 * 1024 + 512, 5 * 1024 + 512);
    let mut a = manifiesto.mundo.clone();
    let mut b = manifiesto.mundo;
    let orden = [motor_reloj::Orden::MoverA {
        id: jugador,
        destino: meta.into(),
    }];
    a.paso(&orden);
    b.paso(&orden);
    let camino = a
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .expect("la unidad existe")
        .camino
        .clone();
    assert!(camino.len() > 2, "el camino rodea los muros: {camino:?}");
    for _ in 0..120 {
        a.paso(&[]);
        b.paso(&[]);
    }
    assert_eq!(
        a.estado_cuantizado(),
        b.estado_cuantizado(),
        "dos corridas con el mismo A* coinciden"
    );
    let unidad = a
        .entidades()
        .iter()
        .find(|entidad| entidad.id == jugador)
        .expect("la unidad existe");
    assert!(unidad.camino.is_empty(), "al llegar suelta el camino");
    assert!(
        (unidad.pos.x - meta.x).abs() <= 1024 && (unidad.pos.y - meta.y).abs() <= 1024,
        "la unidad llega cerca de la meta: {:?}",
        unidad.pos
    );
}

/// Capas de armadura: el lab combina una capa base (`escudo`, que deja
/// pasar el perforante) con la capa del ítem equipado (`blindaje`,
/// [50,50]) y el cron golpea cada 5 ticks; en 11 pasos (ticks 5 y 10)
/// el blindaje drena 2 por golpe y la vida pierde 2 por golpe.
#[test]
fn lab_armadura_mvsr_capas_base_y_equipo() {
    let mut mundo = cargar_lab("lab_armadura_mvsr");
    for _ in 0..11 {
        mundo.paso(&[]);
    }
    let jugador = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("jugador"))
        .expect("jugador del lab");
    assert_eq!(jugador.vars.get("escudo"), Some(&10), "escudo [0,100] no se consume");
    assert_eq!(jugador.vars.get("blindaje"), Some(&6), "coraza drena 2 por golpe");
    assert_eq!(jugador.hp, Some(26), "el resto pasa a la vida");
}

#[test]
fn lab_apoyo_mvsr_politica_aliados_y_efecto_inmediato_end_to_end() {
    let mut mundo = cargar_lab("lab_apoyo_mvsr");
    for _ in 0..20 {
        mundo.paso(&[]);
    }
    let hp_de = |mundo: &motor_reloj::Mundo, def: &str| {
        mundo
            .entidades()
            .iter()
            .find(|e| e.def.as_deref() == Some(def))
            .and_then(|e| e.hp)
    };
    assert_eq!(hp_de(&mundo, "sanador"), Some(10), "el dueño del apoyo no se cura a sí mismo");
    assert_eq!(hp_de(&mundo, "enemigo"), Some(5), "la política aliados salta al enemigo");
    assert_eq!(hp_de(&mundo, "aliado_herido"), Some(9), "el dardo cura 4 al aliado herido (5+4)");
    // Guardar/cargar el estado final conserva la política y la vida.
    let texto = motor_reloj::SaveMvsr::guardar(&mundo)
        .to_string()
        .expect("save del lab");
    let cargado = motor_reloj::SaveMvsr::from_str(&texto)
        .expect("parseo")
        .cargar()
        .expect("carga");
    let aliado = cargado
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("aliado_herido"))
        .expect("aliado");
    let ataque = cargado
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("sanador"))
        .and_then(|e| e.torretas[0].ataque.as_ref())
        .expect("ataque");
    assert_eq!(aliado.hp, Some(9));
    assert_eq!(
        ataque.politica_blanco,
        motor_reloj::PoliticaBlanco::Aliados
    );
}
