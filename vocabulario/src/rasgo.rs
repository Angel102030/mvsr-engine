//! Los pesos del utility del actor (`weights` en el def del mob): un
//! peso por rasgo. El conjunto de rasgos es cerrado.

use std::collections::HashMap;

use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

/// El rango de un peso declarado por el autor.
pub const PESO_MIN: i32 = -100;
pub const PESO_MAX: i32 = 100;

/// Un rasgo: lo que el motor mide de una oferta. El conjunto es cerrado
/// (decisión 4 del plan): un rasgo nuevo es una versión del motor, no una
/// palabra nueva del autor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rasgo {
    /// El daño que el actor infiere al objetivo.
    Dano,
    /// El daño que el actor espera recibir.
    Riesgo,
    /// La distancia que le queda al sujeto de la oferta.
    Posicion,
    /// Los turnos que cuesta.
    Tempo,
    /// Los HP que el actor recupera.
    Vida,
}

impl Rasgo {
    /// Todos los rasgos, en orden. El orden es el de la lectura: el
    /// primero es el que el autor más nombra.
    pub const TODOS: [Rasgo; 5] = [
        Rasgo::Dano,
        Rasgo::Riesgo,
        Rasgo::Posicion,
        Rasgo::Tempo,
        Rasgo::Vida,
    ];

    /// El nombre en el JSON del autor: ASCII, como las demás claves del
    /// repo.
    pub fn token(self) -> &'static str {
        match self {
            Rasgo::Dano => "dano",
            Rasgo::Riesgo => "riesgo",
            Rasgo::Posicion => "posicion",
            Rasgo::Tempo => "tempo",
            Rasgo::Vida => "vida",
        }
    }

    /// El rasgo que dice el nombre del autor.
    pub fn de_token(token: &str) -> Option<Rasgo> {
        Rasgo::TODOS.into_iter().find(|rasgo| rasgo.token() == token)
    }

    /// El signo fijo del rasgo: si más valor es mejor o peor. El motor lo
    /// decide; el autor solo dice cuánto pesa.
    pub fn bondad(self) -> i32 {
        match self {
            Rasgo::Dano | Rasgo::Vida => 1,
            Rasgo::Riesgo | Rasgo::Posicion | Rasgo::Tempo => -1,
        }
    }

    /// El default global del motor: lo que puntúa un rasgo que el autor no
    /// declara. El motor no adivina preferencias, pero un actor sin pesos
    /// necesita un suelo.
    pub fn defecto(self) -> i32 {
        match self {
            Rasgo::Dano | Rasgo::Riesgo => 10,
            _ => 0,
        }
    }
}

/// Los pesos del autor: uno por rasgo. Lo que no declara, el motor lo
/// puntúa con su default global.
#[derive(Debug, Clone, Default)]
pub struct Pesos {
    mapa: HashMap<Rasgo, i32>,
}

impl Pesos {
    /// El peso que aplica: el del autor si lo declaró, el default del
    /// motor si no.
    pub fn peso(&self, rasgo: Rasgo) -> i32 {
        self.mapa
            .get(&rasgo)
            .copied()
            .unwrap_or_else(|| rasgo.defecto())
    }

    /// Los pesos declarados, en el orden de los rasgos: los usa el
    /// `validate` para decir qué falta y qué sobra.
    pub fn declarados(&self) -> Vec<(Rasgo, i32)> {
        Rasgo::TODOS
            .into_iter()
            .filter_map(|rasgo| self.mapa.get(&rasgo).map(|peso| (rasgo, *peso)))
            .collect()
    }

    /// Si el autor declaró algún peso.
    pub fn vacios(&self) -> bool {
        self.mapa.is_empty()
    }
}

impl<'de> Deserialize<'de> for Pesos {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct PesosVisitor;

        impl<'de> Visitor<'de> for PesosVisitor {
            type Value = Pesos;

            fn expecting(&self, formateador: &mut std::fmt::Formatter) -> std::fmt::Result {
                formateador.write_str("un objeto con un peso por rasgo")
            }

            fn visit_map<A>(self, mut mapa: A) -> Result<Pesos, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut pesos = Pesos::default();
                while let Some(clave) = mapa.next_key::<String>()? {
                    let valor: i32 = mapa.next_value()?;
                    let Some(rasgo) = Rasgo::de_token(&clave) else {
                        let nombres: Vec<&str> = Rasgo::TODOS.iter().map(|r| r.token()).collect();
                        return Err(de::Error::custom(format!(
                            "rasgo desconocido '{clave}' (los rasgos son: {})",
                            nombres.join(", ")
                        )));
                    };
                    if !(PESO_MIN..=PESO_MAX).contains(&valor) {
                        return Err(de::Error::custom(format!(
                            "peso de '{clave}' fuera de rango: {valor} (de {PESO_MIN} a {PESO_MAX})"
                        )));
                    }
                    pesos.mapa.insert(rasgo, valor);
                }
                Ok(pesos)
            }
        }

        deserializer.deserialize_map(PesosVisitor)
    }
}
