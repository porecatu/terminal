# ADR-0129 — Grupo colapsado: o ícone de cada aba é um botão quadrado que expande o grupo e ativa a aba

**Status:** Aceito — implementado; verificado só por teste automatizado; aval visual do dono **pendente**
**Data:** 2026-12-11
**Relacionados:** [ADR-0128](0128-icone-por-aba-no-grupo-colapsado.md), [ADR-0084](0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md), [PRD-002](../prd/prd-002-grupos-de-abas.md) RF-2.3 e RF-2.17
**Supersedes:** [ADR-0128](0128-icone-por-aba-no-grupo-colapsado.md) (**parcial**: a caixa do ícone, "não entra no hit test" e a largura da pílula)

## Contexto

O ADR-0128 deu um ícone a cada aba escondida na pílula do grupo colapsado, mas o clique nele era o da pílula (alterna o colapso). O ícone é tudo o que resta da aba: o dono pediu que ele se comporte como o "+" do grupo, um botão, e que clicar nele leve direto à aba.

## Decisão

1. **Cada ícone é um botão quadrado** de `right_zone_button_size` (30px), o lado do "+" do grupo, **sem gap entre eles** (encostados) e centrado na vertical da pílula (`tab_bar::collapsed_icon_box`). Hover e pressionado pintam o fundo dos botões de janela (`zone_button_background`) num `RoundedQuad` de raio `tab_corner_radius`, igual ao "+" (`paint_zone_icon_button`). O ícone continua na em de 16px, centrado no quadrado, com as mesmas cores e prioridades do ADR-0128.
2. **O clique é do botão.** Novo alvo `TabBarHit::CollapsedTab(TabId)`, resolvido em `tab_bar::hit_test` **antes** da pílula, que o contém, pelas caixas guardadas em `GroupPillRect::icon_rects`. O press só arma (`pressed_bar_button`), como o "x" e o "+"; o release sobre o mesmo botão faz o clique de aba da barra (`activate_tab_by_click`): limpa a seleção, ativa a aba — o que **expande o grupo** (RF-2.17) —, segue o título da janela e rola a trilha até ela. Quem solta fora do botão não faz nada.
3. **Não é alça de arraste**, ao contrário do resto da pílula: o press num botão não arma `Drag::GroupPressed`. O arraste do grupo continua pelo nome e pelo resto da pílula.
4. **Clique direito** num botão abre o **menu de contexto do grupo**, o mesmo da pílula: a aba escondida não tem menu próprio (renomear e fechar pedem a aba à vista).
5. **A pílula fica mais larga**: cada aba ocupa 30px, contra ≈ 14,7px mais `tab_gap` antes. Continuam 8px do nome ao primeiro botão (`COLLAPSED_ICONS_GAP`); **à direita do último botão a folga é `tab_gap / 2` (2px)**, bem menor que o padding direito de antes (9px), porque os botões já trazem o respiro dentro do quadrado. A largura não muda quando uma aba troca de ícone.
6. O tooltip com o título da aba (ADR-0128) continua, ancorado agora no quadrado. Sem nó de acessibilidade, como o ícone já não tinha. Zero chave de TOML nova.

## Alternativas consideradas

### Botão estreito, da largura do desenho

Recusada: o dono pediu quadrado, "como o botão de nova aba do grupo", que é também o que dá alvo de clique decente.

## Consequências

- Clicar numa aba escondida é um gesto só, sem expandir o grupo antes.
- O grupo colapsado com muitas abas fica bem mais largo e entra mais cedo em overflow da trilha.
- Aval visual do dono pendente (largura da pílula, hover sobre a cor cheia do grupo).
