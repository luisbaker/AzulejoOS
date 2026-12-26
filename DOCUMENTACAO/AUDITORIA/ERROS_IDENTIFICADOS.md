# Erros e Problemas Identificados — AzulejoOS

> **Base da auditoria:** `origin/main` (commit `d99d782`), verificado diretamente no código-fonte de `shell/`, `apps/`, `crates/`, `recovery/` e `system/`.

Este documento cataloga **erros confirmados, funcionalidades quebradas, botões sem ação real e inconsistências de implementação** detetados durante a auditoria individual das 18 aplicações e dos 17 crates.

---

## 1. Erros Críticos (Bloqueadores Funcionais ou de Privacidade/Segurança)

| ID | Área / App | Problema Confirmado | Evidência no Código | Impacto |
|---|---|---|---|---|
| **ERR-01** | `crates/modem` + `apps/phone` | **Chamadas sem áudio (sem voz bidirecional):** A sinalização IMS (VoLTE) marca e atende, mas a rota de áudio AoC ↔ S5300 não existe. A ação `audio` (mute/altifalante) devolve sempre erro. | `crates/modem/src/service.rs:282,367` (`Err("Calls have no sound yet")`) | O telefone não consegue realizar chamadas utilizáveis; botões *Mute* e *Speaker* na app Telefone falham sempre. |
| **ERR-02** | `crates/modem` + `apps/phone` | **Chamadas de emergência recusadas:** Números como `112` e `911` são explicitamente recusados; sem fallback CS 2G/3G nem localização AML. | `crates/modem/src/service.rs` (`"emergency_calls": false`), `apps/phone` | Impede o uso do dispositivo como telemóvel principal seguro. |
| **ERR-03** | `crates/sandbox` + `apps/browser` | **Browser e todas as 16 apps nativas correm SEM sandbox:** O `bubblewrap`/`Landlock`/`seccomp` só envolve apps de terceiros (`packages::outside`). O navegador web corre com as permissões totais do utilizador dono (`azulejo-system/owner`). | `crates/sandbox/src/`, `shell/src/` | Uma vulnerabilidade no motor web compromete todos os dados do utilizador e pode falar diretamente com sockets de sistema. |
| **ERR-04** | `apps/recorder` | **Botão "Pausar" não pausa o microfone (bug de privacidade):** `pause_recording()` muda o estado na UI e para o cronómetro, mas deixa `pw-record`/`arecord` a gravar continuamente em segundo plano. | `apps/recorder/src/model.rs:254-269` | Grava áudio do utilizador enquanto a interface afirma que a gravação está em pausa. |
| **ERR-05** | `apps/music` | **Pausa destrutiva + duração hardcoded a 3:00 (`180s`):** Pausar mata `pw-play`/`ffplay`/`aplay` com `kill()`, e retomar reinicia a faixa do segundo `0:00` enquanto a barra de progresso avança com base em `180s` fixos para todos os formatos exceto `.wav`. | `apps/music/src/library.rs` (`DEFAULT_DURATION_SECS`, `toggle_play`, `AudioBackend::stop`) | Impossível pausar/retomar uma música corretamente; faixas com >3 min são cortadas aos 3:00. |
| **ERR-06** | `apps/maps` | **Mapa não renderiza tiles OpenStreetMap:** A app descarrega PNGs para `tiles/{z}/{x}/{y}.png`, mas o ecrã apenas desenha marcadores sobre uma grelha geométrica abstrata sem mostrar o mapa real. | `apps/maps/src/lib.rs` (`sync_ui`) | A função principal da app de Mapas (ver o mapa) não está operacional. |
| **ERR-07** | `system/files/units/` | **Crash do `azulejo-shell` derruba o compositor Wayland (`labwc`):** A sessão gráfica depende do processo do shell sem supervisão/recuperação independente. | `system/files/units/azulejo-session@.service`, `shell/src/` | Um panic na UI termina todas as apps abertas pelo utilizador. |

---

## 2. Erros Altos (Funcionalidades Incompletas ou Comportamento Incorreto)

| ID | Área / App | Problema Confirmado | Evidência no Código | Impacto |
|---|---|---|---|---|
| **ERR-08** | `apps/camera` | **Captura real de hardware pendente / fallback simulado:** A UI estilo Lumia (ISO, obturador, foco, EV) existe, mas o bring-up real da câmara (ISP/libcamera no Pixel 7 Pro) ainda não está concluído; em hardware sem driver cai em modo de simulação/stub. | `apps/camera/src/` | Câmara inutilizável para fotografias reais no dispositivo alvo até ao bring-up V4L2/libcamera. |
| **ERR-09** | `apps/recorder` | **Paragem por `SIGKILL` + fallback silencioso para WAV de silêncio:** `stop_child` usa `child.kill()` (pode corromper cabeçalho WAV); se `pw-record`/`arecord` falharem, grava um ficheiro WAV silencioso sem avisar o utilizador. | `apps/recorder/src/model.rs:58-63,290-303` | Utilizador perde gravações importantes sem receber aviso de erro. |
| **ERR-10** | `apps/maps` | **Bloqueio da UI em chamadas de rede síncronas + rotas limitadas a 21 locais:** `fetch_nominatim()` e `fetch_osrm_route()` correm `curl` na thread principal do Slint (`--max-time 5`); `resolve_place()` não consulta Nominatim ao calcular rotas. | `apps/maps/src/lib.rs:283,380`, `apps/maps/src/model.rs:640` | Interface congela até 5s; impossível traçar rotas para moradas reais fora da lista pré-definida. |
| **ERR-11** | `crates/azulejo` + `crates/system` | **`azulejo::open_app()` devolve sempre `false` em apps sandboxed:** Apps de terceiros não conseguem abrir outras apps (nem links/contactos/ficheiros) através do broker. | `crates/azulejo/src/lib.rs`, `crates/system/src/broker.rs` | Bloqueia fluxos inter-app para qualquer app de terceiros. |
| **ERR-12** | `crates/azulejo` + `crates/system` | **5 permissões declaradas não são servidas pelo broker:** `Permission::served()` devolve `false` para `Calls`, `Texts`, `Position`, `Alarms` e `Background`. | `crates/azulejo/src/permissions.rs`, `crates/system/src/broker.rs` | Apps não conseguem pedir/usar permissões de chamadas, SMS, localização, alarmes ou tarefas em background via broker. |
| **ERR-13** | `apps/clock` + `apps/calendar` | **Permissões omitidas nos manifestos `azulejo.json`:** `apps/clock/azulejo.json` não declara `"alarms"`, e `apps/calendar/azulejo.json` não declara `"alarms"` nem `"notifications"`. | `apps/clock/azulejo.json`, `apps/calendar/azulejo.json` | Quando o sandboxing for ativado para apps nativas, Clock e Calendar perderão acesso a alarmes e notificações. |
| **ERR-14** | `apps/tasks` | **`today_iso()` usa data UTC em vez da hora local:** Compara datas de vencimento usando `SystemTime::now()` em UTC. | `apps/tasks/src/model.rs:59` | Tarefas mudam de dia ou ficam "atrasadas" várias horas cedo/tarde fora de UTC+0. |

---

## 3. Erros Médios (UI, Usabilidade, Internacionalização e Portabilidade)

| ID | Área / App | Problema Confirmado | Evidência no Código | Impacto |
|---|---|---|---|---|
| **ERR-15** | 9 apps nativas + `recovery` | **Faltam 8 dos 10 idiomas obrigatórios:** `browser`, `camera`, `clock`, `calendar`, `calculator`, `weather`, `music`, `tasks` e `recorder` + `maps` só têm `lang/pt.po` (faltam `ar, bn, es, fr, hi, id, ru, zh` e `names` em `azulejo.json`). O `recovery` só tem inglês. | `apps/*/lang/`, `apps/*/azulejo.json`, `recovery/app/src/menu.rs` | Quebra a regra do projeto de suportar os 10 idiomas mais falados do mundo. |
| **ERR-16** | `apps/weather` | **Sem remoção de cidades personalizadas e sem refresh automático ao trocar de cidade:** Cidades adicionadas manualmente ficam permanentemente na lista; trocar de cidade mostra cache da cidade anterior até o utilizador premir atualizar. | `apps/weather/src/lib.rs:195-210` | Experiência confusa ao gerir múltiplas cidades. |
| **ERR-17** | `apps/files` | **Dependência de `df` externo e ausência de File Picker do sistema:** Usa `Command::new("df")` para espaço livre; outras apps não conseguem pedir um ficheiro de forma segura. | `apps/files/src/` | Quebra em sandbox restrita; acoplamento ao ambiente GNU/coreutils. |
| **ERR-18** | `system/files/units/` | **Hardcode de hardware Pixel 7 Pro e referências `/etc/omamobile/*`:** `azulejo-firmware.service` referencia diretamente `brcmfmac4389c1-pcie.google,gs201-cheetah.bin`; `azulejo-firstboot.service` e `azulejo-modem.service` referenciam `/etc/omamobile/*`. | `system/files/units/azulejo-{firmware,firstboot,modem}.service` | Quebra a portabilidade multi-dispositivo e viola a independência face ao projeto Omamobile. |
| **ERR-19** | `recovery/` | **Novo layout GPT (`system` + `data`) não validado em hardware real:** Documentado no `recovery/README.md` como testado apenas em PC. | `recovery/README.md` | Risco de falha de arranque ou perda de partição no primeiro teste em Pixel 7 Pro real. |
| **ERR-20** | `apps/weather`, `apps/maps` | **Dependência do binário externo `curl` para HTTP:** Invocam `Command::new("curl")` diretamente em vez de usar cliente HTTP Rust. | `apps/weather/src/model.rs:274`, `apps/maps/src/model.rs:429` | Falha dentro de sandboxes sem `curl` montado; sem pool de ligações nem cancelamento limpo. |
