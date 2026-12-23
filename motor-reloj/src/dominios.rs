//! Registro cerrado de dominios (M88): el manifiesto declara los nombres
//! una sola vez y el loader los compila a bits. Los tiles y los cuerpos
//! solo llevan máscaras; el runtime nunca compara strings.
//!
//! Un nombre usado y no declarado es error de carga: un typo no llega
//! al mundo. El tope es 64 porque la máscara es `u64`.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{bail, ensure};

/// Tope del registro: la máscara de un conjunto es `u64`.
pub const MAX_DOMINIOS: usize = 64;

#[derive(Debug, Clone, Default)]
pub struct RegistroDominios {
    bits: BTreeMap<String, u64>,
}

impl RegistroDominios {
    /// Lee `manifest.dominios`; ausente = registro vacío (contenido
    /// legacy que solo usa `blocks`).
    pub fn desde_manifest(
        valor: &serde_json::Value,
        id_juego: &str,
    ) -> anyhow::Result<Self> {
        let Some(crudo) = valor.get("dominios") else {
            return Ok(Self::default());
        };
        let nombres: Vec<String> = serde_json::from_value(crudo.clone())
            .map_err(|error| anyhow::anyhow!("{id_juego}: 'dominios' inválido: {error}"))?;
        Self::desde_lista(&nombres, id_juego)
    }

    pub fn desde_lista(nombres: &[String], id_juego: &str) -> anyhow::Result<Self> {
        ensure!(!nombres.is_empty(), "{id_juego}: `dominios` vacío");
        ensure!(
            nombres.len() <= MAX_DOMINIOS,
            "{id_juego}: `dominios` declara {} nombres; el tope es {MAX_DOMINIOS} (máscara u64)",
            nombres.len()
        );
        let mut bits = BTreeMap::new();
        for nombre in nombres {
            ensure!(
                nombre_valido(nombre),
                "{id_juego}: dominio inválido '{nombre}' (usa minúsculas, dígitos y _)"
            );
            let bit = 1u64 << bits.len();
            ensure!(
                bits.insert(nombre.clone(), bit).is_none(),
                "{id_juego}: dominio '{nombre}' repetido en `dominios`"
            );
        }
        Ok(Self { bits })
    }

    /// Compila una lista de nombres a máscara. Lista vacía = error: el
    /// campo se omite para el default legacy, no se declara vacío.
    pub fn mascara(&self, nombres: &[String], contexto: &str) -> anyhow::Result<u64> {
        ensure!(
            !nombres.is_empty(),
            "{contexto}: lista vacía (omite el campo para el comportamiento legacy)"
        );
        let mut mascara = 0;
        let mut vistos = BTreeSet::new();
        for nombre in nombres {
            let Some(bit) = self.bits.get(nombre) else {
                bail!(
                    "{contexto}: el dominio '{nombre}' no está declarado en `dominios` del manifiesto"
                );
            };
            ensure!(
                vistos.insert(nombre.as_str()),
                "{contexto}: dominio '{nombre}' repetido"
            );
            mascara |= *bit;
        }
        Ok(mascara)
    }
}

pub(crate) fn nombre_valido(nombre: &str) -> bool {
    let mut chars = nombre.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn lista(nombres: &[&str]) -> Vec<String> {
        nombres.iter().map(|nombre| nombre.to_string()).collect()
    }

    #[test]
    fn compila_bits_en_orden_y_rechaza_desconocidos() {
        let registro = RegistroDominios::desde_lista(&lista(&["piso", "agua", "vuelo"]), "x")
            .expect("registro válido");
        assert_eq!(registro.mascara(&lista(&["piso"]), "cuerpo").unwrap(), 1);
        assert_eq!(registro.mascara(&lista(&["agua", "vuelo"]), "cuerpo").unwrap(), 0b110);
        assert!(
            registro
                .mascara(&lista(&["fuego"]), "cuerpo")
                .unwrap_err()
                .to_string()
                .contains("fuego"),
            "el nombre desconocido se rechaza"
        );
    }

    #[test]
    fn rechaza_repetidos_vacios_y_topes() {
        assert!(RegistroDominios::desde_lista(&lista(&["piso", "piso"]), "x").is_err());
        assert!(RegistroDominios::desde_lista(&[], "x").is_err());
        assert!(RegistroDominios::desde_lista(&lista(&["Piso"]), "x").is_err());
        let sesenta_y_cinco: Vec<String> = (0..65).map(|i| format!("d{i}")).collect();
        assert!(RegistroDominios::desde_lista(&sesenta_y_cinco, "x").is_err());

        let registro = RegistroDominios::desde_lista(&lista(&["piso"]), "x").unwrap();
        assert!(registro.mascara(&lista(&["piso", "piso"]), "cuerpo").is_err());
        assert!(registro.mascara(&[], "cuerpo").is_err());
    }
}
