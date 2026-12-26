# APP_05 — Browser / Navegador (`azulejo.browser`)

## 1. Identificação
- **Nome da aplicação:** Browser (`azulejo.browser`, binário `azulejo-browser`)
- **Objetivo:** Navegador web aberto com barra de endereço em baixo (uso com uma mão), separadores, modo privado, favoritos, lista de leitura e histórico, sem dependência de Google Chrome.
- **Público-alvo:** Utilizador final.
- **Responsabilidade no ecossistema:** Acesso à web com renderização via motor do sistema (`crates/web`) e fallback HTML/Modo Leitura (`html.rs`).
- **Tecnologias:** Rust + Slint `1.19`, `crates/web` (`azulejo_web`), `crates/azulejo`, `curl` (fallback).

## 2. Estrutura de pastas e ficheiros
- `apps/browser/`: `Cargo.toml`, `azulejo.json`, `ENGINE.md`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs, model.rs, html.rs}`, `ui/main.slint`, `tests/app.rs`, `lang/pt.po`.
- Motor associado: `crates/web/src/{main.rs, lib.rs, engine.rs}`.

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Barra de endereço em baixo + normalização de URL + pesquisa DuckDuckGo | Implementada e validada | `apps/browser/src/model.rs`, `ui/main.slint` |
| Gestão de separadores (novo, privado, fechar, alternar, histórico trás/frente) | Implementada e validada | `model.rs` + testes unitários e `tests/app.rs` |
| Favoritos, Lista de Leitura e Histórico persistentes + Limpar dados | Implementada e validada | Escrita atómica JSON em `~/.local/share/azulejo/apps/azulejo.browser/` |
| Renderização de páginas completas via `crates/web` (`azulejo_web`) | [?] Necessita validação em hardware | Integrado em `apps/browser/src/lib.rs` no commit `d99d782`; falta validar sites modernos complexos, vídeo e desempenho no Pixel 7 Pro |
| Modo Leitura / fallback HTML puro (`html.rs`) | Implementada e validada | Parser HTML + `MockEngine` para testes offline |
| **Isolamento em sandbox (CRÍTICO)** | [!] Por implementar / Risco alto | **Corre fora da `crates/sandbox` como utilizador dono** — maior risco de segurança atual do SO |
| Downloads integrados com `apps/files` e upload de ficheiros via Picker | Por implementar | Sem gestão de downloads nem file picker |
| Pinch-to-zoom, preenchimento de passwords (Keystore) e permissões por site (câmara/mic/GPS) | Por implementar | Não existem |
| Tradução nos 10 idiomas obrigatórios | [!] Incompleta | Só tem `lang/pt.po` — **faltam 8 idiomas** (`ar, bn, es, fr, hi, id, ru, zh`) |

## 4. APIs, integrações, persistência e permissões
- **Permissões declaradas (`azulejo.json`):** `["internet"]`.
- **Persistência:** `bookmarks.json`, `reading.json`, `history.json` (separadores privados nunca gravam histórico).
- **Integrações:** `crates/web`, `azulejo::Tile`.

## 5. Erros e problemas identificados
- **Risco crítico de segurança:** executa conteúdo web não confiável sem `crates/sandbox` e com acesso ao socket `owner` de `azulejo-system`.
- **Faltam 8 ficheiros `.po`** para cumprir a regra dos 10 idiomas.
- Falta integração de `open-uri` para outras apps abrirem links no Browser de forma segura.

## 6. Dependências
`crates/web`, `crates/azulejo`, `crates/sandbox` (obrigatório antes de uso diário), `apps/files` (downloads).

## 7. Checklist para conclusão
- [ ] **CRÍTICO:** Correr `apps/browser` obrigatoriamente dentro de `crates/sandbox` (isolado do socket `owner` e de `/home`).
- [ ] Adicionar os 8 catálogos `.po` em falta (`ar, bn, es, fr, hi, id, ru, zh`).
- [ ] Integrar gestor de downloads (`~/Downloads`), upload via File Picker e pinch-to-zoom.
- [ ] Validar sites modernos, erros de certificado TLS e vídeo no Pixel 7 Pro.
