# ADR-0132 — Dispensar o aviso do código de saída fecha o painel morto

**Status:** Aceito — verificado só por teste automatizado (a ação, o retarget e a decisão de qual painel fecha; a ligação ao diálogo não foi vista ao vivo)
**Data:** 2026-12-21
**Relacionados:** [ADR-0017](0017-ciclo-de-vida-da-aba.md) §6, [ADR-0053](0053-paineis-divididos.md) §10, [ADR-0077](0077-avisos-do-app-em-dialogo-modal.md), [ADR-0086](0086-abas-fixadas-modelo-arquivo-e-ciclo-de-vida.md) §7, [PRD-001](../prd/prd-001-abas.md) RF-1.3, [PRD-006](../prd/prd-006-paineis-divididos.md) RF-6.11
**Supersedes:** [ADR-0017](0017-ciclo-de-vida-da-aba.md) §6 (**parcial**: só a frase "a aba fica aberta, `Exited`, **até o usuário a fechar**", para o caso do processo local que sai com código diferente de zero)

## Contexto

O RF-1.3 manda manter aberta a aba cujo processo sai com código diferente de zero, "exibindo o código de saída, até que o usuário a feche", porque fechá-la esconderia o erro justamente quando ele importa. Com o [ADR-0077](0077-avisos-do-app-em-dialogo-modal.md) o código de saída deixou de ser uma nota no grid e virou um **diálogo modal** que o usuário precisa dispensar. O motivo do RF-1.3 passou a estar satisfeito pelo diálogo, e a aba morta que sobra depois dele não faz nada: sem PTY, sem input, e o usuário tem de fechá-la à mão num segundo gesto. O mesmo vale para um painel de uma aba dividida (RF-6.11).

## Decisão

1. **Dispensar o aviso do código de saída fecha o painel que morreu.** "Dispensar" é todo caminho que fecha o diálogo sem confirmar: `Esc`, o botão de fechar (por clique ou `Enter`) e o clique fora. O diálogo guarda a ação em `ConfirmDialog::dismiss_action` (`DialogAction::CloseExited(tab, pane)`), e `dismiss_dialog` a devolve ao chamador, que a executa como qualquer ação de diálogo. O aviso continua sendo mostrado quando o usuário chega ao painel, como antes; até lá, o painel fica `Exited`.
2. **Qual painel e o que fecha é a regra do código zero**, na mesma função, `pinned::exit_disposition(true, …)`: um painel que **não** é o último fecha só ele (o espaço volta aos vizinhos); o **último** fecha a aba (e a janela, se era a última aba); o último painel de uma aba **fixada** continua `Exited` ([ADR-0086](0086-abas-fixadas-modelo-arquivo-e-ciclo-de-vida.md) §7, RF-21.24). Nada acontece se o painel já saiu da árvore ou deixou de estar `Exited`.
3. **A ação viaja com o aviso:** `retarget_tab` reescreve o `TabId` de `dismiss_action`, de modo que um aviso pendente de uma aba que mudou de janela ([ADR-0090](0090-transferencia-de-abas-entre-janelas.md) §3) fecha o painel certo.
4. **Fora desta decisão, e inalterados:** os avisos de conexão SSH (queda, falha, reconexão, "Enter para conectar") — o painel precisa ficar `Exited` para o `ssh.reconnect` agir —, o `exit` com código zero (já fechava) e a aba fixada. O caso de um shell remoto que sai com código diferente de zero, sem nota de conexão, usa o mesmo aviso do processo local e portanto também fecha o painel.

## Alternativas consideradas

- **Manter a aba `Exited` e fechá-la com um botão "Fechar aba" no aviso.** Recusada: o usuário continuaria a precisar de um gesto a mais para um estado que ele já viu e dispensou, e o aviso só informa (não tem botão de confirmar).
- **Fechar o painel assim que o aviso abre**, sem esperar a dispensa. Recusada: o erro sumiria da vista antes de ser lido, o oposto do que o RF-1.3 protege.
- **Fechar só a aba, deixando o painel dividido como está.** Recusada: o defeito é o mesmo num painel dividido (RF-6.11), e o painel morto não pode ficar ocupando o espaço dos vizinhos.

## Consequências

### Positivas

- Não sobra aba nem painel morto depois de o usuário ter lido o código de saída.
- Uma só regra de "o que o fim de um processo faz" (`exit_disposition`), sem uma segunda lista de exceções.

### Negativas

- **O scrollback do processo que falhou deixa de ser lido depois de dispensar o aviso**: a aba `Exited` ainda aceitaria rolagem e cópia (ADR-0017 §6), e agora some junto com o painel. Quem quiser ler a saída antes de dispensar não consegue rolar — o diálogo é modal. Dívida assumida; se incomodar, a saída é um aviso que não bloqueia a rolagem ou um botão "Manter aberto", decisão para um ADR futuro.

### Riscos e mitigação

| Risco | Prob. | Impacto | Mitigação |
|---|---|---|---|
| Uma saída de dispensa nova esquecer de devolver a ação (o painel não fecha) | Baixa | Baixo | `dismiss_dialog` é o único caminho que fecha sem confirmar e o devolve; o tipo de retorno (`Option<DialogAction>`) obriga o chamador a decidir |
| Fechar o painel errado depois de uma transferência | Baixa | Médio | `retarget_tab` cobre `dismiss_action`; teste em `dialog.rs` |
