//! A janela: guarda o estado, recebe as ações e escolhe o que mostrar.

mod dialogos;
mod edicao;
mod paginas;
mod tema;
mod tocador;

use crate::sistema::{self, Escolha};
use crate::{capas, cor};
use edicao::{Edicao, Editar, Salvando};
use nucleo::atualizacao;
use nucleo::biblioteca::{Biblioteca, Faixa, Tipo};
use nucleo::dados::{Cor, CorDaLegenda, Dados, Lista, Tema};
use nucleo::equalizador::{self, Ganhos};
use nucleo::fila::Fila;
use nucleo::listas;
use nucleo::motor::{Aviso, Estado, Motor, Pedido, Saida};
use nucleo::pintor::Imagem;
use nucleo::transmissao::Procura;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tema::*;
use windows_reactor::*;

const TAMANHO: (f64, f64) = (1180.0, 780.0);
const MINIMO: (f64, f64) = (720.0, 520.0);
/// De quanto em quanto tempo a posição é lida enquanto algo toca.
const RITMO: Duration = Duration::from_millis(250);
/// Em tela cheia, quanto os controles ficam depois que o mouse para.
const PARADO: Duration = Duration::from_secs(3);
const AVISO: Duration = Duration::from_secs(6);
/// Depois do último toque em um controle deslizante, o valor é gravado.
const ASSENTAR: Duration = Duration::from_millis(300);

pub fn abrir() -> windows_core::Result<()> {
    App::run_component::<Janela>(())
}

pub type Faixas = Arc<Vec<Arc<Faixa>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pagina {
    Inicio,
    Musicas,
    Albuns,
    /// Nome e dono.
    Album(String, String),
    Artistas,
    Artista(String),
    Videos,
    Listas,
    Lista(String),
    Fila,
    Busca,
    Ajustes,
}

#[derive(Clone, Debug)]
pub enum Acao {
    Ir(Pagina),
    Voltar,
    EscolherArquivos,
    EscolherPasta(Tipo),
    AbrirPasta,
    SomarNaFila,
    EscolherLegenda,
    Atualizar,
    Lembrar(bool),
    AtualizarSozinho(bool),
    /// O botão da atualização, que procura, baixa ou abre a página.
    AtualizarApp,
    TirarPasta(Tipo, PathBuf),
    Tema(Tema),
    Cor(Cor),
    TamanhoDaLegenda(f64),
    CorDaLegenda(CorDaLegenda),
    MostrarNaPasta(PathBuf),
    CapasOnline(bool),
    PedirEndereco,
    Propriedades,
    Equalizador,
    LigarEqualizador(bool),
    Ganho(usize, f64),
    Ganhos(Ganhos),
    Juntas(bool),
    /// Procura os aparelhos da rede e mostra a lista.
    Transmitir,
    TransmitirPara(String),
    PararDeTransmitir,
    /// Mais um quarto de volta.
    Girar,
    Preencher,
    Editar(Editar),
    /// Abre ou fecha os ajustes da imagem.
    AjustarImagem,
    Imagem(Imagem),
    FecharAviso,
    // O que tocar.
    Tocar(Faixas, Option<usize>),
    Sortear(Faixas),
    EmSeguida(Faixas),
    Enfileirar(Faixas),
    // Na fila.
    IrPara(usize),
    Tirar(usize),
    Mover(usize, usize),
    Limpar,
    // Listas de reprodução.
    NovaLista(Vec<PathBuf>),
    PorNaLista(String, Vec<PathBuf>),
    TirarDaLista(String, usize),
    ApagarLista(String),
    // O que está tocando.
    Alternar,
    Proxima,
    Anterior,
    Pular(f64),
    Aleatoria,
    Repetir,
    Mudo,
    Volume(f64),
    Saida(Option<Saida>),
    Velocidade(f64),
    Audio(usize),
    Legenda(Option<usize>),
    Pequena,
    /// Abre ou fecha a tela do que está tocando.
    Tela(bool),
    Cheia,
}

pub enum Message {
    Nada,
    Pronta(isize),
    Tamanho(f64, f64),
    Esquema(ColorScheme),
    /// O tema já foi trocado por um instante, e pode voltar.
    Repintou,
    Acao(Acao),
    Digitou(String),
    Biblioteca(u64, Arc<Biblioteca>, bool),
    Escolhidos(Vec<PathBuf>, Para),
    Soltou(DroppedData),
    Abrir(Vec<Arc<Faixa>>, Para),
    Motor(u64, Aviso),
    Tique,
    /// O usuário arrastou a posição.
    Posicao(f64),
    Medida((u32, u32), (f32, f32)),
    Mexeu,
    Esconder,
    SumirAviso,
    Atualizacao(atualizacao::Estado),
    Campo(String),
    /// De 0 a 100, da cópia que está sendo salva.
    Progresso(f64),
    Salvou(Result<Option<PathBuf>, String>),
    /// Mais um aparelho da rede, ou o fim da busca.
    Aparelho(Option<(String, String)>),
    Dialogo(ContentDialogResult),
    /// Os controles deslizantes pararam: agora a escolha vai para o disco.
    Guardar,
}

/// Para que serve o que o usuário escolheu.
#[derive(Clone, Copy, PartialEq)]
pub enum Para {
    Tocar,
    Fila,
    Biblioteca(Tipo),
    Legenda,
}

pub type Enviar = LocalSender<Message>;

pub fn ao(e: &Enviar, a: Acao) -> Callback<()> {
    e.callback(move |()| Message::Acao(a.clone()))
}

/// O que espera a resposta do usuário.
#[derive(Clone, Debug)]
enum Pergunta {
    NovaLista(String, Vec<PathBuf>),
    ApagarLista(String),
    Endereco(String),
    Propriedades(Arc<Faixa>),
    Equalizador,
    /// Nome e identificação dos aparelhos achados, e se a busca já acabou.
    Transmitir(Vec<(String, String)>, bool),
}

pub struct Janela {
    janela: isize,
    dados: Rc<Dados>,
    esquema: ColorScheme,
    /// Um instante no tema contrário, para os controles buscarem a cor de destaque nova.
    repintando: Option<ComponentTimer>,
    contrario: WindowTheme,
    tamanho: (f64, f64),

    biblioteca: Arc<Biblioteca>,
    /// A leitura em andamento; uma nova faz a anterior parar.
    leitura: Arc<AtomicU64>,
    /// As pastas da última leitura.
    lidas: Vec<(PathBuf, Option<Tipo>)>,
    lendo: bool,
    pagina: Pagina,
    anteriores: Vec<Pagina>,
    busca: String,
    /// O teclado está em um campo de texto, e os atalhos sem Ctrl não valem.
    digitando: Rc<Cell<bool>>,
    /// Muda quando a navegação e a página precisam ser refeitas.
    versao: u64,
    pronta: RefCell<Option<(u64, View)>>,
    /// Chegaram escolhas feitas em outra janela, e esta ainda não as mostra.
    de_fora: bool,
    /// Conta para gravar o volume e o equalizador, que mudam muitas vezes por segundo.
    a_guardar: Option<ComponentTimer>,

    fila: Fila<Arc<Faixa>>,
    motor: Option<Motor>,
    /// As saídas de som conectadas.
    saidas: Vec<Saida>,
    /// O número do pedido atual no motor.
    vez: u64,
    /// O arquivo já abriu, e a posição dele vale.
    aberto: bool,
    estado: Estado,
    velocidade: f64,
    /// Quartos de volta do vídeo atual.
    giro: u8,
    editando: Option<Edicao>,
    salvando: Option<Salvando>,
    /// O painel da imagem está aberto.
    ajustando: bool,
    imagem: Imagem,
    preencher: bool,
    /// A última faixa do equalizador que o usuário moveu, e quando.
    movida: Option<(usize, Instant)>,
    /// Arquivos seguidos que falharam, para uma fila toda ruim não girar para sempre.
    falhas: usize,
    relogio: Option<ComponentTimer>,

    tela: bool,
    /// Muda a cada vez que o painel de vídeo é criado.
    montagem: u64,
    painel: ElementRef<SwapChainPanel>,
    cheia: bool,
    /// Só o que toca, em uma janela pequena por cima das outras.
    pequena: bool,
    falas: String,
    controles: bool,
    parado: Option<ComponentTimer>,
    ponteiro: Rc<Cell<(f64, f64)>>,

    pergunta: Option<Pergunta>,
    procura: Option<Procura>,
    aviso: Option<(InfoBarSeverity, String)>,
    sumico: Option<ComponentTimer>,
    atualizacao: atualizacao::Estado,
}

impl Component for Janela {
    type Input = ();
    type Message = Message;

    fn create(_: &(), context: &ComponentContext<Self>) -> Self {
        let dados = Dados::ler();
        let semente = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        let mut fila = Fila::nova(semente);
        fila.por_aleatoria(dados.aleatoria);
        fila.repetir = dados.repetir;
        let c = std::sync::Mutex::new(context.completion());
        let motor = Motor::novo(move |n, a| _ = nucleo::trancar(&c).clone().complete(Message::Motor(n, a)));
        let aviso = motor.as_ref().err().map(|e| {
            let t = format!("Não foi possível iniciar a reprodução: {}", e.message());
            (InfoBarSeverity::Error, t)
        });
        let mut j = Self {
            janela: 0,
            dados: Rc::new(dados),
            esquema: ColorScheme::Dark,
            repintando: None,
            contrario: WindowTheme::System,
            tamanho: TAMANHO,
            biblioteca: Arc::default(),
            leitura: Arc::default(),
            lidas: Vec::new(),
            lendo: false,
            pagina: Pagina::Inicio,
            anteriores: Vec::new(),
            busca: String::new(),
            digitando: Rc::default(),
            versao: 0,
            pronta: RefCell::default(),
            de_fora: false,
            a_guardar: None,
            fila,
            motor: motor.ok(),
            saidas: Vec::new(),
            vez: 0,
            aberto: false,
            estado: Estado::default(),
            velocidade: 1.0,
            giro: 0,
            editando: None,
            salvando: None,
            ajustando: false,
            imagem: Imagem::default(),
            preencher: false,
            movida: None,
            falhas: 0,
            relogio: None,
            tela: false,
            montagem: 0,
            painel: ElementRef::new(),
            cheia: false,
            pequena: false,
            falas: String::new(),
            controles: true,
            parado: None,
            ponteiro: Rc::default(),
            pergunta: None,
            procura: None,
            aviso,
            sumico: None,
            atualizacao: atualizacao::Estado::default(),
        };
        j.acertar_volume();
        j.acertar_saida();
        j.acertar_equalizador();
        capas::online(j.dados.capas_online);
        if let Err(e) = cor::pintar(j.dados.cor == Cor::Shark) {
            eprintln!("cor: {e}");
        }
        _ = context.run_window(|w| {
            sistema::por_icone(w.as_raw() as isize);
            Message::Pronta(w.as_raw() as isize)
        });
        j.ler(context);
        let pedidos: Vec<PathBuf> = std::env::args_os()
            .skip(1)
            .filter_map(|a| std::path::absolute(a).ok())
            .collect();
        j.abrir_caminhos(pedidos, Para::Tocar, context);
        j
    }

    fn update(&mut self, m: Message, context: &ComponentContext<Self>) {
        // O relógio, o mouse e o volume não refazem as listas.
        if !matches!(
            m,
            Message::Nada
                | Message::Tique
                | Message::Mexeu
                | Message::Esconder
                | Message::Progresso(_)
                | Message::Posicao(_)
                | Message::Medida(..)
                | Message::Guardar
                | Message::Motor(_, Aviso::Legenda(_))
                | Message::Acao(Acao::Volume(_) | Acao::Ganho(..) | Acao::Imagem(_))
        ) {
            self.versao += 1;
        }
        match m {
            Message::Nada => {}
            Message::Atualizacao(e) => self.atualizacao = e,
            Message::Pronta(j) => self.janela = j,
            Message::Tamanho(l, a) => self.tamanho = (l, a),
            Message::Esquema(e) => self.esquema = e,
            Message::Repintou => self.repintando = None,
            Message::Acao(a) => self.agir(a, context),
            Message::Digitou(t) => {
                if t != self.busca {
                    self.busca = t;
                    if self.busca.trim().is_empty() {
                        if self.pagina == Pagina::Busca {
                            self.voltar();
                        }
                    } else {
                        self.ir(Pagina::Busca);
                    }
                }
            }
            Message::Biblioteca(n, b, fim) => {
                if n == self.leitura.load(Relaxed) {
                    self.biblioteca = b;
                    self.lendo &= !fim;
                }
            }
            Message::Escolhidos(v, para @ (Para::Tocar | Para::Fila)) => self.abrir_caminhos(v, para, context),
            Message::Escolhidos(v, Para::Legenda) => {
                if let Some(l) = v.into_iter().next() {
                    self.reabrir_com(l, context);
                }
            }
            Message::Escolhidos(v, Para::Biblioteca(t)) => {
                if let Some(p) = v.into_iter().next() {
                    self.somar_pasta(t, p, context);
                }
            }
            Message::Soltou(d) => {
                if let DroppedData::StorageItems(v) = d {
                    self.abrir_caminhos(v.iter().map(|i| PathBuf::from(&i.path)).collect(), Para::Tocar, context);
                }
            }
            Message::Abrir(v, Para::Fila) if !v.is_empty() => self.agir(Acao::Enfileirar(Arc::new(v)), context),
            Message::Abrir(v, _) => {
                if v.is_empty() {
                    self.avisar(
                        InfoBarSeverity::Warning,
                        "Não há músicas nem vídeos no que foi aberto.",
                        context,
                    );
                } else {
                    self.fila.trocar(v, Some(0));
                    self.carregar(context);
                    self.abrir_tela(true);
                }
            }
            Message::Motor(n, a) => {
                // Teclas de mídia e saídas de som valem sempre; o resto, só se for do arquivo atual.
                match a {
                    Aviso::Proxima => self.agir(Acao::Proxima, context),
                    Aviso::Anterior => self.agir(Acao::Anterior, context),
                    Aviso::Saidas(v) => self.saidas = v,
                    a if n == self.vez => self.do_motor(a, context),
                    _ => {}
                }
            }
            Message::Tique => {
                self.relogio = None;
                self.acertar_estado(context);
            }
            Message::Posicao(v) => {
                // O controle também avisa quando é o app que o move, com um valor que ele acabou de mostrar.
                if self.aberto && (v - self.estado.posicao).abs() > 0.8 {
                    self.pular_para(v);
                }
            }
            Message::Medida(px, escala) => {
                if let Some(m) = &self.motor {
                    m.redimensionar(px, escala);
                }
            }
            Message::Mexeu => {
                self.controles = true;
                self.parado = self.cheia.then(|| context.set_timeout(PARADO, Message::Esconder));
            }
            Message::Esconder => {
                self.parado = None;
                let painel = self.editando.is_some() || self.ajustando;
                self.controles = !self.cheia || !self.estado.tocando || painel;
            }
            Message::SumirAviso => (self.aviso, self.sumico) = (None, None),
            Message::Guardar => {
                self.a_guardar = None;
                self.mudar_dados(|_| {}, context);
            }
            Message::Campo(t) => {
                if let Some(Pergunta::NovaLista(nome, _) | Pergunta::Endereco(nome)) = &mut self.pergunta {
                    *nome = t;
                }
            }
            Message::Aparelho(a) => {
                // A caixa pode ter sido fechada antes de a busca acabar.
                if let Some(Pergunta::Transmitir(v, fim)) = &mut self.pergunta {
                    match a {
                        Some(a) if !v.contains(&a) => v.push(a),
                        Some(_) => {}
                        None => *fim = true,
                    }
                }
            }
            Message::Progresso(p) => {
                if let Some(s) = &mut self.salvando {
                    s.0 = p;
                }
            }
            Message::Salvou(r) => self.salvou(r, context),
            Message::Dialogo(r) => {
                self.digitando.set(false);
                let p = self.pergunta.take();
                self.procura = None;
                if r == ContentDialogResult::Primary {
                    self.responder(p, context);
                }
            }
        }
        if std::mem::take(&mut self.de_fora) {
            self.versao += 1;
            capas::online(self.dados.capas_online);
            if self.raizes() != self.lidas {
                self.ler(context);
            }
        }
    }

    fn view(&self, _: &(), context: &mut ViewContext<Self>) -> View {
        let e = context.sender();
        let nome = self.fila.atual().map(|f| f.titulo.as_str());
        context.window_title(nome.map_or("SharkMediaPlayer".into(), |n| format!("{n} – SharkMediaPlayer")));
        context.window_visuals(
            WindowVisuals::new()
                .client_size(TAMANHO.0, TAMANHO.1)
                .constraints(WindowConstraints {
                    min_width: Some(MINIMO.0),
                    min_height: Some(MINIMO.1),
                    max_width: None,
                    max_height: None,
                })
                .backdrop(SystemBackdrop::Mica)
                .theme(match self.dados.tema {
                    _ if self.repintando.is_some() => self.contrario,
                    Tema::Sistema => WindowTheme::System,
                    Tema::Claro => WindowTheme::Light,
                    Tema::Escuro => WindowTheme::Dark,
                }),
        );
        context.on_window_size(context.callback(|t: WindowSize| Message::Tamanho(t.width, t.height)));
        context.on_color_scheme(context.callback(Message::Esquema));

        let mut camadas = Vec::new();
        if !self.cheia && !self.pequena {
            camadas.push(keyed("titulo", self.barra_de_titulo(&e)));
        }
        camadas.push(keyed(
            "corpo",
            Border::new()
                .grid_row(1)
                .opacity(if self.tela { 0.0 } else { 1.0 })
                .is_hit_test_visible(!self.tela)
                .content(self.navegacao(&e)),
        ));
        if self.tela {
            let t = self.tela_do_que_toca(context);
            camadas.push(keyed(
                "tela",
                if self.cheia || self.pequena {
                    t.grid_row(0).grid_row_span(3)
                } else {
                    t.grid_row(1)
                },
            ));
        }
        if self.pequena {
            camadas.push(keyed("pequenos", self.controles_pequenos(&e).grid_row(2)));
        } else if self.fila.atual().is_some() && (!self.cheia || self.controles) {
            let mut v = Vec::new();
            if let Some(x) = &self.editando {
                v.push(keyed("edicao", self.painel_da_edicao(x, &e)));
            } else if self.ajustando {
                v.push(keyed("imagem", self.painel_da_imagem(&e)));
            }
            v.push(keyed("barra", self.barra_de_controles(&e)));
            camadas.push(keyed("controles", StackPanel::new().grid_row(2).keyed_children(v)));
        }
        if let Some((peso, texto)) = &self.aviso {
            camadas.push(keyed(
                "aviso",
                InfoBar::new()
                    .grid_row(1)
                    .vertical_alignment(VerticalAlignment::Bottom)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .margin(24.0)
                    .is_open(true)
                    .severity(*peso)
                    .message(texto)
                    .on_closed(ao(&e, Acao::FecharAviso)),
            ));
        }
        let (envio, digitando) = (e.clone(), Rc::clone(&self.digitando));
        let (tela, cheia, perguntando) = (self.tela, self.cheia, self.pergunta.is_some());
        Border::new()
            .background(Color::transparent())
            .drop_policy(
                DragDropPolicy::new()
                    .storage_items(DragDropAction::new(DragDropOperation::Copy).caption("Tocar no SharkMediaPlayer")),
            )
            .on_drop(e.callback(Message::Soltou))
            .on_preview_key_down(RoutedCallback::new(move |i: KeyEventInfo| {
                if perguntando || digitando.get() {
                    return false;
                }
                let ctrl = i.modifiers.contains(InputModifiers::CONTROL);
                let shift = i.modifiers.contains(InputModifiers::SHIFT);
                tocador::tecla(i.key, ctrl, shift, tela, cheia).is_some_and(|a| envio.send(Message::Acao(a)))
            }))
            .content(
                Grid::new()
                    .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                    .keyed_children(camadas),
            )
            .content_dialog(self.dialogo(&e))
    }
}

impl Janela {
    fn agir(&mut self, a: Acao, context: &ComponentContext<Self>) {
        match a {
            Acao::Ir(p) => self.ir(p),
            Acao::Voltar => {
                if self.pequena {
                    self.por_pequena(false);
                } else if self.cheia {
                    self.por_cheia(false);
                } else if self.tela {
                    self.abrir_tela(false);
                } else {
                    self.voltar();
                }
            }
            Acao::EscolherArquivos => self.escolher(Escolha::Midia, Para::Tocar, context),
            Acao::EscolherPasta(t) => self.escolher(Escolha::Pasta, Para::Biblioteca(t), context),
            Acao::AbrirPasta => self.escolher(Escolha::Pasta, Para::Tocar, context),
            Acao::SomarNaFila => self.escolher(Escolha::Midia, Para::Fila, context),
            Acao::EscolherLegenda => self.escolher(Escolha::Legenda, Para::Legenda, context),
            Acao::Atualizar => self.ler(context),
            Acao::AtualizarSozinho(sim) => {
                if sim != self.dados.atualizar {
                    self.mudar_dados(|d| d.atualizar = sim, context);
                }
            }
            Acao::AtualizarApp => {
                let c = context.completion();
                self.atualizacao = self
                    .atualizacao
                    .agir(move |e| _ = c.clone().complete(Message::Atualizacao(e)));
            }
            Acao::Lembrar(sim) => {
                if sim != self.dados.lembrar {
                    self.mudar_dados(|d| d.por_lembrar(sim), context);
                }
            }
            Acao::TirarPasta(t, p) => {
                self.por_em_dia();
                let v = self.pastas(t).into_iter().filter(|x| *x != p).collect();
                self.por_pastas(t, v, context);
            }
            Acao::Cor(c) => {
                if c != self.dados.cor {
                    self.mudar_dados(|d| d.cor = c, context);
                    self.pintar(context);
                }
            }
            Acao::Saida(s) => {
                self.mudar_dados(|d| d.saida = s, context);
                self.acertar_saida();
            }
            Acao::TamanhoDaLegenda(t) => self.mudar_dados(|d| d.legenda = t, context),
            Acao::CorDaLegenda(c) => self.mudar_dados(|d| d.cor_da_legenda = c, context),
            Acao::MostrarNaPasta(p) => sistema::mostrar_na_pasta(&p),
            Acao::CapasOnline(sim) => {
                if sim != self.dados.capas_online {
                    self.mudar_dados(|d| d.capas_online = sim, context);
                    capas::online(sim);
                }
            }
            Acao::PedirEndereco => self.pergunta = Some(Pergunta::Endereco(String::new())),
            Acao::Propriedades => {
                if let Some(f) = self.fila.atual() {
                    self.pergunta = Some(Pergunta::Propriedades(Arc::clone(f)));
                }
            }
            Acao::Equalizador => self.pergunta = Some(Pergunta::Equalizador),
            Acao::LigarEqualizador(sim) => {
                if sim != self.dados.equalizador {
                    self.mudar_dados(|d| d.equalizador = sim, context);
                    self.acertar_equalizador();
                }
            }
            Acao::Ganho(i, v) => self.mover_ganho(i, v, context),
            Acao::Ganhos(g) => {
                self.movida = Some((usize::MAX, Instant::now()));
                self.mudar_dados(|d| d.ganhos = g, context);
                self.acertar_equalizador();
            }
            Acao::Juntas(sim) => self.mudar_dados(|d| d.juntas = sim, context),
            Acao::Transmitir => {
                let Some(f) = self.fila.atual().filter(|_| self.aberto) else {
                    return;
                };
                let c = std::sync::Mutex::new(context.completion());
                let ao = move |a| _ = nucleo::trancar(&c).clone().complete(Message::Aparelho(a));
                self.procura = Some(Procura::nova(f.tipo == Tipo::Video, ao));
                self.pergunta = Some(Pergunta::Transmitir(Vec::new(), false));
            }
            Acao::TransmitirPara(id) => {
                (self.pergunta, self.procura) = (None, None);
                self.digitando.set(false);
                if let Some(m) = &self.motor {
                    m.transmitir(id);
                }
            }
            Acao::PararDeTransmitir => {
                (self.pergunta, self.procura) = (None, None);
                if let Some(m) = &self.motor {
                    m.parar_de_transmitir();
                }
                self.acertar_estado(context);
            }
            Acao::Girar => {
                self.giro = (self.giro + 1) % 4;
                if let Some(m) = &self.motor {
                    m.girar(self.giro);
                }
            }
            Acao::Editar(Editar::Foto) => self.salvar_foto(context),
            Acao::Editar(a) => self.editar(a, context),
            Acao::AjustarImagem => {
                let video = self.fila.atual().is_some_and(|f| f.tipo == Tipo::Video);
                self.ajustando = !self.ajustando && video;
                if self.ajustando {
                    self.editando = None;
                    self.acertar_volume();
                    self.abrir_tela(true);
                }
            }
            Acao::Imagem(i) => {
                self.imagem = i;
                if let Some(m) = &self.motor {
                    m.ajustar_imagem(i);
                }
            }
            Acao::Preencher => {
                self.preencher = !self.preencher;
                if let Some(m) = &self.motor {
                    m.preencher(self.preencher);
                }
            }
            Acao::Tema(t) => self.mudar_dados(|d| d.tema = t, context),
            Acao::FecharAviso => (self.aviso, self.sumico) = (None, None),
            Acao::Tocar(v, i) => {
                self.fila.trocar(v.to_vec(), i);
                let video = self.fila.atual().is_some_and(|f| f.tipo == Tipo::Video);
                self.carregar(context);
                if video {
                    self.abrir_tela(true);
                }
            }
            Acao::Sortear(v) => {
                self.fila.por_aleatoria(true);
                self.mudar_dados(|d| d.aleatoria = true, context);
                self.fila.trocar(v.to_vec(), None);
                self.carregar(context);
            }
            Acao::EmSeguida(v) | Acao::Enfileirar(v) if self.fila.atual().is_none() => {
                self.fila.trocar(v.to_vec(), None);
                self.carregar(context);
            }
            Acao::EmSeguida(v) => self.fila.em_seguida(v.to_vec()),
            Acao::Enfileirar(v) => self.fila.somar(v.to_vec()),
            Acao::IrPara(i) => {
                self.guardar_posicao(context);
                self.fila.ir_para(i);
                self.carregar(context);
            }
            Acao::Tirar(i) => {
                if self.fila.tirar(i) {
                    self.carregar(context);
                }
            }
            Acao::Mover(de, para) => self.fila.mover(de, para),
            Acao::Limpar => {
                self.guardar_posicao(context);
                self.fila.limpar();
                self.carregar(context);
            }
            Acao::NovaLista(v) => self.pergunta = Some(Pergunta::NovaLista(String::new(), v)),
            Acao::PorNaLista(nome, v) => {
                self.mudar_dados(
                    |d| {
                        if let Some(l) = d.listas.iter_mut().find(|l| l.nome == nome) {
                            l.itens.extend(v);
                        }
                    },
                    context,
                );
            }
            Acao::TirarDaLista(nome, i) => {
                let lista = self.dados.listas.iter().find(|l| l.nome == nome);
                let Some(p) = lista.and_then(|l| l.itens.get(i)).cloned() else {
                    return;
                };
                self.mudar_dados(
                    |d| {
                        // Outra janela pode ter mudado a lista, e o item pode estar em outro lugar.
                        let l = d.listas.iter_mut().find(|l| l.nome == nome);
                        if let Some(l) = l
                            && let Some(i) = [i]
                                .into_iter()
                                .chain(0..l.itens.len())
                                .find(|&i| l.itens.get(i) == Some(&p))
                        {
                            l.itens.remove(i);
                        }
                    },
                    context,
                );
            }
            Acao::ApagarLista(nome) => self.pergunta = Some(Pergunta::ApagarLista(nome)),
            Acao::Alternar => {
                let Some(m) = self.motor.as_ref().filter(|_| self.fila.atual().is_some()) else {
                    return;
                };
                if !self.aberto {
                    // A fila acabou ou o arquivo falhou: começa de novo.
                    self.carregar(context);
                } else if self.estado.tocando {
                    m.pausar();
                } else {
                    m.tocar();
                }
            }
            Acao::Proxima => {
                self.guardar_posicao(context);
                if self.fila.proxima(false) {
                    self.carregar(context);
                }
            }
            Acao::Anterior => {
                // Depois dos primeiros segundos, o botão volta ao começo.
                if self.estado.posicao > 4.0 || !self.fila.anterior() {
                    self.pular_para(0.0);
                } else {
                    self.carregar(context);
                }
            }
            Acao::Pular(s) => {
                let alvo = (self.estado.posicao + s).clamp(0.0, self.estado.total.max(0.0));
                self.pular_para(alvo);
            }
            Acao::Aleatoria => {
                let sim = !self.fila.aleatoria();
                self.fila.por_aleatoria(sim);
                self.mudar_dados(|d| d.aleatoria = sim, context);
            }
            Acao::Repetir => {
                let r = self.fila.repetir.seguinte();
                self.fila.repetir = r;
                self.mudar_dados(|d| d.repetir = r, context);
            }
            Acao::Mudo => {
                self.mudar_dados(|d| d.mudo = !d.mudo, context);
                self.acertar_volume();
            }
            Acao::Volume(v) => {
                let v = v.clamp(0.0, 1.0);
                // O controle avisa também quando é o app que muda o valor.
                if (v - self.dados.volume).abs() > 0.004 {
                    self.deslizar(|d| (d.volume, d.mudo) = (v, false), context);
                    self.acertar_volume();
                }
            }
            Acao::Velocidade(v) => {
                self.velocidade = v;
                if let Some(m) = &self.motor {
                    m.velocidade(v);
                }
            }
            Acao::Audio(i) => {
                if let Some(m) = &self.motor {
                    m.escolher_audio(i);
                }
            }
            Acao::Legenda(i) => {
                if let Some(m) = &self.motor {
                    m.escolher_legenda(i);
                }
            }
            Acao::Pequena => {
                if self.fila.atual().is_some() {
                    let sim = !self.pequena;
                    self.abrir_tela(true);
                    self.por_cheia(false);
                    self.por_pequena(sim);
                }
            }
            Acao::Tela(sim) => self.abrir_tela(sim),
            Acao::Cheia => {
                if self.fila.atual().is_some() {
                    self.por_pequena(false);
                    self.abrir_tela(true);
                    self.por_cheia(!self.cheia);
                    self.update(Message::Mexeu, context);
                }
            }
        }
    }

    fn responder(&mut self, p: Option<Pergunta>, context: &ComponentContext<Self>) {
        match p {
            Some(Pergunta::NovaLista(nome, itens)) => {
                self.por_em_dia();
                let nome = self.dados.nome_livre(&nome);
                let nova = Lista {
                    nome: nome.clone(),
                    itens,
                };
                self.mudar_dados(|d| d.listas.push(nova), context);
                self.ir(Pagina::Lista(nome));
            }
            Some(Pergunta::ApagarLista(nome)) => {
                self.mudar_dados(|d| d.listas.retain(|l| l.nome != nome), context);
                self.anteriores.retain(|p| *p != Pagina::Lista(nome.clone()));
                self.pagina = Pagina::Listas;
            }
            Some(Pergunta::Endereco(t)) => match Faixa::da_internet(&t) {
                Some(f) => self.update(Message::Abrir(vec![Arc::new(f)], Para::Tocar), context),
                None => self.avisar(
                    InfoBarSeverity::Warning,
                    "O endereço precisa começar com https:// ou http://.",
                    context,
                ),
            },
            Some(Pergunta::Propriedades(f)) => sistema::mostrar_na_pasta(&f.caminho),
            Some(Pergunta::Equalizador | Pergunta::Transmitir(..)) | None => {}
        }
    }

    fn ir(&mut self, p: Pagina) {
        if self.tela {
            self.abrir_tela(false);
        }
        if p != self.pagina {
            let antes = std::mem::replace(&mut self.pagina, p);
            if antes != Pagina::Busca {
                self.anteriores.push(antes);
            }
        }
        if self.pagina != Pagina::Busca {
            self.busca.clear();
        }
    }

    fn voltar(&mut self) {
        if let Some(p) = self.anteriores.pop() {
            self.pagina = p;
            self.busca.clear();
        }
    }

    fn avisar(&mut self, s: InfoBarSeverity, t: impl Into<String>, context: &ComponentContext<Self>) {
        self.aviso = Some((s, t.into()));
        self.sumico = Some(context.set_timeout(AVISO, Message::SumirAviso));
    }

    fn mudar_dados(&mut self, f: impl FnOnce(&mut Dados), context: &ComponentContext<Self>) {
        match Rc::make_mut(&mut self.dados).mudar(f) {
            Ok(veio) => self.de_fora |= veio,
            Err(e) => {
                let t = format!("Não foi possível guardar as suas escolhas: {e}");
                self.avisar(InfoBarSeverity::Warning, t, context);
            }
        }
    }

    /// Como `mudar_dados`, para o que muda muitas vezes por segundo: só o último valor é gravado.
    fn deslizar(&mut self, f: impl FnOnce(&mut Dados), context: &ComponentContext<Self>) {
        f(Rc::make_mut(&mut self.dados));
        self.a_guardar = Some(context.set_timeout(ASSENTAR, Message::Guardar));
    }

    /// Antes de mudar uma lista inteira, traz o que outra janela tiver posto nela.
    fn por_em_dia(&mut self) {
        self.de_fora |= Rc::make_mut(&mut self.dados).por_em_dia().unwrap_or(false);
    }

    // Biblioteca.

    fn pastas(&self, t: Tipo) -> Vec<PathBuf> {
        let v = match t {
            Tipo::Musica => &self.dados.pastas_de_musica,
            Tipo::Video => &self.dados.pastas_de_video,
        };
        v.clone().unwrap_or_else(|| sistema::pasta_do_usuario(t == Tipo::Video))
    }

    /// Todas as pastas da biblioteca, cada uma com o que se procura nela.
    fn raizes(&self) -> Vec<(PathBuf, Option<Tipo>)> {
        let de = |t: Tipo| self.pastas(t).into_iter().map(move |p| (p, Some(t)));
        de(Tipo::Musica).chain(de(Tipo::Video)).collect()
    }

    fn por_pastas(&mut self, t: Tipo, v: Vec<PathBuf>, context: &ComponentContext<Self>) {
        self.mudar_dados(
            |d| match t {
                Tipo::Musica => d.pastas_de_musica = Some(v),
                Tipo::Video => d.pastas_de_video = Some(v),
            },
            context,
        );
        self.ler(context);
    }

    fn somar_pasta(&mut self, t: Tipo, p: PathBuf, context: &ComponentContext<Self>) {
        self.por_em_dia();
        let mut v = self.pastas(t);
        if !v.contains(&p) {
            v.push(p);
            self.por_pastas(t, v, context);
        }
    }

    /// Troca a cor de destaque dos controles, que só a buscam de novo quando o tema muda.
    fn pintar(&mut self, context: &ComponentContext<Self>) {
        if let Err(e) = cor::pintar(self.dados.cor == Cor::Shark) {
            eprintln!("cor: {e}");
        }
        self.contrario = match self.esquema {
            ColorScheme::Light => WindowTheme::Dark,
            _ => WindowTheme::Light,
        };
        self.repintando = Some(context.set_timeout(Duration::from_millis(1), Message::Repintou));
    }

    fn ler(&mut self, context: &ComponentContext<Self>) {
        let n = self.leitura.fetch_add(1, Relaxed) + 1;
        self.lendo = true;
        self.lidas = self.raizes();
        let (vez, antes, pastas) = (
            Arc::clone(&self.leitura),
            Arc::clone(&self.biblioteca),
            self.lidas.clone(),
        );
        let c = context.completion();
        std::thread::spawn(move || {
            let antes = if antes.faixas.is_empty() {
                let g = Arc::new(Biblioteca::guardada());
                _ = c.clone().complete(Message::Biblioteca(n, Arc::clone(&g), false));
                g
            } else {
                antes
            };
            if let Some(b) = Biblioteca::varrer(&pastas, &antes, &|| vez.load(Relaxed) == n) {
                let b = Arc::new(b);
                if *b != *antes {
                    _ = b.guardar();
                }
                _ = c.complete(Message::Biblioteca(n, b, true));
            }
        });
    }

    fn escolher(&self, o_que: Escolha, para: Para, context: &ComponentContext<Self>) {
        let (j, c) = (self.janela, context.completion());
        std::thread::spawn(move || _ = c.complete(Message::Escolhidos(sistema::escolher(j, o_que), para)));
    }

    /// Arquivos, pastas e listas; a leitura fica fora da thread da janela.
    fn abrir_caminhos(&self, v: Vec<PathBuf>, para: Para, context: &ComponentContext<Self>) {
        if v.is_empty() {
            return;
        }
        let c = context.completion();
        std::thread::spawn(move || {
            let mut faixas = Vec::new();
            for p in v {
                let lista = p
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"));
                if lista {
                    let itens = listas::ler(&p).unwrap_or_default();
                    faixas.extend(itens.iter().filter_map(|p| Faixa::ler(p)).map(Arc::new));
                } else if p.is_dir() {
                    let b = Biblioteca::varrer(&[(p, None)], &Biblioteca::default(), &|| true).unwrap_or_default();
                    let mut v = b.faixas;
                    v.sort_by(|a, b| a.caminho.cmp(&b.caminho));
                    faixas.extend(v);
                } else {
                    faixas.extend(Faixa::ler(&p).map(Arc::new));
                }
            }
            _ = c.complete(Message::Abrir(faixas, para));
        });
    }

    // Reprodução.

    /// Abre o item atual da fila.
    fn carregar(&mut self, context: &ComponentContext<Self>) {
        self.carregar_com(None, context);
    }

    /// Abre o mesmo vídeo, no mesmo ponto, com a legenda escolhida.
    fn reabrir_com(&mut self, legenda: PathBuf, context: &ComponentContext<Self>) {
        let de = self.estado.posicao;
        self.carregar_com(Some((legenda, de)), context);
    }

    fn carregar_com(&mut self, legenda: Option<(PathBuf, f64)>, context: &ComponentContext<Self>) {
        self.falas.clear();
        self.aberto = false;
        self.estado = Estado::default();
        self.relogio = None;
        let Some(m) = &self.motor else { return };
        let Some(f) = self.fila.atual().cloned() else {
            m.fechar();
            sistema::manter_acesa(false, false);
            self.por_cheia(false);
            self.por_pequena(false);
            self.tela = false;
            return;
        };
        let video = f.tipo == Tipo::Video;
        if legenda.is_none() {
            self.giro = 0;
            m.girar(0);
            // A edição é do arquivo que estava aberto.
            self.editando = None;
            self.ajustando &= video;
            m.volume(self.dados.volume, self.dados.mudo);
        }
        self.vez = m.abrir(Pedido {
            caminho: f.caminho.clone(),
            titulo: f.titulo.clone(),
            detalhe: f.artista.clone(),
            video,
            legenda: legenda.as_ref().map(|l| l.0.clone()),
            inicio: if let Some((_, de)) = legenda {
                de
            } else if video {
                self.dados.de_onde(&f.caminho).unwrap_or(0.0)
            } else {
                0.0
            },
        });
        self.mudar_dados(|d| d.abriu(&f.caminho), context);
    }

    fn do_motor(&mut self, a: Aviso, context: &ComponentContext<Self>) {
        match a {
            Aviso::Abriu => {
                self.aberto = true;
                self.falhas = 0;
                if let Some(m) = &self.motor {
                    m.velocidade(self.velocidade);
                    if !m.legendas().0.is_empty() {
                        m.escolher_legenda(Some(0));
                    }
                }
                self.acertar_estado(context);
            }
            Aviso::Legenda(t) => self.falas = t,
            Aviso::Mudou => {
                if self.aberto {
                    self.acertar_estado(context);
                }
            }
            // Editando, o fim não passa ao próximo da fila.
            Aviso::Acabou if self.editando.is_some() => {
                if let Some(m) = &self.motor {
                    m.pausar();
                }
                self.pular_para(0.0);
                self.acertar_estado(context);
            }
            Aviso::Acabou => {
                if let Some(f) = self.fila.atual().filter(|f| f.tipo == Tipo::Video).cloned() {
                    self.mudar_dados(|d| d.parou(&f.caminho, 0.0, 0.0), context);
                }
                if self.fila.proxima(true) {
                    self.carregar(context);
                } else {
                    self.aberto = false;
                    self.estado.tocando = false;
                    self.estado.posicao = 0.0;
                    self.relogio = None;
                    sistema::manter_acesa(false, false);
                    self.controles = true;
                }
            }
            Aviso::Falhou(t) => {
                let nome = self.fila.atual().map_or(String::new(), |f| f.titulo.clone());
                self.avisar(
                    InfoBarSeverity::Error,
                    format!("Não foi possível tocar “{nome}”. {t}"),
                    context,
                );
                self.aberto = false;
                self.estado = Estado::default();
                self.falhas += 1;
                if self.falhas < self.fila.itens().len() && self.fila.proxima(false) {
                    self.carregar(context);
                }
            }
            Aviso::Transmitiu(nome) => {
                self.avisar(InfoBarSeverity::Success, format!("Tocando em {nome}"), context);
                self.acertar_estado(context);
            }
            Aviso::NaoTransmitiu(t) => self.avisar(InfoBarSeverity::Error, t, context),
            Aviso::Proxima | Aviso::Anterior | Aviso::Saidas(_) => {}
        }
    }

    fn acertar_estado(&mut self, context: &ComponentContext<Self>) {
        let Some(m) = &self.motor else { return };
        if !self.aberto {
            return;
        }
        let antes = self.estado.tocando;
        self.estado = m.estado();
        let longe = m.transmitindo();
        sistema::manter_acesa(self.estado.tocando && self.estado.video.0 > 0 && !longe, longe);
        if antes && !self.estado.tocando {
            self.controles = true;
            self.guardar_posicao(context);
        }
        self.seguir_edicao();
        self.relogio = self.estado.tocando.then(|| context.set_timeout(RITMO, Message::Tique));
    }

    fn guardar_posicao(&mut self, context: &ComponentContext<Self>) {
        let (e, aberto) = (self.estado, self.aberto);
        if let Some(f) = self.fila.atual().filter(|f| aberto && f.tipo == Tipo::Video).cloned() {
            self.mudar_dados(|d| d.parou(&f.caminho, e.posicao, e.total), context);
        }
    }

    fn pular_para(&mut self, s: f64) {
        if let Some(m) = self.motor.as_ref().filter(|_| self.aberto) {
            m.ir_para(s);
            self.estado.posicao = s;
        }
    }

    fn acertar_volume(&self) {
        if let Some(m) = &self.motor {
            m.volume(self.dados.volume, self.dados.mudo || self.calado());
        }
    }

    fn acertar_saida(&self) {
        if let Some(m) = &self.motor {
            m.saida(self.dados.saida.as_ref().map(|s| s.id.clone()));
        }
    }

    fn acertar_equalizador(&self) {
        equalizador::ajustar(if self.dados.equalizador {
            self.dados.ganhos
        } else {
            Ganhos::default()
        });
    }

    fn mover_ganho(&mut self, i: usize, v: f64, context: &ComponentContext<Self>) {
        // Ao mover uma faixa, o app move as vizinhas, e elas avisam como se fosse o usuário, às vezes com atraso.
        const ECO: Duration = Duration::from_millis(400);
        let eco = self.movida.is_some_and(|(j, t)| j != i && t.elapsed() < ECO);
        if eco || (v - self.dados.ganhos[i]).abs() < 0.05 {
            return;
        }
        self.movida = Some((i, Instant::now()));
        let g = equalizador::mover(self.dados.ganhos, i, v, self.dados.juntas);
        self.deslizar(|d| d.ganhos = g, context);
        self.acertar_equalizador();
    }

    fn abrir_tela(&mut self, sim: bool) {
        if sim && !self.tela {
            self.montagem += 1;
        }
        if !sim {
            self.por_cheia(false);
            self.por_pequena(false);
        }
        self.tela = sim;
    }

    fn por_pequena(&mut self, sim: bool) {
        if sim != self.pequena {
            self.pequena = sim;
            sistema::janelinha(self.janela, sim);
        }
    }

    fn por_cheia(&mut self, sim: bool) {
        if sim != self.cheia {
            self.cheia = sim;
            self.controles = true;
            self.parado = None;
            sistema::tela_cheia(self.janela, sim);
        }
    }

    // Moldura.

    fn barra_de_titulo(&self, e: &Enviar) -> TitleBar {
        let (entra, sai) = (Rc::clone(&self.digitando), Rc::clone(&self.digitando));
        TitleBar::new()
            .is_back_button_visible(true)
            .is_back_button_enabled(self.tela || !self.anteriores.is_empty())
            .on_back_requested(ao(e, Acao::Voltar))
            .left_header(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(10.0)
                    .margin(Thickness::new(8.0, 0.0, 8.0, 0.0))
                    .children((marca(20.0), texto("SharkMediaPlayer", LEGENDA))),
            )
            .content(
                Border::new()
                    .on_got_focus(Callback::new(move |_| entra.set(true)))
                    .on_lost_focus(Callback::new(move |_| sai.set(false)))
                    .content(
                        TextBox::new()
                            .width((self.tamanho.0 - 560.0).clamp(180.0, 460.0))
                            .placeholder_text("Buscar na biblioteca")
                            .automation_name("Buscar")
                            .text(&self.busca)
                            .on_text_changed(e.callback(|t: Rc<str>| Message::Digitou(t.to_string()))),
                    ),
            )
    }

    /// Navegação à esquerda e a página, refeitas só quando algo delas muda: tocando, a barra anda várias vezes por
    /// segundo.
    fn navegacao(&self, e: &Enviar) -> View {
        let mut pronta = self.pronta.borrow_mut();
        if let Some((v, tela)) = &*pronta
            && *v == self.versao
        {
            return tela.clone();
        }
        let tela = self.nova_navegacao(e);
        *pronta = Some((self.versao, tela.clone()));
        tela
    }

    fn nova_navegacao(&self, e: &Enviar) -> View {
        const ITENS: [(&str, &str, &str, Pagina); 7] = [
            ("inicio", glifo::INICIO, "Início", Pagina::Inicio),
            ("musicas", glifo::MUSICA, "Músicas", Pagina::Musicas),
            ("albuns", glifo::ALBUM, "Álbuns", Pagina::Albuns),
            ("artistas", glifo::ARTISTA, "Artistas", Pagina::Artistas),
            ("videos", glifo::VIDEO, "Vídeos", Pagina::Videos),
            ("listas", glifo::LISTA, "Listas", Pagina::Listas),
            ("fila", glifo::FILA, "Fila", Pagina::Fila),
        ];
        let atual = match &self.pagina {
            Pagina::Album(..) => Pagina::Albuns,
            Pagina::Artista(_) => Pagina::Artistas,
            Pagina::Lista(_) => Pagina::Listas,
            p => p.clone(),
        };
        let itens = ITENS.iter().map(|(tag, g, nome, p)| {
            keyed(
                *tag,
                NavigationViewItem::new()
                    .tag(tag)
                    .icon(Icon::font(*g))
                    .is_selected(*p == atual)
                    .content(*nome),
            )
        });
        let agora = atual.clone();
        NavigationView::new()
            .pane_display_mode(if self.tamanho.0 < 960.0 {
                NavigationViewPaneDisplayMode::LeftCompact
            } else {
                NavigationViewPaneDisplayMode::Left
            })
            .open_pane_length(216.0)
            .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
            .is_settings_visible(false)
            .keyed_menu_items(itens)
            .keyed_footer_menu_items([keyed(
                "ajustes",
                NavigationViewItem::new()
                    .tag("ajustes")
                    .icon(Icon::font("\u{E713}"))
                    .is_selected(atual == Pagina::Ajustes)
                    .content("Ajustes"),
            )])
            .on_selected_tag_changed(e.callback(move |t: Option<Rc<str>>| {
                let p = match t.as_deref() {
                    Some("ajustes") => Pagina::Ajustes,
                    Some(t) => match ITENS.iter().find(|i| i.0 == t) {
                        Some(i) => i.3.clone(),
                        None => return Message::Nada,
                    },
                    None => return Message::Nada,
                };
                // Também avisa quando é o app que troca de página.
                if p == agora {
                    Message::Nada
                } else {
                    Message::Acao(Acao::Ir(p))
                }
            }))
            .content(self.pagina_atual(e))
            .into()
    }
}
