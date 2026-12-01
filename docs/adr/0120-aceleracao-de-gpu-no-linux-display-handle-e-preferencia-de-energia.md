# ADR-0120 — Aceleração de GPU no Linux: display handle na `Instance` e preferência de energia baixa

**Status:** Proposto — implementado; verificado ao vivo no Linux (X11, Intel Haswell, Mesa 25.0.7), em instância de teste isolada; aval do dono pendente
**Data:** 2026-11-30
**Relacionados:** [ADR-0001](0001-stack-de-gui.md), [ADR-0014](0014-superficie-de-aviso-e-dialogo.md), [ADR-0018](0018-composicao-de-frame.md), PRD-011 RF-11.26

## Contexto

Relato do dono em 2026-11-30: no Linux o Porecatu usa muita CPU para renderizar, como se não houvesse aceleração de GPU. A máquina é um notebook com Intel HD 4600 (Haswell, driver `i915`) e uma GTX 770M (`nouveau`), Debian 13, Mesa 25.0.7, X11 com glamor ativo na Intel. `/dev/dri` é acessível ao usuário, então não era permissão nem driver.

O processo vivo estava a ~200% de CPU, com oito threads `llvmpipe-N` ocupadas e `libvulkan_lvp.so` (Lavapipe, Vulkan por software) carregada, embora o `renderD129` da Intel estivesse aberto. Um programa isolado que só enumerava adaptadores mostrou o que o `wgpu` 30.0.1 enxerga nessa máquina:

| Backend | Tipo | Adaptador |
|---|---|---|
| Vulkan | `Cpu` | llvmpipe (LLVM 19.1.7) |
| Gl | `IntegratedGpu` | Mesa Intel HD Graphics 4600 (HSW GT2) |

O Vulkan nativo da Intel (`hasvk`) não aparece: o Mesa avisa "Haswell Vulkan support is incomplete" e o `wgpu` o descarta. O `nouveau` não tem Vulkan para Kepler. Com essa GPU, o único caminho de hardware é **GL pelo EGL**.

Duas falhas independentes, uma escondida atrás da outra, mantinham o Porecatu no Lavapipe (`crates/porecatu-render/src/gpu.rs`, `GpuContext::new_async`):

1. **O GL era incompatível com a janela.** O código criava a `Instance` com `wgpu::Instance::default()`, que no `wgpu` 30 é `InstanceDescriptor::new_without_display_handle()`. O `wgpu-hal` escolhe o display do EGL **na criação da instância**, a partir do display handle. Sem ele cai em `EGL_PLATFORM_SURFACELESS_MESA`, e uma surface de X11 não é apresentável nesse display: `gl not compatible with provided surface`. Medido: com o Lavapipe excluído (`VK_LOADER_DRIVERS_DISABLE=*lvp*`), o binário entrava em panic ("nenhum adapter wgpu, nem por hardware nem por fallback de software"), o que prova que nada além do Lavapipe apresentava na janela.
2. **A ordem dos adaptadores favorecia a CPU.** Mesmo com o display handle, `PowerPreference::None` (o default) não ordena os adaptadores no `wgpu-core`: vale a ordem dos backends, e o Vulkan vem antes do GL. O `llvmpipe` (Vulkan, `Cpu`) ganhava da Intel (GL, `IntegratedGpu`).

O aviso de "sem aceleração" do RF-11.26 não detectava nada disso por desenho: ele só olha se o adaptador escolhido é `Cpu` ou veio do fallback forçado, e aqui o `llvmpipe` é escolhido como adaptador comum.

## Decisão

Fora do Windows, duas mudanças em `GpuContext::new_async`. As duas valem juntas: a primeira sozinha ainda cai no Lavapipe, a segunda sozinha não acha o GL compatível.

1. **A `Instance` nasce com o display handle da janela.** `instance_descriptor` devolve `InstanceDescriptor::new_with_display_handle(...)`, com um newtype `DisplayOwner` que só delega `HasDisplayHandle` (o `wgpu` exige `Debug` do handle, e não se propaga esse bound a todo `W` que `GpuContext::new` aceita). O display do EGL passa a ser o de X11 ou de Wayland em uso, e o GL pode apresentar na janela.
2. **O `request_adapter` pede `PowerPreference::LowPower`.** `power_preference()` o devolve. O `wgpu-core` ordena então integrada, discreta, `Other`, virtual e, por último, CPU. Um terminal quer exatamente isso: GPU integrada antes da discreta, para não acordar uma GPU de alto consumo para desenhar texto.

Não muda:

- **O Windows.** `instance_descriptor` devolve `new_without_display_handle()` (o mesmo de `Instance::default()`) e `power_preference()` devolve `None`. É o caminho verificado ao vivo (o único, ver CLAUDE.md), e a mudança não o toca. O caminho de DX12 com `DxgiFromVisual` para janela transparente também segue como estava.
- **O fallback de software.** Sem nenhum adaptador de hardware compatível, a segunda tentativa com `force_fallback_adapter` e o aviso do RF-11.26 continuam como antes. Máquina sem GPU utilizável continua abrindo no Lavapipe.
- **O resto do render.** Pipelines, formatos de surface, `MemoryHints::MemoryUsage` e a escolha de `config.format` seguem iguais. `create_window_surface` reusa a mesma `Instance`, então janelas adicionais herdam o display certo.

## Alternativas consideradas

### Variáveis de ambiente no `.xinitrc` ou no `porecatu-i3` (`VK_LOADER_DRIVERS_DISABLE=*lvp*`, `WGPU_BACKEND=gl`)

Não resolve sozinha: sem o Lavapipe o binário entra em panic, porque o GL continua incompatível com a janela (falha 1). Além disso `WGPU_BACKEND` nem é lida por `Instance::default()` no `wgpu` 30. E contornaria o defeito na máquina do dono, não no produto: qualquer usuário de Linux com GPU só-GL ficaria igual.

### Enumerar os adaptadores e escolher à mão (`enumerate_adapters` + `is_surface_supported`, filtrando `Cpu`)

Foi o primeiro protótipo e funciona. Mais código próprio para fazer o que `LowPower` já faz, e duplica a ordem de preferência do `wgpu`. Fica como plano B se a ordenação do `wgpu` mudar numa versão futura (o `wgpu` é pinado, e subi-lo é tarefa própria).

### `PowerPreference::HighPerformance`

Poria a GPU discreta na frente. Num notebook híbrido isso acorda a GPU de alto consumo para um terminal e piora bateria e ruído, sem ganho que se note. A integrada basta.

### Aplicar também no Windows

O Windows é a única plataforma verificada ao vivo, e lá o `request_adapter` padrão já acha hardware. Mudar a escolha do adaptador em máquina híbrida do Windows (que passaria a preferir a integrada) é decisão própria, com medição, não um efeito colateral de um problema do Linux.

### Trocar o backend de GL para Vulkan na Intel Haswell

Não existe: o `hasvk` é rejeitado pelo `wgpu`, e o `nouveau` não cobre Kepler.

## Consequências

### Positivas

- No Linux com GPU que só fala GL (Intel Haswell e anteriores, entre outras), o render sai do Lavapipe e vai para a GPU. Medido em instância de teste isolada, com o binário real e a mesma sessão X11: **~5% de CPU contra ~200%**, sem nenhuma thread `llvmpipe`, com o `renderD129` da Intel aberto.
- O caso "sem Lavapipe instalado" deixa de dar panic.
- A mudança é pequena, local a `gpu.rs`, e não toca Windows nem o fallback.

### Negativas

- O GL pelo EGL é um caminho menos exercitado do `wgpu` do que Vulkan e DX12. Os shaders do projeto foram verificados ao vivo só em Vulkan/DX12 no Windows. Em GL, uma captura da janela mostra o chrome básico correto (quads arredondados com sombra, texto, ícones Lucide, cores e barra de status), mas o **blur do acrílico, a imagem de fundo e a janela transparente não foram exercitados** (ver "Riscos").
- A `Instance` agora guarda o display da primeira janela. Janela em outro display (outro servidor X) não é um cenário do produto.

### Riscos e mitigação

| Risco | Probabilidade | Impacto | Mitigação |
|---|---|---|---|
| Shader do projeto se comporta diferente em GL (blur do acrílico, imagem de fundo, antisserrilhado por SDF do `quad.wgsl`) | Média | Defeito visual só em Linux/GL | Aval visual do dono em Linux antes de passar de Proposto; dívida registrada no roadmap |
| `LowPower` escolhe a integrada onde a discreta era melhor | Baixa | Render um pouco mais lento em terminal com muito texto | Terminal é leve; se aparecer, expor `[render] power_preference` (ADR novo) |
| Subir o `wgpu` muda a ordenação de adaptadores | Baixa | Volta ao Lavapipe sem erro algum | Subir `wgpu` é tarefa própria (CLAUDE.md); conferir com o enumerador que o adaptador escolhido não é `Cpu` |
| Aviso do RF-11.26 não cobre "GPU presente mas não usada" | Média | O problema relatado passa batido de novo | Fora do escopo; ver "Pontos em aberto" |
| Sessão Wayland (nunca verificada) | Média | GL pode não apresentar | O display handle é o de Wayland; verificar ao vivo, junto com o clipboard no Wayland (CLAUDE.md) |

### Pontos em aberto

- Registrar no log (atrás de `PORECATU_TRACE`) o nome, o backend e o tipo do adaptador escolhido. Teria encurtado esta investigação de horas para um comando. Sem ADR: só uma linha de trace.
- Estender o aviso do RF-11.26 para o caso em que o adaptador escolhido é `Cpu` **e** existe um adaptador de hardware que não foi usado. Hoje o aviso só fala de "sem aceleração".

## Verificação

- Programa isolado (`wgpu =30.0.1`, `winit =0.30.13`, janela invisível): instância sem display handle, com Lavapipe excluído, falha com "gl not compatible with provided surface"; com display handle, o GL da Intel é compatível; com ambos os ajustes, escolhe a Intel (GL, `IntegratedGpu`), cria device, configura a surface e apresenta um frame.
- Binário real, `--release`, instância de teste com `PORECATU_CONFIG` e `PORECATU_SESSION` isolados e encerrada por `timeout` no filho direto: ~4–5% de CPU, 12 threads, nenhuma `llvmpipe`, `renderD129` aberto; e o mesmo com `VK_LOADER_DRIVERS_DISABLE=*lvp*`, que antes dava panic.
- `cargo fmt --all --check` e `cargo clippy -p porecatu-render --all-targets --all-features -- -D warnings` verdes. `cargo test -p porecatu-render`: 146 de 147 passam; o que falha (`text_measurer::tests::the_embedded_face_leaves_wide_and_shrunken_symbols_to_the_fallback`) **já falhava antes deste ADR** (conferido com o patch removido) e não tem relação com ele. *Correção factual (2026-12-01):* a causa era uma Iosevka Fixed completa instalada no sistema, com o mesmo nome de família da embutida; o teste foi corrigido no `2f97aa0` e passa no Linux desde então.
- Captura só da janela da instância de teste (`xwd -id`, escolhida por `_NET_WM_PID`), com a config default: barra de abas, botões, texto do prompt, cursor e barra de status renderizados sem artefato visível.
- **Verificado depois, ao vivo no X11 (2026-12-01, Intel Haswell, GL, release isolado, captura por `xwd -id` da janela da instância de teste):** imagem de fundo do terminal (`stretch`, com opacidade), imagem de fundo da janela (`tile`) sob terminal semitransparente e acrílico (nítido no chrome, desfocado e tingido atrás do terminal, texto nítido) renderizam sem artefato em GL.
- **Achado — transparência da janela não existe em GL:** o `wgpu-hal` 30.0.1 só declara `CompositeAlphaMode::Opaque` no backend GL (`gles/adapter.rs`, `//TODO`). Com `[appearance.window] opacity = 0.6` o app abre opaco (alfa `0xff` no buffer da janela, num visual de 32 bits, com picom rodando) e não avisa. Controle no mesmo X11, i3 e picom, escondendo o EGL (`__EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent`, o que deixa só o Vulkan, no caso o Lavapipe): o buffer da janela sai com alfa `0x99` (0,6 × 255), então o app, o X11 e o i3 não são a causa. Falta ver o Vulkan de hardware, que a Haswell não tem.
- **Aviso de janela opaca (decidido depois do achado acima):** quando `wants_transparent` pede translucidez (`[appearance.window] opacity < 1.0`, ou `[terminal] background_opacity < 1.0` sem imagem da janela) e a surface não compõe (`!WindowSurface::is_transparent`), o app mostra o aviso `notice.opaque_window` ("Transparência da janela indisponível"), uma vez por processo, na primeira janela que cair nisso, pelo mesmo canal do RF-11.26. A decisão é pura (`opaque_fallback`, com teste) e o texto está nos cinco idiomas. Conferido ao vivo no X11: GL com `opacity = 0.6` mostra o aviso; GL sem translucidez pedida e Vulkan (Lavapipe, EGL escondido) não mostram. Não escolhe outro backend: só informa.
- **Verificado depois, parcial, no Wayland (2026-12-01):** num sway 1.10.1 aninhado no X11 (renderizador GLES2, sem Xwayland), o binário abre nativo no Wayland, usa a GPU (nenhuma thread `llvmpipe`), mostra o aviso de janela opaca com `opacity = 0.7` e desenha o acrílico como no X11. Uma sessão Wayland real (GNOME, KDE) continua sem verificação.
- **Não verificado:** aval visual do dono; macOS; Wayland em sessão real; transparência de janela em Vulkan de hardware; e o Windows (a mudança não o toca, mas não foi rodado aqui).
