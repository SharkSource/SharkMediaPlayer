//! As capas dos discos e as miniaturas dos vídeos, lidas em uma thread própria e guardadas enquanto o app está aberto.
//! As que faltam nos arquivos vêm da internet por outra thread, para não atrasar as do disco.

use nucleo::biblioteca::{Faixa, Tipo};
use nucleo::{biblioteca, casca, rede, trancar};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};

pub type Bytes = Arc<[u8]>;
type Pedido = (PathBuf, Box<dyn Fn(Option<Bytes>) + Send>);

/// Quantas ficam na memória.
const GUARDADAS: usize = 160;
/// E quanto podem ocupar juntas, em bytes: há capas de vários megabytes.
const MEMORIA: usize = 24 << 20;

static ONLINE: AtomicBool = AtomicBool::new(false);
static PRONTAS: LazyLock<Mutex<HashMap<PathBuf, Option<Bytes>>>> = LazyLock::new(Mutex::default);
static PEDIDOS: LazyLock<Mutex<Sender<Pedido>>> = LazyLock::new(|| {
    fila(|(p, ao)| {
        let c = pronta(&p).unwrap_or_else(|| {
            let c = match biblioteca::tipo(&p) {
                _ if biblioteca::endereco(&p) => None,
                Some(Tipo::Video) if !biblioteca::na_nuvem(&p) => casca::miniatura(&p, 480),
                Some(Tipo::Video) => None,
                _ => biblioteca::capa(&p),
            };
            guardar(p.clone(), c.map(Bytes::from))
        });
        let falta = c.is_none() && ONLINE.load(Relaxed) && biblioteca::tipo(&p) == Some(Tipo::Musica);
        ao(c);
        if falta && !biblioteca::endereco(&p) {
            _ = trancar(&DE_FORA).send((p, ao));
        }
    })
});
static DE_FORA: LazyLock<Mutex<Sender<Pedido>>> = LazyLock::new(|| {
    fila(|(p, ao)| {
        // Pode ter sido desligado, ou a mesma capa ter chegado, enquanto este pedido esperava.
        if let Some(Some(c)) = pronta(&p) {
            ao(Some(c));
        } else if ONLINE.load(Relaxed)
            && let Some(c) = Faixa::ler(&p).and_then(|f| rede::capa(&f.dono, &f.album))
        {
            ao(guardar(p, Some(Bytes::from(c))));
        }
    })
});

fn fila(cada: impl Fn(Pedido) + Send + 'static) -> Mutex<Sender<Pedido>> {
    let (envia, recebe) = channel();
    std::thread::spawn(move || recebe.into_iter().for_each(cada));
    Mutex::new(envia)
}

fn guardar(p: PathBuf, c: Option<Bytes>) -> Option<Bytes> {
    let mut v = trancar(&PRONTAS);
    let ocupam: usize = v.values().chain([&c]).flatten().map(|c| c.len()).sum();
    if v.len() >= GUARDADAS || ocupam > MEMORIA {
        v.clear();
    }
    v.insert(p, c.clone());
    c
}

/// Liga ou desliga a busca na internet; as que faltavam são procuradas quando aparecerem de novo.
pub fn online(sim: bool) {
    if ONLINE.swap(sim, Relaxed) != sim {
        trancar(&PRONTAS).retain(|_, c| c.is_some());
    }
}

/// `Some(None)` é um arquivo já lido e sem capa.
pub fn pronta(p: &PathBuf) -> Option<Option<Bytes>> {
    trancar(&PRONTAS).get(p).cloned()
}

/// `ao` pode ser chamada duas vezes: sem capa e, mais tarde, com a que veio da internet.
pub fn pedir(p: PathBuf, ao: impl Fn(Option<Bytes>) + Send + 'static) {
    _ = trancar(&PEDIDOS).send((p, Box::new(ao)));
}
