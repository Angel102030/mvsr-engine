//! Carga un lab de `contenido/labs/`, avanza N ticks y publica el estado
//! cuantizado del mundo. Ejemplo mínimo del contrato del motor:
//!
//!   cargo run -p motor-reloj --example simular_lab -- lab_dominios_mvsr 20
//!
//! La raíz de contenido se toma de `CONTENIDO_DIR` o, si falta, de
//! `./contenido`. Los mapas `.map` se compilan a `.map.bin` antes de cargar
//! (el motor no lee texto en runtime).

use std::path::PathBuf;
use std::process::ExitCode;

use motor_reloj::agencia::digest;
use motor_reloj::faro;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let id = args.next().unwrap_or_else(|| "lab_wire".to_string());
    let ticks: u64 = match args.next().map(|s| s.parse()) {
        Some(Ok(n)) => n,
        Some(Err(_)) => {
            eprintln!("los ticks deben ser un entero positivo");
            return ExitCode::from(2);
        }
        None => 20,
    };
    let raiz = std::env::var("CONTENIDO_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("contenido"));
    if let Err(error) = mapa_mvsr::compilar_directorio(&raiz) {
        eprintln!("no se compilaron los mapas de {}: {error:#}", raiz.display());
        return ExitCode::FAILURE;
    }
    let mut manifiesto = match faro::cargar(&raiz, &id) {
        Ok(manifiesto) => manifiesto,
        Err(error) => {
            eprintln!("el faro no cargó `{id}`: {error:#}");
            return ExitCode::FAILURE;
        }
    };
    for _ in 0..ticks {
        manifiesto.mundo.paso(&[]);
    }
    println!(
        "{id}: tick={} entidades={} digest={:016x}",
        manifiesto.mundo.tick(),
        manifiesto.mundo.entidades().len(),
        digest(&manifiesto.mundo)
    );
    ExitCode::SUCCESS
}
