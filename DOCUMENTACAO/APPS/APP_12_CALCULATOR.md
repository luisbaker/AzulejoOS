# APP_12 — Calculator / Calculadora (`azulejo.calculator`)

## 1. Identificação
- **Nome da aplicação:** Calculator (`azulejo.calculator`, binário `azulejo-calculator`)
- **Objetivo:** Calculadora offline com aritmética, percentagem, sinal, vírgula/ponto decimal e histórico persistente.
- **Público-alvo:** Utilizador final.
- **Responsabilidade no ecossistema:** Utilitário básico offline sem dependências de serviços.
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo`.

## 2. Estrutura de pastas e ficheiros
- `apps/calculator/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs, calc.rs}`, `ui/main.slint`, `tests/app.rs`, `lang/pt.po`.

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Aritmética encadeada (`+ − × ÷`), `%`, `±`, backspace, `CE`/`C`, ponto e vírgula decimal, `0.1+0.2=0.3` | Implementada e validada | `apps/calculator/src/calc.rs`, `tests/app.rs` |
| Divisão por zero e overflow tratados sem pânico | Implementada e validada | `CalcError::DivideByZero` |
| Histórico persistente com toque para reutilizar e limpar com undo | Implementada e validada | `history.json` em `app_data()/azulejo.calculator/` |
| Modo científico (horizontal) e conversor de unidades | Por implementar | Melhoria opcional |
| Tradução nos 10 idiomas obrigatórios | [!] Incompleta | Só tem `lang/pt.po` — **faltam 8 idiomas** (`ar, bn, es, fr, hi, id, ru, zh`) |

## 4. APIs, integrações, persistência e permissões
- **Permissões (`azulejo.json`):** Nenhuma necessária (100% offline).
- **Persistência:** `~/.local/share/azulejo/apps/azulejo.calculator/history.json`.

## 5. Erros e melhorias recomendadas
- Falta completar os 8 catálogos `.po` e nomes localizados em `azulejo.json`.

## 6. Dependências
`crates/azulejo`.

## 7. Checklist para conclusão
- [ ] Adicionar os 8 catálogos `.po` em falta.
- [ ] (Opcional) Adicionar modo científico em paisagem.
