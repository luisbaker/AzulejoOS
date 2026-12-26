# APP 18 — AzulejoOS Recovery (`recovery/`)

## A. Identificação

| Campo | Detalhe |
|---|---|
| **Nome da aplicação** | AzulejoOS Recovery (`azulejo-recovery`) |
| **Binário / Pacotes** | `recovery/app` (`azulejo-recovery`), `recovery/image`, `recovery/net`, `recovery/vendor`, `recovery/wifi` |
| **Objetivo** | Sistema de recuperação autónomo que arranca da partição `init_boot` (ramdisk), permitindo instalar o AzulejoOS por USB (servidor web local `172.16.42.1`) ou por Wi-Fi, reparar sistemas de ficheiros, consultar logs de arranque/crash e fazer backup só-leitura das partições de rádio (IMEI/calibração). |
| **Público-alvo** | Utilizador final (instalação/recuperação) e programadores (debug/provisioning). |
| **Responsabilidade no ecossistema** | Bootstrapping, instalação limpa/atualização, recuperação de falhas e proteção das partições críticas do dispositivo. |
| **Tecnologias utilizadas** | Rust (`aarch64-unknown-linux-musl`), Slint (`ui/recovery.slint`, framebuffer/DRM direto), `tiny_http`, `sha_crypt` (SHA-512), GPT manipulador próprio (`gpt.rs`), `wpa_supplicant`, `ext4` tools, `recovery/vendor` (extrator de firmware/APEX/modem). |

---

## B. Estrutura de Pastas e Ficheiros

```text
recovery/
├── README.md            # Documentação completa, limites conhecidos e instruções fastboot
├── app/                 # Aplicação Slint do Recovery
│   ├── src/
│   │   ├── main.rs      # Arranque DRM/touch/botões volume+power
│   │   ├── lib.rs       # Máquina de estados Stage, Shared, install(), hash SHA-512, PIN 6 dígitos
│   │   ├── menu.rs      # Ecrãs, teclado virtual integrado (3 camadas), fuso horário, ações
│   │   ├── server.rs    # Servidor HTTP USB (172.16.42.1): código 6 dígitos, /api/owner, /api/install, backup rádio
│   │   ├── online.rs    # Fluxo de instalação via Wi-Fi em thread dedicada
│   │   ├── wireless.rs  # Ponte Wi-Fi Linux
│   │   ├── system.rs    # Operações de disco, validação nome/PIN, verificação SHA-256, escrita imagem
│   │   ├── gpt.rs       # Manipulação da GPT interna em userdata (system + data)
│   │   ├── linux.rs     # Interfaces Linux/hardware
│   │   └── page.html    # Página web de instalação servida por USB
│   ├── ui/recovery.slint
│   └── tests/recovery.rs
├── image/               # Ferramenta de construção de init_boot / bootimg / ramdisk / AVB / LZ4 / CPIO
├── net/                 # Cliente Wi-Fi / DHCP / DNS / HTTP / TLS / releases para instalação online
├── vendor/              # Extrator de firmware vendor (APEX, ELF, LP super, modem, speakers, position)
└── wifi/                # Scripts e config wpa_supplicant para o ramdisk
```

---

## C. Funcionalidades Existentes e Estado Real

| Funcionalidade | Estado | Evidência no Código |
|---|---|---|
| Interface touch + navegação por botões físicos (Volume + Power) | **Implementada e validada** | `recovery/app/src/menu.rs`, `README.md` (testado em Pixel 7 Pro real) |
| Instalação por USB via browser (`http://172.16.42.1`) | **Implementada e validada** | `recovery/app/src/server.rs`, `page.html` |
| Autenticação por código aleatório de 6 dígitos (`/dev/urandom`) + confirmação física no ecrã | **Implementada e validada** | `recovery/app/src/lib.rs` (`new_code`, `Shared::ask`), `server.rs` |
| Verificação SHA-256 obrigatória da imagem (`X-Sha256`) | **Implementada e validada** | `recovery/app/src/server.rs:install`, `system.rs` |
| Criação de utilizador inicial e hash SHA-512 do PIN (`first_start`) | **Implementada e validada** | `recovery/app/src/lib.rs` (`hash_password`), `menu.rs`, `server.rs` |
| Layout GPT próprio em `userdata` (`system` + `data`) sem tocar na GPT do telemóvel | `[?]` **Necessita de investigação ou validação** | `recovery/README.md` avisa explicitamente: *"The one-system layout below is newer than that and has only been tested on a PC"* |
| Instalação over-the-air por Wi-Fi (`online.rs` + `recovery/net`) | `[?]` **Necessita de investigação ou validação** | Implementado com testes `hwsim.sh` e `recovery.rs`, mas depende de firmware Wi-Fi no ramdisk |
| Reparação de sistemas de ficheiros e visualização de logs (atual + crash anterior) | **Implementada e validada** | `recovery/app/src/menu.rs` (`Do::Repair`, `Do::Logs`) |
| Backup só-leitura das partições de rádio (IMEI/calibração) | **Implementada e validada** | `recovery/app/src/server.rs` |
| Provisionamento automático de firmware (Wi-Fi/BT/Audio) | **Por implementar** | `recovery/vendor` existe como crate separada, mas `README.md` confirma que o recovery ainda não instala firmware Google automaticamente (ainda requer `phone-provision`) |
| Suporte A/B rollback automático integrado com `azulejo-updated` | **Por implementar** | Layout atual passou para 1 partição `system` + `data` (substitui o sistema no lugar); se a atualização falhar a meio, o telefone abre o recovery até reinstalar |
| Encriptação de dados (`data` partition LUKS2/fscrypt) | **Por implementar** | `recovery/README.md`: *"Your files aren't encrypted."* |
| Verificação de assinatura criptográfica (Ed25519/minisign) da imagem além do SHA-256 | **Por implementar** | Apenas valida SHA-256 fornecido no cabeçalho HTTP ou release manifest |
| Internacionalização (i18n) | **Por implementar** | Textos do menu e teclado em `menu.rs` estão hardcoded em inglês |

---

## D. APIs, Integrações, Segurança e Limites

- **Endpoints HTTP USB (`172.16.42.1`, apenas interface USB gadget):**
  - `GET /` — página HTML (`page.html`)
  - `POST /api/owner` — define utilizador, PIN e fuso horário (protegido pelo código de 6 dígitos)
  - `PUT /api/install` — recebe imagem + header `X-Sha256` (requer código + confirmação física no ecrã)
  - Download de partições de rádio (só leitura, protegido pelo código)
- **Debug no recovery:** Root shell na porta série USB e SSH quando a imagem base inclui chave pública.
- **Dependência externa atual:** Ainda depende de `boot`, `vendor_boot`, `vendor_kernel_boot` e `dtbo` da release Omamobile (Pixel 7+).

---

## E. Erros e Problemas Identificados

1. **Layout de 1 sistema (`system` + `data`) ainda não validado em hardware real:** Documentado no próprio `README.md` (apenas testado em PC).
2. **Sem verificação de assinatura criptográfica da imagem:** O SHA-256 garante integridade contra corrupção, mas na instalação por Wi-Fi ou USB não há verificação de assinatura Ed25519 contra chave pública embutida no recovery.
3. **Sem encriptação da partição `data`:** Os ficheiros do utilizador ficam em ext4 em texto claro.
4. **Sem rollback A/B automático com `azulejo-updated`:** Se uma atualização OTA corromper o arranque, o utilizador cai no recovery e tem de reinstalar manualmente.
5. **Provisionamento de firmware não integrado:** O utilizador ainda precisa de um PC Linux com `phone-provision` para Wi-Fi/BT/som na primeira instalação.
6. **Recovery apenas em inglês:** Sem suporte aos 10 idiomas obrigatórios.

---

## F. Melhorias Recomendadas e Checklist

- [ ] Validar em Pixel 7 Pro real o novo layout GPT (`system` + `data`) e a instalação por Wi-Fi.
- [ ] Integrar `recovery/vendor` no fluxo de instalação para extrair/instalar firmware Wi-Fi/BT/som/modem diretamente no telefone sem PC.
- [ ] Adicionar verificação de assinatura criptográfica (Ed25519) nas imagens de sistema.
- [ ] Integrar criação/desbloqueio de partição `data` encriptada (LUKS2 ou `fscrypt`).
- [ ] Coordenar com `azulejo-updated` um mecanismo de rollback seguro (A/B ou snapshot) em caso de falha de arranque.
- [ ] Localizar a interface do recovery (pelo menos nos 10 idiomas suportados).
