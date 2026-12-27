//! Edita sem a interface: `cargo run --example editar -- <origem> <destino> [manter:2:5] [tirar:2:5] [calar:2:5]
//! [giro:1] [semsom] [sosom]`.

use nucleo::edicao::{Copia, Mudanca, partes, salvar};
use std::sync::atomic::AtomicBool;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut c = Copia {
        origem: std::path::absolute(&a[0]).unwrap(),
        destino: std::path::absolute(&a[1]).unwrap(),
        ..Default::default()
    };
    let mut m = Vec::new();
    for x in &a[2..] {
        let v: Vec<&str> = x.split(':').collect();
        let n = |i: usize| v[i].parse::<f64>().unwrap();
        match v[0] {
            "manter" => m.push(Mudanca::Manter(n(1), n(2))),
            "tirar" => m.push(Mudanca::Tirar(n(1), n(2))),
            "calar" => m.push(Mudanca::Calar(n(1), n(2))),
            "giro" => c.giro = n(1) as u8,
            "semsom" => c.sem_som = true,
            "sosom" => c.so_som = true,
            _ => panic!("{x}?"),
        }
    }
    let total = nucleo::casca::duracao(&c.origem).unwrap();
    c.partes = partes(total, &m);
    let i = std::time::Instant::now();
    let r = salvar(&c, |_| {}, &AtomicBool::new(false));
    println!(
        "{r:?} em {:.1} s, de {total} s: {:?}",
        i.elapsed().as_secs_f64(),
        c.partes
    );
}
