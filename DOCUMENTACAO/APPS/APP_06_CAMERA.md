# APP_06 — Camera / Câmara (`azulejo.camera`)

## 1. Identificação
- **Nome da aplicação:** Camera (`azulejo.camera`, binário `azulejo-camera`)
- **Objetivo:** Captura de fotografia e vídeo com controlos manuais Pro (WB, Foco, ISO, Obturador, EV), grelhas de enquadramento e atalho direto para a app Fotos.
- **Público-alvo:** Utilizador final.
- **Responsabilidade no ecossistema:** Interface de captura multi-device sobre V4L2 / `libcamera`.
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo`, `CameraBackend` (`libcamera-still` / `rpicam-still` / V4L2).

## 2. Estrutura de pastas e ficheiros
- `apps/camera/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs, model.rs, backend.rs}`, `ui/{main.slint, icons/*.svg}`, `tests/app.rs`, `lang/pt.po`.

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Controlos manuais Pro (`WB`, `MF`, `ISO`, `S`, `EV`) + reset para `Auto` | Implementada e validada | `apps/camera/src/model.rs`, `ui/main.slint`, `tests/app.rs` |
| Modos Foto / Vídeo, grelhas (`3×3`, `Áurea`, `1:1`), Flash, Temporizador (`3s`/`10s`), Lente Frontal/Traseira | Implementada e validada | Persistido em `camera.json`; testado com `MockCameraBackend` |
| Estado honesto sem hardware (`NoCamera`) e respeito por permissão negada (`PermissionDenied`) | Implementada e validada | Nunca finge captura quando não há driver real |
| Atalho para última foto em `apps/photos` | Implementada e validada | `azulejo::open_app("azulejo.photos", ...)` |
| **Visor ao vivo (preview) e captura real no Pixel 7 Pro** | Por implementar / Bloqueado por driver | `LinuxCameraBackend` usa CLI externo (`libcamera-still`); falta bring-up real do ISP/câmara do `gs201` e stream de frames para o visor |
| Autofoco por toque, zoom pinch, gravação de vídeo com áudio e leitor de QR Code | Por implementar | Não existem |
| Tradução nos 10 idiomas obrigatórios | [!] Incompleta | Só tem `lang/pt.po` — **faltam 8 idiomas** (`ar, bn, es, fr, hi, id, ru, zh`) |

## 4. APIs, integrações, persistência e permissões
- **Permissões declaradas (`azulejo.json`):** `["camera", "photos"]`.
- **Persistência:** `camera.json` em `~/.local/share/azulejo/apps/azulejo.camera/` e capturas em `~/Pictures/Camera/IMG_YYYYMMDD_HHMMSS.jpg`.

## 5. Erros e problemas identificados
- Sem stream real de preview da câmara no visor (apenas captura via comando externo quando disponível).
- Faltam os 8 ficheiros `.po` adicionais.
- Não ativa indicador de privacidade na barra de estado quando a câmara está aberta.

## 6. Dependências
Kernel/ISP (`libcamera`/V4L2), `apps/photos`, `azulejo-audiod` (áudio em vídeo), `azulejo-system`.

## 7. Checklist para conclusão
- [ ] Trazer driver/ISP de câmara funcional no Pixel 7 Pro (`libcamera`) e ligar preview de frames em tempo real ao visor Slint.
- [ ] Implementar gravação de vídeo com áudio, orientação EXIF correta, foco por toque e leitor de QR Code.
- [ ] Adicionar os 8 catálogos `.po` em falta.
- [ ] Emitir indicador de privacidade de câmara ativa para `azulejo-chrome`.
