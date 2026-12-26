# Arquitetura Geral do Sistema — AzulejoOS

*Mapeamento baseado na implementação real do repositório (`d99d782`).*

## 1. Mapa visual da arquitetura

```mermaid
flowchart TB
  subgraph Boot["1. Arranque & Recuperação"]
    BL["Bootloader do dispositivo (desbloqueado)"]
    REC["recovery/ (USB + Wi-Fi + SHA-256)"]
    KRN["Kernel Linux 7.3 (luisbaker/linux-azulejo)"]
    SPL["azulejo-splash (KMS → Wayland Overlay)"]
    BL --> REC --> KRN --> SPL
  end

  subgraph Daemons["2. Daemons de Sistema (systemd, root)"]
    MOD["azulejo-modemd\n/run/azulejo-modem/{socket,state.json}"]
    AUD["azulejo-audiod\n/run/azulejo-audio/{socket,state.json}"]
    SEN["azulejo-sensord\n/run/azulejo-sensors/{socket,state.json}"]
    ALM["azulejo-alarmd\n/run/azulejo-alarms/{socket,state.json}"]
    NOT["azulejo-notifyd\n/run/azulejo-notifications/{socket,state.json}"]
    BTD["azulejo-btd\n/run/azulejo-bluetooth/{socket,state.json}"]
    UPD["azulejo-updated\n/run/azulejo-updater/{socket,state.json}"]
    NET["NetworkManager + wpa_supplicant (Wi-Fi)"]
  end

  subgraph Session["3. Sessão do Utilizador (azulejo-session@user → labwc)"]
    SHL["azulejo-shell\n(Start, Lock, Glance, Settings, Action Center)"]
    CHR["azulejo-chrome\n(StatusBar 28px + NavBar 48px LayerShell)"]
    KBD["azulejo-keyboard\n(input-method-v2; fallback squeekboard)"]
    PWR["azulejo-power\n($XDG_RUNTIME_DIR/azulejo-power)"]
    BRK["azulejo-system\n(owner + run/N/socket + pidfd)"]
    SBX["crates/sandbox\n(bwrap + Landlock + seccomp + wp-security-context)"]
  end

  subgraph Apps["4. Camada de Aplicações & SDK"]
    SDK["crates/azulejo (SDK comum + tema + i18n 10 idiomas)"]
    WEB["crates/web (Motor web do sistema)"]
    BI["16 Apps Nativas\n(correm fora da sandbox hoje)"]
    TP["Apps Instaladas (.azl)\n(correm dentro de crates/sandbox)"]
    BI --> SDK
    BI --> WEB
    TP --> SDK
    SDK --> BRK
    SDK -. "acesso direto (built-in)" .-> MOD
    SDK -. "acesso direto (built-in)" .-> ALM
    SDK -. "acesso direto (built-in)" .-> NOT
    BRK --> NOT
    SHL --> PWR
    SHL --> AUD
    SHL --> MOD
    SHL --> BRK
  end

  KRN --> Daemons
  Daemons --> Session
  Session --> Apps
```

## 2. Fluxo de arranque real (`systemd` + sessão)

1. `azulejo-splash.service` arranca primeiro com `DefaultDependencies=no` e `Nice=-10`, desenhando diretamente sobre KMS.
2. `azulejo-firstboot.service` lê `/etc/omamobile/firstboot.conf`, cria o utilizador dono com grupos `wheel,audio,video,input`, define password/fuso horário e ativa `azulejo-session@<user>.service`.
3. `azulejo-firmware.service` e `azulejo-modem.service` extraem firmware local das partições do dispositivo (Wi-Fi, Bluetooth, AoC áudio, Cirrus CS35L41, GNSS e modem NV/firmware) antes dos respetivos serviços arrancarem.
4. Os 7 daemons nativos (`azulejo-modemd`, `azulejo-audiod`, `azulejo-sensord`, `azulejo-alarmd`, `azulejo-notifyd`, `azulejo-btd`, `azulejo-updated`) arrancam via `multi-user.target`.
5. `azulejo-session@<user>.service` espera pelo driver DRM real (não `simple-framebuffer`), liberta `azulejo-splash`, inicia `labwc` com `/usr/lib/azulejo/desktop` (fallback software `pixman` se a GPU falhar).
6. `/usr/lib/azulejo/desktop` configura escala `--scale 3`, lança `azulejo-splash window`, `azulejo-keyboard` (fallback `squeekboard`), `azulejo-chrome`, `azulejo-system`, `azulejo-power run` e supervisiona `azulejo-shell`.

## 3. Autenticação, Autorização e Isolamento

- **Utilizador único do sistema:** conta criada no firstboot (grupos `wheel,audio,video,input`).
- **Bloqueio de ecrã:** PIN verificado em `azulejo-shell` (sem encriptação de disco associada ainda; contagem de tentativas erradas não persiste em chip de segurança após reinício).
- **Polkit (`50-azulejo.rules`):** autoriza utilizador local ativo do grupo `wheel` a alterar fuso horário, NTP e ações de energia sem password.
- **Broker de Permissões (`crates/system`):**
  - 13 permissões definidas em `crates/azulejo/src/permissions.rs`: `internet`, `calls`, `texts`, `contacts`, `calendar`, `photos`, `files`, `camera`, `microphone`, `position`, `notifications`, `alarms`, `background`.
  - Permissões `at_start` (`internet`, `photos`, `files`, `camera`, `microphone`) são aplicadas na montagem da sandbox (`crates/sandbox`).
  - Permissões em runtime servidas hoje no broker: `contacts` (leitura), `calendar` (leitura), `notifications` (`post`).
  - Permissões declaradas mas **ainda não servidas** (`served() == false`): `calls`, `texts`, `position`, `alarms`, `background`.
- **Fronteira crítica atual:** apps de terceiros correm dentro de `crates/sandbox` (`bwrap` + Landlock + seccomp + `wp-security-context`), mas **as 16 apps nativas (incluindo `apps/browser`) ainda correm fora da sandbox como o utilizador dono**.

## 4. Organização da persistência ("Bases de dados")

Todo o armazenamento é baseado em ficheiros locais (JSON com escrita atómica `temp + rename`, `.vcf` e binários de media), sem encriptação em repouso:

| Localização | Conteúdo | Quem escreve |
| --- | --- | --- |
| `~/.config/azulejo/start.json` | Tema, cor, idioma, escala, tiles, pastas, `screenOff`, Glance, transparência | `azulejo-shell` |
| `~/.local/share/azulejo/permissions.json` | Respostas de permissões por `app_id` | `azulejo-system` |
| `~/.local/share/azulejo/contacts/` | Cartões vCard (`.vcf`) partilhados | `apps/contacts`, `crates/azulejo/phone.rs` |
| `~/.local/share/azulejo/apps/<app_id>/` | Estado privado de cada app (`events.json`, `clock.json`, `tasks.json`, `library.json`, `recordings.json`, `weather.json`, `places.json`, `history.json`, `bookmarks.json`, `tiles/`) | Cada app respetiva |
| `/var/lib/azulejo/` | Estado persistente de `azulejo-notifyd` e `azulejo-updated` | Daemons de sistema |
| `/run/azulejo-<serviço>/` | Snapshots `state.json` (atómicos) + sockets Unix `socket` | Daemons de sistema |

## 5. Dependências externas restantes (`base/`)

O kernel já é compilado a partir do repositório próprio `luisbaker/linux-azulejo` sem downloads de `pkgs.omamobile.org`. Permanecem ainda em `base/` pacotes de arranque de chip modem (`omamobile-modem`), suporte cheetah (`omamobile-device-cheetah`), áudio/GNSS de referência e alguns caminhos `/etc/omamobile/` (`firstboot.conf`, `modem-nv.sha256`).
