//! Toca os arquivos com o `MediaPlayer` do Windows, que já cuida dos codecs e das teclas de mídia.
//! Os quadros de vídeo vão para a `Tela`.

use crate::biblioteca::endereco;
use crate::pintor::Imagem;
use crate::tela::Tela;
use crate::transmissao::{Evento, Ligacao, Midia};
use crate::{equalizador, trancar};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows::Devices::Enumeration::{DeviceClass, DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::Core::{MediaSource, TimedMetadataTrack, TimedTextCue, TimedTextSource};
use windows::Media::MediaPlaybackType;
use windows::Media::Playback::{
    MediaCommandEnablingRule, MediaPlaybackItem, MediaPlaybackState, MediaPlayer, MediaPlayerFailedEventArgs,
    TimedMetadataTrackPresentationMode,
};
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::core::{HSTRING, Interface, Ref, Result};

#[derive(Clone, Debug, PartialEq)]
pub enum Aviso {
    Abriu,
    /// Começou, pausou ou está carregando.
    Mudou,
    Acabou,
    Falhou(String),
    /// As falas de agora; vazio quando não há nenhuma.
    Legenda(String),
    /// Pelas teclas de mídia ou pelo painel do Windows.
    Proxima,
    Anterior,
    /// O aparelho escolhido, pelo nome, começou a tocar.
    Transmitiu(String),
    /// O aparelho escolhido não aceitou a transmissão.
    NaoTransmitiu(String),
    /// As saídas de som conectadas, por nome: ao abrir e quando uma liga ou desliga.
    Saidas(Vec<Saida>),
}

/// Uma caixa de som, um fone ou um monitor com som.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saida {
    /// O código do Windows, que continua o mesmo ao desligar e ligar.
    pub id: String,
    /// Guardado também, para dizer qual é a que está desconectada.
    pub nome: String,
}

/// O que tocar e o que o Windows mostra sobre isso.
#[derive(Clone, Debug, Default)]
pub struct Pedido {
    pub caminho: PathBuf,
    pub titulo: String,
    pub detalhe: String,
    pub video: bool,
    pub inicio: f64,
    /// Arquivo escolhido pelo usuário. Sem ele, vale o de mesmo nome do vídeo.
    pub legenda: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Estado {
    pub tocando: bool,
    pub posicao: f64,
    pub total: f64,
    pub video: (u32, u32),
}

type Ao = Arc<dyn Fn(u64, Aviso) + Send + Sync>;

/// Tocar em um aparelho da rede; sem `ligacao` até ele aceitar.
#[derive(Default)]
struct Transmissao {
    /// Muda a cada pedido, para uma resposta demorada não valer por outra.
    numero: u64,
    ligacao: Option<Ligacao>,
}

/// Quanto o primeiro arquivo espera o Windows dizer quais saídas existem, para não começar na errada.
const ESPERA_DAS_SAIDAS: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Saidas {
    ligadas: Vec<DeviceInformation>,
    /// O Windows já disse todas.
    completas: bool,
    /// A que o usuário escolheu; nada é a padrão do Windows.
    escolhida: Option<String>,
    /// A que o player recebeu.
    em_uso: Option<String>,
}

struct Dentro {
    player: MediaPlayer,
    saidas: Mutex<Saidas>,
    saidas_prontas: Condvar,
    tela: Tela,
    ao: Ao,
    /// O número do pedido atual: o que chega de um pedido antigo é ignorado.
    vez: AtomicU64,
    item: Mutex<Option<MediaPlaybackItem>>,
    /// Como estava e em que velocidade, enquanto o arquivo é reaberto em outra saída de som.
    reabrindo: Mutex<Option<(Estado, f64)>>,
    transmissao: Mutex<Transmissao>,
    pedido: Mutex<Pedido>,
    /// A legenda mostrada, e os avisos ligados nela.
    legenda: Mutex<Option<(usize, TimedMetadataTrack, [i64; 2])>>,
}

pub struct Motor(Arc<Dentro>, Option<DeviceWatcher>);

const SEGUNDO: f64 = 1e7;

fn tempo(s: f64) -> TimeSpan {
    TimeSpan {
        duration: (s.max(0.0) * SEGUNDO) as i64,
    }
}

impl Motor {
    /// `ao` recebe o número do pedido e é chamado de outras threads.
    pub fn novo(ao: impl Fn(u64, Aviso) + Send + Sync + 'static) -> Result<Self> {
        let d = Arc::new(Dentro {
            player: MediaPlayer::new()?,
            saidas: Mutex::default(),
            saidas_prontas: Condvar::new(),
            tela: Tela::nova()?,
            ao: Arc::new(ao),
            vez: AtomicU64::new(0),
            item: Mutex::new(None),
            reabrindo: Mutex::new(None),
            transmissao: Mutex::default(),
            pedido: Mutex::default(),
            legenda: Mutex::new(None),
        });
        let p = &d.player;
        p.SetIsVideoFrameServerEnabled(true)?;
        // Só o executável do app traz o equalizador; nos exemplos, o som toca sem ele.
        if equalizador::existe() {
            p.AddAudioEffect(&HSTRING::from(equalizador::CLASSE), true, None)?;
        }
        // As ligações são fracas: o player não segura o motor, que é quem o fecha.
        let avisar = |a: Aviso| {
            let d = Arc::downgrade(&d);
            move || {
                if let Some(d) = d.upgrade() {
                    d.avisar(a.clone());
                }
            }
        };
        let fraco = Arc::downgrade(&d);
        p.VideoFrameAvailable(&TypedEventHandler::new(move |_, _| {
            if let Some(d) = fraco.upgrade() {
                _ = d.tela.mostrar(&d.player);
            }
            Ok(())
        }))?;
        let fraco = Arc::downgrade(&d);
        p.MediaOpened(&TypedEventHandler::new(move |_, _| {
            if let Some(d) = fraco.upgrade() {
                let s = d.player.PlaybackSession()?;
                d.tela.video((s.NaturalVideoWidth()?, s.NaturalVideoHeight()?));
                // O mesmo arquivo, em outra saída de som: para o app, ele nunca fechou.
                let voltou = trancar(&d.reabrindo).take();
                d.avisar(match voltou {
                    Some((_, velocidade)) => {
                        s.SetPlaybackRate(velocidade)?;
                        Aviso::Mudou
                    }
                    None => Aviso::Abriu,
                });
            }
            Ok(())
        }))?;
        let fraco = Arc::downgrade(&d);
        p.MediaFailed(&TypedEventHandler::new(move |_, a: Ref<MediaPlayerFailedEventArgs>| {
            if let Some(d) = fraco.upgrade() {
                let codigo = a.ok()?.ExtendedErrorCode()?;
                *trancar(&d.reabrindo) = None;
                d.avisar(Aviso::Falhou(codigo.message()));
            }
            Ok(())
        }))?;
        let f = avisar(Aviso::Acabou);
        p.MediaEnded(&TypedEventHandler::new(move |_, _| {
            f();
            Ok(())
        }))?;
        let f = avisar(Aviso::Mudou);
        p.PlaybackSession()?
            .PlaybackStateChanged(&TypedEventHandler::new(move |_, _| {
                f();
                Ok(())
            }))?;
        let c = p.CommandManager()?;
        // A fila é do app: sem isto, o Windows vê um item só e desliga as duas teclas.
        c.NextBehavior()?.SetEnablingRule(MediaCommandEnablingRule::Always)?;
        c.PreviousBehavior()?
            .SetEnablingRule(MediaCommandEnablingRule::Always)?;
        let f = avisar(Aviso::Proxima);
        c.NextReceived(&TypedEventHandler::new(move |_, _| {
            f();
            Ok(())
        }))?;
        let f = avisar(Aviso::Anterior);
        c.PreviousReceived(&TypedEventHandler::new(move |_, _| {
            f();
            Ok(())
        }))?;
        // Sem a lista, o som continua saindo pela padrão.
        let vigia = Dentro::vigiar_saidas(&d).ok();
        if vigia.is_none() {
            trancar(&d.saidas).completas = true;
        }
        Ok(Self(d, vigia))
    }

    /// O código de uma das saídas de `Aviso::Saidas`, ou nada para a padrão do Windows. Vale na hora; enquanto ela
    /// estiver desconectada, vale a padrão.
    pub fn saida(&self, id: Option<String>) {
        let mut s = trancar(&self.0.saidas);
        s.escolhida = id;
        self.0.acertar_saida(&mut s);
    }

    pub fn tela(&self) -> &Tela {
        &self.0.tela
    }

    /// Volta logo: o arquivo é aberto em outra thread, porque um disco de rede pode demorar.
    pub fn abrir(&self, p: Pedido) -> u64 {
        let n = self.0.vez.fetch_add(1, SeqCst) + 1;
        self.0.desligar();
        _ = self.0.player.Pause();
        let d = Arc::clone(&self.0);
        std::thread::spawn(move || {
            if let Err(e) = d.abrir(&p, n)
                && d.vez.load(SeqCst) == n
            {
                (d.ao)(n, Aviso::Falhou(e.message()));
            }
        });
        n
    }

    pub fn fechar(&self) {
        self.0.vez.fetch_add(1, SeqCst);
        self.0.desligar();
        let mut item = trancar(&self.0.item);
        _ = self.0.player.SetSource(None);
        *item = None;
        *trancar(&self.0.reabrindo) = None;
        self.0.tela.apagar();
    }

    pub fn tocar(&self) {
        match &trancar(&self.0.transmissao).ligacao {
            Some(l) => l.tocar(),
            None => _ = self.0.player.Play(),
        }
    }

    pub fn pausar(&self) {
        match &trancar(&self.0.transmissao).ligacao {
            Some(l) => l.pausar(),
            None => _ = self.0.player.Pause(),
        }
    }

    pub fn ir_para(&self, s: f64) {
        match &trancar(&self.0.transmissao).ligacao {
            Some(l) => l.ir_para(s),
            None => _ = self.0.ir_para(s),
        }
    }

    pub fn velocidade(&self, v: f64) {
        if let Ok(p) = self.0.player.PlaybackSession() {
            _ = p.SetPlaybackRate(v);
        }
    }

    /// Em quartos de volta para a direita; vale também para os próximos vídeos.
    pub fn girar(&self, quartos: u8) {
        self.0.tela.girar(quartos);
        self.redesenhar();
    }

    pub fn preencher(&self, sim: bool) {
        self.0.tela.preencher(sim);
        self.redesenhar();
    }

    pub fn ajustar_imagem(&self, i: Imagem) {
        self.0.tela.ajustar(i);
        self.redesenhar();
    }

    /// O quadro de agora em BGRA, no tamanho do vídeo, com o giro e os ajustes da imagem.
    pub fn quadro(&self) -> Result<(u32, u32, Vec<u8>)> {
        self.0.tela.quadro(&self.0.player)
    }

    fn redesenhar(&self) {
        if !self.estado().tocando {
            _ = self.0.tela.mostrar(&self.0.player);
        }
    }

    pub fn transmitindo(&self) -> bool {
        trancar(&self.0.transmissao).ligacao.is_some()
    }

    /// Volta a tocar aqui, do mesmo ponto.
    pub fn parar_de_transmitir(&self) {
        let onde = self.estado().posicao;
        if self.0.desligar() {
            self.ir_para(onde);
            self.tocar();
        }
    }

    /// Volta logo: pausa aqui e, quando o aparelho responde, chega um `Aviso::Transmitiu` ou `Aviso::NaoTransmitiu`.
    pub fn transmitir(&self, aparelho: String) {
        self.0.desligar();
        let numero = trancar(&self.0.transmissao).numero;
        let e = self.estado();
        self.pausar();
        let d = Arc::clone(&self.0);
        std::thread::spawn(move || {
            let p = trancar(&d.pedido).clone();
            let m = Midia {
                caminho: p.caminho,
                titulo: p.titulo,
                video: p.video,
                total: e.total,
                inicio: e.posicao,
            };
            let fraco = Arc::downgrade(&d);
            let l = Ligacao::nova(&aparelho, m, move |x| {
                if let Some(d) = fraco.upgrade() {
                    d.do_aparelho(numero, x);
                }
            });
            let mut t = trancar(&d.transmissao);
            // Trocaram de arquivo ou de aparelho enquanto este respondia; soltar a ligação o faz parar.
            if t.numero != numero {
                return;
            }
            let aviso = match l {
                Ok(l) => {
                    let nome = l.nome.clone();
                    t.ligacao = Some(l);
                    Aviso::Transmitiu(nome)
                }
                Err(e) => Aviso::NaoTransmitiu(e),
            };
            drop(t);
            if e.tocando && matches!(aviso, Aviso::NaoTransmitiu(_)) {
                _ = d.player.Play();
            }
            d.avisar(aviso);
        });
    }

    /// Só daqui: o volume da TV fica com o controle dela, para não haver susto.
    pub fn volume(&self, v: f64, mudo: bool) {
        _ = self.0.player.SetVolume(v.clamp(0.0, 1.0));
        _ = self.0.player.SetIsMuted(mudo);
    }

    pub fn redimensionar(&self, pixels: (u32, u32), escala: (f32, f32)) {
        if self.0.tela.redimensionar(pixels, escala) && !self.estado().tocando {
            _ = self.0.tela.mostrar(&self.0.player);
        }
    }

    pub fn estado(&self) -> Estado {
        self.0.estado().unwrap_or_default()
    }

    /// Os nomes das trilhas de áudio e a que está tocando.
    pub fn audios(&self) -> (Vec<String>, usize) {
        let ler = || -> Result<_> {
            let item = trancar(&self.0.item);
            let Some(item) = item.as_ref() else {
                return Ok(Default::default());
            };
            let trilhas = item.AudioTracks()?;
            let mut v = Vec::new();
            for i in 0..trilhas.Size()? {
                let t = trilhas.GetAt(i)?;
                let nome = [t.Label()?, t.Language()?].into_iter().find(|n| !n.is_empty());
                v.push(nome.map_or_else(|| format!("Áudio {}", i + 1), |n| n.to_string_lossy()));
            }
            Ok((v, trilhas.SelectedIndex()?.max(0) as usize))
        };
        ler().unwrap_or_default()
    }

    /// Os nomes das legendas e a que está à vista.
    pub fn legendas(&self) -> (Vec<String>, Option<usize>) {
        let ler = || -> Result<Vec<String>> {
            let item = trancar(&self.0.item);
            let Some(item) = item.as_ref() else {
                return Ok(Vec::new());
            };
            let trilhas = item.TimedMetadataTracks()?;
            let mut v = Vec::new();
            for i in 0..trilhas.Size()? {
                let t = trilhas.GetAt(i)?;
                let nome = [t.Label()?, t.Language()?].into_iter().find(|n| !n.is_empty());
                v.push(nome.map_or_else(|| format!("Legenda {}", i + 1), |n| n.to_string_lossy()));
            }
            Ok(v)
        };
        let atual = trancar(&self.0.legenda).as_ref().map(|l| l.0);
        (ler().unwrap_or_default(), atual)
    }

    pub fn escolher_legenda(&self, i: Option<usize>) {
        _ = Dentro::escolher_legenda(&self.0, i);
    }

    pub fn escolher_audio(&self, i: usize) {
        if let Some(t) = trancar(&self.0.item).as_ref().and_then(|x| x.AudioTracks().ok()) {
            _ = t.SetSelectedIndex(i as i32);
        }
    }
}

impl Drop for Motor {
    fn drop(&mut self) {
        if let Some(v) = &self.1 {
            _ = v.Stop();
        }
        self.0.vez.fetch_add(1, SeqCst);
        let l = trancar(&self.0.transmissao).ligacao.take();
        if let Some(l) = l {
            l.encerrar();
        }
        _ = self.0.player.Close();
    }
}

impl Dentro {
    fn avisar(&self, a: Aviso) {
        (self.ao)(self.vez.load(SeqCst), a);
    }

    /// Os avisos do Windows chegam de outras threads: primeiro um por saída, depois só o que mudar.
    fn vigiar_saidas(este: &Arc<Self>) -> Result<DeviceWatcher> {
        let v = DeviceInformation::CreateWatcherDeviceClass(DeviceClass::AudioRender)?;
        let mudar = |f: fn(&mut Saidas, Option<&DeviceInformationUpdate>) -> Result<()>| {
            let fraco = Arc::downgrade(este);
            move |u: Option<&DeviceInformationUpdate>| match fraco.upgrade() {
                Some(d) => d.saidas_mudaram(|s| f(s, u)),
                None => Ok(()),
            }
        };
        let fraco = Arc::downgrade(este);
        v.Added(&TypedEventHandler::new(move |_, i: Ref<DeviceInformation>| {
            let i = i.ok()?.clone();
            match fraco.upgrade() {
                Some(d) => d.saidas_mudaram(|s| {
                    s.ligadas.push(i);
                    Ok(())
                }),
                None => Ok(()),
            }
        }))?;
        let f = mudar(|s, u| {
            if let Some(u) = u {
                let id = u.Id()?;
                s.ligadas.retain(|i| i.Id().is_ok_and(|x| x != id));
            }
            Ok(())
        });
        v.Removed(&TypedEventHandler::new(move |_, u: Ref<DeviceInformationUpdate>| {
            f(u.as_ref())
        }))?;
        // Sem esta, o Windows não avisa das outras duas.
        let f = mudar(|s, u| {
            if let Some(u) = u {
                let id = u.Id()?;
                if let Some(i) = s.ligadas.iter().find(|i| i.Id().is_ok_and(|x| x == id)) {
                    i.Update(u)?;
                }
            }
            Ok(())
        });
        v.Updated(&TypedEventHandler::new(move |_, u: Ref<DeviceInformationUpdate>| {
            f(u.as_ref())
        }))?;
        let f = mudar(|s, _| {
            s.completas = true;
            Ok(())
        });
        v.EnumerationCompleted(&TypedEventHandler::new(move |_, _| f(None)))?;
        v.Start()?;
        Ok(v)
    }

    fn saidas_mudaram(&self, f: impl FnOnce(&mut Saidas) -> Result<()>) -> Result<()> {
        let mut s = trancar(&self.saidas);
        f(&mut s)?;
        if !s.completas {
            return Ok(());
        }
        self.acertar_saida(&mut s);
        let uma = |i: &DeviceInformation| -> Result<Saida> {
            Ok(Saida {
                id: i.Id()?.to_string_lossy(),
                nome: i.Name()?.to_string_lossy(),
            })
        };
        let mut v: Vec<Saida> = s.ligadas.iter().filter_map(|i| uma(i).ok()).collect();
        drop(s);
        self.saidas_prontas.notify_all();
        v.sort_by_cached_key(|s| (s.nome.to_lowercase(), s.id.clone()));
        self.avisar(Aviso::Saidas(v));
        Ok(())
    }

    fn acertar_saida(&self, s: &mut Saidas) {
        if !s.completas {
            return;
        }
        let certa = s
            .escolhida
            .as_ref()
            .and_then(|e| s.ligadas.iter().find(|i| i.Id().is_ok_and(|x| x == e.as_str())));
        let id = certa.and(s.escolhida.clone());
        if id != s.em_uso && self.trocar_saida(certa).is_ok() {
            s.em_uso = id;
        }
    }

    /// Com um arquivo aberto, o player falha se a taxa de som da saída nova é outra: ele é reaberto no mesmo ponto.
    fn trocar_saida(&self, saida: Option<&DeviceInformation>) -> Result<()> {
        let item = trancar(&self.item);
        let Some(item) = item.as_ref() else {
            return self.player.SetAudioDevice(saida);
        };
        let velocidade = self.player.PlaybackSession()?.PlaybackRate()?;
        // Uma troca logo depois da outra volta ao ponto da primeira.
        let (antes, velocidade) = match *trancar(&self.reabrindo) {
            Some(r) => r,
            None => (self.daqui()?, velocidade),
        };
        *trancar(&self.reabrindo) = Some((antes, velocidade));
        self.player.SetSource(None)?;
        let trocou = self.player.SetAudioDevice(saida);
        self.player.SetSource(item)?;
        // Uma transmissão ao vivo da internet não tem para onde ir.
        _ = self.ir_para(antes.posicao);
        if antes.tocando {
            self.player.Play()?;
        }
        trocou
    }

    fn esperar_saidas(&self) {
        let falta = |s: &mut Saidas| s.escolhida.is_some() && !s.completas;
        let s = trancar(&self.saidas);
        _ = self.saidas_prontas.wait_timeout_while(s, ESPERA_DAS_SAIDAS, falta);
    }

    fn ir_para(&self, s: f64) -> Result<()> {
        self.player.PlaybackSession()?.SetPosition(tempo(s))
    }

    fn do_aparelho(&self, numero: u64, e: Evento) {
        // O primeiro aviso pode chegar antes de a ligação ser guardada.
        if trancar(&self.transmissao).numero != numero {
            return;
        }
        match e {
            Evento::Mudou => self.avisar(Aviso::Mudou),
            Evento::Acabou => self.avisar(Aviso::Acabou),
            Evento::Parou | Evento::Falhou(_) => {
                // Volta para cá, parado, no mesmo ponto.
                let onde = self.estado().map_or(0.0, |e| e.posicao);
                if self.desligar() {
                    _ = self.ir_para(onde);
                    self.avisar(match e {
                        Evento::Falhou(motivo) => Aviso::NaoTransmitiu(motivo),
                        _ => Aviso::Mudou,
                    });
                }
            }
        }
    }

    /// Termina a transmissão; `false` quando não havia nenhuma.
    fn desligar(&self) -> bool {
        let mut t = trancar(&self.transmissao);
        t.numero += 1;
        t.ligacao.take().is_some()
    }

    fn escolher_legenda(este: &Arc<Self>, i: Option<usize>) -> Result<()> {
        let item = trancar(&este.item);
        let Some(item) = item.as_ref() else {
            return Ok(());
        };
        let trilhas = item.TimedMetadataTracks()?;
        este.soltar_legenda();
        for n in 0..trilhas.Size()? {
            trilhas.SetPresentationMode(n, TimedMetadataTrackPresentationMode::Disabled)?;
        }
        if let Some(i) = i {
            let t = trilhas.GetAt(i as u32)?;
            // Uma por aviso: a mesma função serve às falas que entram e às que saem.
            let ao_mudar = || {
                let fraco = Arc::downgrade(este);
                TypedEventHandler::new(move |t: Ref<TimedMetadataTrack>, _| {
                    if let Some(d) = fraco.upgrade() {
                        d.avisar(Aviso::Legenda(falas(t.ok()?)?));
                    }
                    Ok(())
                })
            };
            let ligados = [t.CueEntered(&ao_mudar())?, t.CueExited(&ao_mudar())?];
            *trancar(&este.legenda) = Some((i, t, ligados));
            trilhas.SetPresentationMode(i as u32, TimedMetadataTrackPresentationMode::ApplicationPresented)?;
        }
        Ok(())
    }

    fn soltar_legenda(&self) {
        if let Some((_, t, [entra, sai])) = trancar(&self.legenda).take() {
            _ = t.RemoveCueEntered(entra);
            _ = t.RemoveCueExited(sai);
        }
        self.avisar(Aviso::Legenda(String::new()));
    }

    fn abrir(&self, p: &Pedido, n: u64) -> Result<()> {
        let fonte = abrir_fonte(&p.caminho)?;
        if p.video
            && let Some(l) = p.legenda.clone().or_else(|| vizinha(&p.caminho))
            && let Ok(l) = legenda_do_arquivo(&l)
        {
            fonte.ExternalTimedTextSources()?.Append(&l)?;
        }
        let item = MediaPlaybackItem::Create(&fonte)?;
        let d = item.GetDisplayProperties()?;
        let (titulo, detalhe) = (HSTRING::from(&p.titulo), HSTRING::from(&p.detalhe));
        if p.video {
            d.SetType(MediaPlaybackType::Video)?;
            d.VideoProperties()?.SetTitle(&titulo)?;
            d.VideoProperties()?.SetSubtitle(&detalhe)?;
        } else {
            d.SetType(MediaPlaybackType::Music)?;
            d.MusicProperties()?.SetTitle(&titulo)?;
            d.MusicProperties()?.SetArtist(&detalhe)?;
        }
        item.ApplyDisplayProperties(&d)?;
        self.esperar_saidas();
        let mut atual = trancar(&self.item);
        // Outro arquivo foi pedido enquanto este abria.
        if self.vez.load(SeqCst) != n {
            return Ok(());
        }
        self.soltar_legenda();
        self.tela.apagar();
        *trancar(&self.reabrindo) = None;
        self.player.SetSource(&item)?;
        *atual = Some(item);
        trancar(&self.pedido).clone_from(p);
        if p.inicio > 0.0 {
            self.player.PlaybackSession()?.SetPosition(tempo(p.inicio))?;
        }
        self.player.Play()
    }

    fn estado(&self) -> Result<Estado> {
        let aqui = match *trancar(&self.reabrindo) {
            Some((antes, _)) => antes,
            None => self.daqui()?,
        };
        let longe = trancar(&self.transmissao).ligacao.as_ref().map(Ligacao::estado);
        Ok(match longe {
            Some((tocando, posicao, total)) => Estado {
                tocando,
                posicao,
                total: if total > 0.0 { total } else { aqui.total },
                ..aqui
            },
            None => aqui,
        })
    }

    /// O estado do player deste computador, mesmo durante uma transmissão.
    fn daqui(&self) -> Result<Estado> {
        let s = self.player.PlaybackSession()?;
        let segundos = |t: TimeSpan| t.duration as f64 / SEGUNDO;
        Ok(Estado {
            tocando: matches!(
                s.PlaybackState()?,
                MediaPlaybackState::Playing | MediaPlaybackState::Buffering | MediaPlaybackState::Opening
            ),
            posicao: segundos(s.Position()?),
            total: segundos(s.NaturalDuration()?),
            video: (s.NaturalVideoWidth()?, s.NaturalVideoHeight()?),
        })
    }
}

fn abrir_fonte(p: &Path) -> Result<MediaSource> {
    let caminho = HSTRING::from(p);
    if endereco(p) {
        MediaSource::CreateFromUri(&Uri::CreateUri(&caminho)?)
    } else {
        MediaSource::CreateFromStorageFile(&StorageFile::GetFileFromPathAsync(&caminho)?.join()?)
    }
}

/// A legenda com o mesmo nome do vídeo, na mesma pasta.
fn vizinha(video: &Path) -> Option<PathBuf> {
    ["srt", "vtt", "ttml"]
        .into_iter()
        .map(|e| video.with_extension(e))
        .find(|p| p.is_file())
}

/// O Windows só lê UTF-8, e muitas legendas ainda vêm em Latin-1: o texto é convertido antes.
fn legenda_do_arquivo(p: &Path) -> Result<TimedTextSource> {
    let b = std::fs::read(p)?;
    let texto = match std::str::from_utf8(&b) {
        Ok(t) => t.trim_start_matches('\u{feff}').to_string(),
        Err(_) => b.iter().map(|&c| char::from(c)).collect(),
    };
    let s = InMemoryRandomAccessStream::new()?;
    let w = DataWriter::CreateDataWriter(&s)?;
    w.WriteBytes(texto.as_bytes())?;
    w.StoreAsync()?.join()?;
    w.DetachStream()?;
    s.Seek(0)?;
    TimedTextSource::CreateFromStream(&s)
}

fn falas(t: &TimedMetadataTrack) -> Result<String> {
    let mut v = Vec::new();
    let ativas = t.ActiveCues()?;
    for i in 0..ativas.Size()? {
        if let Ok(c) = ativas.GetAt(i)?.cast::<TimedTextCue>() {
            let linhas = c.Lines()?;
            for n in 0..linhas.Size()? {
                v.push(linhas.GetAt(n)?.Text()?.to_string_lossy());
            }
        }
    }
    Ok(v.join("\n"))
}
