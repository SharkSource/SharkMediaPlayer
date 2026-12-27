//! Procura aparelhos por alguns segundos e, se um número da lista for dado, transmite para ele sem a interface:
//! `cargo run --example transmitir -- <arquivo> [número]`.

use nucleo::motor::{Motor, Pedido};
use nucleo::transmissao::Procura;
use std::{env, path::PathBuf, sync::mpsc, thread::sleep, time::Duration, time::Instant};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

fn main() {
    // SAFETY: primeira chamada COM desta thread.
    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let arquivo = args.next().expect("falta o arquivo");
    let numero = args.next().map(|n| n.to_string_lossy().parse::<usize>().unwrap());

    let (envia, recebe) = mpsc::channel();
    let procura = Procura::nova(true, move |a| _ = envia.send(a));
    sleep(Duration::from_secs(5));
    let v: Vec<_> = recebe.try_iter().flatten().collect();
    for (i, (nome, id)) in v.iter().enumerate() {
        println!("{i}: {nome} | {id}");
    }
    let Some((nome, id)) = numero.and_then(|i| v.get(i)) else {
        return;
    };
    drop(procura);

    println!("transmitindo para {nome}");
    let antes = Instant::now();
    let m = Motor::novo(move |_, a| println!("  {:.1} s: {a:?}", antes.elapsed().as_secs_f32())).unwrap();
    m.volume(0.0, true);
    m.abrir(Pedido {
        caminho: arquivo,
        titulo: "Teste".into(),
        ..Default::default()
    });
    sleep(Duration::from_secs(2));
    m.transmitir(id.clone());
    let ver = |passo: &str, segundos: u64| {
        for _ in 0..segundos {
            sleep(Duration::from_secs(1));
        }
        let e = m.estado();
        println!(
            "  {:.1} s, {passo}: no aparelho={} tocando={} em {:.1} de {:.1}",
            antes.elapsed().as_secs_f32(),
            m.transmitindo(),
            e.tocando,
            e.posicao,
            e.total
        );
    };
    ver("começo", 6);
    ver("tocando", 6);
    m.pausar();
    ver("pausado", 4);
    m.ir_para(60.0);
    m.tocar();
    ver("de 60 s", 6);
    m.parar_de_transmitir();
    ver("de volta", 2);
}
