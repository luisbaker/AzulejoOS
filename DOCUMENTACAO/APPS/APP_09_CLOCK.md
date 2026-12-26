# APP_09 — Clock / Relógio (`azulejo.clock`)

## 1. Identificação
- **Nome da aplicação:** Clock (`azulejo.clock`, binário `azulejo-clock`)
- **Objetivo:** Alarmes recorrentes, temporizador (countdown) e cronómetro com voltas e Live Tile do próximo alarme.
- **Público-alvo:** Utilizador final (app essencial de Stage 1).
- **Responsabilidade no ecossistema:** Gestão de tempo do utilizador ligada ao agendador RTC (`azulejo-alarmd`).
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo` (`alarms.rs`, `tile.rs`).

## 2. Estrutura de pastas e ficheiros
- `apps/clock/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs, model.rs}`, `ui/main.slint`, `tests/app.rs`, `lang/pt.po`.

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Alarmes recorrentes (Seg–Dom), etiqueta, adiar (snooze 5/10/15/30 min), eliminar com undo, Live Tile | Implementada e validada | `apps/clock/src/model.rs`, `tests/app.rs` |
| Temporizador e Cronómetro com voltas que sobrevivem ao fecho da app | Implementada e validada | Persistência wall-clock em `clock.json` |
| Integração com `azulejo-alarmd` (`azulejo::alarms::Alarms`) | [?] Necessita validação em hardware | Ligado ao daemon via `alarms.rs`, mas **marcado como experimental** até provar wake RTC em `s2idle` + toque de som no Pixel 7 Pro |
| Ecrã de alarme a tocar por cima do bloqueio (com Adiar / Desligar) + som/vibração | Por implementar | Depende de coordenação `azulejo-alarmd` → `azulejo-shell` + `azulejo-audiod` + `azulejo-sensord` |
| Relógio mundial (múltiplos fusos) e validação de mudança de hora de verão (DST) em hardware | Por implementar | Não existe vista de relógio mundial |
| Declaração de permissão `"alarms"` em `azulejo.json` | [!] Em falta | `apps/clock/azulejo.json` **não declara `"permissions": ["alarms"]`** |
| Tradução nos 10 idiomas obrigatórios | [!] Incompleta | Só tem `lang/pt.po` — **faltam 8 idiomas** (`ar, bn, es, fr, hi, id, ru, zh`) |

## 4. APIs, integrações, persistência e permissões
- **Permissões declaradas:** Nenhuma em `azulejo.json` (deve declarar `["alarms", "notifications"]`).
- **Persistência:** `~/.local/share/azulejo/apps/azulejo.clock/clock.json` + Live Tile `azulejo.clock.json`.
- **Integrações:** `azulejo-alarmd` via `crates/azulejo/src/alarms.rs`.

## 5. Erros e problemas identificados
- `azulejo.json` omite `"permissions": ["alarms"]` e os 8 nomes localizados em falta.
- Sem ecrã de alarme por cima do bloqueio, o alarme pode acordar o RTC mas o utilizador não tem botão imediato para desligar sem desbloquear.

## 6. Dependências
`azulejo-alarmd`, `azulejo-audiod`, `azulejo-sensord`, `azulejo-shell`, `azulejo-power`.

## 7. Checklist para conclusão
- [ ] Adicionar `"permissions": ["alarms"]` em `azulejo.json` e os 8 ficheiros `.po` em falta.
- [ ] Criar ecrã de alarme ativo por cima do ecrã de bloqueio + som + vibração.
- [ ] Provar wake RTC real em `s2idle` no Pixel 7 Pro e remover o aviso experimental.
