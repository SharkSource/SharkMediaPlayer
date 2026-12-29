//! Fluent Design: medidas, letras, ícones e as cores dos recursos do WinUI 3, como no SharkTV.
//! A cor de destaque e o tema claro ou escuro vêm do Windows.

use windows_reactor::*;

pub const LEGENDA: f64 = 12.0;
pub const CORPO: f64 = 14.0;
pub const SUBTITULO: f64 = 20.0;
pub const TITULO: f64 = 28.0;
/// Distância do conteúdo até a borda da página.
pub const MARGEM: f64 = 36.0;
pub const CANTO: f64 = 8.0;

/// Os textos por cima do vídeo e a capa grande ficam sempre sobre preto.
pub const PRETO: Color = Color::rgb(0x00, 0x00, 0x00);

/// Glifos da Segoe Fluent Icons.
pub mod glifo {
    pub const INICIO: &str = "\u{E80F}";
    pub const MUSICA: &str = "\u{E8D6}";
    pub const ALBUM: &str = "\u{E93C}";
    pub const ARTISTA: &str = "\u{E77B}";
    pub const VIDEO: &str = "\u{E714}";
    pub const LISTA: &str = "\u{E142}";
    pub const FILA: &str = "\u{E8FD}";
    pub const TOCAR: &str = "\u{E768}";
    pub const PAUSAR: &str = "\u{E769}";
    pub const ANTERIOR: &str = "\u{E892}";
    pub const PROXIMA: &str = "\u{E893}";
    pub const ALEATORIA: &str = "\u{E8B1}";
    pub const REPETIR: &str = "\u{E8EE}";
    pub const REPETIR_UMA: &str = "\u{E8ED}";
    pub const VOLUME: &str = "\u{E767}";
    pub const MUDO: &str = "\u{E74F}";
    pub const CHEIA: &str = "\u{E740}";
    pub const SAIR_DA_CHEIA: &str = "\u{E73F}";
    pub const MAIS: &str = "\u{E712}";
    pub const SOMAR: &str = "\u{E710}";
    pub const FECHAR: &str = "\u{E711}";
    pub const APAGAR: &str = "\u{E74D}";
    pub const ABRIR: &str = "\u{E8E5}";
    pub const PASTA: &str = "\u{E8B7}";
    pub const LEGENDA: &str = "\u{E7F0}";
    pub const PEQUENA: &str = "\u{EE49}";
    pub const GRANDE: &str = "\u{E8A7}";
    pub const ATUALIZAR: &str = "\u{E72C}";
    pub const ENDERECO: &str = "\u{E774}";
    pub const ESQUERDA: &str = "\u{E76B}";
    pub const DIREITA: &str = "\u{E76C}";
    pub const BUSCA: &str = "\u{E721}";
    pub const TEMA: &str = "\u{E771}";
    pub const COR: &str = "\u{E790}";
    pub const TAMANHO_DA_LETRA: &str = "\u{E8E9}";
    pub const COR_DA_LETRA: &str = "\u{E8D3}";
    pub const HISTORICO: &str = "\u{E81C}";
    pub const VERSAO: &str = "\u{E895}";
}

pub fn texto(t: impl AsRef<str>, tamanho: f64) -> TextBlock {
    TextBlock::new()
        .text(t)
        .font_family(if tamanho >= SUBTITULO {
            "Segoe UI Variable Display"
        } else if tamanho <= LEGENDA {
            "Segoe UI Variable Small"
        } else {
            "Segoe UI Variable Text"
        })
        .font_size(tamanho)
        .vertical_alignment(VerticalAlignment::Center)
}

/// Uma linha, com reticências quando não cabe.
pub fn linha(t: impl AsRef<str>, tamanho: f64) -> TextBlock {
    texto(t, tamanho)
        .text_trimming(TextTrimming::CharacterEllipsis)
        .max_lines(1)
}

pub fn titulo(t: impl AsRef<str>) -> TextBlock {
    linha(t, TITULO)
        .font_weight(FontWeight::SEMI_BOLD)
        .automation_heading_level(AutomationHeadingLevel::Level1)
}

pub fn icone(g: &str, tamanho: f64) -> FontIcon {
    FontIcon::new().glyph(g).font_size(tamanho)
}

/// O ícone do app.
pub fn marca(tamanho: f64) -> Image {
    Image::new()
        .source_data(EncodedImage::from_static(include_bytes!(
            "../../assets/sharkmediaplayer-mini.png"
        )))
        .width(tamanho)
        .height(tamanho)
}

/// Título de um grupo de ajustes.
pub fn secao(t: &str) -> TextBlock {
    texto(t, CORPO)
        .font_weight(FontWeight::SEMI_BOLD)
        .margin(Thickness::new(0.0, 24.0, 0.0, 4.0))
}

/// Texto de várias linhas, mais discreto.
pub fn explicacao(t: impl AsRef<str>) -> TextBlock {
    texto(t, LEGENDA).opacity(0.75).text_wrapping(TextWrapping::Wrap)
}

/// Botão discreto só com ícone; `nome` aparece na dica e nos leitores de tela.
pub fn botao_icone(g: &str, nome: &str, ao: Callback<()>) -> View {
    botao_cru(g, nome).on_click(ao).tooltip(nome)
}

/// O mesmo botão, para quem ainda vai pôr um menu ou desligá-lo.
pub fn botao_cru(g: &str, nome: &str) -> Button {
    Button::new()
        .style(ButtonStyle::Subtle)
        .width(40.0)
        .height(36.0)
        .padding(0.0)
        .automation_name(nome)
        .content(icone(g, 16.0))
}

pub fn rotulado(g: &str, nome: impl AsRef<str>) -> StackPanel {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .children((
            icone(g, 16.0),
            TextBlock::new()
                .text(nome)
                .vertical_alignment(VerticalAlignment::Center),
        ))
}

pub fn cartao() -> Border {
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .corner_radius(CANTO)
}

/// Página que rola na vertical.
pub fn rolagem(c: impl Into<View>) -> ScrollView {
    ScrollView::new()
        .horizontal_scroll_bar_visibility(ScrollingScrollBarVisibility::Hidden)
        .content(c)
}

/// O botão principal de um lugar, na cor de destaque.
pub fn forte() -> Button {
    Button::new().style(ButtonStyle::Accent)
}

/// Mensagem no meio da página, quando não há o que mostrar.
pub fn vazio(g: &str, nome: &str, detalhe: &str, acao: Option<View>) -> View {
    let mut v = vec![
        keyed("icone", icone(g, 48.0).opacity(0.6)),
        keyed(
            "nome",
            texto(nome, SUBTITULO)
                .font_weight(FontWeight::SEMI_BOLD)
                .horizontal_alignment(HorizontalAlignment::Center),
        ),
        keyed(
            "detalhe",
            texto(detalhe, CORPO)
                .opacity(0.75)
                .max_width(480.0)
                .text_wrapping(TextWrapping::Wrap)
                .text_alignment(TextAlignment::Center)
                .horizontal_alignment(HorizontalAlignment::Center),
        ),
    ];
    if let Some(a) = acao {
        v.push(keyed(
            "acao",
            Border::new()
                .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
                .horizontal_alignment(HorizontalAlignment::Center)
                .content(a),
        ));
    }
    StackPanel::new()
        .spacing(12.0)
        .margin(24.0)
        .horizontal_alignment(HorizontalAlignment::Center)
        .vertical_alignment(VerticalAlignment::Center)
        .keyed_children(v)
        .into()
}
