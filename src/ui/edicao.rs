//! Os painéis em cima da barra de reprodução: editar e salvar uma cópia, e ajustar a imagem.

use super::tema::*;
use super::{Acao, Enviar, Janela, Message, ao};
use crate::sistema;
use nucleo::biblioteca::{Tipo, endereco};
use nucleo::edicao::{self, Copia, Mudanca, Parte, partes};
use nucleo::pintor::Imagem;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::channel;
use windows_reactor::*;

/// O que está sendo feito com o arquivo aberto.
#[derive(Default)]
pub struct Edicao {
    /// Começo e fim do trecho marcado, em segundos.
    marca: (f64, f64),
    mudancas: Vec<Mudanca>,
    sem_som: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Saida {
    Copia,
    Som,
}

#[derive(Clone, Debug)]
pub enum Editar {
    Abrir,
    /// `true` é o fim do trecho.
    Marcar(bool),
    Acertar(bool, f64),
    Mudar(fn(f64, f64) -> Mudanca),
    Desfazer,
    SemSom(bool),
    Salvar(Saida),
    Cancelar,
    Foto,
}

/// A cópia que está sendo gravada: quanto já foi, e como parar.
pub struct Salvando(pub f64, Arc<AtomicBool>);

/// Com décimos, que o relógio da barra não mostra.
fn decimos(s: f64) -> String {
    let d = (s.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02},{}", d / 600, d / 10 % 60, d % 10)
}

fn botao(nome: &str, a: Option<Editar>, e: &Enviar) -> Button {
    let b = Button::new().automation_name(nome).content(nome);
    match a {
        Some(a) => b.on_click(ao(e, Acao::Editar(a))),
        None => b.is_enabled(false),
    }
}

fn fileira(itens: Vec<(&'static str, View)>) -> StackPanel {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .keyed_children(itens.into_iter().map(|(chave, v)| keyed(chave, v)))
}

fn painel(titulo: &str, fechar: Acao, linhas: Vec<StackPanel>, e: &Enviar) -> Border {
    Border::new()
        .background(ThemeBrush::SolidBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
        .padding(Thickness::new(16.0, 8.0, 12.0, 10.0))
        .content(
            StackPanel::new().spacing(8.0).children((
                Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
                    texto(titulo, CORPO).font_weight(FontWeight::SEMI_BOLD),
                    Border::new().grid_column(1).content(botao_icone(
                        glifo::FECHAR,
                        &format!("Fechar: {titulo}"),
                        ao(e, fechar),
                    )),
                )),
                StackPanel::new()
                    .spacing(8.0)
                    .keyed_children(linhas.into_iter().enumerate().map(|(i, l)| keyed(i, l))),
            )),
        )
}

impl Janela {
    fn partes(&self) -> Vec<Parte> {
        let m = self.editando.as_ref().map_or(&[][..], |x| &x.mudancas);
        partes(self.estado.total, m)
    }

    /// Se a edição pede silêncio neste ponto.
    pub(super) fn calado(&self) -> bool {
        let onde = self.estado.posicao;
        self.editando
            .as_ref()
            .is_some_and(|x| x.sem_som || self.partes().iter().any(|p| p.mudo && (p.de..p.ate).contains(&onde)))
    }

    /// Enquanto toca, pula o que foi tirado, para a edição ser vista como vai ficar.
    pub(super) fn seguir_edicao(&mut self) {
        if self.editando.is_none() || !self.estado.tocando {
            return;
        }
        let onde = self.estado.posicao;
        let v = self.partes();
        if !v.iter().any(|p| (p.de - 0.05..p.ate).contains(&onde)) {
            match v.iter().find(|p| p.de > onde) {
                Some(p) => self.pular_para(p.de),
                None => {
                    if let Some(m) = &self.motor {
                        m.pausar();
                    }
                }
            }
        }
        self.acertar_volume();
    }

    pub(super) fn editar(&mut self, a: Editar, context: &ComponentContext<Self>) {
        let (onde, total) = (self.estado.posicao, self.estado.total);
        if let Editar::Abrir = a {
            let pode = self.aberto && self.fila.atual().is_some_and(|f| !endereco(&f.caminho));
            self.editando = (self.editando.is_none() && pode).then(|| Edicao {
                marca: (0.0, total),
                ..Default::default()
            });
            if self.editando.is_some() {
                self.ajustando = false;
                self.abrir_tela(true);
            }
            self.acertar_volume();
            return;
        }
        let Some(x) = &mut self.editando else { return };
        match a {
            Editar::Abrir => {}
            Editar::Marcar(fim) => {
                if fim {
                    x.marca.1 = onde;
                } else {
                    x.marca.0 = onde;
                }
                // Marcado ao contrário, o trecho vai até a ponta do arquivo.
                if x.marca.0 >= x.marca.1 {
                    x.marca = if fim { (0.0, onde) } else { (onde, total) };
                }
            }
            Editar::Acertar(fim, quanto) => {
                let v = if fim {
                    x.marca.1 = (x.marca.1 + quanto).clamp(x.marca.0, total);
                    x.marca.1
                } else {
                    x.marca.0 = (x.marca.0 + quanto).clamp(0.0, x.marca.1);
                    x.marca.0
                };
                if let Some(m) = &self.motor {
                    m.pausar();
                }
                self.pular_para(v);
            }
            Editar::Mudar(f) => {
                let m = f(x.marca.0, x.marca.1);
                x.mudancas.push(m);
                if self.partes().is_empty() {
                    if let Some(x) = &mut self.editando {
                        x.mudancas.pop();
                    }
                    self.avisar(InfoBarSeverity::Warning, "Isso tiraria tudo do arquivo.", context);
                }
                self.acertar_volume();
            }
            Editar::Desfazer => {
                x.mudancas.pop();
                self.acertar_volume();
            }
            Editar::SemSom(sim) => {
                x.sem_som = sim;
                self.acertar_volume();
            }
            Editar::Salvar(s) => self.salvar_copia(s, context),
            Editar::Cancelar => {
                if let Some(Salvando(_, parar)) = &self.salvando {
                    parar.store(true, Relaxed);
                }
            }
            Editar::Foto => {}
        }
    }

    fn salvar_copia(&mut self, s: Saida, context: &ComponentContext<Self>) {
        let (Some(x), Some(f), None) = (&self.editando, self.fila.atual(), &self.salvando) else {
            return;
        };
        let so_som = s == Saida::Som || f.tipo == Tipo::Musica;
        let mut c = Copia {
            origem: f.caminho.clone(),
            destino: PathBuf::new(),
            partes: self.partes(),
            giro: self.giro,
            sem_som: x.sem_som && !so_som,
            so_som,
        };
        let extensao = if so_som { "m4a" } else { "mp4" };
        let nome = f.caminho.file_stem().unwrap_or_default().to_string_lossy();
        let sugestao = f.caminho.with_file_name(format!("{nome} (editado).{extensao}"));
        let parar = Arc::new(AtomicBool::new(false));
        self.salvando = Some(Salvando(0.0, Arc::clone(&parar)));
        let (j, fim) = (self.janela, context.completion());
        let progresso = std::sync::Mutex::new(context.completion());
        std::thread::spawn(move || {
            let r = match sistema::salvar_como(j, &sugestao) {
                None => Ok(None),
                Some(d) => {
                    c.destino = d.clone();
                    // Uma thread nova: a do diálogo é do tipo que não pode esperar o Windows.
                    let (envia, recebe) = channel();
                    std::thread::spawn(move || {
                        let ao = move |p| _ = nucleo::trancar(&progresso).clone().complete(Message::Progresso(p));
                        _ = envia.send(edicao::salvar(&c, ao, &parar));
                    });
                    match recebe.recv() {
                        Ok(Ok(true)) => Ok(Some(d)),
                        Ok(Ok(false)) => Ok(None),
                        Ok(Err(e)) => Err(e.message()),
                        Err(_) => Err("A gravação parou.".into()),
                    }
                }
            };
            _ = fim.complete(Message::Salvou(r));
        });
    }

    /// Guarda o quadro que está na tela.
    pub(super) fn salvar_foto(&mut self, context: &ComponentContext<Self>) {
        let (Some(m), Some(f)) = (&self.motor, self.fila.atual().filter(|f| f.tipo == Tipo::Video)) else {
            return;
        };
        m.pausar();
        let (l, a, v) = match m.quadro() {
            Ok(q) => q,
            Err(e) => {
                let t = format!("Não foi possível copiar o quadro. {}", e.message());
                return self.avisar(InfoBarSeverity::Error, t, context);
            }
        };
        let s = self.estado.posicao as u64;
        let nome = format!("{} {}-{:02}.png", f.titulo, s / 60, s % 60);
        // O título pode ter sinais que o Windows não aceita em um nome.
        let nome: String = nome
            .chars()
            .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
            .collect();
        let sugestao = sistema::pasta_de_imagens().unwrap_or_default().join(nome);
        let (j, fim) = (self.janela, context.completion());
        std::thread::spawn(move || {
            let r = match sistema::salvar_como(j, &sugestao) {
                None => Ok(None),
                Some(d) => {
                    let gravar = {
                        let d = d.clone();
                        std::thread::spawn(move || edicao::salvar_foto(&d, (l, a), &v))
                    };
                    match gravar.join() {
                        Ok(Ok(())) => Ok(Some(d)),
                        Ok(Err(e)) => Err(e.message()),
                        Err(_) => Err("A gravação parou.".into()),
                    }
                }
            };
            _ = fim.complete(Message::Salvou(r));
        });
    }

    pub(super) fn salvou(&mut self, r: Result<Option<PathBuf>, String>, context: &ComponentContext<Self>) {
        self.salvando = None;
        match r {
            Ok(None) => {}
            Ok(Some(p)) => {
                self.avisar(InfoBarSeverity::Success, format!("Salvo em {}", p.display()), context);
                self.ler(context);
            }
            Err(t) => self.avisar(InfoBarSeverity::Error, format!("Não foi possível salvar. {t}"), context),
        }
    }

    pub(super) fn painel_da_edicao(&self, x: &Edicao, e: &Enviar) -> Border {
        let video = self.fila.atual().is_some_and(|f| f.tipo == Tipo::Video);
        let (de, ate) = x.marca;
        let marca = |fim: bool| {
            let nome = if fim { "o fim" } else { "o começo" };
            let passo = |g: &str, q: f64, t: &str| {
                botao_icone(
                    g,
                    &format!("Mover {nome} um décimo para {t}"),
                    ao(e, Acao::Editar(Editar::Acertar(fim, q))),
                )
            };
            StackPanel::new().orientation(Orientation::Horizontal).children((
                botao(&format!("Marcar {nome} aqui"), Some(Editar::Marcar(fim)), e),
                passo(glifo::ESQUERDA, -0.1, "trás"),
                passo(glifo::DIREITA, 0.1, "a frente"),
            ))
        };
        let trecho = format!("De {} a {}", decimos(de), decimos(ate));
        let tem = ate - de > 0.05;
        let mudar = |f: fn(f64, f64) -> Mudanca| tem.then_some(Editar::Mudar(f));
        let v = self.partes();
        let fica: f64 = v.iter().map(|p| p.ate - p.de).sum();
        let mut resumo = if x.mudancas.is_empty() {
            "Nada foi cortado ainda.".to_string()
        } else {
            format!("A cópia fica com {} de {}.", decimos(fica), decimos(self.estado.total))
        };
        let calado: f64 = v.iter().filter(|p| p.mudo).map(|p| p.ate - p.de).sum();
        if x.sem_som {
            resumo += " Sem som.";
        } else if calado > 0.0 {
            resumo += &format!(" Sem som em {}.", decimos(calado));
        }
        let mut linhas = vec![
            fileira(vec![
                ("de", marca(false).into()),
                ("ate", marca(true).into()),
                ("trecho", texto(trecho, CORPO).into()),
            ]),
            fileira(vec![
                (
                    "manter",
                    botao("Ficar só com o trecho", mudar(Mudanca::Manter), e).into(),
                ),
                ("tirar", botao("Tirar o trecho", mudar(Mudanca::Tirar), e).into()),
                ("calar", botao("Tirar o som do trecho", mudar(Mudanca::Calar), e).into()),
                (
                    "desfazer",
                    botao("Desfazer", (!x.mudancas.is_empty()).then_some(Editar::Desfazer), e).into(),
                ),
            ]),
        ];
        if let Some(Salvando(p, _)) = &self.salvando {
            linhas.push(fileira(vec![
                (
                    "barra",
                    ProgressBar::new()
                        .width(300.0)
                        .minimum(0.0)
                        .maximum(100.0)
                        .value(*p)
                        .vertical_alignment(VerticalAlignment::Center)
                        .automation_name("Andamento da cópia")
                        .into(),
                ),
                ("quanto", texto(format!("Salvando a cópia: {p:.0}%"), CORPO).into()),
                ("cancelar", botao("Cancelar", Some(Editar::Cancelar), e).into()),
            ]));
        } else {
            let mut ultima = Vec::new();
            if video {
                ultima.push((
                    "sem-som",
                    CheckBox::new()
                        .is_checked(x.sem_som)
                        .automation_name("Tirar todo o som")
                        .on_click(ao(e, Acao::Editar(Editar::SemSom(!x.sem_som))))
                        .content("Tirar todo o som")
                        .into(),
                ));
                ultima.push((
                    "girar",
                    Button::new().on_click(ao(e, Acao::Girar)).content("Girar").into(),
                ));
                ultima.push(("foto", botao("Salvar foto…", Some(Editar::Foto), e).into()));
                ultima.push((
                    "som",
                    botao("Salvar só o som…", Some(Editar::Salvar(Saida::Som)), e).into(),
                ));
            }
            ultima.push((
                "salvar",
                self.forte()
                    .automation_name("Salvar cópia…")
                    .on_click(ao(e, Acao::Editar(Editar::Salvar(Saida::Copia))))
                    .content("Salvar cópia…")
                    .into(),
            ));
            linhas.push(fileira(ultima));
        }
        linhas.push(fileira(vec![("resumo", texto(resumo, LEGENDA).opacity(0.75).into())]));
        painel("Editar", Acao::Editar(Editar::Abrir), linhas, e)
    }

    pub(super) fn painel_da_imagem(&self, e: &Enviar) -> Border {
        type Campo = fn(&mut Imagem) -> &mut f64;
        const CAMPOS: [(&str, f64, Campo); 4] = [
            ("Brilho", -1.0, |i| &mut i.brilho),
            ("Contraste", -1.0, |i| &mut i.contraste),
            ("Cor", -1.0, |i| &mut i.cor),
            ("Nitidez", 0.0, |i| &mut i.nitidez),
        ];
        let agora = self.imagem;
        let campos = CAMPOS.map(|(nome, minimo, campo)| {
            let valor = *campo(&mut agora.clone());
            let v = Slider::new()
                .width(150.0)
                .header(nome)
                .automation_name(nome)
                .minimum(minimo * 100.0)
                .maximum(100.0)
                .value((valor * 100.0).round())
                .on_value_changed(e.callback(move |v: f64| {
                    let mut i = agora;
                    *campo(&mut i) = v / 100.0;
                    // Também avisa quando é o app que muda o valor.
                    if (v / 100.0 - valor).abs() < 0.005 {
                        Message::Nada
                    } else {
                        Message::Acao(Acao::Imagem(i))
                    }
                }));
            (nome, v.into())
        });
        painel(
            "Imagem do vídeo",
            Acao::AjustarImagem,
            vec![
                fileira(campos.into()),
                fileira(vec![
                    (
                        "voltar",
                        Button::new()
                            .is_enabled(agora != Imagem::default())
                            .on_click(ao(e, Acao::Imagem(Imagem::default())))
                            .content("Voltar ao normal")
                            .into(),
                    ),
                    (
                        "nota",
                        texto(
                            "Vale para o que você vê e para as fotos; os arquivos e as cópias não mudam.",
                            LEGENDA,
                        )
                        .opacity(0.75)
                        .into(),
                    ),
                ]),
            ],
            e,
        )
    }
}
