<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/sharkmediaplayer-nome-escuro.svg">
    <img src="assets/sharkmediaplayer-nome.svg" width="671" alt="SharkMediaPlayer">
  </picture>
</h1>

Player de músicas e vídeos para Windows 11, em Rust e WinUI 3, com biblioteca, listas, equalizador, edição simples e
transmissão para a TV. Sem conta, sem IA e sem propaganda.

**[Baixar a versão mais recente](https://github.com/SharkSource/SharkMediaPlayer/releases/latest)**

## Instalar

- **`sharkmediaplayer-…-instalador.exe`** (recomendado): instala só para o seu usuário, sem administrador. Para remover,
  use *Aplicativos instalados*, nas Configurações do Windows.
- **`sharkmediaplayer-…-x64.zip`**: sem instalação. Extraia tudo em uma pasta e abra o `SharkMediaPlayer.exe`.

Requer o Windows 11 de 64 bits. O programa não tem assinatura digital, então o Windows pode exibir um aviso na primeira
vez. As somas SHA-256 acompanham cada versão.

O app se atualiza sozinho: procura a versão nova no GitHub uma vez por dia, confere a soma do que baixou e instala
quando está fechado. Dá para desligar em *Ajustes*. A cópia do zip não se atualiza sozinha; lá, o botão *Procurar
atualização* abre a página de download.

## O que faz

- Biblioteca de músicas, álbuns, artistas e vídeos das suas pastas, com busca.
- Fila com ordem aleatória e repetição, e listas de reprodução.
- Abre arquivos, pastas e listas M3U, também arrastados para a janela.
- Legendas do próprio vídeo ou em `.srt`, `.vtt` e `.ttml`, com tamanho e cor à escolha, troca de áudio e velocidade de 0,25× a 2×.
- Equalizador de nove faixas, vídeo girado ou preenchendo a tela, propriedades do arquivo e transmissão para aparelhos da rede.
- Edição simples: ficar só com um trecho, tirar pedaços, tirar o som do vídeo todo ou de uma parte, girar, salvar só o som
  ou uma foto. O resultado é sempre uma cópia; o original não muda.
- Brilho, contraste, cor e nitidez do vídeo.
- Endereços de vídeo ou música da internet.
- Tela cheia, janela pequena por cima das outras e teclas de mídia do Windows.
- Saída de som à escolha em *Ajustes*, sem mudar a do Windows.
- Lembra onde cada vídeo parou, o que pode ser desligado em *Ajustes*.

| Tecla | Efeito |
| --- | --- |
| `Ctrl+P` | Toca ou pausa |
| `Ctrl+B` `Ctrl+F` | Anterior e próxima |
| `Ctrl+←` `Ctrl+→` | Volta 10 segundos, avança 30 |
| `Ctrl+H` `Ctrl+T` | Ordem aleatória e repetição |
| `Ctrl+O` `Ctrl+U` | Abre arquivos ou um endereço |
| `Ctrl+I` `Ctrl+E` `Ctrl+K` | Propriedades, equalizador e transmissão |
| `Ctrl+Shift+G` `H` `J` `K` `L` | Velocidade: 0,25×, 0,5×, 1×, 1,5× e 2× |
| `Ctrl+D` `Ctrl+S` | Editar e salvar uma foto do quadro |
| `Ctrl+Shift+R` `Z` `V` | Gira o vídeo, preenche a tela e ajusta a imagem |
| `Ctrl+N` | Janela pequena |
| `F11` | Tela cheia |
| `Espaço` `←` `→` `F` `M` `Esc` | Na tela do que está tocando: pausa, volta 10 segundos, avança 30, tela cheia, som e voltar |

## Transmitir para a TV

`Ctrl+K` lista as TVs e caixas de som da rede que aceitam DLNA. O PC vira o controle, e o volume fica no da TV.

- A rede precisa estar como **privada** nas Configurações do Windows; na pública, o firewall não deixa a TV buscar o vídeo.
- A TV toca o arquivo como ele é: legendas, equalizador e ajustes de imagem não vão junto.
- Quando a fila passa ao próximo item, ele toca no computador.

## Privacidade

Listas, configurações, o índice da biblioteca e as capas ficam só no seu computador, em `%LOCALAPPDATA%\SharkMediaPlayer`.
A internet é usada em três casos:

- **Capas que faltam:** o nome do artista e o do álbum vão para o [MusicBrainz](https://musicbrainz.org), e a imagem vem do
  [Cover Art Archive](https://coverartarchive.org). Dá para desligar em *Ajustes*.
- **Endereços** que você mesmo abre.
- **Atualização:** o app pergunta ao GitHub qual é a versão mais recente e baixa o instalador. Dá para desligar em
  *Ajustes*.

A transmissão acontece dentro da rede local: só o aparelho escolhido busca o arquivo que está tocando, e só enquanto ela dura.

## Compilar

Com o [Rust](https://rustup.rs) e as ferramentas de C++ do Visual Studio:

```powershell
cargo run --release --bin SharkMediaPlayer   # exige o Windows App Runtime instalado
cargo test
./ferramentas/empacotar.ps1                  # zip e instalador em target\pacotes
```

Para testar sem tocar nos seus dados, aponte `SHARKMEDIAPLAYER_DADOS` para outra pasta. Uma tag `vX.Y.Z` igual à versão do
`Cargo.toml` gera e publica a versão.

## Licença

[PolyForm Noncommercial 1.0.0](LICENSE.md): uso, cópia e mudanças livres para fins não comerciais. As bibliotecas usadas
têm as próprias licenças, que acompanham cada versão.

O SharkMediaPlayer não tem vínculo com a Microsoft.
