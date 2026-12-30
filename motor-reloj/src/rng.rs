//! RNG xorshift64* determinista del motor: entero puro, sin dependencias
//! externas ni reloj de pared.

#![forbid(unsafe_code)]

/// 0 no puede sembrar xorshift (el estado 0 es absorbente): entra como 1.
/// Sin `| 1`: eso colapsaba pares adyacentes (16 y 17 sembraban igual).
pub fn semilla_efectiva(semilla: u64) -> u64 {
    if semilla == 0 { 1 } else { semilla }
}

/// xorshift64*: entero puro y determinista; mismos bits en cualquier
/// plataforma, sin E/S ni reloj de pared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rng(u64);

impl Rng {
    pub fn new(semilla: u64) -> Self {
        Self(semilla_efectiva(semilla))
    }

    pub fn siguiente(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    /// `tope` debe ser > 0 (el módulo por cero es pánico).
    pub fn rango(&mut self, tope: u32) -> u32 {
        (self.siguiente() % tope as u64) as u32
    }

    /// Estado crudo del xorshift64*. Para saves propios del motor que
    /// lo usen; nadie de presentación lo lee.
    pub fn estado(&self) -> u64 {
        self.0
    }

    /// Reconstruye un Rng desde un estado crudo (saves). Si el estado es
    /// 0, entra como 1 (nunca serializar 0; el estado 0 es absorbente).
    pub fn con_estado(estado: u64) -> Self {
        Self(semilla_efectiva(estado))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Congela la salida del RNG: si estos valores cambian, cambian todas
    /// las partidas con semilla.
    #[test]
    fn secuencia_dorada() {
        let casos: [(u64, [u64; 4]); 4] = [
            (0, [0xbafacf624f01c45d, 0x02da6891e507685d, 0xfe17a361146fb7a5, 0xe1f55904ddd37531]),
            (1, [0xbafacf624f01c45d, 0x02da6891e507685d, 0xfe17a361146fb7a5, 0xe1f55904ddd37531]),
            (16, [0xafacf624f01c45d0, 0x0ec136dafa0d6eb8, 0xa88b3cd8408aa050, 0x974a4e0a3c9a68ed]),
            (17, [0x986287d3caaa0a2d, 0xf8d47617bdf1ef15, 0xa9b94010d08657f5, 0xe953f46213bd23e4]),
        ];
        for (semilla, esperado) in casos {
            let mut rng = Rng::new(semilla);
            let obtenido: [u64; 4] = std::array::from_fn(|_| rng.siguiente());
            assert_eq!(obtenido, esperado, "semilla {semilla}");
        }
    }

    #[test]
    fn cero_y_uno_siembran_igual_y_16_17_difieren() {
        assert_eq!(Rng::new(0).siguiente(), Rng::new(1).siguiente());
        assert_ne!(Rng::new(16).siguiente(), Rng::new(17).siguiente());
    }
}
