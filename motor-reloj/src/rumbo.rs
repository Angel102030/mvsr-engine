//! Ángulos enteros: la vuelta completa son 1024 unidades (0.35°/unidad,
//! coherente con el punto fijo de 1024 unidades/celda). Todo entero y
//! determinista: seno/coseno por CORDIC (rotación) y atan2 por CORDIC
//! (vectoring), sin flotantes en la simulación. Convención de pantalla: el
//! ángulo 0 apunta a +x y **crece hacia +y** (la y de la pantalla va hacia
//! abajo — así el driver no voltea nada).

/// Unidades de ángulo para una vuelta completa.
pub const VUELTA: i32 = 1024;

/// Resolución interna de CORDIC, escala fija (≈1e-9 de vuelta).
const ESCALA: i64 = 1 << 28;
/// Iteraciones de CORDIC: precisión sobrada para unidades de 1/1024.
const ITERACIONES: usize = 30;
/// atan(2^-i) · ESCALA — tabla hardcodeada, auditable por test golden.
const TABLA_ATAN: [i64; ITERACIONES] = [
    210828714, 124459457, 65760959, 33381290, 16755422, 8385879, 4193963,
    2097109, 1048571, 524287, 262144, 131072, 65536, 32768, 16384, 8192,
    4096, 2048, 1024, 512, 256, 128, 64, 32, 16, 8, 4, 2, 1, 0,
];
/// Ganancia total de CORDIC (Π 1/√(1+2^-2i)) · ESCALA: el vector de
/// entrada sale con magnitud ~ESCALA.
const GANANCIA: i64 = 163008219;
/// Una vuelta completa en unidades de la tabla (radianes · ESCALA):
/// 2π · ESCALA. La tabla atan vive en radianes; los ángulos públicos,
/// en 1/1024 de vuelta — el factor los cruza.
const VUELTA_RAD: i64 = 1686629713;

const fn cordic_sin_cos(angulo: i32) -> (i64, i64) {
    // Plegado: la rotación CORDIC solo converge dentro de ±90°
    // (±284 unidades, margen de la tabla). Fuera, se mide el ángulo
    // opuesto y se voltea el resultado media vuelta.
    let mut a = angulo.rem_euclid(VUELTA);
    let mut voltear = false;
    if a > 768 {
        a -= VUELTA;
    } else if a > 256 {
        a -= 512;
        voltear = true;
    }
    let mut ang_res = (a as i64 * VUELTA_RAD + VUELTA as i64 / 2) / VUELTA as i64;
    let mut x = GANANCIA;
    let mut y: i64 = 0;
    let mut i = 0;
    while i < ITERACIONES {
        let paso = TABLA_ATAN[i];
        if ang_res > 0 {
            let nuevo_x = x - (y >> i);
            y += x >> i;
            x = nuevo_x;
            ang_res -= paso;
        } else {
            let nuevo_x = x + (y >> i);
            y -= x >> i;
            x = nuevo_x;
            ang_res += paso;
        }
        i += 1;
    }
    if voltear {
        (-x, -y)
    } else {
        (x, y)
    }
}

const fn llenar() -> [(i32, i32); VUELTA as usize] {
    let mut tabla = [(0i32, 0i32); VUELTA as usize];
    let mut i = 0;
    while i < VUELTA as usize {
        let (x, y) = cordic_sin_cos(i as i32);
        // Redondeo a escala 1024 (ESCALA/1024 = 2^18).
        tabla[i] = (((x + (1 << 17)) >> 18) as i32, ((y + (1 << 17)) >> 18) as i32);
        i += 1;
    }
    tabla
}

/// LUT de (cos, sin) en escala 1024 — const-eval, cero costo en runtime.
static LUT: [(i32, i32); VUELTA as usize] = llenar();

/// Vector unitario del ángulo (escala 1024: magnitud ≈ 1024). El
/// ángulo se envuelve módulo `VUELTA`.
pub fn vector(angulo: i32) -> (i32, i32) {
    LUT[(angulo & (VUELTA - 1)) as usize]
}

/// Ángulo de un vector (atan2 de pantalla): 0 en +x, crece hacia +y.
/// Vector nulo = ángulo 0 (convención, no error).
pub fn angulo(dx: i64, dy: i64) -> i32 {
    let mayor = dx.abs().max(dy.abs());
    if mayor == 0 {
        return 0;
    }
    let factor = ESCALA / mayor;
    let mut x = dx * factor;
    let mut y = dy * factor;
    // Plegado: el vectoring converge contra +x (ángulo en ±90°). Con
    // x<0 se mide el vector opuesto y se suma media vuelta.
    let mut mitad: i64 = 0;
    if x < 0 {
        x = -x;
        y = -y;
        mitad = VUELTA_RAD / 2;
    }
    let mut ang: i64 = 0;
    // Desenrollado: mismos 30 pasos sin contador ni carga de tabla por
    // iteración; el índice de desplazamiento es constante en cada paso.
    macro_rules! paso {
        ($i:expr) => {{
            let paso = TABLA_ATAN[$i];
            if y > 0 {
                let nuevo_x = x + (y >> $i);
                y -= x >> $i;
                x = nuevo_x;
                ang += paso;
            } else {
                let nuevo_x = x - (y >> $i);
                y += x >> $i;
                x = nuevo_x;
                ang -= paso;
            }
        }};
    }
    paso!(0); paso!(1); paso!(2); paso!(3); paso!(4);
    paso!(5); paso!(6); paso!(7); paso!(8); paso!(9);
    paso!(10); paso!(11); paso!(12); paso!(13); paso!(14);
    // Los pasos 15..29 suman a lo más 16383 unidades de la tabla (rad ·
    // ESCALA). Si el redondeo no cae en esa franja (≈2% de los casos),
    // el resultado ya es el exacto de 30 pasos; solo el borde cercano
    // paga los pasos restantes.
    let mut ajuste = ang + mitad;
    if ajuste < 0 {
        ajuste += VUELTA_RAD;
    }
    let num = ajuste * VUELTA as i64 + VUELTA_RAD / 2;
    const DELTA: i64 = 16384 * VUELTA as i64;
    let resto = num.rem_euclid(VUELTA_RAD);
    if resto >= DELTA && resto <= VUELTA_RAD - DELTA {
        return ((num / VUELTA_RAD) & (VUELTA as i64 - 1)) as i32;
    }
    paso!(15); paso!(16); paso!(17); paso!(18); paso!(19); paso!(20);
    paso!(21); paso!(22); paso!(23); paso!(24); paso!(25); paso!(26);
    paso!(27); paso!(28); paso!(29);
    // El último paso ya no consume x/y; leerlos evita el aviso de
    // asignación muerta sin cambiar el cómputo.
    let _ = (x, y);
    // De unidades de la tabla (radianes · ESCALA) a 1/1024 de vuelta.
    // La división de Rust trunca hacia cero; se suma una vuelta entera
    // cuando el numerador es negativo para truncar = piso (el
    // `rem_euclid` final absorbe la vuelta añadida).
    let mut ajuste = ang + mitad;
    if ajuste < 0 {
        ajuste += VUELTA_RAD;
    }
    (((ajuste * VUELTA as i64 + VUELTA_RAD / 2) / VUELTA_RAD) & (VUELTA as i64 - 1)) as i32
}

/// Diferencia angular con envolvente: hacia cuánto y en qué sentido hay
/// que girar de `desde` a `hacia`, en [-512..=512].
pub fn diferencia(desde: i32, hacia: i32) -> i32 {
    let d = hacia - desde;
    let m = d & (VUELTA - 1);
    if m > VUELTA / 2 {
        m - VUELTA
    } else if m == VUELTA / 2 && d < 0 {
        -VUELTA / 2
    } else {
        m
    }
}

/// Gira `actual` hacia `deseado` a lo sumo `cadencia` unidades por
/// llamada. Cadencia 1024 = instantáneo (toda diferencia es ≤ 512).
pub fn girar(actual: i32, deseado: i32, cadencia: i32) -> i32 {
    let paso = diferencia(actual, deseado).clamp(-cadencia, cadencia);
    (actual + paso) & (VUELTA - 1)
}

/// Cadencia efectiva de giro del casco según la velocidad actual.
///
/// La curva declara puntos `(velocidad, factor)` con factor en 1024;
/// se interpola linealmente entre puntos y se clampea en los extremos.
/// Curva vacía = factor 1024 (comportamiento histórico). Si base y
/// factor son positivos pero el redondeo entero da 0, devuelve 1 para
/// no congelar el giro.
pub fn cadencia_giro(base: i32, curva: &[(i32, i32)], velocidad: i64) -> i32 {
    let base = base.clamp(0, 1024);
    if base == 0 {
        return 0;
    }
    if curva.is_empty() {
        return base;
    }
    let factor = if velocidad <= curva[0].0 as i64 {
        curva[0].1
    } else if velocidad >= curva[curva.len() - 1].0 as i64 {
        curva[curva.len() - 1].1
    } else {
        let mut f = curva[curva.len() - 1].1;
        for par in curva.windows(2) {
            let (v0, f0) = par[0];
            let (v1, f1) = par[1];
            if velocidad <= v1 as i64 {
                let dv = (v1 - v0) as i64;
                f = if dv > 0 {
                    f0 + ((f1 - f0) as i64 * (velocidad - v0 as i64) / dv) as i32
                } else {
                    f0
                };
                break;
            }
        }
        f
    };
    let factor = factor.clamp(0, 1024);
    let cad = (base as i64 * factor as i64) / 1024;
    if factor > 0 && cad == 0 {
        1
    } else {
        cad as i32
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cardinales_exactos() {
        assert_eq!(vector(0), (1024, 0));
        assert_eq!(vector(256), (0, 1024));
        assert_eq!(vector(512), (-1024, 0));
        assert_eq!(vector(768), (0, -1024));
        // Módulo: 1024 y -256 son el mismo ángulo que 0 y 768.
        assert_eq!(vector(1024), (1024, 0));
        assert_eq!(vector(-256), (0, -1024));
    }

    #[test]
    fn diagonales_a_unidad_de_la_lut() {
        // 45° = 128 unidades: (cos, sin) ≈ (724, 724).
        let (x, y) = vector(128);
        assert!((x - 724).abs() <= 1 && (y - 724).abs() <= 1, "45° dio {x},{y}");
    }

    #[test]
    fn atan2_de_los_ejes_es_exacto() {
        assert_eq!(angulo(1, 0), 0);
        assert_eq!(angulo(0, 1), 256);
        assert_eq!(angulo(-1, 0), 512);
        assert_eq!(angulo(0, -1), 768);
        assert_eq!(angulo(1, 1), 128);
        assert_eq!(angulo(-1, -1), 640);
        assert_eq!(angulo(0, 0), 0);
    }

    #[test]
    fn atan2_no_depende_de_la_magnitud() {
        let a = angulo(3, 7);
        assert_eq!(a, angulo(30, 70));
        assert_eq!(a, angulo(3000, 7000));
    }

    #[test]
    fn determinismo_puro_entre_llamadas() {
        // La LUT es const y CORDIC no tiene estado: dos llamadas
        // idénticas dan lo mismo (el mundo no puede derivar).
        assert_eq!(vector(337), vector(337));
        assert_eq!(angulo(123, -456), angulo(123, -456));
    }

    #[test]
    fn girar_con_cadencia_instantanea_termina_en_el_deseado() {
        assert_eq!(girar(900, 100, 1024), 100);
        // Diferencia envuelta: 900 → 100 es +188 unidades (no -800).
        assert_eq!(girar(900, 100, 8), 908);
    }

    #[test]
    fn girar_con_cadencia_limitada_avanza_exacto() {
        // 180° de distancia, cadencia 256: un paso da exactamente 256.
        assert_eq!(girar(0, 512, 256), 256);
        // De 1000 a 0 el camino corto es +24 (no el largo, -1000).
        assert_eq!(girar(1000, 0, 256), 0);
        assert_eq!(girar(1000, 0, 8), 1008);
    }

    #[test]
    fn diferencia_angular_envuelve() {
        assert_eq!(diferencia(0, 100), 100);
        assert_eq!(diferencia(0, -100), -100);
        assert_eq!(diferencia(0, 900), -124);
        assert_eq!(diferencia(900, 0), 124);
        assert_eq!(diferencia(0, 512), 512);
        assert_eq!(diferencia(0, -512), -512);
    }

    #[test]
    fn cadencia_giro_vacia_conserva_la_base() {
        assert_eq!(cadencia_giro(40, &[], 600), 40);
        assert_eq!(cadencia_giro(0, &[], 600), 0);
    }

    #[test]
    fn cadencia_giro_interpola_y_clampea_la_curva() {
        let curva = [(256, 512), (640, 1024), (1024, 512)];
        assert_eq!(cadencia_giro(40, &curva, 0), 20, "clamp bajo en el primer punto");
        assert_eq!(cadencia_giro(40, &curva, 256), 20);
        assert_eq!(cadencia_giro(40, &curva, 448), 30, "punto medio = 768/1024");
        assert_eq!(cadencia_giro(40, &curva, 640), 40, "velocidad de esquina");
        assert_eq!(cadencia_giro(40, &curva, 1024), 20);
        assert_eq!(cadencia_giro(40, &curva, 9000), 20, "clamp alto en el último punto");
    }

    #[test]
    fn cadencia_giro_factor_cero_apaga_y_positivo_minimo_no_congela() {
        let curva = [(0, 0), (512, 0)];
        assert_eq!(cadencia_giro(40, &curva, 200), 0);
        assert_eq!(cadencia_giro(1, &[(0, 512)], 0), 1);
        assert_eq!(cadencia_giro(0, &[(0, 1024)], 0), 0);
    }
}
