# Auditoria de Integrações entre Aplicações e Serviços — AzulejoOS

> **Base da auditoria:** `origin/main` (commit `d99d782`).

Este documento mapeia **como as aplicações, o SDK (`crates/azulejo`), o broker (`crates/system`) e os daemons do sistema comunicam realmente entre si**, destacando ligações funcionais, acoplamentos frágeis e pontes em falta.

---

## 1. Mapa Real de Comunicação (IPC & Ficheiros)

| Origem | Destino | Mecanismo Real | Estado | Notas / Problemas |
|---|---|---|---|---|
| `shell` | `azulejo-modemd` | `/run/azulejo-modem/state.json` + socket UNIX `/run/azulejo-modem/socket` | **Funcional** | Lê estado de rede, barras de sinal, SIM PIN, dados móveis e alternância de rádio. |
| `apps/phone` & `apps/messages` | `azulejo-modemd` | Via `crates/azulejo/src/phone.rs` → socket UNIX + `state.json` | `[!]` **Parcial** | Sinalização, histórico e SMS funcionam; comando `audio` devolve erro (`"Calls have no sound yet"`). |
| `shell` | `azulejo-audiod` | Socket UNIX (`crates/audio`) | **Funcional** | Controlo de volume e mute do sistema. **Falta ligação ao modem para chamadas e a `music`/`recorder` para Audio Focus.** |
| `shell` | `azulejo-btd` | Socket UNIX (`crates/bluetooth`) | **Funcional** | Liga/desliga Bluetooth, scan e emparelhamento nas Definições. |
| `shell` | `azulejo-sensord` | Socket UNIX (`crates/sensors`) | **Funcional** | Brilho automático, orientação e proximidade. |
| `shell` | `azulejo-notifyd` | Socket UNIX (`crates/notifications`) | **Funcional** | Recebe e exibe notificações na bandeja/lockscreen. |
| `apps/clock` | `azulejo-alarmd` | Socket UNIX (`crates/alarms`) | `[!]` **Parcial** | Funciona fora do sandbox, mas `apps/clock/azulejo.json` omite `"alarms"` e `Permission::Alarms.served()` é `false`. |
| `shell` (Settings) | `azulejo-updated` | Socket UNIX (`crates/updater`) | `[!]` **Parcial** | Verifica/descarrega atualizações, mas falta confirmação pós-boot e rollback coordenado com `recovery/`. |
| Apps terceiros (sandbox) | `crates/system` (Broker) | Socket UNIX (`SO_PEERCRED`, JSON por linha) | `[!]` **Parcial** | Serve apenas 6 permissões: `contacts` (RO), `calendar` (RO), `notify`, `tile`, `home`, `search`. |
| Broker (`crates/system`) | `apps/calendar` | **Leitura direta de ficheiro** `azulejo.calendar/events.json` | `[!]` **Frágil** | Acoplamento rígido ao formato interno do JSON da app Calendar; qualquer mudança de schema quebra o broker. |
| Apps nativas (`weather`, `music`, `tasks`, `recorder`, `maps`, `clock`, `calendar`, `notes`, `messages`, `phone`) | `shell` (Live Tiles) | `azulejo::Tile` → ficheiros JSON em `$XDG_STATE_HOME` / broker | **Funcional** | Atualização de contadores, título e corpo nos Live Tiles do ecrã inicial. |
| `apps/phone` & `apps/messages` | `apps/contacts` | Leitura via SDK/ficheiro de contactos | **Funcional** | Resolução de nomes a partir de números de telefone. |
| `apps/camera` | `apps/photos` | Pasta partilhada `~/Pictures` | **Funcional** | Fotos gravadas em `~/Pictures` aparecem na galeria `apps/photos`. |
| `apps/music` & `apps/recorder` | PipeWire / ALSA | `Command::new("pw-play"|"ffplay"|"aplay"|"pw-record"|"arecord")` | `[!]` **Bypass** | Contornam completamente `azulejo-audiod`; sem Audio Focus nem MediaSession. |

---

## 2. Integrações em Falta (Lacunas Estruturais)

| Ligação em Falta | O que bloqueia | Solução Recomendada |
|---|---|---|
| **`azulejo-modemd` ↔ `azulejo-audiod`** | Chamadas de voz mudas (sem áudio AoC ↔ S5300) e música não pausa ao receber chamada. | Criar canal de controlo de voz + Audio Focus em `azulejo-audiod`. |
| **`azulejo::open_app()` em Sandbox** | Devolve sempre `false` quando `broker::sandboxed()`; apps não conseguem abrir outras apps (ex.: abrir contacto, abrir URL no browser, marcar número). | Implementar despacho de intents/URI (`tel:`, `sms:`, `mailto:`, `https:`) mediado pelo broker e confirmado pelo `shell`. |
| **File Picker / Photo Picker (`SCM_RIGHTS`)** | Sem forma segura de uma app (ex.: `messages`, `browser`, `mail`) anexar uma foto ou ficheiro sem acesso total a `~/`. | Implementar portal de seleção no `shell` / `apps/files` / `apps/photos` que devolve apenas o *file descriptor* selecionado via `SCM_RIGHTS`. |
| **Share Sheet do Sistema** | Impossível partilhar uma foto de `apps/photos`, uma gravação de `apps/recorder` ou um link de `apps/browser` para outra app. | Adicionar contrato `share` no broker/SDK com folha de destino no `shell`. |
| **Clipboard Seguro** | Sem API unificada de copiar/colar com controlo de privacidade e limpeza automática de segredos. | Expor gestão de clipboard via Wayland/broker com notificação de acesso. |
| **`apps/music` ↔ `shell` (LockScreen / MediaSession)** | Não existem controlos de reprodução (Play/Pause/Next) no ecrã de bloqueio nem na cortina de notificações. | Adicionar protocolo MediaSession em `azulejo-audiod` ou no broker lido pelo `shell`. |
| **`apps/tasks` & `apps/calendar` ↔ `azulejo-alarmd` / `azulejo-notifyd`** | Tarefas com data e eventos de calendário não disparam notificações/lembretes quando a app está fechada. | Servir `Permission::Alarms` e `Permission::Notify` no broker e registar lembretes em `azulejo-alarmd`. |
| **`apps/maps` ↔ Daemon GNSS (`position`)** | Localização devolve sempre `HardwareUnavailable`. | Criar daemon GNSS (`azulejo-locationd`) e ligar `Permission::Position` no broker com consentimento por app. |
| **`azulejo-updated` ↔ `recovery/`** | Atualização OTA sem confirmação de boot nem rollback automático. | Implementar `azulejo-boot-confirm.service` e metadados partilhados de estado de arranque com `recovery/`. |
| **`apps/weather` ↔ Scheduler `background`** | Live Tile da meteorologia fica desatualizado enquanto a app não for aberta manualmente. | Implementar `Permission::Background` com janelas de execução periódica controladas por bateria/rede. |

---

## 3. Conflitos e Riscos de Sincronização

1. **Acoplamento direto do Broker a `azulejo.calendar/events.json`:** Se `apps/calendar` alterar campos ou migrar para SQLite, o broker deixa de conseguir servir eventos a terceiros. O acesso deve passar por um esquema versionado ou serviço dedicado.
2. **Estado por ficheiro (`state.json`) vs Socket (`subscribe`):** Alguns clientes leem `state.json` por polling enquanto o daemon já suporta `subscribe` por linha JSON no socket. Padronizar em `subscribe` (com `state.json` apenas para snapshot inicial rápido) reduz *wakeups* de CPU e bateria.
3. **Concorrência de áudio sem árbitro central:** `azulejo-modemd` (toques/chamadas), `azulejo-alarmd` (alarmes), `apps/music` (`pw-play`) e `apps/recorder` (`pw-record`) acedem ao áudio sem coordenação central, podendo tocar simultaneamente ou bloquear o dispositivo ALSA/PipeWire.
4. **Conflito de ciclo de vida (`labwc` ↔ `azulejo-shell`):** A ligação rígida no arranque de sessão faz com que um crash do shell mate o compositor e todas as apps em execução.
