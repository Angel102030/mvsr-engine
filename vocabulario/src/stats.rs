//! Stats del actor (M62): lo que el autor declara en `stats` y
//! MVS-R heredará en fixed point. Puro datos + la aritmética entera
//! de siempre.

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Stats {
    #[serde(default = "default_hp")]
    pub hp: u32,
    #[serde(default)]
    pub atk: u32,
    #[serde(default)]
    pub def: u32,
}

fn default_hp() -> u32 {
    1
}

impl Stats {
    pub fn max_hp(&self) -> u32 {
        self.hp
    }

    pub fn damage_against(&self, defender: &Stats) -> u32 {
        self.atk.saturating_sub(defender.def).max(1)
    }

    pub fn damage_against_pct(&self, defender: &Stats, pct: u32) -> u32 {
        if pct == 0 {
            return 0;
        }
        (self.damage_against(defender).saturating_mul(pct) / 100).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_subtracts_defense() {
        let attacker = Stats {
            hp: 1,
            atk: 3,
            def: 0,
        };
        let defender = Stats {
            hp: 1,
            atk: 0,
            def: 1,
        };
        assert_eq!(attacker.damage_against(&defender), 2);
    }

    #[test]
    fn damage_never_drops_below_one() {
        let weak = Stats {
            hp: 1,
            atk: 0,
            def: 0,
        };
        let armored = Stats {
            hp: 1,
            atk: 0,
            def: 9,
        };
        assert_eq!(weak.damage_against(&armored), 1);
    }

    #[test]
    fn pct_escala_y_cero_pisa_el_piso() {
        let attacker = Stats {
            hp: 1,
            atk: 10,
            def: 0,
        };
        let defender = Stats {
            hp: 1,
            atk: 0,
            def: 4,
        };
        assert_eq!(attacker.damage_against_pct(&defender, 100), 6);
        assert_eq!(attacker.damage_against_pct(&defender, 50), 3);
        assert_eq!(attacker.damage_against_pct(&defender, 150), 9);
        assert_eq!(attacker.damage_against_pct(&defender, 0), 0);
    }

    #[test]
    fn pct_positivo_nunca_baja_de_uno() {
        let debil = Stats {
            hp: 1,
            atk: 1,
            def: 0,
        };
        let armado = Stats {
            hp: 1,
            atk: 0,
            def: 9,
        };
        assert_eq!(debil.damage_against_pct(&armado, 50), 1);
    }

    #[test]
    fn defaults_fill_missing_fields() {
        let stats: Stats = serde_json::from_str("{}").unwrap();
        assert_eq!(stats.hp, 1);
        assert_eq!(stats.atk, 0);
        assert_eq!(stats.def, 0);
    }
}
