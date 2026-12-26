# Auditoria de Débito Técnico — AzulejoOS

> **Base da auditoria:** `origin/main` (commit `d99d782`).

Este documento identifica dívida arquitetural, código legado, duplicações, dependências frágeis e pontos de manutenção que aumentam o custo de evolução do projeto.

---

## 1. Débito Arquitetural e Estrutural

| Área | Débito Identificado | Evidência | Impacto na Evolução |
|---|---|---|---|
| **Monólito no Shell** | `shell/src/lib.rs` concentra demasiado estado e lógica de UI (Home, App List, LockScreen, Settings, Notification Shade, SIM PIN, Wi-Fi, BT, Updates) num ficheiro muito extenso. | `shell/src/lib.rs` | Dificulta manutenção, aumenta conflitos de merge e torna o shell mais propenso a regressões. |
| **Acoplamento a Omamobile e Pixel 7 Pro** | Referências residuais em `base/`, `system/files/units/azulejo-{firstboot,modem,firmware}.service` (`/etc/omamobile/*`, `gs201-cheetah.bin`) e dependência das imagens `boot`/`vendor_boot` da Omamobile no `recovery/`. | `system/files/units/`, `base/`, `recovery/README.md` | Impede independência total e bloqueia o port limpo para outros telemóveis. |
| **Persistência heterogénea em JSON plano** | Todas as apps (Contactos, Mensagens, Histórico de Chamadas, Calendário, Notas, Tarefas, Música, Gravações, Mapas) reescrevem ficheiros JSON inteiros a cada alteração. | `apps/*/src/model.rs` | Escala mal com milhares de SMS/contactos/faixas; sem índices nem pesquisa full-text eficiente; aumenta escrita em flash (eMMC/UFS). |
| **Código legado no repositório** | Diretórios históricos `plugin/`, `sdk/` e `preview/` (antigo protótipo Python/QML) continuam na raiz do repositório ao lado do workspace Rust/Slint. | Raiz do repo (`plugin/`, `sdk/`, `preview/`) | Gera confusão para novos programadores e agentes de IA sobre qual é o código ativo. |
| **Broker acoplado a ficheiros internos de apps** | `crates/system/src/broker.rs` lê diretamente `azulejo.calendar/events.json` em vez de usar um contrato de armazenamento/serviço comum. | `crates/system/src/broker.rs` | Impede refatoração independente do modelo de dados de `apps/calendar`. |

---

## 2. Débito em Aplicações e SDK

| Área | Débito Identificado | Evidência | Solução Recomendada |
|---|---|---|---|
| **Internacionalização (i18n) inconsistente** | 7 apps antigas + `shell` têm 10 idiomas; 9 apps recentes (`browser, camera, clock, calendar, calculator, weather, music, tasks, recorder, maps`) só têm `pt.po`; `recovery` só tem inglês. | `apps/*/lang/`, `apps/*/azulejo.json` | Criar script/teste de CI obrigatório que falhe o build se qualquer app não tiver os 10 idiomas sincronizados. |
| **Binários CLI externos em vez de bibliotecas Rust** | `apps/weather` e `apps/maps` chamam `curl`; `apps/files` chama `df`; `apps/music` e `apps/recorder` chamam `pw-play`/`ffplay`/`aplay`/`pw-record`/`arecord`. | `apps/{weather,maps,files,music,recorder}/src/` | Introduzir cliente HTTP Rust partilhado no workspace, `statvfs` em `files`, e backend PipeWire/decodificador nativo em `music`/`recorder`. |
| **Helpers fora de lugar no SDK** | Múltiplas apps (`weather`, `tasks`, `recorder`, `maps`) importam `azulejo::phone::now_ms()` apenas para obter um timestamp UNIX em milissegundos. | `apps/{weather,tasks,recorder,maps}/src/` | Mover `now_ms()` para `azulejo::time::now_ms()` (ou `azulejo::dates`) e adicionar `today_local_iso()` para evitar bugs UTC como em `apps/tasks`. |
| **Ignorar erros de persistência (`let _ = self.save()`)** | `apps/music` e `apps/maps` descartam silenciosamente o retorno booleano de `save()`/`save_viewport()` em vários caminhos. | `apps/music/src/library.rs`, `apps/maps/src/lib.rs` | Propagar erros de I/O e mostrar aviso discreto (`invoke_say`) em caso de disco cheio ou falha de permissão. |
| **Simulação vs Hardware real** | `apps/camera`, `apps/maps` (GNSS) e `apps/recorder` (fallback WAV mudo) usam fallbacks silenciosos pensados para testes em PC que podem mascarar falhas reais no telemóvel. | `apps/{camera,maps,recorder}/src/` | Separar estritamente `cfg!(test)` / `azulejo::simulated()` de falhas reais de hardware, exibindo diagnóstico claro em produção. |

---

## 3. Débito de Testes, CI e Operação

1. **Testes de hardware vs PC:** Excelente cobertura de testes unitários e de UI em PC (`cargo test` nos 17 crates e 16 apps), mas ainda faltam testes automatizados *end-to-end* em dispositivo real (ou QEMU ARM64) para:
   - Arranque completo `systemd` + `labwc` + `azulejo-shell`;
   - Sandbox real (`bwrap` + `Landlock` + `seccomp`) com `apps/browser`;
   - Novo layout GPT único do `recovery/`;
   - Fluxo completo de atualização OTA + rollback.
2. **Versões dessincronizadas em `azulejo.json`:** Algumas apps declaram `"version": "0.2.0"` enquanto o projeto caminha para `0.3.0`. Automatizar a sincronização com a versão do workspace (`Cargo.toml`).
3. **Sem auditoria automática de segurança em CI:** Recomenda-se adicionar `cargo audit` / `cargo deny` no GitHub Actions para detetar vulnerabilidades em dependências (especialmente no motor web `crates/web` e `recovery/net`).
