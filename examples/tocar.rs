//! Toca cada arquivo por instantes pelo motor do app, sem janela e sem som, e diz o que aconteceu. Dos vídeos,
//! grava em PNG o que apareceu na tela: `cargo run --example tocar -- <pasta dos PNG> <arquivos>`.

use nucleo::edicao::salvar_foto;
use nucleo::motor::{Aviso, Motor, Pedido};
use nucleo::pintor::Imagem;
use std::{env, path::PathBuf, sync::mpsc, thread::sleep, time::Duration};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

fn main() {
    // SAFETY: primeira chamada COM desta thread.
    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let pasta = args.next().expect("falta a pasta dos PNG");
    // `SHARK_GIRO` (0 a 3) e `SHARK_PREENCHER` conferem essas opções.
    let giro = env::var("SHARK_GIRO").map_or(0, |g| g.parse().unwrap());
    let (envia, recebe) = mpsc::channel();
    let m = Motor::novo(move |n, a| _ = envia.send((n, a))).unwrap();
    m.volume(0.0, true);
    // `SHARK_SAIDA` escolhe a saída de som por uma parte do nome.
    let todas = recebe.recv_timeout(Duration::from_secs(5)).map(|x| x.1);
    let Ok(Aviso::Saidas(todas)) = todas else {
        panic!("sem a lista de saídas de som: {todas:?}");
    };
    println!("saídas: {:?}", todas.iter().map(|s| &s.nome).collect::<Vec<_>>());
    if let Ok(nome) = env::var("SHARK_SAIDA") {
        let s = todas
            .iter()
            .find(|s| s.nome.contains(&nome))
            .expect("saída desconhecida");
        m.saida(Some(s.id.clone()));
    }
    m.girar(giro);
    m.preencher(env::var_os("SHARK_PREENCHER").is_some());
    // `SHARK_IMAGEM="brilho,contraste,cor,nitidez"`.
    if let Ok(t) = env::var("SHARK_IMAGEM") {
        let v: Vec<f64> = t.split(',').map(|x| x.parse().unwrap()).collect();
        m.ajustar_imagem(Imagem {
            brilho: v[0],
            contraste: v[1],
            cor: v[2],
            nitidez: v[3],
        });
    }
    m.redimensionar((960, 600), (1.0, 1.0));
    for a in args {
        let n = m.abrir(Pedido {
            caminho: a.clone(),
            titulo: "Teste".into(),
            inicio: 2.0,
            ..Default::default()
        });
        sleep(Duration::from_millis(1200));
        m.pausar();
        sleep(Duration::from_millis(200));
        let e = m.estado();
        println!("{}: {e:?} áudios {:?}", a.display(), m.audios());
        if e.video.0 > 0 {
            // Parado, um novo tamanho precisa redesenhar o quadro.
            m.redimensionar((800, 800), (1.0, 1.0));
            let (l, h, mut v) = m.tela().foto().unwrap();
            v.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
            let mut t = resvg::tiny_skia::Pixmap::new(l, h).unwrap();
            t.data_mut().copy_from_slice(&v);
            t.save_png(pasta.join(a.file_name().unwrap()).with_extension("png"))
                .unwrap();
            m.redimensionar((960, 600), (1.0, 1.0));
        }
        if e.video.0 > 0 {
            let foto = pasta.join("foto.png");
            println!(
                "  foto: {:?}",
                m.quadro().and_then(|(l, a, v)| salvar_foto(&foto, (l, a), &v))
            );
        }
        m.ir_para(e.total - 0.5);
        m.tocar();
        sleep(Duration::from_millis(1000));
        let avisos: Vec<Aviso> = recebe.try_iter().filter(|x| x.0 == n).map(|x| x.1).collect();
        println!("  avisos: {avisos:?}");
    }
}
