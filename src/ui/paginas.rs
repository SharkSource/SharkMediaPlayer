//! As páginas da biblioteca, das listas, da fila e dos ajustes. Só as linhas à vista existem.

use super::tema::*;
use super::tocador::relogio;
use super::{Acao, Enviar, Faixas, Janela, Message, Pagina, ao};
use crate::capas::{self, Bytes};
use nucleo::biblioteca::{Faixa, Tipo};
use nucleo::dados::{Cor, CorDaLegenda, Tema};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use windows_reactor::*;

/// A capa de uma música ou a miniatura de um vídeo, lida quando aparece.
pub struct Capa(Option<Bytes>);

#[derive(Clone, PartialEq)]
pub struct DaCapa(PathBuf, Tipo, f64);

impl Component for Capa {
    type Input = DaCapa;
    type Message = Option<Bytes>;

    fn create(d: &DaCapa, context: &ComponentContext<Self>) -> Self {
        Self(capas::pronta(&d.0).unwrap_or_else(|| {
            let c = context.completion();
            capas::pedir(d.0.clone(), move |b| _ = c.clone().complete(b));
            None
        }))
    }

    fn update(&mut self, b: Self::Message, _: &ComponentContext<Self>) {
        self.0 = b;
    }

    fn view(&self, d: &DaCapa, context: &mut ViewContext<Self>) -> View {
        let g = if d.1 == Tipo::Video {
            glifo::VIDEO
        } else {
            glifo::MUSICA
        };
        let dentro: View = match &self.0 {
            Some(b) => Image::new()
                .source_data(EncodedImage::new(Arc::clone(b)))
                .stretch(Stretch::UniformToFill)
                .on_failed(context.message(None))
                .into(),
            None => icone(g, (d.2 * 0.36).min(72.0)).opacity(0.6).into(),
        };
        Border::new()
            .width(if d.1 == Tipo::Video { d.2 * 16.0 / 9.0 } else { d.2 })
            .height(d.2)
            .corner_radius(if d.2 > 64.0 { CANTO } else { 4.0 })
            .background(ThemeBrush::CardBackground)
            .content(dentro)
            .into()
    }
}

pub fn capa(f: &Faixa, lado: f64) -> View {
    View::component::<Capa>(DaCapa(f.caminho.clone(), f.tipo, lado))
}

fn contar(n: usize, um: &str, varios: &str) -> String {
    if n == 1 {
        format!("1 {um}")
    } else {
        format!("{n} {varios}")
    }
}

fn duracao(v: &[Arc<Faixa>]) -> String {
    match (v.iter().map(|f| f.segundos).sum::<f64>() / 60.0).round() as u64 {
        0 => String::new(),
        m if m < 60 => format!(" · {m} min"),
        m => format!(" · {} h {} min", m / 60, m % 60),
    }
}

/// De onde vem uma lista de faixas, para o menu de cada linha.
#[derive(Clone, PartialEq)]
enum Origem {
    Biblioteca,
    Lista(String),
    Fila(Option<usize>),
}

/// Tudo de que uma linha precisa para ser criada quando aparece.
#[derive(Clone)]
struct Linhas {
    faixas: Faixas,
    origem: Origem,
    listas: Rc<Vec<String>>,
    tocando: Option<PathBuf>,
    envio: Enviar,
    cor: Brush,
}

impl Linhas {
    fn linha(&self, i: usize) -> View {
        let (f, e) = (&self.faixas[i], &self.envio);
        let marcada = match self.origem {
            Origem::Fila(atual) => atual == Some(i),
            _ => self.tocando.as_ref() == Some(&f.caminho),
        };
        let nome = linha(&f.titulo, CORPO);
        let nome = if marcada {
            nome.foreground(self.cor).font_weight(FontWeight::SEMI_BOLD)
        } else {
            nome
        };
        let glifo_da_linha = match (marcada, f.tipo) {
            (true, _) => glifo::TOCAR,
            (_, Tipo::Video) => glifo::VIDEO,
            _ => glifo::MUSICA,
        };
        let tocar = match self.origem {
            Origem::Fila(_) => Acao::IrPara(i),
            _ => Acao::Tocar(Arc::clone(&self.faixas), Some(i)),
        };
        Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .children((
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .height(52.0)
                    .padding(Thickness::new(12.0, 0.0, 12.0, 0.0))
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .horizontal_content_alignment(HorizontalAlignment::Stretch)
                    .automation_name(format!("Tocar {}, {}", f.titulo, f.artista))
                    .on_click(ao(e, tocar))
                    .content(
                        Grid::new()
                            .columns([
                                GridLength::Pixel(32.0),
                                GridLength::Star(3.0),
                                GridLength::Star(2.0),
                                GridLength::Pixel(64.0),
                            ])
                            .children((
                                icone(glifo_da_linha, 16.0)
                                    .opacity(0.8)
                                    .horizontal_alignment(HorizontalAlignment::Left),
                                StackPanel::new()
                                    .grid_column(1)
                                    .vertical_alignment(VerticalAlignment::Center)
                                    .children((nome, linha(&f.artista, LEGENDA).opacity(0.7))),
                                linha(&f.album, CORPO)
                                    .grid_column(2)
                                    .opacity(0.7)
                                    .margin(Thickness::new(16.0, 0.0, 0.0, 0.0)),
                                texto(
                                    if f.segundos > 0.0 {
                                        relogio(f.segundos)
                                    } else {
                                        String::new()
                                    },
                                    CORPO,
                                )
                                .grid_column(3)
                                .opacity(0.7)
                                .horizontal_alignment(HorizontalAlignment::Right),
                            )),
                    ),
                Border::new()
                    .grid_column(1)
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(self.menu(i)),
            ))
            .into()
    }

    fn menu(&self, i: usize) -> View {
        let f: Faixas = Arc::new(vec![Arc::clone(&self.faixas[i])]);
        let caminho = vec![self.faixas[i].caminho.clone()];
        let mut v: Vec<(String, Acao)> = Vec::new();
        if let Origem::Fila(_) = self.origem {
            if i > 0 {
                v.push(("Subir".into(), Acao::Mover(i, i - 1)));
            }
            if i + 1 < self.faixas.len() {
                v.push(("Descer".into(), Acao::Mover(i, i + 1)));
            }
            v.push(("Tirar da fila".into(), Acao::Tirar(i)));
        } else {
            v.push(("Tocar em seguida".into(), Acao::EmSeguida(Arc::clone(&f))));
            v.push(("Pôr no fim da fila".into(), Acao::Enfileirar(f)));
        }
        if let Origem::Lista(nome) = &self.origem {
            v.push(("Tirar desta lista".into(), Acao::TirarDaLista(nome.clone(), i)));
        }
        for (n, nome) in self.listas.iter().enumerate() {
            v.push((format!("Pôr em “{nome}”"), Acao::PorNaLista(n, caminho.clone())));
        }
        v.push(("Pôr em uma lista nova…".into(), Acao::NovaLista(caminho)));
        v.push((
            "Mostrar na pasta".into(),
            Acao::MostrarNaPasta(self.faixas[i].caminho.clone()),
        ));
        botao_cru(glifo::MAIS, "Mais opções").menu(menu(v, &self.envio))
    }
}

fn menu(v: Vec<(String, Acao)>, e: &Enviar) -> Menu {
    let itens: Vec<MenuItem> = v
        .iter()
        .enumerate()
        .map(|(i, x)| MenuItem::item(i, x.0.as_str()))
        .collect();
    Menu::new(
        itens,
        e.callback(move |k: Key| {
            v.iter()
                .enumerate()
                .find(|(i, _)| Key::from(*i) == k)
                .map_or(Message::Nada, |(_, x)| Message::Acao(x.1.clone()))
        }),
    )
}

/// Um ajuste com opções fixas.
pub(super) fn escolha<T: Copy + PartialEq + 'static>(
    nome: &str,
    opcoes: &'static [(&'static str, T)],
    atual: T,
    e: &Enviar,
    acao: fn(T) -> Acao,
) -> ComboBox {
    ComboBox::new()
        .width(240.0)
        .header(nome)
        .automation_name(nome)
        .items_source(opcoes.iter().map(|o| o.0))
        .selected_index(opcoes.iter().position(|o| o.1 == atual).unwrap_or(0))
        // Também avisa quando é o app que muda a opção.
        .on_selection_changed(e.callback(move |i: Option<usize>| match i.and_then(|i| opcoes.get(i)) {
            Some(o) if o.1 != atual => Message::Acao(acao(o.1)),
            _ => Message::Nada,
        }))
}

/// O que um cartão mostra.
struct Cartao {
    capa: Option<Arc<Faixa>>,
    nome: String,
    detalhe: String,
    acao: Acao,
}

const LADO: f64 = 168.0;
const VAO: f64 = 16.0;

fn cartao_de(c: &Cartao, e: &Enviar) -> View {
    let largura = match &c.capa {
        Some(f) if f.tipo == Tipo::Video => (LADO - 32.0) * 16.0 / 9.0,
        _ => LADO,
    };
    let desenho = match &c.capa {
        Some(f) if f.tipo == Tipo::Video => capa(f, LADO - 32.0),
        Some(f) => capa(f, LADO),
        None => Border::new()
            .width(LADO)
            .height(LADO)
            .corner_radius(CANTO)
            .background(ThemeBrush::CardBackground)
            .content(icone(glifo::LISTA, 48.0).opacity(0.6))
            .into(),
    };
    Button::new()
        .style(ButtonStyle::Subtle)
        .padding(8.0)
        .automation_name(format!("{}, {}", c.nome, c.detalhe))
        .on_click(ao(e, c.acao.clone()))
        .content(
            StackPanel::new().width(largura).children((
                desenho,
                linha(&c.nome, CORPO)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .margin(Thickness::new(0.0, 8.0, 0.0, 0.0)),
                linha(&c.detalhe, LEGENDA).opacity(0.7),
            )),
        )
        .into()
}

impl Janela {
    fn faixas(&self, v: &[usize]) -> Faixas {
        Arc::new(v.iter().map(|&i| Arc::clone(&self.biblioteca.faixas[i])).collect())
    }

    fn do_tipo(&self, t: Tipo) -> Faixas {
        Arc::new(self.biblioteca.faixas.iter().filter(|f| f.tipo == t).cloned().collect())
    }

    /// Largura da página, sem o painel da navegação.
    fn largura(&self) -> f64 {
        let painel = if self.tamanho.0 < 960.0 { 48.0 } else { 216.0 };
        (self.tamanho.0 - painel - 2.0 * MARGEM - 16.0).max(200.0)
    }

    pub(super) fn pagina_atual(&self, e: &Enviar) -> View {
        let chave = format!("{:?}", self.pagina);
        let p = match &self.pagina {
            Pagina::Inicio => self.inicio(e),
            Pagina::Musicas => {
                let v = self.do_tipo(Tipo::Musica);
                self.de_faixas("Músicas", v, Origem::Biblioteca, None, e)
            }
            Pagina::Albuns => self.albuns(e),
            Pagina::Album(nome, dono) => {
                let a = self
                    .biblioteca
                    .albuns
                    .iter()
                    .find(|a| a.nome == *nome && a.dono == *dono);
                let v = self.faixas(a.map_or(&[], |a| &a.faixas));
                let capa = v.first().cloned();
                self.de_faixas(nome, v, Origem::Biblioteca, capa, e)
            }
            Pagina::Artistas => self.artistas(e),
            Pagina::Artista(nome) => {
                let a = self.biblioteca.artistas.iter().find(|a| a.nome == *nome);
                let v = self.faixas(a.map_or(&[], |a| &a.faixas));
                self.de_faixas(nome, v, Origem::Biblioteca, None, e)
            }
            Pagina::Videos => {
                let v = self.do_tipo(Tipo::Video);
                let n = contar(v.len(), "vídeo", "vídeos");
                let c = (0..v.len()).map(|i| self.cartao_de_faixa(&v, i)).collect();
                self.de_cartoes("Vídeos", &n, c, (LADO - 32.0) * 16.0 / 9.0, Vec::new(), e)
            }
            Pagina::Listas => self.listas(e),
            Pagina::Lista(nome) => {
                let l = self.dados.listas.iter().find(|l| l.nome == *nome);
                let v = Arc::new(l.map_or(Vec::new(), |l| self.da_lista(&l.itens)));
                self.de_faixas(nome, v, Origem::Lista(nome.clone()), None, e)
            }
            Pagina::Fila => {
                let v = Arc::new(self.fila.itens().to_vec());
                self.de_faixas("Fila", v, Origem::Fila(self.fila.indice()), None, e)
            }
            Pagina::Busca => {
                let v = self.faixas(&self.biblioteca.procurar(&self.busca));
                self.de_faixas(
                    &format!("Busca por “{}”", self.busca.trim()),
                    v,
                    Origem::Biblioteca,
                    None,
                    e,
                )
            }
            Pagina::Ajustes => self.ajustes(e),
        };
        Grid::new().keyed_children([keyed(chave, p)]).into()
    }

    /// Todos os itens de uma lista, na ordem: o que saiu da biblioteca aparece com o nome do arquivo.
    fn da_lista(&self, itens: &[PathBuf]) -> Vec<Arc<Faixa>> {
        itens
            .iter()
            .map(|p| {
                self.achar([p]).pop().unwrap_or_else(|| {
                    if let Some(f) = p.to_str().and_then(Faixa::da_internet) {
                        return Arc::new(f);
                    }
                    Arc::new(Faixa {
                        caminho: p.clone(),
                        tipo: nucleo::biblioteca::tipo(p).unwrap_or(Tipo::Musica),
                        titulo: p.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                        artista: String::new(),
                        album: String::new(),
                        dono: String::new(),
                        genero: String::new(),
                        ano: None,
                        disco: 0,
                        numero: 0,
                        segundos: 0.0,
                        marca: (0, 0),
                    })
                })
            })
            .collect()
    }

    fn cartao_de_faixa(&self, v: &Faixas, i: usize) -> Cartao {
        let f = &v[i];
        let detalhe = match self.dados.de_onde(&f.caminho) {
            Some(s) => format!("Parou em {}", relogio(s)),
            None if f.segundos > 0.0 && f.tipo == Tipo::Video => relogio(f.segundos),
            None => f.artista.clone(),
        };
        Cartao {
            capa: Some(Arc::clone(f)),
            nome: f.titulo.clone(),
            detalhe,
            acao: Acao::Tocar(Arc::clone(v), Some(i)),
        }
    }

    fn cabecalho(&self, nome: &str, detalhe: &str, botoes: Vec<KeyedView>) -> Grid {
        Grid::new()
            .margin(Thickness::new(MARGEM, 24.0, MARGEM, 16.0))
            .columns([GridLength::STAR, GridLength::Auto])
            .children((
                StackPanel::new().children((titulo(nome), linha(detalhe, CORPO).opacity(0.7))),
                StackPanel::new()
                    .grid_column(1)
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .keyed_children(botoes),
            ))
    }

    fn com_cabecalho(cabecalho: Grid, corpo: View) -> View {
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((cabecalho, Border::new().grid_row(1).content(corpo)))
            .into()
    }

    fn de_faixas(&self, nome: &str, v: Faixas, origem: Origem, capa_de: Option<Arc<Faixa>>, e: &Enviar) -> View {
        let mut botoes = Vec::new();
        if !v.is_empty() && !matches!(origem, Origem::Fila(_)) {
            botoes.push(keyed(
                "tocar",
                self.forte()
                    .on_click(ao(e, Acao::Tocar(Arc::clone(&v), None)))
                    .automation_name("Tocar tudo")
                    .content(rotulado(glifo::TOCAR, "Tocar tudo")),
            ));
            botoes.push(keyed(
                "sortear",
                Button::new()
                    .on_click(ao(e, Acao::Sortear(Arc::clone(&v))))
                    .automation_name("Misturar")
                    .content(rotulado(glifo::ALEATORIA, "Misturar")),
            ));
        }
        if let Origem::Fila(_) = origem {
            botoes.push(keyed(
                "somar",
                Button::new()
                    .on_click(ao(e, Acao::SomarNaFila))
                    .automation_name("Adicionar arquivos")
                    .content(rotulado(glifo::ABRIR, "Adicionar arquivos")),
            ));
        }
        if !v.is_empty() {
            let caminhos: Vec<PathBuf> = v.iter().map(|f| f.caminho.clone()).collect();
            let mut m: Vec<(String, Acao)> = self
                .dados
                .listas
                .iter()
                .enumerate()
                .filter(|(_, l)| origem != Origem::Lista(l.nome.clone()))
                .map(|(i, l)| (l.nome.clone(), Acao::PorNaLista(i, caminhos.clone())))
                .collect();
            m.push(("Lista nova…".into(), Acao::NovaLista(caminhos)));
            botoes.push(keyed(
                "guardar",
                DropDownButton::new()
                    .automation_name("Pôr tudo em uma lista")
                    .content(rotulado(glifo::SOMAR, "Pôr em uma lista"))
                    .menu(menu(m, e)),
            ));
        }
        match &origem {
            Origem::Fila(_) if !v.is_empty() => {
                botoes.push(keyed(
                    "limpar",
                    Button::new()
                        .on_click(ao(e, Acao::Limpar))
                        .automation_name("Esvaziar")
                        .content(rotulado(glifo::FECHAR, "Esvaziar")),
                ));
            }
            Origem::Lista(nome) => botoes.push(keyed(
                "apagar",
                botao_icone(
                    glifo::APAGAR,
                    "Apagar esta lista",
                    ao(e, Acao::ApagarLista(nome.clone())),
                ),
            )),
            _ => {}
        }
        let detalhe = format!("{}{}", contar(v.len(), "item", "itens"), duracao(&v));
        let cabecalho = self.cabecalho(nome, if v.is_empty() { "" } else { &detalhe }, botoes);
        if v.is_empty() {
            return Self::com_cabecalho(cabecalho, self.nada(&origem, e));
        }
        let linhas = Linhas {
            listas: Rc::new(self.dados.listas.iter().map(|l| l.nome.clone()).collect()),
            tocando: self.fila.atual().map(|f| f.caminho.clone()),
            faixas: v,
            origem,
            cor: self.destaque().map_or(Brush::from(ThemeBrush::Accent), Brush::from),
            envio: e.clone(),
        };
        let n = linhas.faixas.len();
        let lista = rolagem(
            ItemsRepeater::new()
                .margin(Thickness::new(MARGEM - 12.0, 0.0, MARGEM - 12.0, 24.0))
                .virtual_source(VirtualSource::new(self.versao, n, |i| i, move |i| linhas.linha(i))),
        );
        let corpo = match capa_de {
            None => lista.into(),
            Some(f) => Grid::new()
                .columns([GridLength::Auto, GridLength::STAR])
                .children((
                    Border::new()
                        .margin(Thickness::new(MARGEM, 0.0, 0.0, 0.0))
                        .vertical_alignment(VerticalAlignment::Top)
                        .content(capa(&f, 200.0)),
                    lista.grid_column(1),
                ))
                .into(),
        };
        Self::com_cabecalho(cabecalho, corpo)
    }

    /// O que dizer quando a página está vazia.
    fn nada(&self, o: &Origem, e: &Enviar) -> View {
        let botao = |g, nome: &str, a| -> Option<View> {
            Some(
                self.forte()
                    .on_click(ao(e, a))
                    .automation_name(nome)
                    .content(rotulado(g, nome))
                    .into(),
            )
        };
        match o {
            Origem::Fila(_) => vazio(
                glifo::FILA,
                "A fila está vazia",
                "Escolha algo na biblioteca ou abra um arquivo do computador.",
                botao(glifo::ABRIR, "Abrir arquivos", Acao::EscolherArquivos),
            ),
            Origem::Lista(_) => vazio(
                glifo::LISTA,
                "Esta lista ainda não tem nada",
                "Use o botão de mais opções ao lado de uma música para pô-la aqui.",
                None,
            ),
            _ if self.pagina == Pagina::Busca => vazio(
                glifo::BUSCA,
                "Nada encontrado",
                "Tente outra palavra do título, do artista ou do álbum.",
                None,
            ),
            _ if self.lendo => vazio(
                glifo::MUSICA,
                "Lendo as suas pastas",
                "Na primeira vez pode demorar um pouco.",
                None,
            ),
            _ => vazio(
                glifo::PASTA,
                "Nada por aqui ainda",
                "Adicione uma pasta com músicas ou vídeos, ou arraste arquivos para esta janela.",
                botao(
                    glifo::SOMAR,
                    "Adicionar pasta",
                    Acao::EscolherPasta(if self.pagina == Pagina::Videos {
                        Tipo::Video
                    } else {
                        Tipo::Musica
                    }),
                ),
            ),
        }
    }

    fn de_cartoes(
        &self,
        nome: &str,
        detalhe: &str,
        cartoes: Vec<Cartao>,
        largura: f64,
        botoes: Vec<KeyedView>,
        e: &Enviar,
    ) -> View {
        let detalhe = if cartoes.is_empty() { "" } else { detalhe };
        let cabecalho = self.cabecalho(nome, detalhe, botoes);
        if cartoes.is_empty() {
            let o = if self.pagina == Pagina::Listas {
                Origem::Lista(String::new())
            } else {
                Origem::Biblioteca
            };
            return Self::com_cabecalho(cabecalho, self.nada(&o, e));
        }
        let por_linha = (((self.largura() + VAO) / (largura + 16.0 + VAO)).floor() as usize).max(1);
        let (total, envio) = (cartoes.len(), e.clone());
        let grade = rolagem(
            ItemsRepeater::new()
                .margin(Thickness::new(MARGEM - 8.0, 0.0, MARGEM - 8.0, 24.0))
                .virtual_source(VirtualSource::new(
                    self.versao,
                    total.div_ceil(por_linha),
                    |i| i,
                    move |l| {
                        let v = (l * por_linha..((l + 1) * por_linha).min(total)).map(|i| {
                            let c = &cartoes[i];
                            let chave = c
                                .capa
                                .as_ref()
                                .map_or(c.nome.clone(), |f| f.caminho.display().to_string());
                            keyed(format!("{i}|{chave}"), cartao_de(c, &envio))
                        });
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(VAO)
                            .margin(Thickness::new(0.0, 0.0, 0.0, VAO))
                            .keyed_children(v)
                    },
                )),
        );
        Self::com_cabecalho(cabecalho, grade.into())
    }

    fn albuns(&self, e: &Enviar) -> View {
        let b = &self.biblioteca;
        let c = b
            .albuns
            .iter()
            .map(|a| Cartao {
                capa: a.faixas.first().map(|&i| Arc::clone(&b.faixas[i])),
                nome: a.nome.clone(),
                detalhe: match a.ano {
                    Some(n) => format!("{} · {n}", a.dono),
                    None => a.dono.clone(),
                },
                acao: Acao::Ir(Pagina::Album(a.nome.clone(), a.dono.clone())),
            })
            .collect();
        self.de_cartoes(
            "Álbuns",
            &contar(b.albuns.len(), "álbum", "álbuns"),
            c,
            LADO,
            Vec::new(),
            e,
        )
    }

    fn artistas(&self, e: &Enviar) -> View {
        let b = &self.biblioteca;
        let c = b
            .artistas
            .iter()
            .map(|a| Cartao {
                capa: a.faixas.first().map(|&i| Arc::clone(&b.faixas[i])),
                nome: a.nome.clone(),
                detalhe: contar(a.faixas.len(), "música", "músicas"),
                acao: Acao::Ir(Pagina::Artista(a.nome.clone())),
            })
            .collect();
        self.de_cartoes(
            "Artistas",
            &contar(b.artistas.len(), "artista", "artistas"),
            c,
            LADO,
            Vec::new(),
            e,
        )
    }

    fn listas(&self, e: &Enviar) -> View {
        let c: Vec<Cartao> = self
            .dados
            .listas
            .iter()
            .map(|l| Cartao {
                capa: None,
                nome: l.nome.clone(),
                detalhe: contar(l.itens.len(), "item", "itens"),
                acao: Acao::Ir(Pagina::Lista(l.nome.clone())),
            })
            .collect();
        let nova = keyed(
            "nova",
            Button::new()
                .on_click(ao(e, Acao::NovaLista(Vec::new())))
                .automation_name("Nova lista")
                .content(rotulado(glifo::SOMAR, "Nova lista")),
        );
        self.de_cartoes("Listas", &contar(c.len(), "lista", "listas"), c, LADO, vec![nova], e)
    }

    fn inicio(&self, e: &Enviar) -> View {
        let abrir = keyed(
            "abrir",
            self.forte()
                .on_click(ao(e, Acao::EscolherArquivos))
                .automation_name("Abrir arquivos")
                .content(rotulado(glifo::ABRIR, "Abrir arquivos")),
        );
        let pasta = keyed(
            "pasta",
            Button::new()
                .on_click(ao(e, Acao::AbrirPasta))
                .automation_name("Abrir pasta")
                .content(rotulado(glifo::PASTA, "Abrir pasta")),
        );
        let endereco = keyed(
            "endereco",
            Button::new()
                .on_click(ao(e, Acao::PedirEndereco))
                .automation_name("Abrir endereço")
                .content(rotulado(glifo::ENDERECO, "Abrir endereço")),
        );
        let botoes = vec![endereco, pasta, abrir];
        let recentes = self.da_lista(&self.dados.recentes);
        if recentes.is_empty() {
            let corpo = vazio(
                glifo::INICIO,
                "Comece por aqui",
                "O que você tocar aparece nesta página. Arraste arquivos para cá ou escolha algo na biblioteca.",
                None,
            );
            return Self::com_cabecalho(self.cabecalho("Início", "", botoes), corpo);
        }
        // Cada cartão toca só ele: os recentes não são uma lista.
        let c = recentes
            .into_iter()
            .map(|f| self.cartao_de_faixa(&Arc::new(vec![f]), 0))
            .collect();
        self.de_cartoes("Início", "Tocados há pouco", c, (LADO - 32.0) * 16.0 / 9.0, botoes, e)
    }

    fn ajustes(&self, e: &Enviar) -> View {
        const TEMAS: [(&str, Tema); 3] = [
            ("Igual ao Windows", Tema::Sistema),
            ("Claro", Tema::Claro),
            ("Escuro", Tema::Escuro),
        ];
        const CORES: [(&str, Cor); 2] = [("Azul Shark", Cor::Shark), ("Igual ao Windows", Cor::Windows)];
        const TAMANHOS: [(&str, f64); 4] = [
            ("Pequenas", 0.75),
            ("Normais", 1.0),
            ("Grandes", 1.35),
            ("Enormes", 1.75),
        ];
        const LETRAS: [(&str, CorDaLegenda); 3] = [
            ("Brancas", CorDaLegenda::Branca),
            ("Amarelas", CorDaLegenda::Amarela),
            ("Azuis", CorDaLegenda::Azul),
        ];
        let secao = |t: &str| {
            texto(t, CORPO)
                .font_weight(FontWeight::SEMI_BOLD)
                .margin(Thickness::new(0.0, 16.0, 0.0, 4.0))
        };
        let mut v = Vec::new();
        for (t, nome_do_grupo, somar) in [
            (Tipo::Musica, "Pastas de músicas", "Adicionar pasta de músicas"),
            (Tipo::Video, "Pastas de vídeos", "Adicionar pasta de vídeos"),
        ] {
            v.push(keyed(nome_do_grupo, secao(nome_do_grupo)));
            for p in self.pastas(t) {
                let nome = p.display().to_string();
                v.push(keyed(
                    format!("{nome_do_grupo}|{nome}"),
                    cartao().padding(Thickness::new(16.0, 8.0, 8.0, 8.0)).content(
                        Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
                            linha(&nome, CORPO),
                            Border::new().grid_column(1).content(botao_icone(
                                glifo::FECHAR,
                                "Tirar da biblioteca",
                                ao(e, Acao::TirarPasta(t, p)),
                            )),
                        )),
                    ),
                ));
            }
            v.push(keyed(
                somar,
                Button::new()
                    .on_click(ao(e, Acao::EscolherPasta(t)))
                    .automation_name(somar)
                    .content(rotulado(glifo::SOMAR, "Adicionar pasta")),
            ));
        }
        v.push(keyed(
            "atualizar",
            Button::new()
                .is_enabled(!self.lendo)
                .on_click(ao(e, Acao::Atualizar))
                .automation_name("Procurar mudanças nas pastas")
                .content(rotulado(
                    glifo::ATUALIZAR,
                    if self.lendo {
                        "Lendo as pastas…"
                    } else {
                        "Procurar mudanças nas pastas"
                    },
                )),
        ));
        v.push(keyed("t-tema", secao("Aparência")));
        v.push(keyed("tema", escolha("Tema", &TEMAS, self.dados.tema, e, Acao::Tema)));
        let cor = self.dados.cor;
        v.push(keyed("cor", escolha("Cor de destaque", &CORES, cor, e, Acao::Cor)));
        v.push(keyed("t-legendas", secao("Legendas")));
        v.push(keyed(
            "tamanho-legenda",
            escolha(
                "Tamanho das letras",
                &TAMANHOS,
                self.dados.legenda,
                e,
                Acao::TamanhoDaLegenda,
            ),
        ));
        v.push(keyed(
            "cor-legenda",
            escolha(
                "Cor das letras",
                &LETRAS,
                self.dados.cor_da_legenda,
                e,
                Acao::CorDaLegenda,
            ),
        ));
        v.push(keyed("t-privacidade", secao("Privacidade")));
        v.push(keyed(
            "lembrar",
            ToggleSwitch::new()
                .is_on(self.dados.lembrar)
                .automation_name("Lembrar o que foi tocado")
                .on_content("Lembrar o que foi tocado e onde cada vídeo parou")
                .off_content("Não guardar nada do que é tocado")
                .on_toggled(e.callback(|sim: bool| Message::Acao(Acao::Lembrar(sim)))),
        ));
        v.push(keyed(
            "capas",
            ToggleSwitch::new()
                .is_on(self.dados.capas_online)
                .automation_name("Buscar na internet as capas que faltam")
                .on_content("Buscar as capas que faltam: o artista e o álbum são enviados ao MusicBrainz")
                .off_content("Usar só as capas que estão nos arquivos")
                .on_toggled(e.callback(|sim: bool| Message::Acao(Acao::CapasOnline(sim)))),
        ));
        v.push(keyed("t-sobre", secao("Sobre")));
        v.push(keyed(
            "sobre",
            texto(
                concat!(
                    "SharkMediaPlayer ",
                    env!("CARGO_PKG_VERSION"),
                    ". O app só usa a internet para as capas que faltam e para os endereços que você abre."
                ),
                CORPO,
            )
            .text_wrapping(TextWrapping::Wrap)
            .opacity(0.8),
        ));
        Self::com_cabecalho(
            self.cabecalho("Ajustes", "", Vec::new()),
            rolagem(
                StackPanel::new()
                    .spacing(8.0)
                    .max_width(760.0)
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .margin(Thickness::new(MARGEM, 0.0, MARGEM, 24.0))
                    .keyed_children(v),
            )
            .into(),
        )
    }
}
