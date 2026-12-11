# Especificação visual

Registro dos valores de aparência do chrome. **O binário é a referência normativa** desde o [ADR-0028](../adr/0028-o-binario-como-referencia-visual.md): este documento descreve o que a build com a configuração padrão desenha, e é atualizado quando ela muda — no mesmo PR que a muda. Os PRDs continuam normativos para **comportamento** (ADR-0009 §1, na metade que segue em vigor).

**Origem dos valores.** Eles nasceram do canvas ([`Terminal Multiplataforma.dc.html`](Terminal%20Multiplataforma.dc.html), cópia verbatim) e a maior parte continua intacta. Onde o binário divergiu — quase sempre por pedido direto do usuário depois de ver a barra em tela —, **vale o valor do binário**, e a mudança está registrada na [seção 4.4](#44-histórico-de-decisões-visuais). Nenhum valor é inventado na implementação: o que entra em código entra aqui e no [`porecatu.example.toml`](../config/porecatu.example.toml) na mesma leva.

> **Nenhuma mudança de aparência sem aval do dono do produto** (ADR-0028 §4). A seção 4.4 é histórico, não lista de tarefas: nada nela autoriza mexer na interface.

> **Aviso de fase.** O mockup contém elementos que **não são do v1**, e para o que é `[v1]` ele é referência **histórica** — divergência entre ele e o binário não é bug. Antes de implementar qualquer coisa daqui, consulte a [tabela de fases](#3-tabela-de-fases). Perfis, paleta de comandos e a faixa de identidade da barra de título são todos `[v2]`. O **painel de configurações** saiu dessa lista pelo [PRD-016](../prd/prd-016-tela-de-configuracoes.md), como janela própria e não como o drawer do canvas; a §2.12 ainda descreve o drawer até o PR que mudar o binário ([ADR-0060](../adr/0060-anatomia-da-tela-de-configuracoes.md)). A **barra de status** deixou de ser: entrou no produto pelo [ADR-0048](../adr/0048-barra-de-status.md), fora da ordem de fases. Os **painéis divididos** também, pelo [ADR-0053](../adr/0053-paineis-divididos.md) — mas o **cabeçalho de painel** que o canvas desenha junto com eles continua `[v2]`, e por decisão de não fazer, não por fase.

---

## 1. Tokens

### 1.1 Tipografia

| Uso | Família | Pesos | Onde |
|---|---|---|---|
| Interface | **fonte do sistema** (`FontFace::System`: Segoe UI no Windows, Helvetica Neue no macOS, no Linux a do ambiente gráfico (GNOME, KDE, XFCE, MATE ou `settings.ini` do GTK) e, sem ela, a `sans-serif` do fontconfig, a do `fc-match sans-serif` — [ADR-0123](../adr/0123-fonte-de-interface-lida-do-sistema.md)) | 400, 600 | rótulos de aba e de grupo, menus, popovers, tooltip, diálogos, avisos, barra de status, configurações e edição de perfil |
| Monoespaçada | `Iosevka Fixed` | 400, 500 | conteúdo do terminal, badges, chips de tecla, campo da busca, campo de senha mascarado |
| Ícones | `Lucide` | — | fechar, nova aba, chevrons dos seletores |

> **Revisão ([ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md)):** a interface **deixou** de usar a Iosevka e passou à fonte de interface do sistema, que não é embutida e não tem chave de configuração (o tamanho continua `[terminal.font] size`). Peso 400 no texto e **600** (`SemiBold`) no nome do grupo e nos títulos, porque a Segoe UI não tem 500. O texto de uma run `System` é deslocado no render para o centro da altura de versal cair onde o chrome mira (`origem + size_px / 2`) — a Segoe UI, de ascent alto, saía 1 a 2px baixa. O parágrafo a seguir é o que valia antes.

Interface e conteúdo do terminal usavam a **mesma família** desde o [ADR-0026](../adr/0026-chrome-unificado-em-iosevka-fixed.md): o [ADR-0025](../adr/0025-iosevka-no-lugar-da-ibm-plex.md) tinha trocado IBM Plex Sans/Mono por Iosevka Aile/Fixed, mas Aile e Fixed são desenhadas diferente dentro da mesma superfamília (Aile é a variante proporcional/humanista) — lado a lado na barra, a diferença de desenho lia como duas fontes, não como uma identidade só. O peso 600 (`SemiBold`) saiu de uso: a Fixed recortada só embute 400/500. O **mockup ainda mostra IBM Plex** e não será regerado (ADR-0028) — registro na seção 4.4.

Fallback de UI: a cadeia da plataforma (`cosmic-text`). Fallback mono: `monospace`.

> **Estas faces são embutidas no binário** (Iosevka Fixed 400/500 e Lucide; a fonte de interface do sistema **não**) ([ADR-0016](../adr/0016-fontes-embutidas.md)): nenhuma delas vem instalada por default em Windows, macOS ou Linux, e sem embuti-las a aparência mudaria de máquina para máquina — métrica de fonte diferente muda largura de célula, de aba e onde o título trunca. Itálico e negrito fora desses pesos seguem sintetizados (RF-5.4). A cadeia de fallback (Nerd Font, emoji, CJK) **não** é embutida e continua vindo do sistema.

| Tamanho | Uso |
|---|---|
| 19px / 500 | título da tela de nova aba |
| 15px / 500 | título do painel de configurações |
| 14.5px | campo de busca da paleta de comandos |
| 14px | **conteúdo do terminal** (`[terminal.font] size`; o zoom de sessão muda só a grade) |
| fonte do sistema (fallback 12px no Windows) | **rótulo da aba** (peso 400), **nome do grupo** (peso **600**, `SemiBold` — lê como bold; ver seção 4.4) e **campo de rename da aba** — um valor só, o **tamanho da fonte de interface lido do sistema** (`tab_bar::system_ui_font_size`; sem leitura, `SYSTEM_UI_FONT_FALLBACK_PX`: 12 no Windows, 13 no macOS, 13.33 nas demais), que **não** segue `[terminal.font] size` ([ADR-0123](../adr/0123-fonte-de-interface-lida-do-sistema.md), que substitui o [ADR-0119](../adr/0119-tamanho-da-fonte-da-barra-de-abas-segue-o-sistema.md), que revê o [ADR-0065](../adr/0065-fonte-unica-para-terminal-e-chrome.md)); a **família** é a fonte do sistema ([ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md)) |
| 13px | nome de perfil, item de resultado, campo de nome de grupo |
| 12.5px | itens de menu |
| 12px | nome do app |
| 11px | subtítulo da barra de título, título do painel, descrição de toggle |
| 10.5px | barra de status, comando do perfil |
| 10px | contador do grupo, rótulo de seção (uppercase, `letter-spacing: .7px`) |
| 9.5px | chips de tecla |
| 9px | badge de perfil (`letter-spacing: .4px`) |
| 8px | glyph do logotipo |
| **20px de em** | **todo ícone do chrome** (`chrome::ICON_EM_SIZE`) — é a em, não o desenho: o Lucide preenche ~0.6 dela, então o ✕ sai em 11.8px. Configurações usa `0.8 ×` da em e os botões de janela `0.7 ×`, para o desenho bater com o do "+" |

Terminal: **14px** (espec. original pedia 12.5px; foi a 13 por pedido do usuário na F3 e a 14 depois, para o avanço cair em pixel inteiro -- a Iosevka Fixed avança 0.5 em em todo glyph, então `size / 2 * scale` precisa ser inteiro para a célula não ser arredondada), `line-height: 1.75`.

### 1.2 Superfícies

| Token | Valor | Onde |
|---|---|---|
| Fundo do desktop | `#08090b` | fora da janela (só no mockup) |
| Janela | `#15181d` | corpo da janela |
| Barras | `#1b1f26` | barra de título, barra de abas, barra de status |
| Terminal | `#0f1216` | área de conteúdo e fundo do painel |
| Aba ativa | `#282e37` | |
| Aba inativa | `#191d23` | |
| Pílula de grupo | `#1f242c` | **fora de uso** — a pílula é pintada com a cor cheia do grupo (§2.4) |
| Contador do grupo | `#12151a` | também o botão de busca e o traço do "+", do nome e dos pontos de aba colapsada que caem sobre a cápsula de cor cheia (§2.4, §2.6) |
| Popover | `#1a1e25` | menu de perfis, editor de grupo, paleta de comandos |
| Drawer | `#171b21` | painel de configurações (`[appearance.settings] panel_background`, tematizável por `[settings]` de um `thm_*.toml`, como a linha `#1c2028`, o chip `#1e232b` e o separador do rodapé `#23272f`) |
| Campo de rename | `#0e1116` | |
| Cartão de perfil | `#161a20` (hover `#1b2028`) | tela de nova aba |
| Linha de perfil | `#1c2028` | configurações |
| Hover de menu | `#242a33` | |
| Hover de aba/botão | `#262b34` · `#252a33` · `#39404b` · `#1e232b` · `#262c35` | por componente, ver anatomia |
| Botão de janela | `#ffffff` a `.10` (hover) · `#ffffff` a `.16` (pressionado) | minimizar e maximizar/restaurar (§2.2.1). Translúcido: o que está atrás da barra continua aparecendo. No tema claro, `#000000` com os mesmos alfas ([ADR-0067](../adr/0067-temas-em-arquivos-proprios.md)) |
| Hover destrutivo | `#2e2224` | "Fechar grupo" |
| Chips de tecla | `#1d222a` · `#1e232b` · `#232830` | por componente |
| Vidro (rim) | `#ffffff` a `.16` | borda translúcida de 1px da cápsula do grupo (§2.3); a pílula não tem mais a dela (§2.4) |
| Sombra em camadas | preto a `.16` / `.10` / `.06` | três `RoundedQuad` empilhados (spread 1/2.5/4.5, offset Y 1/2/3) sob a cápsula de grupo, a aba solta e o quadro do terminal (§2.3, §2.5, §2.7). É a aproximação de sombra do projeto: a sombra **não** usa o passo de desfoque. Há um passo de desfoque em `porecatu-render`, mas **só para o efeito acrílico** (§2.7, [ADR-0068](../adr/0068-efeito-acrilico-no-fundo-do-terminal.md)), que revoga o "sem passo de filtro" apenas para ele — reaproveitá-lo para a sombra ou para o hover exigiria ADR próprio |
| Borda do botão ligado | preto a `.32`, 1px | o botão de menu do app ligado (§2.2 item 0): a borda do próprio `RoundedQuad`, um anel preto de 1px por dentro do contorno, acompanhando o canto (`chrome::ON_BUTTON_BORDER_WIDTH`/`ON_BUTTON_BORDER_ALPHA`, [ADR-0127](../adr/0127-borda-do-botao-do-app-ligado.md), que substitui a sombra interna do [ADR-0097](../adr/0097-sombra-interna-do-botao-do-app-ligado.md)) |

### 1.3 Bordas

| Token | Valor | Onde |
|---|---|---|
| Janela / divisor de popover | `#2a2f38` | também borda esquerda do drawer |
| Separador de barra | `#23272f` | base da barra de título e de abas, topo da status, gap entre painéis — as três do canvas; o binário não pinta nenhuma (§2.7.1, §2.8, §4.4) |
| Borda de controle | `#262b34` | botões da barra, borda de card e de linha de perfil |
| Borda de popover | `#2e343e` | |
| Borda da aba ativa | `#39404b` | também hover do botão de busca. **2px** em todo estado (§2.5) |
| Borda da aba inativa | `#22262e` | **2px**, como a ativa |
| Borda da pílula | `#2b313b` | **fora de uso** — a borda da pílula é o rim de vidro (§1.2, §2.4) |
| Borda de input | `#333a45`, foco `#5ed3bc` | |
| Separador de painel | `#1c2027` | base do cabeçalho do painel |
| Card de perfil hover | `#3b434f` | também ponto de painel sem foco |

### 1.4 Texto

| Token | Valor | Uso |
|---|---|---|
| Máximo | `#eaeef3` · `#eef2f4` | rótulo da aba ativa, anel do swatch selecionado |
| Alto | `#e6eaef` · `#e4e8ee` | títulos de painel, input |
| Padrão | `#dfe4ea` · `#d7dce3` | itens de menu |
| Corpo | `#c7ccd6` | **saída padrão do terminal** |
| Rótulo de grupo | `#c3cad3` | |
| Secundário | `#a8b0bb` · `#9aa2ae` · `#98a0ab` | nome do app, rótulo da aba inativa |
| Terciário | `#828a96` · `#8b929e` · `#7b838f` | título do painel, botões da barra de título, contador |
| Tênue | `#6b737e` · `#6f7783` | dicas, saída esmaecida do terminal |
| Mínimo | `#5c646f` | rótulos de seção, chips de tecla |
| Botão de fechar da aba | `#727a86` (hover `#e4e8ee`) | |

### 1.5 Acento e semântica

| Token | Valor | Uso |
|---|---|---|
| Acento | `#5ed3bc` | logotipo, foco de input, nome do shell na status, indicador de commits atrás do remoto (§2.8), prompt da paleta |
| Sucesso | `#86c56a` | saída OK do terminal |
| Aviso | `#e0b060` | saída WARN |
| Erro | `#ef8a8a` | saída ERROR; também a primeira cor de grupo |
| Destrutivo forte | `#c4413f` a `.85` | hover do botão de fechar a janela, com o ícone em `#ffffff` (§2.2.1, [ADR-0067](../adr/0067-temas-em-arquivos-proprios.md)) |
| Destrutivo pressionado | `#a33533` a `.90` | botão de fechar a janela pressionado, ícone em `#ffffff` (§2.2.1, [ADR-0066](../adr/0066-estado-pressionado-dos-botoes-de-janela.md), [ADR-0067](../adr/0067-temas-em-arquivos-proprios.md)) |
| Destrutivo brando | `#e08585` | item "Fechar grupo" |
| Toggle ligado | `#3f8f80` (trilho), `#f0f3f6` (botão) | desligado: `#2a3038` |
| Seleção de texto | `#2e6b62` (fundo), `#eef2f4` (texto) | RF-5.14. Nasceu do `::selection` do canvas e é o valor que o binário desenha — logo, o valor deliberado (ADR-0028) |

### 1.6 Paleta de grupos

Dez cores, nesta ordem, o **tom 400 do Material Design** ([ADR-0130](../adr/0130-paleta-de-grupos-material-400.md)). É a lista oferecida no editor de grupo e a sequência de atribuição automática ([PRD-002](../prd/prd-002-grupos-de-abas.md) RF-2.4).

| # | Cor | Nome sugerido |
|---|---|---|
| 1 | `#ef5350` | vermelho |
| 2 | `#ffa726` | laranja |
| 3 | `#ffee58` | amarelo |
| 4 | `#66bb6a` | verde |
| 5 | `#26a69a` | verde-azulado |
| 6 | `#26c6da` | ciano |
| 7 | `#42a5f5` | azul |
| 8 | `#5c6bc0` | indigo |
| 9 | `#ab47bc` | roxo |
| 10 | `#ec407a` | rosa |

Cor de aba sem grupo: `#7b838f`.

### 1.7 Geometria

| Raio | Onde |
|---|---|
| 10px | modal da paleta de comandos |
| 8px | janela, popover, cápsula de grupo, card de perfil |
| 6px | **aba**, pílula de grupo, botões da barra, swatch, linha de resultado, **quadro do terminal** (§2.7) |
| 5px | item de menu, input de grupo, badge de perfil grande |
| 4px | botão de fechar da aba, botões do painel, campo de rename |
| 3px | badge de perfil, chips de tecla, logotipo, swatch do grupo |
| 9px | contador do grupo, hoje fora de uso (o indicador de overflow, círculo de 18px, saiu — §2.18) |
| 50% | ponto de status do painel |

| Altura | Valor |
|---|---|
| Barra de título `[v2]` | 36px |
| **Barra de abas** | **52px** — `chrome::bar_height` = aba 34 + `wrapper_padding` 3 nos dois lados + `trilha_padding` 6 nos dois lados. Sai de uma função só: recalcular a altura localmente já custou um respiro inferior que não aparecia, porque o recorte da trilha vinha de uma cópia velha da conta |
| **Aba dentro de grupo, pílula de grupo** | **34px** (`tab_height`) |
| **Aba solta** | **40px** — `tab_height + wrapper_padding * 2`: sem bloco de grupo a que ceder o `wrapper_padding`, ela ocupa a caixa inteira do wrapper e alinha topo e base com a agrupada (§2.5) |
| **Barra de status** | **26px** — `status_bar::height`, e `0.0` quando `[appearance.status_bar] enabled = false`: desligada, a barra não desenha nem ocupa altura (§2.8) |
| **Janela de configurações** (ADR-0060 §5) | **900×640** de abertura (`window_width` 900, `window_height` 640) e **640×420** de mínimo (`min_width` 640, `min_height` 420), as quatro em `[appearance.settings]`. Valem na próxima abertura da tela |
| **Janela do editor de perfil** (ADR-0080 §10) | **560×398** de abertura (`profile_window_width` 560, `profile_window_height` 398) e **420×360** de mínimo (`profile_min_width` 420, `profile_min_height` 360), as quatro em `[appearance.settings]`. Janela filha e modal da tela de configurações, só com o botão de fechar no cabeçalho; valem na próxima abertura do editor |
| Botão da barra de título `[v2]` | 44px de largura |
| **Botão de janela** (minimizar / maximizar / fechar) | **46px de largura, altura cheia da barra** — ADR-0027, §2.2.1 |
| **Zona de resize da janela** | **6px** em toda borda (ADR-0027) |
| Botão de fechar da aba | 17×17 de desenho, **25×24** de alvo: o respiro de `icon_button_padding_x` na largura e, na altura, o quadrado de hover/pressed `close_hover_size` = `right_zone_button_size` 30 − 2 × `wrapper_padding` 3 = **24** (§2.5) |
| Botões da zona fixa à direita (sessões, configurações) e "+" de aba avulsa | **40×40** cada, o tamanho do botão de menu do app (`app_menu_button_size`, ADR-0082) — mesma anatomia (§2.22, §2.2). O "+" de dentro de um grupo fica 30×30 (§2.6) |
| Botões do painel `[v2]` | 22×20 |
| Swatch de cor | 28×28 |
| Toggle `[v2]` | 34×19, botão 15×15, deslocamento 15px |
| Cursor do terminal | `1.2 ×` o tamanho da fonte de altura, uma célula de largura (7×16.8 nos 14px de hoje; o 7×15 do mockup é a mesma proporção sobre 12.5px) |

| Largura | Valor |
|---|---|
| **Aba** | **fixa e igual para toda aba**: `padding_left` 10 + rótulo 160 + `internal_gap` 8 + botão de fechar 25 + `padding_right` 6 = **209px**, saturada em `max_width` 260 (eram 180 e 229px antes do [ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md)). O teto de 160px do rótulo é também o piso — título, indicador e renomeação não refluem a trilha (§2.5) |
| Nome da pílula do grupo | teto de **140px** (`pill_name_max_width`), truncado com reticências |
| **Guia da janela de configurações** | **200px** (`sidebar_width`) — a largura mínima do menu de contexto, que é o que a guia é: uma lista de itens de menu (ADR-0060 §5) |
| Campo de texto e campo numérico da tela de configurações | **240px** (`text_field_width`) e **88px** (`number_field_width`) — o numérico cabe `102400` com folga para um sétimo dígito; os dois em `[appearance.settings]` (ADR-0060 §5) |
| Trilha | largura da barra **menos** a zona fixa à direita (`right_zone_width` = `trilha_gap` 6 antes do botão de sessões + dois botões de 40px + `window_controls.gap` 3 entre sessões e configurações e entre configurações e os botões de janela = **92px** antes dos botões de janela fora do macOS, e **95px** no macOS, com o `trilha_gap` da borda no lugar do último respiro — [ADR-0082](../adr/0082-botoes-da-barra-com-o-tamanho-do-botao-de-menu.md), [ADR-0083](../adr/0083-gap-entre-os-botoes-da-zona-fixa.md); eram 94px com botões de 38px e **50px** com um botão só). No macOS reserva-se ainda `MACOS_TRAFFIC_LIGHT_INSET` (78px) à esquerda, para a trilha não desenhar sob o semáforo nativo |

| Espaçamento | Valor |
|---|---|
| **Trilha da barra de abas** | `trilha_padding` **6px nos quatro lados** — o mesmo respiro que a §2.5 sempre descreveu ("aba h30 + padding 6px da barra") e que a implementação não tinha |
| Entre abas do mesmo grupo | `gap: 4` |
| **Entre grupos** | `gap: 6` (`trilha_gap`) — também o gap antes do botão de nova aba e o respiro das zonas fixas |
| Cápsula de grupo | `padding: 3` (`wrapper_padding`). **Não** se aplica a run implícito: sem cápsula não há o que absorva o respiro, e aplicá-lo abria entre grupo e aba solta um vão maior — e sem cor — do que entre dois grupos |
| Aba | `padding: 0 6px 0 10px`, `gap: 8` |
| Rótulo do grupo | `padding: 0 9px 0 10px`; **8px** entre o nome e os ícones de aba colapsada e entre os ícones e a borda (`COLLAPSED_ICONS_GAP`) |
| **Dentro de todo botão de ícone** | `icon_button_padding_x` **4px de cada lado** — o fechar da aba fica mais largo que alto (25×24); a altura é a do quadrado de hover (§2.5), menor que a do "+" para caber na aba de grupo. O "+" e os botões da zona fixa são quadrados, sem esse respiro: 30×30 o "+" de grupo e 40×40 os demais (§2.6, ADR-0082) |
| **Quadro do terminal** | 6px de margem da borda da janela nos três lados que não encostam na barra, e 6px de padding entre a borda do quadro e a grade (§2.7) |
| **Vão entre painéis** | o mesmo valor do quadro do terminal, **6px** — o divisor é esse vão e não tem valor próprio (§2.7.1) |
| Cabeçalho do painel `[v2]` | `padding: 7px 12px` — do canvas; o cabeçalho de painel foi recusado ([ADR-0053](../adr/0053-paineis-divididos.md)), ver §4.3 |
| Conteúdo do painel `[v2]` | `padding: 12px 14px` — do canvas; o que o binário desenha é o padding do quadro, acima |
| Item de menu | `padding: 7px 8px` |
| Drawer | `padding: 18px`, `gap: 24` entre seções |
| **Entre linhas de opção da tela de configurações** | `row_gap` **8** — o `gap: 8` dos botões do diálogo e dos avisos empilhados; ganha chave porque define a densidade da tela inteira (ADR-0060 §5) |
| **Amostra de tema** | dez quadrados de `theme_swatch_size` **12px**, `gap: 2` (ADR-0060 §3, §5) |

Sombras. O binário desenha sombra **em camadas** (§1.2): três `RoundedQuad` pretos empilhados, crescendo de spread (1 / 2.5 / 4.5) e caindo de alfa (`.16` / `.10` / `.06`), com offset Y de 1 / 2 / 3. É a aproximação possível sem passo de blur. Desde a F3, em três lugares — cápsula de grupo, aba solta e quadro do terminal; desde a F4 etapa 6, também nos cinco widgets de chrome (aviso, diálogo, menu de contexto, tooltip, editor de grupo) e no fantasma de arraste (`chrome::push_shadow`, ADR-0032 §2). O botão de menu do app ligado não tem sombra: tem uma borda preta de 1px (§1.2, [ADR-0127](../adr/0127-borda-do-botao-do-app-ligado.md)), que substituiu a sombra interna do [ADR-0097](../adr/0097-sombra-interna-do-botao-do-app-ligado.md).

Os valores CSS do mockup — janela `0 32px 80px rgba(0,0,0,.6)`, popover `0 18px 44px rgba(0,0,0,.55)`, modal `0 28px 70px rgba(0,0,0,.6)` — descrevem manchas grandes, que aliaseariam nessa técnica; a sombra em camadas é a aproximação deliberada.

Overlays: diálogo de confirmação `rgba(6,7,9,.45)` (`#060709` a `.45`, a chave `[dialog] overlay` do tema); paleta de comandos `[v2]` `rgba(6,7,9,.55)`.

### 1.8 Tingimentos

Derivados da cor do grupo, por composição alfa. Cápsula e pílula são pintadas com a **cor cheia** do grupo, num alfa alto que deixa passar um traço do que está atrás — é o efeito de vidro, junto com o rim translúcido da §1.2:

| Alvo | Alfa | Efeito |
|---|---|---|
| **Cápsula do grupo** | `.85` da cor cheia | também com o grupo **colapsado**, abraçando a pílula sozinha — é a cápsula que diz de que cor o grupo é. Por trás dela passa `BAR_BACKGROUND` |
| **Fantasma de arraste do grupo** | `.92` da cor cheia | só o fantasma (§2.19.1) leva esse preenchimento, por cima da barra; o rótulo no lugar não tem fundo (§2.4) |
| **Fundo da aba** | `.85` do próprio tom (ativa `#282e37`, inativa `#191d23`) | deixa passar 15% da cápsula atrás dela como indício da cor do grupo |
| Realce de fronteira do arraste | `.14` da cor do grupo, borda na cor a `.45` | §2.19. O `.16` que a prosa daquela seção citava arredondava o `badge_tint_strength` do arquivo de exemplo, que vale `.14` — o TOML é a fonte numérica |
| Fundo do badge de perfil | `.14` | texto do badge usa a cor cheia |
| Fundo do chip de tipo na paleta `[v2]` | `.14` | |

O tingimento de `.07` que esta seção pedia para o wrapper não se via atrás do fundo das abas; a cápsula de cor cheia o substituiu, por pedido do usuário. `tint_strength` continua no arquivo de exemplo e governa o valor a partir da F4 — com default `1.0`, que é o que o binário desenha.

### 1.9 Paleta ANSI derivada

O design define seis cores semânticas de saída de terminal (seções 1.4 e 1.5), não uma paleta ANSI completa. As 16 cores são **derivadas** delas — esta seção é a origem declarada dos valores em `[terminal.colors.normal]` e `[terminal.colors.bright]` do [`porecatu.example.toml`](../config/porecatu.example.toml), para que nenhuma cor da configuração fique sem procedência.

Regra: as cores normais reaproveitam as semânticas do design; as brilhantes são as mesmas clareadas, preservando o matiz.

| Slot | Normal | Origem | Brilhante |
|---|---|---|---|
| black | `#3b434f` | superfície de contorno tênue | `#6f7783` (esmaecido do design) |
| red | `#ef8a8a` | erro | `#f5a3a3` |
| green | `#86c56a` | sucesso | `#9bd482` |
| yellow | `#e0b060` | aviso | `#ecc37c` |
| blue | `#6fa8f5` | 4ª cor de grupo | `#8dbcf8` |
| magenta | `#a68cf0` | 5ª cor de grupo | `#bda6f5` |
| cyan | `#5ed3bc` | acento | `#7fdfcc` |
| white | `#c7ccd6` | texto de corpo | `#eaeef3` (texto máximo) |

Só as oito brilhantes de cor (`red` a `cyan`) são valores novos; `black`, `white` e todas as normais já existiam no design. Cores de 256 e true color emitidas pelos programas não passam por esta paleta.

### 1.10 Movimento

| Animação | Definição | Onde |
|---|---|---|
| `blink` | `1.1s step-end infinite` | cursor do terminal |
| `pop` | `.13s ease-out`, de `opacity 0` + `translateY(-4px)` | popovers; `.14s` no modal da paleta |
| `slidein` | `.16s ease-out`, de `translateX(24px)` + `opacity 0` | drawer de configurações do canvas (a tela de configurações do binário não anima, §2.12) |
| Transições | `.15s` | rotação do caret, cor do trilho e posição do botão do toggle |
| `reflow` | `.18s` linear ao formar grupo; **`.15s`** no colapso e na expansão | reordenação das abas ao formar grupo (RF-2.5) e ao arrastar grupo; colapso e expansão de grupo. São duas durações, uma por consumidor (`GROUP_CREATE_REFLOW_DURATION`, `COLLAPSE_REFLOW_DURATION`) |
| Hover por brilho | `filter: brightness(1.18)` na aba (o rótulo do grupo não tem hover) | evita definir uma cor de hover por grupo. Resolvido em CPU (`chrome::brighten`), sem primitiva de filtro em `porecatu-render` (F4 etapa 6, [ADR-0032](../adr/0032-interface-do-v1-fechada.md) §2). Os botões de janela (ADR-0027) continuam sendo o único hover que troca fundo e ícone, e o único com estado pressionado (ADR-0066) |

O hover por `brightness` é uma decisão relevante: com seis cores de grupo, definir hover por cor exigiria doze tokens. O filtro resolve com um.

**`reflow` é a única animação de movimento do v1**, e é interpolação **linear**,
sem curva: 150–180 ms de deslocamento não distinguem easing, e o projeto
não tem primitiva de curva. Ela interpola **posição e largura** da cápsula, mais a
**opacidade** das abas que entram ou saem da trilha — deslocar só a posição faz os
vizinhos parecerem suaves e o grupo que o usuário está tocando saltar. Ela existe porque o RF-2.5 a exige como cenário de
aceite — abas selecionadas em três pontos distantes da barra aparecendo juntas
noutro lugar, sem nada na tela explicando o quê, é a surpresa que o
[ADR-0006](../adr/0006-modelo-de-abas-e-grupos.md) registrou como risco. É
animação **explicativa**, não decorativa, e é por isso que ela entra onde o
indicador que pisca e o easing de rolagem foram recusados (§2.17, §2.18).

Qualquer interação durante o `reflow` aplica o estado final na hora e descarta o
movimento: animação não enfileira input. `animations = false` aplicará todo
`reflow` instantaneamente — as abas ficam contíguas, só não se vê o caminho —, e
essa chave passa a existir na F4; hoje as duas durações são constantes. Ver
[ADR-0022](../adr/0022-animacao-de-interface.md).

### 1.11 Gráficos do gerenciador de tarefas

Cinco cores novas, na seção `[task_manager]` de cada tema (`thm_*.toml`, [ADR-0067](../adr/0067-temas-em-arquivos-proprios.md), [ADR-0096](../adr/0096-anatomia-do-gerenciador-de-tarefas.md) §7). **Nenhuma é valor inventado**: todas saem de tokens que já existem. No tema claro, as séries usam o azul, o magenta e o verde da paleta ANSI do próprio tema (a paleta de grupos é a mesma nos dois temas, e o azul `#6fa8f5` sobre o fundo claro tem contraste baixo para uma linha de 1.5px).

| Token (chave do tema) | Escuro | Claro | Origem |
|---|---|---|---|
| Série de CPU (`cpu`) | `#6fa8f5` | `#1e66f5` | azul: 4ª cor da paleta de grupos (§1.6); `[terminal.normal] blue` no claro |
| Série de memória (`memory`) | `#a68cf0` | `#ea76cb` | roxo: 5ª cor da paleta de grupos; `[terminal.normal] magenta` no claro |
| Série de disco (`disk`) | `#86c56a` | `#40a02b` | verde: 6ª cor da paleta de grupos; `[terminal.normal] green` no claro |
| Grade dos gráficos (`grid`) | `#1c2027` | `#dce0e8` | separador de painel (§1.3); `[tabs] bar_border` no claro |
| Moldura dos gráficos (`chart_border`) | `#262b34` | `#ccd0da` | borda de controle (§1.3); `[groups] border` no claro |

### 1.12 QR do acesso remoto

Duas cores novas, na seção `[remote]` de cada tema (`thm_*.toml`, [ADR-0067](../adr/0067-temas-em-arquivos-proprios.md), [ADR-0108](../adr/0108-superficies-de-ui-do-acesso-remoto.md) §2). O QR é **sempre escuro sobre claro, nos dois temas**: leitor de QR comum não lê o invertido, então estas duas cores **não seguem** o tema como as outras. Nenhum token do chrome serve (o fundo mais escuro do chrome não é preto, e o claro não é branco puro), por isso os valores são os extremos, iguais nos dois temas. **Aval visual do dono pendente.**

| Token (chave do tema) | Escuro | Claro | Origem |
|---|---|---|---|
| Módulos escuros do QR (`qr_dark`) | `#000000` | `#000000` | preto puro: contraste máximo para a câmera; igual nos dois temas |
| Módulos claros e zona de silêncio do QR (`qr_light`) | `#ffffff` | `#ffffff` | branco puro: o mesmo motivo; a zona de silêncio de 4 módulos é parte do QR |

---

## 2. Anatomia

### 2.1 Barra de título `[v2]`

Altura 36, fundo `#1b1f26`, borda inferior `#23272f`, `padding-left: 12px`.

**Esquerda** (`gap: 9`): logotipo 14×14, raio 3, borda `1.5px #5ed3bc`, com `>` mono 8px `#5ed3bc` centralizado. Nome "Porecatu" 12px/500 `#9aa2ae` (`letter-spacing: .2px`). Travessão `—` 11px `#5c646f`. Rótulo da aba ativa 11px `#5c646f`.

**Direita**: três botões de 44px de largura, altura cheia, `#8b929e`. Minimizar 11px, maximizar 10px, fechar 11px. Hover `#252a33`; o de fechar vira `#c4413f` com texto `#ffffff`.

**Ainda `[v2]` só nesta faixa própria** (logo, nome do app, travessão, título da aba ativa) — é identidade de app, não controle de janela. O [ADR-0027](../adr/0027-controles-de-janela-e-resize-proprios.md) tirou os três botões e o resize dela e os deu à barra de abas existente, sem empilhar uma segunda barra: ver §2.2.1, que já é `[v1]` fora do macOS. As cores de hover acima (`#252a33`, `#c4413f`, `#ffffff`) foram as que §2.2.1 reaproveitou, até o [ADR-0067](../adr/0067-temas-em-arquivos-proprios.md) tornar os fundos translúcidos.

### 2.2 Barra de abas `[v1]`

Altura **52px** (§1.7), fundo `#1b1f26`, e o conteúdo recuado por `trilha_padding` **6px nos quatro lados**. A borda inferior `#23272f` que o mockup desenha **não é pintada**: ela virava uma linha contra o quadro do terminal (§2.7), que o usuário pediu para tirar — a cor segue registrada na §1.3 para o caso de `tab_bar_position = "bottom"`, que muda a aresta.

**Com a imagem de fundo da janela exibida** ([PRD-018](../prd/prd-018-imagem-de-fundo-da-janela.md), [ADR-0062](../adr/0062-imagem-de-fundo-da-janela.md) §3), a barra **não pinta o fundo `#1b1f26`**: a imagem da janela aparece atrás das abas, das cápsulas e das pílulas, que mantêm os alfas que já têm (`.85` e `.92`), então ela transparece por elas na medida desses alfas. Sem o fundo, a **sombra do quadro do terminal**, que vaza para cima, fica visível na faixa de baixo da barra — o que o fundo opaco cobria. Sem imagem exibida (`path` vazio, carga em curso, falha ou `opacity = 0`), a barra é pixel por pixel a de antes. Registro na seção 4.4.

Zonas, da esquerda para a direita:

0. **Botão de menu do app** `[v1]` ([ADR-0079](../adr/0079-botao-de-menu-do-app.md)) — zona fixa à esquerda, antes da trilha; não rola. Quadrado de **40×40** (`tab_height + 2 · wrapper_padding`, a caixa de uma aba solta, §1.7), topo em `trilha_padding`, `x = trilha_padding` (no macOS, depois dos 78px dos semáforos, §2.2.1). Aparência do **botão de configurações** (item 2): em repouso só o **ícone do app** (o PNG do ícone da janela) de 20px centrado, **sem fundo, sem borda e sem sombra**. **Oculto** por `appearance.tabs.show_app_menu_button = false`: nada é desenhado, a trilha começa em `left_inset` (0, ou 78px no macOS) e ganha os 52px de volta. No **hover** e no **pressionado** o quadrado 40×40 de raio 6 se revela atrás do ícone com o fundo `hover_background` / `pressed_background` dos botões de janela, como nos botões da zona fixa à direita ([ADR-0069](../adr/0069-hover-e-pressionado-dos-botoes-da-zona-fixa.md)); o pressionado só com o cursor sobre o botão armado. Dispara no release sobre o mesmo botão, como os da zona fixa, e **liga e desliga o gerenciador de tarefas** da janela (§2.24, [ADR-0095](../adr/0095-gerenciador-de-tarefas-modo-da-janela.md) §2). **Ligado** ([ADR-0096](../adr/0096-anatomia-do-gerenciador-de-tarefas.md) §6), o botão parece pressionado: o quadrado de raio `tab_corner_radius` com o fundo `pressed_background` **fixo** enquanto o modo durar, e uma **borda preta de 1px** (alfa `.32`) nas quatro bordas, a do próprio `RoundedQuad`, que acompanha a curvatura do canto sem recorte nem peça (`chrome::ON_BUTTON_BORDER_WIDTH`/`ON_BUTTON_BORDER_ALPHA`, [ADR-0127](../adr/0127-borda-do-botao-do-app-ligado.md), que substitui a sombra interna do [ADR-0097](../adr/0097-sombra-interna-do-botao-do-app-ligado.md): as peças recortadas quebravam em escala fracionária), e o ícone do app por cima, sem deslocamento. Hover e clique com o modo ligado **não mudam o desenho**; o clique desliga o modo e o botão volta ao repouso. Sem tooltip; nó de acessibilidade "Gerenciador de tarefas", alternável. A trilha — e o recorte dela, de modo que a aba rolada some antes de encostar — começa `trilha_padding` (6px, a mesma margem do botão no topo e à esquerda) depois da última caixa da zona da esquerda: o botão ou, havendo abas fixadas, a última delas (item 0.5).

0.5. **Zona de abas fixadas** `[v1]` ([PRD-021](../prd/prd-021-abas-fixadas.md), [ADR-0087](../adr/0087-zona-de-abas-fixadas-na-barra.md) §1) — logo à direita do botão de menu, na mesma fileira e também fora do recorte: não rola e não tem teto. Uma **caixa de aba solta sem rótulo por aba fixada** da janela (anatomia na §2.5.1), de **40×40** como o botão, topo em `trilha_padding`, com `trilha_gap` (6px) entre caixas — o mesmo vão que separa os wrappers da trilha, de modo que botão, fixadas e o primeiro grupo ficam todos a 6px um do outro. A fileira é `left_inset │ 6 │ [app] │ 6 │ [fix 1] │ 6 │ [fix 2] │ 6 │ trilha…`; cada fixada custa **46px** de trilha (`40 + 6`), e sem nenhuma a barra é pixel por pixel a de antes. Com `show_app_menu_button = false` a primeira fixada ocupa o lugar do botão. Sem fixadas e sem botão a trilha volta a `left_inset`, e o conteúdo dela recupera o `trilha_padding` da esquerda (`tab_bar::layout` decide pela existência de **alguma** caixa na fileira, não só pelo botão). A largura da trilha desconta a zona (`tab_bar::trilha_width`), e vinte fixadas numa janela de 1280px já deixam a trilha mais estreita que uma aba — uso que o PRD-021 registra como não otimizado.
1. **Trilha rolável** `[v1]` — ocupa toda a largura que sobra entre a zona da esquerda (botão de menu e abas fixadas) e a zona fixa da direita, `gap: 6`, recortada nas duas pontas. Contém os wrappers de grupo, e só eles. Rola como **um componente só**: nada dentro dela encolhe (§2.18).
2. **Zona fixa à direita** `[v1]` — não rola, e a largura disponível para a trilha é a da barra **menos** esta zona. Carrega **dois** botões fixos, da esquerda para a direita: **sessões** e **configurações**, com o mesmo `gap: 6` da trilha nas duas pontas e entre os dois, e um **terceiro, condicional**, à esquerda de sessões: o de **aparelhos conectados** (§2.25 item 4, [ADR-0108](../adr/0108-superficies-de-ui-do-acesso-remoto.md) §4), que só existe enquanto houver aparelho conectado e não tem chave para escondê-lo; sem ele a zona é a de antes. Os dois fixos têm a mesma anatomia: 30×30 de desenho (38×30 de alvo), sem borda e sem fundo em repouso. No **hover** e no **pressionado** um quadrado 30×30 de raio 6, centrado no alvo, se revela atrás do ícone, com o fundo `hover_background` / `pressed_background` dos botões de janela; o ícone não muda de cor. Como os botões de janela, disparam no **release** sobre o mesmo botão do press, e o pressionado só aparece com o cursor sobre o botão armado ([ADR-0069](../adr/0069-hover-e-pressionado-dos-botoes-da-zona-fixa.md)). O de **configurações** (engrenagem Lucide) **abre o arquivo de config** no editor do sistema, criando-o a partir do exemplo embutido se ainda não existir ([PRD-011](../prd/prd-011-polimento.md) RF-11.27, F6). O de **sessões** (`bookmark` Lucide, [ADR-0054](../adr/0054-sessoes-nomeadas.md)/[ADR-0055](../adr/0055-botao-e-popover-de-sessoes.md)) abre o popover de sessões nomeadas — anatomia na §2.22. A zona nasceu na F3 para o botão de nova aba global, que saiu (§2.6); o botão de configurações a herdou sozinho, e o de sessões é o segundo ocupante — a razão de a zona ter ficado reservada.
3. **Botão de busca** `[v2]` — altura 30, `padding: 0 10`, raio 6, fundo `#12151a`, borda `#262b34` (hover `#39404b`). Texto "Buscar" 11px `#6b737e` + chip `Ctrl+Shift+P` mono 9.5px `#7b838f` sobre `#1d222a`, raio 3, `padding: 2px 5px`.
4. **Zona de botões de janela** `[v1]` — minimizar, maximizar/restaurar, fechar (ADR-0027; anatomia em §2.2.1). Ausente no macOS: lá o semáforo nativo faz esse papel, e a trilha reserva espaço à **esquerda** (§2.2.1) em vez de perder espaço à direita. Num **gerenciador de janelas de mosaico** (i3, sway, bspwm, Hyprland…) a zona é só o botão de **fechar**: minimizar e maximizar não têm o que fazer ali e somem, e os botões de sessões e de configurações chegam ao de fechar, com a trilha ganhando os 92px ([ADR-0126](../adr/0126-gerenciador-de-mosaico-e-editor-de-perfil-no-x11.md)).

**Por que a zona fixa existe.** Com a trilha rolando como um componente só, um botão ao final dela sai de vista com muitas abas — botão que o usuário não alcança. A largura da trilha é a da barra menos as duas zonas fixas (a da esquerda — botão de menu e abas fixadas —, esta à direita), e é essa largura que o cálculo de overflow e o auto-scroll do arraste usam. O recorte da trilha começa `trilha_padding` depois da última caixa da zona da esquerda. **Clique e hover da barra só valem dentro desse recorte** (`tab_bar::point_in_track`, [ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md) §7): uma aba rolada para fora de vista continua no layout, e sem essa checagem o clique direito num botão da zona fixa abria o menu dela.

Quatro comportamentos que o canvas não mostra e que a configuração alcança:

- **Número da aba** (`show_index`, RF-4.11): **removido**. A opção nunca teve consumidor no render e foi retirada da config e da tela de configurações; uma chave `show_index` que sobre num `porecatu.toml` antigo gera o aviso comum de chave desconhecida e deve ser apagada à mão.
- **Janela sem foco:** a barra **não muda**. É omissão deliberada, não pendência: o `unfocused_hollow` do cursor (seção 2.7) já diz qual janela tem o foco, e no lugar onde o usuário está olhando. Esmaecer a barra inteira de cada janela inativa é ruído maior que a informação que carrega.

**Folga de acerto:** o botão de fechar (alvo de 25×24) e o `gap: 4` entre abas são alvos pequenos. O hit-testing dá 2 px de folga em volta do botão de fechar, o `icon_button_padding_x` da §1.7 alarga o alvo em 4 px de cada lado, e a fronteira entre abas vizinhas parte o `gap` ao meio — nenhum pixel da barra fica sem dono.

### 2.2.1 Controles de janela e resize `[v1]`

[ADR-0027](../adr/0027-controles-de-janela-e-resize-proprios.md): fora do macOS a janela perde a decoração nativa (`decorations = false`), e a própria barra de abas assume o que a decoração fazia — sem token de design próprio, a espec. nunca cobriu janela sem decoração nativa antes deste ADR.

**Drag region** — a área vazia da barra (fora de aba, pílula, "+", botão de menu do app, botão de aparelhos conectados quando existe, botão de sessões, botão de configurações e botões de janela) arrasta a janela. As margens à esquerda da trilha (em volta do botão de menu) também arrastam, assim como as margens e os **vãos de `trilha_gap` entre as caixas das abas fixadas** (§2.2, item 0.5): ali as caixas são separadas como botões, e a folga de "nenhum pixel sem dono" da §2.2 é da trilha, onde as abas são vizinhas coladas. Duplo clique nela maximiza/restaura.

**Botões de janela** — três, **46px** de largura cada, altura cheia da barra (52px), colados na borda direita: minimizar, maximizar/restaurar, fechar. **Num gerenciador de mosaico, só o de fechar** (46px, no mesmo lugar, colado na borda): a zona encolhe de 138 para 46px, vale também para o cabeçalho da tela de configurações (§2.12) e é detectada uma vez por processo (`tiling_wm`, [ADR-0126](../adr/0126-gerenciador-de-mosaico-e-editor-de-perfil-no-x11.md)); o cursor sobre o de fechar é a seta, nas três janelas. Ícones Lucide 14px (`ICON_EM_SIZE * 0.7`): `minus`, `square`, `copy` (sem ícone dedicado de "restore" no Lucide; dois quadrados sobrepostos, aproximação comum de outras suítes) para minimizar/maximizar/restaurar, `x` para fechar — mesmo ícone da aba. Cor de repouso `#8b929e`, hover `#ffffff` a `.10`; fechar em hover vira `#c4413f` a `.85` com ícone `#ffffff`. **Pressionado** ([ADR-0066](../adr/0066-estado-pressionado-dos-botoes-de-janela.md)): fundo `#ffffff` a `.16` (o alfa do rim de vidro), fechar `#a33533` a `.90` com ícone `#ffffff`, só enquanto o cursor está sobre o botão armado pelo press; arrastado para fora, volta ao repouso. Os quatro fundos são **translúcidos** desde o [ADR-0067](../adr/0067-temas-em-arquivos-proprios.md): com imagem de fundo na janela ou janela transparente, o que está atrás da barra continua aparecendo sob o botão. No tema claro, o branco vira `#000000` com os mesmos alfas e o vermelho é o do tema.

**Resize por borda** — 6px em toda borda da janela (não só a barra), desligado com a janela maximizada. Sem token de design.

**macOS**: nenhum botão nosso — decoração nativa (semáforo) continua. A barra reserva **78px** à esquerda (`MACOS_TRAFFIC_LIGHT_INSET`, não medido contra `NSWindow` real) para não desenhar sob ele; o botão de menu do app e a trilha vêm depois desse recuo, e ele não rola com a trilha.

### 2.3 Wrapper de grupo `[v1]`

Envolve a pílula e as abas do grupo. `gap: 4`, raio 8, e `padding: 3`
(`wrapper_padding`) **só quando há cápsula** — ver a última nota desta seção.

**A cápsula é pintada com a cor cheia do grupo, a `.85` de alfa** (§1.8), com um rim
de vidro de 1px em branco a `.16` (§1.2) e a sombra em camadas da §1.7 por baixo. Ela
é desenhada **expandida e colapsada**: com o grupo fechado ela abraça a pílula
sozinha, porque é a cápsula que diz de que cor o grupo é, e sumir com ela tiraria a
única marca de cor justo quando o nome do grupo é tudo o que resta na barra.

**Abas sem grupo usam um wrapper sem pílula e sem cápsula** — é a representação
visual do grupo implícito do
[ADR-0006](../adr/0006-modelo-de-abas-e-grupos.md), e nunca ganha cápsula. Duas
consequências: a aba solta é **mais alta** que a agrupada, porque não tem bloco a que
ceder o `wrapper_padding` (§2.5), e ela leva sombra e borda por conta própria, já que
não há cápsula que as carregue por ela.

**O `wrapper_padding` não entra em run implícito.** Sem cápsula não há o que absorva o
respiro: aplicá-lo abria, entre um grupo e as abas soltas ao lado, um vão maior — e
sem cor — do que o vão entre dois grupos.

O `tint_strength = 0.07` do arquivo de exemplo (RF-4.19) era o valor original desta
seção, descartado na F3 por pedido do usuário: com o fundo da aba opaco por cima, 7%
da cor do grupo ficava invisível — o indicador de grupo mais visível da barra não
podia ser o menos legível dela. Em vez do tingimento vieram a cor cheia e o alfa `.85`
no fundo da aba (§2.5), que deixa passar um indício da cápsula por baixo de cada uma.
A chave continua no arquivo e passa a governar o valor na F4, com default `1.0`.
Registro na seção 4.4.

### 2.4 Pílula de grupo `[v1]`

> **Revisão ([ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md)):** a pílula **perdeu o fundo, o rim de vidro, o hover e o chevron**. É só o nome, sobre a cápsula (§2.3), e o grupo colapsado mostra **um ponto por aba**. O que está abaixo já descreve o binário; a pílula de fundo cheio a `.92` e o caret estão no registro da seção 4.4.

Altura **34** (a mesma da aba), `padding: 0 9px 0 10px`, `gap: 7`. Sem fundo e sem
borda: quem dá a cor do grupo é a cápsula atrás. A área de clique continua sendo o
retângulo da pílula.

Da esquerda para a direita:

1. **Nome** 14px/**600** (`SemiBold` da fonte do sistema, para ler como bold contra
   o 400 da aba) em `#12151a`, sem quebra, `max-width: 140px`, truncado com
   reticências (RF-2.12). Nome completo em tooltip (seção 2.20), pelo mesmo caminho
   da aba.
2. **Ícones de aba colapsada** ([ADR-0128](../adr/0128-icone-por-aba-no-grupo-colapsado.md),
   que trocou o ponto de 6×6) — só com o grupo **colapsado**: um ícone Lucide por aba
   do grupo, na em de 16px (`icon_em_size × 0.8`, a do ícone de "vista no celular"),
   em `#12151a`, num **botão quadrado de 30px** (`right_zone_button_size`, o "+" do
   grupo, [ADR-0129](../adr/0129-icone-da-aba-colapsada-como-botao.md)), centrado na
   vertical da pílula, **encostados um no outro** (sem gap). Hover e pressionado pintam
   o fundo dos botões de janela (raio 6), como o "+"; o **clique** ativa a aba e, com
   isso, expande o grupo; o clique direito abre o menu do grupo; o botão não é alça de
   arraste. **8px** entre o nome e o primeiro botão
   (`COLLAPSED_ICONS_GAP`); entre o último botão e a borda direita da pílula
   há só `tab_gap / 2` (2px). O ícone é `monitor` (aba comum), `monitor-dot` (atividade
   ou campainha, na cor do indicador) ou `monitor-smartphone` (um celular vê a aba; vence
   o `monitor-dot`; no Acento do botão de aparelhos, `dialog_focus_ring`). O hover em
   qualquer ícone mostra o título da aba (§2.20). Expandido não há nada depois do nome além do padding. A largura
   cresce 30px por aba e não tem teto.

**Nome e pontos em `#12151a`** porque caem sobre a cor cheia do grupo, onde o claro
perde contraste — é o mesmo escuro do "+" de dentro do grupo (§2.6), pela mesma
razão. O **swatch de 8×8** que a pílula tinha à esquerda saiu junto com a borda
neutra `#2b313b`, e depois saíram o fundo e o chevron; ver a seção 4.4.

Interação: clique alterna colapso; duplo clique abre o editor.

**Teto do nome, e nenhum piso.** O teto de 140 px é o da aba (180, na época; hoje 160) menos os 41 px de
cromo que a §2.18 contabiliza — uma pílula não deve poder ficar mais larga que a aba
que ela rotula. **Não há piso:** o nome nunca encolhe abaixo do teto, porque nada
encolhe — a trilha rola (§2.18). O piso de 60 px que esta seção especificava, e a
`label_min_width` que o carregava no arquivo de exemplo, saíram na F3; a métrica de
dez grupos do [PRD-002](../prd/prd-002-grupos-de-abas.md) continua valendo por
rolagem, não por encolhimento.

**Atividade no grupo colapsado (RF-2.16).** Não há ponto agregado: o ícone de cada
aba (um por aba, à direita do nome) vira `monitor-dot` na cor do indicador da **própria aba** —
as da seção 2.17 (`#86c56a` atividade, `#ef8a8a` campainha), com a mesma regra de
**campainha vence atividade** e sem indicador na aba `Exited`; sem nada pendente, o ícone
é o `monitor`, na cor do nome; com um celular vendo a aba é o `monitor-smartphone`, no Acento do
botão de aparelhos, e ele vence o indicador ([ADR-0128](../adr/0128-icone-por-aba-no-grupo-colapsado.md)). Como a §2.17, **não pisca**, e não muda a largura da pílula
([ADR-0085](../adr/0085-ponto-por-aba-no-grupo-colapsado-e-margem-do-x.md); o ponto
agregado à esquerda do nome, do [ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md), saiu).

**A pílula não tem contador.** O contador mono 10px sobre `#12151a` que o mockup
desenha entre o nome e o caret **saiu**, por pedido do usuário. `show_tab_count_when_collapsed`
(RF-4.17) fica no arquivo de exemplo e volta a governar um contador se ele voltar; o
token `count_background` continua em uso noutro lugar — o escuro virou a cor do nome,
dos pontos de aba colapsada e do "+" sobre a cápsula. Registro na seção 4.4.

**Grupo colapsado** muda três coisas e nada mais: os ícones de aba aparecem, o "+" do
grupo desaparece (§2.6) e o ícone da aba com atividade ou campainha vira `monitor-dot` na cor do indicador. A cápsula **continua
pintada** (§2.3) e a pílula mantém altura, paddings e teto. As abas somem da trilha,
e o que anima nesse movimento é a largura da cápsula mais a opacidade delas
(§1.10).

### 2.5 Aba `[v1]`

Altura **34** dentro de um grupo e **40** solta (§1.7), `padding: 0 6px 0 10px`,
raio 6, `gap: 8`, **borda 1px** na aba solta e **sem borda dentro de um grupo**
([ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md); a borda de
seleção continua), **largura fixa de 209px**. Hover
`brightness(1.18)` (F4 etapa 6, §1.10).

**A aba solta é mais alta.** Dentro de um grupo ela cede o `wrapper_padding` ao bloco
do grupo; solta não há bloco a que ceder, então ocupa a caixa inteira do wrapper.
As duas alinham topo e base na barra, em vez de a solta parecer encolhida no meio de
um vão vazio. A aba solta leva também a sombra em camadas (§1.7) e a borda de
controle `#262b34` — o que a cápsula carrega pelas agrupadas.

**A largura é fixa e igual para toda aba** (§1.7): `padding_left` + o teto de 160px do
rótulo + `gap` + botão de fechar + `padding_right` (eram 180px e 229px). O teto do rótulo virou também o
piso, porque largura por conteúdo refluía a trilha inteira a cada título novo —
trocar de aba, renomear ou abrir um programa que muda o título mexia na posição de
todas as outras. `max_width` continua no arquivo de exemplo, agora como saturação.

| Estado | Fundo | Borda | Texto |
|---|---|---|---|
| Ativa | `#282e37` a `.85` | `#39404b`, 2px | `#eaeef3` |
| Inativa | `#191d23` a `.85` | `#22262e`, 2px | `#98a0ab` |
| Selecionada (RF-2.2) | o do estado de base | `#5ed3bc`, 2px **por dentro** | o do estado de base |
| Não iniciada (RF-3.9) | o do estado de base | o do estado de base | o do estado de base, a `.45` |

**Não iniciada é modificador, como selecionada** — e as duas se acumulam. Uma aba
restaurada sem shell ([ADR-0037](../adr/0037-aba-nao-iniciada.md), a partir da F5)
mantém fundo, borda e largura do estado de base; o que muda é só o **alfa do
rótulo**, para `.45`. O valor não é novo: é o mesmo da borda do indicador agregado
(§2.4). Nada de indicador próprio — o RF-3.9 pede "discretamente, sem poluir a
barra", e com dez abas restauradas a barra fica com dez rótulos mais claros, não com
dez marcas novas. O esmaecimento se apaga sozinho no instante em que o shell sobe,
porque o estado mudou; não há nada a limpar.

**O fundo da aba tem alfa `.85`.** Os dois valores da tabela são as cores do design;
o que a F3 acrescentou foi a transparência, para que a cápsula do grupo (§2.3)
apareça por baixo da aba em vez de ficar coberta. Sobre a barra (`#1b1f26`), fora de
qualquer grupo, o resultado é indistinguível do opaco — o que muda é só o que se vê
dentro de um grupo.

**Selecionada é um modificador, não um quarto estado.** Uma aba pode estar
selecionada e ativa ao mesmo tempo (RF-2.2 é explícito: *"uma aba pode estar
selecionada sem estar ativa"*), então o fundo e o texto continuam vindo de
"Ativa" ou "Inativa" e só a borda muda. O valor é o `selected_border` do arquivo
de exemplo, que é o acento `#5ed3bc` da seção 1.5 — o mesmo do campo de rename e
do anel de foco do diálogo, aqui no seu terceiro papel de "isto está sob a ação
do usuário".

A borda é desenhada **para dentro** e não soma largura: a aba **não muda de tamanho
ao ser selecionada**, pela mesma razão que não muda ao entrar em rename. Ela tem 2px
em todo estado — 1px do `#22262e` da inativa não se lê contra a cápsula de cor cheia,
e a espessura é a do `selected_border_width` que o arquivo de
exemplo já usava. Como a espessura é a mesma em todo estado, o que distingue a aba
selecionada é só a **cor** do token.

> **Dentro de um grupo não há borda** ([ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md)): a cápsula de cor cheia já delimita a aba, e a borda só pesava sobre ela. Vale também para a aba que esmaece ao colapsar. A **selecionada** mantém a borda de seleção (é o único sinal dela), e a aba solta mantém a sua.

**Botão de fechar: hover e pressionado como o "+"** (ADR-0084 §5). Em repouso só o
ícone; no hover, um quadrado arredondado (raio da aba) com `window_controls.hover_background`,
e no pressionado, com `pressed_background`, que vale enquanto o botão está armado e o
cursor segue sobre ele. O quadrado tem **24px** (`close_hover_size`: o lado do "+" de
grupo, 30, menos o `wrapper_padding` de cada lado), de modo que sobram 5px acima e abaixo
numa aba de grupo de 34px. O alvo de clique é o retângulo do botão (25×24) mais a folga
de 2px. O fechamento continua disparando no release (ADR-0081).

**Margem direita do "x"** ([ADR-0085](../adr/0085-ponto-por-aba-no-grupo-colapsado-e-margem-do-x.md)):
a borda direita do quadrado de hover fica a `(altura da aba − 24) / 2` da borda direita
da aba, a mesma distância do topo e da base — **8px** na aba solta (40px) e **5px** na
de grupo (34px). Não depende de `padding_right`, que segue governando só a largura fixa
da aba e o teto do rótulo.

**Não há sublinhado de grupo, e não há como ligá-lo.** O `box-shadow: inset 0 -2px 0
<cor do grupo>` na base da aba existia para dizer a que grupo ela pertence quando a
pílula sai da vista por rolagem; desde que a cápsula passou a ser pintada com a cor
cheia (§2.3), a cor do grupo já está atrás da aba inteira, e o traço virou ruído. O
indicador de grupo é a pílula mais a cápsula, e a chave `indicator_style` **deixou de
existir** — junto com os estilos `left-bar` e `outline`, que nunca tiveram anatomia
([ADR-0032](../adr/0032-interface-do-v1-fechada.md)). Registro na seção 4.4.

Conteúdo:

1. **Badge de perfil** — mono 9px/500, raio 3, `padding: 2px 4px`, `letter-spacing: .4px`. Texto na cor do grupo, fundo na cor do grupo com alfa `.14` (`[appearance.groups] badge_tint_strength`). **Só aparece quando o painel focado da aba não roda o perfil padrão**, e nunca para o `[shell]`: uma barra só de abas do padrão é a de sempre. Ordem na aba: **badge, ponto de indicador (§2.17), rótulo**, com o `gap: 8` da aba entre os três. Consome largura do rótulo — a aba segue com a largura fixa e o título trunca antes. `[appearance.tabs] show_profile_badge = false` o esconde em todas as abas. O desenho de texto não tem espaçamento entre letras, então cada caractere é uma corrida própria; a fonte monoespaçada permite isso sem erro de avanço.
2. **Rótulo** 14px/400, o tamanho do terminal (12.5px originalmente, 13 depois; ver seção 4.4),
   `max-width: 180px` — que é também o piso —, truncado com reticências.
3. **Botão de fechar** 17×17 de desenho e 25×17 de alvo (§1.7), raio 4, ícone Lucide
   `x` na em de 20px, em **`#e4e8ee`** já em repouso: contra a barra `#1b1f26` o traço
   fino do Lucide desaparece num cinza médio, então o tom que a espec. reservava para
   o hover virou o tom de base. Hover: fundo `#39404b`.
4. **Indicador de aba vista pelo celular** — **implementado em 2026-11-20, aval visual do dono pendente** ([ADR-0112](../adr/0112-indicador-de-aba-vista-pelo-celular.md), [PRD-025](../prd/prd-025-acesso-remoto.md) RF-25.30). Na aba que algum aparelho conectado está vendo, o ícone Lucide `smartphone` (`icon::SMARTPHONE`, o do botão de aparelhos da §2.25) **na mesma em desse botão** (`icon_em_size × 0.8`, `chrome::ZONE_ICON_SCALE`), em **Acento** `#5ed3bc`, centrado numa caixa do tamanho do botão de fechar. A posição deriva do retângulo do "x", que o layout calcula em todo modo de `[appearance.tabs] show_close_button`: em `always` e `hover`, a caixa tem a **largura do desenho do glifo** e fica à esquerda do retângulo do "x", a **meio `gap`** (4 px) dele (os dois desenhos ficam ~10,6 px um do outro, e não ~21 como na primeira versão; a distância se mede entre desenhos, não entre caixas), e em `hover` o lugar do "x" fica reservado mesmo invisível, de modo que o ícone **não se desloca** quando o "x" aparece; em `never`, a caixa **ocupa o lugar do "x"**. Em `always` e `hover` o ícone consome largura do rótulo (a largura da caixa mais meio `gap`), e o título trunca antes; a aba não muda de largura. Não é botão (sem hover, pressionado nem alvo: o clique é da aba), não anima e não aparece na aba que esmaece ao fechar, no fantasma do arraste nem em aba de grupo colapsado. Um ícone só, qualquer que seja o número de aparelhos. Tooltip sobre a caixa do ícone: "Vista em: nome, nome". **Nenhum valor novo.**

**Campo de rename** `[v1]` — substitui o rótulo no lugar. Largura 120, fundo `#0e1116`, borda `1px #5ed3bc`, raio 4, texto `#e4e8ee` 14px (o tamanho do rótulo e do terminal, [ADR-0065](../adr/0065-fonte-unica-para-terminal-e-chrome.md)), `padding: 2px 5px`, `outline: none`, foco automático. Confirma em `Enter` e no blur; cancela em `Esc`.

A largura é `min(120, largura disponível do rótulo)` — a cláusula sobrevive à mudança da §2.18, que deixou o rótulo sempre no teto (160 px; eram 180), porque um título curto ainda dá uma aba mais estreita que o campo. **A aba não muda de largura ao entrar em rename**: mudar reflui a barra enquanto o usuário digita. Título mais longo que o campo rola dentro dele, com o caret sempre visível. OSC 0/2 que chegue com o campo aberto é registrado mas **não redesenha o campo**: o texto sob o cursor do usuário não muda sozinho.

**Desde o [ADR-0035](../adr/0035-selecao-de-texto-em-campo-de-nome.md)**, o cursor navega pelo texto (setas, `Home`/`End`) e o campo aceita seleção — clique posiciona o cursor no caractere sob o ponto, clique e arraste seleciona, `Ctrl+A`/`Cmd+A` seleciona tudo. O trecho selecionado pinta um retângulo opaco na cor `[terminal.colors] selection_background` por baixo do texto; o caret some enquanto há seleção ativa.

**Aba no estado `Exited`** ([ADR-0017](../adr/0017-ciclo-de-vida-da-aba.md)): fundo e borda de aba inativa, e o rótulo esmaecido para `#727a86` — o tom do botão de fechar, que é o token de "inerte" da barra. Nenhum indicador (seção 2.17) e nenhum estado novo: o **motivo** de a aba ter ficado aberta é o código de saída escrito no grid, que sobrevive à rolagem e continua lá quando o usuário voltar; um quarto estado de aba exigiria cor nova para dizer o que a nota já diz.

**Cor de grupo das abas soltas:** para as abas do grupo implícito do
[ADR-0006](../adr/0006-modelo-de-abas-e-grupos.md), a "cor do grupo" é o `#7b838f` da
seção 1.6 — o `ungrouped_color` do arquivo de exemplo. Sem sublinhado e sem cápsula,
quem ainda o usa é o realce de fronteira do arraste sobre um run implícito (§2.19) e o
fantasma do arraste de grupo.

### 2.5.1 Aba fixada `[v1]`

[PRD-021](../prd/prd-021-abas-fixadas.md), [ADR-0087](../adr/0087-zona-de-abas-fixadas-na-barra.md) §2 e §3, [ADR-0088](../adr/0088-icone-da-aba-fixada.md). A aba fixada é uma **caixa de aba solta sem rótulo**, quadrada (**40×40**, a caixa do botão de menu do app, §2.2 item 0), na zona de fixadas da §2.2 (item 0.5). O desenho é o da aba solta da §2.5 — raio 6 (`tab_corner_radius`), borda de aba solta, sombra em camadas quando `[appearance.groups] shadow` — com o **ícone** de 20px (`icon_em_size`) centrado onde estaria o rótulo. **Não tem botão de fechar**: o gesto de fechar é o menu de contexto ou o atalho, e fechar uma fixada a desafixa (§2.15, diálogo). Nenhum valor novo: caixa, margens, vão, cores, raio, sombra, alfa e ponto saem de tokens que já existem.

| Estado | Fundo e borda | Ícone |
|---|---|---|
| Inativa | `tab_inactive_*`, `inactive_border_width` | alfa 1 |
| Ativa | `tab_active_*`, `active_border_width` | alfa 1 |
| Hover | o do estado, com `brightness(1.18)` | — |
| Pressionada | o do estado **sem** o brilho: o press arma `Drag::TabPressed`, que suprime o hover da barra, como em toda aba e no botão de menu | — |
| Não iniciada (fixada SSH dormente, [ADR-0037](../adr/0037-aba-nao-iniciada.md)) | o do estado de base | alfa **`.45`** |
| Encerrada (`Exited`) | `tab_inactive_*` **mesmo ativa** | alfa **`.45`** |

As duas linhas de baixo traduzem a §2.5 para uma caixa sem texto: **não iniciada** é modificador e só esmaece o que seria o rótulo — aqui o ícone —, com o alfa `.45` que a §2.5 já usa; **encerrada** mantém o fundo de inativa e troca o esmaecimento do rótulo (`#727a86`, uma cor de texto que não se aplica a uma imagem) pelo mesmo `.45`. Uma fixada dormente inativa e uma encerrada inativa ficam iguais na barra: a diferença está no grid (a nota de conexão, o código de saída) e no tooltip. **Seleção não se aplica** (RF-21.3): `Ctrl`/`Shift`+clique numa fixada é um clique simples, e o intervalo do `Shift` exclui as fixadas.

**Ícone.** O ícone próprio da fixada (`[icon]` / `icon.png`, ADR-0088) quando a cadeia o resolve; sem ele — e enquanto o resultado da thread não chega — a caixa desenha o ícone **`app-window`** do Lucide (face de ícones, em de `icon_em_size`, centrado na caixa), na cor de texto do estado da aba e com o mesmo alfa `.45` de não iniciada e encerrada. O ícone do app (o PNG do botão de menu) **não** é mais o fallback da fixada: ele fica só no botão de menu do app (ADR-0079), e a caixa da fixada não muda de tamanho nem de fundo por causa disso.

**Ponto de atividade e campainha** (§2.17): o ponto de 6×6 é desenhado **sobre a caixa**, no canto superior direito, a `padding_right` (6px) das bordas de cima e da direita — a margem que a aba dá ao botão de fechar —, sem mudar o tamanho da caixa. Mesmas cores e mesma regra de "campainha vence"; nunca em caixa encerrada.

**Indicador de aba vista pelo celular** — **implementado em 2026-11-20, aval visual pendente** ([ADR-0112](../adr/0112-indicador-de-aba-vista-pelo-celular.md) §3): um ponto **6×6, raio 50%, em Acento** `#5ed3bc`, sobre a caixa no canto **inferior** direito, a `padding_right` (6px) das bordas de baixo e da direita — o espelho do ponto de atividade e campainha, com o qual convive. Não muda o tamanho da caixa e aparece em todo estado da fixada, encerrada e não iniciada inclusive. O tooltip da fixada ganha "Vista em: nome, nome" depois do título.

**Tooltip** (§2.20): a fixada **sempre** tem tooltip, com o título da aba, depois dos 600 ms de hover parado. O rótulo dela está truncado a zero, e a regra do ADR-0019 existe para mostrar o texto que não coube.

**Gestos.** O clique ativa; o menu de contexto (§2.16) tem "Desafixar aba"; **duplo clique só ativa** — não há rótulo onde editar, e `tab.rename` com a fixada ativa não faz nada. A fixada ativa **não faz a trilha rolar** (§2.18): a zona já está sempre à vista. Acessibilidade: um nó `Tab` no mesmo `TabList`, **antes** das abas da trilha e depois do botão do app, com o título e os estados de sempre mais "fixada" (`access.state_pinned`), e sem nó de botão de fechar. A fixada **arrasta** como uma aba da trilha, com o fantasma quadrado, e o arraste de e para a zona é o da §2.19 ("Arraste de e para a zona de fixadas").

### 2.6 Botão de nova aba `[v1]`

**Quadrado, sem respiro lateral**: **30×30** dentro de um grupo explícito (`right_zone_button_size`,
o que cabe na aba) e **40×40** fora dele — o "+" de um run de abas soltas e o avulso ao fim da
trilha —, o mesmo dos botões de sessões (§2.22) e de configurações e do
botão de menu do app (`app_menu_button_size`, [ADR-0082](../adr/0082-botoes-da-barra-com-o-tamanho-do-botao-de-menu.md)). Raio da aba
(`tab_corner_radius`), ícone Lucide `plus` na em de 20px, **sem borda**. Em repouso só o
ícone aparece; **hover** revela o fundo dos botões de janela
(`window_controls.hover_background`) e **pressed** o `pressed_background`, como nos botões
da zona fixa (mesma função de desenho, `paint_zone_icon_button`). A aba nova abre no
**release** sobre o mesmo botão, não no press (o botão de fechar da aba também
dispara no release, e a regra vale para todo botão e item do app, [ADR-0081](../adr/0081-disparo-no-release-para-botoes-e-itens.md): rodapé, faixa e guia da tela de configurações, editor de perfil, overlays; o estado pressionado é um passo de brilho acima do hover, hoje só nos botões do rodapé, da faixa e nos itens da guia). Dentro de um grupo, o "+" ganha à direita
metade de `icon_button_padding_x` a mais que o `wrapper_padding` das outras bordas. A descrição anterior (17×17 de desenho,
25×17 de alvo, borda `1px #262b34`, hover `#262b34`) deixou de valer.

**Um por grupo, e só.** O botão fica logo depois da última aba do wrapper e executa
`group.new_tab` naquele grupo (RF-2.8), inclusive num run implícito, que é o que dá
um "+" às abas soltas. `show_new_tab_button = false` desliga o botão e devolve a
largura dele ao wrapper.

**Grupo colapsado não tem botão.** O wrapper colapsado é a pílula e mais nada: as
abas dele sumiram da barra (§2.4), e um "+" ao lado da pílula criaria aba num grupo
cujas abas não estão à vista. O wrapper encolhe para caber só a pílula, que é o que
faz o colapso parecer colapso.

**Mais um, ao fim da trilha, para a aba solta.** Fica **fora** de qualquer wrapper,
sobre o fundo da barra, e cria uma aba fora de todo grupo. Só aparece quando o último
grupo da barra é **explícito**: se a barra já termina num run de abas soltas, o "+"
daquele run cria exatamente isso, no mesmo lugar. É ele que cobre o caso em que toda
aba está em grupo — sem ele, um workspace com um único grupo colapsado não tem gesto
nenhum que crie uma aba solta. Aparece também quando a trilha está **vazia** mas a
zona tem abas fixadas (§2.5.1): não há run nenhum cujo "+" crie a aba, e ele é então o
primeiro item da trilha, sem `trilha_gap` antes.

**A cor do ícone depende do que está atrás dele**, e é o único lugar do chrome que
decide cor assim: `#12151a` sobre a cápsula de cor cheia de um grupo explícito,
`#e4e8ee` sobre a barra escura de um run de abas soltas, que não tem cápsula.

Houve também um botão **global**, numa zona fixa à direita da barra (§2.2), entre a
F3 e o fim dela. Foi removido: com um "+" por grupo, e todo run de abas soltas sendo
um grupo implícito, ele era um segundo botão para a mesma ação a um palmo do
primeiro. A zona ficou, e hoje carrega o botão de configurações. Ver a seção 4.4.

### 2.7 Área de terminal `[v1]`

Fundo `#0f1216`, desenhado dentro de um **quadro arredondado** — raio 6 (o mesmo das
abas), 6px de margem da borda da janela nos três lados que não encostam na barra de
abas, e a sombra em camadas da §1.7 por baixo. Em cima ele começa colado em
`bar_height`, sem gap: um vão ali é uma linha visível entre a trilha e o terminal. A
grade fica recuada mais 6px por dentro do quadro, nos quatro lados. Tudo pedido do
usuário, com os valores tirados de `trilha_padding` e `wrapper_padding` (§1.7) — nada
de número novo. Registro na seção 4.4.

Com a aba dividida em painéis, **este quadro se repete por painel** — ver a §2.7.1. O
canvas desenhava outra coisa (divisor de 1px sobre `#23272f`, `border-top: 2px` na cor
do grupo no painel focado e um cabeçalho por painel); as três foram recusadas pelo
[ADR-0053](../adr/0053-paineis-divididos.md), e o cabeçalho está registrado na §4.3
como elemento do canvas deliberadamente não construído.

**Imagem de fundo** `[v1]` ([PRD-017](../prd/prd-017-imagem-de-fundo-do-terminal.md), [ADR-0061](../adr/0061-imagem-de-fundo-do-terminal.md)) — com `[terminal.background_image] path` preenchido, **o quadro de cada terminal** (aba solta, aba de grupo, cada painel da §2.7.1, cada um com a imagem **inteira**) ganha uma PNG ou JPEG logo acima do fundo `#0f1216` e logo abaixo de tudo o que a grade desenha: fundo de célula, texto, sublinhado, seleção, realce de busca, affordance de hyperlink e cursor. A barra de busca, os avisos, os menus e os diálogos continuam por cima. Com `path` vazio, que é o padrão, o quadro é pixel por pixel o de antes.

- **Onde.** O retângulo é o quadro inteiro do painel, **padding incluído**, recortado pelo mesmo raio 6: os cantos continuam arredondados. O vão de 6px entre painéis (§2.7.1), a barra de abas, a barra de status e a janela de configurações **não recebem imagem**.
- **Três modos.** `stretch` (padrão) estica a imagem até o quadro nos dois eixos, **sem manter a proporção**. `tile` a repete no tamanho natural a partir do canto superior esquerdo do quadro, e o que passa da borda direita e da de baixo fica cortado. `center` a põe no tamanho natural no meio do quadro: menor que ele, sobra o fundo do terminal em volta; maior, é cortada nas bordas, mantendo o centro, e cada eixo se resolve sozinho. **Tamanho natural é um pixel da imagem por pixel físico**: a imagem não cresce com a escala da janela nem com o zoom de fonte, e a origem do `tile` e do `center` cai num pixel físico inteiro.
- **Opacidade.** O alfa efetivo é `opacity × background_opacity`: com o terminal a `0.8` e a imagem a `0.5`, a imagem sai a `0.4`. Numa janela transparente o fundo do quadro escreve o alfa `b = background_opacity` e a imagem compõe por cima, de modo que o alfa final é `b + i·(1 − b)`, menor que `1` sempre que `b < 1`: **a imagem nunca torna opaco um terminal transparente**. Ela também não liga a transparência da janela por conta própria.
- **Célula com fundo próprio** (cor ANSI, de 256 ou true color posta pelo programa) **cobre** a imagem, como cobre o fundo; célula sem ele a deixa aparecer. Num `htop` ou num editor com tema, a imagem some onde o programa pinta.
- **Enquanto carrega, ou se falhar**, o quadro é o de sempre; ao trocar de imagem, a anterior fica até a nova chegar.

Nenhuma cor, dimensão, raio ou espaçamento novo: o recorte é o raio do quadro, o retângulo é o quadro, e os únicos valores novos são os padrões das três chaves, que estão no [arquivo de exemplo](../config/porecatu.example.toml). Registro na seção 4.4.

**Imagem de fundo da janela** `[v1]` ([PRD-018](../prd/prd-018-imagem-de-fundo-da-janela.md), [ADR-0062](../adr/0062-imagem-de-fundo-da-janela.md)) — com `[appearance.window.background_image] path` preenchido, uma PNG ou JPEG cobre **a janela inteira** (uma imagem só, posta pela janela, não por quadro) e fica **abaixo de todo quadro de terminal**: acima da cor de fundo da janela e abaixo da sombra, do fundo, da imagem do terminal e das células de cada quadro. Com `path` vazio, que é o padrão, a janela é pixel por pixel a de antes.

- **Onde aparece.** Na margem de 6px, no vão entre painéis (§2.7.1), atrás da barra de abas (§2.2) e da barra de status (§2.8). A borda de 1px da janela continua por cima, e a janela de configurações **não recebe imagem**. A sombra de cada quadro cai sobre a imagem como caía sobre a cor.
- **Através do quadro translúcido.** Com `background_opacity < 1`, a imagem da janela aparece **dentro** do quadro, abaixo do fundo dele e da imagem do terminal, fazendo o papel que o desktop faz. Em janela opaca, ou com o terminal opaco, o fundo do quadro a cobre e nada muda.
- **Em janela transparente**, o fundo do quadro vira **três** coisas, nesta ordem: um furo transparente na forma do quadro, a imagem da janela recortada por ele (a mesma posição e o mesmo recorte da imagem fora do quadro, sem costura na borda) e o fundo do quadro em blend normal com o alfa `b = background_opacity`. O pixel final é `fundo·b + imagem·i·(1 − b)`, onde `i` é a opacidade da imagem: com `i = 1` o desktop some de trás do quadro, e com `i` menor ele volta na medida do que falta.
- **Célula com fundo próprio** cobre as duas imagens, como cobre o fundo. Em janela transparente, ela mostra o desktop, não a imagem da janela.
- **Três modos e opacidade.** Os mesmos `stretch`, `tile` e `center` da imagem do terminal, com a janela como quadro e um pixel da imagem por pixel físico no `tile` e no `center`. O alfa da imagem é só `opacity`: a opacidade da janela (`[appearance.window] opacity`) já multiplica a cena inteira ao compor.
- **Cantos do quadro.** O fundo do quadro, o furo e a imagem recortada seguem o mesmo raio 6, e fora dele o destino fica como estava: em janela transparente o canto mostra a imagem da janela, ou a cor da barra sem ela, e **nunca o que está atrás da janela**. A faixa antialiasada do raio mistura com o que está embaixo, em proporção. O `Backdrop` arredondado é desenhado em duas passadas (apagar com cobertura e somar a cor) por isso: com `REPLACE` o desktop aparecia pelos cantos e por uma faixa de um pixel ao longo do arco (corrigido em 2026-10-06; registro no ADR-0062).
- **Enquanto carrega, ou se falhar**, a janela é a de sempre; ao trocar de imagem, a anterior fica até a nova chegar. Apontar as duas chaves para o mesmo arquivo carrega e guarda a imagem **uma vez**.

Nenhuma cor, dimensão, raio ou espaçamento novo: os únicos valores novos são os padrões das três chaves, no [arquivo de exemplo](../config/porecatu.example.toml). Registro na seção 4.4.

**Efeito acrílico** `[v1]` ([PRD-019](../prd/prd-019-efeito-acrilico-no-fundo-do-terminal.md), [ADR-0068](../adr/0068-efeito-acrilico-no-fundo-do-terminal.md)) — com `[terminal.acrylic] enabled = true`, o que aparece **através do quadro do terminal** é a imagem de fundo da janela **desfocada**, e fora do quadro ela segue nítida. Com `enabled = false`, que é o padrão, o quadro é pixel por pixel o de antes.

- **Ordem dentro do quadro**, de baixo para cima: a sombra em camadas (§1.2), a imagem da janela **desfocada** recortada pelo quadro e pelo raio 6, o fundo do quadro com `background_opacity` — que faz o papel de **tingimento** —, a imagem do terminal **nítida**, e as células. A barra de abas, a barra de status, a margem de 6px e o vão entre painéis (§2.7.1) continuam mostrando a imagem da janela nítida.
- **Uma imagem desfocada por janela.** Dois painéis vizinhos mostram pedaços contínuos dela: a amostra é pela coordenada de tela, então não há costura, e o vão entre eles mostra a imagem nítida.
- **Só vale com duas condições** juntas: `[appearance.window] opacity = 1.0` (comparação exata) e `[appearance.window.background_image] path` preenchido. Com a janela translúcida o desktop apareceria nítido atrás do que o app desfoca; sem imagem só há uma cor lisa para desfocar. Faltando uma, o quadro é desenhado **sem** o efeito e um aviso diz qual falta (a opacidade vence quando faltam as duas). O critério é a configuração, não o estado da carga: enquanto a imagem carrega, ou se falhou, o desfoque é só da cor de fundo da janela, sem efeito visível, e a imagem aparece desfocada quando chega.
- **Na medida de `background_opacity`.** Com `1.0` o fundo do quadro é opaco e cobre o efeito, como cobre a imagem nítida — a descrição da opção e o guia dizem isso.
- **Só desfoque e tingimento.** Sem ruído, camada de luminosidade ou aumento de saturação, como no acrílico da Microsoft.
- **Raio.** `blur` de 1 a 64, em pixels **lógicos** (fora da faixa é limitado e a recarga avisa); o físico é `blur × escala`, então o mesmo valor desfoca o mesmo tanto em 100% e em 150%. O desfoque é refeito só quando muda a imagem, o `blur`, a cor de fundo da janela, o tamanho ou a escala — nunca por saída do terminal.
- **Tela de configurações.** As duas opções do grupo Aparência (efeito acrílico e desfoque) ficam **esmaecidas e sem edição**, com uma nota em 11px no Terciário `#828a96` abaixo da descrição — "Exige a opacidade da janela em 100%" ou "Exige uma imagem de fundo da janela" —, quando falta uma condição, avaliada com os valores ainda não salvos. Esmaecer não apaga nada: o valor do arquivo e uma pendência já feita continuam.
- **Não aparece** na janela de configurações, nos widgets de chrome (avisos, menus, tooltip, popovers, editor de grupo, diálogos, barra de busca), nem desfoca a imagem do terminal, a barra de abas, a barra de status, a margem ou o vão.

Nenhuma cor, dimensão, raio ou espaçamento novo: o recorte é o quadro e o raio dele, o tingimento é o fundo que já existe, e os únicos valores novos são os padrões das duas chaves, no [arquivo de exemplo](../config/porecatu.example.toml). **Aval visual do dono do produto pendente.** Registro na seção 4.4.

**Conteúdo** — `padding: 12px 14px`, mono 12.5px, `line-height: 1.75`, `white-space: pre-wrap`.

**Prompt e cursor** `[v1]` — primeira parte do prompt na cor do grupo, segunda em `#6b737e`. Cursor de uma célula de largura e `1.2 ×` o tamanho da fonte de altura (§1.7), cor do grupo, `animation: blink 1.1s step-end infinite`. Ele é ancorado no **topo** da linha, não centrado na altura de linha: a caixa do glyph começa ali, e a folga do `line-height` de 1.75 fica embaixo.

Cores de saída: padrão `#c7ccd6`, esmaecido `#6f7783`, sucesso `#86c56a`, aviso `#e0b060`, erro `#ef8a8a`, destaque `#5ed3bc`.

### 2.7.1 Painéis `[v1]`

Uma aba dividida ([PRD-006](../prd/prd-006-paineis-divididos.md),
[ADR-0053](../adr/0053-paineis-divididos.md)) **repete o quadro da §2.7 por painel**:
mesmo fundo `#0f1216`, mesmo raio 6, mesma sombra em camadas por baixo, mesmos 6px de
padding entre a borda do quadro e a grade. Um painel é indistinguível de um terminal
inteiro — é o pedido literal do dono do produto, e é o que faz o recurso não precisar
de nenhum valor novo.

**O divisor é o vão, e nada mais.** Entre dois painéis irmãos ficam **6px** de fundo
de janela, a mesma medida que já separa o quadro da borda da janela nos três lados da
§2.7 (§1.7). Não há linha, traço, alça, gradiente nem sombra própria do divisor: o que
separa dois painéis é o mesmo nada que já separa o terminal da janela. O canvas pedia
`gap: 1px` sobre `#23272f`; entre dois quadros que já têm sombra e fundo próprio, uma
linha seria a terceira separação no mesmo lugar — o argumento que já tirou a borda do
topo da barra de status (§2.8) e a borda inferior da barra de abas (§4.4).

O vão **sai da área útil antes** do cálculo de linhas e colunas, como toda mobília
(§2.8): o que cada painel recebe é o retângulo dele menos o padding, e é dele que saem
as colunas e as linhas daquele PTY.

**O foco é o cursor, e só.** O painel focado desenha o cursor da §2.7 como sempre — uma
célula de largura, `1.2 ×` o tamanho da fonte de altura, cor do grupo. Os demais
desenham **o mesmo cursor vazado**: preenchimento transparente e borda de 1px (§1.3) na
mesma cor, no mesmo retângulo. Nenhuma borda no quadro, nenhum ponto, nenhum cabeçalho
e nenhum esmaecimento — o quadro de um painel sem foco é pixel por pixel o de um painel
com foco, exceto ali. Com um painel só, não há o que distinguir e o cursor é sempre o
cheio.

**Sobre o divisor**, o cursor do mouse vira o de redimensionamento do eixo
correspondente, e a faixa sensível é o próprio vão de 6px. Dentro dele o arraste do
divisor vence a borda de resize da janela; fora dele, a borda continua sendo a borda
([ADR-0027](../adr/0027-controles-de-janela-e-resize-proprios.md)) — a mesma
precedência que os botões de janela (§2.2.1) e o indicador de commits (§2.8) já
resolvem.

**Nada mais muda.** A barra de busca (§2.21) passa a se posicionar sobre o quadro do
painel focado em vez do quadro da aba; a barra de abas, a trilha, as cápsulas e as
pílulas não são tocadas ([ADR-0032](../adr/0032-interface-do-v1-fechada.md)); e a barra
de status ganha um segmento, descrito na §2.8.

### 2.8 Barra de status `[v1]`

Faixa fixa no rodapé da janela, largura cheia, na camada `Chrome` ([ADR-0048](../adr/0048-barra-de-status.md)). Altura 26, `padding: 0 12`, mono 10.5px (§1.1) em `#a8b0bb` (token "Secundário", §1.4), `gap: 16` entre segmentos.

**A faixa não pinta fundo próprio.** O fundo da janela ali já é `#1b1f26` (token "Barras", §1.2), e um quad opaco por cima cobriria a **sombra do quadro do terminal** (§1.2, §2.7), que desce 7,5px sobre o topo da faixa — em tela, a sombra aparecia decepada numa linha reta. Sem o quad, ela cai sobre o fundo da janela e o texto, que começa a 7,75px do topo, fica logo abaixo dela. Pelo mesmo motivo, com a imagem de fundo da janela exibida (§2.7), a imagem aparece atrás da faixa.

**Sem linha separadora no topo.** O desenho original pedia uma borda `#23272f`; o binário não a pinta. Com o quadro encostado na faixa, o que separa os dois é a **sombra do quadro** mais a diferença de fundo — `#0f1216` do terminal contra `#1b1f26` da janela. Uma borda ali seria uma terceira separação (§4.4).

**A cor do texto não é a do desenho.** Ele pedia `#6b737e` ("Tênue"), que a 10.5px dá 3.45:1 contra o fundo — abaixo do mínimo WCAG AA para texto pequeno, e quase indistinguível em tela. É `#a8b0bb`, 7.55:1, a mesma correção que o corpo do aviso já recebera pelo mesmo motivo (§2.14).

Ela **encolhe a grade**, não a sobrepõe. O quadro do terminal (§2.7) **encosta nela**, sem `terminal_frame_margin` — como já encosta na barra de abas em cima, e pela mesma razão: um vão entre duas barras de chrome lê como uma linha a mais. O `margin` da base só volta a valer, contra a borda da janela, quando a barra está desligada (`[appearance.status_bar] enabled = false`) — e aí ela não desenha **nem ocupa altura**, com a grade voltando ao tamanho que teria sem ela.

Até nove segmentos, seis à esquerda e três à direita:

| Zona | Segmento | Cor |
|---|---|---|
| Esquerda | nome do shell | `#5ed3bc` (acento, §1.5) |
| Esquerda | diretório atual, com `~` no lugar do home e truncado à direita quando não cabe | a de base, ou `#828a96` quando o diretório não veio de OSC 7 |
| Esquerda | ícone `git-branch` mais o nome da branch; ausente fora de um repositório | a de base, nos dois |
| Esquerda | ícone de seta para baixo mais a contagem de commits atrás do remoto; ausente quando não há nenhum | `#5ed3bc` (acento), sublinhado sob o cursor |
| Esquerda | nome do grupo da aba ativa; ausente em grupo implícito | a de base |
| Esquerda | contagem de painéis da aba ativa; **ausente com um painel só** | a de base |
| Direita | `UTF-8` | a de base |
| Direita | sistema | a de base |
| Direita | relógio do sistema, `HH:MM` (24 h, hora local), **só em tela cheia** — fecha a zona, depois do sistema | a de base |

**O relógio** existe porque, em tela cheia, a barra de título some e com ela o relógio do sistema. Fora da tela cheia o segmento não existe. Não é clicável nem tem ícone, e a barra repinta uma vez por minuto (`ControlFlow::WaitUntil` até a próxima virada, sem thread). Como os outros segmentos da direita, some por inteiro em vez de truncar quando não cabe.

**Os cinco primeiros descrevem o painel focado** quando a aba está dividida (§2.7.1) — shell, diretório, branch, commits e grupo. Não é mudança de regra: a barra sempre descreveu o terminal em foco, e o terminal em foco passou a ser um painel.

**O segmento de branch** ([ADR-0049](../adr/0049-branch-git-na-barra-de-status.md)) vem logo depois do diretório: o repositório é propriedade dele. O ícone é `git-branch` do Lucide, com em de `icon_em_size * 0.8` — o mesmo multiplicador do botão de configurações (§1.1), e ele cai aqui porque a fonte da barra é 10.5px contra os 13px do rótulo de aba. Entre o ícone e o nome **não há `gap`**: a glyph avança 1 em e o desenho preenche 0.84 dela, e essa sobra é a folga. Fora de um repositório o segmento inteiro desaparece — o ícone *é* o indicador de que há um, e não existe versão apagada dele.

**O segmento de commits atrás do remoto** ([ADR-0052](../adr/0052-sincronizacao-com-o-remoto-do-git.md), [PRD-013](../prd/prd-013-sincronizacao-com-o-remoto-do-git.md)) vem logo depois da branch: a contagem é propriedade dela, como a branch é propriedade do diretório. Ícone de seta para baixo da mesma face Lucide, com a **mesma em** do ícone de branch, e o rótulo por extenso — `3 commits atrás`, com singular e plural. Entre o ícone e o texto não há `gap`, pela mesma razão do segmento de branch. Ele é o **segundo item colorido da barra** e o **primeiro alvo clicável** dela, e as duas coisas andam juntas: sob o cursor ganha **sublinhado** e o cursor vira o de mão, a mesma affordance do hyperlink OSC 8 (§3). Com commits locais ainda não enviados, o rótulo vira `2 atrás, 1 à frente` e o segmento **deixa de ser clicável** — o `pull --ff-only` falharia por definição, e a barra não oferece um alvo que já se sabe quebrado. **Sem commits novos o segmento inteiro desaparece**, como o de branch fora de um repositório: não há versão apagada nem "0 atrás". Nunca é truncado — em janela estreita cai inteiro, como a branch.

**O diretório em `#828a96` é o RF-9.4**: o caminho exibido é o de spawn, não o atual, porque o shell não emitiu OSC 7. É o token "Terciário" (§1.4), um degrau abaixo da cor de base na escada de ênfase de texto — e não um alfa sobre ela: a `.45`, o caminho caía para 2.61:1 e ficava ilegível, o que apaga o dado em vez de marcá-lo. Continua em 4.74:1, acima do mínimo AA.

**Enquanto o `pull` roda** ([ADR-0101](../adr/0101-indicador-de-atualizacao-do-pull-na-barra-de-status.md)) o segmento de commits é **substituído** por `Atualizando repositório`, no mesmo lugar e na mesma cor de acento, com um **arco girando** no lugar da seta: três quartos de círculo desenhados em `Polyline` (raio `0,3 em`, traço `em / 12`, pontas redondas), uma volta a cada 900 ms, a ~30 quadros por segundo. Não é clicável, não sublinha e não tem cursor de mão. Com `appearance.window.animations = false` o arco fica parado. Some junto com o `pull`.

**Sem sombra** — a barra é encostada e opaca, não flutua, como a barra de busca (§2.21). **Sem animação**, salvo o arco acima, que dura só o `pull`. A zona de resize da janela (§1.7, [ADR-0027](../adr/0027-controles-de-janela-e-resize-proprios.md) — 6px por default, e configurável) continua valendo sobre ela em toda a extensão, **com uma exceção**: o retângulo do segmento de commits atrás do remoto, que vence dentro dos próprios limites — a mesma precedência que os botões de janela têm contra o canto superior direito ([ADR-0052](../adr/0052-sincronizacao-com-o-remoto-do-git.md) §9). Os cantos de redimensionamento diagonal nunca são alcançados, porque aquele segmento nasce depois do `padding` e de três outros. Fora dele, o que a barra faz com o mouse continua sendo uma coisa só: impedir que o clique chegue à grade.

**O segmento de contagem de painéis** ([ADR-0053](../adr/0053-paineis-divididos.md) §14) fecha a zona esquerda, e existe **só com dois ou mais painéis** — `2 painéis`, `3 painéis`, por extenso como a contagem de commits. Com um painel ele não existe: nem "1 painel", nem versão apagada dele, que é a regra de ausência que os dois segmentos de Git já seguem, e a condição exata sob a qual o [ADR-0048](../adr/0048-barra-de-status.md) §5 tinha prometido que ele voltaria. Não é clicável e não tem ícone.

O mockup desenha um segmento a mais: a **versão do app** ao lado do sistema, tirada por não mudar entre execuções (§4.4). A **contagem de painéis**, que também estava só no desenho, entrou com o [PRD-006](../prd/prd-006-paineis-divididos.md) em 2026-09-15.

### 2.9 Menu de perfis `[v1]`

Descreve o binário ([ADR-0028](../adr/0028-o-binario-como-referencia-visual.md)). É o menu de contexto (§2.16) **ancorado no botão `+`**: pelo clique direito em qualquer `+` de grupo ou no de abas soltas, ou por `profile.open_menu`. Abre abaixo do botão, com o `offset_y` do editor de grupo (§2.10) entre os dois, e vira nos dois eixos como o menu de contexto — sem espaço à direita alinha à borda direita do botão, sem espaço embaixo abre acima. Mesmos tokens da §2.16: fundo, borda, raio 8, `padding: 6`, sombra em camadas, itens `padding: 7px 8px` com raio 5, texto 12.5px `#d7dce3`, hover `#242a33`, divisor `1px #2a2f38` com `margin: 5px 4px`. **Largura:** a do conteúdo, entre o mínimo do menu de contexto (200) e o máximo de 320 (a do aviso); o rótulo que não cabe trunca com reticências.

Cada linha tem uma **coluna de badge** à esquerda — a largura do badge mais largo, para os nomes alinharem; a linha do `[shell]` e "Novo grupo de abas" deixam a coluna vazia —, o nome e, à direita, a tecla vinculada em mono 9.5px `#5c646f` (`profile.new_tab_N` nos declarados, `group.create` em "Novo grupo de abas"). O badge tem a anatomia da §2.5 item 1, **na cor do grupo de destino** (o do `+` clicado, ou o da aba ativa pela ação), não numa cor por perfil. Ordem das linhas, divisores e o que não se repete: [PRD-007](../prd/prd-007-perfis-de-aba.md) RF-7.9. Os detectados chegam depois da primeira abertura do menu no processo e entram sem fechá-lo nem mover o realce.

**O que o canvas desenhava e não entrou:** o cabeçalho "Perfis" em caixa alta, a animação `pop .13s` e uma cor própria por perfil. Registro na §4.4.

### 2.10 Editor de grupo `[v1]`

Popover largura 380, `padding: 14`, `gap: 13`. Mesmo fundo, borda e raio do menu de perfis. Posicionado horizontalmente sobre o grupo que está sendo editado.

> **A borda de 1px continua**, mas desde a F4 etapa 6 o popover também leva a sombra em camadas da §1.7 ([ADR-0032](../adr/0032-interface-do-v1-fechada.md) §2). O `pop .13s` **não entra**: a única animação do v1 é o `reflow` (§1.10, ADR-0022, com a lista de consumidores fechada em dois).

**Posição vertical: 8 px abaixo da borda inferior da barra de abas**, não o
`top: 76px` que o canvas usa. Aquele valor pressupõe a barra de título `[v2]` de
36 px somada à barra de abas; no v1 o default é `decorations = true`, a barra de
abas começa em `y = 0` e o valor fixo desenharia o popover flutuando sobre a
grade com uma folga arbitrária. Os 8 px são o mesmo respiro da pilha de avisos
(§2.14). Com `tab_bar_position = "bottom"`, o editor abre **acima** da barra, com
a mesma folga.

**Flip nos dois eixos**, como o menu de contexto (§2.16): a borda direita nunca
passa da janela, e se não couber abaixo da barra o popover vira para cima. Camada
**popover** do [ADR-0018](../adr/0018-composicao-de-frame.md), compartilhada com
o menu de contexto e o tooltip — e o editor **nunca** coexiste com o menu de
contexto ([ADR-0023](../adr/0023-editor-de-grupo.md)).

1. **Rótulo do grupo** — seção 10px uppercase `#5c646f` + input largura total, fundo `#0f1216`, borda `#333a45` (foco `#5ed3bc`), raio 5, 13px `#e4e8ee`, `padding: 7px 9px`, foco automático. Edição ao vivo: o nome muda na barra enquanto se digita. **Desde o [ADR-0035](../adr/0035-selecao-de-texto-em-campo-de-nome.md)**, cursor navegável (setas, `Home`/`End`) e seleção por clique/arraste/`Ctrl+A`, com o trecho selecionado pintado em `[terminal.colors] selection_background` por baixo do texto; o caret some enquanto há seleção.
2. **Cor** — dez swatches 28×28 **numa fileira só** (o popover tem 380px para isso), raio 6, `gap: 8`, borda `2px`. O selecionado ganha anel `#eef2f4`; os demais, `transparent`.
3. **Divisor** `1px #2a2f38`.
4. **Ações** — "Colapsar/Expandir grupo" com chip de tecla à direita; "Desagrupar abas"; "Fechar grupo (N abas)" em `#e08585`, hover `#2e2224`; e, por último, **"Mover para janela…"** ([PRD-022](../prd/prd-022-abas-e-grupos-entre-janelas.md) RF-22.20, [ADR-0090](../adr/0090-transferencia-de-abas-entre-janelas.md) §6), item comum (sem tom destrutivo), que fecha o editor e abre o popover da §2.23. A lista é a mesma do menu de contexto do grupo (§2.16), e com o quarto item o popover fica **uma linha mais alto**, sem nenhum valor novo (a altura é a das linhas da lista).

O rótulo do botão alterna entre "Colapsar grupo" e "Expandir grupo" conforme o estado.

**Fecha em clique fora, `Esc` ou perda de foco da janela** — e não tem overlay: overlay é da camada modal e é a marca do diálogo destrutivo (§2.15). "Fechar grupo (N abas)" abre o diálogo de confirmação **por cima** do editor, que permanece atrás; cancelar volta para ele.

**Navegação por teclado.** `Tab` e `Shift+Tab` percorrem as três regiões — campo, faixa de swatches, lista de ações. Dentro da faixa e da lista, as setas `Up`/`Down` movem o realce; `Enter` aciona o realçado. No campo, `Left`/`Right`/`Home`/`End` movem o cursor no texto ([ADR-0035](../adr/0035-selecao-de-texto-em-campo-de-nome.md)) e `Enter` confirma e fecha. `Esc` restaura o nome anterior e fecha, mesmo com a edição ao vivo tendo mudado a barra. Hover e foco por teclado são o **mesmo** realce `#242a33` e são mutuamente exclusivos, como em §2.16.

**Os dez swatches são a única superfície de cor do v1.** A entrada por valor hexadecimal do RF-2.10 fica diferida: quem quer outra cor a coloca na `palette` da config (RF-4.18). Ver [ADR-0023](../adr/0023-editor-de-grupo.md).

### 2.10.1 Campo de nome inline na pílula `[v1]`

Sem representação no canvas. É o que o RF-2.4 exige no nascimento do grupo — *"nome vazio, em modo de edição inline"* — e é o **mesmo componente** do input do item 1 acima, renderizado no lugar da pílula em vez de dentro do popover.

Largura 140 — o teto do nome da §2.4 —, ou o que couber se a barra estiver em overflow, no mesmo `min()` que o campo de rename da aba usa. Altura 30 e raio 6, os da pílula, para que **a pílula não mude de tamanho ao entrar em edição**: o swatch e o contador continuam onde estão, e só o nome vira campo. Fundo `#0f1216`, borda `1px #5ed3bc`, texto 12px `#e4e8ee`, `padding: 2px 6px`, foco automático.

Semântica idêntica à do editor: edição ao vivo, `Enter` confirma, `Esc` restaura o valor anterior. Nome vazio é válido e deixa o grupo como marcador colorido (RF-2.9). Ao criar o grupo, o valor anterior é a string vazia — `Esc` deixa o grupo criado e sem nome, e **não** desfaz a criação.

### 2.11 Paleta de comandos `[v2]`

Overlay `rgba(6,7,9,.55)`, `padding-top: 96px`. Modal 600 de largura, `max-height: 440`, raio 10, sombra `0 28px 70px rgba(0,0,0,.6)`, animação `pop .14s`.

**Cabeçalho** `padding: 13px 15px`, borda inferior `#262b34`, `gap: 10`: prompt `>` mono 13px `#5ed3bc`; input transparente 14.5px `#e6eaef` com placeholder "Ir para aba, grupo ou comando…"; chip `Esc` mono 9.5px sobre `#232830`.

**Resultados** `padding: 6`, `gap: 1`. Cada linha `padding: 9px 10px`, raio 6, `gap: 11`, hover `#262c35`; o primeiro resultado de uma busca ativa recebe fundo `#242a33`. Conteúdo: chip de tipo (mono 9px, largura fixa 38, centralizado, tingido `.14`), rótulo 13px `#dfe4ea`, dica 11.5px `#5c646f` truncada, tecla mono 9.5px `#5c646f`.

Tipos e cores: `aba` `#5ed3bc`, `grupo` `#a68cf0`, `ação` `#e0b060`.

Vazio: "Nada encontrado", `padding: 26`, centralizado, 13px `#5c646f`.

### 2.12 Tela de configurações `[v1]`

Uma **janela própria do SO**, não o drawer que o canvas desenhava ([ADR-0059](../adr/0059-janela-de-configuracoes.md), [ADR-0060](../adr/0060-anatomia-da-tela-de-configuracoes.md), [PRD-016](../prd/prd-016-tela-de-configuracoes.md)). No máximo uma por processo, centrada sobre a janela de origem, **900×640** de abertura e **640×420** de mínimo (§1.7). Fora do macOS não tem decoração nativa: o **cabeçalho** tem a altura da barra de abas (§2.2), com o ícone `settings` na em do botão de configurações (`icon_em_size × 0.8`), o título 15px/500 `#e6eaef` depois de um `gap: 8`, a drag region e os três botões de janela (§2.2, ADR-0027). Tudo na camada `Chrome`; a lista de escolha e o tooltip na `Popover`; o diálogo na `Modal`. **Nada anima** — nem o `slidein` do drawer, nem a transição da alternância.

**Guia lateral**, 200px, fundo `bar_background`, separador de 1px `#2a2f38`: doze itens (Geral, Shell, Perfis, **Acesso remoto**, Terminal, Aparência, Sessão, Projeto, Git, Painéis, Gerenciador de tarefas, Atalhos), cada um um item de menu da §2.16 — `padding: 7px 8px`, raio 5, texto 12.5px `#d7dce3`, hover `#242a33`, `gap: 2`. O grupo escolhido tem o fundo **Aba ativa** `#282e37` e o texto **Máximo** `#eaeef3`; o foco do teclado é o anel de 1px `#5ed3bc` do diálogo (§2.15). Um grupo com alteração pendente leva à direita do nome o ponto 6×6 **Acento** `#5ed3bc` (o ponto dos indicadores da aba, §2.17). **Acesso remoto** ([ADR-0108](../adr/0108-superficies-de-ui-do-acesso-remoto.md) §1, anatomia na §2.25) existe no binário desde 2026-11-17: aval visual pendente.

**Painel**, fundo `#171b21`, `padding: 18`, com **rolagem** vertical (sem barra visível) e rodapé fixo. Título do grupo 15px/500 `#e6eaef`; **rótulo de seção** 10px uppercase `#5c646f`, `letter-spacing: .8px`; `gap: 24` entre seções.

**Linha de opção** — fundo `#1c2028`, borda `1px #262b34`, raio 6, `padding: 9px 11px`, `row_gap` (§1.7) entre linhas. À esquerda, o nome 12.5px `#d7dce3` — com, logo depois dele, o **escopo** de classe C ("vale em aba nova") em 11px `#828a96` — sobre a descrição 11px `#5c646f`, cortada com reticências (tooltip com o texto inteiro); à direita, o controle, centrado na vertical, e depois dele:

- o **ponto de pendente** 6×6 Acento, quando a opção mudou e não foi gravada;
- o botão **Restaurar padrão** — ícone `rotate-ccw`, num **quadrado arredondado de 25×25** (`Metrics::restore_size`; era 25×17, e a linha segue com a altura de antes, porque o quadrado cabe no `padding` vertical), raio 4, ícone `#727a86`, hover fundo `#39404b` e ícone `#e4e8ee` (a anatomia do botão de fechar da aba, §2.5) e, **pressionado** (armado pelo press, com o cursor ainda sobre ele), o fundo um passo de brilho acima do hover (`pressed_fill`, [ADR-0081](../adr/0081-disparo-no-release-para-botoes-e-itens.md) §5) —, visível só com a linha sob o cursor ou focada e só se o valor difere do padrão, com tooltip (§2.20). **É o modelo de todo botão da tela**: o destrutivo "Recriar identidade", o "Adicionar" das listas, o botão de escolha, o chip de atalho, os botões dos diálogos e os itens de menu da tela também têm hover na cor do estilo e pressionado um passo de brilho acima (ver o ADR-0060, segundo complemento da revisão de 2026-11-27). Os botões de ícone (`paint::paint_icon_button`, retângulo de `layout::icon_button_rect`) — a lixeira do token, o lápis e o ✕ de perfil, o ✕ de aparelho e o ✕ das listas editáveis — têm todos o mesmo quadrado de 25×25, o mesmo hover e o mesmo pressionado, sem valor novo.

Valor **recusado** (fora da faixa, número malformado, nome de variável vazio ou repetido): a razão em 11px `#ef8a8a` abaixo da descrição e a borda do controle em Erro; o Salvar fica indisponível enquanto houver uma. Toda linha e todo controle focável recebe o anel de foco `#5ed3bc`.

**Controles.**

| Controle | Anatomia |
|---|---|
| Alternância | trilho 34×19, raio 10, `padding: 2`, ligado `#3f8f80` e desligado `#2a3038`; botão 15×15 circular `#f0f3f6`, deslocado 15px quando ligado; **sem transição** |
| Campo de texto e numérico | fundo `#0f1216`, borda `1px #333a45` (foco `#5ed3bc`), raio 5, 13px `#e4e8ee`, `padding: 7px 9px`, altura 30, largura `text_field_width` / `number_field_width` (§1.7); o numérico alinha à direita e `Up`/`Down` somam o passo; cursor e seleção do ADR-0035 |
| Escolha de até três valores | segmentado: os botões do diálogo colados, altura 30, borda `1px #262b34`, texto 12.5px `#d7dce3`, raio 5 só nas pontas; o escolhido com fundo `#282e37`, borda `#39404b` e texto `#eaeef3`; o segmento que não é o escolhido tem **hover** com o fundo `#262b34` do botão de cancelar do diálogo (só as pontas arredondam, a borda segue por cima) e, **pressionado**, um passo de brilho acima — vale para o botão de parear, **+ Perfil local** etc. |
| Escolha com mais valores (idioma) | botão com a anatomia do campo e o caret `chevron-down`; abre a lista no menu de contexto (§2.16) sob ele |
| Lista editável (`shell.args`, diretórios autorizados) | um campo por item, o `X` do botão de fechar da aba à direita e, abaixo, o item "Adicionar" com o ícone `plus`, `gap: 6`; `Alt+Up`/`Alt+Down` reordenam o item em edição. Os diretórios autorizados levam acima o aviso do RF-16.27 em 11px `#e0b060` |
| Lista de nome e valor (`shell.env`) | a lista editável com dois campos por item: o nome em `text_field_width / 2` e o valor no resto |
| Lista de temas | uma linha por tema (`default`, `default_light` e os `thm_*.toml` do usuário, na ordem do ciclo) com a **amostra** de dez quadrados `theme_swatch_size`, raio 3, `gap: 2` — fundo, texto e as oito ANSI normais; o escolhido leva a borda `1px #5ed3bc`; o tema de `theme.cycle`, se difere do arquivo, ganha uma linha 11px `#828a96` abaixo da lista e **nunca** vira pendência |
| Atalho | o **chip** mono 10.5px sobre `#1e232b`, borda `1px #2a2f38`, raio 4, `padding: 3px 7px`, texto `Chord::label` em `#d7dce3`, lado a lado com `gap: 6`; "Nenhum atalho" em `#5c646f`. Em **captura**: borda `#5ed3bc` e a frase "Pressione a combinação…" em `#5c646f`. **Conflito**: abaixo do nome, 11px `#e0b060` com a ação em conflito, e os botões Substituir/Cancelar no lugar dos chips |
| Filtro (Atalhos) | o campo de texto em largura cheia no topo do grupo, com a frase esmaecida `#5c646f` enquanto vazio; filtra a cada tecla por nome ou por tecla |

**Grupo "Perfis"** ([ADR-0075](../adr/0075-superficies-de-ui-do-ssh.md) §6–§7, [ADR-0080](../adr/0080-editor-de-perfil-em-janela-propria.md), [PRD-020](../prd/prd-020-conexoes-ssh.md) RF-20.3 a RF-20.7), tudo com controles que a tela já tem — **nenhum valor novo**. O painel tem o topo, os botões e a lista; o formulário do perfil **não está nele**: abre numa janela própria (abaixo). Seção "Padrões": a escolha do perfil padrão e o interruptor de detecção. Seção "Perfis": uma linha com três botões em segmentado, nenhum escolhido (**+ Perfil local**, **+ Perfil SSH**, **Importar do ~/.ssh/config**), e a lista, uma linha por perfil. A linha, da esquerda para a direita: o **badge** da §2.5 (na cor neutra do grupo implícito, porque aqui não há grupo), o nome e, sob ele, `usuário@host:porta` (ou o programa) em 11px, e — encostados na borda direita, nesta ordem — o **ponto de pendente**, o **lápis** e o **✕** de excluir. O lápis (`icon::PENCIL`, Lucide `pencil`) tem **a anatomia do ✕**, e os dois a do **restaurar padrão** (§2.12): quadrado de 25×25, a em de ícone do chrome e `#727a86`; ficam a `gap: 6` um do outro, o vão que separa o campo do ✕ nas listas editáveis. **Os dois reagem como o restaurar padrão**: no hover o fundo `#39404b` de raio 4 aparece e o ícone vai a `#e4e8ee`; pressionado, o fundo ganha um passo de brilho. (Antes só o ícone mudava de cor, sem fundo, e o alvo era 25×17.) O clique simples só **escolhe** a linha (o contorno de Acento e o alvo do teclado); o lápis, o duplo clique na linha (o limiar de 500 ms do app) e o `Enter` com a linha escolhida abrem o editor; o ✕ abre o diálogo de excluir, e as setas seguem navegando. **+ Perfil local** e **+ Perfil SSH** abrem o editor com um perfil novo: nada entra na lista antes do OK. **Importar** abre, **abaixo da lista**, a seção "Importar": uma linha por bloco `Host` com o interruptor da §2.12; a linha que não dá para importar (já importado, diretiva não suportada, host ou usuário recusado) fica **indisponível** — a mesma aparência da linha dependente (ADR-0068 §10), com o motivo em 11px `#5c646f` abaixo da descrição —, e a linha dos botões **Importar marcados** e **Cancelar**. Arquivo ausente ou recusado: só uma nota esmaecida com a frase do catálogo. Excluir pede o diálogo da §2.15 (variante "excluir perfil").

**Editor de perfil** ([ADR-0080](../adr/0080-editor-de-perfil-em-janela-propria.md)): uma janela do SO própria, **filha e modal** da tela de configurações — no Windows a dona é a tela, que fica desabilitada enquanto o editor existe; nas outras plataformas a tela descarta o input e um clique nela traz o editor à frente (no X11 a tela ainda deixa de ser alvo do ponteiro, e o clique atravessa para a janela de terminal, [ADR-0126](../adr/0126-gerenciador-de-mosaico-e-editor-de-perfil-no-x11.md)) —, centrada sobre a tela e recortada ao monitor, no máximo uma. Abre em **560×398** e não desce de **420×360** (`profile_window_width`, `profile_window_height`, `profile_min_width`, `profile_min_height`, as quatro em `[appearance.settings]`, valem na próxima abertura). **Cabeçalho** da tela (ADR-0060 §1): drag region, borda de resize, o título — "Editar perfil — `<nome>`", "Novo perfil local" ou "Novo perfil SSH" — e **só o botão de fechar**, sem minimizar nem maximizar (o duplo clique no título não maximiza); no macOS, a decoração nativa com só o botão de fechar. Não tem ícone: o título começa onde o ícone da tela começaria. **Corpo**: o formulário em coluna — cada campo com o **rótulo** acima (o nome da linha de opção, 12.5px `#d7dce3`) e o controle logo abaixo (o vão do nome e da descrição da §2.12, `NAME_DESCRIPTION_GAP` = 2); `row_gap` entre uma linha e a seguinte. Alguns campos **dividem a linha**: **nome, identificador e badge** numa, **host e porta** noutra, da esquerda para a direita a `gap: 6` um do outro, cada um com o seu rótulo. O **badge** e a **porta**, mais curtos, ficam com `number_field_width`; o nome e o identificador (e o host) dividem **por igual** o que sobra da linha. Os outros campos ocupam uma linha sozinhos, na **largura útil** (a da janela menos o `padding` de 18 dos dois lados) — o campo de texto, a escolha de autenticação e, nas listas de argumentos e de ambiente, o campo mais o ✕ de cada item. Quando um campo está recusado, a **nota de erro** (11px, Erro) fica abaixo da **linha**, alinhada à esquerda do formulário e na largura útil — a de uma célula estreita não comportaria a frase —, e as notas de uma mesma linha se empilham. Passando da altura, o corpo rola com o modelo da tela. A ordem é a do formulário: nome, identificador e badge; então programa e diretório (local) ou host e porta, usuário, autenticação e arquivo da chave (SSH); no local, as listas de argumentos e de ambiente. **Rodapé**: **Cancelar** e **OK** à direita, na anatomia do rodapé da tela; OK é o botão primário (o par "ligado" da alternância). À **esquerda**, num perfil SSH com cofre do sistema, **Esquecer senha** e **Esquecer passphrase**, no estilo do botão Cancelar: ficam **desabilitados** (esmaecidos, nunca ausentes, e fora do `Tab`) quando o cofre não tem senha ou passphrase guardada para o perfil — a pergunta ao cofre é refeita quando o host, a porta, o usuário ou o arquivo da chave mudam, e depois de esquecer. Esquecer age na hora e Cancelar não o desfaz. O foco do teclado é o anel de 1px de Acento da §2.15, e o foco num campo de texto já é a edição dele. O editor trabalha numa **cópia**: OK valida e leva o perfil às alterações pendentes (o ponto na linha e a contagem do rodapé da tela) **sem gravar** — o Salvar é o da tela —, e com problema não fecha, mostra as notas e leva o foco ao primeiro campo inválido; Cancelar, `Esc` e o botão de fechar descartam. Visto no binário (Windows, captura só da janela, antes do ADR-0080): o diálogo de excluir (**aval do dono dado**, largura 760), a lista de importar com a linha já importada e a de `ProxyJump` desabilitadas, e a nota do arquivo com `Match`. A linha nova da lista, o lápis e o editor: implementados e cobertos por testes, **ainda não vistos no binário**. Aval visual do grupo, do editor e da lista de importar: **pendente**.

**Rodapé**, fixo, `padding: 12px 18px`, separador de 1px `#23272f` em cima. **Abrir arquivo no editor** à esquerda; **Descartar** e **Salvar** à direita, com a anatomia do botão do diálogo (§2.15: altura 30, `padding: 0 12`, raio 5, `gap: 8`, 12.5px). **Descartar** no estilo cancelar (borda `1px #262b34`, texto `#d7dce3`, hover `#262b34`); **Salvar** é o **primeiro botão primário do app** — fundo `#3f8f80`, texto `#f0f3f6`, hover por brilho (`chrome::brighten`, 1.18, o da aba). Indisponível (nada pendente, ou um valor recusado): texto `#5c646f` e sem fundo.

**Faixa** do estado do arquivo, fixa no topo do painel, de largura cheia entre as margens de 18, sem sombra (não flutua, como a barra de busca): o aviso do app (§2.14) embutido — fundo `#1a1e25`, borda `1px #2e343e`, raio 8, `padding: 11px 12px`, barra de severidade de 2px, título 12.5px/500 `#dfe4ea` e corpo 11px `#a8b0bb`, os botões à direita. **Arquivo alterado fora** com alterações pendentes: aviso `#e0b060`, título "O arquivo mudou fora daqui.", botões **Recarregar** (descarta as pendências) e **Manter minhas alterações** (o Salvar aplica as pendências sobre o arquivo novo, chave a chave; Salvar com a faixa à vista equivale a Manter). **Arquivo inválido**: erro `#ef8a8a`, o erro com linha e coluna no corpo e o botão **Abrir arquivo no editor**; a tela fica **somente leitura** — controles e textos das linhas em `#5c646f`, o trilho ligado da alternância escurecido — até um texto válido. A gravação da própria tela nunca levanta a faixa.

**Diálogo de pendências** — o da §2.15, largura 360 (cresce o que for preciso se os três botões não couberem), com **três** botões: **Cancelar** (foco inicial), **Descartar e fechar** (destrutivo: texto `#e08585`, sem fundo, hover `#2e2224`) e **Salvar e fechar** (primário, como o Salvar do rodapé). Abre ao fechar a janela, ou ao encerrar o app com a última janela de terminal, com alterações pendentes.

**Bordas.** As bordas de 1px descritas acima — a da linha, a do campo, o anel de foco, a do tema escolhido, a do chip em captura — são o desenho; o renderizador passou a pintar a borda de retângulo arredondado (o `quad.wgsl` não o fazia desde a F1), então elas aparecem. A borda da aba também foi de 2px para **1px** a pedido do dono do produto.

### 2.13 Tela de nova aba `[v2]`

Ocupa a área de terminal quando não há aba. Centralizada, `gap: 34`, `padding: 48`. Título "Abrir um novo terminal" 19px/500 `#dfe4ea` e subtítulo 13px `#6b737e`. Grade de três colunas de 232px, `gap: 10`: cards `padding: 14`, raio 8, fundo `#161a20`, borda `#252a33`; hover borda `#3b434f` e fundo `#1b2028`. Cada card: badge grande (mono 11px/500, raio 5, `padding: 6px 7px`), nome 13px `#dfe4ea`, comando mono 10.5px `#6b737e`.

### 2.14 Aviso do app `[v1]`

Definido em [ADR-0014](../adr/0014-superficie-de-aviso-e-dialogo.md), que não tem representação no canvas: os valores abaixo reaproveitam tokens de popover, sem cor nova.

Empilhado no canto superior direito da área de conteúdo, sob a barra de abas. Largura 320, `padding: 11px 12px`, `gap: 8` entre avisos, no máximo **três** visíveis — o quarto substitui o mais antigo.

Fundo `#1a1e25`, borda `1px #2e343e`, raio 8. Desde a F4 etapa 6, sombra em camadas (§1.7), como os outros quatro widgets ([ADR-0032](../adr/0032-interface-do-v1-fechada.md) §2); sem `pop` (ver §2.10).

**O corpo quebra em várias linhas.** Entre palavras; uma palavra mais larga que o card (caminho, URL) é partida por caractere; `
` do texto é respeitado. Sem limite de linhas e sem reticências: o card **cresce em altura** (`line_height` por linha de corpo) e os de baixo da pilha descem junto. Antes era uma linha truncada com reticências (ADR-0028 §4), que deixava a mensagem de erro longa ilegível; mudança pedida pelo dono do produto. O corpo do **diálogo** também quebra, depois de crescer até o teto (§2.15, [ADR-0078](../adr/0078-largura-e-quebra-de-texto-do-dialogo.md)). Registro na seção 4.4.

Da esquerda para a direita: barra de severidade de 2px em altura cheia — erro `#ef8a8a`, aviso `#e0b060`, informação `#5ed3bc` —, depois título 12.5px/500 `#dfe4ea` e corpo 11px `#a8b0bb` (token "Secundário" — o tom anterior, `#6b737e`, dava ~3.45:1 de contraste contra o fundo do card, abaixo do mínimo WCAG AA pra texto pequeno; `#a8b0bb` sobe pra ~7.46:1). Botão de fechar com o `✕` 10px `#727a86` desenhado em 17×17 e o alvo no quadrado de **24×24** em volta dele, de mesmo centro (`close_hover_size`, o do botão de fechar da aba); no hover e no pressionado o quadrado se revela com o fundo `hover_background` / `pressed_background` e o raio das abas — os mesmos do botão de fechar da aba.

Erro de config cita caminho, linha e chave em mono 10.5px `#a8b0bb`, para que a coordenada seja legível. O convite de integração de shell (RF-3.1) é o único com ação embutida: snippet copiável em mono 10.5px sobre `#12151a`, raio 3, mais um "não mostrar mais".

Erro e aviso persistem até dispensa; informação sai em 6 s. `Esc` dispensa o do topo.

A pilha fica a **10 px** da borda direita da área de conteúdo e **8 px** abaixo da barra de abas. Saída é o `pop` invertido, em `.13s`; quando um aviso sai, os de baixo sobem com a transição `.15s` da seção 1.10. **O temporizador da informação pausa no hover** — perder a mensagem enquanto se lê é o pior momento possível. Corpo longo quebra em quantas linhas precisar (ver acima).

Camada **aviso** do [ADR-0018](../adr/0018-composicao-de-frame.md): cobre o chrome, é coberto por menu, tooltip e diálogo.

**O que não vem para cá:** fato de uma aba só é escrito no grid dela — diretório inexistente (RF-3.10), código de saída (RF-1.3) —, marcado em `#5ed3bc` e nunca imitando prompt. A **posição** dentro do grid segue o momento do fato, e está decidida no [ADR-0017](../adr/0017-ciclo-de-vida-da-aba.md): primeira linha para o RF-3.10, que acontece na abertura da aba; **após a última linha de saída** para o RF-1.3, que acontece no fim — na primeira linha o código de saída já teria rolado para fora da vista.

### 2.15 Diálogo de confirmação `[v1]`

Overlay `rgba(6,7,9,.45)` sobre a janela. Modal largura 360 (era 380; subiu a 760 depois da captura ao vivo do diálogo de excluir perfil, que saía com o corpo cortado; o dono reduziu a 500 e depois a 360), `padding: 16`, raio 10, fundo `#1a1e25`, borda `1px #2e343e`. Desde a F4 etapa 6, sombra em camadas (§1.7), como os outros quatro widgets ([ADR-0032](../adr/0032-interface-do-v1-fechada.md) §2).

**Largura e quebra** ([ADR-0078](../adr/0078-largura-e-quebra-de-texto-do-dialogo.md)). A largura configurada, 360, é o **piso**. O diálogo cresce até caber o texto mais largo (título, corpo, linhas e nota) numa linha, até o **teto de 720** (o dobro do piso), e nunca passa da janela menos **20 de margem** de cada lado — numa janela estreita o piso também cede a essa margem. Texto que não cabe no teto **quebra em linhas**, entre palavras (uma palavra mais larga que a linha, como um caminho ou uma impressão digital, parte por caractere), e o modal cresce na vertical: **nunca reticências**. Título, corpo, cada linha e a nota quebram do mesmo jeito. As linhas de um mesmo parágrafo ficam a uma entrelinha uma da outra — o `line_height` do aviso (§2.14) —, e o `gap` só separa título, corpo e linhas entre si. Botões e a linha da alternância não quebram: crescem, até o limite da janela com a margem.

Título 13px/500 `#e6eaef`, corpo 12.5px `#d7dce3`, `gap: 14`. Dois botões à direita, `gap: 8`, altura 30, `padding: 0 12`, raio 5: **cancelar** com borda `1px #262b34` e texto `#d7dce3`; **confirmar destrutivo** em `#e08585` com hover de fundo `#2e2224`.

O foco inicial é o cancelar. `Enter` aciona o botão focado, `Esc` cancela.

**Anel de foco:** o botão focado leva borda `1px #5ed3bc` — o mesmo acento do campo de rename, que é o token que o projeto usa para dizer "as teclas vão para cá". Sem isso o RF-10.18 é inverificável: "o foco inicial é o cancelar" não é observável se o foco não tem aparência. **Hover do cancelar:** fundo `#262b34`, o mesmo dos botões de borda `#262b34` da barra.

**Hover e pressionado de todo botão do diálogo da janela principal** (a mesma regra da tela de configurações, §2.12, [ADR-0081](../adr/0081-disparo-no-release-para-botoes-e-itens.md) §5): com o cursor sobre o botão, o **cancelar** toma o fundo `#262b34`, o **descartar** o tom destrutivo (`#2e2224`) e o **confirmar** (destrutivo ou primário) um passo de brilho acima do próprio fundo (`hover_brightness`); armado pelo press, com o cursor ainda sobre ele, cada um vai **um passo de brilho acima do hover** (`pressed_fill`). Armado e com o cursor fora, nada. O cursor do mouse vira mão sobre o botão. Vale para todo diálogo (fechar aba, grupo ou janela, excluir sessão, sobrescrever, host desconhecido, segredo). Zero valor novo; aval visual do dono **pendente**.

O corpo é curto por construção nos três diálogos do v1, e **não rola**: texto longo quebra e o modal cresce, como descrito acima. Sem animação no overlay; só o modal tem `pop .14s`.

Camada **modal** do [ADR-0018](../adr/0018-composicao-de-frame.md), a mais alta: cobre tudo e suprime tooltip.

**Máscara da janela bloqueada** ([ADR-0110](../adr/0110-mascara-de-modal-nas-janelas-bloqueadas.md)). A janela que uma janela modal do app bloqueia leva o mesmo overlay, `[dialog] overlay`, sobre a janela inteira: as janelas de terminal enquanto a tela de configurações está aberta (só no Windows, onde o SO as desabilita) e a tela de configurações enquanto o editor de perfil está aberto. Por cima de tudo o que a janela pinta, inclusive de um diálogo dela, e abaixo da borda de 1px. **Entra e sai em fade** linear de `animation_collapse_ms` (150 ms) com `animations` ligado, e troca de uma vez com ele desligado. Aval visual do dono **pendente**.

Usado por RF-1.6 (aba com programa de tela cheia, conforme o [ADR-0017](../adr/0017-ciclo-de-vida-da-aba.md)), RF-2.23 (fechar grupo, com a contagem no corpo) e RF-10.23, o fechamento de janela com mais de uma aba ([ADR-0015](../adr/0015-multiplas-janelas.md)).

**Variante: host desconhecido** (RF-20.16, [ADR-0075](../adr/0075-superficies-de-ui-do-ssh.md) §3). Mesmo modal, mesmos botões e mesmo anel de foco, com o foco inicial no **cancelar** — um `Enter` distraído não confia num host. Título "Host desconhecido: `host`", corpo de uma linha, e entre o corpo e os botões **linhas de dado**: o tipo da chave, o rótulo "Impressão digital:" e a impressão digital `SHA256:…` (50 caracteres), em mono no tamanho do corpo, cor **"Secundário" `#a8b0bb`** (a do corpo do aviso, §2.14), uma por linha e **sem truncar**. O que o servidor apresentou é dado e não passa pelo catálogo de idiomas; só os rótulos passam. Quando o host já tem chave registrada de outro tipo, e quando o `known_hosts` tem linhas que não puderam ser lidas, entra uma linha a mais para cada, na **cor de aviso da §2.14** (`#e0b060`), que quebra como o corpo se não couber. Cada linha extra custa o `gap` e a altura do corpo, e o modal cresce na vertical; a largura é a do piso, 360, que cresce até 720 para a impressão digital real (50 caracteres) caber numa linha. Botões **Cancelar** e **Confiar e conectar**; este último é o confirmar da §2.15 como está, **no tom destrutivo** (`#e08585`, hover `#2e2224`): confiar numa chave que ninguém conferiu é a ação que o diálogo quer que o usuário pese. **Nenhum valor novo**: arranjo de elementos que já existem. Visto no binário (Windows, captura só da janela): título, corpo, tipo, rótulo e a impressão digital de 50 caracteres cada um em sua linha, sem truncar, e o anel de foco no Cancelar.

**Variante: excluir perfil** (RF-20.4, [ADR-0075](../adr/0075-superficies-de-ui-do-ssh.md) §6). Mesmo modal, botões **Cancelar** (foco inicial) e **Excluir** (o confirmar destrutivo, `#e08585`), com a caixa "Apagar também a senha e a passphrase salvas" (a alternância da §2.12, **marcada**) entre o corpo e os botões quando o perfil é SSH e nenhum outro compartilha o destino ou a chave. A largura é a de todo diálogo (piso 360, teto 720), e o corpo longo cresce o modal ou quebra, sem reticências. **Nenhum valor novo.** Aval visual: **dado pelo dono** (largura 760, captura ao vivo no Windows).

**Variante: segredo** (RF-20.12, [ADR-0075](../adr/0075-superficies-de-ui-do-ssh.md) §2). Mesmo modal, largura 360. Título "Senha para `usuário@host`" ou "Passphrase da chave"; corpo com o destino ou o caminho da chave (que, comprido, quebra por caractere em vez de ser cortado); abaixo, o **campo mascarado** — a anatomia do campo de texto da §2.12 (altura 30, raio 5, fundo `#0f1216`, borda `1px #333a45`, anel `#5ed3bc` com o foco), com `•` (U+2022, Iosevka Fixed) no lugar de cada caractere — e a linha da **alternância** da §2.12 (trilho 34×19, `gap` do botão do diálogo) com "Lembrar no cofre do sistema". Sem cofre, a alternância fica desligada, o rótulo em `#5c646f` e uma nota esmaecida da mesma cor entra abaixo. Segredo recusado: a linha de erro **no lugar do corpo**, na cor de erro da §2.14. Botões **Cancelar** e **Conectar**; Conectar é o **primário** do rodapé da §2.12 (`#3f8f80`, texto `#f0f3f6`), não o destrutivo. **O foco inicial é o campo**, não o cancelar: o diálogo não é destrutivo. O anel de foco do botão só aparece com o foco no botão. **Nenhum valor novo.** O campo e a caixa custam `gap` mais a própria altura cada um, e o modal cresce na vertical. Aval visual: **pendente**.

### 2.16 Menu de contexto `[v1]`

Mesmos tokens do menu de perfis (2.9), que é `[v2]` — o menu de contexto é `[v1]` e reaproveita a definição.

Popover ancorado no cursor, largura mínima 200, fundo `#1a1e25`, borda `#2e343e`, raio 8, `padding: 6`. Desde a F4 etapa 6, sombra em camadas (§1.7), como os outros quatro widgets; a animação `pop .13s` não entra ([ADR-0032](../adr/0032-interface-do-v1-fechada.md) §2, ver §2.10). Vira nos dois eixos para caber no monitor da janela.

Itens: `padding: 7px 8px`, raio 5, `gap: 10`, texto 12.5px `#d7dce3`, hover `#242a33`. Chip de tecla à direita, mono 9.5px `#5c646f`. Divisor `1px #2a2f38` com `margin: 5px 4px`. Item destrutivo `#e08585`, hover `#2e2224`. **Item indisponível fica esmaecido em `#5c646f`, nunca ausente.**

Navegável por setas, `Enter` aciona, `Esc` fecha; clique fora ou perda de foco também fecham.

**Hover e foco por teclado são o mesmo estado visual `#242a33`, e são mutuamente exclusivos:** mover o mouse move o realce, as setas movem o realce e limpam o hover. Um realce por vez — dois destaques simultâneos deixam ambíguo o que o `Enter` vai acionar.

Largura máxima **320**, a do aviso; rótulo mais longo trunca com reticências. O menu **não rola**: as listas do v1 têm meia dúzia de itens, e quando não cabe na vertical o flip resolve. Deslocamento de 6 px do cursor até o canto do popover, e a animação `pop` nasce do canto ancorado — quando o menu vira para cima, o `translateY` inverte de sinal.

Camada **popover** do [ADR-0018](../adr/0018-composicao-de-frame.md), compartilhada com o tooltip da seção 2.20.

**Itens do menu da aba**, na ordem: **Nova aba**, **Fixar aba** (ou **Desafixar aba**, no menu de uma fixada), **Renomear aba**, **Fechar aba**, **Mover para grupo**, **Mover para janela…** e, numa aba SSH, **Reconectar** por último ([PRD-021](../prd/prd-021-abas-fixadas.md) RF-21.12, [ADR-0087](../adr/0087-zona-de-abas-fixadas-na-barra.md) §6, [PRD-022](../prd/prd-022-abas-e-grupos-entre-janelas.md) RF-22.20, [ADR-0090](../adr/0090-transferencia-de-abas-entre-janelas.md) §6). **"Renomear aba"** abre o rename inline da aba **clicada** (o mesmo de `tab.rename`, que mira a ativa); numa **fixada** ele fica esmaecido, pois ela não tem rótulo onde editar ([ADR-0087](../adr/0087-zona-de-abas-fixadas-na-barra.md) §6). Numa **fixada**, "Mover para grupo" fica **esmaecido, nunca ausente** — ela não pertence a grupo —, e "Fechar aba" mantém o rótulo: o diálogo da §2.15 é quem diz que fechar desafixa. **"Mover para janela…" fica habilitado também na fixada**, que chega fixada ao destino. Se a aba clicada faz parte da seleção múltipla, o item move **a seleção inteira**; senão, só a clicada. O item abre o popover da §2.23. A ordem é a do binário; o ADR-0087 §6 listava "Mover para grupo" antes de "Fechar aba".

**Itens do menu do grupo**, na ordem: **Renomear**, **Mudar cor**, **Colapsar grupo** (ou **Expandir grupo**), **Nova aba no grupo**, **Fechar grupo (N abas)**, **Desagrupar** e, por último, **Mover para janela…** (RF-22.20). O item novo vai no **fim**, depois de "Desagrupar", por decisão do dono do produto: os seis de antes não mudam de lugar. Ele move o grupo inteiro e abre o popover da §2.23.

Três menus — aba (RF-1.1, RF-1.2, RF-2.20), grupo (RF-2.22) e terminal ([PRD-011](../prd/prd-011-polimento.md) RF-11.14, F6: copiar, colar, selecionar tudo, buscar, mais os itens de link quando o clique cai sobre um hyperlink). O menu do grupo e o editor de grupo (2.10) leem a **mesma** lista de ações, catalogada em [`docs/reference/acoes.md`](../reference/acoes.md). Um quarto, o menu de perfis (§2.9), é este mesmo menu **ancorado num botão**: nasce do `+` em vez do cursor, abre abaixo dele e vira nos dois eixos, com a coluna de badge como única diferença de anatomia.

**Menu do campo de texto** ([ADR-0115](../adr/0115-copiar-recortar-e-colar-nos-campos-de-texto.md) §7, [PRD-010](../prd/prd-010-interacao-e-superficie-de-app.md) RF-10.31). Clique direito em qualquer campo de texto — rename da aba (§2.10.1), nome no editor de grupo (§2.10), campos da tela de configurações e do editor de perfil (§2.12), barra de busca (§2.21), nome no popover de sessões (§2.22), campo mascarado do diálogo de segredo e do token do relay — abre este menu com a anatomia do menu do terminal e **um divisor**: **Recortar**, **Copiar**, **Colar**, divisor, **Selecionar tudo**. O divisor reaproveita o do menu de perfis (1px, margem 5 na vertical, cor do divisor do editor); nenhum valor novo. **Sem chip de tecla**, como o menu do terminal. Recortar e Copiar ficam esmaecidos sem seleção e sempre no campo mascarado; Colar e Selecionar tudo, sempre habilitados. Abre com o primeiro item habilitado realçado. Nas janelas de configurações e de perfil, o menu é pintado na própria janela; sobre o diálogo de segredo, por cima do diálogo.

### 2.17 Indicadores da aba `[v1]`

Sem representação no canvas — estava na seção 4.2. Os valores abaixo saem dos tokens da seção 1; as duas cores já existem no arquivo de exemplo (`activity_indicator`, `bell_indicator`) e vêm da semântica da seção 1.5.

Ponto circular **6×6, raio 50%** — o token do ponto de status do painel —, à esquerda do rótulo, com o `gap: 8` da aba. Quando a aba tem badge de perfil (§2.5 item 1), a ordem é **badge, ponto, rótulo**, com o mesmo `gap: 8` entre os três: o badge é o dado estável e fica na ponta; o ponto vai e vem e fica colado no rótulo que qualifica.

| Estado | Cor |
|---|---|
| Atividade (RF-1.20) | `#86c56a` |
| Campainha (RF-1.21) | `#ef8a8a` |

**Um ponto só.** Atividade e campainha juntas mostram o de campainha: dois pontos consomem 14 px de uma aba que no piso tem 49 px de rótulo, e campainha é o fato mais raro e mais urgente dos dois.

**Não pisca.** Indicador animado em trinta abas de fundo é um frame por intervalo de piscada, contra a regra do [ADR-0007](../adr/0007-modelo-de-threading.md) de que terminal ocioso não gera frame. Presença é o sinal.

O ponto consome largura do rótulo — 6 px mais o `gap: 8` —, e o truncamento é recalculado com isso: a aba **não** muda de largura por causa do indicador. Ambos somem ao visitar a aba (RF-1.22) e são desligáveis na config. Aba no estado `Exited` do [ADR-0017](../adr/0017-ciclo-de-vida-da-aba.md) não exibe nenhum dos dois — não há mais saída possível.

**Na aba fixada** (§2.5.1), que não tem rótulo ao lado do qual pôr o ponto, ele é desenhado **sobre a caixa**: canto superior direito, a `padding_right` (6px) das bordas de cima e da direita, sem consumir largura de nada. Mesmas cores, mesma regra de campainha, mesmo apagar ao visitar.

### 2.18 Overflow da trilha `[v1]`

Sem representação no canvas — estava na seção 4.2. O canvas resolve a trilha com `overflow-x: auto`, que é a rolagem do navegador, não um desenho.

**Nada cede: a trilha rola.** Ao faltar espaço, nenhum elemento da aba encolhe —
rótulo no teto de 160 px (180 antes do ADR-0084), `padding: 0 6px 0 10px`, `gap: 8`, botão de
fechar 17×17 e ponto de 6 px, todos fixos —, e a trilha inteira rola como um
componente só. Os 41 px de cromo da aba seguem sendo a conta que dá o teto de 140 px
do nome da pílula (§2.4); o que eles não dão mais é piso de encolhimento.

Esta seção especificava uma **ordem de cedência** — encolhe o rótulo da aba até os
90 px de `min_width`, depois o nome da pílula até os 60 px de `label_min_width`, e só
então rola. Foi implementada assim na F2 e na F3, e **descartada na F3** por custo:
encolher exige busca binária sobre o layout inteiro (até 24 recálculos por frame,
cada um remedindo o texto de toda aba com `cosmic-text`, sem cache), e o custo cresce
justamente no caso que a motiva — muitas abas, barra em overflow. A barra parecia
travada ao trocar de aba. As duas chaves saíram do arquivo de exemplo. Registro na
seção 4.4.

O botão de fechar **não desaparece por falta de espaço**. `show_close_button` é escolha do usuário (RF-4.11), não degradação automática: aba cujo conteúdo muda conforme a largura é a mesma armadilha que o RF-10.20 evita no menu.

**A rolagem é um recorte só**, na camada de chrome do [ADR-0018](../adr/0018-composicao-de-frame.md); as abas fora da vista desaparecem pelo clip, sem lógica de visibilidade no layout. O que rola é a trilha (§2.2) — a zona fixa da direita fica parada.

- Gesto: roda do mouse sobre a barra rola a trilha na horizontal, com ou sem `Shift`. Passo de 90 px por notch — era a largura de uma aba no piso, e sobreviveu como valor de passo ao fim do encolhimento. Não reaproveita `scroll_multiplier`, que conta linhas do grid.
- Sem inércia e sem easing, pela mesma razão do indicador que não pisca: rolagem contínua é um frame por quadro de animação; rolagem discreta é um frame por evento.
- **Sem barra de rolagem desenhada.** Não há token de scrollbar, e 6 px numa barra de 52 px sairiam do rótulo. Também não há botões de rolagem (ver abaixo): a affordance é o recorte da trilha na ponta.
- Trazer a aba ativa para a vista (RF-1.18) é **rolagem mínima**: alinha à borda esquerda da trilha se ela está à esquerda, à direita se está à direita. Nunca centraliza — centralizar move mais que o necessário e desorienta.

**Indicador de abas fora da vista (RF-1.19): removido, depois substituído pelos botões de rolagem acima** ([ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md) §1). Esta seção especificava dois
círculos de 18×18 com chevron, um por ponta, que rolavam a trilha em 90 px por clique;
antes deles houve uma cápsula de 34×18 com a contagem de abas ocultas. Saíram os
botões, a contagem, as chaves `[appearance.tabs.overflow] indicator_size` e `edge_inset`,
a cor `[tabs] overflow_indicator_background` dos temas e os dois nós de acessibilidade.
A trilha rola pela roda do mouse (acima) e ao trazer a aba ativa à vista. Registro na seção 4.4.

**Botões de rolagem (ADR-0118, que revê o ADR-0084 §1).** Só com a trilha **estourada**
(`content_width` maior que a largura da trilha; a decisão usa a largura inteira, nunca a que
sobra depois dos botões). Dois botões **retangulares e estreitos**, um em cada ponta da janela
da trilha, **parados** (fora do recorte e do scroll), **de cima a baixo da barra**
(`chrome::bar_height`), **sem raio e sem borda**. Chevron Lucide (`chevron-left`/`chevron-right`)
no tamanho dos demais ícones do chrome (`icon_em_size`, o do "+"), cor `chrome_icon`, centrado;
**largura** = tinta do chevron + 6 px de respiro de cada lado (`SCROLL_BUTTON_PADDING_X`),
arredondada para cima (`tab_bar::scroll_button_width`, ≈ 19 px — constante, sem chave no TOML).
Hover e pressionado: o fundo `hover_background`/`pressed_background` dos botões de janela sobre o
retângulo inteiro (ADR-0069); dispara no release sobre o mesmo botão. **Apagado** (chevron em
`menu_item_disabled_text`, sem hover nem clique) quando a trilha já está naquela ponta; o botão
apagado continua dono do pixel. Um clique rola `scroll_step` (90 px). O recorte da trilha é o que
sobra **entre** os botões, e o deslocamento varia de `−largura` (primeira aba logo depois do botão
da esquerda) a `conteúdo − trilha + largura`; sem estourar, os botões não existem e a barra é a de
antes. Sem tooltip e sem nó de acessibilidade (dívida do ADR-0118).

### 2.19 Arraste de aba `[v1]`

Sem representação no canvas — estava na seção 4.2. Cobre RF-1.15 e, desde a F3, o RF-1.16 (arraste entre grupos) e o RF-2.19 (arraste do grupo inteiro). Fora de fase, o [PRD-022](../prd/prd-022-abas-e-grupos-entre-janelas.md) soma o arraste da seleção e o arraste entre janelas (subseções abaixo).

- **Limiar de 4 px** de movimento com o botão apertado — o `gap` entre abas. Abaixo disso o gesto é clique, e ativa a aba (RF-1.13). Sem limiar, todo clique com micro-tremor vira arraste.
- **Aba fantasma:** a aba arrastada continua desenhada, seguindo o cursor no eixo X e presa ao Y da barra. **Fora de qualquer barra o fantasma fica preso à barra de origem**; sobre a barra de **outra janela do Porecatu** ele salta para lá (subseção "Arraste entre janelas", abaixo). Não existe janela flutuante. Desde a F4 etapa 6, o fantasma leva `filter: brightness(1.18)` (sempre ligado, não condicionado a hover) e a sombra em camadas que a separam da trilha (§1.7, §1.10).
- **O buraco é o marcador.** A posição de origem fica vazia, mostrando o fundo da barra `#1b1f26`, e as vizinhas deslizam com a transição `.15s` da seção 1.10. Não há caret de inserção separado: ele diria a mesma coisa que o buraco.
- **Auto-scroll:** cursor a menos de 30 px de uma ponta da trilha rola naquela direção, uma aba a cada `.15s`. **Só dentro da trilha:** com o cursor sobre a zona de fixadas (à esquerda do recorte) a trilha não rola.
- `Esc` cancela e a aba volta à origem, com o fantasma em qualquer janela. Perder o foco da janela de origem também cancela. **Soltar dentro de uma janela do Porecatu, fora da barra** (sobre o terminal, a barra de status), cancela; **soltar fora de toda janela destaca** (subseção "Arraste entre janelas").
- Cursor `Grabbing` durante o arraste. É o único elemento do gesto que vem do sistema, e não há alternativa desenhável — o ponteiro não é superfície nossa.

**Realce da fronteira do grupo (RF-1.16).** O wrapper que receberia a aba é tingido na
cor do grupo com alfa **`.14`** — o `badge_tint_strength` do arquivo de exemplo; a
prosa desta seção citava `.16`, que arredondava o valor, e o TOML é a fonte numérica —
e ganha borda `1px` na cor do grupo com alfa `.45`. Nada de cor nova: é a própria cor
do grupo, em duas intensidades que o arquivo já contém. O realce entra **por cima** da
cápsula de cor cheia (§2.3), que é o fundo de repouso do wrapper.

O **run implícito** também recebe realce, e é justamente o caso que não pode
faltar: sem ele, "arrastar para fora de todos os grupos" (RF-1.16, segunda frase)
não teria feedback nenhum. Como o run implícito não tem cápsula (§2.3), o
realce dele usa o `ungrouped_color` `#7b838f` nas mesmas duas intensidades.

Um wrapper realçado por vez. O destino é o que a regra de fronteira do
[ADR-0021](../adr/0021-selecao-multipla-e-gestos-da-barra.md) resolve: o `gap`
entre wrappers pertence ao grupo da esquerda, e soltar sobre a pílula entra no
início do grupo. Soltar sobre grupo **colapsado** realça a pílula, não um wrapper
— não há trilha para realçar. O contador que incrementava ao soltar saiu da pílula (§2.4); o que confirma a chegada é a aba aparecer ao expandir.

**Arraste de e para a zona de fixadas.** [ADR-0087](../adr/0087-zona-de-abas-fixadas-na-barra.md) §5, [PRD-021](../prd/prd-021-abas-fixadas.md) RF-21.7, RF-21.8, RF-21.10 e RF-21.11. A zona é um destino a mais, ao lado dos grupos, e nenhum valor novo entra: limiar, `Esc`, soltar fora, cursor, brilho e sombra do fantasma são os acima.

- **Alvo.** Com o **centro do fantasma à esquerda do recorte da trilha** (`track_shift`) — sobre a fileira, inclusive sobre o botão de menu do app —, o alvo é a **zona**, e a posição é a comparação do centro com o centro de cada caixa de fixada, como as abas de um grupo (§2.19; sobre o botão do app, a primeira posição; a própria caixa, quando a aba vem da zona, não conta). À direita do recorte vale o alvo de trilha de sempre. Uma fileira sem nenhuma caixa (botão do app oculto e nada fixado) tem, **só durante o arraste**, uma ranhura virtual com as medidas da caixa do botão (`drop_zone_edge`, [ADR-0089](../adr/0089-ranhura-de-soltura-com-o-botao-do-app-oculto.md)): o centro do fantasma sobre ela é a zona, e em repouso a trilha segue em `track_shift`.
- **O que o soltar faz.** Da trilha para a zona, **fixa** na posição; da zona para a zona, **reordena**; da zona para a trilha — dentro de um grupo ou fora de todos —, **desafixa** para ali; da trilha para a trilha, o de sempre. Um grupo não se fixa: o arraste do rótulo (§2.19.1) continua tendo como alvo só as fronteiras entre grupos.
- **O fantasma mantém a forma de origem.** Quem vem da trilha é o fantasma de 209px de sempre, mesmo sobre a zona; quem vem da zona é a **caixa quadrada** (§2.5.1, com o brilho `1.18` e a sombra do fantasma), mesmo sobre a trilha. Trocar a forma quando o centro cruza a fronteira o faria pular sob o cursor. É desenhado **fora do recorte da trilha**, por cima das zonas, para não sumir ao cruzar a borda.
- **Realce e vão.** Com a zona como alvo, ela recebe o **realce do *run* implícito** — `ungrouped_color` `#7b838f` com alfa `.14` e borda `1px` a `.45`, o mesmo do run implícito acima — sobre o retângulo das caixas, **vão incluído**, por baixo delas. O vão abre onde a aba vai cair: as caixas à direita **deslizam** 46px (caixa mais `trilha_gap`) com a transição `.15s` da §1.10, e a caixa de origem, quando a aba vem da zona, é o buraco. Arrastada da zona para a trilha, a caixa de origem continua sendo o buraco e a zona só se fecha ao soltar; a trilha mostra o vão e o realce de sempre.
- **Auto-scroll** (acima): só dentro da trilha. Levar uma aba da trilha à zona passa pela ponta esquerda e pode rolar a trilha alguns passos no caminho.
- **Aval visual do dono pendente.**

**Arraste da seleção.** [PRD-022](../prd/prd-022-abas-e-grupos-entre-janelas.md) RF-22.17 e RF-22.18, [ADR-0091](../adr/0091-arraste-entre-janelas.md) §6. Arrastar uma aba **selecionada** leva todas as selecionadas, dentro da janela e entre janelas; nenhum valor novo entra.

- **O fantasma é a aba que o usuário segurou.** As outras selecionadas viram **buraco** na barra de origem (o preview as retira e as vizinhas deslizam pela transição `.15s` da §1.10), e o **vão** do destino, local ou em outra janela, abre para o **bloco inteiro**, com o realce de sempre. O bloco chega contíguo e na ordem visual em que estava.
- **Fixadas não entram em seleção**, então nunca vão no bloco. Solto na zona de fixadas, o bloco todo é fixado, na ordem, na posição do vão.
- **O press numa aba selecionada não limpa a seleção**: arma o arraste. Soltar sem passar do limiar de 4 px limpa a seleção e ativa a aba, como o clique sempre fez; só o momento mudou, do press para o release. O press numa aba **não** selecionada limpa no press e arrasta só ela.
- Depois da soltura a seleção é limpa nas duas janelas, e a aba segurada fica ativa onde caiu.

**Arraste entre janelas.** [PRD-022](../prd/prd-022-abas-e-grupos-entre-janelas.md) RF-22.7 a RF-22.16, [ADR-0091](../adr/0091-arraste-entre-janelas.md) §2 a §5. Nenhuma anatomia nova e nenhum valor novo: fantasma, buraco, vão, realce, auto-scroll e cursor são os acima, agora desenhados também na janela de destino. O ponto do cursor é convertido em coordenada de tela e testado contra a **faixa da barra** das outras janelas de terminal, na ordem de foco mais recente; janelas minimizadas e a tela de configurações não são destino.

| Onde o cursor está | Barra de origem | Barra de destino |
|---|---|---|
| Sobre a barra de origem | fantasma, vão e realce, como acima | nada |
| Sobre a barra de **outra janela** | **buraco** onde a aba estava, sem fantasma e sem vão | **fantasma, vão e realce**, com as regras de destino da barra de origem (entre abas, dentro de um grupo, fora de todos, sobre a pílula, sobre um grupo colapsado, na zona de fixadas), mais o auto-scroll da trilha **dela** |
| Fora de toda barra | fantasma preso à barra, seguindo o X | nada |

- **O fantasma mantém a forma de origem** ao saltar de barra, como na zona de fixadas: aba de trilha continua aba, caixa de fixada continua caixa, rótulo de grupo continua o rótulo.
- **Soltar** na barra de outra janela passa a aba para lá: ela fica **ativa**, e a janela de destino vem para a frente e recebe o foco. **Soltar fora de toda janela do Porecatu** (desktop, barra de tarefas, outro programa) **destaca**: uma janela nova abre com o tamanho da origem (o último tamanho normal, se a origem está maximizada ou em tela cheia), de modo que o **ponto agarrado fique sob o cursor**, com a faixa da barra inteira dentro do monitor; uma aba ou seleção chega como aba solta, um grupo como grupo, uma fixada fixada. Soltar dentro de uma janela, **fora da barra**, cancela.
- **A janela que fica vazia** fecha sem diálogo.
- **Limitações do fantasma no destino.** A borda de seleção não aparece (a seleção é da origem) e a cor do crachá de grupo segue o grupo do preview no destino.
- **Wayland:** o arraste não atravessa janelas (o protocolo não informa posições); soltar fora da barra de origem cancela, e o caminho é o popover da §2.23.
- **Aval visual do dono pendente.**

### 2.19.1 Arraste do rótulo do grupo `[v1]`

Sem representação no canvas. Cobre RF-2.19: arrastar a pílula move o grupo
inteiro, com suas abas.

- **Mesmo limiar de 4 px** do arraste de aba, e mesmo cursor `Grabbing`.
- **O fantasma é a pílula sozinha**, não o wrapper com as N abas. Um wrapper de
  oito abas é mais largo que a janela e o fantasma cobriria a barra que o usuário
  precisa ver para escolher o destino. A pílula carrega a cor cheia do grupo (preenchimento
  sem borda, só no fantasma) e o nome (§2.4) — identidade suficiente para saber o que se está movendo.
- **O buraco é o marcador**, como no arraste de aba: o wrapper de origem colapsa
  para largura zero e os wrappers vizinhos deslizam, abrindo o vão onde o grupo
  vai cair. O destino é sempre uma **fronteira entre grupos**, nunca o interior de
  outro grupo — grupos não aninham ([ADR-0006](../adr/0006-modelo-de-abas-e-grupos.md)).
- **Nenhum wrapper é realçado.** Realce significa "a aba entra aqui", e um grupo
  nunca entra em outro; o vão que se abre é o feedback.
- Auto-scroll, `Esc` e soltar fora da trilha: idênticos ao arraste de aba.
- **Entre janelas** (§2.19, "Arraste entre janelas"): o rótulo salta para a barra de outra janela e cai só numa **fronteira entre grupos** dela, nunca na zona de fixadas nem dentro de outro grupo. O grupo chega inteiro, com nome, cor, colapso e abas, e **não se funde** com um grupo de mesmo nome do destino. Fora de toda janela, o grupo é destacado numa janela nova, como grupo.

### 2.20 Tooltip `[v1]`

Definido em [ADR-0019](../adr/0019-tooltip.md), que também não tem representação no canvas: os valores reaproveitam tokens de popover, sem cor nova.

Aparece **só quando o texto do alvo foi truncado**, após 600 ms de hover parado — e **sempre sobre uma aba fixada** (§2.5.1), cujo rótulo está truncado a zero: o tooltip dela traz o título da aba. Uma linha, largura máxima 320 — a do aviso —, texto além disso truncado com reticências.

Fundo `#1a1e25`, borda `1px #2e343e`, raio **6** (não o 8 de popover: num retângulo de uma linha o 8 pesa, e o 6 é a classe dos elementos de altura de aba da barra). Texto 11px `#d7dce3`, `padding: 7px 8px` — o espaçamento do item de menu. Desde a F4 etapa 6, sombra em camadas (§1.7) junto da borda de 1px, como os outros quatro widgets; a animação `pop .13s` não entra (§2.10).

Ancorado no **alvo**, não no cursor: abaixo dele, alinhado à borda esquerda, a 6 px. Vira nos dois eixos para caber no monitor da janela. Some ao sair do alvo, clicar, digitar, começar arraste, a janela perder foco ou o alvo deixar de existir.

Não recebe foco de teclado, **não participa do hit-testing** — o ponteiro atravessa — e não carrega ação. Diálogo aberto suprime tooltip.

### 2.21 Barra de busca `[v1]`

Sem representação no canvas — o único "campo de busca" desenhado lá é o da paleta de comandos, que é `[v2]` (§2.11). O sexto widget de chrome, decidido pelo [ADR-0041](../adr/0041-busca-no-scrollback.md), que também é o ADR que a §1/§2 exige desde o [ADR-0032](../adr/0032-interface-do-v1-fechada.md). **Nenhum valor novo:** tudo abaixo sai dos tokens da seção 1 e do editor de grupo (§2.10).

Fica **dentro do quadro arredondado do terminal** (§2.7), encostada no topo, ocupando a largura interna dele. Altura **46**: o campo de texto (item 1) mantém os `input_height` cheios do editor (30), com **8px** de respiro acima e abaixo dele até a borda da barra — sem isso o campo, única caixa com fundo/borda própria da barra além do trilho do toggle, esticava pela altura inteira e encostava nas bordas sem margem nenhuma, enquanto tinha `padding_left` de sobra à esquerda. Fundo `#1a1e25` e borda inferior `1px #2e343e`, os do aviso e do popover. Os cantos superiores acompanham o raio do quadro; os inferiores são retos. **Sem sombra**: ela é encostada e opaca, não flutua sobre o terminal como os cinco widgets da lista do ADR-0032 §2.

**Ela sobrepõe as primeiras linhas da grade, e não as empurra.** Empurrar mudaria o número de linhas da aba e mandaria `resize` ao PTY — um programa em execução veria a tela encolher ao abrir a busca. O que fica coberto é a saída mais antiga em vista, nunca a linha do prompt.

Da esquerda para a direita, com o `gap: 8` da aba:

1. **Campo de texto** — o **mesmo componente** do item 1 da §2.10 e da §2.10.1: fundo `#0f1216`, borda `1px #333a45` com foco `#5ed3bc`, raio 5, texto 13px `#e4e8ee`, `padding: 7px 9px`, foco automático. Cursor navegável e seleção pelo [ADR-0035](../adr/0035-selecao-de-texto-em-campo-de-nome.md). Ocupa a largura restante.
2. **Contador** — `3/17` em 11px `#6b737e`. Sem ocorrência, o mesmo lugar traz "nenhum resultado"; com padrão de expressão regular inválido, "padrão inválido" em `#ef8a8a`. Em tela alternativa, o contador vem acompanhado da razão do limite.
3. **Alternador de expressão regular** — o toggle da §1.5: trilho 34×19 raio 10, `padding: 2`, ligado `#3f8f80` e desligado `#2a3038`; botão 15×15 circular `#f0f3f6`, `translateX(15px)` quando ligado. É a primeira vez que esse token desenha no v1 — ele já estava na tabela, sem consumidor fora do painel `[v2]`.
4. **Três botões de ícone** — `‹`, `›` e `✕`, os `CHEVRON_LEFT`, `CHEVRON_RIGHT` e `X` de `porecatu_render::icon`, na em de ícone do chrome, tom de base `#e4e8ee`, com o `icon_button_padding_x` e o hover por brilho `1.18` dos demais botões da barra. **Não há lupa:** seria codepoint novo na face recortada, e o campo com foco automático já diz o que é.

**Realce das ocorrências**, na grade e não na barra:

| Estado | Fundo | Texto |
|---|---|---|
| Ocorrência | `#2e6b62` | `#eef2f4` |
| Ocorrência ativa | `#5ed3bc` | `#12151a` |

Os dois pares já existem: o primeiro é a seleção de texto do RF-5.14 (§1.5), o segundo é o acento com o mesmo tom escuro que o nome e o caret da pílula usam sobre cor cheia (§1.4, §2.4). Como a ocorrência usa a cor da seleção, **abrir a busca limpa a seleção de texto** — sem isso as duas seriam indistinguíveis.

Rolar até a ocorrência ativa **reserva a altura da barra**: a ocorrência nunca para numa linha coberta.

Camada **`Chrome`** do [ADR-0018](../adr/0018-composicao-de-frame.md) — acima da grade, abaixo de aviso, popover e modal, para que um menu de contexto aberto sobre ela desenhe por cima. Nenhuma camada nova.

**Sem animação.** A lista de consumidores do relógio do [ADR-0022](../adr/0022-animacao-de-interface.md) é fechada em dois, e abrir busca é gesto que se quer imediato.

`Esc` ou o `✕` fecham, limpam o realce e devolvem o teclado ao terminal. A captura de teclado é **parcial**: o campo consome o texto e as teclas que reivindica — `Enter`, `Shift+Enter`, `Esc` e as de edição do ADR-0035 —, e todo o resto continua chegando aos keybinds de aplicação. É o único modo de captura do app que não é modal, e a razão está no ADR-0041 §3.

### 2.22 Popover de sessões `[v1]`

Sem representação no canvas — a lista de sessões salvas não existia no mockup. O sétimo widget de chrome, decidido pelo [ADR-0055](../adr/0055-botao-e-popover-de-sessoes.md) (que também é o ADR que a §1/§2 exige desde o [ADR-0032](../adr/0032-interface-do-v1-fechada.md)), aberto pelo botão de sessões da zona fixa (§2.2). **Nenhum valor novo:** o popover de grupo de destino com um campo de texto do editor de grupo no topo, sobre os tokens do menu de contexto (§2.16).

**Onde abre.** Ancorado sob o botão, borda direita alinhada à borda direita do botão, **8px abaixo da borda inferior da barra** — a mesma regra do editor de grupo (§2.10). Flip nos dois eixos, como o menu de contexto; com `tab_bar_position = "bottom"`, abre acima da barra. Camada **popover** do [ADR-0018](../adr/0018-composicao-de-frame.md), compartilhada com o menu de contexto, o editor e o tooltip. Nunca coexiste com o menu de contexto nem com o editor de grupo — a mesma regra de exclusão do [ADR-0023](../adr/0023-editor-de-grupo.md), estendida a este widget.

**Superfície.** Fundo `#1a1e25`, borda `1px #2e343e`, raio 8, `padding: 6`, sombra em camadas (§1.7). Largura fixa **320** (`[appearance.session_picker] width`) — o teto do menu de contexto e do aviso, não um valor novo.

Da esquerda para a direita, de cima para baixo:

1. **Item "Salvar esta janela…"** — item de menu da §2.16 (`padding: 7px 8px`, raio 5, texto 12.5px `#d7dce3`, hover `#242a33`), ícone `PLUS` à esquerda no `gap: 10`, chip de tecla do atalho (`Ctrl+Shift+S`/`Cmd+Shift+S`) à direita, mono 9.5px `#5c646f` — lido do mapa resolvido, some se o usuário desvincular a ação.
   - **Em modo de edição**, o item vira o campo de texto do editor de grupo (§2.10 item 1): fundo `#0f1216`, borda `1px #333a45` com foco `#5ed3bc`, raio 5, 13px `#e4e8ee`, `padding: 7px 9px`, altura 30, foco automático, cursor e seleção do [ADR-0035](../adr/0035-selecao-de-texto-em-campo-de-nome.md). Placeholder "nome da sessão" em `#5c646f`. É o **mesmo componente** (`TextFieldState`) do editor de grupo, do rename de aba e do rename de pílula.
2. **Divisor** `1px #2a2f38`, `margin: 5px 4px` (§2.16) — fixo, não rola com a lista.
3. **Lista de sessões** — linhas com os valores do popover de grupo de destino (`row_height` 28, `row_padding_x` 8, ambos em `[appearance.session_picker]`), rótulo 12.5px `#d7dce3` truncado com reticências e tooltip com o nome inteiro (§2.20). À direita de cada linha, o botão de excluir: o `X` do botão de fechar da aba, 17×17 de desenho e **25×24** de alvo (§1.7), visível **só** na linha sob o cursor ou realçada pelo teclado. Hover da linha `#242a33`; hover do `X` no tom destrutivo `#e08585` do item destrutivo da §2.16, **mais** o fundo revelado do botão de fechar da aba (`hover_background` no hover e `pressed_background` enquanto o press armado segue sob o cursor, o quadrado de **24** de lado — `close_hover_size`, o mesmo da aba, com o respiro em volta do `X` — e o raio das abas). O `X` do botão de fechar dos avisos (§2.14) tem o mesmo fundo, no mesmo quadrado de 24.
   - **Linha de arquivo ilegível ou de schema mais novo** — rótulo esmaecido em `#5c646f`, a regra "item indisponível fica esmaecido, nunca ausente" da §2.16. Não restaura; o `X` continua disponível.
   - **Lista vazia** — uma linha só, "nenhuma sessão salva", 12.5px `#5c646f`, sem hover e sem alvo.
   - **Rolagem** — teto de `max_visible_rows` **6** (`[appearance.session_picker]`), o mesmo valor do popover de grupo de destino; acima disso a lista rola pelo realce de teclado e pela roda do mouse. Item de salvar e divisor não rolam.

**Teclado e ciclo de vida.** Abre pelo clique no botão (fecha se já aberto), por `session.open_list` (primeira linha realçada) e por `session.save_named` (campo em edição). `Up`/`Down` movem o realce entre o item de salvar e as linhas; `Enter` aciona o realçado; `Delete` exclui a linha realçada. Hover e realce de teclado são o mesmo estado visual e mutuamente exclusivos, como na §2.16. No campo, `Enter` confirma e `Esc` sai da edição voltando ao popover com o item de salvar realçado — não fecha tudo; um segundo `Esc` fecha. Captura de teclado **total** enquanto aberto, como o editor de grupo. Fecha em clique fora, `Esc`, perda de foco da janela, depois de restaurar (a janela nova ganha o foco) e depois de salvar com sucesso. Confirmações (sobrescrever, excluir) abrem o diálogo da §2.15 **por cima** do popover, que permanece atrás; cancelar volta a ele, com o estado de antes — a regra que o editor de grupo já usa para "Fechar grupo". **Sem animação**, como todo popover do v1.

### 2.23 Popover de janelas de destino `[v1]`

Sem representação no canvas. É o caminho sem mouse do [PRD-022](../prd/prd-022-abas-e-grupos-entre-janelas.md) (RF-22.20 a RF-22.24, [ADR-0090](../adr/0090-transferencia-de-abas-entre-janelas.md) §6), aberto pelo item **Mover para janela…** dos menus de aba e de grupo (§2.16) e do editor de grupo (§2.10), e pelas ações `tab.move_to_window` e `group.move_to_window`. **Nenhum widget novo e nenhum valor novo**: é o popover de grupo de destino de "Mover para grupo" (RF-2.20, [ADR-0023](../adr/0023-editor-de-grupo.md) §4) sobre a mesma geometria (`layout_target_list`/`paint_target_list`), com outro tipo de linha.

- **Superfície, linhas e rolagem** — as do popover de grupo de destino, de `[appearance.move_to_group]` e `[appearance.context_menu]`: largura `width` (200), `padding` do menu de contexto, linhas de `row_height` (28) e `row_padding_x` (8), teto de `max_visible_rows` (6) com rolagem pelo realce de teclado e pela roda. Fundo, borda, raio, sombra em camadas e hover são os da §2.16.
- **Linha de janela** — **sem swatch**. À esquerda, o **título da aba ativa** daquela janela, 12.5px `#d7dce3`, truncado com reticências pelo mesmo `TextMeasurer::truncate` das outras listas e sem invadir a contagem; à direita, a **contagem de abas** ("1 aba", "3 abas"; plural no catálogo de textos), no estilo do contador da pílula (`pill_count_text`, 10px). Cada linha é uma **outra** janela de terminal; a de origem não aparece, e a tela de configurações e o editor de perfil não são janelas de terminal.
- **Ordem** — a do uso mais recente, a mesma ordem de foco que o arraste usa para decidir qual janela está por cima. **Janelas minimizadas aparecem**; a escolhida é restaurada e vem para a frente.
- **Última linha, fixa: "Nova janela"** — só o rótulo, sem contagem. Com uma janela só aberta, é a única linha. O realce de abertura cai na primeira linha.
- **Onde abre** — ancorado onde o gesto nasceu, e nunca coexiste com o menu de contexto, o editor de grupo nem o popover de sessões (`close_all_popovers`): abaixo da aba ou do rótulo do grupo (o canto inferior esquerdo da aba ativa, por tecla; o ponto onde o editor pendia, quando vem do editor), com flip nos dois eixos como o menu de contexto.
- **Teclado** — `Up`/`Down` movem o realce, circulando; `Enter` escolhe; `Esc` fecha. Hover e realce são o mesmo estado, mutuamente exclusivos (§2.16). Fecha em clique fora ou perda de foco da janela.
- **O que escolher faz** — a janela escolhida recebe o que foi movido **no fim da trilha** (a aba como aba solta, o grupo como grupo; a fixada, no fim da zona de fixadas) e vem para a frente; "Nova janela" abre uma janela nova na posição em cascata de `window.new`, e não onde está o cursor.
- **Aval visual do dono pendente.**

### 2.24 Gerenciador de tarefas `[v1]`

Sem representação no canvas. Decidido pelo [PRD-024](../prd/prd-024-gerenciador-de-tarefas.md), [ADR-0095](../adr/0095-gerenciador-de-tarefas-modo-da-janela.md) (modo da janela, histórico, lista) e [ADR-0096](../adr/0096-anatomia-do-gerenciador-de-tarefas.md) (anatomia), fora da ordem de fases. É um **modo da janela**: ligado pelo botão de menu do app (§2.2 item 0) ou por `task_manager.toggle` (sem tecla default), ocupa o quadro do terminal no lugar dos painéis. Três gráficos empilhados à esquerda (CPU, memória e disco) e a lista de processos à direita. **Aval visual do dono pendente.**

**Quadro.** O mesmo retângulo do quadro do terminal (§2.7) — o gerenciador não muda tamanho, margem nem barra de status —, com o fundo de um painel pelo mesmo caminho de pintura (`[terminal] background` com `background_opacity`, imagem de fundo e acrílico quando ligados), mas **sem grade de células**. Camada da grade, a dos painéis; menus, diálogo e tooltip da lista ficam nas camadas de sempre, por cima. Recuo interno `padding` **18** de cada lado. O interior é dividido em **duas colunas de largura igual**, separadas por `column_gap` **18**, sem divisor desenhado: o espaço vazio separa, como o vão entre painéis (§2.7.1).

**Dimensões** (`[appearance.task_manager]`, todas classe A de recarga). Cada uma repete um número que já existe, ou é nova e pendente do aval do dono:

| Chave | Valor | Origem |
|---|---|---|
| `padding` | **18** | o `padding` do drawer de configurações (§1.7) |
| `column_gap` | **18** | o mesmo 18: as colunas respiram o que o quadro respira |
| `chart_gap` | **8** | o `row_gap` da tela de configurações (§1.7) |
| `row_height` | **28** | o `row_height` das listas de popover (§2.22, §2.23) |
| `row_padding_x` | **8** | o `row_padding_x` das mesmas listas |
| `tree_indent` | **16** | **novo**: um degrau de árvore, cerca de dois dígitos de 12.5px. Aval visual do dono pendente |
| `line_width` | **1.5** | **novo**: espessura da linha do gráfico, em px. Aval visual do dono pendente |
| `fill_opacity` | **0.15** | **novo**: o alfa da área sob a linha. Aval visual do dono pendente |

**Gráficos (coluna esquerda).** Três blocos de **altura igual**, de cima para baixo CPU, Memória e Disco, separados por `chart_gap`. Cada bloco:

- **Cabeçalho** de altura `row_height`: à esquerda o título, na fonte do sistema 12.5px, peso Medium, texto Padrão (`#d7dce3`); à direita o valor atual, em Iosevka 12.5px, texto Secundário (`#a8b0bb`). Os dois centrados na vertical pelo render.
- **Moldura**: o resto da altura do bloco. Retângulo com fundo transparente (o fundo do quadro aparece) e borda de 1px na cor `chart_border` (§1.11), **sem raio**: a borda de retângulo arredondado não é pintada (defeito aberto do `quad.wgsl`, CLAUDE.md), e uma moldura de raio 6 sairia sem borda. O raio volta à mesa quando o defeito for corrigido, com o aval do dono.
- **Topo da escala**: rótulo dentro da moldura, no canto superior esquerdo, com recuo `row_padding_x`, em Iosevka 10px, texto Mínimo (`#5c646f`) — "100%", "2 GB", "5 MB/s". A CPU é fixa em 0–100%; memória e disco usam o maior valor do período visível **vezes 1,2** (folga para a linha não cobrir o rótulo, [ADR-0099](../adr/0099-ajustes-de-escala-e-lista-do-gerenciador.md)), arredondado para cima ao próximo 1, 2 ou 5 × 10ⁿ.
- **Dentro da moldura**, tudo recortado pelo interior dela (o retângulo menos a borda de 1px), nesta ordem: (1) **grade horizontal**, três quads de 1px na cor `grid` a 25%, 50% e 75% da altura; (2) **grade vertical**, quads de 1px na cor `grid`, um a cada 10s contados a partir do instante da última amostra para a esquerda — a grade corre junto com a linha, e com `history_seconds = 60` são cinco linhas; (3) **área**, uma por trecho contínuo, da linha até a base, na cor da série com o alfa multiplicado por `fill_opacity`; (4) **linha**, uma por trecho contínuo, de espessura `line_width`, na cor da série, **opaca**. Um intervalo de mais de 1,5s entre amostras quebra a série em trechos, e um trecho de um ponto só não desenha linha. Valor acima do topo é preso ao topo.

**Lista (coluna direita).**

- **Cabeçalho** de altura `row_height`, não rola: rótulos das colunas (Nome, PID, CPU, Memória, Disco) no estilo de rótulo de seção (10px, maiúsculas, texto Mínimo), e abaixo um quad de 1px na cor `chart_border`, na largura da coluna.
- **Colunas**: PID, CPU, Memória e Disco ficam **à direita**, alinhadas à direita, cada uma com a largura do seu maior texto possível medido **uma vez** por tamanho de fonte, mais `row_padding_x` entre colunas. O Nome ocupa o resto, à esquerda, e encolhe até zero numa janela estreita: as colunas numéricas **nunca** são cortadas.
- **Linhas** de altura `row_height`, conteúdo recuado `row_padding_x` das bordas. **Linha de aba**: ponto de 6×6 na cor do grupo (nenhum no grupo implícito), título na fonte do sistema 12.5px Medium em texto Padrão e as somas nas colunas em Iosevka 12.5px, texto Secundário. **Linha de processo**: nome na fonte do sistema 12.5px Regular em texto Padrão, recuado `tree_indent` por nível a partir do início do Nome (a raiz, no nível 1, já recua um degrau em relação ao título da aba); números em Iosevka 12.5px, texto Secundário. **Linha de nota**: texto da nota na fonte do sistema 11px em texto Mínimo, no recuo do nível 1.
- **Seleção**: fundo `#282e37` (`[tabs] active_background`), raio 5 (o do item de menu). **Hover**: fundo `#242a33` (`[context_menu] item_hover_background`), mesmo raio. Com os dois, vence a seleção. São quads arredondados sem borda, então o defeito de borda não se aplica.
- **Fontes**: números em **Iosevka**, porque mudam a cada segundo e os dígitos de largura fixa mantêm a coluna parada; nomes e títulos na fonte do sistema, a do chrome (§1.1). Os tamanhos 12.5, 11 e 10 são os da tabela de tipografia (§1.1) e escalam com `[terminal.font] size`.
- **Rolagem**: a lista rola entre o cabeçalho e o rodapé, recortada, sem barra de rolagem desenhada, como as listas dos popovers. As linhas ficam a `row_padding_x` das duas réguas (a de baixo do cabeçalho e a de cima do rodapé), e só linhas inteiras cabem ([ADR-0099](../adr/0099-ajustes-de-escala-e-lista-do-gerenciador.md)); a seleção e o hover continuam recortados pelo corpo da lista.
- **Rodapé** ([ADR-0098](../adr/0098-monitoramento-em-segundo-plano-do-gerenciador.md) §5), fixo no fim da coluna, na largura dela, de altura `row_height`, não rola: em cima, um quad de 1px na cor `chart_border` (o espelho da regra do cabeçalho); alinhados à direita, com `row_padding_x` da borda, a **alternância** da §1.5 (trilho 34×19, nas cores da alternância da tela de configurações, sem transição) centrada na vertical e, `row_padding_x` à esquerda dela, o rótulo "Monitorar em segundo plano" na fonte do sistema 12.5px, texto Secundário (`#a8b0bb`). Numa coluna estreita o rótulo é cortado com reticências e a alternância nunca é cortada. O rótulo mais o trilho alternam no release; sem hover próprio. **Nenhum valor novo.** Aval visual do dono **pendente**.

**Menu da linha.** O menu de contexto da §2.16, com "Ir para a aba" e "Encerrar processo" (desabilitado, esmaecido, numa linha de aba, numa nota e na raiz do painel); encerrar abre o diálogo da §2.15 com o botão confirmatório destrutivo e o foco inicial no cancelar. Tooltip (§2.20) com o nome inteiro, só quando o nome foi cortado.

### 2.25 Acesso remoto `[v1]`

Sem representação no canvas. Decidido pelo [PRD-025](../prd/prd-025-acesso-remoto.md) e pelo [ADR-0108](../adr/0108-superficies-de-ui-do-acesso-remoto.md), fora da ordem de fases. **Tudo isto existe no binário** (implementado em 2026-11-17, verificado só por teste automatizado: ninguém viu a tela rodando), e o binário é normativo ([ADR-0028](../adr/0028-o-binario-como-referencia-visual.md)); a seção descreve o que ele faz, e onde ele difere do texto do ADR-0108 está dito abaixo. **Aval visual do dono pendente.** São quatro superfícies, e **nenhum widget novo**: grupo de configurações, QR, diálogo, botão de zona e popover já existem; os valores novos são só os do QR (§1.12 e a tabela abaixo).

**1. Grupo "Acesso remoto" na tela de configurações** (§2.12). Um grupo novo na guia lateral, **depois de "Perfis"**, com o painel em três seções, cada uma com o rótulo de seção da §2.12:

- **CONEXÃO.** Linhas de opção da §2.12: **Acesso remoto**, uma alternância (`[remote] enabled`, pendente, gravada pelo Salvar); **Endereço do relay**, um campo de texto (`[remote] relay_url`, pendente; inválido se não for `wss://`, salvo `ws://` em `localhost`, `127.0.0.1` e `[::1]`); **Token do relay**, um campo mascarado (`MaskedFieldState`, a anatomia do campo de senha do diálogo de segredo, §2.15), gravado no cofre do sistema pelo Salvar e nunca no `porecatu.toml`. Os pontos do campo do token são em Iosevka (`overlay::MASK_FONT`). **Dois acessórios**, cada um num quadrado de 25 (`Metrics::restore_size`) a `list_gap` (6) do campo, **antes** do ponto de pendente e do restaurar padrão (o layout reserva o espaço, `BlockSpec::Row::accessory`): (a) ao lado do **endereço do relay**, o **indicador de estado** — um **ponto de 8 px** sem texto, no tom do estado (Acento conectado, Aviso conectando, Erro numa falha, Terciário desligado), cuja frase (Desligado, Conectando, Conectado, ou uma falha: relay inacessível, token ausente, token recusado, relay cheio, excesso de conexões, erro de protocolo, cofre indisponível) aparece no tooltip e na árvore de acessibilidade; não é botão; (b) ao lado do **token**, a **lixeira** — ícone Lucide `trash-2` (`icon::TRASH`) com a anatomia do restaurar padrão (quadrado de raio 4; ícone `#727a86`, e no hover fundo `#39404b` com o ícone `#e4e8ee`) — que alterna o "apagar o token do cofre ao salvar"; com a exclusão pendente o fundo `#39404b` fica fixo e o ícone vai a Erro `#ef8a8a`, até o clique seguinte desfazer. Sem token guardado a lixeira não se desenha, mas o espaço continua reservado, para o campo do token alinhar com o do endereço. Tooltip da lixeira: "Apaga o token do cofre do sistema ao salvar." Teclado: `Delete` com a linha do token focada. O ponto de 8 px é a única medida nova, sem chave no TOML (`paint::STATUS_DOT_SIZE`).
- **PAREAR UM APARELHO.** Um botão **Mostrar QR code**, na anatomia do botão do diálogo (§2.15), **desabilitado** — esmaecido, nunca ausente (§2.16) — enquanto o estado não for Conectado, com a razão na descrição. Mostrado, o QR (item 2) ocupa o lugar do botão, com a contagem regressiva dos 5 minutos (**ao lado** do QR, na descrição da linha, e não abaixo dele como o ADR-0108 §1 dizia) e um botão **Cancelar**; expirado, volta o botão. Gerar o QR **não é edição pendente**: é um gesto imediato, como os da lista de perfis.
- **APARELHOS PAREADOS.** Uma lista com a anatomia da linha do popover de sessões (§2.22): o nome em 12.5px; abaixo, plataforma · pareado em · último acesso, em 11px Terciário, com as datas em `AAAA-MM-DD` no fuso local; à direita, o ponto 6×6 dos indicadores da aba (§2.17) em **Acento** quando o aparelho está conectado agora, e o ✕ de revogar, com a anatomia do excluir do popover. Revogar pede confirmação (diálogo da §2.15, destrutivo). Lista vazia: uma linha de texto 11px Terciário. **Sem host** (acesso desligado ou parado), a lista não aparece — uma linha de texto explica — e **Revogar** e **Recriar identidade** ficam esmaecidos, com a razão. Abaixo da lista, o botão **Recriar identidade**, no tom destrutivo do diálogo, com confirmação que diz que todos os aparelhos terão de parear de novo. Revogar e recriar são **imediatos**, não pendentes: mexem em `remote_devices.json` e no cofre, não no `porecatu.toml`.

**2. O QR.** Matriz gerada pelo crate `qrcode`, nível de correção **M**, desenhada em `Quad`s: **um `Quad` por série horizontal de módulos escuros** contíguos (não um por módulo), sobre um `Quad` claro que inclui a **zona de silêncio de 4 módulos**. O lado do módulo é um **número inteiro de pixels físicos**, o maior que caiba no lado alvo, para não haver costura entre `Quad`s (a regra de arredondar ao pixel físico do projeto). **Sempre escuro sobre claro** nos dois temas, com as cores `qr_dark` e `qr_light` da §1.12. Na árvore de acessibilidade o QR **não é imagem**: o nó é um botão "Copiar link de pareamento", que **só descreve** a ação — a cópia da URI para a área de transferência acontece por clique ou `Enter` no QR —, para quem não pode apontar a câmera.

**Dimensão** (`[appearance.remote]`, classe A de recarga):

| Chave | Valor | Origem |
|---|---|---|
| `qr_size` | **208** | **novo**: lado alvo do QR em px lógicos, zona de silêncio incluída. Aval visual do dono pendente |

**3. Diálogo de pareamento.** O diálogo de confirmação da §2.15 (largura 360, com o piso e a quebra de texto do [ADR-0078](../adr/0078-largura-e-quebra-de-texto-do-dialogo.md)), **modal na janela de configurações**. Título "Parear este aparelho?". Corpo: o nome do aparelho e a plataforma; abaixo, a **impressão digital em Iosevka** (como o campo de senha e os badges), em quatro grupos de quatro; abaixo, em 11px Terciário, "Confira se o celular mostra o mesmo código.". Botões **Recusar** (o padrão, com o foco inicial) e **Parear**. Fecha sozinho em **120 s**; para o usuário do desktop, recusar e o prazo vencido são o mesmo fim: nada foi pareado. **Nenhum valor novo**, mas o diálogo ganhou dois tons de linha e um do botão (`dialog.rs`): a impressão digital é uma linha **Mono** (Iosevka, Secundário `#a8b0bb`, nunca truncada), a dica "Confira…" é uma linha **Hint** (11px Terciário `#828a96`), e **Parear** é o botão de confirmar **primário** (`primary_confirm`: o verde do rodapé da tela de configurações, §2.12), não o destrutivo de sempre. Nenhum outro diálogo o usa.

**4. Botão de aparelhos conectados.** Na zona fixa à direita da barra (§2.2 item 2), **à esquerda do botão de sessões**, separado dele pelo `trilha_gap` (6px) da zona. A ordem fica: trilha · **aparelhos** · sessões · configurações · botões de janela.

- **Quando existe.** Só enquanto houver **ao menos um aparelho conectado**, em **toda janela** do processo. Aparecer e sumir recalculam a trilha pela função de layout da barra (nada de PTY ou grade muda). Com o recurso desligado ou sem conexão, a barra é exatamente a de antes.
- **Anatomia.** A dos botões da zona (§2.2 item 2, [ADR-0082](../adr/0082-botoes-da-barra-com-o-tamanho-do-botao-de-menu.md); hover e pressionado do botão de configurações), com o ícone Lucide **`smartphone`** (`porecatu_render::icon`) em **Acento** `#5ed3bc`, e não no tom neutro dos outros: é o único botão da zona que sinaliza estado, e precisa ser visto. Com **dois ou mais** aparelhos, a contagem aparece num **badge** com a anatomia do badge de perfil da aba (§2.5): texto em Acento, fundo Acento no `badge_tint_strength`, o canto inferior direito dele a `2px` (o `padding` vertical do badge) do canto do botão. Um aparelho só não leva badge.
- **Sem chave para escondê-lo.** Não existe `show_*` para este botão, de propósito: o indicador de que há alguém conectado não pode sumir por configuração.
- **Tooltip** (§2.20): "N aparelho(s) conectado(s): nome, nome".
- **Clique.** Abre um popover com a anatomia do popover de sessões (§2.22), **sem campo de texto**: uma linha por aparelho conectado (o nome; abaixo, plataforma · conectado há X), com **Desconectar** à direita; abaixo da lista, **Desconectar todos** e **Abrir configurações de acesso remoto**. Desconectar não revoga. Medidas, todas de tokens que já existem: largura `[appearance.session_picker] width` (320), `padding` 6, borda direita alinhada à do botão de aparelhos e 8px abaixo da barra (a regra da §2.22); a linha de um aparelho tem a altura de um item de menu (28) mais o vão de 2 e a segunda linha de 11px (**41**), o nome em 12.5px `#d7dce3` truncado com reticências antes do alvo, a segunda linha — "plataforma · conectado há X", com X em minutos até a primeira hora e em horas depois — em 11px Terciário `#828a96`, que se atualiza na virada de cada minuto com o popover aberto; o alvo **Desconectar** é uma pílula da altura de um item (28), encostada na borda direita da linha, texto 12.5px com o `item_padding_x` dos dois lados, no hover ou realce de teclado com o fundo `#242a33` de item de menu (raio 5). Depois da lista, o divisor de 1px `#2a2f38` com `margin: 5px 4px` e os dois itens de 28, texto 12.5px com o `item_padding_x` à esquerda, sem ícone nem chip. O corpo da linha não é alvo. `Up`/`Down` movem o realce entre os alvos (os "Desconectar", depois os dois itens), `Enter` aciona, `Esc` ou clique fora fecha, com a captura de teclado total dos outros popovers; fecha sozinho quando o último aparelho desconecta. Desconectar e Desconectar todos não fecham o popover: a lista acompanha o host.
- **Acessibilidade.** Nó de botão com o mesmo texto do tooltip, presente e ausente junto com o botão.
- **A aba que cada aparelho vê** é marcada na própria aba com o mesmo ícone, sem que a aba ativa mude (§2.5 item 4 e §2.5.1; [ADR-0112](../adr/0112-indicador-de-aba-vista-pelo-celular.md); aval visual pendente).

**5. Aviso a cada conexão.** O aviso do app (§2.14), severidade **informação**, título "Aparelho conectado" e o nome do aparelho no corpo, expirando sozinho como os outros de informação, na janela focada. Desconectar não gera aviso.

Toda frase acima nasce no catálogo de textos ([ADR-0056](../adr/0056-catalogo-de-textos-da-interface.md)). **Aval visual do dono pendente** em todo o item. Três medidas do item 4 são **escolhas da implementação, sem aval e não decididas pelo ADR-0108**: a posição do badge (o canto inferior direito a `2px` do canto do botão), a altura da linha do popover (**41**) e a pílula **Desconectar**; o popover também não cria nós próprios na árvore de acessibilidade, não rola e não tem teto de linhas.

---

## 3. Tabela de fases

Todo elemento do design, classificado. **Nada aqui fica sem etiqueta.**

| Elemento | Fase | Governado por |
|---|---|---|
| Barra de abas (trilha, rolagem, overflow) | `[v1]` | [PRD-001](../prd/prd-001-abas.md) |
| Aba: estados, borda, rótulo, truncamento | `[v1]` | PRD-001, [PRD-004](../prd/prd-004-aparencia-do-chrome.md) |
| Botão de fechar da aba | `[v1]` | PRD-001 RF-1.2, PRD-004 RF-4.11 |
| Campo de rename inline | `[v1]` | PRD-001 RF-1.8 |
| Botão de nova aba | `[v1]` | PRD-001 RF-1.1, PRD-004 RF-4.11 |
| Cápsula de grupo (cor cheia, vidro, sombra) | `[v1]` | [PRD-002](../prd/prd-002-grupos-de-abas.md), PRD-004 RF-4.19 |
| Rótulo do grupo: nome e, colapsado, um ponto por aba | `[v1]` | PRD-002 RF-2.9 a RF-2.13, RF-2.17 |
| Indicador de grupo: rótulo e cápsula | `[v1]` | PRD-004 RF-4.14 — forma única, sem chave de estilo ([ADR-0032](../adr/0032-interface-do-v1-fechada.md)) |
| Grupo colapsado (só o rótulo, com os pontos) | `[v1]` | PRD-002 RF-2.13 |
| Abas sem grupo (wrapper sem pílula) | `[v1]` | [ADR-0006](../adr/0006-modelo-de-abas-e-grupos.md) |
| Editor de grupo: nome, swatches, ações | `[v1]` | PRD-002 RF-2.9 a RF-2.11, RF-2.22 |
| Área de terminal (quadro arredondado), prompt, cursor | `[v1]` | [PRD-005](../prd/prd-005-aparencia-do-terminal.md) |
| Paleta de cores de grupo | `[v1]` | PRD-004 RF-4.18 |
| Tema (fontes, superfícies, cores) | `[v1]` | PRD-004, PRD-005 |
| Aviso do app (empilhado, com severidade) | `[v1]` | [ADR-0014](../adr/0014-superficie-de-aviso-e-dialogo.md) — sem representação no canvas |
| Nota na aba (escrita no grid) | `[v1]` | ADR-0014, [ADR-0017](../adr/0017-ciclo-de-vida-da-aba.md); PRD-003 RF-3.10, PRD-001 RF-1.3 |
| Diálogo de confirmação | `[v1]` | ADR-0014; PRD-001 RF-1.6, PRD-002 RF-2.23 |
| Menu de contexto de aba e de grupo | `[v1]` | ADR-0014; PRD-001 RF-1.1, PRD-002 RF-2.22 |
| Indicadores de atividade e campainha na aba | `[v1]` | PRD-001 RF-1.20 a RF-1.22, PRD-004 RF-4.8 — sem representação no canvas |
| Overflow da trilha e indicador de abas fora da vista | `[v1]` | PRD-001 RF-1.18, RF-1.19 — sem representação no canvas |
| Arraste de aba: fantasma, buraco, auto-scroll | `[v1]` | PRD-001 RF-1.15 — sem representação no canvas |
| Tooltip de texto truncado | `[v1]` | [ADR-0019](../adr/0019-tooltip.md); PRD-001 RF-1.10, PRD-002 RF-2.12 — sem representação no canvas |
| Aba selecionada (seleção múltipla) | `[v1]` | PRD-002 RF-2.2, PRD-004 RF-4.7; [ADR-0021](../adr/0021-selecao-multipla-e-gestos-da-barra.md) — sem representação no canvas |
| Campo de nome inline na pílula | `[v1]` | PRD-002 RF-2.4, RF-2.9; [ADR-0023](../adr/0023-editor-de-grupo.md) — sem representação no canvas |
| Atividade no ponto da aba do grupo colapsado | `[v1]` | PRD-002 RF-2.16; [ADR-0085](../adr/0085-ponto-por-aba-no-grupo-colapsado-e-margem-do-x.md) — sem representação no canvas |
| Realce da fronteira do grupo no arraste | `[v1]` | PRD-001 RF-1.16, PRD-002 RF-2.18 — sem representação no canvas |
| Arraste do rótulo do grupo | `[v1]` | PRD-002 RF-2.19 — sem representação no canvas |
| Popover de grupo de destino | `[v1]` | PRD-002 RF-2.20; ADR-0023 — sem representação no canvas |
| Popover de janelas de destino | `[v1]` | [PRD-022](../prd/prd-022-abas-e-grupos-entre-janelas.md) RF-22.21, RF-22.22; [ADR-0090](../adr/0090-transferencia-de-abas-entre-janelas.md) §6 — sem representação no canvas |
| Arraste de aba, grupo e seleção entre janelas; destacar | `[v1]` | PRD-022 RF-22.7 a RF-22.19; [ADR-0091](../adr/0091-arraste-entre-janelas.md) — sem representação no canvas |
| Reordenação animada ao formar grupo | `[v1]` | PRD-002 RF-2.5; [ADR-0022](../adr/0022-animacao-de-interface.md) — sem representação no canvas |
| Controles de janela e resize sem decoração nativa | `[v1]` | [ADR-0027](../adr/0027-controles-de-janela-e-resize-proprios.md) — sem PRD, sem representação no canvas |
| Botão de configurações da zona fixa (abre o arquivo de config desde a F6) | `[v1]` | PRD-004 — ver §2.2; [PRD-011](../prd/prd-011-polimento.md) RF-11.27 |
| Aba restaurada sem shell iniciado (rótulo esmaecido; existe a partir da F5) | `[v1]` | PRD-003 RF-3.9; [ADR-0037](../adr/0037-aba-nao-iniciada.md) — sem representação no canvas |
| Barra de busca (campo, contador, alternador de regex, navegação) | `[v1]` | [PRD-011](../prd/prd-011-polimento.md) RF-11.1 a RF-11.9; [ADR-0041](../adr/0041-busca-no-scrollback.md) — sem representação no canvas |
| Realce de ocorrência da busca na grade | `[v1]` | PRD-011 RF-11.7; ADR-0041 — sem representação no canvas |
| Affordance de hyperlink (sublinhado sob modificador) | `[v1]` | PRD-011 RF-11.11; [ADR-0042](../adr/0042-hyperlinks-osc-8.md) — sem representação no canvas |
| Menu de contexto do terminal | `[v1]` | PRD-011 RF-11.14; ADR-0014 — mesma anatomia da §2.16 |
| Menu do campo de texto (Recortar, Copiar, Colar, divisor, Selecionar tudo) | `[v1]` | [PRD-010](../prd/prd-010-interacao-e-superficie-de-app.md) RF-10.31; [ADR-0115](../adr/0115-copiar-recortar-e-colar-nos-campos-de-texto.md) — mesma anatomia da §2.16; fora da ordem de fases; sem representação no canvas. **Aval visual do dono pendente** |
| Botão de sessões salvas da zona fixa | `[v1]` | [PRD-014](../prd/prd-014-sessoes-nomeadas.md); [ADR-0055](../adr/0055-botao-e-popover-de-sessoes.md) — fora da ordem de fases; sem representação no canvas |
| Popover de sessões (salvar, lista rolável, excluir) | `[v1]` | PRD-014; ADR-0055 — fora da ordem de fases; sem representação no canvas |
| Zona de abas fixadas: caixas de aba solta sem rótulo à direita do botão de menu, com ícone, ponto sobreposto e tooltip sempre (§2.2 item 0.5, §2.5.1) | `[v1]` | [PRD-021](../prd/prd-021-abas-fixadas.md), [ADR-0087](../adr/0087-zona-de-abas-fixadas-na-barra.md) — fora da ordem de fases; sem representação no canvas. **Aval visual do dono pendente** |
| Ícone da janela e do executável | fora de fase | estava listado em F6 no roadmap; entregue antes, ver o roadmap |
| Painéis divididos (§2.7.1): quadro por painel, divisor que é só o vão, cursor vazado no painel sem foco | `[v1]` | [PRD-006](../prd/prd-006-paineis-divididos.md), [ADR-0053](../adr/0053-paineis-divididos.md) — fora da ordem de fases |
| Imagem de fundo do terminal, dentro do quadro de cada painel (§2.7), recortada pelo raio dele — descrita na §2.7 | `[v1]` | [PRD-017](../prd/prd-017-imagem-de-fundo-do-terminal.md), [ADR-0061](../adr/0061-imagem-de-fundo-do-terminal.md) — fora da ordem de fases; sem representação no canvas |
| Imagem de fundo da janela, atrás de barra de abas, barra de status, margem e vão, e através do quadro translúcido — descrita nas §2.2, §2.7 e §2.8 | `[v1]` | [PRD-018](../prd/prd-018-imagem-de-fundo-da-janela.md), [ADR-0062](../adr/0062-imagem-de-fundo-da-janela.md) — fora da ordem de fases; sem representação no canvas |
| Efeito acrílico: a imagem da janela desfocada através do quadro do terminal, só com a janela opaca (§2.7) | `[v1]` | [PRD-019](../prd/prd-019-efeito-acrilico-no-fundo-do-terminal.md), [ADR-0068](../adr/0068-efeito-acrilico-no-fundo-do-terminal.md) — fora da ordem de fases; sem representação no canvas |
| Contagem de painéis na barra de status (§2.8), só com dois ou mais | `[v1]` | PRD-006 RF-6.20, ADR-0053 — fora da ordem de fases; cumpre a promessa do [ADR-0048](../adr/0048-barra-de-status.md) §5 |
| Gerenciador de tarefas: quadro de duas colunas, três gráficos de moldura sem raio, lista de processos em árvore (§2.24), e o botão de menu do app ligado, com borda preta de 1px (§2.2 item 0) | `[v1]` | [PRD-024](../prd/prd-024-gerenciador-de-tarefas.md), [ADR-0095](../adr/0095-gerenciador-de-tarefas-modo-da-janela.md), [ADR-0096](../adr/0096-anatomia-do-gerenciador-de-tarefas.md) — fora da ordem de fases; sem representação no canvas. **Aval visual do dono pendente** |
| **Cabeçalho e botões do painel** | `[v2]` | recusado pelo [ADR-0053](../adr/0053-paineis-divididos.md) — desenho do canvas sem requisito, ver §4.3 |
| Acesso remoto: grupo "Acesso remoto" na tela de configurações, QR em `Quad`s, diálogo de pareamento, botão de aparelhos conectados na zona fixa e aviso a cada conexão (§2.25) | `[v1]` | [PRD-025](../prd/prd-025-acesso-remoto.md), [ADR-0108](../adr/0108-superficies-de-ui-do-acesso-remoto.md) — fora da ordem de fases; sem representação no canvas. **Aval visual do dono pendente** |
| Indicador de aba vista pelo celular: ícone `smartphone` ao lado do "x" e ponto no canto inferior direito da fixada (§2.5 item 4, §2.5.1) | `[v1]` | PRD-025 RF-25.30, [ADR-0112](../adr/0112-indicador-de-aba-vista-pelo-celular.md) — fora da ordem de fases; implementado em 2026-11-20, verificado só por teste automatizado. **Aval visual do dono pendente** |
| **Perfis de aba e menu de perfis** | `[v1]` | [PRD-007](../prd/prd-007-perfis-de-aba.md), [ADR-0070](../adr/0070-perfis-de-aba.md) — fora da ordem de fases; o menu é o menu de contexto (§2.16) aberto pelo clique direito no `+` ou por `profile.open_menu`, sem o cabeçalho "Perfis" nem a cor de perfil da §2.9. **Aval visual do dono pendente** |
| **Badge de perfil na aba** | `[v1]` | PRD-007 RF-7.13 e RF-7.14, PRD-004 RF-4.23, ADR-0070 §7 — fora da ordem de fases; só em painel de perfil não padrão (§2.5 item 1). **Aval visual do dono pendente** |
| Diálogo de segredo SSH: campo mascarado e caixa "Lembrar no cofre do sistema" (variante da §2.15) | `[v1]` | [PRD-020](../prd/prd-020-conexoes-ssh.md) RF-20.12, [ADR-0075](../adr/0075-superficies-de-ui-do-ssh.md) §1–§2 — fora da ordem de fases, implementado; sem representação no canvas. **Aval visual do dono pendente** |
| Diálogo de host desconhecido: tipo e impressão digital da chave em linhas de dado mono (variante da §2.15) | `[v1]` | PRD-020 RF-20.16, ADR-0075 §3 — idem. **Aval visual do dono pendente** |
| Grupo "Perfis" da tela de configurações: lista de perfis (badge, nome, ponto, lápis e ✕), botões e importação do `~/.ssh/config` abaixo da lista (§2.12) | `[v1]` | PRD-020 RF-20.3 a RF-20.7, ADR-0075 §6–§7, ADR-0080 §7 — fora da ordem de fases, implementado. **Aval visual do dono pendente** (o diálogo de excluir perfil, variante da §2.15, foi aprovado na largura 760, depois reduzida a 500 pelo dono) |
| **Editor de perfil** em janela própria, filha e modal da tela de configurações: formulário em coluna com o rótulo acima, rodapé Cancelar/OK (§2.12) | `[v1]` | [ADR-0080](../adr/0080-editor-de-perfil-em-janela-propria.md), emenda ao RF-20.3 — fora da ordem de fases, implementado. **Aval visual do dono pendente** |
| **Tela de nova aba** | `[v2]` | recusada pelo PRD-007 RF-7.20 — só existiria numa janela sem abas, e fechar a última aba fecha a janela |
| **Paleta de comandos e botão de busca** | `[v2]` | [PRD-008](../prd/prd-008-paleta-de-comandos.md) *(rascunho)* |
| **Barra de status** | `[v1]` | [PRD-009](../prd/prd-009-barra-de-status.md), [ADR-0048](../adr/0048-barra-de-status.md) — fora da ordem de fases |
| Indicador de commits atrás do remoto (§2.8), com sublinhado sob o cursor | `[v1]` | [PRD-013](../prd/prd-013-sincronizacao-com-o-remoto-do-git.md), [ADR-0052](../adr/0052-sincronizacao-com-o-remoto-do-git.md) — fora da ordem de fases; o primeiro alvo clicável da barra |
| **Painel de configurações GUI** — janela própria com guia lateral, não o drawer do canvas | `[v1]` | [PRD-016](../prd/prd-016-tela-de-configuracoes.md), [ADR-0059](../adr/0059-janela-de-configuracoes.md), [ADR-0060](../adr/0060-anatomia-da-tela-de-configuracoes.md) — fora de fase, implementada; a §2.12 descreve a janela como o binário a desenha |
| **Faixa de identidade da barra de título** (logo, nome do app, título da aba ativa) | `[v2]` | ADR-0009 (parcial; controles de janela e resize já são `[v1]`, ver [ADR-0027](../adr/0027-controles-de-janela-e-resize-proprios.md) e §2.2.1) — sem PRD |

---

## 4. Rastreabilidade

### 4.1 Requisitos do v1 que o design cobre

| Requisito | Onde aparece |
|---|---|
| PRD-001 RF-1.7, RF-1.10 (título, truncamento) | rótulo da aba, 180px de teto **e** de piso (largura de aba fixa) |
| PRD-001 RF-1.8 (rename inline) | campo com borda de acento sobre a aba |
| PRD-001 RF-1.14 (aba ativa inequívoca) | fundo, borda **e** cor de texto mudam juntos — não só matiz |
| PRD-002 RF-2.9 (nome do grupo) | pílula + input do editor |
| PRD-002 RF-2.10, RF-2.11 (cor e indicador) | swatches do editor, cápsula de cor cheia, pílula na cor do grupo |
| PRD-002 RF-2.13 (colapso) | pontos de aba no lugar do caret, abas ocultas, cápsula abraçando o rótulo |
| PRD-002 RF-2.22, RF-2.23 (ações e confirmação) | editor: colapsar, desagrupar, "Fechar grupo (N abas)" |
| PRD-004 RF-4.18 (paleta) | dez swatches |
| PRD-004 RF-4.19 (tingimento) | cápsula na cor cheia a `.85` (`tint_strength` default `1.0`) |
| PRD-005 (cores do terminal) | seis cores semânticas de saída |
| ADR-0006 (grupo implícito) | wrapper sem pílula das abas soltas |

### 4.2 Requisitos do v1 **sem** representação no design

Precisam de decisão de desenho na implementação. Listados para não passarem batido:

| Requisito | O que falta |
|---|---|
| — | **a lista está vazia** |

Enquanto não houver desenho aprovado para algum requisito que entre aqui, valem os tokens da seção 1 e o julgamento de quem implementa — nunca cores ou dimensões novas fora da tabela.

> **Quarta rodada, com o [ADR-0028](../adr/0028-o-binario-como-referencia-visual.md).** O RF-5.14 (cores de seleção de texto no terminal) saiu desta lista: o valor da seção 1.5 nasceu do `::selection` do canvas, e é o que o binário desenha — logo, é o valor deliberado, e não há desenho faltando. O que falta é a chave de configuração, que é trabalho normal da F4.

> **Quinta rodada, com o [ADR-0032](../adr/0032-interface-do-v1-fechada.md).** Saiu o RF-4.14, e com ele o último item desta lista que falava do chrome **atual**: `left-bar` e `outline` deixaram de ser escopo do v1, em vez de ganharem anatomia. Sobra um item, e ele é de **recurso** que ainda não existe — a aba restaurada da F5 —, não de desenho pendente na interface de hoje. É a diferença que o ADR-0032 §2 fixa: falta de comportamento se registra; falta de aparência não existe.

> **Sexta rodada, ao abrir a F5, com o [ADR-0037](../adr/0037-aba-nao-iniciada.md).** Saiu o RF-3.9, e a lista **fica vazia**. O desenho da aba restaurada sem shell é o rótulo com alfa `.45` (§2.5): nenhum elemento novo, nenhum valor novo — o `.45` já era a borda do indicador agregado. Foi a alternativa escolhida entre três levadas ao dono do produto; as outras duas (um ponto vazado na família da §2.17 e a aba sem preenchimento de fundo) estão registradas no ADR como recusadas, e por quê. Como o ADR-0032 fechou a interface, esta é uma mudança das seções 1/2 e **passou por ADR**, que é exatamente o processo que ele instituiu.

**Resolvidos depois da primeira versão desta lista.** O RF-4.21 (como o erro de configuração é exibido) estava aqui e saiu: o [ADR-0014](../adr/0014-superficie-de-aviso-e-dialogo.md) definiu a superfície de aviso, e a anatomia está na seção 2.14. O mesmo ADR cobriu sete requisitos que não constavam nem desta lista nem da 4.1 — RF-1.6, RF-2.23, RF-3.1, RF-3.10, RF-3.14, RF-3.16 e RF-5.8 —, além do menu de contexto exigido por RF-1.1, RF-1.2, RF-2.20 e RF-2.22. Nenhum deles introduziu cor nova: todos saem dos tokens de popover da seção 1.

**Terceira rodada, ao abrir a F3.** A lista ficou com três itens. Saíram os quatro que eram da F3: o realce de fronteira de grupo do RF-1.16 (seção 2.19), a aba selecionada do RF-2.2 (seção 2.5, onde é modificador de borda e não um quarto estado), a animação de reordenação do RF-2.5 (token `reflow` na seção 1.10, sob a decisão do [ADR-0022](../adr/0022-animacao-de-interface.md)) e o indicador agregado do RF-2.16 (seção 2.4). Entraram três requisitos que **não constavam de nenhuma das duas listas** — mesma descoberta que o RF-1.10 e o tooltip foram na rodada anterior: o RF-2.19 pede arrastar o grupo inteiro e a seção 2.19 só cobria arraste de aba (agora 2.19.1); o RF-2.4 pede edição de nome inline no nascimento do grupo e os valores do campo eram só do editor (agora 2.10.1); e o RF-2.12 pede truncamento do nome do grupo, que não tinha teto nem piso (agora na seção 2.4). Também aqui, **nenhuma cor nova**: a borda da aba selecionada é o acento que o campo de rename já usa, o realce de fronteira é a própria cor do grupo em duas intensidades que o arquivo de exemplo já contém, e o indicador agregado reusa as duas cores da seção 2.17.

**Segunda rodada, ao abrir a F2.** Saíram desta lista os RF-1.20 e RF-1.21 (seção 2.17), o RF-1.19 (seção 2.18) e o RF-1.15 (seção 2.19); do RF-1.16 sobrou só o realce de fronteira de grupo, que é da F3. Entrou um requisito que **não constava de nenhuma das duas listas**: o RF-1.10 pede tooltip para o título truncado, e o ADR-0014 havia decidido três widgets de chrome quando o v1 precisa de quatro — o [ADR-0019](../adr/0019-tooltip.md) fecha isso, e a anatomia está na seção 2.20. Também aqui, nenhuma cor nova.

O comportamento da seleção de texto — gesto, semântica de palavra, recorte de espaço, remontagem de linha quebrada — está no [ADR-0013](../adr/0013-mouse-selecao-e-clipboard.md); o que a nota do RF-5.14 acima registra é só a origem da **cor**.

### 4.3 Elementos do design **sem** requisito no v1

Todos `[v2]`, todos endereçados na tabela de fases: tela de nova aba, paleta de comandos, faixa de identidade da barra de título. Perfis e o badge saíram desta lista ao entrar no produto (§2.9, §2.5 item 1). O painel de configurações saiu dela também: tem requisito desde o [PRD-016](../prd/prd-016-tela-de-configuracoes.md).

A **barra de status** saiu desta lista em 2026-09-09, pelo [ADR-0048](../adr/0048-barra-de-status.md) — a primeira redução dela desde que foi escrita. O [PRD-009](../prd/prd-009-barra-de-status.md) foi promovido a Aprovado no mesmo movimento.

Os **painéis divididos** saíram em 2026-09-15, pelo mesmo caminho: [PRD-006](../prd/prd-006-paineis-divididos.md) promovido a Aprovado e [ADR-0053](../adr/0053-paineis-divididos.md) escrito, fora da ordem de fases. **Um pedaço do desenho deles fica**, e é o único item desta lista que não é um recurso inteiro: o **cabeçalho de painel** — título, ponto de foco, botão de dividir e botão de fechar — foi recusado pelo ADR-0053, não adiado. Ele continua desenhado no canvas e continua sem requisito, agora por decisão em vez de por fase: cada cabeçalho custaria linhas de grade em todo painel para repetir o que a barra de status já diz do focado. As três linhas de token que descrevem o cabeçalho (§1.7) continuam marcadas `[v2]` e apontando para cá.

### 4.4 Histórico de decisões visuais

Cada linha é uma decisão **já tomada e já em vigor**: o que o desenho original pedia, o que o binário faz, e por quê. Desde o [ADR-0028](../adr/0028-o-binario-como-referencia-visual.md) esta seção é **histórico, não lista de tarefas** — nada aqui autoriza mudar a interface, e as seções 1 e 2 acima já descrevem o estado real. Ela existe para que ninguém "corrija" de volta um valor que foi decidido de propósito.

A coluna **Onde** diz em que fase (ou por qual ADR) a decisão foi tomada.

| O que o desenho pedia | O que vale, e por quê | Onde |
|---|---|---|
| O mockup desenha hover dos botões de janela em `#252a33` e o fechar em `#c4413f`, opacos, e o ADR-0066 somou o pressionado opaco (`#39404b`, `#a33533`) | **Os quatro fundos são translúcidos**: branco a `.10` no hover e `.16` no pressionado (o alfa do rim de vidro, §1.2), e o vermelho do fechar a `.85`/`.90`. No tema claro, preto com os mesmos alfas. Pedido do dono do produto: com imagem de fundo na janela ou janela transparente, o fundo opaco do botão tapava o que estava atrás da barra. Ícones continuam opacos | [ADR-0067](../adr/0067-temas-em-arquivos-proprios.md), fora de fase |
| O mockup desenha os botões de janela com repouso e hover, e o ADR-0027 só trouxe esses dois estados | **Terceiro estado, pressionado**: `#39404b` em minimizar e maximizar/restaurar, `#a33533` no fechar (ícone continua `#ffffff`), só com o cursor sobre o botão armado pelo press — arrastado para fora, volta ao repouso, a mesma condição em que o release dispara. Pedido do dono do produto: segurando o clique, nada dizia que o botão tinha registrado o press. `#39404b` reaproveita o hover do ✕ da aba; `#a33533` é a cor nova, o vermelho do hover escurecido, e entrou com chave própria em `[appearance.window_controls]` e nos três temas claros (recusado derivar do hover por fator, que seria um número sem chave). Vale para a janela de terminal e a de configurações, que pintam os botões pela mesma função | [ADR-0066](../adr/0066-estado-pressionado-dos-botoes-de-janela.md), fora de fase |
| O canvas desenha painéis divididos com `gap: 1px` sobre `#23272f` como divisor, `border-top: 2px` na cor do grupo marcando o painel focado, e um **cabeçalho por painel** com ponto de status, título mono truncado e botões de dividir e fechar | **As três saíram, e o que entrou foi a ausência delas.** O divisor é o **vão de 6px** que já separa o quadro da janela (§2.7.1) — pedido literal do dono do produto, *"somente um espaço entre os dois terminais, como são as próprias margens entre a janela e o terminal"* —, porque entre dois quadros que já têm sombra e fundo próprio uma linha é a terceira separação no mesmo lugar, o mesmo argumento que tirou a borda do topo da barra de status. O foco é **o cursor vazado** no painel sem foco, escolhido entre três opções levadas ao dono do produto; as recusadas foram a borda na cor do grupo (reintroduziria no quadro do terminal a distinção de cor que a trilha já faz, e o pedido era que um painel fosse indistinguível de um terminal inteiro) e esmaecer os painéis sem foco (o caso de uso do recurso é **ler os dois ao mesmo tempo**). O **cabeçalho** foi recusado: ~26px por painel saindo da grade, em todo painel, para repetir o que a barra de status já diz do focado. **Zero valor novo, zero cor nova, zero primitiva nova** — o quadro por painel é o da §2.7 repetido, e o cursor vazado é um `RoundedQuad` de raio 0 com borda de 1px, que corta reto desde a correção de `sdf_box` no `quad.wgsl`. Mudança de seções 1/2 depois do [ADR-0032](../adr/0032-interface-do-v1-fechada.md), passando pelo ADR que ele exige — e a segunda que **remove** um `[v2]` da tabela de fases, depois da barra de status | [ADR-0053](../adr/0053-paineis-divididos.md), fora de fase |
| A barra de status está desenhada no canvas desde o começo (§2.8), com seis segmentos, e era `[v2]` — a tabela de tokens já a nomeava em quatro lugares, sem consumidor | **Entrou no produto, fora da ordem de fases**, por decisão do dono do produto. Cinco segmentos, não seis: a contagem de painéis sai enquanto o [PRD-006](../prd/prd-006-paineis-divididos.md) for `[v2]`, porque "1 painel" para sempre é ruído com aparência de informação. **Encolhe a grade em vez de sobrepor** — o inverso do [ADR-0041](../adr/0041-busca-no-scrollback.md), e pela razão que aquele ADR escreveu: o rodapé é onde o prompt ativo está, e uma faixa permanente sobreposta o taparia para sempre. A marca do RF-9.4 (diretório que não veio de OSC 7) é o **alfa `.45`** do [ADR-0037](../adr/0037-aba-nao-iniciada.md), recusadas a cor de aviso `#e0b060` (colide com saída WARN do terminal, e a barra encosta nele) e um ícone de alerta (pediria codepoint novo na face Lucide recortada). **Zero valor novo e zero ícone novo.** Terceira mudança de seções 1/2 depois do [ADR-0032](../adr/0032-interface-do-v1-fechada.md), e a primeira que **remove** um `[v2]` da tabela de fases em vez de acrescentar anatomia | [ADR-0048](../adr/0048-barra-de-status.md), fora de fase |
| O desenho da barra de status pedia borda superior `#23272f`, texto em `#6b737e` ("Tênue") e a versão do app ao lado do sistema | As três saíram, por pedido do dono do produto depois de ver a barra em tela. A **borda** era uma segunda separação em cima de uma que já existe — o quadro do terminal termina `terminal_frame_margin` acima, e o vão de fundo de janela ali já separa. A **versão** não muda entre execuções, e o que não muda não é o que se consulta de relance. O **texto** virou `#a8b0bb` ("Secundário"): a 10.5px, `#6b737e` dá 3.45:1 contra o fundo, abaixo do mínimo WCAG AA, e o relato foi literalmente "quase indistinguível do plano de fundo" — é a mesma correção que o corpo do aviso recebeu na §2.14, pelo mesmo motivo e para o mesmo tom. Na mesma leva, a marca do RF-9.4 deixou de ser alfa `.45` sobre a cor de base (2.61:1, ilegível justo no caso comum do Windows) e passou a ser `#828a96` ("Terciário"), um degrau da escada da §1.4, em 4.74:1. Nenhum valor novo nas quatro mudanças | [ADR-0048](../adr/0048-barra-de-status.md), fora de fase |
| A primeira versão da barra deixava `terminal_frame_margin` (6px) entre o quadro do terminal e a faixa, por simetria com os outros três lados do quadro | **O quadro encosta na faixa, sem margem.** A simetria estava errada: os outros três lados dão para a borda da janela, e a faixa de status não é borda de janela, é outra barra de chrome — a comparação certa é o **topo**, onde o quadro sempre encostou na barra de abas sem gap. Em tela os 6px liam como folga sobrando, e o relato do dono do produto foi exatamente esse. O `margin` da base só volta a valer, contra a borda da janela, com a barra desligada | [ADR-0048](../adr/0048-barra-de-status.md) §5, fora de fase |
| Encostar o quadro na faixa (linha acima) descobriu que a barra pintava um quad de fundo opaco, e ele **decepava a sombra do quadro** numa linha reta | **A faixa deixou de pintar fundo próprio.** O `clear` da janela já é `#1b1f26` ali — a mesma cor, e também nos três temas claros —, então o quad era redundante; e por sair na camada `Chrome`, cobria a sombra que a camada `Grid` desenha 7,5px sobre o topo da faixa. Sem ele a ordem das camadas trabalha a favor: a sombra cai sobre o fundo da janela e o texto começa logo abaixo dela, a 7,75px do topo. `[appearance.status_bar]` perdeu a chave `background` junto — chave que não desenha nada é pior que chave ausente | [ADR-0048](../adr/0048-barra-de-status.md) §10, fora de fase |
| Nada — o canvas nunca desenhou nada de Git, e o PRD-009 listava `git` inteiro em "Fora de escopo" | **Ícone `git-branch` mais o nome da branch**, na zona esquerda, depois do diretório. A palavra `git` no PRD agrupava duas coisas de custo muito diferente: ler qual é a branch são 30 bytes revalidados por `mtime`, e saber se a árvore está suja é um `git status` completo — a primeira entrou, a segunda continua fora e é fronteira, não pendência. **Zero valor novo**: o ícone sai da face Lucide já embutida (que não é subsetada, então nenhum recorte precisou ser refeito) e a em dele é `icon_em_size * 0.8`, o multiplicador que o botão de configurações já usava. Entre ícone e nome não há `gap` — a sobra do avanço de 1 em sobre o desenho de 0.84 em é a folga. Pedido do dono do produto depois de a barra estar em uso | [ADR-0049](../adr/0049-branch-git-na-barra-de-status.md), fora de fase |
| Nada — e a §2.8 dizia, em letra fixa, que a barra é **"sem alvo clicável"**, além de o ADR-0048 §3 declarar o nome do shell **"o único item colorido"** | **Indicador de commits atrás do remoto**, clicável, depois da branch. Quebra as duas linhas acima de uma vez, e as duas foram decisão do dono do produto sobre alternativas mostradas: cor **sempre no acento** `#5ed3bc` (recusadas a cor de base com acento só no hover, e o texto sublinhado sem ícone), com **sublinhado sob o cursor** e o cursor de mão — a mesma affordance do hyperlink OSC 8, que é o vocabulário que o app já tem para "isto é clicável". O segundo acento não apaga a distinção que o shell tinha porque o segmento **quase nunca está presente**: sem commits novos ele não existe, e o caso comum da barra continua com um item colorido só. Rótulo por extenso (`3 commits atrás`), recusado o `↓ 3` por economia e o `↓ 3 · atualizar` por largura. **Zero cor nova** — o acento já era token com outros consumidores; **um ícone novo**, da face Lucide não subsetada. Sobre os 6px de resize: o retângulo do indicador vence dentro dos próprios limites e o resto da faixa continua resize, que é literalmente a saída que o ADR-0048 já tinha escrito na alternativa recusada | [ADR-0052](../adr/0052-sincronizacao-com-o-remoto-do-git.md), fora de fase |
| Nada — o único "campo de busca" do canvas é o da paleta de comandos, `[v2]` (§2.11); a busca no scrollback nunca foi desenhada | **Barra sobreposta ao topo do quadro do terminal** (§2.21), na camada `Chrome`. Sobrepõe em vez de empurrar, porque empurrar mandaria `resize` ao PTY e um programa em execução veria a tela encolher. **Zero valor novo e zero ícone novo**: reusa o campo de texto do editor de grupo (§2.10, com a seleção do ADR-0035), o toggle que já estava na §1.5 sem consumidor no v1, os três ícones já recortados, e — no realce — a cor de seleção de texto e o acento. Segunda mudança de seção 1/2 depois do [ADR-0032](../adr/0032-interface-do-v1-fechada.md), e passou pelo ADR que ele exige | F6, [ADR-0041](../adr/0041-busca-no-scrollback.md) |
| Nada — hyperlink nunca teve representação, e o snapshot excluía o campo de propósito | **Sublinhado só sob o modificador de abertura**, na cor do próprio texto, pela flag `UNDERLINE` que o pintor já desenha. Sublinhado permanente foi recusado: marcaria de destaque qualquer coisa que um `curl` ecoasse, e o app não decide o que na saída do usuário merece atenção | F6, [ADR-0042](../adr/0042-hyperlinks-osc-8.md) |
| Nada — o RF-3.9 (aba restaurada ainda sem shell) era o **último** item da lista da §4.2, sem desenho aprovado | **Rótulo com alfa `.45`**, sobre a cor de texto do estado de base (§2.5). Escolhido entre três alternativas levadas ao dono do produto; as recusadas foram um ponto vazado na família da §2.17 (acrescentaria um quarto significado ao mesmo slot, contra o "sem poluir a barra" do requisito) e a aba sem preenchimento de fundo (visível demais justo no caso comum do recurso, dez ou vinte abas restauradas). Nenhum elemento novo e **nenhum valor novo** — `.45` já era a borda do indicador agregado da §2.4. Primeira mudança de seção 1/2 depois do [ADR-0032](../adr/0032-interface-do-v1-fechada.md), e passou pelo ADR que ele exige | F5, [ADR-0037](../adr/0037-aba-nao-iniciada.md) |
| Design combina pílula **e** sublinhado; PRD-004 modelava enum exclusivo | `indicator_style` virou lista combinável, default `["pill", "underline"]` — e **a chave depois saiu por inteiro**: o indicador é a pílula mais a cápsula, forma única (linha do ADR-0032, abaixo) | ADR-0009, superado pelo [ADR-0032](../adr/0032-interface-do-v1-fechada.md) |
| Design usa `Ctrl+T`, `Ctrl+G`, `Ctrl+,`, `Ctrl+1..6` | ADR-0008 vence: nada de `Ctrl+<letra>` sozinho. Chips de tecla do mockup são ilustrativos | ADR-0009 |
| `Ctrl+Shift+P` é paleta no design, `theme.cycle` no ADR-0008 | Paleta fica com `Ctrl+Shift+P`; `theme.cycle` migra para `Ctrl+Shift+Y` | ADR-0009 |
| Design tem configurações por GUI; ADR-0003 decidiu só TOML | Painel é `[v2]` e, quando existir, **escreve no TOML** — o arquivo continua sendo a única fonte de verdade | ADR-0009 |
| Design tem barra de título própria; default era `decorations = true` | A faixa de identidade (logo, nome do app, título da aba) segue `[v2]`. Os controles de janela e o resize, não: saem da barra de abas existente, sem decoração nativa fora do macOS — pedido do usuário, fora de fase | ADR-0009, [ADR-0027](../adr/0027-controles-de-janela-e-resize-proprios.md) |
| Design diz "guias"; docs dizem "abas" | Projeto padroniza **"abas"**; rótulos do mockup ajustados | ADR-0009 |
| Paleta do design tem 6 cores; exemplo tinha 8 | Seis cores do design viram a paleta padrão | ADR-0009 |
| Fontes e cores do design vs. catppuccin/JetBrains | Design vira o default; catppuccin sobra como tema nomeado | ADR-0009 |
| `filter: brightness()` no hover da aba e da pílula | `porecatu-render` não tem primitiva de filtro; a solução é **em CPU** dentro de `porecatu-ui` (`chrome::brighten`): multiplica os canais da cor e clampa, mesmo resultado sem primitiva nova. Hoje o hover pinta `1.18` na aba e `1.25` na pílula, calculado fresco por frame a partir do cursor (`tab_bar::hit_test`), igual ao hover dos botões de janela do ADR-0027 | F2 (hit-test), F4 etapa 6 (efeito visual) |
| Sombra de popover (`0 18px 44px rgba(0,0,0,.55)`) nos widgets de chrome, no fantasma de arraste e na janela | **Há sombra, em camadas.** `porecatu-render` não tem primitiva de sombra nem, para ela, passo de blur (o passe de desfoque que existe desde o [ADR-0068](../adr/0068-efeito-acrilico-no-fundo-do-terminal.md) é só do acrílico), então `chrome::push_shadow` empilha três `RoundedQuad` pretos (spread 1/2.5/4.5, alfa `.16`/`.10`/`.06`, offset Y 1/2/3) — pedido do usuário. Desde a F3: **cápsula de grupo**, **aba solta** e **quadro do terminal** (§1.7). Desde a F4 etapa 6: os **cinco widgets de chrome** (aviso, diálogo, menu de contexto, tooltip, editor de grupo) e o **fantasma de arraste** (aba e pílula) — a lista do [ADR-0032](../adr/0032-interface-do-v1-fechada.md) §2 fecha aqui, exaustiva. A mancha grande do CSS não é reproduzível assim: aliaseia em anéis visíveis | F3 e F4 etapa 6 |
| Corpo do aviso e do diálogo em **três linhas** com reticências | **Aviso: quebra em quantas linhas precisar** (revisão posterior: o dono pediu, pois erro longo ficava ilegível; palavra longa quebra por caractere, o card cresce em altura, sem reticências). **Diálogo: uma linha, truncada.** Texto original: `TextRun` é sempre uma linha, e quebrar por palavra é trabalho de `porecatu-ui` sobre o `TextMeasurer` do [ADR-0018](../adr/0018-composicao-de-frame.md). `TextRun` é sempre uma linha, e quebrar por palavra é trabalho de `porecatu-ui` sobre o `TextMeasurer` do [ADR-0018](../adr/0018-composicao-de-frame.md). Decisão original (ADR-0028 §4): manter uma linha nos dois widgets; vale ainda para o diálogo | F2, fechado no ADR-0028; aviso revisto depois |
| Auto-scroll do arraste a uma aba a cada `.15s` | Rola **por evento de `CursorMoved`** dentro da zona de 30 px, não por intervalo. O relógio do [ADR-0022](../adr/0022-animacao-de-interface.md) tornaria o intervalo possível, mas o gesto atual funciona e mudá-lo mudaria a sensação do arraste: **decidido não fazer** (ADR-0028 §4) | F2, fechado no ADR-0028 |
| Caret da pílula especifica `rotate(0deg)` / `rotate(90deg)` | Não há transformação afim em `porecatu-render`, e o caret é um glifo. A rotação vira **troca de ícone** — `chevron-right` / `chevron-down` do Lucide, no lugar dos `▶`/`▼` da prosa (ver a linha da face de ícones abaixo); o que anima nos `.15s` é o resto do colapso | ADR-0022, [ADR-0024](../adr/0024-face-de-icones.md) |
| Editor de grupo em `top: 76px` | Aquele valor pressupõe a barra de título `[v2]`. No v1, 8 px abaixo da barra de abas, com flip nos dois eixos — ver seção 2.10 | [ADR-0023](../adr/0023-editor-de-grupo.md) |
| Menu de contexto **não rola** (seção 2.16) | Vale para listas de ação, cujo tamanho é conhecido em tempo de escrita. O popover de grupo de destino do RF-2.20 **rola**, porque a lista é do tamanho do número de grupos do usuário | ADR-0023 |
| RF-2.10 permite cor por valor hexadecimal direto | O editor tem dez swatches e nada mais. A entrada por hex fica **diferida**: quem quer outra cor a coloca na `palette` da config (RF-4.18) | ADR-0023 |
| Wrapper de grupo tingido com alfa `.07`, e transparente quando colapsado (§2.3, RF-4.19) | Atrás do fundo **opaco** das abas, 7% da cor não se vê. O wrapper passa a ser **cápsula de cor cheia** e o fundo da aba ganha alfa `.85` (§2.3, §2.5). E ela é desenhada **também colapsada**, abraçando a pílula sozinha: é a cápsula que diz de que cor o grupo é, e sumir com ela tirava a única marca de cor justo quando o nome do grupo é tudo o que resta na barra. Pedido direto do usuário; `tint_strength` continua no arquivo e volta a governar o valor na F4 | F3 |
| Um botão de nova aba só, ao final da trilha rolável (§2.6) | **Um por grupo** (`group.new_tab`, inclusive no run implícito), escondido quando o grupo está colapsado, **mais um ao fim da trilha** que cria aba fora de todo grupo — este só quando o último grupo é explícito, senão duplicaria o "+" do run solto. Houve um botão **global** numa zona fixa à direita (§2.2), removido por ser um segundo botão para a mesma ação a um palmo do primeiro. `show_new_tab_button` governa os dois que restaram. Pedido do usuário | F3 |
| A zona fixa à direita da barra é do botão de nova aba (§2.2) | É do **botão de configurações**, que herdou o bloco quando o botão de nova aba global saiu — e que está **inerte**: desenha, consome o clique para ele não atravessar até a aba de baixo, e não faz nada (`config` é F4). O bloco fica reservado para o que a barra ganhar à direita daqui em diante. Pedido do usuário | F3 |
| Um tom só para o ícone do "+" (§2.6) | A cor depende do que está **atrás** dele: `#12151a` sobre a cápsula de cor cheia de um grupo explícito, `#e4e8ee` sobre a barra escura de um run de abas soltas. Com um tom só, o "+" ficava preto no fundo preto sempre que a barra não tinha grupo nenhum | F3 |
| Ordem de cedência do overflow: rótulo, depois nome da pílula, só então rolagem (§2.18, §2.4) | **Nada cede.** Encolher exige busca binária sobre o layout (até 24 recálculos por frame, cada um remedindo texto sem cache) e era a lentidão da barra em overflow. Rótulo e nome ficam no teto e a trilha rola; `min_width` e `label_min_width` saem do arquivo de exemplo | F3 |
| Interpolação do `reflow` descrita como deslocamento horizontal (§1.10, ADR-0022) | Deslocar só a posição faz os **vizinhos** parecerem suaves e o grupo tocado saltar. A cápsula interpola **posição e largura**, e as abas que entram ou saem da trilha ao expandir/colapsar interpolam **opacidade** — leitura literal do §2.4 ("o que anima de fato é o resto do colapso: as abas desaparecendo da trilha"). Nenhuma animação nova: mesmo relógio, mesmos dois consumidores | F3 |
| Ícones do chrome em cinza médio em repouso, `#e4e8ee` só no hover (§2.5, §2.6, §2.4) | **`#e4e8ee` em repouso.** O traço do Lucide é fino (`2/24` da em) e, num cinza médio contra a barra `#1b1f26`, some. O tom de hover vira o tom de base — nenhuma cor nova, é o token da própria espec. promovido de estado. Vale para fechar da aba, fechar do aviso, chevron de overflow e o "+" global. **Exceção:** o caret da pílula e o "+" do grupo caem sobre a cor cheia do grupo, não sobre a barra escura — `#e4e8ee` ali perde contraste, e os dois usam `#12151a` (`count_background`, linha abaixo) | F3 |
| Botões de ícone quadrados (§1.7: fechar 17×17; §2.6: "+" 30×30) | Ganham **respiro horizontal** (`icon_button_padding_x`, 4px de cada lado): ficam mais largos que altos, com o desenho ainda centrado no quadrado original. Vale para fechar da aba e o caret da pílula; o "+" e os botões da zona fixa são quadrados de 30×30 sem respiro (§2.6). A altura não muda — senão o botão de fechar deixaria de caber na aba. Pedido do usuário, sem origem na espec. | F3 |
| Botão de nova aba com 17×17 de desenho, 25×17 de alvo, borda `1px #262b34` e hover `#262b34` (§2.6) | **Quadrado 30×30, sem borda e sem respiro lateral**, hover e pressed como os botões da zona fixa (`paint_zone_icon_button`); a aba abre no **release** sobre o botão, não no press, e o botão de fechar da aba também; no grupo, o "+" ganha à direita metade de `icon_button_padding_x` além do `wrapper_padding` | pedido do dono do produto, depois da F6 |
| Nome do grupo em 12px/500 (§2.4, `label_font_size`) contra o rótulo da aba em 12.5px/400 (§1.1, §2.5) | Tamanho igual ao da aba (**13px** nos dois, mesma razão de sempre: meio pixel de diferença lê como fonte trocada, não como hierarquia). O **peso** diverge: aba em 400, nome do grupo em **500 (`Medium`), pedido do usuário para o rótulo do grupo ler como bold** — reverte a igualação de peso que a F3 tinha feito. `label_font_size` continua no arquivo e volta a governar o valor na F4 | F3, revisto |
| Famílias de texto do mockup e da tabela de tokens (IBM Plex Sans/Mono) | **Iosevka Fixed**, uma família só, no binário ([ADR-0026](../adr/0026-chrome-unificado-em-iosevka-fixed.md), que supersede o ADR-0025 nisso). A F3 tinha trocado IBM Plex Sans/Mono por Iosevka Aile/Fixed — duas variantes desenhadas diferente dentro da mesma superfamília —, e lado a lado na barra a diferença de desenho lia como duas fontes, pedido do usuário para unificar. A Iosevka é bem mais estreita que a Plex, então a célula do terminal encolhe e cabe mais coluna na mesma largura — o mockup não foi regerado. Dimensões da barra em px não mudam; o que muda é a métrica de texto dentro delas | [ADR-0026](../adr/0026-chrome-unificado-em-iosevka-fixed.md) |
| Swatch de cor 8×8 na pílula, fundo `#1f242c` neutro em volta, borda `1px #2b313b` (§2.4, `swatch_size`/`label_background`/`label_border`) | **Sem swatch, sem borda.** A pílula inteira (fundo, não só um quadrado) é pintada com a cor cheia do grupo — a mesma cápsula do wrapper por trás dela, então o quadrado virou redundante e a borda neutra virou um contorno cinza sem função sobre a cor cheia. Nome e caret passam de `#c3cad3`/`#e4e8ee` para **`#12151a`** (`count_background`), o mesmo escuro do "+" do grupo: sobre a cor cheia o claro perde contraste. `label_background`/`label_border`/`label_foreground`/`caret_foreground`/`swatch_size`/`swatch_corner_radius` saem do arquivo de exemplo. `label_padding_left` sobe de 8 para **10**. Tudo pedido do usuário | F3, revisto |
| Ícones do chrome escritos como glyphs Unicode: `✕ 10px` (§2.5, §2.15), `▶ 8px` (§2.4), chevrons de overflow (§2.18) | **Nenhum deles desenhava.** U+2715, U+25B6 e U+25BC não estão na IBM Plex Sans e o `fontdb` do projeto não carrega fonte do sistema ([ADR-0016](../adr/0016-fontes-embutidas.md)) — sem fallback, sem desenho. Entra uma **face de ícones** (Lucide, ISC): o binário desenha o ícone equivalente do catálogo, não aquele codepoint. Tamanhos e caixas da especificação valem sem mudança | [ADR-0024](../adr/0024-face-de-icones.md) |
| Tamanhos de ícone da §2.5/§2.6/§2.4/§2.18 (`✕ 10px`, `+ 15px`, `▶ 8px`, `chevron 10px`) | Lidos como tamanho de **desenho**, e o binário desenha **maior** que eles: a em dos ícones é 20 px (`chrome::ICON_EM_SIZE`), o que dá ✕ de 11.8 px. Nos tamanhos da prosa o traço do Lucide (`2/24` da em) fica em 0.83 px, e o antialiasing o mistura com o fundo — o ícone some, sem a cor ter mudado. Pedido do usuário depois de ver os tamanhos originais em tela | [ADR-0024](../adr/0024-face-de-icones.md) |
| Sublinhado de 2px na cor do grupo na base de cada aba (§2.5, `indicator_style = ["pill", "underline"]`, RF-4.19) | **Removido.** Ele existia para dizer a que grupo a aba pertence quando a pílula sai da vista; desde que a cápsula passou a ser pintada com a cor cheia (linha acima), a cor do grupo já está atrás da aba inteira e o traço virou ruído na base dela. Pedido do usuário. Não volta por configuração: a chave que o governaria saiu (linha abaixo) | F3, fechado no ADR-0032 |
| Quatro estilos de indicador de grupo numa lista combinável — `pill`, `underline`, `left-bar`, `outline` (§2.3, §2.5, RF-4.14) | **Um só: a pílula mais a cápsula.** `underline` foi desenhado e removido; `left-bar` e `outline` nunca tiveram anatomia e saíram de escopo — nasceram como alternativas ao wrapper tingido a `.07` e, contra a cápsula de cor cheia, seriam versões mais discretas de uma marca que o produto quer forte. `indicator_style` e `indicator_thickness` saem do arquivo de exemplo; a espessura de 2px que a segunda carregava é a da borda da aba, que já tem chave própria. Os dois estilos eram **desenháveis** hoje (um `Quad` fino e um `RoundedQuad` sem preenchimento) — a recusa é de produto, não de capacidade | [ADR-0032](../adr/0032-interface-do-v1-fechada.md) |
| Borda da aba de 1px (§2.5, §1.7) | **2px**, em todo estado — 1px do `#22262e` da aba inativa não se lê contra a cápsula de cor cheia. Espessura reaproveitada de `indicator_thickness`/`selected_border_width`, não inventada; cada estado mantém a cor dele. A seleção deixa de se distinguir por espessura e passa a se distinguir só pelo verde-água do token. Pedido do usuário | F3 |
| Aba de 30px de altura, trilha colada nas bordas da barra (§2.2, §2.5) | Aba de **34px** e trilha com **6px** de respiro nos quatro lados (`trilha_padding`) — os mesmos 6px que a §2.5 já dá à barra ("aba h30 + padding 6px da barra") e que a implementação nunca teve. A barra vai de 36 para **52px**, acima dos 42 que a §2.5 e o `height` do arquivo de exemplo declaram, porque a aba cresceu junto. Pedidos do usuário, calibrados em tela; os dois números ficam num lugar só | F3 |
| Aba tem a mesma altura dentro e fora de grupo (§2.3, §2.5: o wrapper apenas envolve abas de altura `tab_height`) | **Aba solta é mais alta.** Dentro de um grupo ela cede `wrapper_padding` acima e abaixo para o bloco do grupo; solta não há bloco a que ceder, então ela ocupa a caixa inteira do wrapper (`tab_height + wrapper_padding * 2`). Efeito: agrupada e solta alinham topo e base na barra, em vez de a solta parecer encolhida no meio de um vão vazio. Pedido do usuário | F3 |
| Largura da aba acompanha o conteúdo até `max_width` (§2.5, §1.7) | **Largura fixa**, igual para toda aba: `padding_left + label_max_width + internal_gap + close_button_size + padding_right`, saturada em `max_width` — os mesmos tokens da §2.5, com o teto de 180 px do rótulo virando também o piso. Título, indicador e renomeação deixam de refluir a trilha. Pedido do usuário; `max_width` continua no arquivo, agora como saturação, e o rótulo continua truncando com reticências | F3 |
| Botão de nova aba global cria a aba "onde o usuário está" (§2.6 não distingue os dois botões) | O **global** cria aba **fora de qualquer grupo explícito**, no fim da barra; o de dentro do grupo continua sendo `group.new_tab`. Seguir o grupo da aba ativa (`tab.new`, RF-1.1, [ADR-0020](../adr/0020-grupos-explicitos.md) §1) deixava o botão global sem jeito de criar aba desagrupada. O atalho `tab.new` **não** muda: continua no grupo da aba ativa | F3 |
| Cápsula e pílula chapadas, na cor cheia opaca | **Efeito de vidro.** A cápsula é pintada a `.85` da cor cheia e a pílula a `.92`, as duas com um rim translúcido de 1px em branco a `.16` (§1.2, §1.8) — pedido do usuário, "aparência chapada demais". Sem primitiva de blur em `porecatu-render`, não há como turvar o que passa por trás, só deixar passar menos dele; ainda assim lê como painel translúcido. Custo zero de render: troca de cor e alfa nos quads que já eram desenhados. A borda de 1px da pílula, que a F3 tinha removido por ser um contorno cinza sem função, **volta** aqui com propósito diferente — é o rim que lê como vidro | pós-F3 |
| Wrapper de grupo sem borda e sem sombra; aba com fundo e borda e nada mais (§2.3, §2.5) | **Cápsula e aba solta ganham sombra em camadas e borda de 1px**; a aba dentro de um grupo fica só com a borda, porque a cápsula carrega a sombra por ela. Pedido do usuário. É o mesmo `push_shadow` da linha da sombra, acima | pós-F3 |
| Área de terminal como retângulo pleno, colado nas bordas da janela (§2.7) | **Quadro arredondado**: raio 6, 6px de margem da borda da janela nos três lados que não encostam na barra, 6px de padding interno até a grade, e a sombra em camadas por baixo. Em cima ele encosta em `bar_height` sem gap — um vão ali desenha uma linha entre a trilha e o terminal, que o usuário pediu para eliminar. Nada de número novo: a margem é o `trilha_padding` e o padding é o `wrapper_padding` dobrado (§1.7). Pedido do usuário | pós-F3 |
| Indicador de overflow: chevron **mais a contagem** de abas ocultas, em cápsula de 34×18 (§2.18, §2.4) | **Círculo de 18×18, só o chevron.** A cápsula lia como "comprida" demais para o que informa, e a contagem saiu com ela — o pedido do usuário foi por um círculo. O fundo continua o `count_background` `#12151a` e o raio é a metade da largura (§1.7) | pós-F3 |
| `wrapper_padding` em todo wrapper, inclusive no run implícito (§2.3) | **Só onde há cápsula.** Sem cápsula não há o que absorva o respiro, e aplicá-lo abria entre um grupo e as abas soltas ao lado um vão maior — e sem cor — do que entre dois grupos. O eixo vertical já tinha essa exceção (a linha "aba solta é mais alta", acima); esta fecha o horizontal | pós-F3 |
| Contador de abas na pílula, mono 10px sobre `#12151a`, raio 9 (§2.4, item 3) | **Removido**, por pedido do usuário. `show_tab_count_when_collapsed` (RF-4.17) fica no arquivo de exemplo, e os tokens `count_*` continuam em uso noutros lugares: o escuro virou a cor de nome, caret e "+" sobre a cápsula, e o fundo do indicador de overflow (§2.18). O indicador **agregado** de grupo colapsado (RF-2.16) não foi afetado — ele é o ponto de 6×6, não o contador | pós-F3 |
| Botão de nova aba de 30×30 (§2.6, §1.7) | **17×17 de desenho, 25×17 de alvo** — o mesmo tamanho do botão de fechar da aba, que é o vizinho dele dentro da mesma trilha; os 30×30 eram do botão global, que saiu. O botão da zona fixa à direita herdou aqueles 30×30 (§2.2) | pós-F3 |
| Barra de abas com borda inferior `#23272f` (§2.2) | **Não é pintada.** O separador de 1px na base virava a linha contra o quadro do terminal (§2.7) que o usuário pediu para tirar. A cor fica registrada na §1.3: com `tab_bar_position = "bottom"` (RF-4.1) o separador muda de aresta e volta a fazer sentido | pós-F3 |
| A zona fixa à direita é do botão de configurações, reservada desde a F3 para o que a barra ganhar à direita daqui em diante (§2.2) | **Ganha o segundo ocupante**: o botão de sessões salvas (`bookmark`), à esquerda da engrenagem — a razão de a zona ter ficado reservada. `right_zone_width` cresce de 50 para **94px**; a trilha perde 44px fora do macOS. Aval visual do dono do produto (ícone, posição, a perda de trilha) | [ADR-0055](../adr/0055-botao-e-popover-de-sessoes.md), fora de fase |
| Menus de contexto, de grupo e popover de grupo de destino com largura fixa, sem regra para rótulo maior que a linha (a §2.16 dizia que o rótulo mais longo trunca, e o binário não truncava) | **O rótulo do item trunca com reticências** pelo mesmo `TextMeasurer::truncate` que corta o título da aba, dentro do orçamento de largura da linha e sem invadir o chip de atalho. Deixou de ser só desenho porque o texto passou a vir de arquivo que o usuário pode escrever ([ADR-0056](../adr/0056-catalogo-de-textos-da-interface.md) §12): um rótulo longo num arquivo do usuário não pode mais escapar da linha. **Sem valor novo** — largura, padding, fonte e cor são os da §2.16 —, com o aval do dono do produto. Os rótulos dos dois arquivos do projeto cabem e não são cortados | idioma da interface, etapa 4 |
| Painel de configurações GUI: drawer `[v2]` de 400px, alinhado à direita sobre um overlay, com três seções (abas e grupos, perfis instalados, atalhos) e `slidein .16s` (§2.12) | **Janela própria do SO** com guia lateral de nove grupos, painel de linhas de opção com controles de verdade (alternância, campos, segmentado, listas, temas, atalhos com captura), rodapé Abrir arquivo · Descartar · Salvar, faixa de arquivo alterado fora ou inválido e diálogo de três saídas. **Nenhuma cor nova, um ícone novo (`rotate-ccw`), nove chaves de dimensão em `[appearance.settings]` e nenhuma animação.** O que o ADR-0060 não fixava foi decidido na implementação e está no registro do aval do próprio ADR, com o aval do dono do produto | [ADR-0060](../adr/0060-anatomia-da-tela-de-configuracoes.md), fora de fase |
| Fundo do quadro do terminal só em cor sólida (`#0f1216`, com `background_opacity`) (§2.7) | **Uma imagem PNG ou JPEG entre o fundo do quadro e o fundo das células**, no quadro inteiro de cada painel, recortada pelo raio 6, em três modos (`stretch`, `tile`, `center`) e com opacidade própria que **se multiplica** pela do terminal (§2.7). Terminal transparente nunca fica opaco por causa dela, e célula com fundo próprio a cobre. **Nenhuma cor, dimensão, raio ou espaçamento novo**; com `path` vazio o binário não muda um pixel. **Aval do dono do produto pendente: dívida de verificação** — a aparência foi medida por pixel (janela opaca e transparente) e capturada, e o dono do produto a verifica depois, sobre a build | [ADR-0061](../adr/0061-imagem-de-fundo-do-terminal.md), fora de fase |
| Janela sem imagem de fundo: o fundo da janela era a cor `#1b1f26` e a barra de abas pintava um fundo opaco da mesma cor por cima (§2.2) | **Uma imagem PNG ou JPEG atrás da janela inteira**, abaixo de todo quadro de terminal e visível através do quadro translúcido (§2.7), em três modos e com opacidade própria. Com ela exibida, a barra de abas **não pinta o fundo** e a **sombra do quadro passa a aparecer na faixa de baixo dela**; em janela transparente o fundo do quadro vira furo, imagem recortada e fundo em blend normal; célula com fundo próprio cobre as duas imagens. **Nenhuma cor, dimensão, raio ou espaçamento novo**; com `path` vazio o binário não muda um pixel. **Aval do dono do produto pendente: dívida de verificação** | [ADR-0062](../adr/0062-imagem-de-fundo-da-janela.md), fora de fase |
| Janela sem contorno | **Borda de 1px em volta de toda janela** (terminal e configurações), por cima de tudo, na cor do fundo da janela escurecida a 70% (`chrome::window_border`). Pedido do dono do produto | pedido do usuário, fora de fase |
| O quadro do terminal translúcido deixava a imagem da janela passar **nítida**, e `porecatu-render` não tinha passo de desfoque ("sem passo de filtro, definitivo") (§1.2, §2.7) | **Efeito acrílico**: com `[terminal.acrylic] enabled` e as duas condições (janela opaca e imagem da janela), a imagem da janela aparece **desfocada** dentro do quadro de cada painel — uma só por janela, contínua entre painéis —, tingida pelo fundo do quadro em `background_opacity`, com a imagem do terminal nítida por cima; fora do quadro ela segue nítida. Um passe de desfoque entra em `porecatu-render` **só para isto** (a sombra continua em camadas e o hover em CPU). Faltando uma condição, o app desenha sem o efeito e avisa o motivo; na tela de configurações as duas linhas esmaecem com a nota do motivo, avaliada sobre os valores não salvos. **Nenhuma cor, dimensão, raio ou espaçamento novo**; com `enabled = false`, que é o padrão, o binário não muda um pixel. **Aval do dono do produto pendente: dívida de verificação** | [ADR-0068](../adr/0068-efeito-acrilico-no-fundo-do-terminal.md), fora de fase |
| O desenho pedia o rótulo da aba a 12.5px e o campo de rename a 12px, contra 12.5px no terminal; o binário chegou a 13px na aba e na pílula e 14px no terminal, cada um com chave própria | **Um tamanho e uma família só, os de `[terminal.font]`**, para rótulo da aba, nome da pílula, campo de rename e grade: **14px**. Pedido do dono do produto — a tela de configurações só mostrava a fonte do terminal, e as chaves `[appearance.tabs] font_family`/`font_size`, `[appearance.tabs.rename] font_size` e `[appearance.groups] label_font_size` saíram. O **peso** da pílula continua 500, e o **zoom de sessão** continua só na grade (a aba tem altura fixa). Menus, avisos, tooltip e barra de status mantêm os tamanhos próprios | [ADR-0065](../adr/0065-fonte-unica-para-terminal-e-chrome.md), fora de fase |
| O canvas abre o menu de perfis pelo clique no `+` (§2.9), e o `+` não faz outra coisa | **O clique esquerdo no `+` continua criando a aba do perfil padrão; o menu é o clique direito**, ou `profile.open_menu`. Quem usa um perfil só não ganha um gesto a mais em toda aba nova, e o gesto que já existia não muda de significado. Recusado pelo dono do produto | ADR-0070 §6 |
| O menu de perfis do canvas leva o cabeçalho "Perfis" em caixa alta (10px, `letter-spacing: .7px`) e a animação `pop .13s` (§2.9) | **Sem cabeçalho e sem animação.** O menu de contexto não tem cabeçalho, e um menu aberto num `+` não precisa dizer o que é; a única animação do v1 é o `reflow` (§2.10) | ADR-0070 §6, ADR-0032 |
| Diálogo de confirmação com modal de largura 380 (§2.15) | **Largura 360 em todo diálogo** (`appearance.dialog.width`; antes 380, depois 760 e 500). O corpo do diálogo de excluir perfil saía cortado com reticências nos 380; o dono pediu 760 e depois reduziu a 500 e a 360, que é piso — diálogo com conteúdo largo cresce | pedido do dono do produto, prompt 16 (ADR-0075 §2, nota de revisão) |
| Corpo do diálogo de uma linha, cortado com reticências quando não cabe nos 360 (§2.15) | **Cresce até 720 (o dobro do piso), com 20 de margem da janela; passando disso, quebra em linhas** — título, corpo, linhas e nota; nunca reticências. Texto longo ficava ilegível num modal bem mais estreito que a janela | pedido do dono do produto ([ADR-0078](../adr/0078-largura-e-quebra-de-texto-do-dialogo.md)) |
| A faixa de identidade da barra de título `[v2]` (logo, nome do app, §2.1) é a única presença do ícone do app no chrome | **Botão de menu do app** na zona fixa à esquerda da barra de abas, com o ícone do app, sem fundo e sem borda; hover e pressionado como os do botão de configurações, sem ação por ora (§2.2). A trilha rolável ficou 52px mais estreita | pedido do dono do produto ([ADR-0079](../adr/0079-botao-de-menu-do-app.md)) |
| Botões de sessões e configurações com 38×30 de alvo e o "+" de aba avulsa com 30×30, ao lado do botão de menu do app de 40×40 (§2.2, §2.6, §2.22) | **Os três com 40×40**, o tamanho do botão de menu do app (`app_menu_button_size`); só o tamanho muda, o aspecto (transparente em repouso, hover e pressionado) não. O "+" de dentro de um grupo explícito fica 30×30, que é o que cabe na aba; o de um run de abas soltas tem os 40×40. `right_zone_width` vai de 94 para **98px**, e a trilha perde 4px | pedido do dono do produto ([ADR-0082](../adr/0082-botoes-da-barra-com-o-tamanho-do-botao-de-menu.md)), aval visual pendente |
| 6px entre os botões de sessões e configurações, e **12px** entre configurações e os botões de janela (`trilha_gap` 6 + `window_controls.gap` 6) | **3px** nos dois (`[appearance.window_controls] gap`, que passa de 6 a 3 e governa os dois respiros). O 6px antes do botão de sessões e o da borda no macOS continuam. A zona fixa vai de 98 para **92px** antes dos botões de janela (**95px** no macOS), e a trilha ganha 12px fora do macOS | pedido do dono do produto ([ADR-0083](../adr/0083-gap-entre-os-botoes-da-zona-fixa.md)), aval visual pendente |
| O formulário do perfil escolhido aparecia **abaixo da lista**, no painel do grupo "Perfis", montado como linha de opção — rótulo à esquerda, controle de 240 à direita (§2.12, ADR-0075 §6) | **Uma janela própria, o editor de perfil**: filha e modal da tela, com os campos **em coluna**, o rótulo acima e o campo na largura útil, e o rodapé Cancelar/OK; o painel fica com o topo, os botões e a lista. Na linha da lista, o badge abre a linha e o lápis fica à esquerda do ✕. OK leva à pendência sem gravar. Pedido do dono do produto: o formulário mudava de tamanho com o tipo, disputava a rolagem com a lista e apertava host, caminho de chave e diretório | [ADR-0080](../adr/0080-editor-de-perfil-em-janela-propria.md), fora de fase |
| O canvas dá a cada perfil uma cor própria no menu de perfis (§2.9) | **Sem cor por perfil**: o badge usa a cor do grupo, na aba e no menu. Uma cor por item de uma lista do usuário não tem onde morar no tema ([ADR-0067](../adr/0067-temas-em-arquivos-proprios.md)), e `[[profiles.list]]` não tem chave `color` | ADR-0070 (alternativas) |
| Pílula de fundo cheio a `.92` com rim de vidro, hover `brightness(1.25)` e chevron (§2.4) | **Só o nome**, sobre a cápsula: sem fundo, sem borda, sem hover, sem chevron e sem o espaço dele. O grupo colapsado mostra **um ponto de 6×6 por aba** à direita do nome, com 8px até o nome e 8px até a borda. `[appearance.groups] label_hover_brightness` sai do schema. O fantasma de arraste do grupo mantém o preenchimento, sem borda | pedido do dono do produto ([ADR-0084](../adr/0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md)), aval visual dado |
| Indicador de overflow: círculo 18×18 com chevron nas duas pontas da trilha (§2.18, linha acima) | **Removido.** A trilha rola pela roda do mouse e ao trazer a aba ativa à vista; saem as chaves `overflow.indicator_size`/`edge_inset`, a cor `overflow_indicator_background` dos temas e os nós `tabs_hidden_*` da árvore de acessibilidade | pedido do dono do produto (ADR-0084 §1) |
| Sem botões de overflow; o recorte na ponta é o único sinal (linha acima) | **Dois botões de rolagem com a trilha estourada**: retangulares e estreitos (≈ 19 px), de cima a baixo da barra, sem raio e sem borda, chevron no tamanho do "+", hover e pressionado como os da zona fixa, apagados na ponta; o recorte da trilha fica entre eles. Sem contagem, sem chaves e sem cores novas | pedido do dono do produto ([ADR-0118](../adr/0118-botoes-de-rolagem-da-barra-de-abas-cheia.md)), aval visual pendente |
| Aba com borda 1px em todo estado (§2.5) | **Sem borda dentro de grupo**; a aba solta e a borda de seleção continuam | pedido do dono do produto (ADR-0084 §3) |
| Aba de 229px, rótulo de até 180px (§1.7, §2.5) | **209px**, rótulo de até 160px (`label_max_width`, constante) | pedido do dono do produto (ADR-0084 §4) |
| Botão de fechar da aba sem estado visual além da cor do ícone (§2.5) | **Hover e pressionado como o "+"**: quadrado arredondado de 24px (`close_hover_size` = 30 − 2 × 3, menor que o do "+" para caber na aba de grupo); o retângulo do botão passa de 25×17 para 25×24 | pedido do dono do produto (ADR-0084 §5) |
| Interface na Iosevka Fixed, a fonte do terminal (§1.1, [ADR-0026](../adr/0026-chrome-unificado-em-iosevka-fixed.md), [ADR-0065](../adr/0065-fonte-unica-para-terminal-e-chrome.md)) | **Fonte de interface do sistema** (Segoe UI no Windows, Helvetica Neue no macOS) nos rótulos de aba e de grupo, popovers, diálogos, avisos, barra de status e telas de configurações e de perfil; peso 600 no nome do grupo e nos títulos. Iosevka fica no terminal, badges, chips, campo da busca e campo de senha. O texto `System` é deslocado no render para o centro da altura de versal cair no centro da caixa | pedido do dono do produto (ADR-0084 §6), aval visual só no Windows |
| Ponto de 6×6 por aba no grupo colapsado (ADR-0084, ADR-0085) | **Um ícone Lucide por aba**: `monitor`, `monitor-dot` com atividade ou campainha (cor do indicador) e `monitor-smartphone` quando um celular vê a aba, que vence o indicador (§2.4) | pedido do dono do produto (ADR-0128), aval visual pendente |
| Ponto agregado de atividade/campainha à esquerda do nome do grupo colapsado (RF-2.16, §2.4) | **Sem ponto agregado**: o ponto da aba com atividade/campainha, à direita do nome, ganha a cor do indicador | pedido do dono do produto (ADR-0085 §1) |
| Margem direita do quadrado do "x" fixa em 6,5px (`padding_right` + centragem) | **Igual à margem vertical**: 8px na aba solta, 5px na de grupo | pedido do dono do produto (ADR-0085 §2) |
| Clique direito sobre um botão da zona fixa da direita abria o menu de uma aba rolada para fora de vista, por baixo dele | **Clique e hover da barra só dentro do recorte da trilha** (`tab_bar::point_in_track`); fora dele o clique direito não faz nada e o esquerdo, entre botões, arrasta a janela | correção de defeito (ADR-0084 §7) |
| Botão de menu do app com a caixa de uma aba solta ativa: fundo e borda de aba ativa, sombra, hover pelo brilho da aba (§2.2, item 0) | **Sem fundo, sem borda e sem sombra** em repouso; hover e pressionado revelam o fundo dos botões de janela, como no botão de configurações. Uma fixada ativa deixa de ficar igual a ele. Zero valor novo; aval visual do dono dado, só no Windows | pedido do dono do produto ([ADR-0079](../adr/0079-botao-de-menu-do-app.md), revisão de 2026-11-06) |
| Barra de abas com o botão de menu do app como única caixa da zona fixa à esquerda (§2.2, item 0) | **Zona de abas fixadas à direita do botão**: uma caixa de aba solta de 40×40 por fixada, sem rótulo, com `trilha_gap` entre as caixas; cada uma custa 46px de trilha, e sem fixadas a barra é a de antes, pixel por pixel. Os estados são os da aba solta, com o ícone no lugar do rótulo (não iniciada e encerrada a `.45`), o ponto de atividade/campainha vai sobre o canto da caixa e o tooltip é sempre mostrado. Por ora toda fixada desenha o ícone do app; a fixada ativa deixou de ficar igual ao botão do app quando ele perdeu fundo e borda (revisão de 2026-11-06 do ADR-0079), sem valor novo na fixada. **Aval visual do dono pendente.** Zero valor novo | [ADR-0087](../adr/0087-zona-de-abas-fixadas-na-barra.md), fora de fase |
| O arraste de aba não sai da barra: soltar fora da trilha cancela, e o fantasma é só da barra de origem (§2.19, RF-10.24); o press numa aba limpa a seleção e o arraste leva uma aba só | **O fantasma salta para a barra de outra janela do Porecatu** (buraco na origem, fantasma, vão e realce no destino); **soltar fora de toda janela destaca** numa janela nova com o ponto agarrado sob o cursor, e soltar no corpo de uma janela cancela; **arrastar uma aba selecionada leva toda a seleção**, e o press nela só limpa a seleção no release; o editor de grupo e o menu de grupo ganham **"Mover para janela…"** no fim da lista, o menu de aba ganha o mesmo item depois de "Mover para grupo", e o popover de janelas de destino é o de grupo sem o swatch (§2.23). **Zero valor novo**; aval visual do dono pendente | pedido do dono do produto ([PRD-022](../prd/prd-022-abas-e-grupos-entre-janelas.md), [ADR-0090](../adr/0090-transferencia-de-abas-entre-janelas.md), [ADR-0091](../adr/0091-arraste-entre-janelas.md)), fora de fase |
| Botão de menu do app sem ação, só com repouso, hover e pressionado (§2.2, item 0) | **Terceiro estado, ligado**: com o gerenciador de tarefas aberto na janela, o botão tem o fundo `pressed_background` fixo e uma borda preta de 1px (`chrome::ON_BUTTON_BORDER_WIDTH`/`ON_BUTTON_BORDER_ALPHA`), como um botão apertado; o clique liga e desliga o modo. Repouso, hover e pressionado com o modo desligado não mudam. As versões anteriores tinham uma sombra interna (borda de cima, depois também o arco e a esquerda, [ADR-0097](../adr/0097-sombra-interna-do-botao-do-app-ligado.md)); ela quebrava no canto em escala fracionária (125% no Windows) e foi trocada pela borda ([ADR-0127](../adr/0127-borda-do-botao-do-app-ligado.md), aval visual do dono pendente) | pedido do dono do produto ([ADR-0096](../adr/0096-anatomia-do-gerenciador-de-tarefas.md) §6, revisão parcial do [ADR-0079](../adr/0079-botao-de-menu-do-app.md)), fora de fase |
| Interface do v1 fechada: nenhuma superfície do acesso remoto (§2.25) | **2026-11-16: o ADR-0108 foi aceito pelo dono para implementação.** Entram um grupo "Acesso remoto" nas configurações, o QR em `Quad`s, o diálogo de pareamento, o botão de aparelhos conectados na zona fixa da barra (sem chave para escondê-lo) e o aviso a cada conexão; os valores novos são só `qr_size` (208) e as cores `qr_dark`/`qr_light`. **2026-11-17: implementado.** O binário difere do texto do ADR em seis pontos, todos descritos na §2.25 (contagem do QR ao lado dele, datas `AAAA-MM-DD`, lista de aparelhos escondida sem host, linha "Token guardado" com Apagar, tons novos do diálogo, e o badge, a altura da linha do popover e a pílula "Desconectar", escolhas sem aval). **Aval visual do dono pendente sobre o binário** | pedido do dono do produto ([PRD-025](../prd/prd-025-acesso-remoto.md), [ADR-0108](../adr/0108-superficies-de-ui-do-acesso-remoto.md)), fora de fase |
| Janela bloqueada por uma janela modal do app sem nada que a distinga (só o clique fazia a modal piscar) | **Máscara**: o overlay `[dialog] overlay` dos diálogos sobre a janela inteira, abaixo da borda, com fade de `animation_collapse_ms` — nas janelas de terminal com a tela de configurações aberta (só no Windows) e na tela com o editor de perfil aberto (§2.15). Pedido do dono do produto; a cor reusada também por decisão dele | [ADR-0110](../adr/0110-mascara-de-modal-nas-janelas-bloqueadas.md), fora de fase |
| O celular trocava a aba ativa do desktop ao abrir uma aba ([ADR-0109](../adr/0109-o-celular-muda-a-aba-ativa-do-desktop.md)), e nada na aba dizia onde ele estava | **2026-11-20, decidido pelo dono:** o celular não muda mais a aba ativa ([ADR-0111](../adr/0111-o-celular-nao-muda-a-aba-ativa-do-desktop.md)); a aba que ele vê ganha o ícone `smartphone` em Acento à esquerda do "x" (no lugar dele em `never`, sem se mover no `hover`) e, na fixada, um ponto 6×6 em Acento no canto inferior direito (§2.5 item 4, §2.5.1). Zero valor novo. Implementado no mesmo dia; **aval visual pendente** | [ADR-0112](../adr/0112-indicador-de-aba-vista-pelo-celular.md), fora de fase |
| Botão de excluir do popover de sessões e botão de fechar do aviso com o fundo revelado num quadrado de 17 | **Quadrado de 24** (`close_hover_size`, o do botão de fechar da aba), com o respiro em volta do `X`, de mesmo centro (§2.14, §2.22). Pedido do dono do produto | fora de fase |
| Os campos de texto não tinham menu de clique direito, e a §2.16 prevê chip de tecla nos itens | **2026-11-25, decidido pelo dono:** todo campo de texto ganha o menu do campo (§2.16) — Recortar, Copiar, Colar, divisor, Selecionar tudo —, **sem chip de tecla**, como o menu do terminal, com o divisor do menu de perfis. Zero valor novo. **Aval visual pendente** | [ADR-0115](../adr/0115-copiar-recortar-e-colar-nos-campos-de-texto.md), fora de fase |

**Nada nesta seção é pendência.** Ela era, até o [ADR-0028](../adr/0028-o-binario-como-referencia-visual.md), uma lista de dívida a cobrar no critério de saída da F4 — *"o binário com a config padrão bate com o mockup"*. Esse critério inverteu: **a configuração padrão reproduz o binário**, e as seções 1 e 2 já foram reescritas para descrever o que ele desenha.

Das quatro linhas que eram dívida de primitiva, duas foram **implementadas na F4 etapa 6** (hover por brilho e sombra nos cinco widgets e no fantasma de arraste) e duas foram **fechadas como decisão de não fazer** (corpo de aviso em três linhas, auto-scroll por intervalo). Essas duas eram a lista exaustiva do que ainda mudava de pixel no v1 ([ADR-0032](../adr/0032-interface-do-v1-fechada.md) §2); com as duas implementadas, mexer em qualquer coisa descrita nas seções 1 e 2 exige ADR novo e aval do dono do produto.
