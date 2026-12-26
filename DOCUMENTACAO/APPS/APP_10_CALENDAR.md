# APP_10 — Calendar / Calendário (`azulejo.calendar`)

## 1. Identificação
- **Nome da aplicação:** Calendar (`azulejo.calendar`, binário `azulejo-calendar`)
- **Objetivo:** Agenda pessoal local, vista mensal, eventos recorrentes com edição de ocorrência única, lembretes e Live Tile do próximo evento.
- **Público-alvo:** Utilizador final.
- **Responsabilidade no ecossistema:** Calendário partilhado do sistema (`events.json`, também lido pelo broker `azulejo-system`).
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo` (`alarms.rs`, `dates.rs`, `tile.rs`).

## 2. Estrutura de pastas e ficheiros
- `apps/calendar/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs, model.rs}`, `ui/main.slint`, `tests/app.rs`, `lang/pt.po`.

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Vistas Agenda e Mês (grelha 6×7 com segunda-feira primeiro e marcação de dias com eventos) | Implementada e validada | `apps/calendar/src/model.rs`, `ui/main.slint`, `tests/app.rs` |
| Criar/editar/eliminar eventos + recorrência (Diária/Semanal/Mensal) + exceção de 1 ocorrência + undo | Implementada e validada | 5 testes unitários + teste Slint |
| Live Tile do próximo evento + ligação a `azulejo::alarms::Alarms` | [?] Necessita validação em hardware | Escreve `events.json` e agenda lembretes; falta provar disparo em hardware |
| Sincronização CalDAV, importação/exportação `.ics` e convites | Por implementar | Depende do serviço de Contas (`AccountManager`) |
| Declaração de permissão `"alarms"` em `azulejo.json` | [!] Em falta | Declara só `["calendar"]`, falta `"alarms"` e `"notifications"` |
| Tradução nos 10 idiomas obrigatórios | [!] Incompleta | Só tem `lang/pt.po` — **faltam 8 idiomas** (`ar, bn, es, fr, hi, id, ru, zh`) |

## 4. APIs, integrações, persistência e permissões
- **Permissões (`azulejo.json`):** `["calendar"]`.
- **Persistência:** `~/.local/share/azulejo/apps/azulejo.calendar/events.json` (também lido diretamente por `crates/system/src/broker.rs`).

## 5. Erros e problemas identificados
- `crates/system/src/broker.rs` lê diretamente `azulejo.calendar/events.json`, criando acoplamento direto ao formato interno da app (deve evoluir para store partilhado ou daemon de calendário).
- Faltam os 8 catálogos `.po` e `"alarms"` em `azulejo.json`.

## 6. Dependências
`crates/azulejo`, `azulejo-alarmd`, `azulejo-notifyd`, `azulejo-system`.

## 7. Checklist para conclusão
- [ ] Adicionar os 8 catálogos `.po` e declarar `"alarms"` em `azulejo.json`.
- [ ] Adicionar importação/exportação `.ics` e sincronização CalDAV.
- [ ] Validar lembretes em mudanças de fuso horário / hora de verão.
