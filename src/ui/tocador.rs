//! A barra de reprodução e a tela do que está tocando.

use super::edicao::Editar;
use super::paginas::capa;
use super::tema::*;
use super::{Acao, Enviar, Janela, Message, Pagina, ao};
use crate::sistema;
use nucleo::biblioteca::{Tipo, endereco};
use nucleo::dados::CorDaLegenda;
use nucleo::fila::Repetir;
use std::rc::Rc;
use windows_reactor::*;

/// O valor, o nome e a tecla, com Ctrl e Shift.
const VELOCIDADES: [(f64, &str, VirtualKey); 5] = [
    (0.25, "0,25×  (Ctrl+Shift+G)", VirtualKey::G),
    (0.5, "0,5×  (Ctrl+Shift+H)", VirtualKey::H),
    (1.0, "1×  (Ctrl+Shift+J)", VirtualKey::J),
    (1.5, "1,5×  (Ctrl+Shift+K)", VirtualKey::K),
    (2.0, "2×  (Ctrl+Shift+L)", VirtualKey::L),
];
/// Segundos dos atalhos e do menu.
const RECUO: f64 = 10.0;
const AVANCO: f64 = 30.0;

pub fn tecla(k: VirtualKey, ctrl: bool, shift: bool, tela: bool, cheia: bool) -> Option<Acao> {
    if ctrl && shift {
        return Some(match k {
            VirtualKey::E => Acao::Equalizador,
            VirtualKey::R => Acao::Girar,
            VirtualKey::Z => Acao::Preencher,
            VirtualKey::V => Acao::AjustarImagem,
            k => Acao::Velocidade(VELOCIDADES.iter().find(|v| v.2 == k)?.0),
        });
    }
    Some(match k {
        VirtualKey::P if ctrl => Acao::Alternar,
        VirtualKey::O if ctrl => Acao::EscolherArquivos,
        VirtualKey::U if ctrl => Acao::PedirEndereco,
        VirtualKey::H if ctrl => Acao::Aleatoria,
        VirtualKey::T if ctrl => Acao::Repetir,
        VirtualKey::F if ctrl => Acao::Proxima,
        VirtualKey::B if ctrl => Acao::Anterior,
        VirtualKey::RIGHT if ctrl => Acao::Pular(AVANCO),
        VirtualKey::LEFT if ctrl => Acao::Pular(-RECUO),
        VirtualKey::I if ctrl => Acao::Propriedades,
        // Ctrl+Shift+E, o do Windows, costuma ser do painel da placa de vídeo AMD.
        VirtualKey::E if ctrl => Acao::Equalizador,
        VirtualKey::D if ctrl => Acao::Editar(Editar::Abrir),
        VirtualKey::S if ctrl => Acao::Editar(Editar::Foto),
        VirtualKey::K if ctrl => Acao::Transmitir,
        VirtualKey::N if ctrl => Acao::Pequena,
        VirtualKey(0x7A) => Acao::Cheia, // F11
        // Nas páginas, estas teclas são dos botões e das listas.
        VirtualKey::SPACE if tela => Acao::Alternar,
        VirtualKey::RIGHT if tela => Acao::Pular(AVANCO),
        VirtualKey::LEFT if tela => Acao::Pular(-RECUO),
        VirtualKey::F if tela => Acao::Cheia,
        VirtualKey::M if tela => Acao::Mudo,
        VirtualKey::ESCAPE if tela || cheia => Acao::Voltar,
        _ => return None,
    })
}

pub fn relogio(s: f64) -> String {
    let s = s.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

impl Janela {
    pub(super) fn tela_do_que_toca(&self, context: &mut ViewContext<Self>) -> Border {
        let e = context.sender();
        if let Some(m) = &self.motor {
            let (corrente, painel, envio) = (m.tela().corrente(), self.painel.clone(), e.clone());
            context.use_effect_guard("video", self.montagem, move || {
                _ = painel.request_set_swap_chain(corrente, |_| {});
                painel.observe_surface_metrics(move |m| {
                    if let SwapChainPanelEvent::Metrics {
                        width,
                        height,
                        scale_x,
                        scale_y,
                        ..
                    } = m
                    {
                        let px = |d: f64, e: f32| (d * f64::from(e)).round() as u32;
                        _ = envio.send(Message::Medida(
                            (px(width, scale_x), px(height, scale_y)),
                            (scale_x, scale_y),
                        ));
                    }
                })
            });
        }
        let mut camadas = vec![keyed("painel", SwapChainPanel::new().element_ref(&self.painel))];
        if let Some(f) = self.fila.atual().filter(|f| f.tipo == Tipo::Musica) {
            let lado = if self.pequena {
                96.0
            } else {
                (self.tamanho.1 - 420.0).clamp(160.0, 420.0)
            };
            let meio = |t: TextBlock| {
                t.foreground(Color::rgb(0xff, 0xff, 0xff))
                    .horizontal_alignment(HorizontalAlignment::Center)
            };
            let detalhe = [f.artista.as_str(), f.album.as_str()]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            camadas.push(keyed(
                "musica",
                Border::new().background(Color::rgb(0x0a, 0x24, 0x33)).content(
                    StackPanel::new()
                        .spacing(12.0)
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((
                            Border::new()
                                .margin(Thickness::new(0.0, 0.0, 0.0, 12.0))
                                .content(capa(f, lado)),
                            meio(linha(&f.titulo, TITULO)).font_weight(FontWeight::SEMI_BOLD),
                            meio(linha(detalhe, CORPO)).opacity(0.8),
                        )),
                ),
            ));
        }
        if !self.falas.is_empty() {
            let letra = self.dados.legenda
                * if self.pequena {
                    CORPO
                } else {
                    (self.tamanho.1 / 26.0).clamp(20.0, 44.0)
                };
            let cor = match self.dados.cor_da_legenda {
                CorDaLegenda::Branca => Color::rgb(0xff, 0xff, 0xff),
                CorDaLegenda::Amarela => Color::rgb(0xff, 0xe0, 0x66),
                CorDaLegenda::Azul => Color::rgb(0x7f, 0xdc, 0xf0),
            };
            // Nestes dois casos, os botões ficam por cima do vídeo.
            let folga = match (self.pequena, self.cheia && self.controles) {
                (true, _) => 56.0,
                (_, true) => 130.0,
                _ => 24.0,
            };
            camadas.push(keyed(
                "legenda",
                Border::new()
                    .vertical_alignment(VerticalAlignment::Bottom)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .margin(Thickness::new(24.0, 0.0, 24.0, folga))
                    .padding(Thickness::new(12.0, 4.0, 12.0, 6.0))
                    .corner_radius(4.0)
                    .background(Color::argb(0xb0, 0, 0, 0))
                    .content(
                        texto(&self.falas, letra)
                            .foreground(cor)
                            .text_alignment(TextAlignment::Center)
                            .text_wrapping(TextWrapping::Wrap),
                    ),
            ));
        }
        let (janela, pequena) = (self.janela, self.pequena);
        camadas.push(keyed(
            "toque",
            Border::new()
                .background(Color::argb(1, 0, 0, 0))
                .on_pointer_pressed(move |p: PointerEventInfo| {
                    if pequena && p.is_left_button_pressed {
                        sistema::pegar(janela);
                    }
                })
                .on_double_tapped(ao(&e, Acao::Cheia)),
        ));
        let (ultimo, envio, cheia) = (Rc::clone(&self.ponteiro), e.clone(), self.cheia);
        Border::new()
            .background(PRETO)
            .on_pointer_moved(move |p: PointerEventInfo| {
                // Mudanças na tela também geram este aviso, com o ponteiro parado.
                let (x, y) = ultimo.replace((p.x, p.y));
                if cheia && (p.x - x).abs() + (p.y - y).abs() > 1.0 {
                    _ = envio.send(Message::Mexeu);
                }
            })
            .content(Grid::new().keyed_children(camadas))
    }

    pub(super) fn barra_de_controles(&self, e: &Enviar) -> Border {
        let s = &self.estado;
        let total = s.total.max(0.1);
        let posicao = Grid::new()
            .columns([GridLength::Pixel(64.0), GridLength::STAR, GridLength::Pixel(64.0)])
            .children((
                texto(relogio(s.posicao), LEGENDA).horizontal_alignment(HorizontalAlignment::Center),
                Slider::new()
                    .grid_column(1)
                    .minimum(0.0)
                    .maximum(total)
                    .step_frequency(0.1)
                    .value(s.posicao.clamp(0.0, total))
                    .is_enabled(self.aberto)
                    .automation_name("Posição")
                    .on_value_changed(e.callback(Message::Posicao)),
                texto(relogio(s.total), LEGENDA)
                    .grid_column(2)
                    .horizontal_alignment(HorizontalAlignment::Center),
            ));
        Border::new()
            .background(if self.cheia {
                Brush::from(ThemeBrush::SolidBackground)
            } else {
                Brush::from(ThemeBrush::CardBackground)
            })
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
            .padding(Thickness::new(12.0, 4.0, 12.0, 10.0))
            .content(
                Grid::new().rows([GridLength::Auto, GridLength::Auto]).children((
                    posicao,
                    Grid::new()
                        .grid_row(1)
                        .columns([GridLength::STAR, GridLength::Auto, GridLength::STAR])
                        .children((self.o_que_toca(e), self.botoes_do_meio(e), self.botoes_da_direita(e))),
                )),
            )
    }

    pub(super) fn controles_pequenos(&self, e: &Enviar) -> Border {
        let (g, nome) = if self.estado.tocando {
            (glifo::PAUSAR, "Pausar")
        } else {
            (glifo::TOCAR, "Tocar")
        };
        Border::new()
            .background(ThemeBrush::SolidBackground)
            .padding(4.0)
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .children((
                        botao_icone(glifo::ANTERIOR, "Anterior", ao(e, Acao::Anterior)),
                        botao_icone(g, nome, ao(e, Acao::Alternar)),
                        botao_icone(glifo::PROXIMA, "Próxima", ao(e, Acao::Proxima)),
                        botao_icone(glifo::GRANDE, "Voltar à janela normal", ao(e, Acao::Pequena)),
                    )),
            )
    }

    fn botao_da_legenda(&self, e: &Enviar) -> View {
        let (nomes, atual) = self.motor.as_ref().map(|m| m.legendas()).unwrap_or_default();
        let n = nomes.len();
        let marca = |sim: bool| if sim { "✓" } else { "\u{2003}" };
        let mut itens = vec![MenuItem::item(
            0usize,
            format!("{}\u{2002}Sem legenda", marca(atual.is_none())),
        )];
        itens.extend(
            nomes
                .iter()
                .enumerate()
                .map(|(i, nome)| MenuItem::item(i + 1, format!("{}\u{2002}{nome}", marca(atual == Some(i))))),
        );
        itens.push(MenuItem::separator("linha"));
        itens.push(MenuItem::item(n + 1, "Usar um arquivo de legenda…"));
        itens.push(MenuItem::item(n + 2, "Tamanho e cor das letras…"));
        let video = self.fila.atual().is_some_and(|f| f.tipo == Tipo::Video);
        botao_cru(glifo::LEGENDA, "Legendas").is_enabled(video).menu(Menu::new(
            itens,
            e.callback(move |k: Key| match (0..n + 3).find(|&i| Key::from(i) == k) {
                Some(0) => Message::Acao(Acao::Legenda(None)),
                Some(i) if i <= n => Message::Acao(Acao::Legenda(Some(i - 1))),
                Some(i) if i == n + 1 => Message::Acao(Acao::EscolherLegenda),
                Some(_) => Message::Acao(Acao::Ir(Pagina::Ajustes)),
                None => Message::Nada,
            }),
        ))
    }

    fn o_que_toca(&self, e: &Enviar) -> View {
        let Some(f) = self.fila.atual() else {
            return Border::new().into();
        };
        Button::new()
            .style(ButtonStyle::Subtle)
            .padding(6.0)
            .horizontal_alignment(HorizontalAlignment::Left)
            .automation_name(format!("Tocando {}", f.titulo))
            .on_click(ao(e, Acao::Tela(!self.tela)))
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(12.0)
                    .keyed_children([
                        keyed(f.caminho.to_string_lossy().into_owned(), capa(f, 48.0)),
                        keyed(
                            "textos",
                            StackPanel::new()
                                .max_width((self.tamanho.0 / 2.0 - 280.0).max(80.0))
                                .vertical_alignment(VerticalAlignment::Center)
                                .children((
                                    linha(&f.titulo, CORPO).font_weight(FontWeight::SEMI_BOLD),
                                    linha(&f.artista, LEGENDA).opacity(0.75),
                                )),
                        ),
                    ]),
            )
            .tooltip(if self.tela {
                "Voltar para a biblioteca"
            } else {
                "Ver o que está tocando"
            })
    }

    fn botoes_do_meio(&self, e: &Enviar) -> StackPanel {
        let cor = self.destaque().map_or(Brush::from(ThemeBrush::Accent), Brush::from);
        let ligado = |g: &str, nome: &str, sim: bool, a: Acao| {
            let i = icone(g, 16.0);
            Button::new()
                .style(ButtonStyle::Subtle)
                .width(40.0)
                .height(36.0)
                .padding(0.0)
                .automation_name(nome)
                .on_click(ao(e, a))
                .content(if sim { i.foreground(cor) } else { i })
                .tooltip(nome)
        };
        let (g, nome) = if self.estado.tocando {
            (glifo::PAUSAR, "Pausar")
        } else {
            (glifo::TOCAR, "Tocar")
        };
        let repetir = match self.fila.repetir {
            Repetir::Nada => (glifo::REPETIR, "Repetir: desligado"),
            Repetir::Tudo => (glifo::REPETIR, "Repetir: a fila toda"),
            Repetir::Uma => (glifo::REPETIR_UMA, "Repetir: só esta"),
        };
        let aleatoria = self.fila.aleatoria();
        StackPanel::new()
            .grid_column(1)
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .vertical_alignment(VerticalAlignment::Center)
            .children((
                ligado(
                    glifo::ALEATORIA,
                    if aleatoria {
                        "Ordem aleatória: ligada"
                    } else {
                        "Ordem aleatória: desligada"
                    },
                    aleatoria,
                    Acao::Aleatoria,
                ),
                botao_icone(glifo::ANTERIOR, "Anterior", ao(e, Acao::Anterior)),
                self.forte()
                    .width(48.0)
                    .height(48.0)
                    .padding(0.0)
                    .automation_name(nome)
                    .on_click(ao(e, Acao::Alternar))
                    .content(icone(g, 20.0))
                    .tooltip(nome),
                botao_icone(glifo::PROXIMA, "Próxima", ao(e, Acao::Proxima)),
                ligado(repetir.0, repetir.1, self.fila.repetir != Repetir::Nada, Acao::Repetir),
            ))
    }

    fn botao_de_mais(&self, e: &Enviar) -> View {
        // A chave de cada item é a posição da ação dele aqui.
        let mut acoes = Vec::new();
        let mut item = |nome: String, a: Acao| {
            acoes.push(a);
            MenuItem::item(acoes.len() - 1, nome)
        };
        let marcado = |sim: bool, nome: &str| format!("{}\u{2002}{nome}", if sim { "✓" } else { "\u{2003}" });
        let Some(f) = self.fila.atual() else {
            return botao_cru(glifo::MAIS, "Mais opções do que toca")
                .is_enabled(false)
                .into();
        };
        let mut itens = vec![
            item("Propriedades  (Ctrl+I)".into(), Acao::Propriedades),
            MenuItem::separator("linha"),
        ];
        if !endereco(&f.caminho) {
            itens.push(item(
                marcado(self.editando.is_some(), "Editar  (Ctrl+D)"),
                Acao::Editar(Editar::Abrir),
            ));
        }
        itens.extend([item("Equalizador  (Ctrl+E)".into(), Acao::Equalizador)]);
        let velocidades: Vec<_> = VELOCIDADES
            .iter()
            .map(|v| item(marcado(v.0 == self.velocidade, v.1), Acao::Velocidade(v.0)))
            .collect();
        itens.push(MenuItem::submenu("velocidade", "Velocidade", velocidades));
        let (audios, atual) = self.motor.as_ref().map(|m| m.audios()).unwrap_or_default();
        if audios.len() > 1 {
            let v: Vec<_> = audios
                .iter()
                .enumerate()
                .map(|(i, nome)| item(marcado(i == atual, nome), Acao::Audio(i)))
                .collect();
            itens.push(MenuItem::submenu("audio", "Faixa de som", v));
        }
        itens.push(item("Transmitir para um aparelho  (Ctrl+K)".into(), Acao::Transmitir));
        if f.tipo == Tipo::Video {
            let v = [
                item("Girar  (Ctrl+Shift+R)".into(), Acao::Girar),
                item(
                    marcado(self.preencher, "Preencher a tela  (Ctrl+Shift+Z)"),
                    Acao::Preencher,
                ),
                item(
                    marcado(self.ajustando, "Brilho, cor e nitidez  (Ctrl+Shift+V)"),
                    Acao::AjustarImagem,
                ),
                item("Salvar foto deste quadro…  (Ctrl+S)".into(), Acao::Editar(Editar::Foto)),
            ];
            itens.push(MenuItem::submenu("video", "Ajustes do vídeo", v));
        }
        itens.push(item("Voltar 10 segundos  (Ctrl+Esquerda)".into(), Acao::Pular(-RECUO)));
        itens.push(item("Avançar 30 segundos  (Ctrl+Direita)".into(), Acao::Pular(AVANCO)));
        if !endereco(&f.caminho) {
            itens.push(MenuItem::separator("linha-2"));
            itens.push(item("Mostrar na pasta".into(), Acao::MostrarNaPasta(f.caminho.clone())));
        }
        botao_cru(glifo::MAIS, "Mais opções do que toca").menu(Menu::new(
            itens,
            e.callback(move |k: Key| {
                let i = (0..acoes.len()).find(|&i| Key::from(i) == k);
                i.map_or(Message::Nada, |i| Message::Acao(acoes[i].clone()))
            }),
        ))
    }

    fn botoes_da_direita(&self, e: &Enviar) -> StackPanel {
        let d = &self.dados;
        StackPanel::new()
            .grid_column(2)
            .orientation(Orientation::Horizontal)
            .spacing(4.0)
            .horizontal_alignment(HorizontalAlignment::Right)
            .vertical_alignment(VerticalAlignment::Center)
            .children((
                self.botao_da_legenda(e),
                botao_icone(
                    if d.mudo { glifo::MUDO } else { glifo::VOLUME },
                    if d.mudo { "Ligar o som" } else { "Tirar o som" },
                    ao(e, Acao::Mudo),
                ),
                Slider::new()
                    .width(110.0)
                    .minimum(0.0)
                    .maximum(100.0)
                    .value((d.volume * 100.0).round())
                    .automation_name("Volume")
                    .on_value_changed(e.callback(|v: f64| Message::Acao(Acao::Volume(v / 100.0)))),
                botao_icone(
                    if self.cheia { glifo::SAIR_DA_CHEIA } else { glifo::CHEIA },
                    if self.cheia { "Sair da tela cheia" } else { "Tela cheia" },
                    ao(e, Acao::Cheia),
                ),
                botao_icone(glifo::PEQUENA, "Janela pequena", ao(e, Acao::Pequena)),
                self.botao_de_mais(e),
            ))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Letra, Ctrl, Shift e na tela do que toca; o nome da ação aparece no `Debug`.
    #[test]
    fn atalhos() {
        let t = |k: VirtualKey, ctrl, shift, tela| {
            tecla(k, ctrl, shift, tela, false).map_or(String::new(), |a| format!("{a:?}"))
        };
        for (k, certo) in [
            (VirtualKey::E, "Equalizador"),
            (VirtualKey::I, "Propriedades"),
            (VirtualKey::K, "Transmitir"),
            (VirtualKey::D, "Editar(Abrir)"),
            (VirtualKey::S, "Editar(Foto)"),
            (VirtualKey::U, "PedirEndereco"),
            (VirtualKey::F, "Proxima"),
            (VirtualKey::B, "Anterior"),
            (VirtualKey::RIGHT, "Pular(30.0)"),
            (VirtualKey::LEFT, "Pular(-10.0)"),
        ] {
            assert_eq!(t(k, true, false, false), certo);
        }
        for (k, certo) in [
            (VirtualKey::G, "Velocidade(0.25)"),
            (VirtualKey::H, "Velocidade(0.5)"),
            (VirtualKey::J, "Velocidade(1.0)"),
            (VirtualKey::K, "Velocidade(1.5)"),
            (VirtualKey::L, "Velocidade(2.0)"),
            (VirtualKey::R, "Girar"),
            (VirtualKey::Z, "Preencher"),
            (VirtualKey::V, "AjustarImagem"),
            (VirtualKey::E, "Equalizador"),
            (VirtualKey::P, ""),
        ] {
            assert_eq!(t(k, true, true, false), certo);
        }
        // Sem Ctrl, a barra de espaço é dos botões das páginas.
        assert_eq!(t(VirtualKey::SPACE, false, false, false), "");
        assert_eq!(t(VirtualKey::SPACE, false, false, true), "Alternar");
    }
}
