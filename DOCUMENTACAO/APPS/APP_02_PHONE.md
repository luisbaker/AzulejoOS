# APP_02 — Phone / Telefone (`azulejo.phone`)

## 1. Identificação
- **Nome da aplicação:** Phone (`azulejo.phone`, binário `azulejo-phone`)
- **Objetivo:** Fazer e receber chamadas de voz, consultar histórico de chamadas e marcar números a partir do teclado ou dos contactos.
- **Público-alvo:** Utilizador final (app essencial de Stage 1).
- **Responsabilidade no ecossistema:** Interface de telefonia sobre `crates/azulejo/src/phone.rs` e `azulejo-modemd`.
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo`.

## 2. Estrutura de pastas e ficheiros
- `apps/phone/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs}`, `ui/main.slint`, `tests/app.rs`, `lang/{ar,bn,es,fr,hi,id,pt,ru,zh}.po` (10 idiomas completos).

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Teclado numérico + marcação + apagar dígito + lookup de contacto | Implementada e validada | `apps/phone/ui/main.slint`, `apps/phone/tests/app.rs` |
| Histórico de chamadas + detalhe por contacto | Implementada e validada | `apps/phone/src/lib.rs`, persistência via `crates/azulejo/src/phone.rs` |
| Diagnóstico real de rede/SIM (sem SIM, PIN do SIM com botão, a procurar, SIM só de dados, modo avião, serviço parado) | Implementada e validada | `crates/azulejo/src/phone.rs` + `crates/azulejo/tests/stores.rs` |
| Atender, desligar e enviar tons DTMF (sinalização IMS) | [?] Necessita validação em hardware | Protocolo IMS escrito em `crates/modem`, testado com socket simulado; falta provar numa operadora real com SIM de voz |
| Botões Mute e Alta-voz (`mute(bool)`, `loud(bool)`) | [!] Implementada na UI, sem som real | `crates/modem/src/service.rs:367` devolve `"Calls have no sound yet"` — áudio AoC ↔ modem não ligado |
| Bloqueio de números de emergência (112, 911, etc.) + aviso visível | Implementada e validada | Recusados localmente e no `azulejo-modemd` (`emergency_numbers_never_go_out`) |
| Chamadas de emergência reais (112/911 + AML + sem SIM + bloqueado) | Por implementar | **Bloqueio crítico para uso diário** |
| Ecrã de chamada recebida por cima do ecrã de bloqueio + toque/vibração | Por implementar | Requer coordenação `azulejo-shell` + `azulejo-audiod` + `azulejo-sensord` |
| Proximidade a apagar o ecrã na orelha durante chamada | [?] Necessita validação em hardware | Política escrita em `azulejo-sensord`, não testada em chamada real |
| Chamada em espera / 2.ª chamada / conferência / bloqueio de spam / correio de voz | Por implementar | Não existem na UI nem no modem |

## 4. APIs, integrações, persistência e permissões
- **Permissões declaradas (`azulejo.json`):** `["calls", "contacts"]`.
- **Alerta de arquitetura:** `Permission::Calls` tem `served() == false` em `crates/azulejo/src/permissions.rs` — hoje `apps/phone` corre fora da sandbox e fala diretamente com `/run/azulejo-modem/{state.json,socket}`.
- **Persistência:** Histórico de chamadas em `~/.local/share/azulejo/apps/azulejo.phone/` e leitura de contactos vCard partilhados em `~/.local/share/azulejo/contacts/`.

## 5. Erros e problemas identificados
- **Botões `Mute` e `Alta-voz` existem na UI mas falham no backend** porque `azulejo-modemd` ainda não liga a rota de áudio da chamada.
- Sem fallback 2G/3G (CS) se o IMS/VoLTE não registar.

## 6. Dependências
`azulejo-modemd`, `azulejo-audiod` (em falta para voz), `azulejo-sensord` (proximidade), `apps/contacts` (vCards partilhados), `azulejo-shell` (ecrã PIN SIM / bloqueio).

## 7. Checklist para conclusão
- [ ] Ligar áudio bidirecional VoLTE (`azulejo-modemd` ↔ `azulejo-audiod` AoC/S5300) e ativar `mute`/`speaker`/`earpiece`/Bluetooth.
- [ ] Provar chamadas recebidas e efetuadas numa rede real com SIM de voz.
- [ ] Mostrar ecrã de chamada recebida por cima do bloqueio com toque + vibração + proximidade.
- [ ] Implementar chamadas de emergência (112/911 + AML + sem SIM + bloqueado) e testar em laboratório.
- [ ] Expor `Permission::Calls` no broker `azulejo-system`.
