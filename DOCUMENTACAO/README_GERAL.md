# AzulejoOS — Documentação Geral e Auditoria Técnica

*Baseada no código real do commit `d99d782` (26 de dezembro de 2026). Sem alterações ao código-fonte.*

## 1. Objetivo principal do sistema

O **AzulejoOS** é um sistema operativo móvel aberto, independente e desenhado para múltiplos telemóveis (primeiro alvo de hardware: **Pixel 7 Pro / `cheetah`**, SoC `gs201`), assente em **Linux ARM64** com interface inspirada em **live tiles** e tipografia limpa, escrito integralmente em **Rust + Slint** (sem Google Play Services, sem telemetria e com substituição progressiva das últimas peças herdadas do Omamobile).

## 2. Organização do repositório

| Diretório | Função real no ecossistema |
| --- | --- |
| `apps/` (16 apps) | Aplicações nativas de utilizador em Rust + Slint (`browser`, `calculator`, `calendar`, `camera`, `clock`, `contacts`, `files`, `maps`, `messages`, `music`, `notes`, `phone`, `photos`, `recorder`, `tasks`, `weather`) |
| `shell/` | Ecrã inicial (`azulejo-shell`): Live Tiles, Pastas, Lista de Apps A–Z, Ecrã de Bloqueio + Glance OLED, Centro de Ação, Seletor de Apps, Definições e PIN do SIM |
| `recovery/` | Sistema autónomo de recuperação e instalação USB/Wi-Fi (`recovery/app`, `recovery/image`, `recovery/vendor`, `recovery/wifi`) |
| `crates/` (17 crates) | SDK (`azulejo`), build (`build`), CLI (`cli`), daemons de sistema (`modem`, `power`, `audio`, `sensors`, `alarms`, `notifications`, `bluetooth`, `updater`, `system`), interface global (`chrome`, `keyboard`, `splash`), segurança (`sandbox`) e motor web (`web`) |
| `system/` | Receita da imagem raiz (`build`, `build-inside`, `packages`), scripts de sessão (`azulejo-session`, `azulejo-desktop`, `azulejo-firstboot`, `azulejo-firmware`, `azulejo-modem`), unidades `systemd`, regras `polkit`/`udev` e teste de arranque em `systemd-nspawn` |
| `device/` | Descritores e perfis por telemóvel (`device/cheetah/audio.json`, `device.json`, relatórios de teste) |
| `tools/` | Ferramentas auxiliares offline (`tools/legacy` — leitor offline de manifestos `.xap`/`.appx`) |
| `base/` | Suporte de hardware herdado do Omamobile ainda em processo de substituição e remoção |
| `site/` | Site público estático publicado via GitHub Pages |
| `docs/` | Documentação técnica de engenharia, protocolos e roadmap |

## 3. Tecnologias utilizadas

- **Linguagem principal:** Rust (Edition 2021, workspace Cargo unificado).
- **Interface gráfica:** Slint `1.19` (`winit`, renderização `femtovg` com fallback `software` / `pixman`) + renderizador ARGB8888 próprio sobre `wl_shm` (`azulejo-splash`, `azulejo-chrome`).
- **Compositor e Wayland:** `labwc` + protocolos `zwlr_layer_shell_v1`, `zwlr_output_power_v1`, `ext_idle_notifier_v1`, `zwp_input_method_v2`, `zwp_virtual_keyboard_v1`, `wp-security-context`.
- **Base Linux:** Linux `7.3` (repositório próprio `luisbaker/linux-azulejo`), `systemd`, `NetworkManager`, `wpa_supplicant`, `PipeWire` + `WirePlumber` + ALSA UCM2, `BlueZ`, `Mesa`, `polkit`, `udev`.
- **Segurança / Sandbox:** `bubblewrap`, `Landlock` (`AbstractUnixSocket | Signal`), `seccomp` BPF, `SO_PEERCRED` e `pidfd`.
- **Persistência (Bases de Dados):** Ficheiros JSON atómicos (escrita em temporário + `rename`) em `~/.config/azulejo/` e `~/.local/share/azulejo/` (`start.json`, `permissions.json`, `events.json`, `clock.json`, `tasks.json`, `library.json`, `recordings.json`, `weather.json`, `places.json`, `notifications.json`, `updater.json`) + vCards locais (`.vcf`) + gravações WAV + cache de tiles OSM. Não existe SGBD relacional (SQLite/PostgreSQL).
- **CI/CD:** GitHub Actions (`test.yml`, `system.yml`, `recovery.yml`, `kernel.yml`, `driver.yml`, `site.yml`, `release.yml`).

## 4. Índice desta auditoria

- [ARQUITETURA_SISTEMA.md](ARQUITETURA_SISTEMA.md) — Mapa completo de arquitetura, boot, IPC, permissões e armazenamento.
- **Auditorias individuais (`APPS/`):**
  - `APP_01_SHELL.md` — `azulejo-shell` (Start, Lock, Action Center, Settings)
  - `APP_02_PHONE.md` — `azulejo.phone`
  - `APP_03_MESSAGES.md` — `azulejo.messages`
  - `APP_04_CONTACTS.md` — `azulejo.contacts`
  - `APP_05_BROWSER.md` — `azulejo.browser`
  - `APP_06_CAMERA.md` — `azulejo.camera`
  - `APP_07_PHOTOS.md` — `azulejo.photos`
  - `APP_08_FILES.md` — `azulejo.files`
  - `APP_09_CLOCK.md` — `azulejo.clock`
  - `APP_10_CALENDAR.md` — `azulejo.calendar`
  - `APP_11_NOTES.md` — `azulejo.notes`
  - `APP_12_CALCULATOR.md` — `azulejo.calculator`
  - `APP_13_WEATHER.md` — `azulejo.weather`
  - `APP_14_MUSIC.md` — `azulejo.music`
  - `APP_15_TASKS.md` — `azulejo.tasks`
  - `APP_16_RECORDER.md` — `azulejo.recorder`
  - `APP_17_MAPS.md` — `azulejo.maps`
  - `APP_18_RECOVERY.md` — `recovery/` (Instalador e Recuperação)
- **Relatórios transversais (`AUDITORIA/`):**
  - `ERROS_IDENTIFICADOS.md`
  - `FUNCIONALIDADES_EM_FALTA.md`
  - `SEGURANCA.md`
  - `INTEGRACOES.md`
  - `DEBITO_TECNICO.md`
- [PLANO_DESENVOLVIMENTO.md](PLANO_DESENVOLVIMENTO.md) — Plano faseado (Fases 1 a 7) e checklist global.
