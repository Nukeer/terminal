# Research 001 — Qual base para um terminal novo, focado em desempenho

- **Data**: 2026-12-01 · **Pergunta**: que pilha (linguagem, núcleo de emulação, renderizador,
  camada de pseudoterminal) dá o máximo de desempenho e de funcionalidades para um terminal
  escrito do zero, usado principalmente no Windows 11?
- **Status**: evidência reunida; a decisão é do humano (Principle II) e vira ADR depois do spec.

## 1. O que "desempenho" quer dizer num terminal

Três métricas diferentes, que muitas vezes andam em direções opostas:

| Métrica | O que mede | Onde costuma estar o gargalo |
|---|---|---|
| Latência de entrada (input latency) | tecla → pixel na tela | ritmo de quadros (frame pacing), vsync, filas entre threads |
| Vazão (throughput) | MB/s de saída processados (`cat` de arquivo grande) | o analisador de sequências VT (Virtual Terminal) e a grade de células |
| Custo em repouso | memória, CPU ociosa, tempo de abertura | inicialização da GPU, atlas de glifos, runtime (ex.: navegador embutido) |

**Achado central**: "usa GPU" não garante baixa latência. No único benchmark com metodologia
publicada (Wayland/Linux), a latência média foi Alacritty 16,7 ms, foot 15,0 ms, Kitty 18,3 ms,
WezTerm 30,8 ms e Ghostty 38,3 ms — terminais com GPU ficaram tanto entre os melhores quanto
entre os piores ([vizenc/terminal-benchmark](https://github.com/vizenc/terminal-benchmark)).
Números de "2 ms" em resenhas de 2026 não mostram metodologia e não devem ser usados
([scopir](https://scopir.com/posts/best-terminal-emulators-developers-2026/),
[aileapers](https://tools.aileapers.com/articles/best-terminal-emulators-2026.html)). Vazão
autodeclarada do Kitty: 134,55 MB/s contra 54,05 (Alacritty) e 48,5 (WezTerm) — dado do
próprio projeto. **Consequência**: o projeto precisa do próprio banco de medição desde o
ciclo 1 (Principle IV), não de números de terceiros.

## 2. Limite imposto pelo Windows: ConPTY

No Windows todo terminal moderno conversa com o shell pelo ConPTY (Console Pseudoterminal,
Windows 10 1809+) ([Microsoft Learn](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session),
[anúncio](https://devblogs.microsoft.com/commandline/windows-command-line-introducing-the-windows-pseudo-console-conpty/)).
O ConPTY mantém a própria cópia do buffer e re-renderiza para VT — é uma camada extra que
nenhum terminal consegue pular hoje. O modo *passthrough* (`PSEUDOCONSOLE_PASSTHROUGH_MODE`),
que eliminaria essa cópia, ainda é pedido em aberto
([microsoft/terminal#1985](https://www.github.com/microsoft/terminal/issues/1985)); há crate
Rust que já tenta usá-lo ([running-process](https://docs.rs/running-process/4.0.0/src/running_process/pty/mod.rs.html)).
Armadilhas conhecidas do ConPTY estão catalogadas em
[conpty-oxide](https://docs.rs/crate/conpty-oxide/0.1.2/source/docs/conpty-pitfalls.md).
**Consequência**: no Windows o teto de latência/vazão é parcialmente do sistema; o ganho real
está em não adicionar camadas acima dele.

## 3. Opções avaliadas

### A. Núcleo libghostty-vt (C ABI) + aplicativo próprio
- libghostty-vt 1.0 saiu em 2026-11-06 com ABI C (Application Binary Interface) declarada
  estável, versionamento semântico, licença MIT, analisador com SIMD (Single Instruction,
  Multiple Data) e só libc como dependência
  ([alternativeto](https://alternativeto.net/news/2026/11/libghostty-1-0-brings-a-stable-c-abi-for-terminals/),
  [anúncio original](https://mitchellh.com/writing/libghostty-is-coming)).
- Adoção relatada: IDEs JetBrains 2026.3 trocaram o JediTerm por ela; Neovim aguardava a 1.0
  para trocar o libvterm ([byteiota](https://byteiota.com/libghostty-1-0-stable-c-abi-powers-jetbrains-and-neovim/)) — fontes secundárias.
- Windows x86_64 aparece como alvo testado em CI (Continuous Integration) da biblioteca, mas o
  demo oficial [ghostling](https://github.com/ghostty-org/ghostling) ainda não foi testado no
  Windows, e o app Ghostty não tem Windows no roteiro
  ([notas de maio/2026](https://gist.github.com/stephengodderidge/efb468adcb5b75e8033c1dbede78dc17)).
  Existe prova de viabilidade de terceiros: [Wintty](https://github.com/deblasis/wintty)
  (libghostty + WinUI 3 + DirectX 12).
- **Prós**: emulação VT madura e correta "de graça" (é a parte mais trabalhosa e mais cheia de
  casos de borda); ABI estável; desempenho de analisador de primeira linha.
- **Contras**: o núcleo não é "do zero"; build em Zig na cadeia; validação no Windows por nossa
  conta.

### B. Rust de ponta a ponta (vte / alacritty_terminal + renderizador próprio)
- O crate `vte` (analisador do Alacritty) é reutilizado por outros terminais, como o Rio
  ([rio](https://github.com/raphamorim/rio)). Alacritty liderou latência no benchmark medido.
- Renderização: `wgpu` cobre DX12/Vulkan/Metal (o Rio usa via Sugarloaf,
  [Medium](https://medium.com/@raphamorim/rio-terminal-a-native-and-web-terminal-application-powered-by-rust-webgpu-and-webassembly-76d03a8c99ed)),
  ou Direct3D 11 + DirectWrite direto, padrão do AtlasEngine do Windows Terminal.
- **Prós**: tudo em uma linguagem com segurança de memória; controle total sobre o laço de
  quadros (a origem real da latência); portável.
- **Contras**: escrever/manter a emulação completa (reflow, Unicode/grafemas, protocolo de
  teclado Kitty, imagens) é o maior custo do projeto; a API do `alacritty_terminal` não tem
  promessa de estabilidade para uso embutido (nenhuma fonte encontrada).

### C. Webview + xterm.js (Electron ou Tauri)
- O renderizador WebGL do xterm.js foi de 5 a 45× mais rápido que o DOM no VS Code
  ([blog VS Code](https://code.visualstudio.com/blogs/2017/10/03/terminal-renderer)), mas o
  WebGL em sandbox acrescenta custo sobre APIs nativas e não há benchmark contra terminais
  nativos ([HN](https://news.ycombinator.com/item?id=27131659)).
- **Descartada para o objetivo "máximo desempenho"**: soma runtime de navegador + ConPTY + IPC
  (Inter-Process Communication) entre processo nativo e página.

### D. Partir de um fork (Windows Terminal, Alacritty, WezTerm)
- Contradiz "do zero" e herda decisões alheias. Serve como **referência de leitura**, não base.

## 4. Lições de renderização que valem para qualquer opção

- **Atlas de glifos + um draw call por quadro**: o AtlasEngine usa DirectWrite só para
  rasterizar glifos e Direct3D + shader HLSL para posicionar e misturar; isso cortou CPU pela
  metade em relação ao DxEngine ([PR #11623](https://github.hscsec.cn/microsoft/terminal/pull/11623)).
- **Cuidado com o hash de glifos e com travas**: no protótipo, o hash consumia até 1/3 da CPU e
  disputa de trava fazia cair abaixo da taxa de atualização (mesma fonte). Cache por célula e
  troca de buffers sem trava são requisitos, não otimizações tardias.
- **Memória da GPU**: relato de Windows Terminal com 10 abas: ~380 MB em D3D11 contra ~100 MB
  em software ([discussão #12811](https://tgfed.nhyvvfeijnh.workers.dev/microsoft/terminal/discussions/12811)).
  Atlas compartilhado entre abas é obrigatório.
- Desenhar box-drawing, blocos e Powerline por código (não pela fonte) dá pixel perfeito
  ([Windows Terminal 1.21](https://devblogs.microsoft.com/commandline/windows-terminal-preview-1-21-release/)).

## 5. Recomendação (para decisão humana)

**Opção A com aplicativo em Rust**: libghostty-vt como núcleo de emulação (via FFI —
Foreign Function Interface — sobre a ABI C estável), e em Rust tudo o que define a latência:
camada ConPTY (com tentativa de *passthrough* atrás de uma flag), laço de quadros, e
renderizador Direct3D 11 + DirectWrite com atlas de glifos. Interface atrás de um trait de
renderização para permitir `wgpu` se o alvo virar multiplataforma.

> **Atualização 2026-12-01 — alvo decidido pelo humano: Windows + Linux + macOS.** Isso muda a
> camada de renderização e de janela, não o núcleo:
>
> | Camada | Escolha multiplataforma | Motivo |
> |---|---|---|
> | Emulação VT | libghostty-vt (inalterado) | já roda em Linux/macOS (é o núcleo do Ghostty) e tem Windows x86_64 na CI |
> | Renderização | `wgpu` (DX12 no Windows, Metal no macOS, Vulkan no Linux) com atlas de glifos próprio | um só renderizador; mesmo caminho que o Rio usa ([Sugarloaf](https://medium.com/@raphamorim/rio-terminal-a-native-and-web-terminal-application-powered-by-rust-webgpu-and-webassembly-76d03a8c99ed)) |
> | Rasterização de glifos | por sistema atrás de um trait: DirectWrite / CoreText / FreeType | qualidade de fonte nativa em cada sistema; o atlas é comum |
> | Janela e eventos | `winit` | padrão do ecossistema Rust para janela multiplataforma |
> | Pseudoterminal | trait próprio: ConPTY no Windows, `openpty`/`forkpty` no Unix | `portable-pty` (do WezTerm) serve de referência ou ponto de partida |
>
> Risco novo: `wgpu` é uma camada a mais entre nós e a GPU. Mitigação: o banco de medição de
> latência roda nos três sistemas desde o primeiro ciclo; se o Windows ficar atrás, um
> renderizador Direct3D 11 dedicado entra atrás do mesmo trait.

Por quê: o custo dominante de um terminal "do zero" é a correção da emulação VT, e ela agora
existe como biblioteca estável e adotada; o diferencial de desempenho está no laço de quadros e
no renderizador, que ficam 100% nossos. Plano B, se a libghostty-vt não se comportar no
Windows: trocar o núcleo pelo `vte` atrás da mesma interface (Opção B).

## 6. Lacunas da evidência (verificar antes do plano)

1. Nenhum benchmark de latência no Windows com metodologia publicada — vamos produzir o nosso.
2. Detalhes da libghostty-vt 1.0 (DLL Windows, garantias de ABI) vieram de fontes secundárias;
   conferir na documentação oficial e compilar um protótipo no Windows.
3. Comportamento real do modo *passthrough* do ConPTY no Windows 11 26300.

## 7. Perguntas para o humano (entram no Clarify do spec)

1. ~~Alvo: só Windows, ou Windows + Linux/macOS?~~ **Respondido (2026-12-01): Windows + Linux + macOS.**
2. ~~Aceita núcleo de emulação de terceiros (libghostty-vt), ou "do zero" inclui o analisador VT?~~
   **Respondido (2026-12-01): usar libghostty-vt.** Vira ADR no plano.
3. Escopo do MVP (Minimum Viable Product): abas/painéis, multiplexador, imagens (Kitty/Sixel),
   ligaduras, configuração em arquivo?
