//! Ítem de MVS-R: modelo propio y cerrado.
//!
//! `ItemDef` ejecuta `heal`/`give_vars`, `tags`, `modificadores`, `ataque`,
//! `dimensiones` y `uso` dirigido a celda con su propio runtime. Un campo
//! desconocido o un typo es error de carga, no un campo muerto.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};
use vocabulario::color::ColorName;

use crate::mundo::{AtaqueDef, CapaDef, EfectoDef};

/// Uso de un ítem sobre una celda elegida por el cliente. El
/// ítem sigue siendo contenido: el motor no conoce "planos"; conoce
/// rango, coste y efectos.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsoDef {
    /// Alcance en celdas (Chebyshev); 0 = la celda propia (los efectos
    /// actuales la rechazan si el actor la ocupa).
    #[serde(default)]
    pub rango: u32,
    /// Materiales que consume del actor; `{item: cantidad}`.
    #[serde(default)]
    pub coste: BTreeMap<String, u32>,
    /// Si el propio ítem se consume al usarse; default false (el plano
    /// queda, como una herramienta).
    #[serde(default)]
    pub consume_item: bool,
    /// Lista blanca de tiles destino del efecto `set_tile`: con lista,
    /// la celda debe ser de uno de esos tiles; vacío = cualquier celda
    /// que `validar_set_tile` acepte.
    #[serde(default)]
    pub sobre: Vec<String>,
    /// Efectos atómicos sobre la celda; exactamente uno.
    pub efectos: Vec<EfectoUso>,
}

/// Efecto de un uso dirigido. Primer corte: reemplazar el tile de
/// la cima; la forma está abierta a más efectos si un cliente los pide.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum EfectoUso {
    SetTile { tile: String },
    /// Engendra un spawn-def existente en el centro de la celda;
    /// sirve para colocar cuerpos ya declarados (fogata, mesa) sin
    /// inventar un modelo de estructura.
    Engendrar { def: String },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDef {
    /// Nombre de presentación; el ID es la clave del catálogo.
    pub name: String,
    /// Glifo de respaldo; el color viaja aparte y el driver cae a gris.
    #[serde(default = "simbolo_por_defecto")]
    pub symbol: char,
    #[serde(default)]
    pub color: Option<ColorName>,
    #[serde(default)]
    pub description: String,
    /// Curación de hp al usar; 0 = no cura.
    #[serde(default)]
    pub heal: u32,
    /// Cambios de vars globales al usar. El JSON las declara en
    /// `give_vars`; el runtime las aplica como `VarOp::Add`.
    #[serde(default, rename = "give_vars")]
    pub da_var: HashMap<String, i32>,
    /// Etiquetas de contenido (herramienta, arma, armadura, mochila…).
    /// Los contenedores de equipo filtran por ellas. Libres: no hay
    /// registro cerrado; el motor no conoce nombres de cliente.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Modificadores de stats al equipar. El stat/op/valor es
    /// general; el cuerpo agrega base vs efectivo.
    #[serde(default)]
    pub modificadores: Vec<Modificador>,
    /// Ataque que el ítem aporta al equiparse: instantáneo,
    /// proyectil o proyectil con `al_expirar` (AoE). El emisor lo pone
    /// la bolsa/slot; el motor no adivina.
    #[serde(default)]
    pub ataque: Option<AtaqueDef>,
    /// Dimensiones de capacidad del ítem, p. ej.
    /// `{"masa": 1, "volumen": 2}`. Las claves deben estar declaradas
    /// en el registro `capacidades` del manifiesto.
    #[serde(default)]
    pub dimensiones: HashMap<String, u32>,
    /// Capas de absorción que el ítem aporta mientras está equipado
    /// (se suman a las del cuerpo; ver `Mundo::capas_efectivas`).
    #[serde(default)]
    pub capas: Vec<CapaDef>,
    /// Uso dirigido a una celda; ausente = solo uso sobre sí.
    #[serde(default)]
    pub uso: Option<UsoDef>,
    /// Efecto temporal que `UsarItem` aplica al consumirse (mismo
    /// `EfectoDef` de ataques/áreas, con su grupo/tope y expiración).
    /// Ausente = sin efecto temporal.
    #[serde(default)]
    pub efecto: Option<EfectoDef>,
    /// Solo se puede usar junto a una entidad de esta def (o embarcado
    /// en ella); ausente = usable en cualquier sitio.
    #[serde(default)]
    pub usar_cerca_def: Option<String>,
    /// Defs alternativas junto a las que se puede usar; se suma a
    /// `usar_cerca_def` si ambas se declaran.
    #[serde(default)]
    pub usar_cerca_defs: Vec<String>,
    /// Radio en celdas para `usar_cerca_def(s)`.
    #[serde(default = "radio_cerca_por_defecto")]
    pub usar_cerca_radio: u32,
    /// Comentario de autoría; no viaja al mundo.
    #[serde(default, rename = "_comentario")]
    pub comentario: Option<serde_json::Value>,
}

fn simbolo_por_defecto() -> char {
    '%'
}

fn radio_cerca_por_defecto() -> u32 {
    3
}

/// Stat afectable por un modificador. Conjunto cerrado: un stat
/// desconocido es error de carga.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stat {
    VelMax,
    Agilidad,
    Fric,
    HpMax,
    Radio,
}

/// Cómo aplica el modificador: suma o multiplica. `mult` usa 1024 =
/// neutro, como los efectos de terreno.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Add,
    Mult,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modificador {
    pub stat: Stat,
    pub op: Op,
    pub valor: i32,
}

/// Registro cerrado de dimensiones de capacidad (`capacidades`), el
/// mismo patrón que `dominios`: un nombre usado y no declarado es error
/// de carga; los nombres se guardan sin bits porque no hay máscara.
#[derive(Debug, Clone, Default)]
pub struct RegistroCapacidades {
    nombres: HashSet<String>,
}

impl RegistroCapacidades {
    pub fn desde_manifest(
        valor: &serde_json::Value,
        id_juego: &str,
    ) -> anyhow::Result<Self> {
        let Some(crudo) = valor.get("capacidades") else {
            return Ok(Self::default());
        };
        let nombres: Vec<String> = serde_json::from_value(crudo.clone())
            .with_context(|| format!("{id_juego}: 'capacidades' inválido"))?;
        Self::desde_lista(&nombres, id_juego)
    }

    pub fn desde_lista(nombres: &[String], id_juego: &str) -> anyhow::Result<Self> {
        ensure!(!nombres.is_empty(), "{id_juego}: `capacidades` vacío");
        let mut registro = HashSet::new();
        for nombre in nombres {
            ensure!(
                crate::dominios::nombre_valido(nombre),
                "{id_juego}: capacidad inválida '{nombre}' (usa minúsculas, dígitos y _)"
            );
            ensure!(
                registro.insert(nombre.clone()),
                "{id_juego}: capacidad '{nombre}' repetida en `capacidades`"
            );
        }
        Ok(Self { nombres: registro })
    }

    pub fn contiene(&self, nombre: &str) -> bool {
        self.nombres.contains(nombre)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn acepta_el_subconjunto_y_rechaza_campos_ajenos() {
        let item: ItemDef = serde_json::from_value(serde_json::json!({
            "name": "Baya",
            "symbol": "b",
            "heal": 2,
            "give_vars": { "hambre": 15 },
            "_comentario": "comida"
        }))
        .expect("el subconjunto de MVS-R carga");
        assert_eq!(item.name, "Baya");
        assert_eq!(item.heal, 2);
        assert_eq!(item.da_var.get("hambre"), Some(&15));

        let error = serde_json::from_value::<ItemDef>(serde_json::json!({
            "name": "Espada",
            "slot": "mano"
        }))
        .expect_err("slot es un campo de otro modelo y no debe cargar");
        assert!(error.to_string().contains("slot"), "{error}");
    }

    #[test]
    fn el_modelo_m92_carga_tags_modificadores_ataque_y_dimensiones() {
        let item: ItemDef = serde_json::from_value(serde_json::json!({
            "name": "Hacha",
            "tags": ["herramienta", "arma"],
            "modificadores": [
                { "stat": "hp_max", "op": "add", "valor": 2 },
                { "stat": "vel_max", "op": "mult", "valor": 512 }
            ],
            "ataque": {
                "id": "tajo", "tipo": "instantaneo",
                "alcance": 1024, "cadencia": 20, "danio": 1
            },
            "dimensiones": { "masa": 2, "volumen": 1 }
        }))
        .expect("el modelo de ítems carga");
        assert_eq!(item.tags, vec!["herramienta", "arma"]);
        assert_eq!(item.modificadores.len(), 2);
        assert_eq!(item.modificadores[0].stat, Stat::HpMax);
        assert_eq!(item.modificadores[1].op, Op::Mult);
        assert_eq!(item.ataque.expect("ataque").id, "tajo");
        assert_eq!(item.dimensiones.get("masa"), Some(&2));
    }

    #[test]
    fn el_ataque_y_el_area_anidados_rechazan_campos_desconocidos() {
        use crate::mundo::{AtaqueDef, ImpactoArea};
        let error = serde_json::from_value::<AtaqueDef>(serde_json::json!({
            "id": "tajo", "tipo": "instantaneo", "alcance": 1024,
            "cadencia": 10, "danio": 1, "colision": "todo",
            "campo_que_no_existe": 7
        }))
        .expect_err("un typo dentro de ataque es error duro");
        assert!(error.to_string().contains("campo_que_no_existe"), "{error}");
        let error = serde_json::from_value::<ImpactoArea>(serde_json::json!({
            "radio": 1024, "danio": 1, "extra": 2
        }))
        .expect_err("un typo dentro de al_expirar/area es error duro");
        assert!(error.to_string().contains("extra"), "{error}");
    }

    #[test]
    fn el_registro_de_capacidades_cierra_y_rechaza_repetidos() {
        let registro = RegistroCapacidades::desde_lista(
            &["masa".to_string(), "volumen".to_string()],
            "x",
        )
        .expect("registro válido");
        assert!(registro.contiene("masa"));
        assert!(!registro.contiene("volumen_2"));
        assert!(RegistroCapacidades::desde_lista(&[], "x").is_err());
        assert!(
            RegistroCapacidades::desde_lista(
                &["masa".to_string(), "masa".to_string()],
                "x"
            )
            .is_err()
        );
    }
}
