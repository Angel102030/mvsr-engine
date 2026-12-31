//! Gate de escala C3: escalones 200 → 1000 → 2000 unidades
//! vivas en un mapa 3000×3000 tipo XL (río sólido con puentes),
//! con el ejército real del contenido —soldados de una torreta y
//! tanques de cuatro— cruzando hacia el líder enemigo con
//! `perseguir` fijo (peor caso de navegación, como el C4)
//! y las torretas resolviendo blanco cada tick.
//!
//! Es una medición, no un test de candado: corre ignorado y solo
//! tiene sentido en release.
//! `cargo test --release -p motor-reloj --test escala -- --ignored --nocapture`

use std::collections::HashMap;
use std::time::Instant;

use motor_reloj::{
    AtaqueDef, Colision, Cuerpo, Mapa, Mundo, Objetivo, Orden, Pos, ProyectilDef, TipoAtaque,
    Torreta,
};

const LADO: i32 = 3000;
const PRESUPUESTO_MS: f64 = 50.0;

fn mapa_xl_3000() -> Mapa {
    let mut filas: Vec<String> = Vec::with_capacity(LADO as usize);
    for y in 0..LADO {
        let mut fila = String::with_capacity(LADO as usize);
        let cx = 1500 + (90.0 * (y as f64 / 500.0).sin()) as i32;
        let puente = (500..504).contains(&y) || (1500..1504).contains(&y) || (2496..2500).contains(&y);
        for x in 0..LADO {
            let borde = x == 0 || y == 0 || x == LADO - 1 || y == LADO - 1;
            let rio = (x - cx).abs() < 8;
            let mut c = '.';
            if borde || (rio && !puente) {
                c = '#';
            } else if puente && (x - cx).abs() < 30 {
                c = '=';
            } else {
                // Manchones de bosque deterministas (sin RNG global).
                let h = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263)) as u32;
                if h % 89 == 0 {
                    c = 'T';
                }
            }
            fila.push(c);
        }
        filas.push(fila);
    }
    let texto = filas.join("\n");
    let bytes = mapa_mvsr::compilar_mapa(&texto, "#").expect("mapa XL 3000 válido");
    let ruta = std::env::temp_dir().join(format!("mvsr-escala-{}.map.bin", std::process::id()));
    std::fs::write(&ruta, bytes).expect("escribe el binario de escala");
    let mapa = Mapa::desde_binario(&ruta).expect("carga el binario de escala");
    std::fs::remove_file(ruta).ok();
    mapa
}

fn ataque(id: &str, alcance: i32, cadencia: u32) -> AtaqueDef {
    AtaqueDef {
        id: id.into(),
        tipo: TipoAtaque::Proyectil,
        alcance,
        cadencia,
        danio: 0,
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
        politica_blanco: Default::default(),
        efectos: Vec::new(),
        engendra: None,
        sin_los: false,
        empuje_blanco: 0,
    }
}

fn torreta(offset: (i32, i32), canon: i32, ataque: AtaqueDef, en: &[&str]) -> Torreta {
    Torreta {
        offset,
        giro: 1024,
        arco: None,
        canon,
        ataque: Some(ataque),
        objetivo: Some(Objetivo::Cercano {
            cercano: true,
            en: en.iter().map(|s| s.to_string()).collect(),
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
        manual_rumbo: None,
        manual_ticks: 0,
        ticks_sin_lock: 0,
        descanso: None,
        descanso_dir: 0,
        descanso_pausa: 0,
        predecir: false,
    }
}

fn cuerpo_lider(bando: &str) -> Cuerpo {
    Cuerpo {
        anclado: true,
        radio: 700,
        hp: Some(1_000_000),
        hp_max: Some(1_000_000),
        bando: Some(bando.into()),
        ..Cuerpo::nuevo()
    }
}

fn cuerpo_unidad(bando: &str, tanque: bool, lider_enemigo: &str) -> Cuerpo {
    let (en_soldado, en_tanque, en_lider): (&str, &str, &str) = if bando == "azul" {
        ("soldado_rojo", "tanque_rojo", "lider_rojo")
    } else {
        ("soldado_azul", "tanque_azul", "lider_azul")
    };
    let en: Vec<&str> = vec![en_soldado, en_tanque, en_lider];
    let torretas = if tanque {
        vec![
            torreta((256, 0), 512, ataque("obus", 10240, 60), &en),
            torreta((-256, -192), 256, ataque("bala", 8192, 20), &en),
            torreta((-256, 192), 256, ataque("bala", 8192, 20), &en),
            torreta((0, -256), 256, ataque("bala", 8192, 20), &en),
        ]
    } else {
        vec![torreta((0, 0), 0, ataque("bala", 8192, 20), &en)]
    };
    Cuerpo {
        vel_max: if tanque { 1280 } else { 1536 },
        agilidad: if tanque { 768 } else { 1024 },
        radio: if tanque { 500 } else { 300 },
        hp: Some(1_000_000),
        hp_max: Some(1_000_000),
        bando: Some(bando.into()),
        perseguir: Some(Objetivo::Fijo(lider_enemigo.into())),
        torretas,
        resistencias: HashMap::new(),
        ..Cuerpo::nuevo()
    }
}

fn medir(total: usize) -> (f64, f64, usize) {
    let mut mundo = Mundo::nuevo(106)
        .con_mapa(mapa_xl_3000())
        .con_proyectiles(vec![
            ProyectilDef {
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
            },
            ProyectilDef {
                hereda_velocidad: 0,
                id: "obus".into(),
                vel: 1536,
                vel_inicial: None,
                acel: 0,
                ttl: 40,
                danio: 4,
                canal: None,
                radio: 192,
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

    let por_bando = total / 2;
    for (bando, espejo, lider_propio, lider_rival) in [
        ("azul", false, "lider_azul", "lider_rojo"),
        ("rojo", true, "lider_rojo", "lider_azul"),
    ] {
        let lider_x = if espejo { 2799 } else { 200 };
        mundo.engendrar_def(
            Pos::centro_celda(lider_x, 1500),
            (0, 0),
            lider_propio,
            cuerpo_lider(bando),
        );
        for i in 0..por_bando {
            let columna = (i % 40) as i32;
            let fila = (i / 40) as i32;
            let dx = 200 + columna * 3;
            let x = if espejo { 2799 - dx } else { dx };
            let y = 1200 + fila * 3;
            // 80% soldado, 20% tanque: la mezcla del ejército XL.
            let tanque = i % 5 == 4;
            let def = if tanque {
                if espejo { "tanque_rojo" } else { "tanque_azul" }
            } else if espejo {
                "soldado_rojo"
            } else {
                "soldado_azul"
            };
            mundo.engendrar_def(
                Pos::centro_celda(x, y),
                (0, 0),
                def,
                cuerpo_unidad(bando, tanque, lider_rival),
            );
        }
    }

    // Régimen: el primer tick puebla los campos de flujo (9M
    // celdas, una vez por destino) y queda fuera de la medición,
    // igual que en el criterio.
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    let mut suma = 0.0;
    let mut maxima = 0.0f64;
    for _ in 0..20 {
        let inicio = Instant::now();
        mundo.paso(&[]);
        let ms = inicio.elapsed().as_secs_f64() * 1000.0;
        suma += ms;
        maxima = maxima.max(ms);
    }
    (suma / 20.0, maxima, mundo.entidades().len())
}

#[test]
#[ignore = "gate de escala en release: cargo test --release -p motor-reloj --test escala -- --ignored --nocapture"]
fn escalones_de_escala() {
    // 24 = densidad shooter 4v4 con refuerzos (spike Corte shooter):
    // el escalón que acota el costo por tick del juego real.
    // `ESCALA_TOTALES=7000` (o lista separada por comas) permite medir
    // otros tamaños sin tocar el gate por defecto.
    let totales: Vec<usize> = match std::env::var("ESCALA_TOTALES") {
        Ok(v) => {
            let parsed: Vec<usize> = v
                .split(',')
                .filter_map(|s| s.trim().parse().ok())
                .filter(|&n| n > 0)
                .collect();
            if parsed.is_empty() {
                vec![24, 200, 1000, 2000]
            } else {
                parsed
            }
        }
        Err(_) => vec![24, 200, 1000, 2000],
    };
    for total in totales {
        let (media, maxima, vivas) = medir(total);
        println!(
            "escala {total}: {vivas} entidades, media {media:.2} ms/tick, max {maxima:.2} ms/tick (presupuesto {PRESUPUESTO_MS} ms)"
        );
        assert!(
            media <= PRESUPUESTO_MS,
            "escalón {total}: media {media:.2} ms/tick sobre el presupuesto"
        );
    }
}

fn mapa_patron(n: i32, ciudad: bool) -> Mapa {
    let mut filas: Vec<String> = Vec::with_capacity(n as usize);
    for y in 0..n {
        let mut fila = String::with_capacity(n as usize);
        for x in 0..n {
            let muro = ciudad
                && ((x % 32 == 0 && y % 16 != 8) || (y % 32 == 0 && x % 16 != 8))
                || x == 0 || y == 0 || x == n - 1 || y == n - 1;
            fila.push(if muro { '#' } else { '.' });
        }
        filas.push(fila);
    }
    let texto = filas.join("\n");
    let bytes = mapa_mvsr::compilar_mapa(&texto, "#").expect("mapa L0 valido");
    let ruta = std::env::temp_dir().join(format!("mvsr-l0-{}-{n}-{ciudad}.map.bin", std::process::id()));
    std::fs::write(&ruta, bytes).expect("escribe binario L0");
    let mapa = Mapa::desde_binario(&ruta).expect("carga binario L0");
    std::fs::remove_file(ruta).ok();
    mapa
}

/// L0 del frente de escala gigante (análisis externo 2026-12-13):
/// costes unitarios de navegación en frío — campo BFS completo,
/// A* de ruta larga y paso físico con 1024 inertes — en 64²/256²/
/// 1000² abierto y tipo ciudad. En release:
/// `cargo test --release -p motor-reloj --test escala l0_costos -- --ignored --nocapture`
#[test]
#[ignore = "maraton L0: mediciones de coste de navegacion en release"]
fn l0_costos_unitarios() {
    for &n in &[64i32, 256, 1000] {
        for ciudad in [false, true] {
            let mapa = mapa_patron(n, ciudad);
            let mundo = Mundo::nuevo(1).con_mapa(mapa.clone());
            // +1: el centro exacto cae en muro del patron en 64/256.
            let centro = (n / 2 + 1, n / 2 + 1);

            let t = Instant::now();
            let campo = mundo.campo_hacia(centro, 0, 409);
            let ms_campo = t.elapsed().as_secs_f64() * 1e3;
            let mb_campo = campo.len() as f64 * 4.0 / 1e6;
            let alcanzables = campo.iter().filter(|d| **d != u32::MAX).count();

            let t = Instant::now();
            let camino = mapa.camino_astar((1, 1), centro);
            let ms_astar = t.elapsed().as_secs_f64() * 1e3;

            println!(
                "L0 n={n} ciudad={ciudad} campo={ms_campo:.1}ms {mb_campo:.1}MB alc={alcanzables} astar={ms_astar:.1}ms len={}",
                camino.as_ref().map(|c| c.len()).unwrap_or(0)
            );
        }
    }

    // Paso fisico con 1024 inertes en 1000x1000 abierto (30 pasos).
    let mut mundo = Mundo::nuevo(1).con_mapa(mapa_patron(1000, false));
    for i in 0..1024i32 {
        let x = (i % 32) * 31 + 16;
        let y = (i / 32) * 31 + 16;
        mundo.engendrar_def(Pos::centro_celda(x, y), (0, 0), "inercia", Cuerpo::nuevo());
    }
    let t = Instant::now();
    for _ in 0..30 {
        mundo.paso(&[]);
    }
    let ms_paso = t.elapsed().as_secs_f64() * 1e3 / 30.0;
    println!("L0 paso 1024 inertes en 1000x1000 abierto: {ms_paso:.2} ms/paso (30 pasos)");
}

fn rss_mb_l0() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for linea in s.lines() {
        if let Some(rest) = linea.strip_prefix("VmHWM:") {
            return rest.trim().trim_end_matches(" kB").trim().parse::<u64>().unwrap_or(0) / 1024;
        }
    }
    0
}

/// L3-lite (análisis externo): terreno sintético 10,000² patrón ciudad
/// sin entidades — tiempo/memoria de generación, tamaño del `.map.bin`
/// y costo de carga densa en runtime (el `Mapa` expande a u16+bool por
/// celda: ~3 bytes/celda). En release:
/// `cargo test --release -p motor-reloj --test escala l3_terreno -- --ignored --nocapture`
#[test]
#[ignore = "maraton L3: terreno sintetico 10000x10000 en release"]
fn l3_terreno_sintetico_10000() {
    let n: i32 = 10000;
    let t = Instant::now();
    let mut texto = String::with_capacity((n as usize) * (n as usize + 1));
    for y in 0..n {
        for x in 0..n {
            let muro = (x % 32 == 0 && y % 16 != 8)
                || (y % 32 == 0 && x % 16 != 8)
                || x == 0 || y == 0 || x == n - 1 || y == n - 1;
            texto.push(if muro { '#' } else { '.' });
        }
        texto.push('\n');
    }
    let ms_texto = t.elapsed().as_secs_f64() * 1e3;
    let mb_texto = texto.len() as f64 / 1e6;
    println!("L3 texto 10000x10000: {ms_texto:.0}ms {mb_texto:.0}MB");

    let t = Instant::now();
    let bytes = match mapa_mvsr::compilar_mapa(&texto, "#") {
        Ok(bytes) => bytes,
        Err(e) if e.to_string().contains("presupuesto de carga") => {
            // Hallazgo L3 (2026-12-13): el formato v1 topa la
            // materializacion en 256 MB (ids u16 + flags): a 10000²
            // son ~300 MB y la cabecera lo rechaza. El techo actual
            // de mapa plano es ~9200²; 10k² exige subir el presupuesto
            // con una forma runtime por chunks/sparse.
            println!(
                "L3 BLOQUEADO por presupuesto de formato: {e} (tras compilar {:.0}ms)",
                t.elapsed().as_secs_f64() * 1e3
            );
            return;
        }
        Err(e) => panic!("compila 10000²: {e}"),
    };
    let ms_compilar = t.elapsed().as_secs_f64() * 1e3;
    drop(texto);

    let ruta = std::env::temp_dir().join(format!("mvsr-l3-{}.map.bin", std::process::id()));
    let t = Instant::now();
    std::fs::write(&ruta, &bytes).expect("escribe binario L3");
    let ms_escribir = t.elapsed().as_secs_f64() * 1e3;
    let mb_archivo = std::fs::metadata(&ruta).expect("metadata").len() as f64 / 1e6;
    drop(bytes);

    let rss_antes = rss_mb_l0();
    let t = Instant::now();
    let mapa = Mapa::desde_binario(&ruta).expect("carga 10000²");
    let ms_cargar = t.elapsed().as_secs_f64() * 1e3;
    let rss_despues = rss_mb_l0();
    println!(
        "L3 10000x10000 ciudad: texto={ms_texto:.0}ms/{mb_texto:.0}MB compilar={ms_compilar:.0}ms escribir={ms_escribir:.0}ms archivo={mb_archivo:.1}MB cargar_denso={ms_cargar:.0}ms mapa={}x{} RSSantes={rss_antes}MB RSSdespues={rss_despues}MB",
        mapa.ancho(), mapa.alto()
    );
    drop(mapa);
    std::fs::remove_file(ruta).ok();
}

/// L1 del frente de escala: lab 1000² con 1024 soldados (cron de
/// despliegue) persiguiendo y disparando con el motor tal cual.
/// Mide ms/paso (media/p50/p95/max) y la fraccion en contacto (locks
/// de torreta) cada 60 ticks.
/// Resultado 2026-12-13 (release, esta maquina): media ~2100-2200
/// ms/paso, contacto <=6%. Atribucion con contadores
/// (`estadisticas_navegacion`): **~50 campos construidos por tick**
/// sostenidos en ventana (cada uno 40-49 ms en frio segun L0 =>
/// ~2000 ms, el ~95% del paso) porque la cache de 8 campos entra en
/// thrash con 512 destinos moviles: cada celda nueva de la presa con
/// la recta cerrada paga un BFS de mapa completo. La recta pasa
/// 0-10% en la ciudad del lab. La fisica no es el cuello (1.36
/// ms/paso con 1024 inertes). Sin bandas en el lab: think de todos
/// cada tick, como manda el default sin bloque `bandas`.
/// En release:
/// `cargo test --release -p motor-reloj --test escala l1_lab_batalla -- --ignored --nocapture`
#[test]
#[ignore = "maraton L1: lab de batalla 1000x1000 en release"]
fn l1_lab_batalla() {
    let raiz = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
    let manifiesto =
        motor_reloj::faro::cargar(&raiz, "lab_batalla_mvsr").expect("carga el lab L1");
    let mut mundo = manifiesto.mundo;
    let (ancho, alto) = mundo
        .mapa()
        .map(|m| (m.ancho(), m.alto()))
        .unwrap_or((0, 0));
    assert_eq!((ancho, alto), (1000, 1000), "el lab L1 es 1000x1000");

    // Despliegue por cron (tick 1) + aproximacion inicial.
    for _ in 0..60 {
        mundo.paso(&[]);
    }
    let soldados = mundo
        .entidades()
        .iter()
        .filter(|e| {
            e.def.as_deref() == Some("soldado_azul") || e.def.as_deref() == Some("soldado_rojo")
        })
        .count();
    assert_eq!(soldados, 1024, "el cron despliega los dos ejercitos");

    let mut duraciones: Vec<f64> = Vec::with_capacity(180);
    let mut stats_prev = mundo.estadisticas_navegacion();
    for tick in 0..180 {
        let t = Instant::now();
        mundo.paso(&[]);
        duraciones.push(t.elapsed().as_secs_f64() * 1e3);
        if tick % 60 == 0 {
            let en_contacto = mundo
                .entidades()
                .iter()
                .filter(|e| e.torretas.iter().any(|t| t.lock.is_some()))
                .count();
            let vivas = mundo
                .entidades()
                .iter()
                .filter(|e| e.hp.is_none_or(|hp| hp > 0))
                .count();
            println!(
                "L1 tick={} vivas={vivas} en_contacto={en_contacto} ({:.0}%) proyectiles={}",
                mundo.tick(),
                en_contacto as f64 * 100.0 / soldados.max(1) as f64,
                mundo.proyectiles().len()
            );
            let stats = mundo.estadisticas_navegacion();
            let d_campos = stats.0 - stats_prev.0;
            let d_nav = stats.1 - stats_prev.1;
            let d_recta = stats.2 - stats_prev.2;
            let d_pasa = stats.3 - stats_prev.3;
            println!(
                "L1 ventana campos_fin/tick={:.1} gruesos/tick={:.1} locales/tick={:.1} navegable/tick={:.0} recta_pasa={d_pasa}/{d_recta} ({:.0}%)",
                d_campos as f64 / 60.0,
                (stats.4 - stats_prev.4) as f64 / 60.0,
                (stats.5 - stats_prev.5) as f64 / 60.0,
                d_nav as f64 / 60.0,
                if d_recta > 0 { d_pasa as f64 * 100.0 / d_recta as f64 } else { 0.0 }
            );
            stats_prev = stats;
        }
    }
    duraciones.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = duraciones.len();
    let media: f64 = duraciones.iter().sum::<f64>() / n as f64;
    println!(
        "L1 ms/paso media={media:.2} p50={:.2} p95={:.2} max={:.2} (ticks medidos={n})",
        duraciones[n / 2],
        duraciones[(n as f64 * 0.95) as usize],
        duraciones[n - 1]
    );
}

fn cargar_l1() -> Mundo {
    let raiz = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
    motor_reloj::faro::cargar(&raiz, "lab_batalla_mvsr")
        .expect("carga el lab L1")
        .mundo
}

fn ventana_ms(mundo: &mut Mundo, ticks: usize) -> (f64, f64, f64) {
    let mut duraciones: Vec<f64> = Vec::with_capacity(ticks);
    for _ in 0..ticks {
        let t = Instant::now();
        mundo.paso(&[]);
        duraciones.push(t.elapsed().as_secs_f64() * 1e3);
    }
    duraciones.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = duraciones.len();
    (
        duraciones.iter().sum::<f64>() / n as f64,
        duraciones[(n as f64 * 0.95) as usize],
        duraciones[n - 1],
    )
}

fn contacto(mundo: &Mundo) -> (usize, usize) {
    let en_contacto = mundo
        .entidades()
        .iter()
        .filter(|e| e.torretas.iter().any(|t| t.lock.is_some()))
        .count();
    let vivas = mundo
        .entidades()
        .iter()
        .filter(|e| e.hp.is_none_or(|hp| hp > 0))
        .count();
    (en_contacto, vivas)
}

/// L4: saturación continua — el contacto crece con el tiempo y el
/// costo por tick debe seguir dentro del presupuesto (30 Hz) sin
/// rebasarlo por ráfagas. Ventanas de 120 ticks hasta 720 medidos.
#[test]
#[ignore = "maraton L4: saturacion en release"]
fn l4_saturacion() {
    let mut mundo = cargar_l1();
    for _ in 0..60 {
        mundo.paso(&[]);
    }
    for ventana in 0..6 {
        let (media, p95, maxima) = ventana_ms(&mut mundo, 120);
        let (contacto_now, vivas) = contacto(&mundo);
        println!(
            "L4 ventana={} tick={} media={media:.2}ms p95={p95:.2}ms max={maxima:.2}ms contacto={contacto_now} vivas={vivas} proyectiles={}",
            ventana + 1,
            mundo.tick(),
            mundo.proyectiles().len()
        );
    }
}

/// L5: tormenta de destrucción — un muro nuevo cruzando el mapa a mitad
/// de corrida y una brecha abierta después: el tick no debe dispararse
/// por reconstrucciones (la navegación gruesa se invalida por época).
#[test]
#[ignore = "maraton L5: destruccion en vivo en release"]
fn l5_destruccion() {
    let mut mundo = cargar_l1();
    for _ in 0..60 {
        mundo.paso(&[]);
    }
    let (media0, _, _) = ventana_ms(&mut mundo, 60);
    let (muro, libre) = {
        let mapa = mundo.mapa().expect("mapa");
        (
            mapa.tile_id_superior(32, 0).expect("muro de patron"),
            mapa.tile_id_superior(33, 0).expect("libre de patron"),
        )
    };
    // Celdas ocupadas por soldados en cruce rechazan el set_tile:
    // se cuentan las que si entraron (la tormenta no espera a nadie).
    let t = Instant::now();
    let mut ok_muro = 0;
    for y in 100..900 {
        if mundo.set_tile(496, y, muro).is_ok() {
            ok_muro += 1;
        }
    }
    let ms_muro = t.elapsed().as_secs_f64() * 1e3;
    assert!(ok_muro > 700, "el muro entro en casi toda la columna: {ok_muro}");
    let (media1, _, max1) = ventana_ms(&mut mundo, 60);
    let mut ok_brecha = 0;
    for y in 400..440 {
        if mundo.set_tile(496, y, libre).is_ok() {
            ok_brecha += 1;
        }
    }
    assert!(ok_brecha > 0, "la brecha se abrio en {ok_brecha} celdas");
    let (media2, _, max2) = ventana_ms(&mut mundo, 60);
    println!(
        "L5 base={media0:.2}ms/tick construir_muro_800_celdas={ms_muro:.1}ms con_muro={media1:.2}ms(max {max1:.1}) con_brecha={media2:.2}ms(max {max2:.1})"
    );
}

/// D1: ruptura de una celda con las cachés de navegación calientes en
/// el lab de 1000×1000 con 1024 soldados activos. Mide el tick previo,
/// el tick que ejecuta `SetTile` (rompe un muro) y el tick siguiente.
/// En release:
/// `cargo test --release -p motor-reloj --test escala d1_ruptura_celda_1000 -- --ignored --nocapture`
#[test]
#[ignore = "benchmark D1: ruptura de celda 1000x1000 en release"]
fn d1_ruptura_celda_1000() {
    let mut mundo = cargar_l1();
    for _ in 0..60 {
        mundo.paso(&[]);
    }
    let muro = mundo.tile_id("muro").expect("tile muro del lab");
    let piso = mundo.tile_id("floor").expect("tile floor del lab");
    let mut celda = None;
    'buscar: for y in (200..800).step_by(8) {
        for x in (200..800).step_by(8) {
            if mundo.tile_actual(x, y) == Some(muro) {
                celda = Some((x, y));
                break 'buscar;
            }
        }
    }
    let (x, y) = celda.expect("hay una celda de muro en el lab");
    let t = Instant::now();
    mundo.paso(&[]);
    let ms_antes = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    mundo.paso(&[Orden::SetTile {
        x,
        y,
        tile: piso,
        entrada: None,
    }]);
    let ms_ruptura = t.elapsed().as_secs_f64() * 1e3;
    assert_eq!(
        mundo.tile_actual(x, y),
        Some(piso),
        "el SetTile de la ruptura se aplicó"
    );
    let t = Instant::now();
    mundo.paso(&[]);
    let ms_siguiente = t.elapsed().as_secs_f64() * 1e3;
    println!(
        "D1 ruptura 1000x1000 celda=({x},{y}) antes={ms_antes:.2}ms ruptura={ms_ruptura:.2}ms siguiente={ms_siguiente:.2}ms"
    );
}

/// L6: tormenta de órdenes — 256 `MoverA` de larga distancia de una vez
/// (el general reemitiendo): el paso que las recibe paga las rutas y
/// los siguientes ticks no deben resentirlo.
/// Resultado 2026-12-13 (release, con `camino_hacia` grueso): la
/// tormenta de una vez cuesta ~286 ms en su tick con destino unico
/// compartido (el descenso por orden domina; con el campo fino
/// pre-poblado eran ~147 ms, pero con destinos diversos por soldado
/// el fino disparaba a segundos — ver partida) y los siguientes
/// ticks quedan en ~27 ms. Leccion para el general: escalonar la
/// emision con presupuesto por tick, nunca volcar un ejercito en un paso.
#[test]
#[ignore = "maraton L6: tormenta de ordenes en release"]
fn l6_tormenta_ordenes() {
    use motor_reloj::Orden;
    let mut mundo = cargar_l1();
    for _ in 0..60 {
        mundo.paso(&[]);
    }
    let ids: Vec<motor_reloj::Id> = mundo
        .entidades()
        .iter()
        .filter(|e| e.def.as_deref() == Some("soldado_azul"))
        .take(256)
        .map(|e| e.id)
        .collect();
    assert_eq!(ids.len(), 256);
    let ordenes: Vec<Orden> = ids
        .into_iter()
        .map(|id| Orden::MoverA {
            id,
            destino: Pos::centro_celda(750, 500).into(),
        })
        .collect();
    let stats_antes = mundo.estadisticas_navegacion();
    let t = Instant::now();
    mundo.paso(&ordenes);
    let ms_tormenta = t.elapsed().as_secs_f64() * 1e3;
    let stats_despues = mundo.estadisticas_navegacion();
    println!(
        "L6 stats_delta campos_fin={} navegable={} recta={}/{} gruesos={} locales={}",
        stats_despues.0 - stats_antes.0,
        stats_despues.1 - stats_antes.1,
        stats_despues.3 - stats_antes.3,
        stats_despues.2 - stats_antes.2,
        stats_despues.4 - stats_antes.4,
        stats_despues.5 - stats_antes.5
    );
    let (media, _, maxima) = ventana_ms(&mut mundo, 30);
    println!(
        "L6 tormenta_256_MoverA={ms_tormenta:.1}ms siguientes30 media={media:.2}ms max={maxima:.2}ms"
    );
}

/// L7: determinismo — la misma corrida dos veces da el mismo digest
/// de estado y los mismos conteos de navegación (el presupuesto por
/// tick se mide en unidades de trabajo, nunca en reloj).
#[test]
#[ignore = "maraton L7: determinismo en release"]
fn l7_determinismo() {
    fn correr() -> (u64, (u64, u64, u64, u64, u64, u64)) {
        let mut mundo = cargar_l1();
        for _ in 0..240 {
            mundo.paso(&[]);
        }
        (
            motor_reloj::agencia::digest(&mundo),
            mundo.estadisticas_navegacion(),
        )
    }
    let (d1, s1) = correr();
    let (d2, s2) = correr();
    println!("L7 digest={d1:#x} stats={s1:?}");
    assert_eq!(d1, d2, "misma entrada, mismos estado final");
    assert_eq!(s1, s2, "mismos conteos de trabajo de navegacion");
}

/// General mínimo en harness (fuera del motor): cada 150 ticks
/// (5 s a 30 Hz) puntúa las 9 zonas (3×3) por bando — valor de zona
/// menos presencia enemiga menos distancia al centroide de la
/// escuadra — y reasigna escuadras de 16 con reparto voraz determinista.
/// Las órdenes `MoverA` de reasignación se emiten escalonadas
/// (máx. 32 por tick, lección L6). Sin primitivas nuevas en el motor:
/// el general vive en la capa bot y habla el mismo idioma que un
/// jugador. Conteo omnisciente de simplificación de prototipo (la
/// versión externa reportaría por contacto); valores de zona fijos
/// de dominación (centro vale más).
#[test]
#[ignore = "maraton general minimo: dominacion por zonas en release"]
fn general_minimo_dominacion() {
    use motor_reloj::{Id, Orden};
    use std::collections::VecDeque;

    fn zona_de(pos: motor_reloj::Pos) -> usize {
        let (cx, cy) = pos.celda();
        let zx = (cx.div_euclid(334)).clamp(0, 2) as usize;
        let zy = (cy.div_euclid(334)).clamp(0, 2) as usize;
        zy * 3 + zx
    }
    fn centro_zona(z: usize) -> (i32, i32) {
        let zx = (z % 3) as i32;
        let zy = (z / 3) as i32;
        (
            (zx * 334 + 167).min(998),
            (zy * 334 + 167).min(998),
        )
    }
    fn valor_zona(z: usize) -> i64 {
        let zx = (z % 3) as i64;
        let zy = (z / 3) as i64;
        [10, 100, 10][zx as usize] + if zy == 1 { 20 } else { 0 }
    }

    let mut mundo = cargar_l1();
    for _ in 0..60 {
        mundo.paso(&[]);
    }

    // Escuadras de 16 en orden de entidad (despliegue determinista).
    let mut escuadras: Vec<(bool, Vec<Id>)> = Vec::new(); // (es_azul, miembros)
    for bando_azul in [true, false] {
        let def = if bando_azul { "soldado_azul" } else { "soldado_rojo" };
        let ids: Vec<Id> = mundo
            .entidades()
            .iter()
            .filter(|e| e.def.as_deref() == Some(def))
            .map(|e| e.id)
            .collect();
        for chunk in ids.chunks(16) {
            escuadras.push((bando_azul, chunk.to_vec()));
        }
    }
    assert_eq!(escuadras.len(), 64, "64 escuadras de 16 (32 por bando)");
    let mut asignacion: Vec<Option<usize>> = vec![None; escuadras.len()];
    let mut cola: VecDeque<Orden> = VecDeque::new();
    let mut duraciones: Vec<f64> = Vec::with_capacity(3600);
    let mut max_emision = 0.0f64;

    for tick in 0..3600usize {
        if tick > 0 && tick % 150 == 0 {
            // Censo por zona y bando (simplificacion omnisciente).
            let mut propios = [0i64; 9];
            let mut enemigos = [0i64; 9];
            for e in mundo.entidades() {
                let z = zona_de(e.pos);
                match e.def.as_deref() {
                    Some("soldado_azul") => propios[z] += 1,
                    Some("soldado_rojo") => enemigos[z] += 1,
                    _ => {}
                }
            }
            for (si, (es_azul, miembros)) in escuadras.iter().enumerate() {
                // Centroide de la escuadra (solo vivos).
                let mut sx = 0i64;
                let mut sy = 0i64;
                let mut n = 0i64;
                for id in miembros {
                    if let Some(e) = mundo.entidades().iter().find(|e| e.id == *id) {
                        sx += e.pos.x as i64;
                        sy += e.pos.y as i64;
                        n += 1;
                    }
                }
                if n == 0 {
                    continue;
                }
                let (cx, cy) = ((sx / n / 1024) as i32, (sy / n / 1024) as i32);
                let (propio, rival) = if *es_azul {
                    (&propios, &enemigos)
                } else {
                    (&enemigos, &propios)
                };
                let mut mejor: Option<(i64, usize)> = None;
                for z in 0..9 {
                    let (zx, zy) = centro_zona(z);
                    let dist = (zx - cx).abs() + (zy - cy).abs();
                    let score = valor_zona(z) * 10 - rival[z] * 30 + propio[z] * 2 - dist as i64 / 16;
                    if mejor.is_none_or(|(bs, _)| score > bs) {
                        mejor = Some((score, z));
                    }
                }
                let zona = mejor.expect("alguna zona").1;
                if asignacion[si] == Some(zona) {
                    continue;
                }
                asignacion[si] = Some(zona);
                let (zx, zy) = centro_zona(zona);
                for (k, id) in miembros.iter().enumerate() {
                    let destino = Pos::centro_celda(
                        zx + (k % 4) as i32 * 3,
                        zy + (k / 4) as i32 * 3,
                    );
                    cola.push_back(Orden::MoverA {
                        id: *id,
                        destino: destino.into(),
                    });
                }
            }
        }

        let mut ordenes: Vec<Orden> = Vec::new();
        for _ in 0..32 {
            match cola.pop_front() {
                Some(o) => ordenes.push(o),
                None => break,
            }
        }
        let t = Instant::now();
        mundo.paso(&ordenes);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        if !ordenes.is_empty() {
            max_emision = max_emision.max(ms);
        }
        duraciones.push(ms);

        if (tick + 1) % 300 == 0 {
            let mut conteo = [[0i64; 2]; 9];
            let mut vivas = [0usize; 2];
            for e in mundo.entidades() {
                if e.hp.is_some_and(|hp| hp <= 0) {
                    continue;
                }
                let z = zona_de(e.pos);
                match e.def.as_deref() {
                    Some("soldado_azul") => {
                        conteo[z][0] += 1;
                        vivas[0] += 1;
                    }
                    Some("soldado_rojo") => {
                        conteo[z][1] += 1;
                        vivas[1] += 1;
                    }
                    _ => {}
                }
            }
            let control: String = conteo
                .iter()
                .map(|[a, r]| {
                    if *a > *r {
                        'A'
                    } else if *r > *a {
                        'R'
                    } else {
                        '-'
                    }
                })
                .collect();
            let ventana = &duraciones[duraciones.len().saturating_sub(300)..];
            let media_v: f64 = ventana.iter().sum::<f64>() / ventana.len() as f64;
            println!(
                "GEN tick={} control={control} vivas_azul={} vivas_rojo={} media_ventana={media_v:.2}ms cola_pendiente={}",
                mundo.tick(),
                vivas[0],
                vivas[1],
                cola.len()
            );
        }
    }

    duraciones.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = duraciones.len();
    println!(
        "GEN final media={:.2}ms p50={:.2} p95={:.2} max_emision={max_emision:.1}ms ticks={n}",
        duraciones.iter().sum::<f64>() / n as f64,
        duraciones[n / 2],
        duraciones[(n as f64 * 0.95) as usize],
    );
}

/// Partida bot contra bot completa sobre el lab L1: el general del
/// harness (mismo criterio que `general_minimo_dominacion`) dirige
/// ambos bandos hasta que el cron de dominacion del manifiesto
/// declara ganador (100 puntos por control sostenido de zonas).
/// Mide ticks totales, ms/paso y bajas. En release.
#[test]
#[ignore = "maraton partida bot contra bot en release"]
fn partida_bot_contra_bot() {
    use motor_reloj::{Id, Orden};
    use std::collections::VecDeque;

    fn zona_de(pos: motor_reloj::Pos) -> usize {
        let (cx, cy) = pos.celda();
        let zx = (cx.div_euclid(334)).clamp(0, 2) as usize;
        let zy = (cy.div_euclid(334)).clamp(0, 2) as usize;
        zy * 3 + zx
    }
    fn centro_zona(z: usize) -> (i32, i32) {
        let zx = (z % 3) as i32;
        let zy = (z / 3) as i32;
        ((zx * 334 + 167).min(998), (zy * 334 + 167).min(998))
    }
    fn valor_zona(z: usize) -> i64 {
        let zx = (z % 3) as i64;
        let zy = (z / 3) as i64;
        [10, 100, 10][zx as usize] + if zy == 1 { 20 } else { 0 }
    }

    let mut mundo = cargar_l1();
    for _ in 0..60 {
        mundo.paso(&[]);
    }
    let mut escuadras: Vec<(bool, Vec<Id>)> = Vec::new();
    for bando_azul in [true, false] {
        let def = if bando_azul { "soldado_azul" } else { "soldado_rojo" };
        let ids: Vec<Id> = mundo
            .entidades()
            .iter()
            .filter(|e| e.def.as_deref() == Some(def))
            .map(|e| e.id)
            .collect();
        for chunk in ids.chunks(16) {
            escuadras.push((bando_azul, chunk.to_vec()));
        }
    }
    let mut asignacion: Vec<Option<usize>> = vec![None; escuadras.len()];
    let mut cola: VecDeque<Orden> = VecDeque::new();
    let mut duraciones: Vec<f64> = Vec::new();
    let mut ganador: Option<&str> = None;
    let mut tick_final = 0usize;

    for tick in 0..7200usize {
        if tick > 0 && tick % 150 == 0 {
            let mut propios = [0i64; 9];
            let mut enemigos = [0i64; 9];
            for e in mundo.entidades() {
                let z = zona_de(e.pos);
                match e.def.as_deref() {
                    Some("soldado_azul") => propios[z] += 1,
                    Some("soldado_rojo") => enemigos[z] += 1,
                    _ => {}
                }
            }
            for (si, (es_azul, miembros)) in escuadras.iter().enumerate() {
                let mut sx = 0i64;
                let mut sy = 0i64;
                let mut n = 0i64;
                for id in miembros {
                    if let Some(e) = mundo.entidades().iter().find(|e| e.id == *id) {
                        if e.hp.is_none_or(|hp| hp > 0) {
                            sx += e.pos.x as i64;
                            sy += e.pos.y as i64;
                            n += 1;
                        }
                    }
                }
                if n == 0 {
                    continue;
                }
                let (cx, cy) = ((sx / n / 1024) as i32, (sy / n / 1024) as i32);
                let (propio, rival) = if *es_azul {
                    (&propios, &enemigos)
                } else {
                    (&enemigos, &propios)
                };
                let mut mejor: Option<(i64, usize)> = None;
                for z in 0..9 {
                    let (zx, zy) = centro_zona(z);
                    let dist = (zx - cx).abs() + (zy - cy).abs();
                    let score =
                        valor_zona(z) * 10 - rival[z] * 30 + propio[z] * 2 - dist as i64 / 16;
                    if mejor.is_none_or(|(bs, _)| score > bs) {
                        mejor = Some((score, z));
                    }
                }
                let zona = mejor.expect("alguna zona").1;
                if asignacion[si] == Some(zona) {
                    continue;
                }
                asignacion[si] = Some(zona);
                let (zx, zy) = centro_zona(zona);
                for (k, id) in miembros.iter().enumerate() {
                    let destino =
                        Pos::centro_celda(zx + (k % 4) as i32 * 3, zy + (k / 4) as i32 * 3);
                    cola.push_back(Orden::MoverA {
                        id: *id,
                        destino: destino.into(),
                    });
                }
            }
        }

        let mut ordenes: Vec<Orden> = Vec::new();
        for _ in 0..32 {
            match cola.pop_front() {
                Some(o) => ordenes.push(o),
                None => break,
            }
        }
        let stats_antes_tick = mundo.estadisticas_navegacion();
        let t = Instant::now();
        mundo.paso(&ordenes);
        let ms_paso = t.elapsed().as_secs_f64() * 1e3;
        if ms_paso > 100.0 {
            let s = mundo.estadisticas_navegacion();
            println!(
                "PARTIDA tick_lento={} ms={ms_paso:.0} ordenes={} cola={} d_fin={} d_gruesos={} d_locales={} d_nav={} d_recta={}/{}",
                mundo.tick(),
                ordenes.len(),
                cola.len(),
                s.0 - stats_antes_tick.0,
                s.4 - stats_antes_tick.4,
                s.5 - stats_antes_tick.5,
                s.1 - stats_antes_tick.1,
                s.3 - stats_antes_tick.3,
                s.2 - stats_antes_tick.2
            );
        }
        duraciones.push(ms_paso);
        tick_final = tick + 1;

        let (pa, pr) = (
            mundo.vars().get("puntos_azul").copied().unwrap_or(0),
            mundo.vars().get("puntos_rojo").copied().unwrap_or(0),
        );
        if pa >= 100 || pr >= 100 {
            ganador = Some(if pa >= pr { "azul" } else { "rojo" });
            break;
        }
        if (tick + 1) % 600 == 0 {
            let en_contacto = mundo
                .entidades()
                .iter()
                .filter(|e| e.torretas.iter().any(|t| t.lock.is_some()))
                .count();
            let ventana = &duraciones[duraciones.len().saturating_sub(600)..];
            let media_v: f64 = ventana.iter().sum::<f64>() / ventana.len() as f64;
            println!(
                "PARTIDA tick={} puntos_azul={pa} puntos_rojo={pr} contacto={en_contacto} media_ventana={media_v:.2}ms",
                mundo.tick()
            );
        }
    }

    duraciones.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = duraciones.len();
    let (pa, pr) = (
        mundo.vars().get("puntos_azul").copied().unwrap_or(0),
        mundo.vars().get("puntos_rojo").copied().unwrap_or(0),
    );
    println!(
        "PARTIDA fin ganador={} ticks={tick_final} puntos=({pa},{pr}) media={:.2}ms p95={:.2}ms max={:.2}ms",
        ganador.unwrap_or("sin definir (tope)"),
        duraciones.iter().sum::<f64>() / n as f64,
        duraciones[(n as f64 * 0.95) as usize],
        duraciones[n - 1]
    );
    assert!(ganador.is_some(), "la partida debe definirse por dominacion");
}

/// Lab de logística (acotado): 32 soldados disparan a blancos estáticos
/// gastando `municion` por tiro; la heurística de la respuesta externa
/// §8 conduce el camión por puntos de reabastecimiento (pull voraz por
/// cobertura de déficit, despacho cuando el tiempo-hasta-vaciarse baja
/// de 1.5x el ETA, riesgo por enemigos conocidos en el punto) sin tocar
/// el motor: repone por proximidad con `Orden::Var`. Mide ritmo de
/// consumo, viajes, soldados bajo umbral y ms/paso. En release.
#[test]
#[ignore = "maraton lab de logistica en release"]
fn logistica_lab() {
    use motor_reloj::{Id, Orden, Pos, VarDestino, VarOp};

    const RADIO: i64 = 8192;
    const UMBRAL: i64 = 60;
    const CADENCIA_TIRO: i64 = 10;
    const REPLAN: usize = 90;
    const TIMEOUT_SIRVIENDO: usize = 600;
    const CARGA_MAX: i64 = 5000;
    const HORIZONTE: usize = 3600;

    let raiz = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
    let manifiesto =
        motor_reloj::faro::cargar(&raiz, "lab_logistica_mvsr").expect("carga el lab de logistica");
    let mut mundo = manifiesto.mundo;
    for _ in 0..30 {
        mundo.paso(&[]);
    }
    let camion = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("camion"))
        .expect("el camion despliega")
        .id;
    let soldados: Vec<Id> = mundo
        .entidades()
        .iter()
        .filter(|e| e.def.as_deref() == Some("soldado_azul"))
        .map(|e| e.id)
        .collect();
    assert_eq!(soldados.len(), 32);

    let deposito = Pos::centro_celda(30, 100);
    // Puntos candidatos de reabastecimiento sobre el frente (el pull
    // sirve puntos, no soldados individuales).
    let mut puntos: Vec<Pos> = Vec::new();
    // Retícula sin caer en las columnas/filas de muro del lab (%32).
    for cx in [145, 155, 165, 175, 185] {
        for cy in [74, 88, 102, 116, 130] {
            puntos.push(Pos::centro_celda(cx, cy));
        }
    }

    let var_de = |mundo: &Mundo, id: Id, nombre: &str| -> i64 {
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.vars.get(nombre).copied())
            .unwrap_or(0)
    };
    let dist2 = |a: Pos, b: Pos| -> i64 {
        let dx = a.x as i64 - b.x as i64;
        let dy = a.y as i64 - b.y as i64;
        dx * dx + dy * dy
    };
    // Mejor punto por cobertura voraz: suma de déficits dentro del
    // radio, menos viaje (celdas) y riesgo (enemigos conocidos cerca).
    let mejor_punto = |mundo: &Mundo, desde: Pos| -> Option<(Pos, i64)> {
        let mut mejor: Option<(Pos, i64)> = None;
        for punto in &puntos {
            let mut cobertura: i64 = 0;
            for id in &soldados {
                let Some(e) = mundo.entidades().iter().find(|e| e.id == *id) else {
                    continue;
                };
                if dist2(e.pos, *punto) <= RADIO * RADIO {
                    cobertura += 300 - e.vars.get("municion").copied().unwrap_or(0);
                }
            }
            if cobertura <= 0 {
                continue;
            }
            let viaje = (dist2(desde, *punto) as f64).sqrt() as i64 / 1024;
            let riesgo = mundo
                .entidades()
                .iter()
                .filter(|e| {
                    e.bando.as_deref() == Some("rojo") && dist2(e.pos, *punto) <= RADIO * RADIO
                })
                .count() as i64
                * 500;
            let puntaje = cobertura - viaje - riesgo;
            if mejor.is_none_or(|(_, s)| puntaje > s) {
                mejor = Some((*punto, puntaje));
            }
        }
        mejor
    };
    // Ticks hasta que el soldado más seco se vacíe disparando.
    // Solo cuentan los presentes: un muerto ya no dispara (contarlo
    // como municion 0 dejaba la urgencia clavada en 0 y el despacho
    // ETA en tautologia; en este lab mueren por fuego amigo).
    let urgencia = |mundo: &Mundo| -> i64 {
        soldados
            .iter()
            .filter_map(|id| mundo.entidades().iter().find(|e| e.id == *id))
            .map(|e| e.vars.get("municion").copied().unwrap_or(0) * CADENCIA_TIRO)
            .min()
            .unwrap_or(i64::MAX)
    };

    let mut fase = "deposito";
    let mut destino_actual = deposito;
    let mut ticks_en_fase: usize = 0;
    let mut viajes = 0usize;
    let mut paradas_desde_deposito = 0usize;
    let mut suministrado: i64 = 0;
    let mut duraciones: Vec<f64> = Vec::with_capacity(HORIZONTE);

    for tick in 0..HORIZONTE {
        let t_decision = Instant::now();
        let mut ordenes: Vec<Orden> = Vec::new();
        let (pos_camion, vel_camion) = {
            let c = mundo
                .entidades()
                .iter()
                .find(|e| e.id == camion)
                .expect("camion vivo");
            (c.pos, c.vel_max.max(1) as i64)
        };
        let carga = var_de(&mundo, camion, "carga");
        ticks_en_fase += 1;
        match fase {
            "deposito" => {
                if carga < CARGA_MAX {
                    ordenes.push(Orden::Var {
                        destino: VarDestino::Entidad(camion),
                        nombre: "carga".into(),
                        op: VarOp::Add,
                        valor: CARGA_MAX - carga,
                    });
                } else if let Some((punto, _)) = mejor_punto(&mundo, pos_camion) {
                    let eta = (dist2(pos_camion, punto) as f64).sqrt() as i64 / vel_camion;
                    // Posicionamiento anticipado en el primer viaje; los
                    // siguientes despachan por la regla ETA de §8.
                    if tick < 10 || urgencia(&mundo) <= eta * 3 / 2 {
                        ordenes.push(Orden::MoverA {
                            id: camion,
                            destino: punto.into(),
                        });
                        destino_actual = punto;
                        fase = "yendo";
                        ticks_en_fase = 0;
                    }
                }
            }
            "yendo" => {
                if dist2(pos_camion, destino_actual) <= 3072 * 3072 {
                    fase = "sirviendo";
                    viajes += 1;
                    paradas_desde_deposito += 1;
                    ticks_en_fase = 0;
                } else if ticks_en_fase > 900 {
                    // Ruta atascada (punto inalcanzable): repliega y replanifica.
                    ordenes.push(Orden::MoverA {
                        id: camion,
                        destino: deposito.into(),
                    });
                    fase = "volviendo";
                    ticks_en_fase = 0;
                }
            }
            "sirviendo" => {
                let mut restante = carga;
                let mut delta_total: i64 = 0;
                for id in &soldados {
                    let Some(e) = mundo.entidades().iter().find(|e| e.id == *id) else {
                        continue;
                    };
                    if dist2(e.pos, pos_camion) > RADIO * RADIO {
                        continue;
                    }
                    let mun = e.vars.get("municion").copied().unwrap_or(0);
                    let toma = (300 - mun).min(restante).min(5);
                    if toma > 0 {
                        ordenes.push(Orden::Var {
                            destino: VarDestino::Entidad(*id),
                            nombre: "municion".into(),
                            op: VarOp::Add,
                            valor: toma,
                        });
                        restante -= toma;
                        delta_total -= toma;
                        suministrado += toma;
                    }
                }
                if delta_total < 0 {
                    ordenes.push(Orden::Var {
                        destino: VarDestino::Entidad(camion),
                        nombre: "carga".into(),
                        op: VarOp::Add,
                        valor: delta_total,
                    });
                }
                let necesidad_local: i64 = soldados
                    .iter()
                    .filter_map(|id| mundo.entidades().iter().find(|e| e.id == *id))
                    .filter(|e| dist2(e.pos, pos_camion) <= RADIO * RADIO)
                    .map(|e| 300 - e.vars.get("municion").copied().unwrap_or(0))
                    .sum();
                let toca_replan = ticks_en_fase % REPLAN == 0
                    || restante <= 0
                    || ticks_en_fase > TIMEOUT_SIRVIENDO
                    || (necesidad_local == 0 && ticks_en_fase > 30);
                if toca_replan && restante > 0 && ticks_en_fase <= TIMEOUT_SIRVIENDO {
                    // Agrupar la siguiente parada solo si el desvio via
                    // ella es <25% sobre el directo al deposito, y nunca
                    // mas de 3 paradas seguidas sin pasar por el deposito.
                    let via = (dist2(pos_camion, destino_actual) as f64).sqrt()
                        + (dist2(destino_actual, deposito) as f64).sqrt();
                    if paradas_desde_deposito < 3
                        && let Some((punto, _)) = mejor_punto(&mundo, pos_camion)
                        && punto != destino_actual
                        && (dist2(pos_camion, punto) as f64).sqrt()
                            + (dist2(punto, deposito) as f64).sqrt()
                            <= 1.25 * via.max(1.0)
                    {
                        ordenes.push(Orden::MoverA {
                            id: camion,
                            destino: punto.into(),
                        });
                        destino_actual = punto;
                        fase = "yendo";
                        ticks_en_fase = 0;
                    }
                }
                if restante <= 0 || ticks_en_fase > TIMEOUT_SIRVIENDO {
                    ordenes.push(Orden::MoverA {
                        id: camion,
                        destino: deposito.into(),
                    });
                    fase = "volviendo";
                    ticks_en_fase = 0;
                }
            }
            _ => {
                if dist2(pos_camion, deposito) <= 3072 * 3072 || ticks_en_fase > 900 {
                    if ticks_en_fase > 900 {
                        ordenes.push(Orden::MoverA {
                            id: camion,
                            destino: deposito.into(),
                        });
                        ticks_en_fase = 0;
                    } else {
                        fase = "deposito";
                        paradas_desde_deposito = 0;
                        ticks_en_fase = 0;
                    }
                }
            }
        }

        let decision_ms = t_decision.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        mundo.paso(&ordenes);
        duraciones.push(t.elapsed().as_secs_f64() * 1e3);

        if (tick + 1) % 300 == 0 {
            let mut suma = 0i64;
            let mut vacios = 0usize;
            let mut bajo_umbral = 0usize;
            let mut presentes = 0usize;
            for id in &soldados {
                let Some(e) = mundo.entidades().iter().find(|e| e.id == *id) else {
                    continue;
                };
                presentes += 1;
                let mun = e.vars.get("municion").copied().unwrap_or(0);
                suma += mun;
                if mun == 0 {
                    vacios += 1;
                }
                if mun < UMBRAL {
                    bajo_umbral += 1;
                }
            }
            let muertos = soldados.len() - presentes;
            let ventana = &duraciones[duraciones.len().saturating_sub(300)..];
            let media_v: f64 = ventana.iter().sum::<f64>() / ventana.len() as f64;
            println!(
                "LOG tick={} fase={fase} viajes={viajes} suministrado={suministrado} carga={} municion_media_presentes={:.0} vacios_presentes={vacios} bajo_umbral_presentes={bajo_umbral} muertos={muertos} media_ventana={media_v:.2}ms decision={decision_ms:.3}ms",
                mundo.tick(),
                var_de(&mundo, camion, "carga"),
                suma as f64 / presentes.max(1) as f64
            );
        }
    }

    duraciones.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = duraciones.len();
    let bajo_final = soldados
        .iter()
        .filter(|id| {
            mundo
                .entidades()
                .iter()
                .find(|e| e.id == **id)
                .is_some_and(|e| e.vars.get("municion").copied().unwrap_or(0) < UMBRAL)
        })
        .count();
    println!(
        "LOG final media={:.2}ms p95={:.2}ms max={:.2}ms viajes={viajes} suministrado={suministrado} bajo_umbral_final={bajo_final}",
        duraciones.iter().sum::<f64>() / n as f64,
        duraciones[(n as f64 * 0.95) as usize],
        duraciones[n - 1]
    );
    assert!(viajes >= 1, "el camion completo al menos un viaje al frente");
    assert!(
        suministrado >= 1000,
        "la parada voraz por puntos supera al conductor simple (antes ~0.22/tick en 1800 ticks): {suministrado}"
    );
}

/// Lab de transporte: embarca por volumen (capacidad 10: entran los
/// soldados de volumen 1 y el pesado de 3 hasta llenar; el tanque de
/// volumen 25 nunca), conduce con pasajeros suspendidos y desembarca
/// a todos junto al casco. Mide ms/paso en release.
#[test]
#[ignore = "maraton lab de transporte en release"]
fn transporte_lab() {
    use motor_reloj::{Id, Orden, Ubicacion};

    let raiz = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../contenido");
    let manifiesto =
        motor_reloj::faro::cargar(&raiz, "lab_transporte_mvsr").expect("carga el lab de transporte");
    let mut mundo = manifiesto.mundo;
    for _ in 0..10 {
        mundo.paso(&[]);
    }
    let camion = mundo
        .entidades()
        .iter()
        .find(|e| e.id == Id(1))
        .expect("el camion despliega")
        .id;
    let soldados: Vec<Id> = mundo
        .entidades()
        .iter()
        .filter(|e| {
            matches!(
                e.def.as_deref(),
                Some("soldado_azul") | Some("pesado")
            )
        })
        .map(|e| e.id)
        .collect();
    let tanque = mundo
        .entidades()
        .iter()
        .find(|e| e.def.as_deref() == Some("tanque"))
        .expect("el tanque despliega")
        .id;
    assert_eq!(soldados.len(), 12);

    let mut duraciones: Vec<f64> = Vec::with_capacity(400);
    let medir = |mundo: &mut Mundo, ordenes: &[Orden], duraciones: &mut Vec<f64>| {
        let t = Instant::now();
        mundo.paso(ordenes);
        duraciones.push(t.elapsed().as_secs_f64() * 1e3);
    };

    // Embarque masivo: la capacidad manda (suma de volumen <= 10).
    let ordenes: Vec<Orden> = soldados
        .iter()
        .chain(std::iter::once(&tanque))
        .map(|id| Orden::Embarcar {
            id: *id,
            vehiculo: camion,
            vigencia: 300,
        })
        .collect();
    medir(&mut mundo, &ordenes, &mut duraciones);
    for _ in 0..120 {
        medir(&mut mundo, &[], &mut duraciones);
    }
    let ocupada: i64 = mundo
        .entidades()
        .iter()
        .filter(|e| e.ubicacion == Ubicacion::DentroDe(camion))
        .map(|e| e.volumen as i64)
        .sum();
    let abordados = mundo
        .entidades()
        .iter()
        .filter(|e| e.ubicacion == Ubicacion::DentroDe(camion))
        .count();
    assert!(ocupada <= 10, "volumen ocupado {ocupada} <= capacidad 10");
    assert!(abordados >= 8, "abordaron {abordados}");
    assert!(
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == tanque)
            .is_some_and(|e| e.ubicacion == Ubicacion::Libre),
        "el tanque de volumen 25 nunca aborda"
    );

    // Conduccion con pasajeros: el camion avanza y los sigue.
    medir(
        &mut mundo,
        &[Orden::Velocidad {
            id: camion,
            vel: (256, 0),
        }],
        &mut duraciones,
    );
    let inicio_camion = mundo
        .entidades()
        .iter()
        .find(|e| e.id == camion)
        .unwrap()
        .pos;
    for _ in 0..60 {
        medir(&mut mundo, &[], &mut duraciones);
    }
    let camion_fin = mundo
        .entidades()
        .iter()
        .find(|e| e.id == camion)
        .expect("el camion vive")
        .pos;
    assert!(
        camion_fin.x > inicio_camion.x + 2048,
        "el camion condujo con pasajeros"
    );

    // Desembarque total: todos libres junto al casco.
    medir(
        &mut mundo,
        &[Orden::Desembarcar {
            vehiculo: camion,
            pasajero: None,
        }],
        &mut duraciones,
    );
    for _ in 0..5 {
        medir(&mut mundo, &[], &mut duraciones);
    }
    let aun_dentro = mundo
        .entidades()
        .iter()
        .filter(|e| e.ubicacion == Ubicacion::DentroDe(camion))
        .count();
    assert_eq!(aun_dentro, 0, "desembarcaron todos");
    assert!(
        mundo
            .entidades()
            .iter()
            .find(|e| e.id == camion)
            .is_some_and(|e| e.pasajeros.is_empty())
    );

    duraciones.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = duraciones.len();
    println!(
        "TRANSPORTE abordados={abordados} ocupada={ocupada} media={:.3}ms p95={:.3}ms max={:.3}ms ticks={n}",
        duraciones.iter().sum::<f64>() / n as f64,
        duraciones[(n as f64 * 0.95) as usize],
        duraciones[n - 1]
    );
}
