# APP 15 — Tasks (`azulejo.tasks`)

## A. Identificação

| Campo | Detalhe |
|---|---|
| **Nome da aplicação** | Tasks / Tarefas (`azulejo.tasks`) |
| **Binário** | `azulejo-tasks` |
| **Objetivo** | Gestor de tarefas pessoais com múltiplas listas, datas de vencimento, prioridade, notas, anulação de eliminação (undo) e Live Tile com contagem de tarefas abertas. |
| **Público-alvo** | Utilizador final do AzulejoOS. |
| **Responsabilidade no ecossistema** | Aplicação nativa de produtividade / lista de tarefas (to-do). |
| **Tecnologias utilizadas** | Rust, Slint (`ui/main.slint`), `azulejo` SDK (`Tile`, `paths`, `phone::now_ms`, `tr`), `serde`/`serde_json`. |

---

## B. Estrutura de Pastas e Ficheiros

```text
apps/tasks/
├── azulejo.json         # Manifesto (id: azulejo.tasks, names: apenas "pt", sem permissions)
├── Cargo.toml
├── build.rs
├── icon.svg
├── lang/
│   └── pt.po            # Apenas português (faltam 8 idiomas)
├── src/
│   ├── main.rs
│   ├── lib.rs           # Controlador Slint, quick-add, editor, listas, undo, limpar concluídas
│   └── model.rs         # TaskStore, validação YYYY-MM-DD, ordenação, persistência atómica, Live Tile, testes
├── ui/
│   └── main.slint       # UI Pivot (Today / All / Lists / Done) + páginas de editor e lista
└── tests/
    └── app.rs           # Testes de integração UI
```

---

## C. Funcionalidades Existentes e Estado Real

| Funcionalidade | Estado | Evidência no Código |
|---|---|---|
| Adição rápida (`quick_add`) com data automática de hoje na aba Today | **Implementada e validada** | `src/lib.rs` (`on_quick_add`) |
| Criar, editar e eliminar tarefas (título, lista, data `YYYY-MM-DD`, prioridade, notas) | **Implementada e validada** | `src/model.rs` (`add_task`, `update_task`, `delete_task`), `src/lib.rs` |
| Marcar tarefa como concluída / reabrir | **Implementada e validada** | `src/model.rs` (`toggle_complete`) |
| Vistas Today (vencidas + hoje), All Open, Lists e Done | **Implementada e validada** | `src/model.rs` (`today_tasks`, `all_open_tasks`, `done_tasks`, `tasks_in_list`) |
| Múltiplas listas (3 pré-definidas: Personal, Work, Shopping + criar/apagar listas personalizadas) | **Implementada e validada** | `src/model.rs` (`add_list`, `delete_list` — reatribui tarefas órfãs à lista padrão) |
| Undo ao eliminar tarefa e limpar todas as concluídas com confirmação | **Implementada e validada** | `src/lib.rs` (`on_acted`, `on_agreed`), `src/model.rs` (`undo_delete`, `clear_completed`) |
| Persistência atómica JSON (`tasks.json`) | **Implementada e validada** | `src/model.rs` (`save`) |
| Live Tile com contagem de tarefas abertas e próxima tarefa | **Implementada e validada** | `src/model.rs` (`sync_tile`) |
| Data local vs UTC em `today_iso()` | `[!]` **Implementada, mas necessita de correção** | `src/model.rs:59` calcula `today_iso()` usando `SystemTime::now()` em **UTC**, ignorando o fuso horário local do telemóvel (ex.: nos Açores/Brasil pode trocar de dia várias horas antes) |
| Lembretes / notificações para tarefas com data | **Por implementar** | Não integra com `azulejo-alarmd` nem `azulejo-notifyd` |
| Tarefas recorrentes e subtarefas | **Por implementar** | Modelo plano sem recorrência nem subtarefas |
| Tradução para os 10 idiomas obrigatórios | `[!]` **Implementada, mas necessita de correção** | Apenas `lang/pt.po` existe |

---

## D. APIs, Integrações, Persistência e Permissões

- **Persistência:** `$XDG_DATA_HOME/azulejo.tasks/tasks.json`.
- **Live Tile:** `azulejo::Tile::new("azulejo.tasks")`.
- **Permissões no manifesto:** Nenhuma (100% local/offline).
- **Integrações em falta:** Sem integração com `azulejo-alarmd`/`azulejo-notifyd` (lembretes) nem com `apps/calendar` (tarefas com data visíveis no calendário).

---

## E. Erros e Problemas Identificados

1. **`today_iso()` usa UTC em vez de hora local (`src/model.rs:59`):** Pode marcar tarefas como atrasadas ou de amanhã incorretamente fora do fuso horário UTC+0.
2. **Importação de `azulejo::phone::now_ms`:** Dependência semântica curiosa (reutiliza helper de timestamp do módulo `phone` do SDK em vez de um helper genérico de tempo).
3. **Sem pesquisa de tarefas:** Com muitas tarefas acumuladas não há campo de pesquisa/filtro.
4. **Cobertura i18n incompleta:** Faltam 8 ficheiros `.po` e entradas `names` no `azulejo.json`.

---

## F. Melhorias Recomendadas e Checklist

- [ ] Corrigir `today_iso()` para respeitar o fuso horário local do sistema.
- [ ] Adicionar pesquisa/filtro de tarefas e edição de nome de listas existentes.
- [ ] Integrar lembretes opcionais com `azulejo-alarmd` / `azulejo-notifyd`.
- [ ] Adicionar suporte a tarefas recorrentes e subtarefas.
- [ ] Adicionar os 8 ficheiros `.po` em falta e entradas `names` em `azulejo.json`.
