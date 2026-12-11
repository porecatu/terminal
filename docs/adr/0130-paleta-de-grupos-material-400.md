# ADR-0130 — Paleta de grupos: dez cores, tom 400 do Material Design

**Status:** Aceito — implementado; verificado só por teste automatizado; aval visual do dono **pendente**
**Data:** 2026-12-11
**Relacionados:** [ADR-0020](0020-grupos-explicitos.md) §5, [ADR-0023](0023-editor-de-grupo.md), [ADR-0067](0067-temas-em-arquivos-proprios.md), [PRD-004](../prd/prd-004-aparencia-do-chrome.md) RF-4.18, [PRD-002](../prd/prd-002-grupos-de-abas.md) RF-2.4

## Contexto

A paleta de grupos tinha seis cores pastel inventadas (`#ef8a8a`, `#e0b060`, `#5ed3bc`, `#6fa8f5`, `#a68cf0`, `#86c56a`). O dono pediu dez cores e que elas sejam o tom **400** da paleta do Material Design.

## Decisão

1. **`GroupColor` tem dez variantes**, nesta ordem (a dos swatches e a da atribuição automática, ADR-0020 §5):

| # | Variante | Nome no TOML | Material 400 |
|---|---|---|---|
| 1 | `Red` | vermelho | `#ef5350` |
| 2 | `Orange` | laranja | `#ffa726` |
| 3 | `Yellow` | amarelo | `#ffee58` |
| 4 | `Green` | verde | `#66bb6a` |
| 5 | `Teal` | verde-azulado | `#26a69a` |
| 6 | `Cyan` | ciano | `#26c6da` |
| 7 | `Blue` | azul | `#42a5f5` |
| 8 | `Indigo` | indigo | `#5c6bc0` |
| 9 | `Purple` | roxo | `#ab47bc` |
| 10 | `Pink` | rosa | `#ec407a` |

2. **Os dois temas embutidos** (`thm_default.toml` e `thm_default_light.toml`) e o `Default` de `Groups` levam a mesma lista; o tom 400 é médio e serve nos dois fundos.
3. **A sessão guarda o nome da cor** (`"red"`, `"cyan"`…), então os seis nomes antigos continuam valendo: um grupo `cyan` salvo volta ciano, só que no tom novo. Nomes novos: `orange`, `teal`, `indigo`, `pink`.
4. **Tema do usuário com menos de dez entradas** (escrito para a paleta antiga) completa o que falta com a paleta padrão (`ResolvedPalette::from_config`), em vez de deixar swatch transparente.
5. **O editor de grupo mostra os dez numa fileira só.** Dez swatches de 28px com `gap: 8` e `padding: 14` pedem 380px: `[appearance.group_editor] width` sobe de 286 para **380**, e o layout o trata como **piso**, esticando o popover até a fileira caber (um `width = 286` antigo no `porecatu.toml` do usuário não quebra a fileira). Nenhum swatch muda de tamanho.
6. O protocolo do acesso remoto não muda: `theme.group_colors` é uma lista de comprimento livre (≥ 1) e a cor de `new-group`/`set-group-color` é um índice nela.
7. Nomes falados das quatro cores novas entram em `[color]` dos cinco `locales/`.

## Consequências

- Grupos antigos mudam de tom, não de matiz. A cor automática do primeiro grupo continua vermelha, mas a sequência seguinte é outra (laranja, amarelo, verde…).
- O texto da pílula sobre a cor cheia é `#12151a`: sobre `indigo`, `roxo` e `rosa` o contraste é menor (≈ 3,5:1) que sobre os pastéis antigos. Aval visual do dono pendente; trocar uma cor é uma linha no tema.
- A especificação visual (§1.6, §2.10) e o `CHANGELOG.md` registram a troca.
