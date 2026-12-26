# Funcionalidades em Falta — AzulejoOS

> **Base da auditoria:** `origin/main` (commit `d99d782`), comparado com requisitos essenciais de um sistema operativo móvel moderno (Android/iOS/Windows 10 Mobile).

Cada funcionalidade em falta está classificada por prioridade (**Crítico / Alto / Médio / Baixo**) com contexto técnico, dependências e critérios objetivos de conclusão.

---

## Prioridade CRÍTICA (Impede uso diário ou compromete a segurança)

### 1. Caminho de áudio de chamadas VoLTE/VoNR (AoC ↔ S5300)
- **Aplicação/Módulo afetado:** `crates/modem`, `crates/audio`, `apps/phone`
- **Problema identificado:** A sinalização IMS funciona, mas não há voz; `service.rs` devolve `"Calls have no sound yet"`.
- **O que falta fazer:** Ligar a ponte PCM/ALSA entre o DSP de áudio (`azulejo-audiod`) e o modem Shannon S5300, implementando controlo real de *earpiece*, *speakerphone*, *mute* e auriculares Bluetooth HFP.
- **Porque é necessário:** Sem voz bidirecional o dispositivo não funciona como telemóvel.
- **Resultado esperado:** Chamadas recebidas e efetuadas com áudio claro nos dois sentidos e controlos de volume/mute/altifalante operacionais.
- **Dependências:** Bring-up completo do driver ALSA/AoC no kernel e `azulejo-audiod`.
- **Critérios de conclusão:** Chamada real de >2 minutos em rede móvel com alternância *earpiece* ↔ *speaker* ↔ *mute* validada; remoção de `Err("Calls have no sound yet")`.

### 2. Chamadas de emergência (`112` / `911`) e localização AML
- **Aplicação/Módulo afetado:** `crates/modem`, `apps/phone`, `shell` (LockScreen)
- **Problema identificado:** Chamadas de emergência são explicitamente recusadas (`"emergency_calls": false`).
- **O que falta fazer:** Suportar registo/marcação de emergência IMS (e fallback CS 2G/3G quando aplicável), botão de chamada de emergência no ecrã de bloqueio sem desbloquear o PIN, e envio AML quando GNSS estiver ativo.
- **Porque é necessário:** Requisito legal e de segurança vital para qualquer telemóvel.
- **Resultado esperado:** Possibilidade de marcar `112`/`911` com ou sem SIM e a partir do ecrã de bloqueio.
- **Dependências:** Tarefa #1 (Áudio de chamadas).
- **Critérios de conclusão:** Fluxo de emergência implementado em `crates/modem`, botão no LockScreen e teste de marcação em rede/simulador validado.

### 3. Encriptação de dados em repouso (LUKS2 ou `fscrypt`)
- **Aplicação/Módulo afetado:** `recovery/`, `system/`, `shell` (LockScreen)
- **Problema identificado:** A partição `data` é ext4 sem encriptação (`recovery/README.md`). Qualquer pessoa com acesso físico ou cabo USB lê mensagens, contactos, fotos e chaves.
- **O que falta fazer:** Encriptar a partição `data` (ou `/home` via `fscrypt` v2 / LUKS2 com derivação de chave a partir do PIN + Titan M2/hardware keystore quando disponível).
- **Porque é necessário:** Proteção mínima obrigatória para dados pessoais num dispositivo móvel.
- **Resultado esperado:** Sem o PIN do utilizador, os dados em disco são ilegíveis em recovery/fastboot.
- **Dependências:** `recovery/app` e `shell` LockScreen.
- **Critérios de conclusão:** Partição `data` montada apenas após autenticação; teste de inspeção offline confirma ausência de dados em texto claro.

### 4. Sandboxing obrigatório de `apps/browser` e das 16 apps nativas
- **Aplicação/Módulo afetado:** `crates/sandbox`, `shell`, `apps/*`
- **Problema identificado:** `crates/sandbox` (`bubblewrap` + `Landlock` + `seccomp`) só é aplicado a apps de terceiros (`packages::outside`). O navegador e as apps nativas correm sem isolamento como utilizador dono.
- **O que falta fazer:** Lançar `apps/browser` (prioridade máxima) e todas as apps nativas dentro do sandbox, garantindo permissões explícitas nos seus `azulejo.json` e acesso apenas via broker.
- **Porque é necessário:** Uma falha no motor web compromete hoje todo o sistema operativo do utilizador.
- **Resultado esperado:** `azulejo-browser` isolado com Landlock/seccomp/bwrap, sem acesso a `~/`, `azulejo-system/owner` nem sockets privilegiados.
- **Dependências:** Broker completo para permissões em falta e File Picker.
- **Critérios de conclusão:** `apps/browser` e apps nativas correm sob `crates/sandbox`; testes confirmam bloqueio de leitura fora da pasta da app.

### 5. Hardening dos daemons `systemd` que correm como `root`
- **Aplicação/Módulo afetado:** `system/files/units/azulejo-*.service`
- **Problema identificado:** Os 7 daemons (`modemd`, `audiod`, `sensord`, `alarmd`, `notifyd`, `btd`, `updated`) correm como `root` sem restrições (`NoNewPrivileges`, `ProtectSystem`, `CapabilityBoundingSet`, `MemoryMax`).
- **O que falta fazer:** Criar utilizadores dedicados (ou `DynamicUser=yes` onde aplicável), restringir capabilities Linux ao mínimo absoluto, aplicar `ProtectSystem=strict`, `ProtectHome=yes`, `PrivateTmp=yes` e limites de memória/CPU.
- **Porque é necessário:** Reduzir a superfície de ataque caso um daemon (ex.: parser de pacotes Bluetooth/modem) seja comprometido.
- **Resultado esperado:** `systemd-analyze security` com pontuação segura (< 3.0) em todos os serviços `azulejo-*`.
- **Dependências:** Nenhum bloqueador técnico.
- **Critérios de conclusão:** Todos os ficheiros `.service` endurecidos e validados em boot real sem regressões funcionais.

---

## Prioridade ALTA (Funcionalidades estruturais de um OS móvel)

### 6. Isolamento `cgroup v2`, App Freezer e Mobile OOM Killer
- **Aplicação/Módulo afetado:** `crates/system`, `crates/power`, `shell`
- **Problema identificado:** Todas as apps correm no mesmo cgroup da sessão; apps em background consomem bateria/RAM livremente até o kernel OOM matar o compositor ou o shell.
- **O que falta fazer:** Colocar cada app num scope `cgroup v2` próprio, congelar (`cgroup.freeze`) apps em background sem permissão `background`, e implementar políticas OOM priorizadas (matar apps em background antes do shell/foreground).
- **Porque é necessário:** Autonomia de bateria e estabilidade do sistema com múltiplas apps abertas.
- **Resultado esperado:** Consumo em standby reduzido e zero crashes do shell por falta de RAM.
- **Dependências:** `systemd` user scopes / `cgroup v2` delegado.
- **Critérios de conclusão:** Testes de carga de memória matam apps em background preservando `labwc`, `azulejo-shell` e app ativa.

### 7. Broker completo + File/Photo Picker (`SCM_RIGHTS`) + Share Sheet + Clipboard
- **Aplicação/Módulo afetado:** `crates/system/src/broker.rs`, `crates/azulejo`, `shell`, `apps/*`
- **Problema identificado:** 5 permissões (`Calls`, `Texts`, `Position`, `Alarms`, `Background`) devolvem `served() == false`; `open_app()` falha em sandbox; não existe File Picker, Share Sheet nem API segura de Clipboard.
- **O que falta fazer:** Implementar no broker o encaminhamento das 5 permissões em falta, `open_app` / intents mediados pelo shell, File/Photo Picker com passagem de descritores `SCM_RIGHTS` e Share Sheet do sistema.
- **Porque é necessário:** É a cola que permite às apps (nativas e de terceiros) colaborar de forma segura dentro da sandbox.
- **Resultado esperado:** Qualquer app sandboxed consegue escolher uma foto, partilhar um ficheiro, agendar um alarme e abrir outra app com consentimento.
- **Dependências:** `crates/system`, `crates/azulejo`.
- **Critérios de conclusão:** `Permission::served()` devolve `true` para todas as permissões; testes de integração validam `SCM_RIGHTS` em sandbox.

### 8. Motor real de Câmara (libcamera / V4L2) e Galeria de vídeo
- **Aplicação/Módulo afetado:** `apps/camera`, `apps/photos`
- **Problema identificado:** UI manual Lumia existe mas falta o pipeline real de captura de hardware (ISP/libcamera no Pixel 7 Pro) e gravação/reprodução de vídeo.
- **O que falta fazer:** Integrar `libcamera` / V4L2 no `apps/camera` para preview em tempo real, captura JPEG/RAW e gravação de vídeo com áudio; suportar reprodução de vídeo em `apps/photos`.
- **Porque é necessário:** Câmara funcional é requisito central de qualquer smartphone.
- **Resultado esperado:** Fotografias e vídeos reais capturados no Pixel 7 Pro e visualizados em `apps/photos`.
- **Dependências:** Drivers de câmara no kernel do dispositivo.
- **Critérios de conclusão:** Captura de foto e vídeo validada em hardware real, com controlos manuais (exposição/ISO) a afetar o sensor.

### 9. Motor de áudio real para `apps/music` e `apps/recorder` + Audio Focus / MediaSession
- **Aplicação/Módulo afetado:** `crates/audio`, `apps/music`, `apps/recorder`, `shell`
- **Problema identificado:** `music` e `recorder` lançam `pw-play`/`pw-record` via shell, quebrando pausa, duração, seek e integração com chamadas/lockscreen.
- **O que falta fazer:** Implementar decodificação/reprodução nativa (PipeWire/symphonia) com pausa real, seek, leitura de tags ID3/Vorbis/FLAC, gestão de Audio Focus em `azulejo-audiod` e controlos MediaSession no ecrã de bloqueio.
- **Porque é necessário:** Corrige ERR-04 e ERR-05 e entrega experiência de áudio de nível comercial.
- **Resultado esperado:** Música pausa automaticamente ao receber chamada, mostra controlos no LockScreen, e gravador pausa de facto o microfone.
- **Dependências:** `azulejo-audiod` + PipeWire.
- **Critérios de conclusão:** Testes unitários e de hardware confirmam pausa/retoma exata, duração correta de MP3/FLAC e paragem real de microfone em pausa.

### 10. Renderização real de tiles OpenStreetMap em `apps/maps` + Daemon GNSS
- **Aplicação/Módulo afetado:** `apps/maps`, novo daemon `azulejo-locationd` (ou módulo em `crates/sensors`)
- **Problema identificado:** `apps/maps` não desenha tiles PNG no canvas e não tem acesso a GPS/Galileo (`HardwareUnavailable`).
- **O que falta fazer:** Renderizar tiles PNG em grelha no canvas Slint com carregamento assíncrono; mover Nominatim/OSRM para threads background; implementar daemon GNSS com permissão `position` no broker.
- **Porque é necessário:** Sem mapa visual e sem GPS, a app de Mapas é apenas uma demonstração geométrica.
- **Resultado esperado:** Mapa OSM navegável por toque (online e offline) com ponto azul de localização mediante consentimento.
- **Dependências:** Bring-up GNSS no kernel/modem.
- **Critérios de conclusão:** Tiles OSM visíveis no ecrã em zoom 2–18, pesquisa/rotas sem bloquear UI, fix GNSS validado.

### 11. Atualizações OTA seguras com verificação de assinatura e rollback A/B
- **Aplicação/Módulo afetado:** `crates/updater`, `recovery/`, `system/files/units/azulejo-updated.service`
- **Problema identificado:** `azulejo-updated` e `recovery/` ainda não têm um ciclo completo de confirmação pós-arranque (`boot-confirm`) nem verificação criptográfica Ed25519 obrigatória.
- **O que falta fazer:** Assinar imagens com Ed25519, verificar assinatura em `updated` e `recovery`, e implementar serviço de confirmação de arranque com rollback automático se o novo sistema falhar o boot.
- **Porque é necessário:** Evitar *bricking* do telemóvel em atualizações OTA.
- **Resultado esperado:** Atualização OTA falha de forma segura voltando à versão funcional anterior.
- **Dependências:** `recovery/app` e `crates/updater`.
- **Critérios de conclusão:** Teste simulado de imagem corrompida ou falha de boot faz rollback automático sem intervenção por cabo USB.

---

## Prioridade MÉDIA (Paridade com OS móvel e qualidade de produto)

### 12. Tradução completa para os 10 idiomas obrigatórios em todas as apps e recovery
- **Aplicação/Módulo afetado:** 9 apps (`browser, camera, clock, calendar, calculator, weather, music, tasks, recorder, maps`) + `recovery/`
- **Problema identificado:** Apenas `pt.po` existe nestas apps (faltam `ar, bn, es, fr, hi, id, ru, zh` + `names` em `azulejo.json`).
- **O que falta fazer:** Gerar e validar os 8 catálogos `.po` em falta por app e adicionar suporte i18n ao `recovery`.
- **Porque é necessário:** Requisito explícito de arquitetura do AzulejoOS.
- **Resultado esperado:** 100% das strings traduzidas nos 10 idiomas e validadas por teste automático em CI.
- **Dependências:** Nenhum bloqueador.
- **Critérios de conclusão:** Teste de cobertura i18n passa nos 10 idiomas para todas as 18 aplicações.

### 13. MMS, RCS e Pesquisa em `apps/messages`
- **Aplicação/Módulo afetado:** `crates/modem`, `apps/messages`
- **Problema identificado:** Apenas SMS texto simples funciona; sem envio/receção de fotos (MMS), sem RCS e sem pesquisa no histórico.
- **O que falta fazer:** Implementar cliente MMS (APN MMS + PDU SMIL/WSP), pesquisa de mensagens e, numa fase posterior, cliente RCS ou ponte padrão.
- **Porque é necessário:** Troca de imagens por mensagem é básica em qualquer telemóvel.
- **Resultado esperado:** Envio e receção de fotos por MMS e pesquisa instantânea nas conversas.
- **Dependências:** `crates/modem` (suporte APN secundário MMS).
- **Critérios de conclusão:** Teste de receção/envio MMS em rede real e pesquisa validada.

### 14. Desacoplamento total de hardware (Multi-Device) e remoção de restos `/etc/omamobile/*`
- **Aplicação/Módulo afetado:** `system/files/units/`, `base/`, `recovery/vendor/`
- **Problema identificado:** `azulejo-firmware.service` hardcodeia `gs201-cheetah`; `firstboot`/`modem` leem `/etc/omamobile/*`; `recovery` ainda precisa de `phone-provision` externo.
- **O que falta fazer:** Mover configuração de dispositivo para perfis em `/etc/azulejo/device.conf`, integrar `recovery/vendor` no instalador e eliminar todas as referências residuais a `omamobile`.
- **Porque é necessário:** Objetivo do projeto de ser independente e multi-dispositivo.
- **Resultado esperado:** Zero referências a `omamobile` ou `cheetah` hardcoded fora de `device/<modelo>/`.
- **Dependências:** `device/` perfis de dispositivo.
- **Critérios de conclusão:** `grep -ri omamobile system/ crates/ apps/ shell/` devolve zero resultados.

### 15. Clientes HTTP nativos em Rust e eliminação de shells externos (`curl`, `df`)
- **Aplicação/Módulo afetado:** `apps/weather`, `apps/maps`, `apps/files`
- **Problema identificado:** Uso de `Command::new("curl")` e `Command::new("df")`.
- **O que falta fazer:** Usar crate HTTP Rust partilhada (ex.: `ureq` com `rustls`) e syscall `statvfs` em `apps/files`.
- **Porque é necessário:** Compatibilidade com sandbox restrita e melhor tratamento de erros/timeouts.
- **Resultado esperado:** Zero chamadas a binários CLI externos nas apps nativas.
- **Dependências:** Nenhuma.
- **Critérios de conclusão:** Testes passam sem `curl` nem `df` no `PATH`.

### 16. Indicadores de privacidade na StatusBar (Microfone / Câmara / Localização)
- **Aplicação/Módulo afetado:** `shell`, `crates/audio`, `crates/system`
- **Problema identificado:** Não existe indicador visual quando uma app acede ao microfone, câmara ou localização.
- **O que falta fazer:** Publicar estado de sensores ativos no broker/state e mostrar ícone/ponto de privacidade na `StatusBar` do `shell`.
- **Porque é necessário:** Transparência e segurança para o utilizador.
- **Resultado esperado:** Ponto/ícone colorido visível sempre que microfone, câmara ou GPS estiverem ativos.
- **Dependências:** `azulejo-audiod` / broker.
- **Critérios de conclusão:** Abrir `apps/recorder` faz acender o indicador de microfone na barra de estado.

---

## Prioridade BAIXA (Melhorias de ecossistema e conveniência)

### 17. Keystore de sistema (segredos/tokens de apps) e gestão de contas (CalDAV/CardDAV/IMAP)
- **Aplicação/Módulo afetado:** Novo serviço `azulejo-keystored`, `apps/contacts`, `apps/calendar`
- **Problema identificado:** Contactos e calendário são estritamente locais; apps não têm cofre seguro para tokens OAuth/palavras-passe.
- **O que falta fazer:** Criar cofre encriptado por app no broker e sincronização opcional CardDAV/CalDAV.
- **Porque é necessário:** Evita guardar credenciais em JSON em texto claro e permite sincronizar agenda/contactos abertos.
- **Resultado esperado:** Sincronização com Nextcloud/Radicale e armazenamento seguro de segredos.
- **Dependências:** Encriptação em repouso (Tarefa #3).
- **Critérios de conclusão:** Sincronização bidirecional CardDAV/CalDAV validada com servidor de teste.

### 18. Loja de aplicações / Gestor de pacotes gráfico (`azulejo.store`)
- **Aplicação/Módulo afetado:** Nova app ou secção nas Definições + `crates/system/src/packages.rs`
- **Problema identificado:** Instalação de apps de terceiros só existe via CLI (`azulejo-cli`) ou ficheiro local.
- **O que falta fazer:** Interface gráfica para instalar/atualizar/remover pacotes assinados de repositórios abertos.
- **Porque é necessário:** Usabilidade para utilizadores não técnicos.
- **Resultado esperado:** Instalar e atualizar apps sandboxed com um toque.
- **Dependências:** Assinatura de pacotes e sandbox completa.
- **Critérios de conclusão:** Instalação, atualização e remoção de app de terceiros 100% pela UI.

### 19. Aplicações nativas adicionais (Email, Loja/Pacotes, Rádio/Podcasts, Bússola)
- **Aplicação/Módulo afetado:** Ecossistema `apps/`
- **Problema identificado:** Ainda não existe cliente de email nativo (IMAP/SMTP) nem utilitários secundários comuns em smartphones.
- **O que falta fazer:** Desenvolver `apps/mail` (IMAP/SMTP com TLS) seguindo o design Windows Phone 10 / AzulejoOS.
- **Porque é necessário:** Completar o conjunto básico de apps diárias.
- **Resultado esperado:** Leitura e envio de email nativo sem depender do browser.
- **Dependências:** Keystore de sistema (Tarefa #17).
- **Critérios de conclusão:** Sincronização IMAP + envio SMTP validados com testes e UI completa.
