# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

SharkMediaPlayer é um player de músicas e vídeos para Windows em Rust e WinUI 3 (`windows-reactor`), com as funções do
Reprodutor Multimídia do Windows 11 e a identidade da família Shark (SharkTV, SharkFotos e SharkAgent, nas pastas ao lado).

**Fora do projeto, por decisão do dono:** IA, serviços externos e publicação em outros serviços. Só há três exceções,
autorizadas por ele: capas que faltam (`rede.rs`, MusicBrainz e Cover Art Archive), abrir um endereço digitado e a
atualização do app (`atualizacao.rs`, GitHub, o mesmo arquivo dos outros SharkApps, menos a parte "Deste app"). O nome, o ícone, os textos e o desenho são próprios: não copie os da Microsoft.

## Comandos

```
cargo check --bin SharkMediaPlayer               # o jeito rápido de conferir a interface
cargo build --bin SharkMediaPlayer               # falha com "Acesso negado" se o app estiver aberto
cargo test --lib --bins                          # quase todos ficam na biblioteca; no executável, só os atalhos
cargo test --lib aleatoria_passa_uma_vez         # um teste só
cargo clippy --all-targets                       # deve ficar sem avisos
cargo fmt
cargo run --example icone                        # refaz os PNG e o ICO; até 32 px usa assets/sharkmediaplayer-mini.svg
cargo run --example tocar -- <pasta> <arquivos>  # toca pelo motor, sem janela nem som, e grava o quadro em PNG na pasta
```

`cargo run --example transmitir -- <arquivo> [número]` lista os aparelhos e, com o número, transmite sem a interface.

`cargo run --example editar -- <origem> <destino> tirar:3:6 calar:8:10` testa a edição sem a interface.

`./ferramentas/empacotar.ps1` gera o zip e, com o Inno Setup, o instalador. Uma tag `vX.Y.Z` igual à do `Cargo.toml` publica.

Para rodar sem tocar nos dados do usuário, defina `SHARKMEDIAPLAYER_DADOS` com outra pasta (o normal é
`%LOCALAPPDATA%\SharkMediaPlayer`). Os argumentos do executável são arquivos, pastas ou listas M3U a tocar.

## Arquitetura

Duas partes: a biblioteca `nucleo` (`src/lib.rs`), sem nada de WinUI e onde estão os testes, e o executável
(`src/main.rs`, `src/sistema.rs`, `src/capas.rs` e `src/ui/`).

**Reprodução (`motor.rs`, `tela.rs`)**. O `MediaPlayer` do Windows cuida de codecs, som e teclas de mídia. Os quadros vêm
pelo modo *frame server* e são copiados para uma swapchain, que o `SwapChainPanel` mostra. `Motor::abrir` volta logo e
abre o arquivo em outra thread; cada pedido tem um número, e a interface ignora avisos de números antigos (`vez`).

**Equalizador (`equalizador.rs`)**. É um efeito de som nosso, criado pelo Windows a partir do próprio executável: a função
exportada e o manifesto estão em `build.rs`, que depende do nome `SharkMediaPlayer.exe`. Os exemplos tocam sem ele.

**Edição (`edicao.rs`, `ui/edicao.rs`)**. `partes` transforma as mudanças do usuário nos pedaços que ficam; a prévia usa os
mesmos pedaços (`seguir_edicao`, `calado`). A cópia é gravada com outro nome e só recebe o definitivo quando está inteira.

**Legendas**. O texto é desenhado pelo XAML, não pelo Windows: o motor avisa as falas (`Aviso::Legenda`). O `.srt`,
`.vtt` ou `.ttml` de mesmo nome do vídeo entra sozinho; escolher outro reabre o vídeo no mesmo ponto.

**Fila (`fila.rs`)**. `itens` é a ordem da lista e `ordem`, a de reprodução. Mexer na fila nunca troca o que está tocando.

**Biblioteca (`biblioteca.rs`)**. Tags e capas vêm do `lofty`; a duração do que ele não lê e as miniaturas de vídeo, do
cache do Windows (`casca.rs`). O índice em disco evita reler arquivos com a mesma data e o mesmo tamanho.

**Interface (`ui/mod.rs`)**. Um componente, `Janela`, com `Message` (eventos) e `Acao` (o que o usuário pede). As listas
virtualizadas só são refeitas quando `versao` muda: mensagens frequentes que não mexem nelas entram na exceção no começo
do `update`.

## Cuidados

- Duas janelas podem estar abertas, e o arquivo de dados é um só: mude-o sempre por `Dados::mudar`, que lê de novo o que
  a outra gravou.
- O item de uma `Faixa` pode ser um endereço (`biblioteca::endereco`): não o trate como arquivo nem o guarde nos recentes.
- `Slider`, `ComboBox`, `ToggleSwitch` e a navegação avisam também quando é o app que muda o valor: compare com o atual.
- `.menu()` e `.tooltip()` vêm por último na cadeia, porque devolvem `View`.
- `montagem` muda a cada vez que o painel de vídeo é criado, para a swapchain ser ligada de novo.
- Tela cheia e janela pequena guardam a posição anterior no mesmo lugar (`ANTES`, em `sistema.rs`): saia de uma antes de
  entrar na outra.

- O giro, o corte e os ajustes de imagem são nossos (`pintor.rs`, um shader): `SetPlaybackRotation` encolhe o quadro no modo *frame server*.
- A transmissão (`transmissao.rs`) é DLNA nossa: a `Windows.Media.Casting` recusa todo aparelho (parece ser o Windows fora do inglês). O
  arquivo é servido no endereço que o Windows reserva para isso (porta 10246); em rede pública, o firewall barra a TV.
- Ao testar o app aberto, use os menus por UI Automation. Teclas simuladas chegam a outros programas: Ctrl+Shift+E é do
  painel da AMD.

## Convenções

Nomes, comentários e textos em português. Comentários dizem o porquê. Todo `unsafe` tem `// SAFETY:` ou está coberto pela
nota no topo do arquivo.
