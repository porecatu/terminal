# ADR-0128 — Grupo colapsado: um ícone de monitor por aba, no lugar do ponto

**Status:** Aceito — implementado; verificado só por teste automatizado; aval visual do dono **pendente**
**Data:** 2026-12-11
**Relacionados:** [ADR-0024](0024-face-de-icones.md), [ADR-0084](0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md), [ADR-0085](0085-ponto-por-aba-no-grupo-colapsado-e-margem-do-x.md), [ADR-0112](0112-indicador-de-aba-vista-pelo-celular.md), [PRD-002](../prd/prd-002-grupos-de-abas.md) RF-2.13 e RF-2.16
**Supersedes:** [ADR-0084](0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md) §1 (**parcial**: o ponto de 6×6 por aba do grupo colapsado vira um ícone) e [ADR-0085](0085-ponto-por-aba-no-grupo-colapsado-e-margem-do-x.md) §1 (**parcial**: a cor do indicador passa a ser a do ícone `monitor-dot`)

> **Revisão parcial ([ADR-0129](0129-icone-da-aba-colapsada-como-botao.md)):** a caixa do ícone passa a ser um botão quadrado de 30px que ativa a aba e expande o grupo; o clique deixa de ser o da pílula, e a pílula fica mais larga, sem gap entre os botões e com só 2px à direita do último.

## Contexto

O grupo colapsado mostra, à direita do nome, um ponto de 6×6 por aba escondida, na cor do nome ou, com atividade ou campainha pendente, na cor do indicador. O ponto diz quantas abas há e se alguma tem novidade, mas não diz se um celular do acesso remoto está vendo alguma delas — coisa que a aba expandida já mostra ([ADR-0112](0112-indicador-de-aba-vista-pelo-celular.md)) e que o grupo colapsado escondia.

## Decisão

**Cada aba do grupo colapsado é um ícone da face Lucide ([ADR-0024](0024-face-de-icones.md)), escolhido por prioridade:**

| Estado da aba | Ícone | Cor |
|---|---|---|
| Algum celular a vê (`view-tab`) | `monitor-smartphone` | o Acento do botão de aparelhos conectados (`dialog_focus_ring`, o azul claro) |
| Atividade ou campainha pendente | `monitor-dot` | a do indicador (`activity_indicator`, `bell_indicator`) |
| Nenhum dos dois | `monitor` | a do nome |

- **O celular vence o indicador**, como o pedido do dono: com atividade e celular ao mesmo tempo, o ícone é `monitor-smartphone`. Dentro do indicador, campainha continua vencendo atividade (ADR-0085), e a aba `Exited` continua sem indicador.
- "Vista pelo celular" é o mesmo conjunto do ADR-0112 (`WindowState::remote_viewers`, via `tab_bar::layout_viewed`); um aparelho pareado que não está vendo a aba não conta.
- **Largura estável.** Cada ícone ocupa uma caixa (`tab_bar::collapsed_icon_slot`) com a largura do maior dos três desenhos (`icon::WIDEST_COLLAPSED_TAB_INK_EM`), `tab_gap` entre as caixas e a altura da pílula, onde o ícone é centrado. A pílula não muda de largura quando uma aba troca de ícone (mesma lição de `WIDEST_CARET_INK_EM`). Continuam os 8px (`COLLAPSED_ICONS_GAP`, antes `COLLAPSED_DOTS_GAP`) até o nome e até a borda da pílula.
- **Tamanho:** a em é `icon_em_size × ZONE_ICON_SCALE` (16px no padrão), a mesma do ícone de "vista no celular" da aba expandida (`tab_bar::collapsed_icon_em`). Nenhum valor novo de aparência, sem chave TOML.
- **Um desvio de centragem:** o desenho de `monitor-smartphone` não é centrado na em, como os demais ícones da face; fica 0.0425 em abaixo. `icon::MONITOR_SMARTPHONE_DROP_EM` sobe a origem para compensar, e o teste de tinta de `text_measurer.rs` o aceita só para esse ícone.
- A chave `[appearance.groups] collapsed_indicator_size` continua: é o ponto de atividade da aba expandida (`indicator_dot_size`). Só o grupo colapsado deixa de usá-la.
- **Tooltip com o título da aba** (`tooltip::collapsed_icon_target`): o ícone é tudo o que resta de uma aba escondida, então o tooltip aparece **sempre**, truncado ou não, ancorado na caixa do ícone, pelo mesmo `HoverKey::Tab` e atraso de 600ms das demais. Não entra no hit test: o clique continua sendo o da pílula. Sem nó de acessibilidade e sem animação: o ponto também não tinha.

## Alternativas consideradas

### Manter o ponto e só somar o ícone do celular

Recusada pelo dono: um ícone por aba, em vez do ponto.

## Consequências

- A pílula colapsada fica mais larga por aba: ~14,7px de caixa mais 4px de gap, contra 6px mais 4px do ponto.
- O grupo colapsado passa a mostrar quem está sendo visto no celular, sem expandir.
- A especificação visual (§2.4, §4.4) e o `CHANGELOG.md` registram a troca. Aval visual do dono pendente.
