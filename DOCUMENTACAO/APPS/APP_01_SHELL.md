# APP_01 — Azulejo Shell (`azulejo-shell`)

## 1. Identificação
- **Nome da aplicação:** Azulejo Shell (`azulejo.start`, binário `azulejo-shell`)
- **Objetivo:** Interface principal do sistema operativo: ecrã inicial com Live Tiles, lista de apps, ecrã de bloqueio com PIN e Glance OLED, Centro de Ação, seletor de apps abertas, ecrã de PIN do SIM e todas as páginas de Definições.
- **Público-alvo:** Utilizador final do telemóvel (sempre ativa enquanto a sessão corre).
- **Responsabilidade no ecossistema:** Lançador de apps, gestor visual de definições do utilizador, ponte visual de notificações, pedidos de permissões (`azulejo-system`) e bloqueio de ecrã.
- **Tecnologias:** Rust + Slint `1.19`, Wayland (`labwc`), `crates/azulejo`, `crates/notifications`.

## 2. Estrutura de pastas e ficheiros
- `shell/Cargo.toml`, `shell/build.rs`
- `shell/src/`: `main.rs`, `lib.rs`, `start.rs`, `settings.rs`, `behind.rs`, `notices.rs`, `sim.rs`, `sound.rs`, `system.rs`, `system/{modem.rs, tools.rs, wifi.rs}`
- `shell/ui/`: `main.slint`, `start.slint`, `apps.slint`, `lock.slint`, `panel.slint`, `parts.slint`, `settings.slint`, `sim.slint`, `icons/`
- `shell/lang/`: `ar.po`, `bn.po`, `es.po`, `fr.po`, `hi.po`, `id.po`, `pt.po`, `ru.po`, `zh.po` (10 idiomas completos)
- `shell/tests/shell.rs`

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Ecrã Inicial com Live Tiles (3 tamanhos, mover, redimensionar, afixar/desafixar) | Implementada e validada | `shell/ui/start.slint`, `shell/src/start.rs`, `shell/tests/shell.rs` |
| Pastas de Live Tiles (pré-visualização 2×2 + gaveta inline expansível) | Implementada e validada | `Pinned` em `start.rs` + `start.slint` |
| Transparência de tiles + foto de fundo + "Mostrar mais tiles" | Implementada e validada | `behind.rs`, `settings.slint`, `start.json` |
| Lista de Apps + pesquisa + grelha alfabética A–Z + Adicionadas recentemente | Implementada e validada | `shell/ui/apps.slint` |
| Modo de uma mão (Reachability ao segurar Início) | Implementada e validada | `shell/ui/main.slint` |
| Seletor de Apps abertas (segurar Voltar) | [!] Necessita correção/validação | UI implementada em `main.slint`, mas depende de `labwc`/compositor para foco/fecho real de janelas externas |
| Ecrã de Bloqueio (PIN, backoff em RAM, foto de fundo, Glance OLED) | [!] Implementada, necessita correção | PIN e backoff funcionam na sessão, mas **backoff perde-se ao reiniciar** (sem chip de segurança) e **não desbloqueia encriptação de disco** |
| Ecrã de PIN do SIM | Implementada e validada | `shell/src/sim.rs`, `shell/ui/sim.slint`, ligado ao `azulejo-modemd` |
| Centro de Ação (4→12 atalhos rápidos + notificações) | [!] Parcialmente funcional | Wi-Fi, Dados, Modo Avião, Horas de Silêncio, Poupança, Brilho, Alto Contraste funcionam; **Hotspot** e **Localização** reportam honestamente indisponível; **Bluetooth** sem ecrã de emparelhamento |
| Definições categorizadas + pesquisa ao vivo (Sistema, Rede, Personalização, Hora/Idioma, Privacidade) | Implementada e validada | `shell/ui/settings.slint` (30 secções pesquisáveis), 10 idiomas |
| Vida/saúde da bateria (ciclos, saúde, temp, poupança aos 20%) | [?] Necessita validação em hardware | Lê `/sys/class/power_supply/*`; validado em testes sintéticos, falta validar leitura completa no Pixel 7 Pro |
| Controlo de volume e modo silêncio (`sound.rs`) | [?] Necessita validação em hardware | Ligado ao `azulejo-audiod`; falta popup visual global (Volume HUD) ao premir teclas físicas |
| Diálogo de pedidos de permissão (`azulejo-system` `questions`) | Implementada e validada | Ligado ao socket `owner` de `azulejo-system` |
| Menu Power (segurar Power → Desligar / Reiniciar / Emergência) | Por implementar | Não existe UI de menu Power |
| Captura de ecrã (`Power + Vol-`) | Por implementar | Não existe atalho nem serviço de captura |
| Assistente de primeira configuração (OOBE) | Por implementar | Configuração inicial ainda feita no `recovery/` via `firstboot.conf` |
| Controlos de multimédia no ecrã de bloqueio | Por implementar | Sem `MediaSession` |
| Indicadores de privacidade (Mic / Câmara / GPS ativos) | Por implementar | Não existem na `StatusBar` nem no `azulejo-chrome` |

## 4. APIs, integrações e persistência
- **Lê/escreve:** `~/.config/azulejo/start.json`, `~/.local/share/azulejo/permissions.json`, `/run/azulejo-modem/{state.json,socket}`, `/run/azulejo-audio/socket`, `/run/azulejo-notifications/`, `$XDG_RUNTIME_DIR/azulejo-power`, `$XDG_RUNTIME_DIR/azulejo-system/owner`, `nmcli` (Wi-Fi), `timedatectl`, `/sys/class/backlight/*`, `/sys/class/power_supply/*`.
- **CLI IPC:** `azulejo-shell [home|lock|search|sim-pin|open <id> <arg>]`.

## 5. Erros, riscos e débito técnico identificados
- Se `azulejo-shell` falhar 5 vezes seguidas em < 10 s, `/usr/lib/azulejo/desktop` termina com código `1` e derruba o `labwc` inteiro (matando todas as apps abertas).
- `Hotspot`, `Bluetooth` (emparelhamento), `eSIM` (QR), `OTA` e `Reposição de fábrica` ainda não estão ligados nas Definições.
- `shell/src/lib.rs` concentra demasiada lógica de ligação (>1100 linhas).

## 6. Dependências
`crates/azulejo`, `azulejo-modemd`, `azulejo-power`, `azulejo-audiod`, `azulejo-notifyd`, `azulejo-system`, `NetworkManager`, `systemd-timedated`.

## 7. Checklist para conclusão
- [ ] Ligar UI de emparelhamento Bluetooth (`azulejo-btd`) nas Definições.
- [ ] Ligar UI de atualizações OTA (`azulejo-updated`) e gestão de permissões ao vivo (`azulejo-system`).
- [ ] Adicionar Volume HUD, Menu Power, Screenshot (`Power + Vol-`) e pontos de privacidade.
- [ ] Implementar modo seguro se `azulejo-shell` falhar em loop, sem derrubar `labwc`.
- [ ] Adicionar OOBE (Setup Wizard) e MediaSession no ecrã de bloqueio.
