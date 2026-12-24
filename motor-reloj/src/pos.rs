/// Unidades fijas por celda (2^10): densidad del núcleo (media celda =
/// 512, `docs/DISENO.md`). Flotantes jamás: deriva entre plataformas.
pub const DENSIDAD: i32 = 1024;

/// Posición en unidades fijas enteras. Rango práctico: ±2.1M celdas por
/// eje (`i32 / DENSIDAD`). Los constructores saturan en los extremos;
/// `desplazar` envuelve (determinista). Ninguna operación paniquea.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
}

impl Pos {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub const fn desde_celda(x: i32, y: i32) -> Self {
        Self::new(x.saturating_mul(DENSIDAD), y.saturating_mul(DENSIDAD))
    }

    /// Centro de la celda (M84): la construcción y los objetivos de
    /// celda caen en el centro, no en la esquina del spawn.
    pub const fn centro_celda(x: i32, y: i32) -> Self {
        Self::new(
            x.saturating_mul(DENSIDAD).saturating_add(512),
            y.saturating_mul(DENSIDAD).saturating_add(512),
        )
    }

    /// Cuantización del borde (cliente): piso, también en
    /// negativos. `DENSIDAD` es 2^10: el desplazamiento aritmético
    /// coincide con `div_euclid(1024)` y evita división por celda.
    pub const fn celda(&self) -> (i32, i32) {
        const { assert!(DENSIDAD == 1 << 10) };
        (self.x >> 10, self.y >> 10)
    }

    pub fn desplazar(&mut self, dx: i32, dy: i32) {
        self.x = self.x.wrapping_add(dx);
        self.y = self.y.wrapping_add(dy);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn centro_celda_satura_en_los_extremos() {
        let pos = Pos::centro_celda(i32::MAX, i32::MIN);
        assert_eq!(pos.x, i32::MAX);
        assert_eq!(pos.y, i32::MIN + 512);
    }

    #[test]
    fn desde_celda_satura_en_los_extremos() {
        let pos = Pos::desde_celda(i32::MAX, i32::MIN);
        assert_eq!(pos, Pos::new(i32::MAX, i32::MIN));
    }

    #[test]
    fn unidad_cuantiza_a_celda_con_piso() {
        assert_eq!(Pos::desde_celda(2, 3), Pos::new(2048, 3072));
        assert_eq!(Pos::desde_celda(2, 3).celda(), (2, 3));
        assert_eq!(Pos::new(511, 1023).celda(), (0, 0));
        assert_eq!(Pos::new(512, 1024).celda(), (0, 1));
        assert_eq!(Pos::new(-512, -1).celda(), (-1, -1));
    }

    #[test]
    fn desplazar_envuelve_en_el_tope() {
        let mut pos = Pos::new(i32::MAX, i32::MIN);
        pos.desplazar(1, -1);
        assert_eq!(pos, Pos::new(i32::MIN, i32::MAX));
    }
}
