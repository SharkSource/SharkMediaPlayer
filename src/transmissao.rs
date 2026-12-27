//! Tocar em uma TV ou caixa de som da rede, por DLNA. A transmissão do próprio Windows (`Windows.Media.Casting`)
//! não serve: aqui ela recusa todos os aparelhos que encontra, ao que parece por o sistema não estar em inglês.
//!
//! O app diz ao aparelho o que tocar, e ele busca o arquivo aqui. Nada sai da rede local, e só o arquivo que está
//! tocando é servido, só para o aparelho escolhido e só enquanto a transmissão durar.

use crate::biblioteca::endereco;
use crate::trancar;
use std::collections::HashSet;
use std::fs::File;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};
use ureq::Agent;
use ureq::http::Uri;
use windows::Win32::Foundation::{ERROR_MORE_DATA, HANDLE, NO_ERROR, WIN32_ERROR};
use windows::Win32::Networking::HttpServer::*;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::core::{GUID, HSTRING, PCSTR};

type Resultado<T> = Result<T, String>;

const GRUPO: (Ipv4Addr, u16) = (Ipv4Addr::new(239, 255, 255, 250), 1900);
const TOCADOR: &str = "urn:schemas-upnp-org:device:MediaRenderer:1";
/// Quanto dura a busca; os aparelhos respondem em até 2 segundos, e o pedido é repetido.
const BUSCA: Duration = Duration::from_secs(8);
/// Na primeira vez a TV pergunta a quem está nela se aceita.
const ESPERA: Duration = Duration::from_secs(30);
/// Aceita pular para qualquer ponto; o resto é o que os aparelhos esperam ler.
const DLNA: &str = "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000";
/// Endereço que o Windows reserva para isto: qualquer usuário pode servir nele, e o firewall já o abre só para os
/// aparelhos que recebem mídia.
const PORTA: u16 = 10246;

const BARRADO: &str = "O aparelho aceitou, mas não conseguiu buscar o arquivo neste computador. Se a sua rede é de casa, \
    marque-a como privada em Configurações do Windows > Rede e Internet: na pública, o firewall barra a TV.";

static CLIENTE: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .user_agent(concat!("SharkMediaPlayer/", env!("CARGO_PKG_VERSION")))
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(4)))
        .timeout_global(Some(ESPERA))
        .build()
        .into()
});

/// O texto de dentro da primeira `<nome>`, com ou sem prefixo. Basta para as respostas curtas destes aparelhos.
fn dentro<'a>(xml: &'a str, nome: &str) -> Option<&'a str> {
    let mut resto = xml;
    loop {
        let i = resto.find('<')?;
        resto = &resto[i + 1..];
        let fim = resto.find('>')?;
        let marca = resto[..fim].split_whitespace().next().unwrap_or_default();
        if marca.rsplit(':').next() == Some(nome) && !marca.starts_with('/') {
            let corpo = &resto[fim + 1..];
            return Some(corpo[..corpo.find(&format!("</{marca}>"))?].trim());
        }
    }
}

fn escapar(t: &str) -> String {
    let t: String = t.chars().filter(|c| !c.is_control()).collect();
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn desescapar(t: &str) -> String {
    t.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn em_horas(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// `None` quando o aparelho não sabe, e responde `NOT_IMPLEMENTED`.
fn de_horas(t: &str) -> Option<f64> {
    t.split(':')
        .try_fold(0.0, |s, p| Some(s * 60.0 + p.parse::<f64>().ok()?))
}

/// O trecho pedido por um cabeçalho `Range`: começo e tamanho. `None` se ele não cabe no arquivo.
fn trecho(range: Option<&str>, total: u64) -> Option<(u64, u64)> {
    // Sem cabeçalho, ou com mais de um trecho, vai o arquivo inteiro.
    let Some((de, ate)) = range
        .and_then(|r| r.trim().strip_prefix("bytes="))
        .filter(|r| !r.contains(','))
        .and_then(|r| r.split_once('-'))
    else {
        return Some((0, total));
    };
    let (de, ate) = match (de.parse::<u64>(), ate.parse::<u64>()) {
        (Ok(de), Ok(ate)) => (de, ate.min(total.checked_sub(1)?)),
        (Ok(de), Err(_)) => (de, total.checked_sub(1)?),
        // Só o final do arquivo.
        (Err(_), Ok(n)) if n > 0 => (total.saturating_sub(n), total.checked_sub(1)?),
        _ => return Some((0, total)),
    };
    (de <= ate).then(|| (de, ate - de + 1))
}

/// Os nomes que os aparelhos dão ao formato; vale o primeiro que ele disser que aceita.
fn formatos(p: &Path) -> &'static [&'static str] {
    let e = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match e.as_str() {
        "mkv" => &["video/x-matroska", "video/x-mkv"],
        "webm" => &["video/webm"],
        "avi" => &["video/avi", "video/x-msvideo"],
        "mov" => &["video/quicktime"],
        "wmv" | "asf" => &["video/x-ms-wmv"],
        "ts" | "m2ts" | "mts" => &["video/vnd.dlna.mpeg-tts", "video/mpeg"],
        "mpg" | "mpeg" => &["video/mpeg"],
        "3gp" | "3g2" => &["video/3gpp"],
        "mp3" => &["audio/mpeg"],
        "m4a" | "aac" => &["audio/mp4", "audio/x-m4a"],
        "flac" => &["audio/flac", "audio/x-flac"],
        "wav" => &["audio/wav", "audio/x-wav"],
        "wma" => &["audio/x-ms-wma"],
        "ogg" | "oga" | "opus" => &["audio/ogg"],
        _ => &["video/mp4"],
    }
}

/// Um aparelho da rede, pela descrição que ele publica.
struct Aparelho {
    nome: String,
    ip: IpAddr,
    transporte: String,
    conexao: String,
}

impl Aparelho {
    /// `local` é o endereço da descrição. Só vale o que aponta para o próprio aparelho.
    fn ler(local: &str) -> Resultado<Self> {
        let base: Uri = local.parse().map_err(|_| "O aparelho deu um endereço inválido.")?;
        let casa = base.authority().ok_or("O aparelho deu um endereço inválido.")?.as_str();
        let ip = base
            .host()
            .and_then(|h| h.parse().ok())
            .ok_or("O aparelho deu um endereço inválido.")?;
        let xml = CLIENTE
            .get(local)
            .config()
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .call()
            .and_then(|mut r| r.body_mut().with_config().limit(512 * 1024).read_to_string())
            .map_err(|e| format!("O aparelho não respondeu. {e}"))?;
        let controle = |servico: &str| {
            let s = xml
                .split("<service>")
                .find(|s| s.contains(&format!("service:{servico}:1</serviceType>")))?;
            let c = desescapar(dentro(s, "controlURL")?);
            // Pode vir inteiro ou só o caminho; de outra máquina, não serve.
            match c.strip_prefix("http://") {
                Some(r) => r.split('/').next().filter(|a| *a == casa).map(|_| c.clone()),
                None => Some(format!("http://{casa}/{}", c.trim_start_matches('/'))),
            }
        };
        Ok(Self {
            nome: desescapar(dentro(&xml, "friendlyName").unwrap_or("Aparelho sem nome")),
            ip,
            transporte: controle("AVTransport").ok_or("O aparelho não recebe mídia.")?,
            conexao: controle("ConnectionManager").unwrap_or_default(),
        })
    }

    fn pedir(&self, acao: &str, dados: &str) -> Resultado<String> {
        soap(
            &self.transporte,
            "AVTransport",
            acao,
            &format!("<InstanceID>0</InstanceID>{dados}"),
        )
    }

    /// Os formatos que ele aceita, como vêm.
    fn aceita(&self) -> String {
        soap(&self.conexao, "ConnectionManager", "GetProtocolInfo", "")
            .ok()
            .and_then(|r| dentro(&r, "Sink").map(str::to_string))
            .unwrap_or_default()
    }
}

fn soap(url: &str, servico: &str, acao: &str, dados: &str) -> Resultado<String> {
    let tipo = format!("urn:schemas-upnp-org:service:{servico}:1");
    let corpo = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:{acao} xmlns:u=\"{tipo}\">{dados}</u:{acao}></s:Body></s:Envelope>"
    );
    // Só abrir pode depender de alguém aceitar na TV.
    let espera = if acao == "SetAVTransportURI" {
        ESPERA
    } else {
        Duration::from_secs(5)
    };
    let mut r = CLIENTE
        .post(url)
        .config()
        .timeout_global(Some(espera))
        .build()
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPAction", format!("\"{tipo}#{acao}\""))
        .send(corpo)
        .map_err(|e| format!("O aparelho não respondeu. {e}"))?;
    let certo = r.status().is_success();
    let t = r
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_string()
        .unwrap_or_default();
    if certo {
        return Ok(t);
    }
    let motivo = dentro(&t, "errorDescription").map(desescapar).unwrap_or_default();
    let codigo = dentro(&t, "errorCode").unwrap_or("sem código");
    Err(format!("O aparelho recusou: {motivo} ({acao}, {codigo})."))
}

/// A busca por aparelhos da rede; para quando é solta.
pub struct Procura(Arc<AtomicBool>);

impl Procura {
    /// `ao` recebe o nome e a identificação de cada aparelho que toca vídeo ou só som, e `None` no fim. É chamada de
    /// outra thread.
    pub fn nova(video: bool, ao: impl Fn(Option<(String, String)>) + Send + 'static) -> Self {
        let parar = Arc::new(AtomicBool::new(false));
        let p = Arc::clone(&parar);
        spawn(move || {
            procurar(video, &p, &|a| ao(Some(a)));
            if !p.load(Relaxed) {
                ao(None);
            }
        });
        Self(parar)
    }
}

impl Drop for Procura {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

fn procurar(video: bool, parar: &AtomicBool, ao: &dyn Fn((String, String))) {
    // Um pedido por placa de rede: com uma VPN ligada, o Windows poderia mandá-lo só por ela.
    let maquina = std::env::var("COMPUTERNAME").unwrap_or_default();
    let placas = (maquina.as_str(), 0).to_socket_addrs().into_iter().flatten();
    let mut placas: Vec<IpAddr> = placas.map(|a| a.ip()).filter(IpAddr::is_ipv4).collect();
    placas.push(Ipv4Addr::UNSPECIFIED.into());
    let v: Vec<UdpSocket> = placas
        .into_iter()
        .filter_map(|ip| {
            let s = UdpSocket::bind((ip, 0)).ok()?;
            s.set_nonblocking(true).ok()?;
            Some(s)
        })
        .collect();
    let pedido = format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {TOCADOR}\r\n\r\n"
    );
    let mut vistos = HashSet::new();
    let (comeco, mut vezes) = (Instant::now(), 0);
    let mut b = [0; 2048];
    while comeco.elapsed() < BUSCA && !parar.load(Relaxed) {
        // UDP se perde: três pedidos, com 2 segundos entre eles.
        if vezes < 3 && comeco.elapsed() >= Duration::from_secs(2) * vezes {
            vezes += 1;
            for s in &v {
                _ = s.send_to(pedido.as_bytes(), GRUPO);
            }
        }
        for s in &v {
            while let Ok((n, de)) = s.recv_from(&mut b) {
                let Some(local) = local(&b[..n], de.ip()) else { continue };
                if !vistos.insert(local.clone()) {
                    continue;
                }
                if let Ok(a) = Aparelho::ler(&local)
                    && (!video || a.aceita().contains(":video/"))
                    && !parar.load(Relaxed)
                {
                    ao((a.nome, local));
                }
            }
        }
        sleep(Duration::from_millis(50));
    }
}

/// O endereço da descrição, na resposta de um aparelho; só se for dele mesmo.
fn local(resposta: &[u8], de: IpAddr) -> Option<String> {
    let t = String::from_utf8_lossy(resposta);
    let l = t.lines().find_map(|l| {
        let (nome, valor) = l.split_once(':')?;
        nome.eq_ignore_ascii_case("location").then(|| valor.trim().to_string())
    })?;
    let u: Uri = l.parse().ok()?;
    (u.scheme_str() == Some("http") && u.host()?.parse() == Ok(de)).then_some(l)
}

/// O que tocar no aparelho.
#[derive(Clone, Debug, Default)]
pub struct Midia {
    pub caminho: PathBuf,
    pub titulo: String,
    pub video: bool,
    pub total: f64,
    pub inicio: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Evento {
    Mudou,
    /// Aceitou, mas não chegou a tocar.
    Falhou(String),
    Acabou,
    /// Pararam no próprio aparelho, ou ele sumiu da rede.
    Parou,
}

enum Ordem {
    Tocar,
    Pausar,
    Ir(f64),
}

#[derive(Clone, Copy)]
struct Agora {
    tocando: bool,
    posicao: f64,
    total: f64,
    lido: Instant,
}

/// Um aparelho tocando. Soltar isto o faz parar.
pub struct Ligacao {
    pub nome: String,
    ordens: Option<Sender<Ordem>>,
    agora: Arc<Mutex<Agora>>,
    fim: Receiver<()>,
}

impl Ligacao {
    /// Bloqueia até o aparelho aceitar. `ao` é chamada de outra thread.
    pub fn nova(id: &str, m: Midia, ao: impl Fn(Evento) + Send + 'static) -> Resultado<Self> {
        let a = Aparelho::ler(id)?;
        let aceita = a.aceita();
        let v = formatos(&m.caminho);
        let formato = v.iter().find(|f| aceita.contains(&format!(":{f}:"))).unwrap_or(&v[0]);
        let (servidor, url) = if endereco(&m.caminho) {
            (None, m.caminho.to_string_lossy().into_owned())
        } else {
            let s = Servidor::novo(m.caminho.clone(), a.ip, formato)?;
            let u = s.url.clone();
            (Some(s), u)
        };
        let classe = if m.video { "videoItem" } else { "audioItem.musicTrack" };
        let sobre = format!(
            "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
             xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\">\
             <item id=\"0\" parentID=\"-1\" restricted=\"1\"><dc:title>{}</dc:title>\
             <upnp:class>object.item.{classe}</upnp:class>\
             <res protocolInfo=\"http-get:*:{formato}:{DLNA}\" duration=\"{}.000\">{}</res></item></DIDL-Lite>",
            escapar(&m.titulo),
            em_horas(m.total),
            escapar(&url)
        );
        let abrir = format!(
            "<CurrentURI>{}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData>",
            escapar(&url),
            escapar(&sobre)
        );
        // O que estivesse tocando lá; sem nada, alguns respondem com erro.
        _ = a.pedir("Stop", "");
        let procurado = servidor.as_ref().map(|s| Arc::clone(&s.procurado));
        // Muitos aparelhos já buscam o arquivo ao abrir, e recusam se não conseguem.
        a.pedir("SetAVTransportURI", &abrir).map_err(|e| match &procurado {
            Some(p) if !p.load(Relaxed) && e.contains(", 716)") => BARRADO.to_string(),
            _ => e,
        })?;
        a.pedir("Play", "<Speed>1</Speed>")?;
        let agora = Arc::new(Mutex::new(Agora {
            tocando: true,
            posicao: m.inicio,
            total: m.total,
            lido: Instant::now(),
        }));
        let (ordens, recebe) = channel();
        let (acabou, fim) = channel();
        let nome = a.nome.clone();
        let c = Controle {
            aparelho: a,
            procurado,
            abrir,
            agora: Arc::clone(&agora),
            // Os aparelhos só pulam depois que começam a tocar.
            pular: (m.inicio > 1.0).then_some(m.inicio),
            comecou: false,
            parado: false,
            pausar_de_novo: None,
        };
        spawn(move || {
            c.cuidar(&recebe, &ao);
            drop(servidor);
            _ = acabou.send(());
        });
        Ok(Self {
            nome,
            ordens: Some(ordens),
            agora,
            fim,
        })
    }

    fn mandar(&self, o: Ordem) {
        if let Some(e) = &self.ordens {
            _ = e.send(o);
        }
    }

    pub fn tocar(&self) {
        self.mandar(Ordem::Tocar);
    }

    pub fn pausar(&self) {
        self.mandar(Ordem::Pausar);
    }

    pub fn ir_para(&self, s: f64) {
        let mut a = trancar(&self.agora);
        (a.posicao, a.lido) = (s, Instant::now());
        self.mandar(Ordem::Ir(s));
    }

    /// Tocando, posição e duração. O aparelho é ouvido uma vez por segundo; no meio, o tempo é contado daqui.
    pub fn estado(&self) -> (bool, f64, f64) {
        let a = *trancar(&self.agora);
        let mais = if a.tocando { a.lido.elapsed().as_secs_f64() } else { 0.0 };
        let fim = if a.total > 0.0 { a.total } else { f64::MAX };
        (a.tocando, (a.posicao + mais).min(fim), a.total)
    }

    /// Ao fechar o app: dá tempo de o aparelho ser avisado.
    pub fn encerrar(mut self) {
        self.ordens = None;
        _ = self.fim.recv_timeout(Duration::from_secs(2));
    }
}

/// A thread que conversa com o aparelho.
struct Controle {
    aparelho: Aparelho,
    procurado: Option<Arc<AtomicBool>>,
    abrir: String,
    agora: Arc<Mutex<Agora>>,
    pular: Option<f64>,
    comecou: bool,
    /// Chegou ao fim: para tocar de novo, o arquivo é aberto outra vez.
    parado: bool,
    /// Quando pularam com o aparelho pausado: alguns voltam a tocar sozinhos, e são pausados de novo.
    pausar_de_novo: Option<Instant>,
}

impl Controle {
    fn cuidar(mut self, ordens: &Receiver<Ordem>, ao: &dyn Fn(Evento)) {
        let (mut falhas, mut ouvido, ligado) = (0, Instant::now(), Instant::now());
        loop {
            let espera = Duration::from_millis(
                if self.comecou && self.pular.is_none() && self.pausar_de_novo.is_none() {
                    1000
                } else {
                    300
                },
            );
            match ordens.recv_timeout(espera.saturating_sub(ouvido.elapsed())) {
                Ok(o) => {
                    // Arrastar a barra manda muitas; só o último pulo interessa.
                    let mut v = vec![o];
                    v.extend(ordens.try_iter());
                    let ultimo = v.iter().rposition(|o| matches!(o, Ordem::Ir(_)));
                    for (i, o) in v.into_iter().enumerate() {
                        if !matches!(o, Ordem::Ir(_)) || Some(i) == ultimo {
                            self.fazer(o);
                        }
                    }
                    ao(Evento::Mudou);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    _ = self.aparelho.pedir("Stop", "");
                    return;
                }
                Err(RecvTimeoutError::Timeout) => ouvido = Instant::now(),
            }
            if self.parado {
                continue;
            }
            let Ok(estado) = self.ouvir() else {
                falhas += 1;
                if falhas == 4 {
                    return ao(Evento::Parou);
                }
                continue;
            };
            falhas = 0;
            // Depois disto, quem o fez tocar foi alguém no próprio aparelho.
            self.pausar_de_novo = self.pausar_de_novo.filter(|q| q.elapsed() < Duration::from_secs(5));
            let antes = *trancar(&self.agora);
            match estado.as_str() {
                "PLAYING" if self.pausar_de_novo.is_some() => {
                    // Se ele recusar, a próxima volta tenta outra vez, até o prazo.
                    if self.aparelho.pedir("Pause", "").is_ok() {
                        self.pausar_de_novo = None;
                    }
                }
                "PLAYING" => {
                    self.comecou = true;
                    if let Some(s) = self.pular.take() {
                        self.fazer(Ordem::Ir(s));
                    }
                    self.tocando(true);
                }
                "PAUSED_PLAYBACK" => {
                    self.comecou = true;
                    self.tocando(false);
                }
                "STOPPED" | "NO_MEDIA_PRESENT" if self.comecou => {
                    self.tocando(false);
                    let onde = antes.posicao + antes.lido.elapsed().as_secs_f64();
                    if antes.total > 0.0 && onde > antes.total - 4.0 {
                        self.parado = true;
                        ao(Evento::Acabou);
                    } else {
                        return ao(Evento::Parou);
                    }
                }
                // Aceitou, mas não conseguiu tocar.
                _ if !self.comecou && ligado.elapsed() > ESPERA => {
                    let barrado = self.procurado.as_ref().is_some_and(|p| !p.load(Relaxed));
                    let motivo = if barrado {
                        BARRADO
                    } else {
                        "O aparelho não conseguiu tocar este arquivo."
                    };
                    _ = self.aparelho.pedir("Stop", "");
                    return ao(Evento::Falhou(motivo.into()));
                }
                _ => {}
            }
            if antes.tocando != trancar(&self.agora).tocando {
                ao(Evento::Mudou);
            }
        }
    }

    fn tocando(&self, sim: bool) {
        trancar(&self.agora).tocando = sim;
    }

    fn ouvir(&self) -> Resultado<String> {
        let r = self.aparelho.pedir("GetTransportInfo", "")?;
        let estado = dentro(&r, "CurrentTransportState").unwrap_or_default().to_string();
        // Parado, a posição volta a zero; e, antes do pulo inicial, ainda não vale.
        if matches!(estado.as_str(), "PLAYING" | "PAUSED_PLAYBACK") && self.pular.is_none() {
            let r = self.aparelho.pedir("GetPositionInfo", "")?;
            let ler = |n| dentro(&r, n).and_then(de_horas);
            let mut a = trancar(&self.agora);
            // Quem pula pausado fica com a posição antiga até voltar a tocar; a daqui é que está certa.
            let vale = (a.tocando || estado == "PLAYING") && self.pausar_de_novo.is_none();
            if let Some(s) = ler("RelTime").filter(|_| vale) {
                // Vem em segundos inteiros: só corrige quando a conta daqui se afasta.
                let aqui = a.posicao + if a.tocando { a.lido.elapsed().as_secs_f64() } else { 0.0 };
                if (aqui - s).abs() > 1.5 {
                    (a.posicao, a.lido) = (s, Instant::now());
                }
            }
            if let Some(t) = ler("TrackDuration").filter(|t| *t > 0.0) {
                a.total = t;
            }
        }
        Ok(estado)
    }

    fn fazer(&mut self, o: Ordem) {
        if self.parado && !matches!(o, Ordem::Pausar) {
            let s = if let Ordem::Ir(s) = o { s } else { 0.0 };
            let certo = self.aparelho.pedir("SetAVTransportURI", &self.abrir).is_ok()
                && self.aparelho.pedir("Play", "<Speed>1</Speed>").is_ok();
            if certo {
                (self.parado, self.comecou) = (false, false);
                self.pular = (s > 1.0).then_some(s);
                let mut a = trancar(&self.agora);
                (a.tocando, a.posicao, a.lido) = (true, s, Instant::now());
            }
            return;
        }
        let (acao, dados) = match o {
            Ordem::Tocar => ("Play", "<Speed>1</Speed>".to_string()),
            Ordem::Pausar => ("Pause", String::new()),
            Ordem::Ir(s) if !self.comecou => return self.pular = Some(s),
            Ordem::Ir(s) => ("Seek", format!("<Unit>REL_TIME</Unit><Target>{}</Target>", em_horas(s))),
        };
        if self.aparelho.pedir(acao, &dados).is_err() {
            return;
        }
        let mut a = trancar(&self.agora);
        if a.tocando {
            a.posicao += a.lido.elapsed().as_secs_f64();
        }
        a.lido = Instant::now();
        match o {
            Ordem::Tocar => {
                a.tocando = true;
                self.pausar_de_novo = None;
            }
            Ordem::Pausar => a.tocando = false,
            Ordem::Ir(s) => {
                a.posicao = s;
                self.pausar_de_novo = (!a.tocando).then(Instant::now);
            }
        }
    }
}

/// Serve um arquivo só, para um aparelho só.
struct Servidor {
    url: String,
    fila: usize,
    sessao: u64,
    grupo: u64,
    /// Os pedidos que estão sendo respondidos, para cortá-los no fim.
    abertos: Arc<Mutex<HashSet<u64>>>,
    /// O aparelho já veio buscar o arquivo.
    procurado: Arc<AtomicBool>,
}

fn conferir(r: u32) -> Resultado<()> {
    if r == NO_ERROR.0 {
        Ok(())
    } else {
        let e = windows::core::Error::from_hresult(WIN32_ERROR(r).to_hresult());
        Err(format!("O Windows não deixou servir o arquivo. {}", e.message()))
    }
}

impl Servidor {
    fn novo(arquivo: PathBuf, cliente: IpAddr, formato: &'static str) -> Resultado<Self> {
        let daqui = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .and_then(|s| {
                s.connect(SocketAddr::new(cliente, 9))?;
                s.local_addr()
            })
            .map_err(|e| format!("O aparelho está fora da rede. {e}"))?
            .ip();
        // O nome ao acaso evita que outro programa adivinhe o endereço, e que dois apps abertos se atrapalhem.
        let nome = GUID::new().map_err(|e| e.message())?.to_u128();
        let extensao = arquivo.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let caminho = format!("MDEServer/{nome:032x}/");
        let v = HTTPAPI_VERSION {
            HttpApiMajorVersion: 2,
            HttpApiMinorVersion: 0,
        };
        let mut s = Self {
            url: format!("http://{daqui}:{PORTA}/{caminho}midia.{extensao}"),
            fila: 0,
            sessao: 0,
            grupo: 0,
            abertos: Arc::default(),
            procurado: Arc::default(),
        };
        // SAFETY: as funções recebem endereços de variáveis locais, que vivem até elas voltarem.
        unsafe {
            conferir(HttpInitialize(v, HTTP_INITIALIZE_SERVER, None))?;
            conferir(HttpCreateServerSession(v, &mut s.sessao, None))?;
            conferir(HttpCreateUrlGroup(s.sessao, &mut s.grupo, None))?;
            let mut fila = HANDLE::default();
            conferir(HttpCreateRequestQueue(v, None, None, None, &mut fila))?;
            s.fila = fila.0 as usize;
            let liga = HTTP_BINDING_INFO {
                Flags: HTTP_PROPERTY_FLAGS { _bitfield: 1 },
                RequestQueueHandle: fila,
            };
            conferir(HttpSetUrlGroupProperty(
                s.grupo,
                HttpServerBindingProperty,
                (&raw const liga).cast(),
                size_of_val(&liga) as u32,
            ))?;
            let u = HSTRING::from(format!("http://+:{PORTA}/{caminho}"));
            conferir(HttpAddUrlToUrlGroup(s.grupo, &u, 0, None))?;
        }
        let (fila, abertos, procurado) = (s.fila, Arc::clone(&s.abertos), Arc::clone(&s.procurado));
        spawn(move || atender(fila, &abertos, &procurado, &Arc::new(arquivo), cliente, formato));
        Ok(s)
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        let fila = HANDLE(self.fila as _);
        // SAFETY: tudo foi criado em `novo`. A fila é fechada por `atender`, que é a última a usá-la.
        unsafe {
            _ = HttpCloseUrlGroup(self.grupo);
            _ = HttpCloseServerSession(self.sessao);
            if self.fila != 0 {
                for id in trancar(&self.abertos).iter() {
                    _ = HttpCancelHttpRequest(fila, *id, None);
                }
                _ = HttpShutdownRequestQueue(fila);
            }
            _ = HttpTerminate(HTTP_INITIALIZE_SERVER, None);
        }
    }
}

/// Recebe os pedidos até a fila ser encerrada. Cada resposta sai em uma thread, porque dura o quanto o aparelho
/// demorar para ler.
fn atender(
    fila: usize,
    abertos: &Arc<Mutex<HashSet<u64>>>,
    procurado: &AtomicBool,
    arquivo: &Arc<PathBuf>,
    cliente: IpAddr,
    formato: &'static str,
) {
    let f = HANDLE(fila as _);
    // `u64` para o alinhamento que as estruturas pedem.
    let mut b = vec![0u64; 2048];
    let mut threads = Vec::new();
    loop {
        let p = b.as_mut_ptr().cast::<HTTP_REQUEST_V2>();
        // SAFETY: `b` tem o tamanho dito, e a chamada só volta depois de preenchê-lo. O que é lido dele, aqui, é
        // copiado antes do próximo pedido.
        let (id, metodo, de, range) = unsafe {
            let r = HttpReceiveHttpRequest(f, 0, Default::default(), p, (b.len() * 8) as u32, None, None);
            if r == ERROR_MORE_DATA.0 {
                // Cabeçalhos com mais de 16 KB: não é um aparelho.
                _ = HttpCancelHttpRequest(f, (*p).Base.RequestId, None);
                continue;
            }
            if r != NO_ERROR.0 {
                break;
            }
            let q = &(*p).Base;
            let a = q.Address.pRemoteAddress;
            let de = (!a.is_null() && (*a).sa_family == AF_INET)
                .then(|| IpAddr::from((*a.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr.to_ne_bytes()));
            let c = &q.Headers.KnownHeaders[HttpHeaderRange.0 as usize];
            let range = (!c.pRawValue.is_null()).then(|| {
                let v = std::slice::from_raw_parts(c.pRawValue.0, c.RawValueLength.into());
                String::from_utf8_lossy(v).into_owned()
            });
            (q.RequestId, q.Verb, de, range)
        };
        let certo = de == Some(cliente) && (metodo == HttpVerbGET || metodo == HttpVerbHEAD);
        procurado.fetch_or(certo, Relaxed);
        trancar(abertos).insert(id);
        let (abertos, arquivo) = (Arc::clone(abertos), Arc::clone(arquivo));
        threads.retain(|t: &std::thread::JoinHandle<()>| !t.is_finished());
        threads.push(spawn(move || {
            responder(
                fila,
                id,
                certo,
                metodo == HttpVerbHEAD,
                range.as_deref(),
                &arquivo,
                formato,
            );
            trancar(&abertos).remove(&id);
        }));
    }
    for t in threads {
        _ = t.join();
    }
    // SAFETY: ninguém mais usa a fila: as respostas acabaram, e não há outra leitura.
    unsafe { _ = HttpCloseRequestQueue(f) };
}

fn responder(fila: usize, id: u64, certo: bool, so_cabecalho: bool, range: Option<&str>, p: &Path, formato: &str) {
    let aberto = File::open(p).and_then(|a| Ok((a.metadata()?.len(), a)));
    let (codigo, parte, total) = match &aberto {
        _ if !certo => (403, None, 0),
        Err(_) => (404, None, 0),
        Ok((total, _)) => match trecho(range, *total) {
            None => (416, None, *total),
            t => (if range.is_some() { 206 } else { 200 }, t, *total),
        },
    };
    let mut r = HTTP_RESPONSE_V2::default();
    let texto = |t: &str| (PCSTR(t.as_ptr()), t.len() as u16);
    let mut por = |qual: HTTP_HEADER_ID, t: &str| {
        let (valor, n) = texto(t);
        r.Base.Headers.KnownHeaders[qual.0 as usize] = HTTP_KNOWN_HEADER {
            RawValueLength: n,
            pRawValue: valor,
        };
    };
    let (de, n) = parte.unwrap_or_default();
    let faixa = match parte {
        Some(_) if n > 0 => format!("bytes {de}-{}/{total}", de + n - 1),
        _ => format!("bytes */{total}"),
    };
    let tamanho = n.to_string();
    if parte.is_some() {
        por(HttpHeaderContentType, formato);
        por(HttpHeaderAcceptRanges, "bytes");
        // Sem corpo, o Windows não tem de onde tirar o tamanho.
        if so_cabecalho {
            por(HttpHeaderContentLength, &tamanho);
        }
    }
    if codigo == 206 || codigo == 416 {
        por(HttpHeaderContentRange, &faixa);
    }
    let mut outros = [
        ("contentFeatures.dlna.org", DLNA),
        ("transferMode.dlna.org", "Streaming"),
    ]
    .map(|(nome, v)| {
        let ((nome, letras), (valor, n)) = (texto(nome), texto(v));
        HTTP_UNKNOWN_HEADER {
            NameLength: letras,
            RawValueLength: n,
            pName: nome,
            pRawValue: valor,
        }
    });
    r.Base.Headers.UnknownHeaderCount = outros.len() as u16;
    r.Base.Headers.pUnknownHeaders = outros.as_mut_ptr();
    r.Base.StatusCode = codigo;
    let mut corpo = HTTP_DATA_CHUNK::default();
    if let (Some(_), Ok((_, a)), false) = (parte, &aberto, so_cabecalho || n == 0) {
        corpo.DataChunkType = HttpDataChunkFromFileHandle;
        corpo.Anonymous.FromFileHandle = HTTP_DATA_CHUNK_0_1 {
            ByteRange: HTTP_BYTE_RANGE {
                StartingOffset: de,
                Length: n,
            },
            FileHandle: HANDLE(a.as_raw_handle()),
        };
        r.Base.EntityChunkCount = 1;
        r.Base.pEntityChunks = &raw mut corpo;
    }
    // SAFETY: os textos, o arquivo e as estruturas apontadas por `r` vivem até o fim da função, e a chamada só volta
    // depois de usá-los.
    unsafe { _ = HttpSendHttpResponse(HANDLE(fila as _), id, 0, &r, None, None, None, None, None, None) };
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn trechos_pedidos() {
        assert_eq!(trecho(None, 100), Some((0, 100)));
        assert_eq!(trecho(Some("bytes=0-"), 100), Some((0, 100)));
        assert_eq!(trecho(Some("bytes=10-19"), 100), Some((10, 10)));
        assert_eq!(trecho(Some("bytes=90-500"), 100), Some((90, 10)));
        assert_eq!(trecho(Some("bytes=-5"), 100), Some((95, 5)));
        assert_eq!(trecho(Some("bytes=100-"), 100), None);
        assert_eq!(trecho(Some("bytes=0-"), 0), None);
        assert_eq!(trecho(Some("coisa"), 100), Some((0, 100)));
    }

    /// Pelo mesmo endereço que uma TV usaria, com este computador no lugar dela.
    #[test]
    fn serve_o_arquivo() {
        let p = std::env::temp_dir().join(format!("shark-servir-{}.mp4", std::process::id()));
        let dados: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&p, &dados).unwrap();
        let s = Servidor::novo(p.clone(), Ipv4Addr::LOCALHOST.into(), "video/mp4").unwrap();
        let ler = |range: Option<&str>| {
            let mut r = CLIENTE.get(&s.url);
            if let Some(v) = range {
                r = r.header("Range", v);
            }
            let mut r = r.call().unwrap();
            let c = r
                .headers()
                .get("content-range")
                .map(|v| v.to_str().unwrap().to_string());
            (r.status().as_u16(), c, r.body_mut().read_to_vec().unwrap())
        };
        assert_eq!(ler(None), (200, None, dados.clone()));
        let meio = Some("bytes 1000-1999/300000".to_string());
        assert_eq!(ler(Some("bytes=1000-1999")), (206, meio, dados[1000..2000].to_vec()));
        assert_eq!(ler(Some("bytes=300000-")).0, 416);
        let r = CLIENTE.head(&s.url).call().unwrap();
        assert_eq!(r.headers()["content-length"], "300000");
        assert_eq!(r.headers()["content-type"], "video/mp4");
        assert!(r.headers().contains_key("contentfeatures.dlna.org"));
        assert!(s.procurado.load(Relaxed));
        // De outro aparelho, nada; e, depois de solto, também não.
        let outro = Servidor::novo(p.clone(), Ipv4Addr::LOCALHOST.into(), "video/mp4").unwrap();
        let url = outro.url.clone();
        drop(outro);
        assert_ne!(CLIENTE.get(&url).call().map_or(0, |r| r.status().as_u16()), 200);
        let alheio = "http://127.0.0.1:10246/".to_string();
        let mut estranho = Servidor::novo(p.clone(), Ipv4Addr::new(127, 0, 0, 9).into(), "video/mp4").unwrap();
        estranho.url = alheio + estranho.url.splitn(4, '/').nth(3).unwrap();
        assert_eq!(CLIENTE.get(&estranho.url).call().unwrap().status().as_u16(), 403);
        assert!(!estranho.procurado.load(Relaxed));
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn respostas_dos_aparelhos() {
        let x = "<?xml version=\"1.0\"?><s:Body><u:Info a=\"b\"><RelTime>1:02:03</RelTime><Vazio></Vazio></u:Info></s:Body>";
        assert_eq!(dentro(x, "RelTime"), Some("1:02:03"));
        assert_eq!(dentro(x, "Vazio"), Some(""));
        assert_eq!(dentro(x, "Time"), None);
        assert_eq!(dentro("<a><b", "b"), None);
        assert_eq!(de_horas("1:02:03.5"), Some(3723.5));
        assert_eq!(de_horas("NOT_IMPLEMENTED"), None);
        assert_eq!(em_horas(3723.9), "1:02:03");
        assert_eq!(desescapar(&escapar("A & \"B\" <c>")), "A & \"B\" <c>");
        // Um aparelho não pode apontar para outra máquina.
        let r = |l: &str| {
            local(
                format!("HTTP/1.1 200 OK\r\nLocation: {l}\r\n\r\n").as_bytes(),
                [10, 0, 0, 2].into(),
            )
        };
        assert!(r("http://10.0.0.2:9197/dmr").is_some());
        assert!(r("http://10.0.0.3:9197/dmr").is_none());
        assert!(r("https://10.0.0.2/dmr").is_none());
    }
}
