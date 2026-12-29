//! As caixas de diálogo: listas, endereço da internet, propriedades e equalizador.

use super::paginas::escolha;
use super::tema::*;
use super::tocador::relogio;
use super::{Acao, Enviar, Janela, Message, Pergunta, ao};
use nucleo::biblioteca::{Faixa, Tipo, endereco};
use nucleo::equalizador::{FAIXAS, Ganhos, LIMITE};
use std::rc::Rc;
use windows_reactor::*;

/// `None` é o que o usuário fez à mão.
const PREDEFINICOES: [(&str, Option<Ganhos>); 7] = [
    ("Personalizado", None),
    ("Plano", Some([0.0; 9])),
    ("Graves fortes", Some([7.0, 5.5, 3.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])),
    ("Agudos claros", Some([0.0, 0.0, 0.0, 0.0, 0.0, 1.5, 3.5, 5.0, 6.0])),
    ("Voz", Some([-4.0, -2.0, 0.0, 2.0, 4.0, 4.0, 2.5, 0.0, -2.0])),
    ("Festa", Some([6.0, 4.0, 1.0, -1.5, -2.0, 0.0, 2.0, 4.0, 5.0])),
    ("Volume baixo", Some([5.0, 3.5, 1.5, 0.0, -1.0, 0.0, 1.0, 3.0, 4.0])),
];

impl Janela {
    pub(super) fn dialogo(&self, e: &Enviar) -> ContentDialog {
        let base = ContentDialog::new()
            .close_button_text("Cancelar")
            .default_button(ContentDialogButton::Primary)
            .is_open(self.pergunta.is_some())
            .on_closed(e.callback(Message::Dialogo));
        let campo = |nome: &str, t: &str| {
            TextBox::new()
                .width(400.0)
                .automation_name(nome)
                .placeholder_text(nome)
                .text(t)
                .on_text_changed(e.callback(|t: Rc<str>| Message::Campo(t.to_string())))
        };
        match &self.pergunta {
            None => base,
            Some(Pergunta::NovaLista(nome, _)) => base
                .title("Nova lista")
                .primary_button_text("Criar")
                .content(campo("Nome da lista", nome)),
            Some(Pergunta::ApagarLista(nome)) => base
                .title(format!("Apagar a lista “{nome}”?"))
                .primary_button_text("Apagar")
                .content("As músicas e os vídeos continuam no computador."),
            Some(Pergunta::Endereco(t)) => base
                .title("Abrir endereço")
                .primary_button_text("Abrir")
                .content(campo("Endereço do vídeo ou da música", t)),
            Some(Pergunta::Propriedades(f)) => {
                let base = base.title("Propriedades").close_button_text("Fechar");
                let base = if endereco(&f.caminho) {
                    base
                } else {
                    base.primary_button_text("Mostrar na pasta")
                };
                base.default_button(ContentDialogButton::Close)
                    .content(self.propriedades(f))
            }
            Some(Pergunta::Transmitir(v, fim)) => base
                .title("Transmitir para um aparelho")
                .close_button_text("Fechar")
                .default_button(ContentDialogButton::Close)
                .content(self.aparelhos(v, *fim, e)),
            Some(Pergunta::Equalizador) => base
                .title("Equalizador")
                .close_button_text("Fechar")
                .default_button(ContentDialogButton::Close)
                .content(self.equalizador(e)),
        }
    }

    fn aparelhos(&self, achados: &[(String, String)], fim: bool, e: &Enviar) -> StackPanel {
        let mut v = Vec::new();
        if self.motor.as_ref().is_some_and(|m| m.transmitindo()) {
            v.push(keyed(
                "parar",
                Button::new()
                    .on_click(ao(e, Acao::PararDeTransmitir))
                    .content("Parar de transmitir e tocar aqui"),
            ));
        }
        let recado = match (achados.is_empty(), fim) {
            (false, _) => {
                "Escolha onde tocar. O volume fica no controle do aparelho, e a transmissão termina quando a fila passa ao próximo item."
            }
            (true, false) => "Procurando aparelhos na sua rede…",
            (true, true) => {
                "Nenhum aparelho encontrado. A TV ou a caixa de som precisa estar ligada, na mesma rede deste computador."
            }
        };
        v.push(keyed("recado", texto(recado, CORPO).text_wrapping(TextWrapping::Wrap)));
        for (nome, id) in achados {
            v.push(keyed(
                id.clone(),
                Button::new()
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .on_click(ao(e, Acao::TransmitirPara(id.clone())))
                    .automation_name(nome)
                    .content(linha(nome, CORPO)),
            ));
        }
        StackPanel::new().spacing(12.0).width(400.0).keyed_children(v)
    }

    fn propriedades(&self, f: &Faixa) -> StackPanel {
        let tocando = self.fila.atual().is_some_and(|a| a.caminho == f.caminho);
        let (l, a) = self.estado.video;
        let segundos = if tocando && self.estado.total > 0.0 {
            self.estado.total
        } else {
            f.segundos
        };
        let tamanho = f.marca.1 as f64 / (1024.0 * 1024.0);
        let formato = f
            .caminho
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_uppercase();
        let da_internet = endereco(&f.caminho);
        let se = |sim: bool, t: String| if sim { t } else { String::new() };
        let numero = |n: u32| se(n > 0, n.to_string());
        let itens = [
            ("Título", f.titulo.clone()),
            (if da_internet { "Servidor" } else { "Artista" }, f.artista.clone()),
            ("Álbum", f.album.clone()),
            ("Artista do álbum", se(f.dono != f.artista, f.dono.clone())),
            ("Faixa", numero(f.numero)),
            ("Disco", numero(f.disco)),
            ("Gênero", f.genero.clone()),
            ("Ano", f.ano.map(|a| a.to_string()).unwrap_or_default()),
            ("Duração", se(segundos > 0.0, relogio(segundos))),
            (
                "Imagem",
                se(tocando && f.tipo == Tipo::Video && l > 0, format!("{l} × {a} pontos")),
            ),
            ("Formato", se(!da_internet, formato)),
            (
                "Tamanho",
                se(!da_internet, format!("{tamanho:.1} MB").replace('.', ",")),
            ),
            (
                if da_internet { "Endereço" } else { "Arquivo" },
                f.caminho.display().to_string(),
            ),
        ];
        StackPanel::new()
            .spacing(8.0)
            .width(440.0)
            .keyed_children(itens.into_iter().filter(|i| !i.1.is_empty()).map(|(nome, valor)| {
                keyed(
                    nome,
                    Grid::new()
                        .columns([GridLength::Pixel(130.0), GridLength::STAR])
                        .children((
                            texto(nome, CORPO)
                                .opacity(0.7)
                                .vertical_alignment(VerticalAlignment::Top),
                            texto(valor, CORPO)
                                .grid_column(1)
                                .text_wrapping(TextWrapping::Wrap)
                                .is_text_selection_enabled(true),
                        )),
                )
            }))
    }

    fn equalizador(&self, e: &Enviar) -> StackPanel {
        let d = &self.dados;
        let ligado = d.equalizador;
        let qual = PREDEFINICOES.iter().find(|p| p.1 == Some(d.ganhos)).and_then(|p| p.1);
        let faixas = FAIXAS.iter().zip(d.ganhos).enumerate().map(|(i, (hz, g))| {
            let nome = if *hz < 1000.0 {
                format!("{hz} Hz")
            } else {
                format!("{} kHz", hz / 1000.0)
            };
            keyed(
                i,
                StackPanel::new().width(48.0).spacing(6.0).children((
                    texto(if g.abs() < 0.5 { "0".into() } else { format!("{g:+.0}") }, LEGENDA)
                        .opacity(0.75)
                        .horizontal_alignment(HorizontalAlignment::Center),
                    Slider::new()
                        .orientation(Orientation::Vertical)
                        .height(150.0)
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .minimum(-LIMITE)
                        .maximum(LIMITE)
                        .step_frequency(0.5)
                        .value(g)
                        .is_enabled(ligado)
                        .automation_name(format!("{nome}, em decibéis"))
                        .on_value_changed(e.callback(move |v: f64| Message::Acao(Acao::Ganho(i, v)))),
                    texto(nome, LEGENDA).horizontal_alignment(HorizontalAlignment::Center),
                )),
            )
        });
        StackPanel::new().spacing(16.0).width(440.0).children((
            ToggleSwitch::new()
                .is_on(ligado)
                .automation_name("Usar o equalizador")
                .on_content("Ligado")
                .off_content("Desligado")
                .on_toggled(e.callback(|sim: bool| Message::Acao(Acao::LigarEqualizador(sim)))),
            escolha("Predefinição", &PREDEFINICOES, qual, e, |g| match g {
                Some(g) => Acao::Ganhos(g),
                None => Acao::Equalizador,
            })
            .header("Predefinição")
            .is_enabled(ligado),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .keyed_children(faixas),
            CheckBox::new()
                .is_checked(d.juntas)
                .is_enabled(ligado)
                .automation_name("Mover junto as faixas vizinhas")
                .on_click(ao(e, Acao::Juntas(!d.juntas)))
                .content("Mover junto as faixas vizinhas"),
        ))
    }
}
