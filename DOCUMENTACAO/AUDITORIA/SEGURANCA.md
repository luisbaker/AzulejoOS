# Auditoria de Segurança e Qualidade — AzulejoOS

> **Base da auditoria:** `origin/main` (commit `d99d782`). Nenhuma credencial, palavra-passe, token ou identificador sensível é exposto neste documento.

---

## 1. Resumo Executivo de Risco

O AzulejoOS já possui fundações de segurança raras em projetos Linux móveis jovens — nomeadamente um sandbox real em Rust (`crates/sandbox` com `bubblewrap`, `Landlock`, `seccomp` BPF e `wp-security-context`), verificação de credenciais via `SO_PEERCRED`, escrita atómica de ficheiros, e proteção física + código de 6 dígitos no `recovery`.

Contudo, **existem 5 lacunas críticas de segurança** que impedem o uso em produção hoje:
1. **Ausência de encriptação de disco** (partição `data` em ext4 limpo).
2. **Navegador web (`apps/browser`) e todas as 16 apps nativas correm fora do sandbox** com permissões do utilizador dono.
3. **7 daemons `systemd` correm como `root` sem hardening** (`NoNewPrivileges`, `ProtectSystem`, `CapabilityBoundingSet`).
4. **Socket de debug SSH (`azulejo-debug.socket`) ativo independentemente do estado de bloqueio do ecrã** sempre que existe `authorized_keys`.
5. **Bug de privacidade em `apps/recorder`:** o botão *Pausar* deixa o microfone a gravar continuamente.

---

## 2. Análise por Domínio de Segurança

### A. Autenticação e Gestão de Sessões
- **Estado atual:**
  - `recovery/` gera código aleatório de 6 dígitos a partir de `/dev/urandom` (`recovery/app/src/lib.rs:84`) e faz hash da palavra-passe/PIN do utilizador com `SHA-512` (`sha_crypt` com salt aleatório de 12 bytes).
  - `shell` implementa ecrã de bloqueio com PIN e backoff exponencial em memória.
- **Problemas confirmados:**
  - **Sem persistência de tentativas falhadas em hardware (Titan M2) ou disco:** Reiniciar o telefone repõe o contador de tentativas de PIN em memória, permitindo força bruta física.
  - **Sem timeout de inatividade configurável integrado com bloqueio imediato do `azulejo-debug.socket`.**
  - **Sem biometria (impressão digital) integrada.**

### B. Autorização, Permissões e Sandbox
- **Estado atual:**
  - `crates/sandbox`: Excelente base técnica (`bubblewrap`, `Landlock` com `Scope::AbstractUnixSocket | Scope::Signal`, `seccomp`, Wayland `wp-security-context`, `close_range(CLOEXEC)`).
  - `crates/system/src/broker.rs`: Autentica clientes por `SO_PEERCRED` e medeia 6 permissões (`contacts`, `calendar`, `notify`, `tile`, `home`, `search`).
- **Problemas confirmados:**
  - **CRÍTICO — Apps nativas sem sandbox:** `apps/browser` (que processa HTML/JS/CSS não confiável da internet) corre sem `crates/sandbox`, podendo ler todo o `$HOME`, tokens, SMS/contactos e conectar-se ao socket `azulejo-system/owner`.
  - **Permissões incompletas no broker:** 5 permissões declaradas (`Calls`, `Texts`, `Position`, `Alarms`, `Background`) não são servidas (`served() == false`).
  - **Manifestos desatualizados:** `apps/clock/azulejo.json` omite `alarms`; `apps/calendar/azulejo.json` omite `alarms` e `notifications`.

### C. Proteção de Dados em Repouso e em Trânsito
- **Estado atual:**
  - Dados das apps guardados em JSON em `$XDG_DATA_HOME/<app_id>/` com `paths::write_atomic`.
  - Modem (`crates/modem`) filtra dados identificadores (IMSI/IMEI/conteúdo) no `Debug` de `sit::Message` (`crates/modem/src/shannon/sit.rs`) — **boa prática confirmada**.
- **Problemas confirmados:**
  - **CRÍTICO — Partição `data` sem encriptação:** Qualquer acesso físico em modo fastboot/recovery expõe todos os dados pessoais (SMS, contactos, histórico de chamadas, notas, fotos, gravações).
  - **Sem verificação de assinatura criptográfica (Ed25519) nas imagens OTA / Recovery:** Apenas SHA-256 é verificado em `recovery/app/src/server.rs`, não garantindo autenticidade de origem caso o servidor/manifesto seja comprometido.
  - **Sem Keystore de sistema:** Apps que precisem guardar segredos futuros não têm cofre cifrado.

### D. Superfície de Ataque dos Daemons e Sockets
- **Estado atual:**
  - 14 unidades `systemd` em `system/files/units/`.
  - `azulejo-modemd`, `azulejo-audiod`, `azulejo-sensord`, `azulejo-alarmd`, `azulejo-notifyd`, `azulejo-btd`, `azulejo-updated` correm todos como `root`.
- **Problemas confirmados:**
  - **Zero diretivas de hardening `systemd`:** Nenhum dos 7 daemons define `NoNewPrivileges=yes`, `ProtectSystem=strict`, `ProtectHome=yes`, `PrivateTmp=yes`, `CapabilityBoundingSet=`, `RestrictAddressFamilies=` ou `MemoryMax=`.
  - **`StartLimitIntervalSec=0` + `RestartSec=1`:** Um daemon em crash-loop contínuo consome CPU/bateria indefinidamente sem escalonamento.
  - **`azulejo-debug.socket`:** Exposto na interface USB sem verificar se o ecrã foi desbloqueado pelo dono após o boot (ao contrário do ADB em Android que exige autorização no ecrã).

### E. Validação de Inputs, Processos Externos e Privacidade
- **Pontos fortes confirmados:**
  - `apps/contacts`, `apps/calendar`, `apps/tasks`, `apps/weather`, `apps/recorder`, `recovery` validam inputs (datas ISO, coordenadas, títulos vazios, nomes de utilizador, SHA-256 hex de 64 chars) e usam escrita atómica.
  - `apps/weather` e `apps/maps` adotam postura *privacy-first* (sem localização automática; consentimento explícito em `apps/maps`).
- **Problemas confirmados:**
  - **Privacidade em `apps/recorder`:** `pause_recording()` não interrompe `pw-record`/`arecord` (microfone continua ativo).
  - **Invocação de processos externos (`Command::new`):** `curl` (`weather`, `maps`), `df` (`files`), `pw-play`/`ffplay`/`aplay`/`pw-record`/`arecord` (`music`, `recorder`). Embora os argumentos sejam passados como vetor (sem shell injection via `sh -c`), a dependência de binários no `PATH` aumenta a superfície e impede sandboxing estrito.
  - **Sem indicador visual de microfone/câmara/GPS ativo na StatusBar.**

### F. Logs, Monitorização e Tratamento de Erros
- **Pontos fortes confirmados:**
  - `crates/modem` evita vazar identidades do assinante nos logs (`sit::Message::fmt`).
  - `recovery` permite consultar logs do arranque atual e do crash anterior.
- **Problemas confirmados:**
  - Erros silenciosos em alguns fluxos: `apps/recorder` gera WAV de silêncio se a captura falhar sem avisar o utilizador; vários `let _ = self.save()` em `apps/music` e `apps/maps` ignoram falhas de escrita em disco (ex.: disco cheio).
  - Sem rotação/quota explícita de `journald` configurada nas unidades do sistema para evitar esgotamento de armazenamento.

---

## 3. Matriz de Prioridades de Segurança

| Severidade | Ação Necessária | Localização |
|---|---|---|
| **Crítica** | Encriptar partição `data` (LUKS2/`fscrypt`) + persistir limite de tentativas de PIN | `recovery/`, `shell/`, `system/` |
| **Crítica** | Colocar `apps/browser` (e depois todas as apps nativas) dentro de `crates/sandbox` | `crates/sandbox`, `shell/` |
| **Crítica** | Endurecer os 7 daemons `systemd` (utilizadores não-root + diretivas `Protect*`/`CapabilityBoundingSet`) | `system/files/units/` |
| **Crítica** | Corrigir pausa real do microfone em `apps/recorder` | `apps/recorder/src/model.rs` |
| **Alta** | Proteger `azulejo-debug.socket` atrás de autorização no ecrã desbloqueado | `system/files/units/`, `shell/` |
| **Alta** | Assinatura criptográfica Ed25519 obrigatória em OTA (`updated`) e `recovery` | `crates/updater`, `recovery/` |
| **Média** | Indicadores de privacidade (microfone/câmara/GPS) na `StatusBar` | `shell/`, `crates/audio` |
| **Média** | Substituir `Command::new("curl"|"df")` por crates/syscalls nativas e tratar erros de escrita | `apps/{weather,maps,files}` |
