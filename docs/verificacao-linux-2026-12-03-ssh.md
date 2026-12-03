# Verificação do SSH no Linux — 2026-12-03 (item 4g)

Continuação de [verificacao-linux-2026-12-03.md](verificacao-linux-2026-12-03.md). Aqui estão a evidência do caminho **keyboard-interactive** do cliente SSH embutido contra servidores que só oferecem esse método, e a do **segredo com o Secret Service lento**, com o atraso real do app separado do que é do ambiente de teste.

**Máquina:** a mesma das rodadas anteriores (Debian 13, i7-4700MQ, Haswell, 8 threads, Intel HD 4600). **Todo tempo abaixo é relativo a ela.**

## Como foi montado

- **Sessão gráfica e cofre:** o `kwin_wayland --virtual` próprio (1600×900), em D-Bus de sessão próprio, com o `gnome-keyring-daemon` próprio (PID 244000, subido por esta verificação) como Secret Service. `HOME`, `XDG_DATA_HOME`, `PORECATU_CONFIG` e `PORECATU_SESSION` de rascunho; `SSH_AUTH_SOCK` desligado; `~/.ssh` de rascunho. A sessão do dono, o keyring dela e o `~/.ssh` real não foram tocados.
- **Binário:** `--release` **sem instrumentação**, num `CARGO_TARGET_DIR` separado, do `HEAD` (`de7b627`, com o conserto do `winit`).
- **Servidor descartável:** o servidor SSH em processo do próprio `porecatu-ssh` (`ShellServer`, lado servidor do `russh`, em `src/tests.rs`), posto numa porta fixa de loopback por um teste `#[ignore]` **temporário, nunca commitado**, num worktree de rascunho. Oferece **só** `keyboard-interactive` (conferido com o `ssh` do OpenSSH: `Authentications that can continue: keyboard-interactive`), guarda a chave de host em arquivo para a queda e a volta terem a mesma identidade, e tem contadores (`kbd_starts`, `kbd_answers`, `auths`, `shells`) e um atraso configurável da resposta. Código e código de acesso (`test-code-4242`) **inventados e descartáveis**.
- **O `sshd` do sistema, sem root:** tentei antes, como o enunciado manda. Um `sshd` sem privilégio **sobe** em porta alta (`127.0.0.1:2398`, chave de host e config de rascunho, `AuthenticationMethods keyboard-interactive`, `UsePAM yes`) e **oferece só keyboard-interactive**; mas a autenticação vai ao PAM do serviço `sshd` do sistema e só aceitaria a senha real do usuário, que **não usei**. Serviu para uma coisa: ver o app contra o OpenSSH de verdade e uma recusa (ver abaixo). Não serve para o caminho de sucesso.
- **Secret Service lento:** não há um serviço falso. O atraso é do **keyring de verdade**, com `SIGSTOP` (as chamadas D-Bus ficam presas) e `SIGCONT` depois de N segundos: o cliente vê uma resposta que levou N segundos. Só o PID registrado (conferido pela linha de comando e pelo `DBUS_SESSION_BUS_ADDRESS` de `/proc/PID/environ`), e o script **sempre** retoma o keyring, com erro ou sem (`ps` confirmou `SLl` no fim). É um modelo do atraso, **não** de outra implementação de Secret Service.

**Capturas e logs** (não versionados): `/tmp/claude-1000/s/647615924515/scratchpad/ssh/shots/` (os `c-*`, `m-*` e `*-crop` são recortes) e `/tmp/claude-1000/s/647615924515/scratchpad/ssh/out/` (`slow-results.jsonl` tem os casos B). Os nomes da coluna "Evidência" são relativos a essas pastas.

## Resultado

| # | O que | Resultado | Evidência |
|---|---|---|---|
| A1 | Diálogo de host desconhecido com a impressão digital igual à do `ssh-keygen -lf` | **Passou** (`SHA256:cp8af/0KKK…` nos dois); depois de "Trust and connect", `known_hosts` de rascunho com **só** a linha `[127.0.0.1]:2299 ssh-ed25519 …`, arquivo 0600 em pasta 0700 | `ssh/shots/01-start.png` |
| A2 | Diálogo de segredo com campo mascarado, só keyboard-interactive | **Passou**: "Password for tester@127.0.0.1", 12 pontos para 12 caracteres digitados. **O app não mostra o prompt do servidor** ("Password: "), mostra o texto do catálogo | `02-secret-dialog.png`, `03-crop.png` |
| A3 | Código errado com "Remember" ligado | **Passou**: "The server refused the password." (vermelho), o diálogo volta com o campo vazio e o "Remember" **desligado**; **nada gravado** no cofre | `04-crop.png`; `secret-tool search` só com as três entradas do acesso remoto |
| A4 | Código certo com "Remember" ligado | **Passou**: a sessão abre (o servidor de eco devolve o que se digita), `auths=1`, `shells=1`; a entrada `password:tester@127.0.0.1:2299` (serviço `porecatu-ssh`) só existe **depois** de aceito | `05-crop.png` |
| A5 | Reconexão automática (servidor cai e volta, mesma chave de host) | **Passou**: tentativas "3 de 5 em 4 s", "4 de 5 em 8 s"; com o servidor de volta o app reconectou **sozinho, sem perguntar a senha** (usou a gravada), com o aviso "the remote process of the lost session was not resumed: this is a new shell" | `06-crop.png`, `06b-crop.png`, `07-crop.png` |
| A6 | Desistência e **"Reconnect now"** manual | **Passou**: com o servidor fora por ≈70 s, "gave up after 5 attempts"; com o servidor de volta, o botão reconectou | `08-crop.png`, `09-crop.png` |
| A7 | **Dois campos** ocultos | **Passou como esperado**: "127.0.0.1 asked for an authentication method this app does not support", sem diálogo de senha; a entrada gravada **não** foi apagada (1 entrada `password` antes e depois). A mensagem é correta, mas **genérica**: não diz que o problema são dois campos | `10-crop.png` |
| A8 | **Segundo fator** (a senha, depois "Verification code") | **Passou como esperado**: o servidor registrou 1 início e 1 resposta (a senha gravada), depois pediu o código; o app parou com a mesma mensagem genérica de método sem suporte, a entrada ficou | `11c-crop.png`; contadores `kbd_starts=1 kbd_answers=1 auths=0` |
| A9 | Contra o **OpenSSH de verdade** (`sshd` sem root, só keyboard-interactive via PAM) | **Passou** no que se pode ver sem credencial real: diálogo de host com a impressão digital igual à de `ssh-keygen -lf`; um código **inventado** foi recusado (`Failed keyboard-interactive/pam` no log do `sshd`) e o app mostrou "The server refused the password." | `m-sshd.png` |
| A10 | **Sem Secret Service** no D-Bus (bus sem diretório de serviços, `busctl list | grep -ci secrets` = 0) | **Passou**: o diálogo de senha aparece, o "Remember" fica **desabilitado** e o texto diz "The system keychain is not available."; digitar o código conecta (`auths=1`) e nada é gravado | `20-crop.png`, `21-crop.png` |
| B1 | Atraso do cofre **ao ler** o segredo para conectar (N = 0, 1, 5, 30 s) | **Passou** (ver tabela abaixo): o app espera o cofre responder e conecta logo depois; não desiste nem dá erro em 30 s | `ssh/out/slow-results.jsonl` |
| B2 | Atraso do cofre **ao gravar** depois do aceite (N = 5, 30 s) | **Observação**: a sessão só abre depois que a gravação termina (ver abaixo) | idem |
| B3 | Atraso do cofre **ao apagar** depois da recusa (N = 5 s) | **Passou**: a entrada errada foi apagada e o diálogo "The server refused the password." voltou depois do atraso; a interface ficou livre | `m-delete-5.png` |
| B4 | A interface responde durante a espera | **Passou**: a thread principal ficou em `epoll_wait` (parada, livre) enquanto a leitura esperava numa thread de bloqueio (`blocking-1`); com o cofre ainda preso, a tela de configurações abriu (2 janelas no KWin) | `m-ui-25.png`; `threads_during_stall` |
| B5 | Fechar a janela com a leitura presa | **Passou**: o app saiu 2,45 s depois do clique em "Close window" (com uma captura de tela no meio, então não é o tempo mínimo), **com o cofre ainda preso** (faltavam ≈15 s), e o servidor nunca viu a conexão | `quit-25` |

### B1 e B2: tempos (relativos a esta máquina)

| Caminho | Atraso do cofre | Medido | Leitura |
|---|---|---|---|
| ler (conectar) | 0 s | shell aberto 1,26 s depois de lançar o app | **piso**: início do app mais conexão |
| ler | 1 s | 1,26 s | o app só lê o cofre depois de ≈1,2 s; o atraso já tinha acabado, **não mexeu** |
| ler | 5 s | 5,28 s | atraso + ≈0,3 s |
| ler | 30 s | 30,06 s | atraso + ≈0,06 s; **sem erro nem prazo** |
| gravar (depois do aceite) | 5 s | shell aberto 5,19 s depois do Enter | atraso + ≈0,2 s |
| gravar | 30 s | 30,26 s | atraso + ≈0,3 s |

**O que é do app e o que é do ambiente.** O atraso é inteiro do cofre (o `SIGSTOP`), e o app o repassa **sem teto**: leitura e gravação rodam em `spawn_blocking` e a conexão espera por elas, como o [ADR-0073](adr/0073-credenciais-no-cofre-do-sistema.md) diz ("a conexão calcula o seu dentro da tarefa SSH, onde pode esperar"). O `within_budget` (15 s) cobre só o TCP e a troca de chaves (`client::connect`, `task.rs`), **não** a autenticação, então um cofre que demora mais que 15 s não vira `Timeout`. O "a interface continua livre" vale: a thread principal não espera nada. A ativação de ≈25 s do `org.freedesktop.secrets` num D-Bus privado com o socket do `gnome-keyring` **não foi reproduzida**: o serviço já era dono do nome, então não houve ativação. O caso "sem serviço" foi o do bus sem diretório de serviços (A10), em que o diálogo apareceu sem espera visível.

**Observação para o dono (não mudei código):** com a gravação presa, o **servidor já autenticou** (`auths=1`) e mesmo assim o shell só abre quando o cofre responde (5,19 s e 30,26 s). Um cofre travado de vez deixaria a aba em "connecting" até o usuário fechar, com a senha já aceita. O ADR-0073 admite que a conexão espere, mas não diz que a **gravação** deva segurar a sessão; se isso não é o desejado, o conserto é gravar sem esperar (ou com teto curto) depois de aceito. É decisão de produto, não defeito provado.

## Outras observações

- O aviso "connecting to 127.0.0.1…" **some com o primeiro clique em qualquer lugar da janela**, e esse clique é consumido (um clique no "+" ou no botão de fechar não faz o que diz; foi preciso um segundo). A conexão **continua** (provado: conectou depois). Pode ser o comportamento de todo aviso do app; não investiguei.
- A recusa de keyboard-interactive diz "The server refused the **password**", e a falta de suporte diz "an authentication method this app does not support". Corretas, mas nenhuma cita keyboard-interactive, dois campos ou segundo fator.
- Fechar a janela de uma aba SSH ainda conectando pergunta "This window has a program running in the foreground".

## Primeiras tentativas descartadas

As duas primeiras rodadas de B1 com 1 s e 5 s não conectaram: a sessão restaurada de uma execução anterior deixa a aba **dormente** ("Enter to connect to lab-kbd"), e o roteiro esperava a conexão no lançamento. Eram falha do roteiro, não do app; o roteiro passou a apagar a sessão antes de cada caso e as medidas acima são da repetição.

## O que ficou sem verificar

- Sucesso de keyboard-interactive contra o **OpenSSH real** (precisa de credencial real; o PAM de rascunho sem root não existe).
- Campo **visível** (`Kbd::OneVisible`): o servidor de rascunho suporta, mas não rodei.
- Dois campos: só conferi a mensagem e a entrada preservada, **sem** os contadores do servidor (o contador entrou depois).
- Cofre **travado de vez** (sem `SIGCONT`): só vi que fechar a janela sai; não medi o que o `Drop` do tab faz com a leitura pendente além do processo sair.
- Gravação lenta com o cofre indisponível por meio de outra implementação de Secret Service (KWallet, `kwalletd` com a ponte): só o `gnome-keyring`.
- macOS e Windows; agente do OpenSSH e chave com passphrase (cobertos por outra rodada).

## Desvios de processo

Os arquivos de rascunho (servidor, roteiros, `launch-app.sh`) foram escritos com `Write`/`Edit`; alguns ajustes dos roteiros foram feitos com um `python` curto em vez de `Edit`. Nada disso entra no repositório. A edição de documentos do repositório que passou por `python` (roadmap e relatório de 2026-12-03, na rodada do 4h) foi relida com `git diff`.
