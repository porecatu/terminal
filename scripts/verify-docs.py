#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""
Verificação de consistência da documentação do Porecatu.

Roda no CI (.github/workflows/docs.yml) e localmente:

    python scripts/verify-docs.py

Sem dependências além da biblioteca padrão. Requer Python 3.11+ (tomllib).
Sai com código 1 se qualquer checagem falhar.

As checagens existem porque a documentação faz três promessas que só um
script consegue manter honestas ao longo do tempo:

  1. Os links entre PRDs, ADRs e design resolvem.
  2. Os valores de aparência do porecatu.example.toml têm origem declarada
     na especificação visual — nenhuma cor inventada (CLAUDE.md, ADR-0009).
  3. Todo elemento do design está classificado [v1] ou [v2] — nenhum
     implementador fica sem saber se algo é escopo de agora.
  4. Os valores de aparência que o binário desenha são os mesmos que o
     example.toml traz como default e que a especificação registra —
     porque o binário é a referência visual (ADR-0028) e uma
     especificação que descreve o código defasa em silêncio.
"""

from __future__ import annotations

import glob
import os
import re
import sys
import tomllib
import urllib.parse

# Console do Windows pode vir em codepage legado; sem isto, acentos e setas
# levantam UnicodeEncodeError em vez de imprimir.
for fluxo in (sys.stdout, sys.stderr):
    if hasattr(fluxo, "reconfigure"):
        fluxo.reconfigure(encoding="utf-8", errors="replace")

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SPEC = "docs/design/especificacao-visual.md"
CONFIG = "docs/config/porecatu.example.toml"
# Desde o ADR-0067 a cor mora nos temas: o `default` é o que vem do design e
# é rastreado; os outros temas (o claro) não.
THEME_DEFAULT = "docs/config/thm_default.toml"
THEMES_UNTRACKED = ["docs/config/thm_default_light.toml"]
UI = "crates/porecatu-ui/src"
# F4 etapa 2 moveu ~30 constantes de `porecatu-ui` para defaults de
# `porecatu-config`; os arquivos de origem passaram a viver aqui também.
CONFIG_APPEARANCE = "crates/porecatu-config/src/appearance"

falhas: list[str] = []


def secao(titulo: str) -> None:
    print(f"\n=== {titulo} ===")


def ok(msg: str) -> None:
    print(f"  ok   {msg}")


def erro(msg: str) -> None:
    print(f"  ERRO {msg}")
    falhas.append(msg)


def ler(caminho: str) -> str:
    with open(caminho, encoding="utf-8") as f:
        return f.read()


# ---------------------------------------------------------------------------
# 1. Links relativos
# ---------------------------------------------------------------------------
def verificar_links() -> None:
    secao("Links relativos")
    quebrados = []
    total = 0
    for arquivo in glob.glob("**/*.md", recursive=True):
        # ADR-0125: o winit vendorizado traz a documentação de lá, com links
        # para arquivos do repositório dele que o crate publicado não leva.
        if arquivo.startswith("vendor" + os.sep):
            continue
        base = os.path.dirname(arquivo) or "."
        for alvo in re.findall(r"\]\(([^)]+)\)", ler(arquivo)):
            if alvo.startswith(("http://", "https://", "mailto:", "#")):
                continue
            # Caminhos podem vir percent-encoded, como
            # "Terminal%20Multiplataforma.dc.html".
            destino = urllib.parse.unquote(alvo.split("#")[0])
            if not destino:
                continue
            total += 1
            if not os.path.exists(os.path.join(base, destino)):
                quebrados.append(f"{arquivo} -> {alvo}")

    if quebrados:
        for q in quebrados:
            erro(f"link quebrado: {q}")
    else:
        ok(f"{total} links relativos resolvem")


# ---------------------------------------------------------------------------
# 2. Configuração de exemplo
# ---------------------------------------------------------------------------
def carregar_config() -> dict | None:
    secao("Configuração de exemplo")
    if not os.path.exists(CONFIG):
        erro(f"{CONFIG} não encontrado")
        return None
    try:
        with open(CONFIG, "rb") as f:
            dados = tomllib.load(f)
    except tomllib.TOMLDecodeError as e:
        erro(f"{CONFIG} não parseia: {e}")
        return None
    ok(f"{CONFIG} parseia; seções: {', '.join(dados)}")
    return dados


# ---------------------------------------------------------------------------
# 3. Tokens órfãos
# ---------------------------------------------------------------------------
def folhas(d: dict, prefixo: str = ""):
    """Percorre o TOML devolvendo pares (caminho, valor) das folhas."""
    for chave, valor in d.items():
        caminho = f"{prefixo}.{chave}" if prefixo else chave
        if isinstance(valor, dict):
            yield from folhas(valor, caminho)
        elif isinstance(valor, list):
            for i, item in enumerate(valor):
                if isinstance(item, dict):
                    yield from folhas(item, f"{caminho}[{i}]")
                else:
                    yield caminho, item
        else:
            yield caminho, valor


def cores_de(dados: dict) -> list[tuple[str, str]]:
    """Folhas `#rrggbb`/`#rrggbbaa` de um TOML já carregado."""
    return [
        (c, v)
        for c, v in folhas(dados)
        if isinstance(v, str) and re.fullmatch(r"#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?", v)
    ]


def carregar_toml(caminho: str) -> dict | None:
    if not os.path.exists(caminho):
        erro(f"{caminho} não encontrado")
        return None
    try:
        with open(caminho, "rb") as f:
            return tomllib.load(f)
    except tomllib.TOMLDecodeError as e:
        erro(f"{caminho} não parseia: {e}")
        return None


def verificar_tokens(config: dict | None) -> None:
    secao("Tokens: origem na especificação visual")
    if config is None:
        erro("pulado — configuração não carregou")
        return
    if not os.path.exists(SPEC):
        erro(f"{SPEC} não encontrado")
        return

    spec_hex = {h.lower() for h in re.findall(r"#[0-9a-fA-F]{6}", ler(SPEC))}

    # Cor no porecatu.toml é chave ignorada desde o ADR-0067: o exemplo não
    # pode ter nenhuma.
    no_exemplo = cores_de(config)
    for caminho, valor in no_exemplo:
        erro(f"cor no exemplo, fora de tema: {caminho} = {valor}")

    tema = carregar_toml(THEME_DEFAULT)
    if tema is None:
        return
    # A cor com alfa (`#rrggbbaa`) rastreia pelo RGB: o alfa é registrado
    # na especificação junto do valor.
    principal = cores_de(tema)
    orfas = [(c, v) for c, v in principal if v[:7].lower() not in spec_hex]
    nao_rastreadas = 0
    for caminho in THEMES_UNTRACKED:
        outro = carregar_toml(caminho)
        if outro is not None:
            nao_rastreadas += len(cores_de(outro))

    if orfas:
        for caminho, valor in orfas:
            erro(f"cor sem origem em {SPEC}: {THEME_DEFAULT} {caminho} = {valor}")
    elif not no_exemplo:
        ok(
            f"{len(principal)} cores do tema default rastreiam à especificação "
            f"({nao_rastreadas} no tema claro, não rastreadas)"
        )


# ---------------------------------------------------------------------------
# 4. Cobertura da tabela de fases
# ---------------------------------------------------------------------------
def verificar_fases() -> None:
    secao("Tabela de fases do design")
    if not os.path.exists(SPEC):
        erro(f"{SPEC} não encontrado")
        return
    spec = ler(SPEC)

    classificados = re.findall(
        r"^\|\s*(?:\*\*)?([^|*][^|]*?)(?:\*\*)?\s*\|\s*`(\[v[12]\])`", spec, re.M
    )
    v1 = [n for n, f in classificados if f == "[v1]"]
    v2 = [n for n, f in classificados if f == "[v2]"]

    if not classificados:
        erro("nenhum elemento classificado — a tabela de fases sumiu?")
        return

    # Toda seção de anatomia precisa dizer a que fase pertence.
    sem_etiqueta = [
        linha
        for linha in spec.splitlines()
        if linha.startswith("### 2.") and "`[v" not in linha
    ]
    if sem_etiqueta:
        for linha in sem_etiqueta:
            erro(f"seção de anatomia sem etiqueta de fase: {linha.strip()}")
    else:
        ok(f"{len(classificados)} elementos classificados ({len(v1)} v1, {len(v2)} v2)")
        ok("nenhuma seção de anatomia sem etiqueta")


# ---------------------------------------------------------------------------
# 5. Valores: código, TOML e especificação
#
# O ADR-0028 fez do binário a referência visual, e a especificação passou a
# descrevê-lo. Isso cria um risco que os outros checks não cobrem: mudar uma
# constante em porecatu-ui e deixar documento e arquivo de exemplo para trás,
# sem nada quebrar. Esta checagem amarra os três lados dos valores que definem
# a forma da barra.
#
# A lista é EXPLÍCITA e cresce à mão. Não é um extrator genérico de constante
# — seriam ~210 delas, a maioria sem chave nem prosa correspondente (ver o
# cabeçalho do example.toml sobre o que não é configurável). O que ela garante
# é que os valores estruturais listados aqui nunca divergem em silêncio; e
# constante renomeada reprova, em vez de passar como "não encontrada".
# ---------------------------------------------------------------------------

# (rótulo, arquivo em UI, constante, chave do TOML, trecho esperado na espec)
VALORES = [
    ("tab_height", "tab_bar.rs", "tab_height", "appearance.tabs.tab_height",
     "**34px** (`tab_height`)"),
    ("trilha_padding", "tab_bar.rs", "trilha_padding",
     "appearance.tabs.trilha_padding", "`trilha_padding` **6px nos quatro lados**"),
    ("max_width", "tab_bar.rs", "max_width", "appearance.tabs.max_width",
     "`max_width` 260"),
    ("padding_left", "tab_bar.rs", "padding_left",
     "appearance.tabs.padding_left", "`padding: 0 6px 0 10px`"),
    ("gap entre abas", "tab_bar.rs", "tab_gap", "appearance.tabs.gap", "`gap: 4`"),
    ("icon_button_padding_x", "tab_bar.rs", "icon_button_padding_x",
     "appearance.tabs.icon_button_padding_x",
     "`icon_button_padding_x` **4px de cada lado**"),
    # ADR-0123: o tamanho da aba e da pílula é o da fonte do sistema, lido
    # do sistema (`system_ui_font_size`), sem chave no TOML; não há o que
    # conferir aqui.
    ("label_max_width", "tab_bar.rs", "pill_name_max_width",
     "appearance.groups.label_max_width", "**140px** (`pill_name_max_width`)"),
    ("wrapper_padding", "tab_bar.rs", "wrapper_padding",
     "appearance.groups.wrapper_padding", "`padding: 3` (`wrapper_padding`)"),
    ("gap entre grupos", "tab_bar.rs", "trilha_gap", "appearance.groups.gap",
     "`gap: 6` (`trilha_gap`)"),
    ("passo do overflow", "tabs.rs", "scroll_step",
     "appearance.tabs.overflow.scroll_step", "90 px"),
    ("botão de janela", "window_controls.rs", "button_width",
     "appearance.window_controls.button_width", "**46px**"),
    ("semáforo do macOS", "window_controls.rs", "macos_traffic_light_inset",
     "appearance.window_controls.macos_traffic_light_inset", "78px"),
    ("em dos ícones", "tabs.rs", "icon_em_size",
     "appearance.tabs.icon_em_size", "**20px de em**"),
    ("alfa da cápsula", "groups.rs", "capsule_alpha",
     "appearance.groups.capsule_alpha", "`.85` da cor cheia"),
    ("alfa da pílula", "groups.rs", "label_alpha",
     "appearance.groups.label_alpha", "`.92` da cor cheia"),
    ("borda da aba", "tabs.rs", "active_border_width",
     "appearance.tabs.colors.active_border_width", "**borda 1px**"),
    ("raio da cápsula", "groups.rs", "wrapper_corner_radius",
     "appearance.groups.wrapper_corner_radius", None),
    ("altura do rename", "tabs.rs", "height",
     "appearance.tabs.rename.height", None),
    ("largura do rename", "tabs.rs", "width",
     "appearance.tabs.rename.width", None),
    ("raio do quadro do terminal", "terminal_frame.rs", "corner_radius",
     "appearance.terminal_frame.corner_radius", "raio 6"),
    ("resize da janela", "window_controls.rs", "resize_border",
     "appearance.window_controls.resize_border", "**6px** em toda borda"),
    ("altura da barra de status", "config:status_bar.rs", "height",
     "appearance.status_bar.height", "Altura 26"),
    ("padding da barra de status", "config:status_bar.rs", "padding_x",
     "appearance.status_bar.padding_x", "`padding: 0 12`"),
    ("gap da barra de status", "config:status_bar.rs", "gap",
     "appearance.status_bar.gap", "`gap: 16`"),
    ("fonte da barra de status", "config:status_bar.rs", "font_size",
     "appearance.status_bar.font_size", "mono 10.5px"),
    ("padding do gerenciador de tarefas", "config:task_manager.rs", "padding",
     "appearance.task_manager.padding", "| `padding` | **18** |"),
    ("vão entre colunas do gerenciador de tarefas", "config:task_manager.rs",
     "column_gap", "appearance.task_manager.column_gap",
     "| `column_gap` | **18** |"),
    ("vão entre gráficos do gerenciador de tarefas", "config:task_manager.rs",
     "chart_gap", "appearance.task_manager.chart_gap",
     "| `chart_gap` | **8** |"),
    ("altura de linha do gerenciador de tarefas", "config:task_manager.rs",
     "row_height", "appearance.task_manager.row_height",
     "| `row_height` | **28** |"),
    ("recuo de linha do gerenciador de tarefas", "config:task_manager.rs",
     "row_padding_x", "appearance.task_manager.row_padding_x",
     "| `row_padding_x` | **8** |"),
    ("recuo de árvore do gerenciador de tarefas", "config:task_manager.rs",
     "tree_indent", "appearance.task_manager.tree_indent",
     "| `tree_indent` | **16** |"),
    ("espessura da linha do gráfico", "config:task_manager.rs", "line_width",
     "appearance.task_manager.line_width", "| `line_width` | **1.5** |"),
    ("opacidade da área do gráfico", "config:task_manager.rs", "fill_opacity",
     "appearance.task_manager.fill_opacity", "| `fill_opacity` | **0.15** |"),
    ("lado do QR do acesso remoto", "config:remote.rs", "qr_size",
     "appearance.remote.qr_size", "| `qr_size` | **208** |"),
    ("largura da janela de configurações", "config:settings.rs", "window_width",
     "appearance.settings.window_width", "`window_width` 900"),
    ("altura da janela de configurações", "config:settings.rs", "window_height",
     "appearance.settings.window_height", "`window_height` 640"),
    ("largura mínima da janela de configurações", "config:settings.rs",
     "min_width", "appearance.settings.min_width", "`min_width` 640"),
    ("altura mínima da janela de configurações", "config:settings.rs",
     "min_height", "appearance.settings.min_height", "`min_height` 420"),
    ("largura da janela do editor de perfil", "config:settings.rs",
     "profile_window_width", "appearance.settings.profile_window_width",
     "`profile_window_width` 560"),
    ("altura da janela do editor de perfil", "config:settings.rs",
     "profile_window_height", "appearance.settings.profile_window_height",
     "`profile_window_height` 398"),
    ("largura mínima da janela do editor de perfil", "config:settings.rs",
     "profile_min_width", "appearance.settings.profile_min_width",
     "`profile_min_width` 420"),
    ("altura mínima da janela do editor de perfil", "config:settings.rs",
     "profile_min_height", "appearance.settings.profile_min_height",
     "`profile_min_height` 360"),
    ("guia da janela de configurações", "config:settings.rs", "sidebar_width",
     "appearance.settings.sidebar_width", "**200px** (`sidebar_width`)"),
    ("campo de texto da tela de configurações", "config:settings.rs",
     "text_field_width", "appearance.settings.text_field_width",
     "**240px** (`text_field_width`)"),
    ("campo numérico da tela de configurações", "config:settings.rs",
     "number_field_width", "appearance.settings.number_field_width",
     "**88px** (`number_field_width`)"),
    ("espaço entre linhas de opção", "config:settings.rs", "row_gap",
     "appearance.settings.row_gap", "`row_gap` **8**"),
    ("amostra de tema", "config:settings.rs", "theme_swatch_size",
     "appearance.settings.theme_swatch_size", "`theme_swatch_size` **12px**"),
]

# `height`/`width` de `TabsRename` colidem, no mesmo arquivo, com `height`
# de `Tabs` (altura da barra) e não têm homônimo de `width` -- só `height`
# precisa de escopo pra não casar com o primeiro `height:` do arquivo.
ESCOPOS = {"altura do rename": "struct TabsRename"}


def candidatos_de(arquivo: str) -> list[str]:
    """Caminhos onde procurar o arquivo de origem de um valor.

    Sem prefixo, procura em `porecatu-ui` e depois nos defaults de
    `porecatu-config` -- a ordem histórica, de quando nenhum nome de
    arquivo existia nos dois. `status_bar.rs` existe: o módulo de layout
    em `porecatu-ui` e a seção de config em `porecatu-config`, e o
    primeiro tem `height:` em construção de `Rect` que casaria com o
    campo errado. Prefixe com `config:` ou `ui:` para fixar o lado.
    """
    if arquivo.startswith("config:"):
        return [os.path.join(CONFIG_APPEARANCE, arquivo[len("config:") :])]
    if arquivo.startswith("ui:"):
        return [os.path.join(UI, arquivo[len("ui:") :])]
    return [os.path.join(UI, arquivo), os.path.join(CONFIG_APPEARANCE, arquivo)]


def constante_rust(fonte: str, nome: str, escopo: str | None = None) -> float | None:
    """Valor numérico de um `const NOME: T = v;` ou de um campo `nome: v,`
    (ou `nome: v }`, quando o rustfmt deixa o struct numa linha só).

    `escopo`, se dado, é uma substring que precisa aparecer antes do campo
    -- usa-se quando o mesmo nome de campo se repete em mais de um struct
    do arquivo (ex.: `height` em `Tabs` e em `TabsRename`).
    """
    if escopo is not None:
        pos = fonte.find(escopo)
        if pos == -1:
            return None
        fonte = fonte[pos:]
    for padrao in (
        rf"\bconst\s+{nome}\s*:\s*[^=]+=\s*([0-9]+(?:\.[0-9]+)?)",
        rf"\b{nome}\s*:\s*([0-9]+(?:\.[0-9]+)?)\s*[,}}]",
    ):
        m = re.search(padrao, fonte)
        if m:
            return float(m.group(1))
    return None


def valor_toml(config: dict, caminho: str) -> float | None:
    atual = config
    for parte in caminho.split("."):
        if not isinstance(atual, dict) or parte not in atual:
            return None
        atual = atual[parte]
    return float(atual) if isinstance(atual, (int, float)) else None


def verificar_valores(config: dict | None) -> None:
    secao("Valores: código, TOML e especificação")
    if config is None:
        erro("pulado — configuração não carregou")
        return
    if not os.path.exists(SPEC):
        erro(f"{SPEC} não encontrado")
        return

    spec = ler(SPEC)
    fontes: dict[str, str] = {}
    for arquivo in {v[1] for v in VALORES}:
        candidatos = candidatos_de(arquivo)
        caminho = next((c for c in candidatos if os.path.exists(c)), None)
        if caminho is None:
            erro(f"{arquivo} não encontrado em nenhum de {candidatos}")
            return
        fontes[arquivo] = ler(caminho)

    conferidos = 0
    for rotulo, arquivo, nome, chave, trecho in VALORES:
        codigo = constante_rust(fontes[arquivo], nome, ESCOPOS.get(rotulo))
        if codigo is None:
            erro(f"{rotulo}: `{nome}` não existe em {arquivo} — renomeada?")
            continue
        esperado = valor_toml(config, chave)
        if esperado is None:
            erro(f"{rotulo}: chave `{chave}` ausente (ou não numérica) em {CONFIG}")
            continue
        if esperado != codigo:
            erro(
                f"{rotulo}: código {codigo} != TOML {esperado} "
                f"(`{nome}` em {arquivo} vs `{chave}`)"
            )
            continue
        if trecho is not None and trecho not in spec:
            erro(f'{rotulo}: {SPEC} não menciona "{trecho}"')
            continue
        conferidos += 1

    # Duas geometrias derivadas, e são justamente as que já divergiram por
    # cópia: a altura da barra vinha de duas fórmulas em dois lugares
    # (`chrome::bar_height` é a única fonte hoje), e a largura de aba virou
    # fixa, com o teto do rótulo servindo também de piso.
    tb = fontes["tab_bar.rs"]

    def campo(nome: str) -> float | None:
        return constante_rust(tb, nome)

    partes_barra = [campo(n) for n in ("tab_height", "wrapper_padding", "trilha_padding")]
    if all(v is not None for v in partes_barra):
        barra = partes_barra[0] + partes_barra[1] * 2 + partes_barra[2] * 2
        declarada = valor_toml(config, "appearance.tabs.height")
        if declarada != barra:
            erro(
                f"altura da barra: chrome::bar_height dá {barra}, "
                f"`appearance.tabs.height` diz {declarada}"
            )
        else:
            conferidos += 1

    partes_aba = [
        campo(n)
        for n in (
            "padding_left",
            "label_max_width",
            "internal_gap",
            "close_button_size",
            "icon_button_padding_x",
            "padding_right",
        )
    ]
    if all(v is not None for v in partes_aba):
        pl, rotulo_max, gap, fechar, pad_x, pr = partes_aba
        largura = pl + rotulo_max + gap + (fechar + pad_x * 2) + pr
        piso = valor_toml(config, "appearance.tabs.min_width")
        if piso != largura:
            erro(
                f"largura de aba: TabBarStyle::tab_width dá {largura}, "
                f"`appearance.tabs.min_width` diz {piso}"
            )
        else:
            conferidos += 1

    if conferidos == len(VALORES) + 2:
        ok(f"{conferidos} valores batem entre código, {CONFIG} e {SPEC}")


def main() -> int:
    os.chdir(ROOT)
    print(f"Porecatu — verificação de documentação\nraiz: {ROOT}")

    verificar_links()
    config = carregar_config()
    verificar_tokens(config)
    verificar_fases()
    verificar_valores(config)

    print()
    if falhas:
        print(f"FALHOU: {len(falhas)} problema(s).")
        return 1
    print("Tudo certo.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
