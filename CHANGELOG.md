# Changelog

Formato baseado em [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/).
Versionamento seguirá [SemVer](https://semver.org/lang/pt-BR/) a partir do
primeiro release.

> **As sete fases do [roadmap](docs/roadmap.md) — F0 a F6 — estão fechadas.**
> `cargo run` abre uma janela com abas e grupos de terminal funcionais, busca
> no scrollback, hyperlinks OSC 8, árvore de acessibilidade (`accesskit`) e
> uma segunda janela, sem decoração nativa fora do macOS. O arquivo de config
> (`porecatu.toml`) governa aparência, teclas e temas com recarga a quente, e
> a sessão volta como estava ao reabrir. Instalador nativo por plataforma e
> binário cru publicados a partir da `0.7.0` (o binário cru saiu na `0.8.0`)
> ([ADR-0044](docs/adr/0044-empacotamento-e-release.md)). Dívida de
> verificação registrada por fase — ver [docs/roadmap.md](docs/roadmap.md).

## [Não lançado]

### Mudado

- **Paleta de grupos: dez cores, tom 400 do Material Design**
  ([ADR-0130](docs/adr/0130-paleta-de-grupos-material-400.md)): vermelho,
  laranja, amarelo, verde, verde-azulado, ciano, azul, indigo, roxo e rosa. O
  editor de grupo mostra os dez numa fileira só (`[appearance.group_editor]
  width` 286 → 380, piso do layout). Sessões salvas continuam valendo; um tema
  do usuário com seis entradas completa o resto com a paleta padrão. Aval
  visual do dono pendente.
- **Grupo colapsado: o ícone de cada aba é um botão quadrado**
  ([ADR-0129](docs/adr/0129-icone-da-aba-colapsada-como-botao.md)), de 30px
  como o "+" do grupo, com hover e pressionado. Clicar nele ativa a aba e
  expande o grupo; clique direito abre o menu do grupo. Os botões ficam
  encostados, sem gap, e a folga até a borda da pílula é de 2px. A pílula fica mais
  larga. Aval visual do dono pendente.
- **Grupo colapsado mostra um ícone de monitor por aba, no lugar do ponto**
  ([ADR-0128](docs/adr/0128-icone-por-aba-no-grupo-colapsado.md)): `monitor`
  para a aba comum, `monitor-dot` (na cor do indicador) com atividade ou
  campainha e `monitor-smartphone` quando um celular do acesso remoto vê a aba,
  que vence o indicador e usa o Acento do botão de aparelhos conectados. O hover
  no ícone mostra o título da aba. A pílula não muda de largura ao trocar de
  ícone. Aval visual do dono pendente.
- **Dependências:** `russh` 0.65.4 → 0.67.1 (as features que a 0.65 trazia
  sempre ligadas, como ECDSA e chave com passphrase, agora são listadas uma a
  uma em `porecatu-ssh`; [ADR-0072](docs/adr/0072-cliente-ssh-embutido.md)),
  `rustls` 0.23.46 → 0.23.49, `tokio` 1.54.1 → 1.55.0, `fontconfig-parser`
  0.5.8 → 0.5.9, `sysinfo` 0.40.4 → 0.40.5, `winreg` 0.10.1 → 0.56.0 e
  `x11rb` 0.13.2 → 0.14.0,
  e `notify` 9.0.0 → 9.0.1. Com o `russh` 0.67, os grupos
  Diffie-Hellman 15 a 18 deixam de ser oferecidos ao servidor SSH.
- **Fonte da interface lida do sistema** ([ADR-0123](docs/adr/0123-fonte-de-interface-lida-do-sistema.md)).
  O texto da barra de abas (rótulo, nome do grupo, renomear) tem o tamanho da
  fonte de interface do sistema, não mais um valor fixo por plataforma: no
  Windows, a fonte de mensagem vezes "Tamanho do texto"; no macOS, o tamanho da
  fonte do sistema; no Linux, o do ambiente gráfico (GNOME, com "Texto grande"
  no Wayland, KDE, XFCE, MATE ou o `settings.ini` do GTK). No Linux a família da
  interface também passa a ser a do ambiente gráfico, e não mais sempre a
  `sans-serif` do fontconfig.

### Corrigido

- **O app morria sozinho no Wayland sob saída intensa.** O `winit` 0.30.13
  tratava `WouldBlock` do `flush` da conexão como erro fatal (socket cheio
  porque o compositor ainda não leu tudo) e o event loop saía com
  `ExitFailure(1)`: com quatro painéis inundando a tela (`seq 25000000`), num
  KWin virtual, o Porecatu morria em 3 de 3 tentativas. O `vendor/winit`
  ganhou o conserto (só erro de verdade encerra o loop), e as 20 rodadas
  seguintes, com a mesma carga, não perderam o processo nenhuma vez.

- **Contagem de linhas descartadas do histórico com `CSI n S`.** Um lote de
  4096 bytes de `ESC [ n S` empurra bem mais linhas ao histórico do que a
  folga interna comporta, e o motor perdia as excedentes sem contá-las, então
  o índice absoluto das linhas do histórico (o que o celular usa para paginar)
  ficava atrás do real. O lote agora é partido em pedaços que nunca passam da
  folga; o parser guarda estado entre chamadas, então a saída não muda.
- **Fonte do chrome no Linux** ([ADR-0084](docs/adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md)).
  O texto da interface (abas, barra de status, menus, tela de configurações)
  saía com espaços e dígitos enormes e os títulos numa fonte serifada. A
  família `sans-serif` era resolvida pelo `fontdb`, que fica com a última regra
  do fontconfig, e no Debian 13 ela nomeia uma fonte que não está instalada; o
  texto caía então na cadeia de fallback do terminal, e espaço e dígito saíam
  da Noto Color Emoji. Agora vale a primeira família instalada da ordem do
  fontconfig, a mesma do `fc-match sans-serif`.

- **Realce de hover preso num botão da barra** quando o cursor saía da janela
  direto de cima dele (o "x" de fechar, encostado no canto) ou quando a janela
  era minimizada. A janela agora esquece o cursor ao perdê-lo. Todas as
  plataformas.

- **Cursor vazado invisível** (RF-5.24, janela sem foco, e painel sem foco do
  [ADR-0053](docs/adr/0053-paineis-divididos.md)). O contorno de um retângulo
  de cantos retos nunca era pintado, e a espessura usada era a do cursor
  `beam` (7 px), que enchia a célula. O contorno agora é o de 1 px da
  especificação, por dentro da célula. Todas as plataformas.

## [0.10.2] - 2026-12-01

Linux de primeira classe (GPU, clipboard no X11 e no Wayland, janela com `app_id`, `.deb` com as bibliotecas certas, árvore de processos), botões de rolagem na barra de abas cheia, item "Renomear aba" no menu da aba, hover e clique padronizados nos botões e várias correções de rolagem da barra de abas e da busca. Substitui a 0.10.1, retirada.

### Adicionado

- **Item "Renomear aba" no menu de contexto da aba.** Abre o renomear em linha
  da aba clicada. Na aba fixada o item fica esmaecido, pois ela não tem rótulo
  onde editar ([ADR-0087](docs/adr/0087-zona-de-abas-fixadas-na-barra.md) §6).
  Texto nos cinco idiomas.

- **Hover e clique padronizados nos botões** da tela de configurações e dos
  diálogos da janela principal ([ADR-0081](docs/adr/0081-disparo-no-release-para-botoes-e-itens.md)):
  hover na cor do estilo e, armado pelo press com o cursor ainda sobre o botão,
  um passo de brilho acima. Os botões de ícone da tela de configurações viram um
  só desenho e um só retângulo de 25×25.

- **Botões de rolagem na barra de abas cheia**
  ([ADR-0118](docs/adr/0118-botoes-de-rolagem-da-barra-de-abas-cheia.md), revê o
  [ADR-0084](docs/adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md) §1).
  Quando as abas não cabem, dois botões retangulares e estreitos, de cima a
  baixo da barra, sem raio nem borda, com chevrons do tamanho do "+" e hover e
  pressionado, rolam a trilha para cada lado; o botão da ponta em que a trilha
  já está fica apagado. A roda do mouse segue rolando. Sem acessibilidade
  própria ainda. Aval visual do dono pendente.

- **Aviso de janela que abriu opaca**
  ([ADR-0120](docs/adr/0120-aceleracao-de-gpu-no-linux-display-handle-e-preferencia-de-energia.md)).
  Com `[appearance.window] opacity` abaixo de 1.0 (ou fundo do terminal
  translúcido sem imagem da janela) num backend que não compõe com o desktop,
  hoje o GL do `wgpu` no Linux, a janela abre opaca e o app agora avisa, uma
  vez por processo, em vez de ignorar a opção em silêncio. Textos em todos os
  idiomas. Não troca de backend.

### Corrigido

- **Copiar e colar no Linux (X11)** ([ADR-0013](docs/adr/0013-mouse-selecao-e-clipboard.md)).
  Sem gerenciador de clipboard, o texto copiado sumia no instante seguinte,
  porque o `Clipboard` do `arboard` era solto no fim de cada cópia e levava a
  seleção junto. Agora um único `Clipboard` vive pelo processo todo, em Unix
  fora do macOS. Windows e macOS não mudam. O conteúdo ainda some quando o
  Porecatu fecha, a menos que haja um gerenciador de clipboard.

- **Aceleração de GPU no Linux** ([ADR-0120](docs/adr/0120-aceleracao-de-gpu-no-linux-display-handle-e-preferencia-de-energia.md)).
  Em máquina cuja GPU só fala GL (Intel Haswell, por exemplo) o render caía no
  Lavapipe (Vulkan em CPU), com ~200% de CPU em repouso. A `Instance` agora
  nasce com o display handle da janela e o adaptador é pedido com
  `PowerPreference::LowPower`, o que põe a GPU integrada na frente da CPU.
  Medido em instância de teste isolada: ~5% de CPU. Só fora do Windows; o
  fallback de software e o aviso do RF-11.26 seguem como antes.

- **Gráficos de braille do `btop` dançando para os lados** com fonte de
  terminal sem braille (como a `Google Sans Code`). Desde o
  [ADR-0116](docs/adr/0116-glyph-de-fallback-encaixado-pela-tinta.md), o glyph
  de fallback que saía da célula por um fio de antialias era recentrado, e
  só os padrões com a coluna direita de pontos andavam ~1 px. Agora a tinta é
  empurrada para dentro pelo excesso, e o transbordo e a escala têm a folga da
  medição.

- **Clipboard nativo no Wayland** ([ADR-0122](docs/adr/0122-clipboard-no-wayland-pelo-data-control.md)).
  Num Wayland sem Xwayland, copiar e colar estavam mortos no terminal e nos
  campos, porque o `arboard` era compilado só com X11. A feature
  `wayland-data-control` dá o clipboard nativo nos compositores com o protocolo
  data-control e cai no X11 onde ele falta (GNOME), como antes.

- **`.deb` declara as bibliotecas que o app carrega por `dlopen`.** O
  `depends = "$auto"` gerava só `libc6`, e num sistema mínimo o pacote
  instalava mas o app não abria. Agora `Depends` traz o que o X11 exige e um
  backend de GPU (`libegl1 | libvulkan1`), e `Recommends` o Wayland e o outro
  backend.

- **Janela com `app_id` e `WM_CLASS` `porecatu` no Linux.** No Wayland o
  `app_id` saía vazio, e o compositor e a dock não associavam a janela ao
  `porecatu.desktop`. O `.desktop` ganhou `StartupWMClass=porecatu`.

- **Árvore de processos da aba fora do Windows**
  ([ADR-0121](docs/adr/0121-arvore-de-processo-no-unix-pela-varredura.md)).
  `process_count` devolvia sempre 1 e `kill_tree` não fazia nada: fechar uma
  aba com jobs em segundo plano não pedia confirmação, e o processo de
  `nohup … & disown` sobrevivia. Agora a varredura é a mesma do gerenciador de
  tarefas, a árvore morre antes da raiz, e fechar a última aba espera a árvore
  morrer.

- **Gerenciador de tarefas no Linux não conta threads como processos.** O
  `sysinfo` lista cada thread como processo, o que multiplicava CPU e memória
  pelo número de threads (mais de 200% de CPU e dezenas de GB numa máquina de
  16 GB).

- **Rolar o scrollback por tecla ou roda pede redesenho.**
  `Shift+PageUp`/`Home`/`End` e a roda do mouse só mudavam o motor, e a vista
  só aparecia no próximo evento que redesenhasse.

- **Busca leva a vista à primeira ocorrência ao digitar**
  (PRD-011). Antes só `search.next` rolava, e a ocorrência fora da vista ficava
  escondida com o contador mostrando 1/N.

- **A aba ativa volta à vista da trilha** (RF-1.18) quando a aba nova nasce na
  borda da vista, quando a janela restaurada é redimensionada (gerenciadores de
  janela em mosaico) e quando um grupo é criado ou renomeado pelo gesto local.

- **Painel restaurado com diretório sumido registra onde abriu** (RF-3.10). A
  barra de status e a branch do Git mostravam o diretório apagado até chegar um
  OSC 7, que sem integração de shell nunca chega.

### Mudado

- **Texto da barra de abas com o tamanho da fonte do sistema**
  ([ADR-0119](docs/adr/0119-tamanho-da-fonte-da-barra-de-abas-segue-o-sistema.md), revê
  o tamanho do [ADR-0065](docs/adr/0065-fonte-unica-para-terminal-e-chrome.md)).
  Rótulo da aba, nome do grupo e campo de renomear deixam de seguir
  `[terminal.font] size`: 12 px no Windows, 13 px no macOS e 13,33 px nas demais.

- **Dependências:** `russh` 0.65.4 e `notify` 9.0.0.

## [0.10.1] - 2026-11-26 [YANKED]

> Tag e release retiradas em 2026-12-01; todo o conteúdo abaixo segue
> publicado na [0.10.2](#0102---2026-12-01).

Copiar, recortar e colar nos campos de texto, símbolos de fallback e Iosevka corrigidos, protocolo 0.7 do acesso remoto e a janela sem aba ativa com imagem de fundo e gerenciador. Substitui a 0.10.0, retirada.

### Mudado

- **Protocolo 0.7**: o host aceita `new-tab` com `group: null`
  ([ADR-0114](docs/adr/0114-nova-aba-solta-pelo-celular.md)) e cria uma aba
  **solta**, no fim da trilha, sem olhar a aba ativa, pelo caminho do "+" do
  fim da trilha. Antes, a aba pedida sem grupo entrava no grupo da aba ativa.
  O `rev` do [porecatu-protocol](https://github.com/porecatu/protocol) sobe
  para `76174da` (o mesmo do Relay e do app Remote) e o `bytes` exato do
  `porecatu-remote`, para `=1.12.2`. Um app 0.6 não conversa com este host.
- **Protocolo 0.6**: o host fala a especificação 0.6 do
  [porecatu-protocol](https://github.com/porecatu/protocol) (`rev` `a52fbb1`,
  o mesmo do Relay e do app Remote): entram `list-sessions`, `sessions`, a
  ação `restore-session` e os erros `unknown-session` e `session-unreadable`.
  O fio continua `[0, 1]` e não distingue a 0.5 da 0.6: um app 0.5 não
  conversa com este host.
- **O celular não muda mais a aba ativa do desktop**
  ([ADR-0111](docs/adr/0111-o-celular-nao-muda-a-aba-ativa-do-desktop.md), que
  substitui o [ADR-0109](docs/adr/0109-o-celular-muda-a-aba-ativa-do-desktop.md)):
  abrir uma aba no celular, criar uma aba, expandir um grupo, mover uma aba ou
  um grupo para outra janela e iniciar um painel deixam a aba ativa como
  estava. Só fechar, mover ou colapsar o grupo da própria aba ativa a troca,
  pela escada de foco. O gerenciador de tarefas não fecha por causa do
  celular. Expandir pelo celular não apaga os indicadores de nenhuma aba.
- **Protocolo 0.5**: o host fala a especificação 0.5 do
  [porecatu-protocol](https://github.com/porecatu/protocol) (`rev` `4ce7e4f`,
  o mesmo do Relay e do app Remote): sai a ação `activate-tab`, entra a
  mensagem `view-tab`. O fio continua `[0, 1]` e não distingue a 0.4 da 0.5:
  um app 0.4 não conversa com este host.

### Adicionado

- **Restaurar sessão nomeada pelo celular**
  ([ADR-0113](docs/adr/0113-restaurar-sessao-nomeada-pelo-celular.md), PRD-025
  RF-25.31): o celular lista as sessões salvas e restaura uma, pelo mesmo
  caminho do botão de sessões. Com `[session] restore_named_in_current_window
  = false`, abre uma janela nova **sem foco** (no Windows,
  `SW_SHOWNOACTIVATE`) e no fim da ordem de foco; com `true`, acrescenta à
  janela que o celular escolher, **sem ativar** a aba da sessão e **sem
  fechar** o terminal parado. A falha de leitura vai ao celular, sem aviso no
  desktop.
- **Indicador de aba vista pelo celular**
  ([ADR-0112](docs/adr/0112-indicador-de-aba-vista-pelo-celular.md), PRD-025
  RF-25.30): a aba que um celular conectado está vendo mostra o ícone de
  celular em Acento à esquerda do "x" (no lugar dele com
  `show_close_button = "never"`, sem se mover com `"hover"`); na aba fixada,
  um ponto no canto inferior direito. Tooltip com os aparelhos e estado na
  árvore de acessibilidade. Nenhum valor novo de aparência; aval visual
  pendente.
- **Menu de clique direito nos campos de texto**
  ([ADR-0115](docs/adr/0115-copiar-recortar-e-colar-nos-campos-de-texto.md),
  PRD-010 RF-10.31): Recortar, Copiar, Colar e Selecionar tudo em todo campo
  — rename da aba, editor de grupo, popover de sessões, busca, diálogo de
  senha, tela de configurações e editor de perfil. Recortar e Copiar
  esmaecidos sem seleção e sempre no campo mascarado. Nenhum valor novo de
  aparência; aval visual pendente.

### Corrigido

- **Janela sem aba ativa perdia a imagem de fundo e o gerenciador de tarefas**:
  com todas as abas em grupos e todos os grupos colapsados, o painel central
  some (como sempre), mas a imagem de fundo da janela sumia junto e o
  gerenciador de tarefas, aberto pelo botão do app, ficava invisível. Os dois
  eram pintados só quando havia aba ativa. Agora a imagem cobre a janela e o
  gerenciador aparece normalmente; expandir um grupo volta ao terminal.
- **Símbolos de fallback pequenos demais no terminal**
  ([ADR-0116](docs/adr/0116-glyph-de-fallback-encaixado-pela-tinta.md)):
  um símbolo que a fonte do terminal não tem, e que vem de outra fonte do
  sistema, era encolhido pela largura de avanço dessa fonte, que é bem maior
  que o desenho. Com isso, `⏵⏵` quase sumia e `⚠` saía com menos da metade
  da altura do texto. Agora o símbolo encolhe só o que o desenho pede e, se a
  célula seguinte está vazia, pode ocupá-la também. As colunas não mudam.
- **Símbolos pequenos e caracteres largos na fonte embutida**
  ([ADR-0117](docs/adr/0117-recorte-da-iosevka-sem-largos-e-espremidos.md)):
  a Iosevka Fixed desenhava `⚠` e `⏴⏵⏶⏷` bem menores que o texto, e
  `✅`, `⭐`, `⚡` e outros 21 caracteres de largura dupla numa célula só,
  ao lado de uma célula vazia. Esses 29 saem do recorte da fonte e vêm da
  fonte de símbolos ou de emoji do sistema.
- **Copiar, recortar e colar nos campos de texto**
  ([ADR-0115](docs/adr/0115-copiar-recortar-e-colar-nos-campos-de-texto.md),
  PRD-010 RF-10.26 a RF-10.30): `Ctrl+C`, `Ctrl+X` e `Ctrl+V` não faziam nada
  nos campos do app. Agora funcionam, junto com `Ctrl+Shift+C`/`V`,
  `Ctrl+Insert`, `Shift+Insert` e `Shift+Delete` (`Cmd+C`/`X`/`V` no macOS).
  Colar texto de várias linhas troca cada quebra e cada `Tab` por um espaço.
  Na barra de busca, `Ctrl+C` interrompia o programa em execução e
  `Ctrl+Shift+V` colava no terminal: as duas teclas agora são do campo. O
  campo mascarado continua só colando.

## [0.10.0] - 2026-11-18 [YANKED]

> Tag e release retiradas em 2026-11-26; todo o conteúdo abaixo segue
> publicado na [0.10.1](#0101---2026-11-26-yanked), por sua vez incluída na
> [0.10.2](#0102---2026-12-01).

Acesso remoto: operar a sessão viva pelo celular, por um relay seu. Desligado por padrão. Substitui a 0.9.11, retirada.

### Adicionado

- **Acesso remoto**
  ([PRD-025](docs/prd/prd-025-acesso-remoto.md),
  [ADR-0103](docs/adr/0103-acesso-remoto-tres-partes-e-protocolo-externo.md) a
  [ADR-0109](docs/adr/0109-o-celular-muda-a-aba-ativa-do-desktop.md),
  [guia](docs/guia-do-usuario.md#acesso-remoto)): este processo passa a ser o
  **host** de uma sessão que o app [Porecatu Remote](https://github.com/porecatu/remote)
  alcança por um [Porecatu Relay](https://github.com/porecatu/relay) que você
  hospeda. O relay é cego: o conteúdo viaja cifrado de ponta a ponta. O celular
  vê todas as janelas, abas, grupos e painéis, acompanha a grade ao vivo com o
  tema do desktop e o histórico sob demanda, digita (pelo mesmo codificador do
  teclado local, nunca por atalho), cria, fecha, renomeia, ativa e organiza
  abas e grupos, e move abas e grupos entre janelas. O tamanho do terminal é
  sempre o do desktop. Fechar com processo rodando pede a confirmação **no
  celular**, nunca num diálogo do desktop, e a última aba da última janela não
  fecha pelo celular. **Nada disto foi visto rodando** com o app real nem com um
  relay real; só testes automatizados (ver o [roadmap](docs/roadmap.md)).
- **Configuração**: seção `[remote]` com `enabled` (default `false`) e
  `relay_url`, as duas vigentes na hora, e `[appearance.remote] qr_size`
  (208). Cores novas dos temas, `qr_dark` e `qr_light` (o QR é sempre escuro
  sobre claro). O **token do relay** nunca vai para o arquivo: fica no cofre do
  sistema.
- **Grupo "Acesso remoto" na tela de configurações**: alternância, endereço do
  relay, token mascarado (com "Apagar"), estado da conexão, **QR de
  pareamento** (uso único, 5 minutos), diálogo de pareamento com a impressão
  digital do aparelho (120 s), lista de aparelhos pareados, revogar e recriar
  a identidade.
- **Botão de aparelhos conectados** na zona fixa da barra de abas, em toda
  janela, enquanto houver celular conectado, com selo de contagem, tooltip e
  popover (Desconectar, Desconectar todos, abrir as configurações). **Não há
  chave para escondê-lo.** Cada nova conexão gera um aviso. Ícone Lucide
  `smartphone`.
- **Ações** `remote.toggle`, `remote.pair` e `remote.disconnect_all`, sem
  atalho padrão.
- **Crate `porecatu-remote`**: folha, com `tokio` e `keyring` próprios e um
  runtime criado só com o recurso ligado. A conexão ao relay confia nos
  certificados do **sistema operacional**.
- **`porecatu-term`**: `Terminal::snapshot_live_into`, `history_into`,
  `grid_size()` e o contador `ScrollbackInfo { history, dropped }`.
- **Protocolo**: este release fala a **especificação 0.4** do
  [porecatu-protocol](https://github.com/porecatu/protocol), versão de fio
  `[0, 1]` (ainda não congelada), com o crate `porecatu-protocol` 0.1.0 por
  `git` + `rev` (`0909e7c`, o merge da 0.4 na `main` do protocolo, o mesmo
  commit que o Relay usa). O app Remote já fala a 0.4 e manda `activate-tab`.

### Alterado

- `tokio` fica pinado em `=1.54.1` em `porecatu-ssh` e `porecatu-remote`
  (dois caminhos em `cargo tree -i tokio`, uma versão); `keyring` `=4.2.0`
  nos dois módulos `vault`. O [ADR-0104](docs/adr/0104-crate-porecatu-remote.md)
  revê, em parte, o ADR-0007, o ADR-0072 e o ADR-0073.
- O gerenciador de tarefas aberto numa janela volta ao terminal também quando
  o celular ativa ou cria uma aba nela
  ([ADR-0109](docs/adr/0109-o-celular-muda-a-aba-ativa-do-desktop.md)).

## [0.9.11] - 2026-11-12 [YANKED]

> Tag e release retiradas em 2026-11-18; todo o conteúdo abaixo segue
> publicado na [0.10.0](#0100---2026-11-18-yanked), por sua vez incluída na
> [0.10.1](#0101---2026-11-26-yanked) e, depois, na
> [0.10.2](#0102---2026-12-01).

Gerenciador de tarefas na janela (botão do app), com gráficos de CPU, memória e disco e a lista de processos. Substitui a 0.9.10, retirada.

### Adicionado

- **Gerenciador de tarefas**
  ([PRD-024](docs/prd/prd-024-gerenciador-de-tarefas.md),
  [ADR-0093](docs/adr/0093-medicao-de-processos-do-gerenciador.md) a
  [ADR-0096](docs/adr/0096-anatomia-do-gerenciador-de-tarefas.md)): o botão do
  app, que não tinha ação, passa a alternar a janela entre o terminal e um
  gerenciador de tarefas que ocupa a área de conteúdo. À esquerda, três
  gráficos de linha (CPU, memória e disco, com a soma dos processos **desta
  janela**), desenhados da direita para a esquerda; à direita, a lista dos
  processos da janela, agrupada por aba e em árvore. Duplo clique ou `Enter`
  vai para a aba do processo; o menu da linha encerra um processo e a árvore
  dele, com confirmação (o shell raiz do painel não pode ser encerrado por
  ali). A medição é de 1 Hz numa thread e só acontece com algum gerenciador
  aberto. Ação nova `task_manager.toggle`, sem atalho padrão; chave nova
  `[task_manager] history_seconds` (default 60, de 30 a 600, vale na hora),
  também no grupo novo "Gerenciador de tarefas" da tela de configurações.
  Rede e GPU ficam fora.
- **Polilinha e área no render**
  ([ADR-0094](docs/adr/0094-polilinha-e-area-no-render.md)): duas primitivas
  genéricas novas, `Polyline` e `Area`, com antisserrilhado por SDF de
  segmento e área sem costura entre faixas.

### Alterado

- O nó de acessibilidade do botão do app passa de "Menu do aplicativo" a
  "Gerenciador de tarefas", alternável.
- Em Linux e macOS, a varredura da árvore de processos de um painel
  (`descendants_of`) passa a existir também, usada só pelo gerenciador; o
  fechamento de aba nessas plataformas não muda.

### Corrigido

- **Gerenciador de tarefas — gráficos e lista**
  ([ADR-0099](docs/adr/0099-ajustes-de-escala-e-lista-do-gerenciador.md)): as
  linhas entram pela borda esquerda do gráfico em vez de começar uma amostra
  depois dela, a escala automática de memória e disco arredonda 1,2x o maior
  valor visível (a linha não cobre mais o rótulo do topo) e as linhas da
  lista ficam a `row_padding_x` das réguas do cabeçalho e do rodapé.
- **Gerenciador de tarefas — amostragem sob carga**
  ([ADR-0100](docs/adr/0100-amostragem-do-gerenciador-sob-carga.md)): a CPU
  sai do tempo acumulado do processo, calculado pelo amostrador; a varredura
  roda em duas passadas; o relógio do tick é ancorado no prazo vencido; um
  amostrador lento deixa de ser dado por perdido e o limiar de lacuna do
  gráfico sobe de 1,5 s para 3,5 s.

### Dependências

- `russh` 0.65.0 → 0.65.1 e `unicode-script` 0.5.8 → 0.5.9.
- `russh` 0.65.1 → 0.65.2 (traz o `rsa` 0.10.0 estável, a versão corrigida do RUSTSEC-2023-0071), `tokio-tungstenite` 0.29.0 → 0.30.0, `qrcode` 0.14.1 → 0.15.0, `sysinfo` 0.40.3 → 0.40.4 e `pollster` 1.0.1 → 1.0.3.

## [0.9.10] - 2026-11-07 [YANKED]

> Tag e release retiradas em 2026-11-12; todo o conteúdo abaixo segue
> publicado na [0.9.11](#0911---2026-11-12-yanked), por sua vez incluída na
> [0.10.0](#0100---2026-11-18-yanked), na
> [0.10.1](#0101---2026-11-26-yanked) e, depois, na
> [0.10.2](#0102---2026-12-01).

Abas e grupos que mudam de janela com o processo vivo (por arraste ou pelo popover "Mover para janela…") e restauração de sessão nomeada na janela atual. Substitui a 0.9.9, retirada.

### Adicionado

- **Abas e grupos entre janelas**
  ([PRD-022](docs/prd/prd-022-abas-e-grupos-entre-janelas.md),
  [ADR-0090](docs/adr/0090-transferencia-de-abas-entre-janelas.md),
  [ADR-0091](docs/adr/0091-arraste-entre-janelas.md)): uma aba, uma seleção de
  abas, um grupo inteiro ou uma aba fixada mudam de janela **com o processo
  vivo** — nada é reiniciado, a saída e o scrollback vêm junto, e uma aba SSH
  continua na mesma conexão, sem reautenticar. Arrasta-se para a barra de
  outra janela, onde o fantasma, o vão e o realce aparecem como na de origem
  (a de origem mostra o buraco), ou **para fora de toda janela**, o que cria
  uma janela nova com o ponto agarrado sob o cursor. Soltar no corpo de uma
  janela cancela, `Esc` e perder o foco cancelam, e a janela que fica vazia
  fecha sem diálogo. Arrastar uma aba selecionada leva **toda a seleção**,
  também dentro da mesma janela. Sem mouse, o item **Mover para janela…** dos
  menus de aba e de grupo e do editor de grupo abre um popover com as outras
  janelas (inclusive as minimizadas) e "Nova janela"; as ações
  `tab.move_to_window` e `group.move_to_window` o abrem por tecla e **não têm
  atalho padrão**. No Wayland o arraste não atravessa janelas, e o popover é
  o caminho. Nenhum valor visual novo; aval visual do dono pendente.
- **Restaurar sessão nomeada na janela atual**
  ([PRD-023](docs/prd/prd-023-restaurar-sessao-nomeada-na-janela-atual.md),
  [ADR-0092](docs/adr/0092-restauracao-nomeada-na-janela-atual.md)): opção
  `[session] restore_named_in_current_window`, **desligada por padrão** (com
  ela desligada nada muda: restaurar abre uma janela nova). Ligada, escolher
  uma sessão no popover de sessões **acrescenta** os grupos e as abas dela ao
  fim da trilha da janela atual e ativa a aba que era ativa na sessão, sem
  fechar, mover ou reiniciar nada do que já estava aberto, sem mexer nas
  fixadas nem na geometria da janela. Grupos de mesmo nome não se fundem. A
  opção aparece no grupo Sessão da tela de configurações e vale na hora, sem
  o aviso de "reinicie" — é a primeira chave de `[session]` que dispensa
  reinício.

### Alterado

- **Clique numa aba já selecionada**: a seleção passa a ser limpa ao
  **soltar** o botão, e não ao apertá-lo, para o arraste da seleção poder
  começar (RF-22.18). O resultado de um clique sem arraste é o mesmo.
- **Editor de grupo** com uma linha a mais, **Mover para janela…**, depois de
  "Fechar grupo": o popover fica uma linha mais alto.

### Corrigido

- **Fixar aba arrastando com o botão do app oculto**
  ([ADR-0089](docs/adr/0089-ranhura-de-soltura-com-o-botao-do-app-oculto.md)):
  com `show_app_menu_button = false` e nada fixado, não havia onde soltar a
  aba. Durante o arraste, a fileira vazia ganha uma ranhura de soltura com as
  medidas da caixa do botão; em repouso a barra não muda.

## [0.9.9] - 2026-11-06 [YANKED]

> Tag e release retiradas em 2026-11-07; todo o conteúdo abaixo segue
> publicado na [0.9.10](#0910---2026-11-07-yanked), por sua vez incluída na
> [0.9.11](#0911---2026-11-12-yanked) e, depois, na
> [0.10.0](#0100---2026-11-18-yanked), na [0.10.1](#0101---2026-11-26-yanked) e, depois,
> na [0.10.2](#0102---2026-12-01).

Abas fixadas (apps que abrem junto com o Porecatu), relógio do sistema na barra de status em tela cheia e botão de menu do app sem fundo nem borda.

### Adicionado

- **Relógio na barra de status em tela cheia**
  ([especificação §2.8](docs/design/especificacao-visual.md)): a hora local
  (`HH:MM`, 24 h) aparece à direita do nome do sistema, no fim da barra, só
  enquanto a janela está em tela cheia — onde a barra de título, e com ela o
  relógio do sistema, some. Repinta uma vez por minuto
  (`ControlFlow::WaitUntil`, sem thread). `chrono` (feature `clock`) entra como
  dependência direta de `porecatu-ui`; já estava na árvore via `russh-util`.
- **Abas fixadas** ([PRD-021](docs/prd/prd-021-abas-fixadas.md),
  [ADR-0086](docs/adr/0086-abas-fixadas-modelo-arquivo-e-ciclo-de-vida.md),
  [ADR-0087](docs/adr/0087-zona-de-abas-fixadas-na-barra.md),
  [ADR-0088](docs/adr/0088-icone-da-aba-fixada.md)): os apps que abrem junto
  com o Porecatu. A aba fixada vira uma caixa quadrada, sem rótulo, com ícone,
  numa zona logo à direita do botão do app que não rola, fora de todo grupo.
  Fixa-se pelo item **Fixar aba** do menu de contexto, pela ação
  `tab.toggle_pin` (sem atalho padrão) ou arrastando a aba para a zona;
  desafixa-se pelo mesmo caminho, sem reiniciar o processo. A lista vive em
  `pinned.json`, ao lado do `session.json`, gravada só por gesto, e abre uma
  vez por execução, na primeira janela, independentemente da sessão — com
  `lazy_restore` ligado ela sobe mesmo assim, e o `.porecatu` do diretório
  roda sem exigir `trusted_paths` (a fixada SSH volta não iniciada). Fechar a
  fixada a desafixa, sempre com confirmação; `exit` e fechar a janela não. O
  ícone sai da seção nova `[icon]` do `.porecatu`, senão de um `icon.png` no
  diretório, senão é o `app-window` do Lucide, decodificado numa thread. Tooltip com o
  título, ponto de atividade na caixa e nó de acessibilidade. Quem não fixa
  nada não vê nenhum pixel novo. Aval visual do dono pendente.

### Alterado

- **Ícone da aba fixada sem ícone próprio**: no lugar do ícone do app, a caixa
  desenha o ícone `app-window` do Lucide, na cor de texto do estado da aba. O
  formato do botão não muda.
- **Botão de menu do app sem fundo e sem borda**
  ([ADR-0079](docs/adr/0079-botao-de-menu-do-app.md)): em repouso só o ícone
  aparece; hover e pressionado revelam o fundo, como no botão de configurações.
- **Atividade no ponto da aba do grupo colapsado**
  ([ADR-0085](docs/adr/0085-ponto-por-aba-no-grupo-colapsado-e-margem-do-x.md)):
  o ponto da aba com atividade (ou campainha) ganha a cor do indicador, e o
  ponto agregado à esquerda do nome do grupo saiu.
- **Margem direita do "x" da aba igual à vertical**: 8 px na aba solta (era
  6,5) e 5 px na aba de grupo (era 6,5).

## [0.9.8] - 2026-11-04

Fonte de interface do sistema, barra de abas mais limpa (sem botões de overflow, sem pílula de fundo, pontos de aba no grupo colapsado) e hover no botão de fechar da aba.

### Adicionado

- **Botão de menu do app**
  ([ADR-0079](docs/adr/0079-botao-de-menu-do-app.md)): botão quadrado fixo à
  esquerda da barra de abas, com a caixa de uma aba solta e o ícone do app.
  Hover clareia como a aba ativa, pressionado perde o brilho como ela; ainda
  sem ação. A trilha rolável começa depois dele.
- **Ocultar o botão de menu do app**: `[appearance.tabs] show_app_menu_button`
  (default `true`) e toggle no grupo Aparência da tela de configurações. Oculto,
  o botão não é desenhado nem atingido e a trilha de abas recua até a borda
  (no macOS, até o semáforo).
- **Margem entre o botão de menu do app e a trilha de abas**: com a barra
  cheia, a aba rolada deixa de ser cortada rente ao botão e some 6 px antes
  dele, a mesma margem que o botão tem nos outros cantos. Em repouso nada
  muda, e com o botão oculto a trilha segue como antes.
- **Botão de menu do app com a aparência da aba ativa**: fundo, borda, hover e
  pressionado idênticos aos da aba ativa (dimensões mantidas). Substitui o tint
  roxo fixo `#A78BFA`, que foi removido junto com as constantes dele.
- **Editor de perfil em janela própria**
  ([ADR-0080](docs/adr/0080-editor-de-perfil-em-janela-propria.md)): o
  formulário do perfil abre numa janela do SO filha e modal da tela de
  configurações, com os campos em coluna (rótulo acima, campo na largura da
  janela, nota de erro abaixo) e o rodapé Cancelar/OK. Trabalha numa cópia: OK
  valida e leva o perfil às alterações pendentes **sem gravar** (o Salvar é o da
  tela) e, com problema, não fecha e leva o foco ao primeiro campo inválido;
  Cancelar, `Esc` e o botão de fechar descartam. Um perfil inválido deixa de
  entrar na lista pela tela. O cabeçalho só tem o botão de fechar. Nome,
  identificador e badge dividem uma linha, e host e porta outra. Num perfil SSH
  com cofre do sistema, **Esquecer senha** e **Esquecer passphrase** ficam no
  rodapé, à esquerda, e desabilitados quando não há segredo guardado para o
  perfil.
- **Lápis na linha do perfil**: botão de editar à esquerda do ✕ (ícone `pencil`
  do Lucide, `icon::PENCIL`). Lápis, duplo clique na linha e `Enter` com a linha
  escolhida abrem o editor; o clique simples só escolhe. **+ Perfil local** e
  **+ Perfil SSH** abrem o editor com um perfil novo, sem criar nada antes do OK.
- **Tamanho da janela do editor**: `[appearance.settings] profile_window_width`
  (560), `profile_window_height` (398), `profile_min_width` (420) e
  `profile_min_height` (360); valem na próxima abertura do editor.
- **Hover e pressionado no botão de fechar da aba**
  ([ADR-0084](docs/adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md)): o
  "x" revela um quadrado arredondado de 24 px, com as cores do "+", e fecha no
  release como antes. É menor que o do "+" para caber na aba de um grupo.
- **Pontos de aba no grupo colapsado**: um ponto por aba escondida, à direita
  do nome do grupo, com 8 px até o nome e 8 px até a borda.
- **Fonte de interface do sistema** (Segoe UI no Windows, Helvetica Neue no
  macOS): rótulos de aba e de grupo, menus, popovers, tooltip, diálogos,
  avisos, barra de status e telas de configurações e de edição de perfil. O
  terminal, os badges, os chips de atalho, o campo da busca e o campo de senha
  seguem na Iosevka Fixed. O texto é centrado na vertical pela altura de
  versal da fonte.

### Alterado

- **A seção "Perfil escolhido" sai do grupo "Perfis"**: o formulário do perfil
  deixa o painel (ADR-0080). A linha da lista passa à ordem badge, nome,
  sub-linha, ponto de pendente, lápis e ✕, com o ✕ na borda direita; antes o
  badge ficava junto do ✕ e o ponto depois dele. O lápis e o ✕ do perfil reagem
  ao ponteiro só no ícone (sem fundo no hover). **Importar do ~/.ssh/config**
  passa a abrir a lista de marcar abaixo da lista de perfis.
- **Texto de diálogo nunca é cortado com reticências**
  ([ADR-0078](docs/adr/0078-largura-e-quebra-de-texto-do-dialogo.md)): o
  diálogo cresce de 360 até 720 (o dobro do piso), com 20 de margem da janela,
  e o texto que ainda não cabe quebra em linhas e cresce o modal em altura.
  Vale para título, corpo, linhas e nota; o caminho de chave do diálogo de
  senha deixa de ser cortado no meio. As linhas quebradas ficam a
  `appearance.notices.line_height` uma da outra.
- **Barra de abas sem botões de overflow, pílula e bordas**
  ([ADR-0084](docs/adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md)): os
  dois botões de chevron das pontas da trilha saem (a roda do mouse continua
  rolando); o rótulo do grupo é só o nome, sem fundo, borda, chevron nem hover;
  a aba de dentro de um grupo não tem borda; e a aba passa de 229 para 209 px
  (o rótulo, de 180 para 160 px). O nome do grupo e os títulos passam a `SemiBold`.
- **Clique e hover da barra só dentro da trilha**: um clique com o botão direito
  sobre um botão de sessões, configurações ou de janela deixa de abrir o menu de
  uma aba rolada para fora de vista, por baixo dele.
- **Dependências**: `sysinfo` 0.39 para 0.40 (o código de `porecatu-pty` se
  adapta ao `System::new()` falível), `notify` 8.2.1, `accesskit` 0.25.2 e
  `accesskit_winit` 0.34.2, mais as Actions `rust-cache`, `setup-python`,
  `upload-artifact` e `download-artifact` do CI.

### Removido

- **Chaves sem uso**: `[appearance.tabs.overflow] indicator_size` e `edge_inset`,
  `[appearance.groups] label_hover_brightness`, a cor `[tabs]
  overflow_indicator_background` dos temas e as frases `access.tabs_hidden_left`
  e `tabs_hidden_right` dos idiomas. Quem as tinha no `porecatu.toml` vê um
  aviso de chave desconhecida, e nada mais muda.

## [0.9.7] - 2026-10-28

Avisos do app em diálogo modal, botão `+` quadrado e diálogos mais estreitos.

### Alterado

- **Largura dos diálogos** de 760 para 360 (`appearance.dialog.width`); a
  largura é piso, o diálogo cresce se botões ou linhas de dado exigirem.
- Removida a opção `appearance.tabs.show_index` (número da aba) da config e
  da tela de configurações: nunca teve efeito no render. A chave, se estiver
  num `porecatu.toml` antigo, gera o aviso comum de chave desconhecida.
- O botão de nova aba (`+`) vira um botão quadrado de 30×30, sem respiro
  lateral, com cantos arredondados e hover/pressed, como os de sessões e
  configurações; a aba nova abre no release do mouse, não no press, e o botão de fechar da
  aba também.
- O campo "Badge" de um perfil SSH vazio mostra o default `SSH` como
  placeholder.
- Os avisos do app (convite de integração de shell, falha, queda e reconexão
  SSH, código de saída, diretório ou perfil que sumiu, `.porecatu`) deixam de
  ser impressos no terminal e viram um diálogo modal centralizado na janela
  ([ADR-0077](docs/adr/0077-avisos-do-app-em-dialogo-modal.md)). A reconexão SSH
  é um aviso vivo com "Reconectar agora"; o convite de OSC 7 ganha "Copiar
  trecho" e "Não mostrar mais"; "Conectando a…" e "Enter para conectar a…"
  também são modais (este com o botão "Conectar").

## [0.9.6] - 2026-10-27

O app ganha **perfis de aba** e **conexões SSH**: um servidor vira um perfil,
aberto numa aba pelo cliente SSH embutido, com cofre do sistema para os
segredos, reconexão automática e importação do `~/.ssh/config`.

### Adicionado

- **Perfis de aba** ([PRD-007](docs/prd/prd-007-perfis-de-aba.md),
  [ADR-0070](docs/adr/0070-perfis-de-aba.md)): `[profiles]` e
  `[[profiles.list]]` declaram formas de abrir uma aba (programa, argumentos,
  `env`, `cwd`, badge); o `[shell]` segue como o perfil padrão implícito. O
  clique direito num `+` abre o **menu de perfis** (o clique esquerdo não
  mudou), e as ações `profile.open_menu` e `profile.new_tab_1` … `_9`,
  sem tecla de fábrica, o espelham no teclado. O painel grava o perfil na
  sessão, e a restauração, a divisão e a aba nova seguem as regras do ADR.
- **Shells detectados** no menu de perfis (`pwsh`, `powershell`, `cmd`, WSL,
  `/etc/shells`), sob demanda e em thread, desligáveis com
  `[profiles] detect = false`.
- **Badge de perfil na aba**, na cor do grupo, só em aba cujo perfil não é o
  padrão; `show_profile_badge` o esconde.
- **Conexões SSH** ([PRD-020](docs/prd/prd-020-conexoes-ssh.md),
  [ADR-0071](docs/adr/0071-backend-de-terminal.md) a
  [ADR-0076](docs/adr/0076-reconexao-automatica.md)): um perfil `type = "ssh"`
  abre uma aba num servidor pelo cliente SSH embutido (`russh`), com
  autenticação por agente, chave (com ou sem passphrase) e senha; segredos só
  no cofre do sistema, gravados depois de o servidor aceitar; chave do servidor
  conferida no `~/.ssh/known_hosts` do OpenSSH (só acréscimo); dividir um
  painel reaproveita a conexão; uma conexão que cai é refeita em até 5
  tentativas, e a aba restaurada só conecta no clique ou `Enter`. Ações
  `ssh.reconnect` e item **Reconectar** no menu da aba.
- **Grupo "Perfis" na tela de configurações**: lista, formulário, exclusão com
  confirmação (e caixa para apagar o segredo do cofre), botões **Esquecer** e
  **Importar do ~/.ssh/config** (cópia, não vínculo; `Match` recusa o
  arquivo).

### Alterado

- **Largura dos diálogos** de 380 para 760 (`appearance.dialog.width`): o texto
  do diálogo de excluir perfil saía cortado.

## [0.9.5] - 2026-10-22

O app ganha o **efeito acrílico** no fundo do terminal e **temas em arquivos
próprios**. Mais quatro correções de janela e de botões.

### Adicionado

- **Efeito acrílico no fundo do terminal**
  ([PRD-019](docs/prd/prd-019-efeito-acrilico-no-fundo-do-terminal.md),
  [ADR-0068](docs/adr/0068-efeito-acrilico-no-fundo-do-terminal.md)):
  `[terminal.acrylic]` (`enabled`, padrão `false`, e `blur` de 1 a 64 pixels
  lógicos, padrão 24) mostra a imagem de fundo da janela **desfocada** através
  do quadro do terminal, tingida pelo fundo dele em `background_opacity`; fora
  do quadro ela segue nítida, e a imagem do terminal fica nítida por cima. Só
  vale com `[appearance.window] opacity = 1.0` e com imagem de fundo da
  janela; faltando uma condição o app desenha sem o efeito e avisa qual falta.
  Um passe de desfoque novo em `porecatu-render` (gaussiana separável sobre
  cópia reduzida, refeito só quando a imagem, o raio, o tamanho ou a escala
  mudam), `Primitive::BlurredBackdrop` e a regra `acrylic_state` em
  `porecatu-config`. Classe A: vale na hora, sem reiniciar
- **Duas opções na tela de configurações**, no grupo Aparência: efeito acrílico
  e desfoque do acrílico. Sem as duas condições as linhas ficam esmaecidas, com
  uma nota do motivo avaliada sobre os valores ainda não salvos
- Avisos `notice.acrylic.*` e as frases das duas opções nos cinco idiomas

### Alterado

- **Temas em arquivos próprios**
  ([ADR-0067](docs/adr/0067-temas-em-arquivos-proprios.md)): cada tema é um
  arquivo `thm_<nome>.toml` ao lado do `porecatu.toml`, e é o único lugar de
  cor. O app traz dois, `default` (escuro) e `default_light` (claro, novo),
  embutidos e gravados ao lado da config quando ela é criada. `[terminal]
  theme` passa a valer `"default"`. Toda cor do app passou a ser temável
- **`porecatu.toml` reescrito para quem não conhece a arquitetura:** de 1848
  para menos de 500 linhas, comentários curtos em português simples, e as
  dimensões finas numa seção "Avançado" no fim
- **Botões minimizar, maximizar e fechar com fundo translúcido** no hover e
  no pressionado, no tema escuro e no claro: o que está atrás da barra
  continua aparecendo

### Removido

- Os temas `catppuccin-mocha`, `catppuccin-latte`, `gruvbox-dark`,
  `gruvbox-light`, `dracula`, `nord` e `solarized-light`
- Cor no `porecatu.toml` (`[terminal.colors]`, as cores de `[appearance.*]`
  e `[[themes]]`): vira chave ignorada, com um aviso só que diz quantas eram
- O passo "sem tema" de `theme.cycle`: sem tema é o `default`

### Corrigido

- **Botões de janela disparam ao soltar**, não ao apertar, e ganham estado
  pressionado; o terminal e o chrome usam a mesma fonte (`[terminal.font]`)
- **A tela de configurações não fica mais preta ao restaurar o app**
- **A tela de configurações flutua em gerenciador de janelas tiling no X11**

## [0.9.4] - 2026-10-17

O app ganha **ícone novo**, e a tela de configurações passa a ser modal.
Mais correções de zoom e de cursor.

### Alterado

- **Ícone novo:** o P verde com o prompt `>_` em roxo, sobre fundo
  transparente, sem placa. O `.ico` traz os quadros de 16 a 256 px, inclusive
  os de 20, 24 e 40 px que a barra de tarefas do Windows pede, e o PNG vai a
  512 px
- **A tela de configurações é modal e pertence à janela de onde foi aberta**
  ([ADR-0064](docs/adr/0064-janela-de-configuracoes-modal.md)): no Windows,
  não tem mais botão próprio na barra de tarefas, as janelas de terminal ficam
  desabilitadas enquanto ela está aberta, e minimizá-la minimiza as de
  terminal
- **Renomear aba e o editor de grupo abrem com o nome todo selecionado:**
  digitar já substitui o nome

### Corrigido

- **Idas e voltas de zoom não sobrepõem mais as letras:** a célula e o
  alinhamento do avanço mono partem sempre do `letter_spacing` da config, e
  não da correção do tamanho anterior, que se acumulava a cada volta
- **Com o scrollback rolado, o cursor abaixo da vista não é mais desenhado
  sobre a barra de status**

## [0.9.3] - 2026-10-15

Versão de correções: minimizar e restaurar a janela não apaga mais o
terminal, a tela de configurações acompanha os temas claros e a imagem de
fundo da janela deixa de furar até o desktop.

### Corrigido

- **Minimizar e restaurar a janela não apaga mais o terminal.** Com a janela
  maximizada, o Windows relata o tamanho do ícone minimizado (160×28), e o app
  levava todo terminal a uma linha de 19 colunas; o ConPTY guardava essa tela
  e, ao restaurar, sobrava só o fim do prompt, cortado à esquerda, com o
  cursor no topo. O tamanho relatado com a janela minimizada passa a ser
  ignorado, e um tamanho igual ao atual não chega mais ao PTY
- **A janela restaurada não fica mais preta até o mouse passar por cima:** um
  quadro extra é desenhado depois de reconfigurar a surface, e nenhum com a
  janela minimizada
- **A sessão não grava mais a geometria de uma janela minimizada**
  (`(-32000, -32000)` e 160×28), que a reabriria fora da tela ou minúscula:
  vale a última geometria vista com a janela exibida
- **Fechar a última aba visível não fecha mais a janela quando sobram abas
  dentro de um grupo colapsado:** a aba ativa passa a ser uma delas, e o grupo
  se expande (RF-2.17)
- **A tela de configurações acompanha o tema:** o fundo do painel, da linha
  de opção, do chip de atalho e o separador do rodapé eram fixos e escuros, e
  num tema claro só a guia mudava
- **Com imagem de fundo da janela, o fundo translúcido do terminal não fura
  mais até o desktop:** quadro e célula fazem blend sobre a imagem, e o
  resultado não depende mais de a janela ter nascido transparente ou opaca
  ([ADR-0063](docs/adr/0063-imagem-da-janela-sem-furo-ate-o-desktop.md)).
  Pânico passa a ser registrado em `crash.log`, ao lado do `session.json`
- **Em janela transparente, o desktop não aparece mais pelos cantos
  arredondados do quadro do terminal**, com ou sem imagem de fundo da janela.
  O fundo do quadro (`Backdrop` com `REPLACE`) escrevia o retângulo inteiro e
  deixava transparentes os pixels de fora do raio e a faixa antialiasada do
  arco. Um `Backdrop` arredondado passou a ser desenhado em duas passadas
  (apagar com cobertura e somar a cor): igual ao de antes no miolo, intacto
  fora do raio e proporcional na borda. O contorno externo do quadro faz agora
  antialiasing com o que está embaixo

### Adicionado

- **`[appearance.settings]`** `panel_background`, `row_background`,
  `chip_background` e `footer_separator`, com os valores antigos como padrão,
  sobrescritos por `[themes.settings]` nos três temas claros

### Dependências

- Atualizações de patch pelo Dependabot: `serde_json` 1.0.152 e
  `accesskit_winit` 0.34.1

## [0.9.2] - 2026-10-06

O app ganha **imagem de fundo da janela**: uma PNG ou JPEG atrás da janela
inteira — barra de abas, barra de status, margem e vão entre painéis —,
abaixo dos quadros de terminal e visível através deles quando o terminal é
translúcido ([PRD-018](docs/prd/prd-018-imagem-de-fundo-da-janela.md),
[ADR-0062](docs/adr/0062-imagem-de-fundo-da-janela.md)).

### Adicionado

- **`[appearance.window.background_image]`** (`path`, `mode`, `opacity`), com
  o padrão `path = ""`: sem imagem, a janela é desenhada exatamente como
  antes. Os três modos (`stretch`, `tile`, `center`) e as regras de caminho
  são os da imagem do terminal. A imagem é uma só, na janela inteira, e a
  janela de configurações não a recebe
- **Atrás da barra de abas**, que deixa de pintar o fundo opaco quando a
  imagem está exibida: ela transparece por abas, cápsulas e pílulas, e a
  sombra do quadro do terminal passa a aparecer na faixa de baixo da barra
- **Através do quadro translúcido:** com `background_opacity` abaixo de
  `1.0`, a imagem da janela aparece dentro do quadro, por baixo do fundo dele e
  da imagem do terminal. Em janela transparente, o fundo do quadro vira furo,
  imagem recortada pelo quadro e fundo em blend normal; o pixel final é
  `fundo·b + imagem·i·(1 − b)`. Célula com fundo próprio cobre as duas imagens
- **O mesmo arquivo nas duas chaves** é decodificado e guardado uma vez, e a
  carga do arranque espera o primeiro prompt, como a do terminal. Avisos de
  erro por imagem ("da janela" ou "do terminal"), com frases nos cinco
  arquivos de `locales/`
- **Três opções no grupo Aparência da tela de configurações** (caminho, modo e
  opacidade da imagem da janela), com a nota de Aviso quando o arquivo não
  existe, que não impede o Salvar. O catálogo passa a ter 53 opções
- Subseção "Imagem de fundo da janela" no
  [guia do usuário](docs/guia-do-usuario.md)

### Alterado

- **`BackgroundImageStore` passa a ter dois slots** (terminal e janela), com
  chave compartilhada e textura liberada só quando nenhum slot a usa. Nenhuma
  primitiva, shader ou dependência nova em `porecatu-render`

### Dívida de verificação

Os treze cenários do PRD-018 foram percorridos ao vivo no Windows, com
medição de pixel em janela opaca e transparente contra a fórmula do ADR-0062,
sem bug da feature. **O aval visual do dono do produto está pendente.** Um
defeito pré-existente, aberto e a corrigir depois: em janela transparente, o
desktop aparece pelos cantos arredondados do quadro do terminal (o `Backdrop`
com `REPLACE` zera os pixels de fora do raio). Ficam só por teste: escala de
janela diferente de 100%, macOS e Linux. Detalhe em
[docs/roadmap.md](docs/roadmap.md).

## [0.9.1] - 2026-10-05

O terminal ganha **imagem de fundo**: uma PNG ou JPEG atrás do texto de todo
quadro de terminal, em três modos e com opacidade própria
([PRD-017](docs/prd/prd-017-imagem-de-fundo-do-terminal.md),
[ADR-0061](docs/adr/0061-imagem-de-fundo-do-terminal.md)).

### Adicionado

- **`[terminal.background_image]`** (`path`, `mode`, `opacity`), com o padrão
  `path = ""`: sem imagem, o terminal é desenhado exatamente como antes. A
  imagem aparece em **todo** quadro — aba solta, aba de grupo e cada painel de
  uma aba dividida, cada um com a imagem inteira — recortada pelo raio do
  quadro, acima do fundo e abaixo de célula, texto, seleção e cursor. Célula
  com fundo próprio a cobre
- **Três modos:** `stretch` (padrão, sem manter a proporção), `tile` e
  `center`, os dois últimos no tamanho natural (um pixel da imagem por pixel
  físico)
- **Opacidade que se multiplica:** a imagem é desenhada a `opacity ×
  background_opacity`, então um terminal transparente nunca fica opaco por
  causa dela
- **Caminho relativo ao `porecatu.toml` em uso**, a primeira chave com essa
  regra; `~/` é a pasta pessoal e caminho absoluto vale como está. O formato
  vem do conteúdo, não da extensão
- **Carga fora da thread da interface**, com recarga a quente (classe A):
  mudar `path`, `mode` ou `opacity` vale em todas as janelas sem reiniciar e
  sem redimensionar terminal. Uma textura por processo, qualquer que seja o
  número de janelas e de painéis. O app não vigia o arquivo da imagem
- **Erros viram aviso, não queda:** arquivo ausente, ilegível, de formato não
  aceito, corrompido ou grande demais deixam o terminal sem imagem e avisam
  uma vez por arquivo e por problema. Imagem maior que a textura da placa é
  reduzida, sem aviso
- **Três opções no grupo Terminal da tela de configurações** (caminho, modo e
  opacidade da imagem), com uma nota de Aviso quando o arquivo não existe, que
  não impede o Salvar
- Seção "Imagem de fundo" no [guia do usuário](docs/guia-do-usuario.md)

### Alterado

- **`porecatu-render` ganha a primitiva `Image`**, um registro de texturas no
  `GpuContext` (`create_image`, `remove_image`, `max_texture_dimension_2d`) e
  o shader `image.wgsl`, com a SDF de retângulo arredondado extraída do
  `quad.wgsl` para `sdf.wgsl` e compartilhada pelos dois. O `quad.wgsl` desenha
  o mesmo que antes
- **A carga da imagem do arranque espera o primeiro prompt** para começar.
  Decodificar um JPEG de 8000×6000 durante a subida do shell atrasava o
  primeiro prompt em ~190 ms (mediana de 631 para 823 ms); com a espera, o
  prompt volta a 624 ms e a imagem aparece ~450 ms depois

### Dependências

- `image` 0.25 (pinada em `=0.25.10`, com `default-features = false` e só as
  features `png` e `jpeg`), direta em `porecatu-ui`. Nenhum crate novo entrou
  no `Cargo.lock`: `image`, `zune-jpeg` e `zune-core` já estavam nele, pelo
  `arboard`. Licenças MIT/Apache-2.0 (`zune-*` também Zlib), compatíveis com
  GPLv3

### Dívida de verificação

Os onze cenários do PRD-017 foram percorridos ao vivo no Windows, com medição
de pixel do alfa efetivo em janela opaca e transparente. **O aval visual do
dono do produto está pendente**: a aparência foi medida e capturada, não
aprovada. Ficam só por teste: escala de janela diferente de 100%, macOS e
Linux. Detalhe em [docs/roadmap.md](docs/roadmap.md).

## [0.9.0] - 2026-10-05

O app ganha uma **tela de configurações**: uma janela própria, aberta pela
engrenagem da barra de abas, que muda as opções do dia a dia sem editar o
`porecatu.toml` à mão e grava no próprio arquivo, só nas chaves alteradas
([PRD-016](docs/prd/prd-016-tela-de-configuracoes.md),
[ADR-0058](docs/adr/0058-escrita-do-arquivo-de-configuracao.md),
[ADR-0059](docs/adr/0059-janela-de-configuracoes.md),
[ADR-0060](docs/adr/0060-anatomia-da-tela-de-configuracoes.md)).

### Adicionado

- **Tela de configurações.** Guia lateral com nove grupos — Geral, Shell,
  Terminal, Aparência, Sessão, Projeto, Git, Painéis e Atalhos — e painel de
  opções, com Abrir arquivo no editor, Descartar e Salvar no rodapé. Mudar
  uma opção deixa uma pendência; Salvar grava todas de uma vez, Descartar
  volta ao arquivo, e cada opção tem restaurar padrão (a chave sai do
  arquivo). Opção que não vale na hora diz o escopo ("applies to new
  tabs"). Valor fora da faixa é marcado na linha e bloqueia o Salvar
- **A escrita preserva o arquivo.** Salvar altera só as chaves com pendência:
  comentários, ordem, chaves desconhecidas, tabelas fora do catálogo e o
  final de linha (CRLF ou LF) ficam byte a byte como estavam, e o texto é
  relido como configuração antes de ir ao disco. A gravação é atômica, no
  alvo real do link simbólico, e a recarga a quente aplica a mudança em todas
  as janelas
- **Tema por lista**, com amostra das cores de cada um; o tema de sessão do
  `theme.cycle` não vira pendência
- **Atalhos pela tela.** Lista de todas as ações vinculáveis com o atalho em
  vigor, filtro por nome ou tecla, captura da combinação, conflito com
  Substituir ou Cancelar e restaurar padrão, gravados em
  `[keybindings.<plataforma em uso>]`
- **Arquivo inexistente, inválido ou alterado fora.** Sem arquivo, o primeiro
  Salvar o cria a partir do exemplo embutido; com arquivo inválido a tela abre
  somente leitura com o erro (linha e coluna); com o arquivo alterado por fora
  e pendências, uma faixa oferece Recarregar ou Manter minhas alterações
- Ação **`settings.open`** (`Ctrl+Shift+O` no Windows e no Linux, `Cmd+,` no
  macOS), no [catálogo de ações](docs/reference/acoes.md); a janela é única,
  não entra na sessão e segue o tema e o idioma ao vivo, com árvore de
  acessibilidade própria
- Seção "Tela de configurações" no
  [guia do usuário](docs/guia-do-usuario.md)

### Alterado

- **A engrenagem da barra de abas abre a tela de configurações**, em vez de
  abrir o arquivo no editor. O comportamento antigo está no botão Abrir
  arquivo no editor, dentro da tela, que também cria o arquivo a partir do
  exemplo se ele não existir
- **`config.reload` passa a `Cmd+Shift+,` no macOS**, porque `Cmd+,` é do
  `settings.open`. No Windows e no Linux continua `Ctrl+Shift+,`

### Dependências

- `toml_edit` 0.25 (pinada em `=0.25.13`, em `porecatu-config`): é a única
  dependência nova do workspace e já estava no `Cargo.lock`, como dependência
  de compilação de `winit` em parte das plataformas

### Dívida de verificação

Os treze cenários do PRD-016 e a métrica do `git diff` (três opções salvas
num arquivo de exemplo versionado, só as três linhas mudam) foram percorridos
ao vivo numa instância isolada do Windows, e um bug real — a janela de
configurações abrindo preta até a primeira interação — foi achado e corrigido
no caminho. Ficam só por teste automatizado: o botão Recarregar da faixa de
conflito, tecla morta e IME na captura de atalho, leitor de tela de verdade,
monitor de DPI diferente, a mudança chegando a várias janelas de terminal e
macOS/Linux. Segue aberto, sem aval para corrigir, que a borda de retângulo
arredondado nunca é pintada (some a borda de campo e o anel de foco da tela).
Detalhe em [docs/roadmap.md](docs/roadmap.md).

## [0.8.0] - 2026-09-29

A interface passa a ter **idioma escolhido pelo usuário**, e o default passa
a ser **inglês**. É a primeira mudança de comportamento visível a todo
usuário desde a `0.7.0` — por isso sobe a versão do meio
([PRD-015](docs/prd/prd-015-idioma-da-interface.md),
[ADR-0056](docs/adr/0056-catalogo-de-textos-da-interface.md),
[ADR-0057](docs/adr/0057-idiomas-nos-artefatos.md)).

### Adicionado

- **Idioma da interface.** `[general] language` escolhe o arquivo
  `locales/<xx_YY>.toml`; vêm `en_US` e `pt_BR`. Toda frase de interface —
  menus de aba, grupo e terminal, popover de destino, editor de grupo,
  diálogos, popover de sessões, barra de busca, barra de status, avisos e
  notas no grid — vem do catálogo, e nenhum arquivo de idioma é embutido no
  executável
- **Troca ao vivo**: mudar `language` (ou o arquivo em `locales/`) com o app
  aberto recarrega o catálogo nas janelas abertas; falha mantém o anterior.
  Um diálogo aberto ou um nome de grupo já criado ficam como foram
  compostos. A árvore de acessibilidade anuncia o idioma (`en-US`/`pt-BR`)
- **Arquivos do usuário**: `locales/` ao lado do `porecatu.toml` se mescla
  frase a frase com o arquivo instalado, então um arquivo de uma linha
  corrige uma frase; um idioma novo é só um arquivo novo, e o que faltar
  cai no inglês com **uma** nota que expira
- Rótulo de menu que passa da largura **trunca com reticências**
  ([ADR-0056 §12](docs/adr/0056-catalogo-de-textos-da-interface.md), sem
  valor novo de aparência)
- Seção "Idioma da interface" no
  [guia do usuário](docs/guia-do-usuario.md)

### Alterado

- **O default da interface passou a ser inglês.** Quem usava o app em
  português vê inglês ao atualizar. Para voltar, uma linha em
  `porecatu.toml`:

  ```toml
  [general]
  language = "pt_BR"
  ```

- A **linha de comando** (`--help`, `--version`, argumento inválido) passa a
  inglês fixo, fora do catálogo
  ([ADR-0040](docs/adr/0040-superficie-de-linha-de-comando.md) §1 revisto)
- Todo instalador leva `locales/` — MSI em `bin\locales\`, `.deb` em
  `/usr/share/porecatu/locales/`, AppImage e `.app` no próprio pacote — e o
  `release.yml` verifica cada artefato contra a lista de `locales/*.toml`
  do repositório ([ADR-0057](docs/adr/0057-idiomas-nos-artefatos.md))

### Removido

- **O binário cru deixa de ser publicado** na página de release, com seus
  acompanhantes soltos. Sem `locales/` ao lado ele abriria sem texto. Quem o
  usava instala pelo MSI, `.deb`, AppImage ou `.dmg`
  ([ADR-0044](docs/adr/0044-empacotamento-e-release.md) §1 revisto). Os
  `.sha256` dos instaladores continuam

### Dívida de verificação

Os doze cenários do PRD-015 foram percorridos ao vivo numa instância isolada
do Windows, com o MSI extraído sem `PORECATU_LOCALES` na etapa 6. Ficam só
por teste automatizado e CI: `.deb`, AppImage e `.app` (sem ambiente Linux ou
macOS aqui), leitor de tela de verdade (a árvore foi lida por UI Automation,
não por NVDA) e o truncamento contra o atalho do menu. Detalhe em
[docs/roadmap.md](docs/roadmap.md).

## [0.7.10] - 2026-09-24

Acumulado desde a `0.7.0`: as versões `0.7.1` a `0.7.10` não tiveram entrada
própria neste arquivo.

### Adicionado

#### Comando de projeto por diretório (`.porecatu`)

Uma aba **restaurada de sessão** cujo diretório contém um arquivo
`.porecatu` executa o script da seção correspondente ao seu shell — visível
no prompt, no histórico e interrompível com `Ctrl+C`, como se digitado. É a
resposta a uma métrica que o v1 declarava atingida e não estava: "zero
ações do usuário para retomar um projeto depois de reabrir" foi medida na
F6 contra a estrutura restaurada (abas, grupos, diretórios), não contra o
trabalho — quem reabria com quinze abas ainda digitava quinze comandos.
Implementado em quatro etapas, fora da ordem de fases; detalhe completo,
incluindo o bug achado e corrigido na verificação, em
[docs/roadmap.md](docs/roadmap.md).

**Para ligar**, uma linha na config do usuário — o recurso não roda em
nenhum diretório sem ela:

```toml
[project_file]
trusted_paths = ["C:/Projetos"]
```

- [**PRD-012**](docs/prd/prd-012-comando-de-projeto-por-diretorio.md) —
  comando de projeto por diretório, RF-12.1 a RF-12.15. Aprovado fora da
  ordem de fases, a pedido do dono do produto
- [**ADR-0051**](docs/adr/0051-arquivo-de-projeto-porecatu.md) — fecha as
  cinco decisões que o PRD deixa em aberto: formato de **seções cruas**
  (corpo literal, sem escape e sem comentário próprio, porque o corpo é
  script); casamento **exato** de `shell_name` com `[default]` de último
  recurso e **sem tabela de apelidos** entre shells; confiança por
  **allowlist em `[project_file] trusted_paths`, vazia por default**, com
  canonicalização dos dois lados e comparação por componente de caminho;
  escrita no PTY depois do primeiro byte mais um silêncio de ~300 ms, teto
  de 5 s e guarda de tela alternativa (atraso fixo não serve — a F6 mediu
  ~480 ms até o primeiro byte com `pwsh` e ~358 ms com `cmd.exe`); e nota
  no grid, uma vez por execução, para o arquivo achado em diretório não
  autorizado
- [**docs/reference/arquivo-de-projeto.md**](docs/reference/arquivo-de-projeto.md)
  — referência do formato, com exemplo por shell e o que fazer quando não
  funciona. Ao contrário dos snippets de OSC 7, **não** é embutida no
  binário
- `project_file.rs` em `porecatu-config`: parser de seções cruas, escolha
  de seção e checagem de `trusted_paths`, 21 testes. Gatilho (`SpawnOrigin`
  explícito no spawn da aba), temporização de escrita e nota de não
  autorizado em `porecatu-ui`, com as funções de decisão extraídas puras e
  testadas sem `Terminal`/PTY real. `porecatu-term` e `porecatu-session`
  não mudaram
- Seção `[project_file]` no
  [arquivo de exemplo](docs/config/porecatu.example.toml) (`enabled`,
  `trusted_paths`), classe de recarga **[C]**, com o custo de um
  `trusted_paths` largo escrito em prosa; seção nova no
  [guia do usuário](docs/guia-do-usuario.md); § 6.1 da
  [arquitetura](docs/arquitetura.md) separando "config do app" de "arquivo
  do projeto"

### Alterado

- [PRD-003](docs/prd/prd-003-persistencia-de-sessao.md) ganha uma emenda em
  blockquote: a proibição de reexecutar o processo restaurado **continua
  valendo inteira** e não foi reaberta. O PRD-012 executa o que o usuário
  **declarou** num arquivo versionado com o projeto, não o que o app
  **gravou** observando — um é declaração, o outro é replay

## [0.7.0] - 2026-09-04

A primeira versão publicada. Não `1.0.0`: decisão do dono do produto ao
fechar o v1, com dívida de verificação real ainda em aberto —
[ADR-0045](docs/adr/0045-primeira-versao-0-7-0.md) revisa o § 3 do
[ADR-0044](docs/adr/0044-empacotamento-e-release.md), que tinha decidido
`1.0.0`.

### Adicionado

#### Fechamento da F6 — polimento

Implementa [PRD-011](docs/prd/prd-011-polimento.md) (RF-11.1 a RF-11.30) em
seis etapas, atrás dos ADRs que abriram a fase (0041 a 0045).

- **Busca no scrollback e barra de busca** (etapas 1-2,
  [ADR-0041](docs/adr/0041-busca-no-scrollback.md)): `porecatu-term` ganha
  `search.rs` (literal/regex, ocorrências como lista de ranges); a barra
  sobrepõe o topo do quadro do terminal, captura de teclado **parcial**,
  realce de ocorrência ativa/inativa reusando cores já existentes.
  `selection.select_all` e `scrollback.to_top`/`to_bottom` (RF-11.30, tinham
  default embutido sem despacho) saem do catálogo comentado junto
- **Hyperlinks OSC 8 e menu de contexto do terminal** (etapa 3,
  [ADR-0042](docs/adr/0042-hyperlinks-osc-8.md)): `HyperlinkSpan` no
  snapshot, `Cell` não muda um byte; `Ctrl`/`Cmd`+clique abre, `file` é
  revelado no gerenciador de arquivos, nunca entregue ao handler por extensão
- **Quatro dos sete requisitos aprovados e não entregues** achados ao abrir a
  F6 (etapa 4): avisos de config no arranque na barra (não só `stderr`);
  aviso de fonte ausente (RF-5.8); fallback de GPU detectado e avisado, sem
  `panic` (ADR-0001); botão de configurações abre o arquivo de config no
  editor do sistema. Os outros dois (`zoom_scope = "active"`, cor hexadecimal
  no editor de grupo) foram **cortados**, com o alcance investigado — decisão
  do usuário, registrada no roadmap
- **Árvore de acessibilidade** (etapa 5,
  [ADR-0043](docs/adr/0043-arvore-de-acessibilidade.md)): `accesskit`
  0.25/`accesskit_winit` 0.34 sobre o chrome, montada só a partir das mesmas
  funções puras de layout que desenham a barra — nenhuma segunda fonte de
  verdade —, só com cliente de leitor de tela ativo (`update_if_active`),
  nunca no caminho de render. Cobre a barra de abas e os cinco widgets de
  chrome; a grade do terminal fica declaradamente fora do v1
- **Métricas, empacotamento, versão e documentação de usuário** (etapa 6):
  instrumentação das cinco métricas do [PRD-000](docs/prd/prd-000-visao-de-produto.md)
  por `Instant`, atrás de `PORECATU_TRACE` (variável de ambiente, sem crescer
  o `argv`) — quatro bateram o alvo (CPU ocioso ~0.5%, restauração de 20 abas
  em ~502ms, tecla-a-pixel ~16ms, reconstrução de contexto sem ação do
  usuário por construção), uma não (tempo até o primeiro prompt, ~500ms
  contra o alvo de 300ms — a fatia cara é anterior ao PTY existir, GPU e/ou
  spawn do processo, não o código do app); instalador nativo por plataforma
  sem recompilar o binário (MSI via `cargo-wix`, `.deb` via `cargo-deb`,
  AppImage montado à mão, `.app`/`.dmg` via script próprio no macOS);
  `x86_64-apple-darwin` na matriz; `--locked` no `ci.yml`
  ([ADR-0044](docs/adr/0044-empacotamento-e-release.md)); a primeira versão,
  `0.7.0` ([ADR-0045](docs/adr/0045-primeira-versao-0-7-0.md)); e
  [`docs/guia-do-usuario.md`](docs/guia-do-usuario.md) (RF-11.22),
  cobrindo instalação, config, atalhos e a convenção do `Shift`
  ([ADR-0013](docs/adr/0013-mouse-selecao-e-clipboard.md))

### Dívida da F6

- **Tempo até o primeiro prompt utilizável não bateu o alvo**: ~500ms
  medidos contra `< 300ms`. Não corrigido nesta etapa — decisão do dono do
  produto se e quando abrir trabalho para reduzir
- **Leitor de tela confirmado só por `System.Windows.Automation` (UI
  Automation)**, não pelo NVDA em si — não estava instalado na máquina do
  teste, e instalá-lo sem perguntar seria mudança de sistema maior do que o
  pedido autorizava. Editor de grupo, menu de grupo, popover e busca não
  foram exercitados ao vivo (mesmo caminho estrutural do que passou)
- **Instalação real só do MSI do Windows**, verificado de ponta a ponta
  nesta máquina (WiX Toolset baixado à parte, `msiexec /a` confirmando o
  conteúdo). `.deb`, AppImage e `.app`/`.dmg` não foram exercitados — sem
  ambiente Linux/macOS local, e disparar o `release.yml` de verdade
  publicaria uma release real
- **macOS e Linux seguem só por compilação/CI**, mesma dívida herdada de
  todas as fases anteriores
- **`v0.7.0` saiu sem o artefato do Windows**, `v0.7.1` (tentativa de
  correção) falhou de novo pelo mesmo motivo com um bug próprio, e
  `v0.7.2` finalmente publicou as quatro plataformas completas. Causa
  raiz: `msiexec /a` entrega o trabalho ao serviço `msiserver`, que não
  herda o diretório corrente do processo -- caminho relativo falha,
  absoluto resolve (`v0.7.1`); o fix ficou incompleto porque `Start-
  Process -PassThru | ForEach-Object { $_.ExitCode }` (com pipe) saiu
  vazio no runner real, enquanto `$p = Start-Process ...; $p.ExitCode`
  (sem pipe) funciona -- confirmado com `cmd.exe /c exit N` e com um
  MSI de verdade antes de virar `v0.7.2`. `v0.7.0` e `v0.7.1` continuam
  publicadas, incompletas; `v0.7.2` é a primeira com as quatro
  plataformas de verdade

#### Abertura da F6 — polimento

- **[PRD-011](docs/prd/prd-011-polimento.md)**, o requisito que a fase não tinha:
  a F6 era a única fase do v1 sem PRD, e as ações `search.*` do catálogo tinham
  origem "roadmap" — contra a métrica do PRD-010 (*"ações do catálogo sem origem
  em RF ou ADR: zero"*). RF-11.1 a RF-11.30, e ao fechar a lacuna o PRD trouxe
  para dentro da fase **sete requisitos aprovados de fases anteriores que nunca
  foram entregues** e não estavam em lista nenhuma (RF-11.24 a RF-11.30)
- **[ADR-0041](docs/adr/0041-busca-no-scrollback.md)** — busca no scrollback:
  barra **sobreposta** ao topo do quadro do terminal (empurrar mandaria `resize`
  ao PTY), camada `Chrome` sem camada nova (responde a pergunta que o ADR-0018
  deixou escrita), captura de teclado **parcial** — a primeira superfície não
  modal do app —, ocorrências como lista de ranges em vez de bit em `CellFlags`,
  e a anatomia da §2.21 sem um valor ou ícone novo
- **[ADR-0042](docs/adr/0042-hyperlinks-osc-8.md)** — hyperlinks OSC 8: o URI
  viaja como span ao lado do snapshot, então `Cell` não muda um byte e continua
  `Copy`; `Ctrl`+clique (`Cmd` no macOS, mesma razão do ADR-0021); quatro
  esquemas aceitos, com **`file` revelado no gerenciador de arquivos e nunca
  entregue ao handler por extensão** — o URI vem da saída de um programa
- **[ADR-0043](docs/adr/0043-arvore-de-acessibilidade.md)** — `accesskit` sobre o
  chrome, com a árvore como **projeção das funções puras de layout**, construída
  só com leitor de tela ativo e nunca dentro do caminho de render. Paga a dívida
  registrada no ADR-0001 antes da F1, e corrige a conta: são **cinco** papéis de
  widget, não três. A grade do terminal fica declaradamente fora do v1
- **[ADR-0044](docs/adr/0044-empacotamento-e-release.md)** — instalador nativo
  por plataforma, sem assinatura de código (o número da primeira release, § 3,
  foi revisto pelo [ADR-0045](docs/adr/0045-primeira-versao-0-7-0.md): **`0.7.0`**,
  não `1.0.0` — dívida de verificação ainda em aberto no fechamento da F6). Traz
  `x86_64-apple-darwin` para a matriz, `--locked` para o `ci.yml` (última
  pendência aberta da F0) e a **atribuição das fontes embutidas para dentro do
  artefato** — hoje o `release.yml` copia só `LICENSE` e `README.md`, e publicar
  assim descumpriria a OFL e a ISC

#### Fechamento da F5 — persistência de sessão

Implementa [PRD-003](docs/prd/prd-003-persistencia-de-sessao.md) (RF-3.1 a
RF-3.17), em seis etapas, atrás dos cinco ADRs que abriram a fase
([ADR-0036](docs/adr/0036-formato-do-arquivo-de-sessao.md) a
[ADR-0040](docs/adr/0040-superficie-de-linha-de-comando.md)).

- **`porecatu-session` nasce** (etapa 1): `path.rs` com `PORECATU_SESSION` →
  diretório de **estado** da plataforma (deliberadamente diferente do da
  config), `schema/v1.rs` com o DTO versionado do ADR-0036, conversão nos dois
  sentidos, escrita `tmp` → `fsync` → `rename` e a tabela de recuperação
  inteira. Sem consumidor ainda, como a etapa 1 da F4. O teste que justifica ter
  escolhido DTO em vez de serde do domínio reprova quando um campo novo de
  `porecatu-core` não foi classificado como gravado ou descartado
- **Gravação fiada na UI** (etapa 2): debounce por `ControlFlow::WaitUntil`
  (`SessionScheduler`), por **processo** e não por janela (RF-3.17: um arquivo
  para todas), com a janela marcada suja por dois pontos únicos em
  `WindowState`. A gravação síncrona no exit preenche o no-op documentado que a
  F2 plantou. Inclui a correção do `file:///C:/...` em `parse_file_uri`
  (`strip_windows_drive_leading_slash`) — é aqui que o `cwd` de OSC 7 passa a ir
  para o disco, e caminho inválido gravado é pior que não gravado
- **`TabState::NotStarted`** (etapa 3, [ADR-0037](docs/adr/0037-aba-nao-iniciada.md)):
  o terceiro estado que a restauração preguiçosa exige, com o shell subindo no
  primeiro foco por um ponto único (`App::ensure_active_tab_started`). Rótulo
  esmaecido do RF-3.9 com alfa `.45`, nenhum valor novo. Dois bugs reais achados
  no cruzamento com o ADR-0034: fechar aba `NotStarted` não fazia nada, e
  `request_close_window` confirmaria por contagem numa janela sem nada a perder
- **Restauração no start** (etapa 4): `App::resumed` carrega a sessão e abre uma
  janela por `WindowV1`; aba ativa nasce `Running`, as outras `NotStarted` com
  `lazy_restore`. Geometria e monitor por nome → posição → primário
  (RF-3.11), `cwd` inexistente com nota no grid (RF-3.10), avisos de recuperação
  na barra do ADR-0014. **RF-2.17 fecha ponta a ponta** de graça: ativar a aba
  certa no fim da reconstrução expande o grupo que a contém
- **Linha de comando e fallback de `cwd`** (etapa 5,
  [ADR-0040](docs/adr/0040-superficie-de-linha-de-comando.md) e
  [ADR-0038](docs/adr/0038-fallbacks-de-cwd.md)): `src/cli.rs` com parsing à mão
  sobre `OsString` — `--config`, `--help`, `--version` e caminho posicional, que
  cria sessão nova sem ler nem sobrescrever a gravada (RF-3.12). Fecha a dívida
  do `--config` da etapa 1 da F4. E `ProcessGroup::cwd()` por `sysinfo` no Linux
  e no macOS, sem dependência nova; Windows segue sem fallback, por erro de
  compilação e não por decisão em runtime
- **Convite à integração de shell, tema e zoom** (etapa 6,
  [ADR-0039](docs/adr/0039-convite-a-integracao-de-shell.md)): a nota do RF-3.1
  entra por `inject_note`, com dois gatilhos de detecção que convergem num ponto
  único — fallback de `cwd` fora do Windows, temporal de 3s no Windows. Snippets
  embutidos de [integracao-de-shell.md](docs/reference/integracao-de-shell.md)
  por `include_str!`. A **dispensa definitiva é digitada no terminal** e
  reconhecida por um segundo parser sobre o eco do PTY, mesmo padrão do
  `Osc7Watcher`. Tema e zoom de sessão passam a restaurar, não só gravar

### Dívida da F5

- **Verificação interativa**, mesma limitação de F1 a F4 (ver a nota no topo do
  [roadmap](docs/roadmap.md)). Sete dos oito cenários de aceite do PRD-003 rodam
  sem gesto de teclado; os dois que pedem foco real são "o shell de uma aba
  inicia quando ela é focada" — verificado por **clique sintético**, que
  atravessa a proteção de foco do Windows — e dispensar o convite do RF-3.1, que
  é digitação e continua bloqueado
- **Métrica de 20 abas em menos de 1 s não foi medida.** A verificação da etapa 4
  foi interrompida a pedido do usuário. A etapa 6 da F6 instrumenta e mede
- **Aparência da nota do convite** (posição, cor `#5ed3bc`, snippet renderizado)
  não confirmada por captura de tela, e a dispensa digitada não exercitada ao
  vivo — as duas cobertas só por teste automatizado
- **Fallback de `cwd` no macOS** verificado por compilação e CI, nunca em máquina
  real; no Linux o teste de integração passou de verdade no CI
- **Dívida Unix do ADR-0033** segue: sem `setsid`/`killpg`,
  `ProcessGroup::process_count`/`kill_tree` continuam degradados fora do Windows

#### Fechamento da F4 — configuração

- **`porecatu-config`** (etapa 1): structs `serde`, defaults completos batendo
  com [`porecatu.example.toml`](docs/config/porecatu.example.toml), resolução
  de caminho (`--config` → `PORECATU_CONFIG` → padrão da plataforma), erro
  localizado (linha/coluna), chave desconhecida como aviso
- **`porecatu-ui` lê `Config`** (etapa 2): chrome e barra de abas saem de
  `const`, com a config padrão reproduzindo exatamente o binário de antes
- **Terminal lê `Config`** (etapa 3): fonte, cores, cursor, scrollback,
  seleção, clipboard, `[general] startup_directory`, `[shell]`
- **Hot reload** (etapa 4, [ADR-0030](docs/adr/0030-escopo-do-hot-reload.md)):
  `notify` assistindo o diretório do arquivo, debounce de ~200ms, três classes
  de chave (aplica a quente / aplica com recálculo de grade e resize de PTY /
  exige reinício e avisa)
- **`enum Action` + parser de `[keybindings]`** (etapa 5,
  [ADR-0029](docs/adr/0029-enum-de-acao-e-gramatica-de-tecla.md)): 46 ações do
  [catálogo fechado](docs/reference/acoes.md), gramática de tecla com
  canonicalização, resolução em três níveis (embutido → comum → plataforma) —
  os defaults de macOS respondem pela primeira vez
- **Temas nomeados, zoom por atalho, `animations = false`, roda do mouse no
  popover de destino, e as duas mudanças visuais aprovadas**
  ([ADR-0031](docs/adr/0031-temas-nomeados.md),
  [ADR-0032](docs/adr/0032-interface-do-v1-fechada.md), etapa 6): hover por
  brilho (`1.18` na aba, `1.25` na pílula) e sombra em camadas nos cinco
  widgets de chrome e no fantasma de arraste, ambos resolvidos em CPU sem
  primitiva nova em `porecatu-render`
- **Merge de tema cobre toda a superfície do ADR-0031 §1** (fora de fase,
  depois do fechamento da etapa 6): `[appearance.groups]` (`palette` inclusa,
  substituída inteira pelo caso especial do ADR-0031 §2) e as cores dos cinco
  widgets de chrome entram no merge junto das 16 ANSI e dos dez campos
  nomeados de terminal/abas

### Dívida da F4

- `zoom_scope = "active"` não tem efeito -- o zoom por atalho é sempre do
  processo inteiro, nunca só da aba ativa
- Entrada de cor por hexadecimal no editor de grupo (RF-2.10) não foi
  implementada

#### Fechamento da F3 — navegação de grupo

- **`group.next` / `group.prev` (RF-2.21)**, o item que mantinha a fase aberta.
  `Workspace::step_group` anda de grupo em grupo na ordem visual, circulando, e
  ativa **a última aba visitada** do destino — o `Group::last_active` que estava
  gravado desde a primeira etapa da fase e não tinha nenhum consumidor fora dos
  testes. Grupo colapsado é pulado (navegar não expande nada) e grupo vazio
  também; sem `last_active`, cai na primeira aba do grupo
  ([ADR-0020](docs/adr/0020-grupos-explicitos.md) §6). Run implícito conta como
  destino, senão "voltar para as abas soltas" não teria gesto. Teclas
  `Ctrl+Shift+PageDown` / `Ctrl+Shift+PageUp`, exigindo `Ctrl` **e** `Shift`
  para não colidir com a rolagem de scrollback
- **Atalhos do nível de grupo** que faltavam na cadeia do
  [ADR-0008](docs/adr/0008-teclas-e-roteamento-de-input.md): `Ctrl+Shift+U`
  (`group.dissolve`), `Ctrl+Shift+E` (`group.rename`) e `Ctrl+Shift+K`
  (`group.toggle_collapse`) — antes só existiam por menu, editor ou clique na
  pílula. Despacham pelo mesmo `run_group_action` do menu, então tecla e menu
  não divergem. O alvo é o grupo da aba ativa, resolvido por
  `group_menu::keyboard_target`, que devolve `None` sobre um run implícito: o
  que o menu mostra esmaecido (RF-10.20), a tecla trata como no-op
- **RF-2.17: ativar aba de grupo colapsado expande o grupo.** Em
  `Workspace::activate_tab` — o roadmap afirmava que a regra estava no modelo, e
  não estava. Nenhum caminho da F3 ativa aba oculta (as duas fontes que o
  requisito cita são busca, F6, e restauração de sessão, F5), então isto entra
  como invariante para que o primeiro desses caminhos não tenha de redescobri-la

#### Depois da F3

Ajustes de interface e de infraestrutura pedidos com o app em tela, fora do
recorte de fase. A interface resultante é o alvo desde o
[ADR-0028](docs/adr/0028-o-binario-como-referencia-visual.md).

- **Janela sem decoração nativa fora do macOS**
  ([ADR-0027](docs/adr/0027-controles-de-janela-e-resize-proprios.md)): drag
  region na área vazia da barra de abas com duplo clique maximizando, três
  botões de janela de 46px colados na borda direita (Lucide `minus`/`square`/
  `copy`/`x`, com hover e o destrutivo do fechar) e resize de 6px em toda borda,
  desligado com a janela maximizada. Fechar continua passando pelo diálogo de
  confirmação. No macOS a decoração nativa fica, e a trilha reserva 78px à
  esquerda para o semáforo
- **Ícone do app**: PNG embutido decodificado em runtime para toda janela
  (`app_icon.rs`, crate `png`) e o `.ico` embutido como recurso PE no Windows
  por um `build.rs` com `winres`. Era item da F6; entregou-se antes
- **Efeito de vidro** na cápsula e na pílula de grupo: alfa de `.85` e `.92` na
  cor cheia, mais um rim translúcido de 1px em branco a `.16` (`GLASS_BORDER`).
  Sem primitiva de blur, não há como turvar o que passa por trás — só deixar
  passar menos dele, e ainda assim lê como painel translúcido em vez de chapado.
  Custo zero de render: troca de cor e alfa nos quads que já eram desenhados
- **Sombra em camadas** (`chrome::push_shadow`): três `RoundedQuad` pretos
  empilhados, spread crescente e alfa decrescente, na cápsula de grupo, na aba
  solta e no quadro do terminal. É a aproximação possível sem passo de blur; os
  cinco widgets de chrome e o fantasma de arraste seguem sem sombra
- **Borda de 1px** na cápsula de grupo e na aba solta; aba dentro de um grupo
  fica só com a borda dela, porque a cápsula carrega a sombra por ela

#### F3 — Grupos

O diferencial do produto. Entregue em seis etapas, uma por PR, mais quatro PRs
de correção e o PR de fechamento (acima). Ainda não há configuração nem sessão:
os valores de aparência seguem como constantes citando a chave TOML de origem.
O RF-2.21 (`group.next`/`group.prev`) atravessou as seis etapas **sem
implementação** — o MRU por grupo ficou gravado sem consumidor — e foi o
primeiro item do PR de fechamento.

- **Decisões que a fase exigia**, escritas antes de ela abrir:
  [ADR-0020](docs/adr/0020-grupos-explicitos.md) (grupos explícitos — grupo
  implícito deixa de ser único, colapso ganha ordem navegável própria, escada de
  foco, regra de repetição da paleta de seis cores),
  [ADR-0021](docs/adr/0021-selecao-multipla-e-gestos-da-barra.md) (seleção
  múltipla e gestos da barra — estado efêmero de janela, `Cmd` no macOS,
  fronteira do arraste entre grupos),
  [ADR-0022](docs/adr/0022-animacao-de-interface.md) (animação sob render
  damage-driven — relógio por janela, dois consumidores, lista fechada) e
  [ADR-0023](docs/adr/0023-editor-de-grupo.md) (editor de grupo, o quinto widget
  de chrome)
- `porecatu-core`: `GroupColor`/`GroupKind`/`GroupMeta`, **N runs implícitos**
  (um por trecho contíguo de abas sem grupo) mantidos por `normalize_groups`
  depois de toda operação estrutural, `navigable_order()` ao lado de
  `visual_order()`, MRU por grupo, escada de foco de quatro níveis numa função
  só. Operações novas: `group_tabs`, `ungroup`, `rename_group`,
  `set_group_color`, `collapse_group`, `next_auto_color`, `move_tab_to_group`,
  `move_tab_to_group_at`, `move_tab_to_new_run`, `move_group`
- Seleção múltipla (`selection.rs`), fora do core: `Ctrl`/`Cmd`+clique alterna,
  `Shift`+clique estende sobre a ordem navegável, clique sem modificador limpa e
  ativa, `Esc` limpa. Fechar ou colapsar reposiciona a âncora; no macOS
  `Ctrl`+clique na barra abre o menu em vez de tocar a seleção
- Pílula de grupo na geometria (swatch, nome truncável, contador, caret),
  cápsula de cor por trás das abas do grupo e sublinhado da aba resolvido pela
  cor do grupo — `ungrouped_color` para as abas soltas
- Colapso ponta a ponta: a trilha para de gerar geometria para as abas do grupo
  colapsado, `next_tab`/`prev_tab` e `Alt+1..9` passam a andar sobre a ordem
  navegável (colapsar renumera, deliberadamente), e a pílula ganha o indicador
  agregado — campainha vence atividade, aba `Exited` não contribui
- Editor de grupo, menu de contexto de grupo e popover de destino do
  `tab.move_to_group`, os três lendo a **mesma** lista de seis ações
  (`group_menu.rs`, RF-10.21). Nome editado ao vivo sem escrever no `Workspace`
  até o `Enter`; `group.close_all` sempre confirma, com a contagem no corpo do
  diálogo. Os cinco popovers nunca coexistem
- Arraste de aba **entre** grupos, com realce de fronteira, e arraste da pílula
  movendo o grupo inteiro — nunca para dentro de outro grupo, porque grupos não
  aninham. O gesto continua sem tocar o `Workspace` real até a soltura
- Animação de reflui (`animation.rs`): relógio por janela dirigido pelo
  `ControlFlow::WaitUntil`, ativo só enquanto há movimento pendente. Dois
  gatilhos — formar grupo (`.18s`) e colapsar/expandir (`.15s`). Interpola
  posição do wrapper, **largura da cápsula** e **opacidade** das abas que entram
  ou saem da trilha; o `Workspace` nunca é interpolado
- `Ctrl+Shift+G` agrupa a seleção corrente, ou a aba ativa quando não há
  seleção, com cor automática e o editor aberto no nome
- Botão "+" ao final de cada grupo (`group.new_tab`), governado por
  `show_new_tab_button`, com a cor do ícone decidida pelo que está atrás dele:
  escuro sobre a cápsula de cor de um grupo, claro sobre a barra num run de
  abas soltas, e sumindo quando o grupo está colapsado — o wrapper colapsado é
  a pílula e mais nada — mas a cápsula de cor do grupo continua desenhada
  colapsada, abraçando a pílula. Os botões de ícone ganham respiro horizontal
  (`icon_button_padding_x`), ficando mais largos que altos. Ao fim da trilha,
  um "+" que cria aba **fora de todo
  grupo**, presente só quando o último grupo é explícito (senão duplicaria o do
  run solto): é ele que cobre o caso de toda aba estar em grupo. O botão de
  nova aba **global** chegou a existir numa zona fixa
  à direita e foi removido — era um segundo botão para a mesma ação a um palmo
  do primeiro. A zona ficou, com o botão de configurações, inerte até a F4
- Botão de nova aba global cria a aba **fora de qualquer grupo explícito**, no
  fim da barra (`Workspace::append_ungrouped_tab`) — antes ele seguia o grupo
  da aba ativa, que é o comportamento de `tab.new` (RF-1.1) e deixava o botão
  sem jeito de criar aba desagrupada. O atalho não mudou
- Aba com **largura fixa** (`TabBarStyle::tab_width`), derivada dos mesmos
  tokens da §2.5 da especificação: título, indicador e renomeação deixam de
  refluir a trilha
- **Face de ícones embutida** ([ADR-0024](docs/adr/0024-face-de-icones.md)):
  Lucide sob licença ISC, em `FontFace::Icon`, com os codepoints em uso
  nomeados em `porecatu_render::icon`. Corrige os ícones do chrome, que não
  desenhavam — `✕`, `▶` e `▼` não existem na IBM Plex Sans e o `fontdb` do
  projeto não carrega fonte do sistema, então não havia fallback nenhum.
  A em dos ícones é 20 px: o Lucide desenha ~0.6 dela, e nos tamanhos que a
  especificação cita o traço fica sub-pixel e esmaece contra o fundo
- Acabamento da barra pedido pelo usuário: o sublinhado de grupo sai da base
  da aba (redundante desde que a cápsula virou cor cheia), a borda da aba vai
  a 2px (1px não se lia contra a cápsula), o nome do grupo passa a usar a
  mesma fonte do rótulo da aba (12.5px/400, contra os 12px/500 da espec.), os
  ícones passam a usar em repouso o `#e4e8ee` que a espec. reservava ao hover
  (o traço fino do Lucide sumia num cinza médio) — exceto o "+" de dentro do
  grupo, que vai para `#12151a` por ser o único sobre a cápsula de cor —, a
  aba sobe para 34px de altura e a
  trilha ganha 6px de respiro das bordas da barra (`trilha_padding`) — os
  mesmos 6px que a espec. §2.5 já dava à barra. Aba solta passa a ocupar a
  caixa inteira do wrapper, alinhando topo e base com o bloco de um grupo;
  dentro de um grupo ela continua cedendo `wrapper_padding` ao bloco. Junto,
  um bug que só o respiro revelou: `chrome::paint` recalculava a altura da
  barra por conta própria, e o recorte da trilha, curto, cortava as abas
  antes do respiro de baixo aparecer
- **Cadeia de fallback de fonte ligada** — o `fontdb` passa a carregar as
  faces do sistema **depois** das embutidas, que é o que o ADR-0016 sempre
  exigiu e a implementação nunca teve. Sem ela, todo codepoint fora das
  faces embutidas simplesmente não desenhava: era o caso do braille dos
  gráficos do `btop` (a IBM Plex Mono não cobre um só dos 256), dos
  geométricos e dos dingbats. A ordem preserva a precedência do design
  para "IBM Plex Mono"/"IBM Plex Sans"
- A grade quebra o `TextRun` em qualquer caractere cujo avanço não seja o da
  célula e o desenha ancorado no `x` dela, encolhido para caber: glyph de
  fallback avança o que a fonte dele mandar (1.26 célula num braille) e num
  run compartilhado empurrava o resto da linha. Linha de ASCII continua
  sendo um run só; o avanço por caractere é cacheado
- **Iosevka no lugar da IBM Plex** ([ADR-0025](docs/adr/0025-iosevka-no-lugar-da-ibm-plex.md)):
  Iosevka Fixed 400/500 no terminal, Iosevka Aile 400/500/600 no chrome. A
  Plex Mono não cobre braille (0/256 — os gráficos do `btop`), formas
  geométricas (1/96), dingbats nem powerline; a Iosevka cobre os quatro
  inteiros, no avanço da célula. Escolhida a variante **Fixed** por não ter
  ligaduras: substituição de dois glyphs por um sairia da grade, e a
  verificação de avanço do `paint.rs` é por caractere, não pegaria.
  Google Sans Code foi medida e descartada — cobre menos que a Plex Mono
- `scripts/subset-fonts.py` recorta as faces para os blocos que o projeto
  desenha: 48 MB viram 2.1 MB. Permitido porque a OFL da Iosevka não tem
  cláusula de Reserved Font Name, ao contrário da IBM Plex
- 261 testes no workspace, contra os 145 da F2

#### F2 — Abas

O app deixa de modelar um terminal só. Entregue em seis etapas, uma por PR.
Não há grupos nomeados, configuração nem sessão: o grupo implícito do
[ADR-0006](docs/adr/0006-modelo-de-abas-e-grupos.md) é o único que existe, e
os valores de aparência seguem como constantes citando a chave TOML de origem.

- **Decisões que a fase exigia**, escritas antes de ela abrir:
  [ADR-0017](docs/adr/0017-ciclo-de-vida-da-aba.md) (ciclo de vida e identidade
  da aba — OSC 7 antecipado, precedência de título sem o nível de processo em
  primeiro plano, encerramento sem EOF e sem bloquear a main thread, estado
  `Exited`), [ADR-0018](docs/adr/0018-composicao-de-frame.md) (composição de
  frame — camadas, recorte, medição de texto sem GPU) e
  [ADR-0019](docs/adr/0019-tooltip.md) (tooltip, o quarto widget de chrome, que
  o RF-1.10 exige e o ADR-0014 não previa)
- `porecatu-core`: `Workspace -> Vec<Group> -> Vec<TabId>` com IDs opacos e
  estáveis por contador monotônico, `Tab` carregando ciclo de vida, título com
  precedência, `cwd` e indicadores. Operações puras com testes de invariante, e
  `serde` derivado desde já — o round-trip `Workspace -> JSON -> Workspace` que
  o ADR-0006 lista como invariante é testável mesmo com `porecatu-session` vazio
- `porecatu-render`: o frame passa a ter **cinco camadas** (grade, chrome,
  aviso, popover, modal). `resolve_layer` — pura, testada sem GPU — percorre o
  stream mantendo a pilha de clip e agrupa geometria contígua de mesmo clip em
  batches, cada um com seu `set_scissor_rect`. Isso substitui o achatamento em
  três baldes da F1, que impedia tanto recorte quanto popover sobre texto.
  `TextMeasurer` mede string, face e tamanho **sem `Device` nem `Queue`**, dono
  do único `FontSystem` do processo. `Renderer` se parte em `GpuContext` (um por
  processo) e `WindowSurface` (uma por janela), o que abre caminho para a
  segunda janela
- Barra de abas: `layout(&Workspace, &TabBarStyle, &mut TextMeasurer)` e
  `hit_test(&TabBarLayout, ponto)`, as duas funções puras que a
  [arquitetura](docs/arquitetura.md) promete — testáveis sem janela e sem GPU.
  A fronteira entre abas vizinhas parte o `gap` ao meio; o botão de fechar tem
  prioridade sobre o corpo da aba onde os dois se sobrepõem
- Ciclo de vida: criar herdando o `cwd`, fechar com confirmação quando há
  programa de tela cheia (RF-1.6), navegar por sequência e por índice, renomear
  inline com modo de captura, e nota no grid quando o shell sai com código
  diferente de zero (RF-1.3). `porecatu-term` ganha captura de OSC 7 e
  `Terminal::close` não-bloqueante
- Overflow, arraste e indicadores: `fit_width` encolhe o teto do rótulo por
  busca binária até o piso; `overflow_state` resolve deslocamento de rolagem e
  contagem de abas ocultas de cada lado; o arraste **não toca o `Workspace`
  real** durante o gesto — clona, aplica no clone e só efetiva ao soltar, então
  `Esc` ou soltar fora não precisam desfazer nada
- Quatro widgets de chrome, com estado puro e testado sem `winit`
  (`warning.rs`, `dialog.rs`, `context_menu.rs`, `tooltip.rs`) e pintura em
  `overlay.rs`. Os temporizadores recebem `Instant` de fora, nunca chamam
  `Instant::now()`, o que torna atraso e expiração testáveis sem dormir
- Múltiplas janelas ([ADR-0015](docs/adr/0015-multiplas-janelas.md)):
  `WindowState` por `WindowId`, com `GpuContext`, `cell_metrics` e
  `startup_directory` seguindo por processo. Janela nova nasce em cascata de
  30 px a partir da que a criou
- Temporizadores de UI por `ControlFlow::WaitUntil` — sem thread própria e sem
  loop de render: o event loop dorme até a hora exata e volta a dormir depois
- 145 testes no workspace, contra os 51 da F1

#### F1 — Terminal único

Emulador de terminal funcional, entregue em seis etapas. Não há abas, grupos,
configuração nem sessão: tudo isso vem das fases seguintes.

- `porecatu-pty`: spawn, leitura, escrita, resize e encerramento sobre
  `portable-pty` ([ADR-0004](docs/adr/0004-pty-cross-platform.md)), com
  resolução de shell default por plataforma e o ambiente do
  [ADR-0012](docs/adr/0012-identificacao-do-terminal.md) (`TERM=xterm-256color`,
  `COLORTERM`, `TERM_PROGRAM`) injetado no spawn
- `porecatu-term`: `alacritty_terminal` encapsulado
  ([ADR-0002](docs/adr/0002-motor-vte.md)) — nenhum tipo do motor atravessa a
  API pública. Snapshot de grade com buffer reusado, cor **não resolvida**,
  arena de clusters para grafema composto e `wide_spacer` para largura dupla,
  conforme a [seção 4 da arquitetura](docs/arquitetura.md)
- Três threads por terminal (leitura, escrita, observação do processo) e loop
  de render **damage-driven** ([ADR-0007](docs/adr/0007-modelo-de-threading.md)):
  terminal ocioso não gera frame, CPU em ~0%. `Wakeup` já carrega
  `(WindowId, TabId)` ([ADR-0015](docs/adr/0015-multiplas-janelas.md))
- `porecatu-render`: pipeline de quads instanciados com cantos arredondados
  via SDF e pipeline de texto via `glyphon`, com atlas de glyphs em cache
  entre frames. Primitivas são o único contrato público — o crate não conhece
  aba nem grupo
- Cinco faces do IBM Plex embutidas no binário sem subsetting
  ([ADR-0016](docs/adr/0016-fontes-embutidas.md), hoje superado pelo
  [ADR-0024](docs/adr/0024-face-de-icones.md)), com a OFL e a atribuição em
  `assets/fonts/`. A grade do terminal deriva da métrica de fonte medida
- Teclado: codificação xterm de setas, navegação e F1–F12 com modificador,
  DECCKM, `Ctrl`+letra, `Alt` prefixando ESC, bracketed paste e IME
  (`Ime::Commit` vai direto ao terminal, sem consultar keybind — tecla morta
  do ABNT2 e composição de CJK dependem disso)
  ([ADR-0008](docs/adr/0008-teclas-e-roteamento-de-input.md))
- Mouse reportado ao programa nos modos 1000/1002/1003 com encoding SGR 1006 e
  fallback X10, e a regra de conflito do
  [ADR-0013](docs/adr/0013-mouse-selecao-e-clipboard.md): `Shift` força
  seleção local sempre, que é o que permite copiar de dentro do `htop`
  (PRD-010 RF-10.1 a RF-10.3)
- Seleção nos quatro modos do motor, com recorte de espaço à direita e
  remontagem de `WRAPLINE` (RF-10.4 a RF-10.9); clipboard via `arboard`
  encapsulado num único lugar; OSC 52 com escrita permitida e leitura negada
  por default (RF-10.10 e RF-10.11); `Ctrl+Shift+C`/`V`
- Rolagem de scrollback por teclado e por roda, com tela alternativa virando
  setas (RF-10.12 a RF-10.14) e resize propagado ao motor e ao PTY
- 51 testes: golden-style de sequência VT crua, unitários puros de codificação
  de tecla e de reporte de mouse, integração de PTY e regressão do deadlock de
  fechamento no Windows

#### F0 — Esqueleto

- Workspace Cargo com os oito crates, com os `Cargo.toml` refletindo o grafo
  de dependências de [CLAUDE.md](CLAUDE.md)
- Janela `winit` + surface `wgpu`, com `alacritty_terminal = "=0.26.0"` e
  `wgpu = "=30.0.1"` travados por igualdade exata
- Toolchain pinada em `rust-toolchain.toml` (1.98.0, edition 2024), lints em
  `[workspace.lints]` e `unsafe_code = "deny"`
  ([ADR-0011](docs/adr/0011-toolchain-rust.md))
- Matriz Rust do CI acordada nas três plataformas e job canário semanal ativo

#### Documentação

- Documentação normativa completa do v1: [ADR-0001 a 0023](docs/adr/),
  [PRD-000 a 005](docs/prd/) e PRD-010 aprovados, PRD-006 a 009 em rascunho
- Decisões que faltavam para a F1 e a F2 começarem sem pendência:
  toolchain Rust pinada ([ADR-0011](docs/adr/0011-toolchain-rust.md)),
  `TERM` e capacidades anunciadas ([ADR-0012](docs/adr/0012-identificacao-do-terminal.md)),
  reporte de mouse, seleção e política de clipboard
  ([ADR-0013](docs/adr/0013-mouse-selecao-e-clipboard.md)),
  superfície de aviso, diálogo e menu de contexto
  ([ADR-0014](docs/adr/0014-superficie-de-aviso-e-dialogo.md)) e
  múltiplas janelas em escopo mínimo
  ([ADR-0015](docs/adr/0015-multiplas-janelas.md))
- [Catálogo fechado de ações](docs/reference/acoes.md), com a origem de cada
  uma — a enumeração que o ADR-0008 exigia e não existia
- [Arquitetura](docs/arquitetura.md): camadas, modelo de threading e render
  damage-driven
- [Design](docs/design/README.md) importado do canvas, com tabela de tokens,
  anatomia por componente e classificação de fases `[v1]`/`[v2]`
- [Configuração de referência](docs/config/porecatu.example.toml) comentada,
  com os valores default vindos do design
- Licenciamento sob GPL-3.0-or-later ([ADR-0010](docs/adr/0010-licenciamento.md))
- CI: verificação de documentação ativa; matriz Rust das três plataformas e
  workflow de release escritos e dormindo até existir `Cargo.toml`
- `scripts/verify-docs.py`: links, TOML, cores sem origem na especificação
  visual e cobertura da tabela de fases

- [PRD-010](docs/prd/prd-010-interacao-e-superficie-de-app.md): consolida como
  requisito o comportamento visível ao usuário que os ADR-0013 a 0016 haviam
  decidido — mouse, seleção, clipboard, rolagem, avisos, diálogos, menus de
  contexto e janelas. Não decide nada novo: dá procedência de PRD ao que só
  tinha procedência de ADR, e fecha a métrica do PRD-004 de zero chaves de
  configuração sem requisito
- [ADR-0016](docs/adr/0016-fontes-embutidas.md): as cinco faces do design
  embutidas no binário, sem o que o critério *"o binário com a config padrão
  bate com o mockup"* seria inalcançável em máquina limpa
- [Fronteira de `porecatu-term`](docs/arquitetura.md) especificada: forma do
  snapshot de grade, quem lê a config do terminal e por onde o OSC 52
  atravessa para o clipboard
- Job canário do [ADR-0011](docs/adr/0011-toolchain-rust.md) no `ci.yml`,
  dormindo junto com a matriz

### Alterado

- `png` de 0.17 para 0.18, com a adaptação de `app_icon.rs`: `Decoder::new`
  passou a exigir `BufRead + Seek` e `output_buffer_size` devolve `Option`
- `[appearance.tabs] font_size` de 12.5 para 13 — rótulo da aba e nome da
  pílula do grupo, que segue o mesmo **tamanho** mas diverge no **peso** (500,
  para o rótulo do grupo ler como bold; pedido do usuário). Itens de
  menu continuam em 12.5, token separado (`overlay.rs::MENU_ITEM_TEXT_SIZE`)
- Actions do GitHub pinadas por SHA de commit em vez de tag major flutuante,
  com a versão legível no comentário. Tag pode ser reapontada e uma release
  menor muda comportamento sem PR do Dependabot — mesma disciplina que o
  [ADR-0011](docs/adr/0011-toolchain-rust.md) aplica à toolchain Rust

### Corrigido

#### Documentação, na abertura da F6

Dívida **já paga** que continuava registrada como pendente, mais dois erros de
contagem. Achado ao auditar a documentação contra o código:

- `adr/0032` dizia "os quatro seguem previstos" sobre defaults de macOS,
  `animations = false`, roda do mouse no popover e cor hexadecimal — **três dos
  quatro** foram entregues na F4. Mesma correção na `Dívida da F3` do roadmap e
  em três caixas de estado do catálogo de ações
- `app.quit` estava listada como "sem gesto": está implementada e ligada a
  `Cmd+Q` no macOS desde a etapa 5 da F4; não ter default em Windows/Linux é
  deliberado. O que **realmente** não responde é `scrollback.to_top`/`to_bottom`
  — elas têm default embutido e entram no mapa resolvido, mas o `match` de
  despacho as devolve como não tratadas (agora RF-11.30)
- `parse_file_uri` estava descrito em tempo futuro ("corrigir na etapa 2")
  depois de corrigido
- `roadmap` dizia que o `accesskit` cobre "os três widgets"; são cinco
- `porecatu.example.toml` marcava RF-1.20/RF-1.21 como "sem desenho aprovado
  ainda", desenhados desde a §2.17 — e o `adr/0032` §2 é explícito de que
  documento assim *"está errado por definição"*
- A tabela de ADRs não marcava como **parcial** o supersede do ADR-0025
- `CLAUDE.md` dizia "mais de vinte entradas" na §4.4 da especificação visual;
  são 47

- Colapsar um grupo poderia ter passado a ser no-op com a regra do RF-2.17: a
  escada de foco do RF-1.5 move o foco para fora ao colapsar, e se ela
  devolvesse uma aba do **próprio** grupo, `activate_tab` o expandiria de volta.
  Ela não devolve — pula grupo colapsado e começa depois do índice dele —, e há
  teste de regressão fixando isso
- **Clique preso em qualquer app que peça mouse tracking** (`btop4win`, o
  Claude Code CLI): `dispatch_mouse_input` retornava cedo em todo release, então
  `input::handle_mouse_button` nunca era chamado com `pressed = false` — o
  programa recebia o `M` do press (SGR) e nunca o `m` do release, em modo nenhum.
  Regressão introduzida na etapa 6 da F2. O estado de botão apertado passa a ser
  zerado sempre no release e em `Focused(false)`, para alt-tab com o botão
  físico apertado não deixá-lo preso
- **Aba nova abria no diretório do binário**: `startup_directory` usava
  `std::env::current_dir()`, que é de onde o Porecatu foi lançado, não o
  diretório do usuário. Passa a ser `dirs::home_dir()` quando não há `cwd`
  conhecido por OSC 7 ([ADR-0017](docs/adr/0017-ciclo-de-vida-da-aba.md))
- **Vão maior, e sem cor, entre um grupo e as abas soltas ao lado do que entre
  dois grupos**: o `wrapper_padding` entrava também no run implícito, que não
  tem cápsula para absorvê-lo. Agora só entra onde há cápsula
- **Indicador de abas fora da vista** virou círculo de 18×18 com só o chevron,
  no lugar da cápsula de 34×18 com chevron e contagem — a cápsula lia como
  comprida demais para o que informa (pedido do usuário)
- Cursor do terminal invisível: `frame::GeometryBatch` guardava `Quad` e
  `RoundedQuad` em dois `Vec` separados, e a montagem de instâncias sempre
  desenhava todo `rounded` depois de todo `quads` do batch — não importa a
  ordem de chegada. O quadro arredondado do terminal (`RoundedQuad`, mesmo
  clip do cursor) acabava sempre por cima dele. `geometry` agora é um só
  `Vec<GeometryPrimitive>` ordenado, e a mesma armadilha valeria para
  qualquer fundo de célula colorido (seleção, `ls --color`), não só o
  cursor
- Cursor do terminal alto e baixo demais: desenhava com a altura de
  `metrics.height` (a altura de **linha**, com os 1.75 de
  `LINE_HEIGHT_MULTIPLIER` de folga) a partir do topo dela, sobrando bem
  abaixo do glyph — visível assim que parou de ficar escondido atrás do
  quadro do terminal (item acima). Altura passa a ser
  `font_size_px * 1.2`, a mesma proporção do `.caret-blk` do mockup
  (15/12.5) e do line-height que `text.rs` usa pra montar a caixa do
  glyph (`Metrics::new(size_px, size_px * 1.2)`), colado no topo da linha
  como o glyph também está
- Janela abrindo um console junto no Windows: faltava
  `#![windows_subsystem = "windows"]` em `src/main.rs`, então o binário
  ficava no subsistema `console` default e o Windows abria um terminal ao
  lado da janela. Sem efeito nos outros alvos — a diretiva é ignorada fora
  de `windows`
- Render do terminal e troca de aba ficaram lentos: `fits_the_grid` (o teste que
  decide se um caractere pode viajar num `TextRun` compartilhado) comparava o
  avanço **natural** do caractere contra a largura de célula já **arredondada ao
  pixel físico** por `snap_cell_metrics_to_pixel_grid`. As duas diferem por até
  meio pixel, dez vezes a tolerância, então toda célula reprovava: cada
  caractere virava um `TextRun` próprio com um shaping sem cache cada, e a grade
  inteira era re-shapada por frame — ~4000 operações de `cosmic-text` numa grade
  80x24, contra ~24. O teste agora é em **em**, contra o avanço do `'M'` da
  própria face mono, e não depende mais de tamanho de fonte nem de escala de
  janela. Os testes de `paint.rs` não pegaram porque montavam a célula sem o
  arredondamento do runtime; há um teste novo que exercita as cinco escalas
- `TextMeasurer::truncate` media cada prefixo candidato — um `Buffer` novo e um
  `shape_until_scroll` por caractere, mais um `String::clone` — e roda por aba a
  cada layout da barra, isto é por frame e a cada movimento do mouse. Passou a
  ser **um shaping**, com o corte saindo do avanço acumulado dos glyphs. O
  caminho ficou latente até a largura de aba virar fixa, quando todo título mais
  longo que o teto passou a cair nele
- `fitted_size` chamava `measure_width` sem cache para cada caractere de
  fallback, por frame — uma tela de braille do `btop` são centenas de shapings.
  Caractere único agora resolve pelo cache de `advance_em`; só cluster mede
- `terminal.font.size` de 13.0 para 14.0. A Iosevka Fixed avança 0.5 em em todo
  glyph, então `size / 2 * scale` precisa cair em pixel inteiro para a célula
  não ser arredondada; a 13 o avanço era 6.5 numa célula de 7.0. A largura de
  célula não muda (a contagem de colunas é a mesma), o glyph é que passa a
  preencher a célula
- `Workspace::group_tabs` invertia a ordem visual ao agrupar a partir de um
  grupo explícito quando a aba extraída não era a primeira dele. Bagunçava
  `self.groups` em silêncio, e era a causa real do relato de que a animação de
  colapso "só funcionava no primeiro grupo": o grupo errado recebia a geometria
  antiga
- A animação de colapso não animava o **próprio** grupo — as abas dele sumiam na
  hora (agora esmaecem) e a cápsula saltava para a largura final (agora
  interpola largura, não só posição). Só os vizinhos deslizavam
- Barra lenta com overflow: `fit_width` fazia até 24 recálculos completos da
  trilha por frame, cada um remedindo o texto de toda aba sem cache. O
  encolhimento de rótulo e de nome de pílula foi **descartado** — os dois ficam
  no teto e a trilha rola como um componente só; as chaves `min_width` e
  `label_min_width` saíram do arquivo de exemplo
- `group.create` (RF-2.4/RF-2.5) tinha modelo e testes, mas nenhum gesto de UI
  em seis etapas. Ganhou `Ctrl+Shift+G`, nome default "Novo grupo" e cor
  automática
- Deadlock ao fechar a janela no Windows: `ClosePseudoConsole` esperava o pipe
  de leitura clonado ser liberado enquanto a thread de leitura estava parada
  num `read()` síncrono nele, e o app só morria por kill externo. O terminal
  passa a só matar o processo e deixar o SO reclamar as handles no fim
- Cor de fundo saindo lavada: a surface escolhia um formato `*Srgb` por
  default e a GPU reaplicava a curva sobre valores que já vinham em espaço
  sRGB. Corrigido com `remove_srgb_suffix()` no formato da surface
- Etimologia de "Porecatu" no README: do tupi, **"salto bonito"**
