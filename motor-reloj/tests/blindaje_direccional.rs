//! API pública del blindaje direccional: los drivers externos leen la
//! cara golpeada desde `Effect::Dano` drenado con `drenar_efectos()`.

use motor_reloj::{
    AtaqueDef, BlindajeDireccional, CaraImpacto, Colision, Cuerpo, Effect, Id, Mundo, Orden,
    PoliticaBlanco, Pos, TipoAtaque, Torreta,
};

fn torreta_instantanea() -> Torreta {
    Torreta {
        offset: (0, 0),
        giro: 1024,
        arco: None,
        canon: 0,
        ataque: Some(AtaqueDef {
            id: "golpe_blindaje".into(),
            tipo: TipoAtaque::Instantaneo,
            alcance: 8192,
            cadencia: 1,
            danio: 100,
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
            empuje_blanco: 0,
            cuesta_var: None,
            cuesta_cantidad: 0,
            cuesta_item: None,
            cuesta_item_cantidad: 0,
            engendra: None,
            sin_los: false,
        }),
        objetivo: None,
        rumbo: 0,
        cooldown: 0,
        carga: 0,
        cargando: false,
        lock: None,
        cuando: None,
        auto: false,
        predecir: false,
        origen: None,
        retorno: None,
        manual_rumbo: None,
        manual_ticks: 0,
        ticks_sin_lock: 0,
        descanso: None,
        descanso_dir: 0,
        descanso_pausa: 0,
    }
}

fn hp(mundo: &Mundo, id: Id) -> Option<i32> {
    mundo
        .entidades()
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.hp)
}

fn dano_publico(efectos: &[Effect], victima: Id) -> Option<(i32, Option<CaraImpacto>)> {
    efectos.iter().find_map(|efecto| match efecto {
        Effect::Dano {
            victima: v,
            cantidad,
            cara,
            ..
        } if *v == victima => Some((*cantidad, *cara)),
        _ => None,
    })
}

#[test]
fn la_api_publica_expone_cara_en_effect_dano() {
    let blindaje = BlindajeDireccional {
        frente: 40,
        costado: 100,
        espalda: 200,
    };
    // Defensor en (10,10) con rumbo 0 (+x). El atacante dispara hacia él
    // desde delante, el costado y detrás.
    for ((ax, ay), rumbo_disparo, cara_esperada, dano_esperado) in [
        ((12, 10), (-1024, 0), CaraImpacto::Frente, 40),
        ((10, 12), (0, -1024), CaraImpacto::Costado, 100),
        ((8, 10), (1024, 0), CaraImpacto::Espalda, 200),
    ] {
        let mut mundo = Mundo::nuevo(7);
        let objetivo = mundo.engendrar_def(
            Pos::centro_celda(10, 10),
            (0, 0),
            "objetivo_publico",
            Cuerpo {
                giro: Some(1024),
                hp: Some(1000),
                hp_max: Some(1000),
                blindaje_direccional: blindaje,
                ..Cuerpo::nuevo()
            },
        );
        let atacante = mundo.engendrar_def(
            Pos::centro_celda(ax, ay),
            (0, 0),
            "atacante_publico",
            Cuerpo {
                torretas: vec![torreta_instantanea()],
                ..Cuerpo::nuevo()
            },
        );
        mundo.paso(&[Orden::DisparoDirigido {
            id: atacante,
            def: "golpe_blindaje".into(),
            rumbo: rumbo_disparo,
            torreta: 0,
        }]);
        assert_eq!(
            hp(&mundo, objetivo),
            Some(1000 - dano_esperado),
            "cara {cara_esperada:?}: daño esperado {dano_esperado}"
        );
        let efectos = mundo.drenar_efectos();
        assert_eq!(
            dano_publico(&efectos, objetivo),
            Some((dano_esperado, Some(cara_esperada))),
            "Effect::Dano público con la cara golpeada: {efectos:?}"
        );
    }

    // Daño sin dirección (Orden::Danar): 100% y cara None por la API pública.
    let mut mundo = Mundo::nuevo(7);
    let objetivo = mundo.engendrar_def(
        Pos::centro_celda(10, 10),
        (0, 0),
        "objetivo_sin_direccion",
        Cuerpo {
            giro: Some(1024),
            hp: Some(1000),
            hp_max: Some(1000),
            blindaje_direccional: BlindajeDireccional {
                frente: 0,
                costado: 50,
                espalda: 200,
            },
            ..Cuerpo::nuevo()
        },
    );
    mundo.paso(&[Orden::Danar {
        id: objetivo,
        cantidad: 100,
    }]);
    assert_eq!(hp(&mundo, objetivo), Some(900));
    let efectos = mundo.drenar_efectos();
    assert_eq!(
        dano_publico(&efectos, objetivo),
        Some((100, None)),
        "sin dirección la cara pública es None y el daño es 100%: {efectos:?}"
    );
}
