# ADR-0131 — Importar do `~/.ssh/config` lendo `Match`: critérios decididos pelo leitor, os demais desabilitam o bloco

**Status:** Aceito — implementado; verificado só por teste automatizado (o importador não foi visto ao vivo com um `Match` real); aval visual do dono **pendente** para a frase e o motivo novos
**Data:** 2026-12-15
**Relacionados:** [ADR-0072](0072-cliente-ssh-embutido.md) §6, [ADR-0075](0075-superficies-de-ui-do-ssh.md) §7, [ADR-0056](0056-catalogo-de-textos-da-interface.md), [PRD-020](../prd/prd-020-conexoes-ssh.md) RF-20.5 a RF-20.7
**Supersedes:** [ADR-0075](0075-superficies-de-ui-do-ssh.md) §7 (**parcial**: só a regra de que um arquivo com `Match` é recusado inteiro, e a escolha de `ssh2-config` 0.9.0)

## Contexto

O [ADR-0075](0075-superficies-de-ui-do-ssh.md) §7 fez o importador do `~/.ssh/config` recusar o arquivo inteiro quando há `Match`, porque o `ssh2-config` 0.9.0 não o suportava: no modo padrão ele falhava com `unknown field: Match`, e com `ALLOW_UNKNOWN_FIELDS` fundia as diretivas do `Match` no bloco `Host` de cima (um `HostName` sob `Match` trocava o do `Host`). O limite foi assumido como "um `~/.ssh/config` real com `Match` fica sem importação", com impacto baixo porque importar é opcional.

O `ssh2-config` 0.10.0 (Dependabot) lê `Match` como bloco próprio, sem vazar para o `Host` de cima, e avalia `all`, `host`, `originalhost`, `user`, `localuser`, `canonical` e `final` como o OpenSSH. Os critérios `exec`, `localnetwork`, `tagged`, `command`, `version` e `sessiontype` ele não decide: pergunta a um *hook* (`SshConfig::match_hook`); sem hook, ou com resposta `None`, **o bloco inteiro não se aplica**. A 0.10.0 também remove `ParseRule::ALLOW_UNSUPPORTED_FIELDS` e `SshParserError::UnsupportedField` (diretiva suportada só como texto passa a ter campo tipado, e as obsoletas ou ignoradas caem em `unsupported_fields` sem erro) e faz qualquer valor inválido falhar o parse. Manter o `=0.9.0` deixaria o crate sem correções do parser; migrar obriga a decidir o que fazer com os critérios que o leitor não decide.

## Decisão

1. **`ssh2-config` sobe para `=0.10.0`** e o leitor passa a usar `ParseRule::STRICT`. `Match` deixa de recusar o arquivo.
2. **O candidato é resolvido por consulta, como o `ssh` faz:** `HostQuery::new(alias)` com o usuário local (`local_user`) quando se conhece, e sem usuário remoto de linha de comando. Valem então `Match host`, `originalhost`, `user` (o `User` obtido até ali), `localuser`, `all`, `canonical` e `final`. Um bloco `Match` nunca vira candidato (não tem nome concreto de `Host`) e nada do que está sob ele aparece em outro lugar além dos valores resolvidos do `Host` que ele alcança.
3. **Os seis critérios que o leitor não decide nunca são executados nem avaliados.** O hook devolve sempre `None` e levanta uma flag. Se a flag subiu durante a consulta de um alias, **aquele candidato** aparece desabilitado com o motivo novo `SshImportUnsupported::MatchCriterion`, e não com valores que o `ssh` real talvez não usasse. O hook só é chamado quando os critérios anteriores do mesmo bloco já passaram, então um `Match originalhost web exec "…"` desabilita `web` e deixa `db` importável. **`Match exec` jamais roda comando**: importar não executa nada do arquivo.
4. **O motivo `MatchCriterion` vem antes de todos os outros** na ordem de "um motivo por bloco", porque os valores do bloco não são confiáveis (um `ProxyJump` ou `Port` podem vir do `Match` que não foi avaliado).
5. **Arquivo ainda recusado:** linha `Match` malformada (critério sem argumento, `all` fora de lugar, critério desconhecido, lista de `localnetwork` inválida — `SshConfigImportErrorKind::Match`, **sem número de linha**, o leitor não o informa), diretiva desconhecida (`UnknownDirective`, com a linha), valor inválido de qualquer opção, `Include` com laço ou glob ruim. Um `Match` sem critério nenhum chega como argumento ausente genérico e cai em `InvalidValue`.
6. **Interface:** a frase `import_refused_match` passa a dizer que a linha `Match` está malformada; o motivo novo `import_reason_match_criterion` lista os seis critérios. Ambos nos cinco idiomas, no catálogo ([ADR-0056](0056-catalogo-de-textos-da-interface.md)). Nenhum valor visual novo.
7. **Detecção de diretivas não suportadas pelo cliente** passa a usar os campos tipados (`proxy_command`, `local_forward`, `dynamic_forward`) em vez de `unsupported_fields`; a ordem do [ADR-0075](0075-superficies-de-ui-do-ssh.md) continua a mesma, com `MatchCriterion` à frente.

## Alternativas consideradas

- **Ficar em `ssh2-config` 0.9.x** e pedir ao Dependabot que ignore a 0.10. Custo baixo, mas o crate fica congelado e o `~/.ssh/config` com `Match` (comum em arquivo corporativo) continua sem importação. Recusada: a 0.10 faz o trabalho difícil, o que falta é só a política.
- **Hook que avalia `exec`.** Recusada por segurança: importar executaria comandos arbitrários do arquivo.
- **Hook que responde `Some(false)` aos critérios indecidíveis.** Recusada: `Match !exec foo` passaria a valer, e o candidato apareceria com valores errados sem aviso.
- **Recusar o arquivo inteiro ao primeiro critério indecidível.** Recusada: um `Match exec` para um único host inutilizaria todos os outros blocos.
- **Ignorar o bloco com critério indecidível** (o comportamento do hook sem a flag). Recusada: o candidato apareceria importável com valores que talvez não sejam os do `ssh`.

## Consequências

- Um `~/.ssh/config` com `Match` determinístico importa, com os valores que o OpenSSH daria sem linha de comando.
- Um `Match` com critério indecidível só desabilita os hosts que ele alcança, com o motivo na própria linha.
- `Match user` usa o `User` do arquivo, não o que o usuário escolher depois no perfil; como o perfil importado é uma **cópia** (RF-20.6), o valor resolvido fica gravado, mesmo que a condição original dependa do contexto. É a mesma ressalva do `Host *`.
- Valor inválido em **qualquer** opção, inclusive uma que o Porecatu não usa, recusa o arquivo (a 0.10 não oferece modo tolerante). Aparece como `InvalidValue`, sem linha.
- A linha do arquivo recusado por `Match` malformado não é informada.
- Dívida: nenhum `~/.ssh/config` real com `Match` foi aberto na tela; só teste automatizado (`crates/porecatu-config/tests/ssh_import.rs`, `settings/content.rs`).
