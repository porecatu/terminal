# ADR-0127 — Botão do app ligado: borda preta de 1px no lugar da sombra interna

**Status:** Aceito — implementado; verificado só por teste automatizado; aval visual do dono **pendente**
**Data:** 2026-12-04
**Relacionados:** [ADR-0028](0028-o-binario-como-referencia-visual.md), [ADR-0079](0079-botao-de-menu-do-app.md), [ADR-0096](0096-anatomia-do-gerenciador-de-tarefas.md), [ADR-0097](0097-sombra-interna-do-botao-do-app-ligado.md), [PRD-024](../prd/prd-024-gerenciador-de-tarefas.md)
**Supersedes:** [ADR-0097](0097-sombra-interna-do-botao-do-app-ligado.md) (**inteiro**: a sombra interna deixa de existir) e [ADR-0096](0096-anatomia-do-gerenciador-de-tarefas.md) §6 item 2 (**parcial**: o "afundado" passa a ser uma borda, não uma sombra)

## Contexto

Com a escala do Windows em 125%, o canto arredondado da sombra interna do botão do app ligado aparecia quebrado. A sombra do [ADR-0097](0097-sombra-interna-do-botao-do-app-ligado.md) tinha três camadas, cada uma em três peças recortadas (anel no quadrado do canto, faixa de cima, faixa da esquerda), 27 primitivas no total. Em 125% o raio de 6px vira 7,5px físicos e as profundidades de 1, 2 e 3px viram 1,25, 2,5 e 3,75px. O render converte cada `PushClip` num scissor de pixels inteiros (truncando), mas o anel do `quad.wgsl` tem espessura fracionária e antisserrilhada. As peças deixam de se encontrar no mesmo pixel e aparecem costuras no arco. Consertar passaria por levar a escala da janela até o desenho da barra, que hoje não a conhece, ou por mudar o render para todos os recortes.

O dono preferiu trocar o efeito por um mais simples, em vez de calcular pixels quebrados por escala.

## Decisão

**O botão do app ligado é um único `RoundedQuad`: o fundo `pressed_background` fixo, com uma borda preta de 1px e alfa `.32`.** O ícone do app vem por cima, sem deslocamento. A borda é a do próprio quad, o anel por dentro do contorno do `quad.wgsl`, então acompanha o canto arredondado sem recorte e sem peça para alinhar.

- `chrome::ON_BUTTON_BORDER_WIDTH = 1.0` e `chrome::ON_BUTTON_BORDER_ALPHA = 0.32`: o alfa é o da camada mais externa da sombra anterior; nenhum valor novo de aparência. Sem chave TOML, pela mesma regra de `SHADOW_LAYERS`: é técnica de desenho, não valor de tema.
- Saem `chrome::push_inset_shadow`, `chrome::INSET_SHADOW_LAYERS` e os quatro testes de peças e alfas. São 2 primitivas (quad e ícone) em vez de 29.
- Em 125% a borda de 1px vira 1,25px físicos, só um pouco mais suave (o `quad.wgsl` a antisserrilha); não há costura, porque há uma peça só.
- Hover e clique com o modo ligado continuam **sem mudar o desenho**. Repouso, hover e pressionado com o modo desligado não mudam.
- `SHADOW_LAYERS` (a sombra externa) não muda.

## Alternativas consideradas

### Só o fundo pressionado, sem borda

Zero primitivas extras. Recusada pelo dono em favor da borda, que dá algum relevo ao estado ligado.

### Um indicador sob o ícone (barra ou ponto)

Recusada: é um elemento visual novo e pede um token de cor novo nos três lugares do `Config`.

### Consertar a sombra: escala até a barra, ou scissor arredondado no render

Recusada: mexe no caminho de todo recorte do render, ou na assinatura de `chrome::paint`, para um efeito que o dono aceitou trocar.

## Consequências

- Some a assimetria luz de cima e da esquerda do ADR-0097: a borda é simétrica nas quatro bordas. O ADR-0096 a recusara por poder ler como "borda escura, não botão apertado"; o fundo pressionado fixo carrega o "apertado", e a borda só o acentua.
- Aval visual do dono **pendente** (precisa ser visto em 100% e em 125%).

## Riscos e mitigação

| Risco | Probabilidade | Impacto | Mitigação |
|---|---|---|---|
| A borda simétrica ler como moldura e não como "apertado" | Média | Baixo | Aval em tela do dono; se faltar relevo, ADR novo |
