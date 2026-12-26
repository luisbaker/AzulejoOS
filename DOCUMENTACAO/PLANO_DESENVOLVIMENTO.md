# Plano de Desenvolvimento — AzulejoOS

> **Base da auditoria:** `origin/main` (commit `d99d782`).  
> **Objetivo:** Levar o AzulejoOS do protótipo funcional atual para uma **versão 1.0 estável, segura e utilizável no dia-a-dia** como sistema operativo móvel independente e multi-dispositivo.

---

## Mapa de Dependências entre Fases

```mermaid
flowchart TD
    F1["FASE 1: Correção de Erros Críticos<br/>(Áudio VoLTE, Sandbox Browser, Pausa Recorder, Hardening, Shell Crash)"]
    F2["FASE 2: Conclusão de Funcionalidades Existentes<br/>(Tiles Maps, Motor Music/Recorder, 10 Idiomas, Manifestos, HTTP Rust)"]
    F3["FASE 3: Funcionalidades em Falta<br/>(Emergência 112/911, Encriptação LUKS2/fscrypt, Câmara libcamera, GNSS, MMS)"]
    F4["FASE 4: Integração entre Aplicações<br/>(Broker completo, File Picker SCM_RIGHTS, Share Sheet, Audio Focus, OTA Rollback)"]
    F5["FASE 5: Segurança, Performance e Multi-Device<br/>(cgroup v2 Freezer/OOM, Zero Omamobile, Debug Auth, Keystore, SQLite)"]
    F6["FASE 6: Testes Completos<br/>(E2E ARM64/Hardware, Privacidade, Stress RAM/Bateria, CI i18n+Audit)"]
    F7["FASE 7: Preparação para Produção (v1.0)<br/>(Assinatura Ed25519, Provisionamento Recovery, Docs & Release)"]

    F1 --> F2
    F1 --> F3
    F2 --> F4
    F3 --> F4
    F4 --> F5
    F5 --> F6
    F6 --> F7
```

---

## FASE 1 — Correção de Erros Críticos (Bloqueadores Imediatos)

> **Foco:** Resolver falhas graves de segurança, privacidade e funcionalidade básica confirmadas no código.

| # | Tarefa | Módulo / App | Dependências | Critério de Conclusão |
|---|---|---|---|---|
| 1.1 | **Ligar caminho de áudio de chamadas (AoC ↔ S5300)** e habilitar `mute` / `speaker` | `crates/modem`, `crates/audio`, `apps/phone` | Driver ALSA/AoC ativo | Chamada real com voz bidirecional; remoção de `Err("Calls have no sound yet")`. |
| 1.2 | **Corrigir pausa real do microfone** e paragem limpa (`SIGTERM`/nativo) no Gravador | `apps/recorder` | Nenhuma | Pausar fecha/pausa efetivamente a captura; erro real reportado se microfone falhar. |
| 1.3 | **Ativar `crates/sandbox` em `apps/browser`** (prioridade #1 de segurança) | `crates/sandbox`, `shell`, `apps/browser` | Nenhuma | Browser corre isolado em `bwrap` + `Landlock` + `seccomp` sem acesso a `~/` nem `owner` socket. |
| 1.4 | **Endurecer os 7 daemons `systemd`** (utilizadores dedicados + `ProtectSystem=strict` + `CapabilityBoundingSet` + `MemoryMax`) | `system/files/units/` | Nenhuma | `systemd-analyze security` < 3.0 em todos os serviços `azulejo-*` sem regressões. |
| 1.5 | **Desacoplar ciclo de vida de `azulejo-shell` e `labwc`** | `system/files/units/azulejo-session@.service` | Nenhuma | Reiniciar `azulejo-shell` após crash não fecha `labwc` nem as apps abertas. |

---

## FASE 2 — Conclusão das Funcionalidades Existentes

> **Foco:** Terminar tudo o que já tem UI ou estrutura criada, eliminando stubs e comportamentos parciais.

| # | Tarefa | Módulo / App | Dependências | Critério de Conclusão |
|---|---|---|---|---|
| 2.1 | **Renderizar tiles PNG OpenStreetMap** no canvas de `apps/maps` + mover Nominatim/OSRM para threads background + geocoding em rotas | `apps/maps` | Nenhuma | Mapa real desenhado em zoom 2–18 (online e offline); UI nunca congela em pesquisa/rotas. |
| 2.2 | **Substituir `pw-play`/`ffplay` por motor de áudio nativo** em `apps/music` (pausa real, seek, duração real, tags ID3/Vorbis/FLAC, capas) | `apps/music` | Nenhuma | Pausar e retomar continua no segundo exato; duração real de MP3/FLAC/OGG/Opus. |
| 2.3 | **Completar os 10 idiomas obrigatórios** nas 9 apps em falta (`browser, camera, clock, calendar, calculator, weather, music, tasks, recorder, maps`) e localizar `recovery/` | `apps/*/lang/`, `recovery/` | Nenhuma | 100% das strings traduzidas nos 10 idiomas; teste de CI valida todas as apps. |
| 2.4 | **Corrigir bugs pontuais de apps:** `today_iso()` em hora local (`tasks`), remoção de cidades e auto-refresh (`weather`), permissões em `clock`/`calendar` (`azulejo.json`), `statvfs` em vez de `df` (`files`) | `apps/{tasks,weather,clock,calendar,files}` | Nenhuma | Testes unitários e de UI passam para todos os casos corrigidos. |
| 2.5 | **Substituir `Command::new("curl")` por cliente HTTP Rust** partilhado no workspace | `apps/{weather,maps}`, `crates/` | Nenhuma | Zero invocações de `curl` ou `df` em `apps/`. |
| 2.6 | **Validar layout GPT único (`system` + `data`) e instalação Wi-Fi** em Pixel 7 Pro real | `recovery/` | Hardware de teste | Instalação completa via USB e Wi-Fi validada em hardware sem perda de `data` em upgrades. |

---

## FASE 3 — Desenvolvimento das Funcionalidades em Falta

> **Foco:** Construir as capacidades essenciais que ainda não existem no sistema.

| # | Tarefa | Módulo / App | Dependências | Critério de Conclusão |
|---|---|---|---|---|
| 3.1 | **Chamadas de emergência (`112` / `911`)** com botão no ecrã de bloqueio + fallback CS + AML | `crates/modem`, `apps/phone`, `shell` | Fase 1.1 | Fluxo de emergência operacional a partir do LockScreen e sem SIM. |
| 3.2 | **Encriptação da partição `data` (LUKS2 ou `fscrypt`)** + persistência de tentativas de PIN (Titan M2 / hardware) | `recovery/`, `system/`, `shell` | Fase 2.6 | Dados ilegíveis em repouso sem PIN; reinício não limpa contador de tentativas falhadas. |
| 3.3 | **Bring-up real da Câmara (`libcamera` / V4L2)** + gravação/reprodução de vídeo em `apps/camera` e `apps/photos` | `apps/camera`, `apps/photos` | Drivers kernel | Fotos JPEG/RAW reais com controlos Lumia e vídeos com áudio reproduzidos na Galeria. |
| 3.4 | **Daemon GNSS (`azulejo-locationd`)** e ligação real em `apps/maps` | `crates/sensors` (ou novo crate), `apps/maps` | Bring-up GNSS | Fix GPS/Galileo funcional apenas com consentimento explícito. |
| 3.5 | **Suporte MMS (envio/receção de imagens)** + pesquisa de mensagens em `apps/messages` | `crates/modem`, `apps/messages` | APN secundário | Envio e receção de fotos por MMS validados em rede real. |
| 3.6 | **Indicadores de privacidade na StatusBar** (microfone, câmara, localização) | `shell`, `crates/audio`, `crates/system` | Fase 1.2, 3.3, 3.4 | Ponto/ícone acende sempre que qualquer processo abre microfone, câmara ou GNSS. |

---

## FASE 4 — Integração entre Aplicações e Serviços

> **Foco:** Completar o broker e unificar a comunicação inter-app dentro da sandbox.

| # | Tarefa | Módulo / App | Dependências | Critério de Conclusão |
|---|---|---|---|---|
| 4.1 | **Completar o Broker (`crates/system/src/broker.rs`):** servir `Calls`, `Texts`, `Position`, `Alarms`, `Background` e desacoplar leitura direta de `calendar/events.json` | `crates/system`, `crates/azulejo` | Fases 2.4, 3.4 | `Permission::served()` devolve `true` para todas as permissões declaradas. |
| 4.2 | **Habilitar `azulejo::open_app()`, File/Photo Picker (`SCM_RIGHTS`), Share Sheet e Clipboard seguro** | `crates/system`, `crates/azulejo`, `shell`, `apps/{files,photos}` | Fase 4.1 | Apps sandboxed partilham e escolhem ficheiros/fotos sem permissão global `files`. |
| 4.3 | **Colocar todas as 16 apps nativas dentro de `crates/sandbox`** | `crates/sandbox`, `shell`, `apps/*` | Fases 1.3, 2.5, 4.1, 4.2 | Todas as apps (nativas e terceiros) correm isoladas com privilégio mínimo. |
| 4.4 | **Audio Focus + MediaSession** (`azulejo-audiod` ↔ `modemd` ↔ `music` ↔ `recorder` ↔ `shell` LockScreen) | `crates/audio`, `crates/modem`, `apps/{music,recorder}`, `shell` | Fases 1.1, 2.2 | Música pausa em chamadas/alarmes e mostra controlos no ecrã de bloqueio. |
| 4.5 | **Lembretes de `apps/tasks` e `apps/calendar`** integrados com `azulejo-alarmd` e `azulejo-notifyd` | `apps/{tasks,calendar}`, `crates/alarms`, `crates/notifications` | Fase 4.1 | Notificações disparam na hora marcada mesmo com as apps fechadas. |
| 4.6 | **Ciclo completo OTA + `boot-confirm` + rollback seguro** entre `azulejo-updated` e `recovery/` | `crates/updater`, `recovery/`, `system/` | Fase 2.6 | Falha de arranque após OTA reverte automaticamente sem precisar de cabo USB. |

---

## FASE 5 — Segurança Avançada, Performance e Independência Multi-Device

> **Foco:** Maturidade de sistema operativo, bateria, RAM e remoção total de dependências externas.

| # | Tarefa | Módulo / App | Dependências | Critério de Conclusão |
|---|---|---|---|---|
| 5.1 | **Isolamento `cgroup v2` por app + App Freezer + Mobile OOM Killer** | `crates/system`, `crates/power`, `shell` | Fase 4.3 | Apps em background congelam automaticamente; OOM preserva sempre `labwc` e `shell`. |
| 5.2 | **Proteger `azulejo-debug.socket` atrás de ecrã desbloqueado + confirmação** | `system/files/units/`, `shell` | Fase 3.2 | SSH USB recusado enquanto o telemóvel estiver bloqueado. |
| 5.3 | **Eliminar 100% de restos Omamobile e hardcodes Pixel 7 Pro** (`/etc/omamobile/*`, `gs201-cheetah.bin`, integrar `recovery/vendor` no instalador) | `system/`, `base/`, `recovery/vendor/`, `device/` | Fase 2.6 | `grep -ri omamobile system/ crates/ apps/ shell/` sem resultados; perfis limpos em `device/`. |
| 5.4 | **Modularizar `shell/src/lib.rs`** e remover diretórios legados (`plugin/`, `sdk/`, `preview/`) | `shell/`, raiz do repo | Nenhuma | `shell/src/` dividido em módulos coesos; raiz limpa apenas com código ativo. |
| 5.5 | **Keystore de sistema (`azulejo-keystored`) + migração seletiva JSON → SQLite** (SMS, Contactos, Histórico de Chamadas, Biblioteca de Música) | `crates/`, `apps/{messages,contacts,phone,music}` | Fase 3.2 | Pesquisa instantânea em >10.000 mensagens/faixas; segredos cifrados no keystore. |

---

## FASE 6 — Testes Completos e Garantia de Qualidade

> **Foco:** Verificação sistemática em CI e em dispositivo real antes de declarar estabilidade.

| # | Tarefa | Escopo | Critério de Conclusão |
|---|---|---|---|
| 6.1 | **Suite de CI obrigatória:** `cargo test` (todos os crates/apps), cobertura dos 10 idiomas em todas as apps, `cargo audit` / `cargo deny`, verificação de manifestos `azulejo.json` | `.github/workflows/` | Pipeline verde obrigatório em todos os PRs. |
| 6.2 | **Testes E2E de segurança e sandbox:** tentativa de leitura fora da sandbox por `apps/browser`, teste de `systemd-analyze security`, teste de bloqueio `azulejo-debug.socket` | `tests/` | 100% dos testes de isolamento e negação de acesso passam. |
| 6.3 | **Testes de campo em hardware real (Pixel 7 Pro + 2.º dispositivo):** 72h de uso contínuo (chamadas VoLTE, 5G NSA/SA, SMS/MMS, Wi-Fi, BT, câmara, GPS, suspensão/bateria, OTA + rollback) | Hardware real | Zero crashes do shell, autonomia aceitável em standby, zero perda de dados. |

---

## FASE 7 — Preparação para Produção (v1.0)

> **Foco:** Distribuição segura, instalação sem fricção e documentação final para utilizadores e programadores.

| # | Tarefa | Escopo | Critério de Conclusão |
|---|---|---|---|
| 7.1 | **Assinatura criptográfica Ed25519 obrigatória** em todas as imagens OTA, recovery e pacotes de terceiros | `crates/updater`, `recovery/`, `crates/system` | Imagens não assinadas ou adulteradas são rejeitadas automaticamente. |
| 7.2 | **Instalador / Provisionamento autónomo no `recovery`** (extração de firmware via `recovery/vendor` sem depender de PC Linux) | `recovery/` | Utilizador instala AzulejoOS completo em <10 minutos. |
| 7.3 | **Publicação do SDK estável (`azulejo` 1.0)** com documentação de APIs internas, permissões, exemplos e guia de port para novos dispositivos | `docs/`, `site/`, `crates/azulejo` | Programador externo consegue criar, testar e instalar uma app sandboxed seguindo apenas a documentação. |
| 7.4 | **Release v1.0** com notas de lançamento, checksums assinados e site atualizado | `site/`, GitHub Releases | Release v1.0 publicada e verificada. |

---

## Checklist Geral de Acompanhamento do Projeto

### Núcleo do Sistema e Segurança
- [ ] Áudio de chamadas VoLTE/VoNR (`AoC ↔ S5300`) funcional
- [ ] Chamadas de emergência (`112` / `911`) + botão no LockScreen
- [ ] Encriptação de partição `data` (LUKS2 / `fscrypt`) + limite persistente de PIN
- [ ] `apps/browser` e todas as 16 apps nativas a correr dentro de `crates/sandbox`
- [ ] 7 daemons `systemd` endurecidos (não-root + diretivas `Protect*`)
- [ ] `azulejo-debug.socket` protegido pelo estado de bloqueio do ecrã
- [ ] `cgroup v2` por app + App Freezer + Mobile OOM Killer
- [ ] `azulejo-shell` isolado de falhas do compositor `labwc`
- [ ] Broker com todas as permissões servidas + `open_app` + File Picker (`SCM_RIGHTS`) + Share Sheet + Clipboard
- [ ] OTA com assinatura Ed25519 + `boot-confirm` + rollback automático
- [ ] Zero referências Omamobile / hardcodes Pixel 7 Pro fora de `device/`

### Aplicações (18/18)
- [ ] `APP_01` Shell (`azulejo-shell`) — modularizar `lib.rs`, indicadores de privacidade, MediaSession no LockScreen
- [ ] `APP_02` Phone (`azulejo.phone`) — áudio de chamadas, mute/speaker reais, chamadas de emergência
- [ ] `APP_03` Messages (`azulejo.messages`) — MMS, pesquisa, anexo via Photo Picker
- [ ] `APP_04` Contacts (`azulejo.contacts`) — CardDAV opcional, partilha vCard via Share Sheet
- [ ] `APP_05` Browser (`azulejo.browser`) — **sandbox obrigatório**, downloads via File Picker, 10 idiomas
- [ ] `APP_06` Camera (`azulejo.camera`) — bring-up `libcamera`/V4L2 real, gravação de vídeo, 10 idiomas
- [ ] `APP_07` Photos (`azulejo.photos`) — reprodução de vídeo, Photo Picker `SCM_RIGHTS`, Share Sheet
- [ ] `APP_08` Files (`azulejo.files`) — substituir `df` por `statvfs`, File Picker do sistema
- [ ] `APP_09` Clock (`azulejo.clock`) — adicionar permissão `"alarms"` no manifesto, 10 idiomas
- [ ] `APP_10` Calendar (`azulejo.calendar`) — adicionar `"alarms"`/`"notifications"`, lembretes reais, 10 idiomas
- [ ] `APP_11` Notes (`azulejo.notes`) — partilha via Share Sheet, pesquisa melhorada
- [ ] `APP_12` Calculator (`azulejo.calculator`) — 10 idiomas
- [ ] `APP_13` Weather (`azulejo.weather`) — cliente HTTP Rust, remover cidade personalizada, auto-refresh, geocoding, 10 idiomas
- [ ] `APP_14` Music (`azulejo.music`) — motor de áudio nativo (pausa/seek/duração real), tags ID3/FLAC, Audio Focus/MediaSession, 10 idiomas
- [ ] `APP_15` Tasks (`azulejo.tasks`) — corrigir `today_iso()` para hora local, lembretes, pesquisa, 10 idiomas
- [ ] `APP_16` Recorder (`azulejo.recorder`) — **corrigir pausa real do microfone**, paragem limpa WAV, erro real de captura, 10 idiomas
- [ ] `APP_17` Maps (`azulejo.maps`) — renderizar tiles PNG OSM no canvas, rede assíncrona, GNSS real, 10 idiomas
- [ ] `APP_18` Recovery (`recovery/`) — validar layout GPT em hardware, `recovery/vendor` integrado, assinatura Ed25519, encriptação, 10 idiomas
