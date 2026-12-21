# ADR-0000 — Template e índice

## Índice de decisões

| # | Título | Status |
|---|--------|--------|
| [0001](0001-stack-de-gui.md) | Stack de GUI: winit + wgpu + glyphon | Aceito |
| [0002](0002-motor-vte.md) | Motor VT: crate alacritty_terminal | Aceito |
| [0003](0003-formato-de-configuracao.md) | Configuração em TOML | Aceito |
| [0004](0004-pty-cross-platform.md) | PTY cross-platform via portable-pty | Aceito · "Decisão" revista por ADR-0071 (**parcial**: o PTY vira um de dois backends) |
| [0005](0005-persistencia-de-sessao.md) | Persistência de sessão em JSON versionado | Superseded by ADR-0036 e ADR-0038 (os dois **parcialmente**) · "Quando gravar" revisto por ADR-0054 (**parcial**: só a premissa de que toda gravação é automática) |
| [0006](0006-modelo-de-abas-e-grupos.md) | Modelo de abas e grupos | Aceito · Alternativas Superseded by ADR-0053 (**parcial**: só o item "Splits/panes dentro da aba") |
| [0007](0007-modelo-de-threading.md) | Modelo de threading e render damage-driven | Aceito · uma linha das Consequências revista por ADR-0052 (**parcial**) · "Runtime async" revisto por ADR-0072 (**parcial**: `tokio` só dentro de `porecatu-ssh`) e por ADR-0104 (**parcial**: `tokio` em crate de rede folha, um runtime por crate) |
| [0008](0008-teclas-e-roteamento-de-input.md) | Keybindings e roteamento de input | Aceito |
| [0009](0009-referencia-visual-e-reconciliacao.md) | Referência visual e reconciliação com o design canvas | Superseded by ADR-0027, ADR-0028 e ADR-0032 (parcial) · §6 Superseded by ADR-0059 (**parcial**: só a forma do painel, que vira janela própria; escrever no TOML sem segunda fonte de verdade continua) |
| [0010](0010-licenciamento.md) | Licenciamento sob GPL-3.0-or-later | Aceito |
| [0011](0011-toolchain-rust.md) | Toolchain Rust pinada e política de versão | Aceito |
| [0012](0012-identificacao-do-terminal.md) | Identificação do terminal: `TERM` e capacidades anunciadas | Aceito |
| [0013](0013-mouse-selecao-e-clipboard.md) | Mouse, seleção e clipboard | Aceito · §Clipboard revisto por ADR-0115 (**parcial**: `clipboard.rs` também atende os campos de texto) · risco Wayland revisto por ADR-0122 (**parcial**: feature `wayland-data-control`) |
| [0014](0014-superficie-de-aviso-e-dialogo.md) | Superfície de aviso, diálogo e menu de contexto | Aceito · menu de contexto revisto por ADR-0070 (**parcial**: o menu de perfis, ancorado num botão) · diálogo e canais revistos por ADR-0075 (**parcial**: campo, caixa de marcar e linhas de dado; consumidores do SSH) |
| [0015](0015-multiplas-janelas.md) | Múltiplas janelas no v1, em escopo mínimo | Aceito · "Escopo" Superseded by ADR-0059 (**parcial**: uma janela sem abas, a de configurações) · "Escopo" e "Refino do ADR-0007" revistos por ADR-0090 (**parcial**: abas e grupos mudam de janela; o endereço do wakeup deixa de ser fixo no spawn) |
| [0016](0016-fontes-embutidas.md) | Fontes do design embutidas no binário | Superseded by ADR-0024 · "embutidas" revisto por ADR-0084 (**parcial**: a fonte de interface é a do sistema) |
| [0017](0017-ciclo-de-vida-da-aba.md) | Ciclo de vida e identidade da aba | Superseded by ADR-0034, ADR-0037 e ADR-0053 (os três **parcialmente**) · §6 revisto por ADR-0132 (**parcial**: dispensar o aviso do código de saída fecha o painel) · cobertura do RF-1.6 revista por ADR-0071 (**parcial**: aba SSH do cliente embutido confirma) · §6 revisto por ADR-0086 (**parcial**: último painel de aba fixada não fecha a aba) |
| [0018](0018-composicao-de-frame.md) | Composição de frame: camadas, recorte e medição de texto | Aceito |
| [0019](0019-tooltip.md) | Tooltip, o quarto widget de chrome | Aceito · gatilho revisto por ADR-0087 (**parcial**: aba fixada sempre tem tooltip) |
| [0020](0020-grupos-explicitos.md) | Grupos explícitos: multiplicidade do implícito, colapso e foco | Aceito · §2 e §3 revistos por ADR-0086 (**parcial**: fixadas na frente da ordem visual, `track_order()`, escada de foco com a zona) |
| [0021](0021-selecao-multipla-e-gestos-da-barra.md) | Seleção múltipla e gestos da barra de abas | Aceito · §4 revisto por ADR-0087 (**parcial**: o alvo do arraste ganha a zona de fixadas) · §1 e §4 revistos por ADR-0091 (**parcial**: press em aba selecionada arma o arraste da seleção; barra de outra janela é alvo) |
| [0022](0022-animacao-de-interface.md) | Animação de interface sob render damage-driven | Aceito |
| [0023](0023-editor-de-grupo.md) | Editor de grupo, o quinto widget de chrome | Superseded by ADR-0035 (parcial) |
| [0024](0024-face-de-icones.md) | Face de ícones embutida (Lucide) | Superseded by ADR-0025 |
| [0025](0025-iosevka-no-lugar-da-ibm-plex.md) | Iosevka no lugar da IBM Plex | Superseded by [ADR-0026](0026-chrome-unificado-em-iosevka-fixed.md) (**parcial**: só a família do chrome; Fixed no terminal e o recorte continuam valendo) |
| [0026](0026-chrome-unificado-em-iosevka-fixed.md) | Chrome unificado em Iosevka Fixed | Aceito · fonte do chrome revista por ADR-0084 (**parcial**: rótulos, popovers, diálogos, status e configurações passam à fonte do sistema) |
| [0027](0027-controles-de-janela-e-resize-proprios.md) | Controles de janela e resize próprios (Windows/Linux) | Aceito · botões revistos por ADR-0066 (estado pressionado) |
| [0028](0028-o-binario-como-referencia-visual.md) | O binário como referência visual | Aceito |
| [0029](0029-enum-de-acao-e-gramatica-de-tecla.md) | Enum de ação e gramática de tecla | Aceito |
| [0030](0030-escopo-do-hot-reload.md) | Escopo do hot reload | Aceito · classe A acrescida por ADR-0092 (**parcial**: `[session] restore_named_in_current_window`, a primeira classe A de `[session]`) |
| [0031](0031-temas-nomeados.md) | Temas nomeados: escopo, merge e ciclo | Superseded by ADR-0067 (**parcial**: onde o tema mora, precedência, ordem do ciclo; "tema é só cor" e ciclar sem escrever continuam) |
| [0032](0032-interface-do-v1-fechada.md) | A interface do v1 está fechada | Aceito |
| [0033](0033-job-object-encerramento-de-processo.md) | Encerramento robusto de árvore de processo (Windows) | Aceito · §3 revisto por ADR-0093 (**parcial**: a varredura ganha a amostragem do gerenciador de tarefas; `descendants_of` nas três plataformas) · Riscos (dívida Unix) revisto por ADR-0121 (**parcial**: contagem e encerramento pela varredura no Unix) |
| [0034](0034-deteccao-de-processo-ativo-para-confirmacao.md) | Detecção de processo ativo para confirmação de fechamento | Aceito · "Decisão" revista por ADR-0071 (**parcial**: conexão SSH aberta também confirma) · cobertura fora do Windows revista por ADR-0121 (**parcial**) |
| [0035](0035-selecao-de-texto-em-campo-de-nome.md) | Cursor navegável e seleção de texto no campo de nome | Aceito · §2 revisto por ADR-0115 (**parcial**: copiar, recortar e colar ganham teclas e menu) |
| [0036](0036-formato-do-arquivo-de-sessao.md) | Formato do arquivo de sessão: DTO versionado em `porecatu-session` | Aceito · `TabV1` Superseded by ADR-0053 (**parcial**: campo novo, sem subir a versão) · §1 e §6 Superseded by ADR-0054 (**parcial**: dois campos opcionais e o diretório `sessions/`) · §3 revisto por ADR-0070 (**parcial**: `profile` por painel, sem subir a versão) · §3 revisto por ADR-0086 (**parcial**: fixadas fora da sessão, `active_pinned` opcional) |
| [0037](0037-aba-nao-iniciada.md) | Aba não iniciada: o terceiro estado do ciclo de vida | Aceito · Superseded by ADR-0053 (**parcial**: só a granularidade) · §2 e §6 revistos por ADR-0075 (**parcial**: painel SSH conecta por gesto, nunca por foco nem por `lazy_restore = false`) |
| [0038](0038-fallbacks-de-cwd.md) | Diretório de trabalho sem OSC 7: fallbacks por `sysinfo` | Aceito |
| [0039](0039-convite-a-integracao-de-shell.md) | Convite à integração de shell: nota no grid, uma vez, dispensável em definitivo | Aceito · Superseded by ADR-0053 (**parcial**: só o endereço da nota) |
| [0040](0040-superficie-de-linha-de-comando.md) | Superfície de linha de comando | Aceito · §1 Superseded by ADR-0056 (**parcial**: só o idioma do texto impresso, que passa a inglês fixo) |
| [0041](0041-busca-no-scrollback.md) | Busca no scrollback: barra sobreposta no topo do quadro | Aceito · Superseded by ADR-0053 (**parcial**: só o quadro sobre o qual ela se posiciona) · §3 revisto por ADR-0115 (**parcial**: a busca consome as teclas de clipboard do campo) |
| [0042](0042-hyperlinks-osc-8.md) | Hyperlinks OSC 8: spans no snapshot, abertura sob modificador, esquemas fechados | Aceito |
| [0043](0043-arvore-de-acessibilidade.md) | Árvore de acessibilidade: `accesskit` sobre o chrome, grade fora do v1 | Aceito · acrescentado por ADR-0053 (**parcial**: nós de painel; a grade continua fora) |
| [0044](0044-empacotamento-e-release.md) | Empacotamento por plataforma e a primeira release | Superseded by ADR-0045 (**parcial**: só §3, o número da versão) · §1 e §4 Superseded by ADR-0057 (**parcial**: binário cru deixa de ser publicado; arquivos de idioma em todo artefato) |
| [0045](0045-primeira-versao-0-7-0.md) | A primeira versão publicada é `0.7.0`, não `1.0.0` | Aceito |
| [0048](0048-barra-de-status.md) | Barra de status: faixa no rodapé que encolhe a grade | Aceito · §8 Superseded by ADR-0049 (**parcial**) · §3, §5 e §8 Superseded by ADR-0052 (**parcial**) · §5 Superseded by ADR-0053 (**parcial**: a contagem de painéis volta) |
| [0049](0049-branch-git-na-barra-de-status.md) | Branch do Git na barra de status: `.git/HEAD` por `mtime`, sem estado da árvore | Aceito · §7 Superseded by ADR-0052 (**parcial**: só ahead/behind) |
| [0050](0050-tela-cheia.md) | Tela cheia por `F11`: janela `Borderless`, sem estado novo em `Config` | Aceito |
| [0051](0051-arquivo-de-projeto-porecatu.md) | Arquivo `.porecatu`: seções cruas, confiança por allowlist e escrita no PTY | Aceito · §6 Superseded by ADR-0053 (**parcial**: qual terminal recebe o comando) · §1 e §4 revistos por ADR-0086 (**parcial**: fixada aberta no arranque dispara sem `trusted_paths`) · §2, §3 e §8 revistos por ADR-0088 (**parcial**: nome de seção reservado `[icon]`) |
| [0052](0052-sincronizacao-com-o-remoto-do-git.md) | Sincronização com o remoto do Git: poll em thread, contagem por `rev-list`, integração só por clique | Aceito · §3 e §8 revistos por ADR-0101 (**parcial**: estado `Integrating` e o indicador "atualizando") |
| [0053](0053-paineis-divididos.md) | Painéis divididos: árvore binária no core, divisor que é ausência de pixel, foco pelo cursor | Aceito |
| [0054](0054-sessoes-nomeadas.md) | Sessões nomeadas: um arquivo por sessão ao lado do `session.json`, mesmo schema, restauração pelo caminho do arranque | Aceito · §6 e §8 revistos por ADR-0092 (**parcial**: uma chave de `[session]` escolhe restaurar na janela atual, acrescentando) |
| [0055](0055-botao-e-popover-de-sessoes.md) | Botão e popover de sessões: segundo botão da zona fixa, sétimo widget de chrome | Aceito |
| [0056](0056-catalogo-de-textos-da-interface.md) | Catálogo de textos da interface: arquivos TOML por idioma em disco, crate `porecatu-locale`, prosa só em `porecatu-ui` | Aceito |
| [0057](0057-idiomas-nos-artefatos.md) | Idiomas nos artefatos de release: `locales/` dentro de todo instalador, e o binário cru deixa de ser publicado | Aceito |
| [0058](0058-escrita-do-arquivo-de-configuracao.md) | Escrita do arquivo de configuração: `toml_edit`, edição por chave e gravação atômica | Aceito |
| [0059](0059-janela-de-configuracoes.md) | Janela de configurações: a primeira janela que não é um workspace de terminal | Aceito · §2 revisto por ADR-0064 (**parcial**: no Windows, modal e possuída pela janela de terminal) · §1 e §2 revistos por ADR-0080 (**parcial**: janela filha, o editor de perfil) · §3 revisto por ADR-0115 (**parcial**: teclas de clipboard e menu do campo) |
| [0060](0060-anatomia-da-tela-de-configuracoes.md) | Anatomia da tela de configurações: guia lateral, painel de opções e os controles que faltavam | Aceito — aval visual em 2026-10-02 · acrescentado por ADR-0075 (**parcial**: grupo "Perfis", com lista e formulário) · revisto por ADR-0080 (**parcial**: formulário sai do painel) |
| [0061](0061-imagem-de-fundo-do-terminal.md) | Imagem de fundo do terminal: `image` para decodificar, primitiva de imagem no render, alfa multiplicado | Aceito |
| [0062](0062-imagem-de-fundo-da-janela.md) | Imagem de fundo da janela: cabeça da camada da grade, recorte por quadro e estado em dois slots | Aceito · §4 Superseded by ADR-0063 (**parcial**: sem furo até o desktop com imagem da janela) |
| [0063](0063-imagem-da-janela-sem-furo-ate-o-desktop.md) | Imagem da janela sem furo até o desktop | Aceito |
| [0064](0064-janela-de-configuracoes-modal.md) | Janela de configurações modal, possuída pela janela de terminal | Aceito · §4 revisto (no X11, tipo diálogo para flutuar em gerenciador tiling) · §2 revisto por ADR-0080 (**parcial**: modalidade encadeada do editor de perfil) · §4 revisto por ADR-0124 (**parcial**: modalidade lógica fora do Windows) |
| [0065](0065-fonte-unica-para-terminal-e-chrome.md) | Fonte única para terminal e chrome: `[terminal.font]` vale para a barra de abas | Aceito · família revista por ADR-0084 (**parcial**: a barra de abas usa a fonte do sistema) · tamanho revisto por ADR-0119 (**parcial**: o da fonte do sistema, não `[terminal.font] size`) |
| [0066](0066-estado-pressionado-dos-botoes-de-janela.md) | Estado pressionado dos botões de janela | Aceito · cores revistas por ADR-0067 (fundos translúcidos) |
| [0067](0067-temas-em-arquivos-proprios.md) | Temas em arquivos próprios (`thm_*.toml`), cor só no tema, botões de janela translúcidos | Aceito |
| [0068](0068-efeito-acrilico-no-fundo-do-terminal.md) | Efeito acrílico no fundo do terminal: desfoque da camada da janela em passe próprio, amostrado por quadro | Aceito — aval visual pendente |
| [0069](0069-hover-e-pressionado-dos-botoes-da-zona-fixa.md) | Hover e pressionado dos botões da zona fixa (sessões e configurações): quadrado arredondado revelado, disparo no release | Aceito |
| [0070](0070-perfis-de-aba.md) | Perfis de aba: lista em `[profiles]`, `[shell]` como perfil padrão implícito, identificador no painel, menu no clique direito do `+` | Aceito — aval visual pendente · §1 revisto por ADR-0072 (**parcial**: `type = "ssh"` aceito, com campos próprios) |
| [0071](0071-backend-de-terminal.md) | Backend de terminal: o PTY local passa a ser uma de duas implementações de um trait interno de `porecatu-term`, e o motor sobrevive à troca de backend | Aceito |
| [0072](0072-cliente-ssh-embutido.md) | Cliente SSH embutido: `russh` com `ring` num crate novo `porecatu-ssh`, runtime `tokio` isolado dentro dele, perfil `ssh` em `[[profiles.list]]` | Aceito · regra "único crate com `tokio`" revista por ADR-0104 (**parcial**: `porecatu-remote` também, com runtime próprio) |
| [0073](0073-credenciais-no-cofre-do-sistema.md) | Credenciais SSH no cofre do sistema: `keyring` dentro de `porecatu-ssh`, entrada por destino, gravada só depois de aceita | Aceito · isolamento do `keyring` revisto por ADR-0104 (**parcial**: módulo `vault` próprio em `porecatu-remote`) |
| [0074](0074-verificacao-da-chave-do-host.md) | Verificação da chave do host: `~/.ssh/known_hosts` do OpenSSH, leitura pelo `ssh-key`, casamento próprio, só acréscimo | Aceito |
| [0075](0075-superficies-de-ui-do-ssh.md) | Superfícies de UI do SSH: diálogo com campo mascarado e linhas de dado, pergunta que espera o foco da aba, grupo "Perfis" na tela de configurações | Aceito — aval visual pendente · §6 revisto por ADR-0080 (**parcial**: formulário em janela própria, lápis na linha) · §7 revisto por ADR-0131 (**parcial**: `Match` é lido, não recusa mais o arquivo) · §1 revisto por ADR-0115 (**parcial**: o campo mascarado ganha o menu do campo, com Copiar e Recortar esmaecidos) |
| [0076](0076-reconexao-automatica.md) | Reconexão automática: keepalive de 15 s, cinco tentativas em 1-2-4-8-16 s decididas por estado puro em `porecatu-ui`, uma reconexão por conexão | Aceito |
| [0077](0077-avisos-do-app-em-dialogo-modal.md) | Avisos do app em diálogo modal, no lugar de nota escrita no grid | Aceito |
| [0078](0078-largura-e-quebra-de-texto-do-dialogo.md) | Largura e quebra de texto do diálogo: piso 360, teto 720, nunca reticências | Aceito |
| [0079](0079-botao-de-menu-do-app.md) | Botão de menu do app: zona fixa à esquerda, com a caixa de uma aba solta e o ícone do app; hover e pressionado, sem ação | Aceito · decisões 2 e 6 revistas por ADR-0087 (**parcial**: `track_shift` soma a zona de fixadas); decisão 3 revista: sem fundo e sem borda, hover e pressionado do botão de configurações · decisão 5 revista por ADR-0095 (**parcial**: o botão alterna o gerenciador de tarefas) · aparência revista por ADR-0096 (**parcial**: estado ligado, com sombra interna) |
| [0080](0080-editor-de-perfil-em-janela-propria.md) | Editor de perfil em janela própria: formulário em coluna, modal sobre a tela de configurações, OK que só leva às pendências | Aceito — aval visual pendente · §5 revisto por ADR-0115 (**parcial**: teclas de clipboard e menu do campo) |
| [0081](0081-disparo-no-release-para-botoes-e-itens.md) | Disparo no release para botões e itens: o press arma, o release sobre o mesmo alvo age; clique fora, texto e gestos de terminal seguem no press | Aceito — aval visual do estado pressionado pendente |
| [0082](0082-botoes-da-barra-com-o-tamanho-do-botao-de-menu.md) | Botões da barra com o tamanho do botão de menu do app: sessões, configurações e "+" avulso em 40×40; "+" de grupo fica 30×30; zona fixa de 94 para 98px | Aceito — aval visual pendente |
| [0083](0083-gap-entre-os-botoes-da-zona-fixa.md) | Gap entre os botões da zona fixa: `window_controls.gap` de 6 para 3px, entre sessões, configurações e botões de janela; zona fixa de 98 para 92px | Aceito — aval visual pendente |
| [0084](0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md) | Fonte do sistema no chrome e ajustes da barra de abas: sem botões de overflow, rótulo de grupo sem fundo e com pontos no colapso, aba de grupo sem borda, aba de 209px, hover no "x", centragem pela altura de versal, clique só dentro da trilha | Aceito — aval visual do dono (Windows) · ponto agregado do grupo colapsado revisto por ADR-0085 · fonte do chrome no Linux revista por ADR-0123 (**parcial**: a família do ambiente gráfico) · §1 revisto por ADR-0128 (**parcial**: o grupo colapsado mostra um ícone de monitor por aba, não um ponto) |
| [0085](0085-ponto-por-aba-no-grupo-colapsado-e-margem-do-x.md) | Atividade no ponto da aba do grupo colapsado (sem ponto agregado) e margem direita do "x" igual à vertical: 8px na aba solta, 5px na de grupo | Aceito — aval visual do dono (Windows) · §1 revisto por ADR-0128 (**parcial**: o ponto da aba com atividade é o ícone `monitor-dot`) |
| [0086](0086-abas-fixadas-modelo-arquivo-e-ciclo-de-vida.md) | Abas fixadas: lista própria no `Workspace`, arquivo `pinned.json` ao lado da sessão, abertura uma vez por execução e fixar como gesto de confiança | Aceito · §2 revisto por ADR-0090 (**parcial**: ordem da lista quando uma fixada muda de janela) |
| [0087](0087-zona-de-abas-fixadas-na-barra.md) | Zona de abas fixadas: caixas de aba solta à direita do botão do app, fora do recorte da trilha | Aceito — aval visual do dono pendente · §5 revista por ADR-0089 (**parcial**: fileira vazia tem ranhura de soltura no arraste) · §5 revista por ADR-0091 (**parcial**: zona de outra janela é alvo) |
| [0088](0088-icone-da-aba-fixada.md) | Ícone da aba fixada: seção reservada `[icon]` no `.porecatu`, `icon.png`, ícone do app; resolução e decodificação fora da main thread | Aceito |
| [0089](0089-ranhura-de-soltura-com-o-botao-do-app-oculto.md) | Ranhura virtual de soltura da zona de fixadas com o botão do app oculto | Aceito |
| [0090](0090-transferencia-de-abas-entre-janelas.md) | Transferência de abas e grupos entre janelas: extrair e inserir no core, endereço do wakeup numa célula do painel, `TabId` novo no destino | Aceito |
| [0091](0091-arraste-entre-janelas.md) | Arraste entre janelas: ponto global pela captura implícita, alvo pela ordem de foco, fantasma que salta de barra, destacar numa janela nova e arraste da seleção | Aceito — aval visual do dono pendente |
| [0092](0092-restauracao-nomeada-na-janela-atual.md) | Restauração nomeada na janela atual: chave `[session] restore_named_in_current_window`, acréscimo pelo `insert_detached_*` do core, mesmo arranque de runtimes | Aceito · §4 e §6 revistos por ADR-0102 (**parcial**: o terminal parado, sozinho na janela, é fechado) |
| [0093](0093-medicao-de-processos-do-gerenciador.md) | Medição de processos do gerenciador de tarefas: amostrador em `porecatu-pty`, pedido pelo relógio da UI, uma thread só enquanto houver gerenciador aberto | Aceito · §4 e §6 revistos por ADR-0098 (**parcial**: o amostrador também vive com `background_monitoring` ligada e alimenta o histórico de toda janela) · §4 e §5 revistos por ADR-0100 (**parcial**: relógio ancorado, amostrador lento esperado, varredura em duas passadas e CPU por tempo acumulado) |
| [0094](0094-polilinha-e-area-no-render.md) | Polilinha e área no render: segmentos instanciados com SDF de segmento, área por faixas verticais | Aceito |
| [0095](0095-gerenciador-de-tarefas-modo-da-janela.md) | Gerenciador de tarefas como modo da janela: estado em `WindowState`, ação `task_manager.toggle`, captura de entrada, lista derivada da amostra e chave `[task_manager] history_seconds` | Aceito · §2 e §9 revistos por ADR-0098 (**parcial**: fechar não derruba o amostrador com a chave ligada; segunda chave e segunda opção) · §1 e §6 revistos por ADR-0099 (**parcial**: ponto além do período no histórico e folga no topo da escala) · §6 revisto por ADR-0100 (**parcial**: limiar da lacuna de 1,5 s para 3,5 s) |
| [0096](0096-anatomia-do-gerenciador-de-tarefas.md) | Anatomia do gerenciador de tarefas e do botão do app ligado | Aceito — aval visual do dono dado · §6 item 2 revisto por ADR-0097 e depois por ADR-0127 (**parcial**: o estado ligado é uma borda preta de 1px, não uma sombra) · §4 revisto por ADR-0098 (**parcial**: rodapé da lista com a alternância, aval pendente) · §2 e §4 revistos por ADR-0099 (**parcial**: folga no topo da escala e respiro vertical da lista, aval dado) |
| [0097](0097-sombra-interna-do-botao-do-app-ligado.md) | Sombra interna do botão do app ligado: mais opaca, nas bordas de cima e esquerda | Superseded by ADR-0127 |
| [0098](0098-monitoramento-em-segundo-plano-do-gerenciador.md) | Monitoramento em segundo plano do gerenciador de tarefas: chave `[task_manager] background_monitoring` e alternância no rodapé da lista | Aceito — aval visual do dono pendente |
| [0099](0099-ajustes-de-escala-e-lista-do-gerenciador.md) | Ajustes dos gráficos e da lista do gerenciador de tarefas: ponto além da borda, folga no topo da escala e respiro vertical da lista | Aceito — aval visual do dono pendente |
| [0100](0100-amostragem-do-gerenciador-sob-carga.md) | Amostragem do gerenciador de tarefas sob carga: CPU por tempo acumulado, varredura em duas passadas, relógio ancorado e lacuna tolerante (3,5 s) | Aceito — verificado só por teste automatizado |
| [0101](0101-indicador-de-atualizacao-do-pull-na-barra-de-status.md) | Indicador de atualização do `pull` na barra de status: estado `Integrating`, arco girando e a exceção ao RF-9.8 | Aceito — verificado só por teste automatizado; aval visual do dono pendente |
| [0102](0102-fechar-o-terminal-parado-ao-restaurar-na-janela-atual.md) | Fechar o terminal parado ao restaurar uma sessão na janela atual | Aceito — verificado só por teste automatizado |
| [0103](0103-acesso-remoto-tres-partes-e-protocolo-externo.md) | Acesso remoto: três partes, o desktop como host e o protocolo num repositório próprio | Aceito — implementado; verificado só por teste automatizado |
| [0104](0104-crate-porecatu-remote.md) | Crate `porecatu-remote`: folha com `tokio` e `keyring` próprios, fronteira síncrona com `porecatu-ui` | Aceito — implementado; verificado só por teste automatizado |
| [0105](0105-espelhamento-da-grade-e-input-remoto.md) | Espelhamento da grade e input remoto: snapshot do motor no ritmo do relógio da UI, diff fora da main thread, teclas pelo codificador local | Aceito — implementado; verificado só por teste automatizado |
| [0106](0106-pareamento-identidade-e-autorizacao.md) | Pareamento, identidade e autorização: QR na tela de configurações, confirmação no desktop, lista de aparelhos escrita só por gesto | Aceito — implementado; verificado só por teste automatizado |
| [0107](0107-acoes-remotas-sobre-o-workspace.md) | Ações remotas sobre o workspace: o caminho do menu de contexto, alvo explícito, sem foco e sem diálogo no desktop | Aceito — implementado; verificado só por teste automatizado · §2 revisto pelo 0109 e restabelecido pelo 0111 |
| [0108](0108-superficies-de-ui-do-acesso-remoto.md) | Superfícies de UI do acesso remoto: grupo nas configurações, QR em `Quad`s, diálogo de pareamento e botão de aparelhos conectados na zona fixa | Aceito — implementado; verificado só por teste automatizado; aval visual do dono pendente |
| [0109](0109-o-celular-muda-a-aba-ativa-do-desktop.md) | O celular muda a aba ativa do desktop: ações com a ativação do gesto local e `activate-tab` | Superseded by ADR-0111 |
| [0110](0110-mascara-de-modal-nas-janelas-bloqueadas.md) | Máscara de modal nas janelas bloqueadas: a cor do overlay do diálogo, com fade | Aceito — implementado; verificado só por teste automatizado; aval visual do dono pendente · §1 revisto por ADR-0124 (**parcial**: máscara nas janelas de terminal em toda plataforma) |
| [0111](0111-o-celular-nao-muda-a-aba-ativa-do-desktop.md) | O celular não muda a aba ativa do desktop | Aceito — implementado; verificado só por teste automatizado |
| [0112](0112-indicador-de-aba-vista-pelo-celular.md) | Indicador de aba vista pelo celular: o ícone de aparelho ao lado do "x" | Aceito — implementado; verificado só por teste automatizado; aval visual do dono pendente |
| [0113](0113-restaurar-sessao-nomeada-pelo-celular.md) | Restaurar sessão nomeada pelo celular: a restauração do popover, sem foco, sem ativar e sem fechar | Aceito — implementado; verificado só por teste automatizado |
| [0114](0114-nova-aba-solta-pelo-celular.md) | Nova aba solta pelo celular: `new-tab` com `group: null` | Aceito — implementado; verificado só por teste automatizado |
| [0115](0115-copiar-recortar-e-colar-nos-campos-de-texto.md) | Copiar, recortar e colar nos campos de texto: teclas do sistema, colar numa linha só e menu de clique direito | Aceito — implementado; verificado ao vivo só no Windows (parcial); aval visual do dono pendente |
| [0116](0116-glyph-de-fallback-encaixado-pela-tinta.md) | Glyph de fallback encaixado pela tinta, com transbordo para a célula vazia | Proposto — implementado; smoke test só no Windows; aval visual do dono pendente |
| [0117](0117-recorte-da-iosevka-sem-largos-e-espremidos.md) | Recorte da Iosevka sem os caracteres largos e os símbolos espremidos | Proposto — implementado; smoke test só no Windows; aval visual do dono pendente · revisa ADR-0025 (**parcial**) |
| [0118](0118-botoes-de-rolagem-da-barra-de-abas-cheia.md) | Botões de rolagem da barra de abas cheia: retangulares, de cima a baixo, com hover e clique | Proposto — implementado; verificado só por teste automatizado; aval visual do dono pendente · revisa ADR-0084 §1 (**parcial**) |
| [0119](0119-tamanho-da-fonte-da-barra-de-abas-segue-o-sistema.md) | Tamanho da fonte da barra de abas segue o sistema: rótulo da aba, nome do grupo e renomear com o tamanho padrão da fonte do sistema, não `[terminal.font] size` | Superseded by ADR-0123 |
| [0120](0120-aceleracao-de-gpu-no-linux-display-handle-e-preferencia-de-energia.md) | Aceleração de GPU no Linux: display handle na `Instance` e preferência de energia baixa | Proposto — implementado; verificado ao vivo no Linux (X11, Intel Haswell) em instância de teste isolada; aval do dono pendente |
| [0121](0121-arvore-de-processo-no-unix-pela-varredura.md) | Árvore de processo no Unix: contagem e encerramento pela varredura, a árvore antes da raiz | Aceito — verificado ao vivo no Linux (X11); macOS só por compilação |
| [0122](0122-clipboard-no-wayland-pelo-data-control.md) | Clipboard no Wayland pelo protocolo data-control do `arboard` | Aceito — verificado ao vivo em sway aninhado; GNOME/KDE reais não |
| [0123](0123-fonte-de-interface-lida-do-sistema.md) | Fonte de interface lida do sistema: tamanho da barra de abas lido do sistema em toda plataforma (registro no Windows, `NSFont` no macOS, ambiente gráfico no Linux) e família do ambiente gráfico no Linux | Aceito — verificado num GNOME 48 headless; Windows, macOS, GNOME físico e KDE real não · substitui ADR-0119 · revisa ADR-0084 §6 (**parcial**) |
| [0124](0124-modalidade-logica-das-janelas-de-terminal.md) | Modalidade lógica das janelas de terminal fora do Windows: input e fechar descartados com a tela de configurações aberta, máscara em toda plataforma | Aceito — verificado num GNOME 48 headless (Wayland); X11 e macOS só por teste · revisa ADR-0064 §4 e ADR-0110 §1 (**parcial**) · §4 revisto por ADR-0125 (**parcial**: diálogo modal com pai no Linux) |
| [0125](0125-tela-de-configuracoes-como-dialogo-modal-no-linux.md) | Tela de configurações como diálogo modal no Linux: `set_parent` + `xdg_dialog_v1.set_modal` (Wayland) e `WM_TRANSIENT_FOR` + `_NET_WM_STATE_MODAL` (X11), por patch do `winit` 0.30.13 vendorizado | Aceito — verificado num GNOME 48 headless (Wayland e Xwayland); i3, KDE, sway e GNOME físico não; aval visual do dono pendente · revisa ADR-0124 §4 (**parcial**) |
| [0126](0126-gerenciador-de-mosaico-e-editor-de-perfil-no-x11.md) | Gerenciador de mosaico: só o botão de fechar na barra; e a tela de configurações sem alvo de ponteiro sob o editor de perfil no X11 | Aceito — verificado no i3 (X11); aval visual dado |
| [0127](0127-borda-do-botao-do-app-ligado.md) | Botão do app ligado: borda preta de 1px no lugar da sombra interna, que quebrava em escala fracionária | Aceito — verificado só por teste automatizado; aval visual do dono pendente |
| [0128](0128-icone-por-aba-no-grupo-colapsado.md) | Grupo colapsado: um ícone de monitor por aba (`monitor`, `monitor-dot` com atividade, `monitor-smartphone` com celular vendo, que vence), no lugar do ponto | Aceito — verificado só por teste automatizado; aval visual do dono pendente · caixa, clique e largura revistos por ADR-0129 (**parcial**: o ícone é um botão quadrado) |
| [0129](0129-icone-da-aba-colapsada-como-botao.md) | Grupo colapsado: o ícone de cada aba é um botão quadrado (hover, pressionado) que expande o grupo e ativa a aba | Aceito — verificado só por teste automatizado; aval visual do dono pendente |
| [0130](0130-paleta-de-grupos-material-400.md) | Paleta de grupos: dez cores, tom 400 do Material Design, numa fileira só no editor (popover de 380px) | Aceito — verificado só por teste automatizado; aval visual do dono pendente |
| [0131](0131-importar-ssh-config-com-match.md) | Importar do `~/.ssh/config` lendo `Match`: `ssh2-config` 0.10, critérios decididos pelo leitor, os demais desabilitam só o bloco que alcançam | Aceito — verificado só por teste automatizado; aval visual do dono pendente · revisa ADR-0075 §7 (**parcial**) |
| [0132](0132-dispensar-o-aviso-do-codigo-de-saida-fecha-o-painel.md) | Dispensar o aviso do código de saída fecha o painel morto (a aba, se era o último; a fixada continua `Exited`) | Aceito — verificado só por teste automatizado · revisa ADR-0017 §6 (**parcial**) |

## Convenção

- Numeração sequencial de quatro dígitos, nunca reaproveitada.
- **0046 e 0047 não existem.** Foram escritos (largura de ícones tipo-emoji e desenho nativo de box drawing) e revertidos junto com o código que os acompanhava, antes de qualquer um dos dois chegar ao histórico. Os números ficam vagos, pela regra acima: quem os retomar escreve um ADR novo, com número novo.
- Nome do arquivo: `NNNN-titulo-em-kebab-case.md`.
- Status possíveis: `Proposto`, `Aceito`, `Rejeitado`, `Superseded by ADR-NNNN`.
- Decisão aceita não se edita. Para mudar, escreva um ADR novo com `Supersedes: ADR-NNNN` e marque o antigo. Correção de erro factual ou de clareza no texto é permitida; mudança de decisão, não.
- Ao adicionar um ADR, atualize a tabela acima e, se a decisão aparecer lá, a lista "Stack travada" do [CLAUDE.md](../../CLAUDE.md). *(Correção de fato: esta linha apontava para uma tabela de stack no README, que não existe.)*

---

## Template

```markdown
# ADR-NNNN — Título

**Status:** Proposto | Aceito | Rejeitado | Superseded by ADR-MMMM
**Data:** AAAA-MM-DD
**Relacionados:** ADR-XXXX, PRD-YYY

## Contexto

Qual é a força em jogo. O que torna esta decisão necessária agora, e o que
acontece se ela não for tomada. Requisitos e restrições concretos, não
generalidades.

## Decisão

O que foi decidido, em voz ativa e no presente. Uma frase, se possível.
Depois, os detalhes que a tornam acionável.

## Alternativas consideradas

Para cada alternativa séria: o que era, por que era plausível, e o motivo
específico de não ter sido escolhida. Alternativa sem motivo de rejeição
não é alternativa considerada, é enfeite.

## Consequências

### Positivas
### Negativas
### Riscos e mitigação

| Risco | Probabilidade | Impacto | Mitigação |
|---|---|---|---|
```
