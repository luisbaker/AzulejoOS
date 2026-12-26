# APP_03 — Messages / Mensagens (`azulejo.messages`)

## 1. Identificação
- **Nome da aplicação:** Messages (`azulejo.messages`, binário `azulejo-messages`)
- **Objetivo:** Enviar, receber e organizar conversas SMS (e futuramente MMS) ligadas aos contactos do sistema.
- **Público-alvo:** Utilizador final (app essencial de Stage 1).
- **Responsabilidade no ecossistema:** Cliente de mensagens de texto sobre `crates/azulejo/src/phone.rs` e `azulejo-modemd`.
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo`.

## 2. Estrutura de pastas e ficheiros
- `apps/messages/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs}`, `ui/{main.slint, tail-mine.svg, tail-theirs.svg}`, `tests/app.rs`, `lang/{ar,bn,es,fr,hi,id,pt,ru,zh}.po` (10 idiomas completos).

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Lista de conversas, vista de fio com balões e contador de não lidas | Implementada e validada | `apps/messages/ui/main.slint`, `apps/messages/tests/app.rs` |
| Compor nova mensagem com autocompletar de contactos | Implementada e validada | `search(string)` em `apps/messages/src/lib.rs` |
| Envio, receção e reenvio de SMS via `azulejo-modemd` (`sms-send`/`sms-delete`) | [?] Necessita validação em hardware | Validado em socket simulado (`crates/azulejo/tests/stores.rs`); falta provar entrega real nos dois sentidos na operadora |
| Aviso de estado do SIM + botão para ecrã de PIN do SIM | Implementada e validada | `open-sim-pin()` em `ui/main.slint` |
| Recusa de SMS para números de emergência | Implementada e validada | Validado em `stores.rs` |
| Rascunho persistente entre reinícios (`drafted()`) | [?] Necessita validação | Callback `drafted()` existe; validar retenção após crash/reinício completo |
| MMS (envio/receção de fotos e conversas de grupo) | Por implementar | Propriedade `group` existe na UI, mas sem APN/protocolo MMS |
| Pesquisa dentro das conversas, cópia rápida de códigos 2FA/OTP e bloqueio de remetentes | Por implementar | Não existem |
| Partilha de fotos/ficheiros a partir de Fotos/Câmara | Por implementar | Depende do File/Photo Picker (`SCM_RIGHTS`) e Share Sheet |

## 4. APIs, integrações, persistência e permissões
- **Permissões declaradas (`azulejo.json`):** `["texts", "contacts"]` (`Permission::Texts` ainda `served() == false` no broker).
- **Integrações:** `azulejo-modemd` (via `crates/azulejo/src/phone.rs`), `apps/contacts` (nomes), `azulejo-shell` (live tile + PIN SIM).
- **Persistência:** Histórico de mensagens e rascunhos em `Storage` (`~/.local/share/azulejo/`).

## 5. Erros e problemas identificados
- Conversas de grupo mostram flag visual `group` mas sem suporte MMS real.
- `Permission::Texts` ainda não é servida via `azulejo-system`, impedindo sandboxing da app.

## 6. Dependências
`azulejo-modemd`, `apps/contacts`, `azulejo-notifyd` (notificações de SMS recebido), `azulejo-system`.

## 7. Checklist para conclusão
- [ ] Provar envio e receção de SMS reais nos dois sentidos no Pixel 7 Pro.
- [ ] Implementar MMS (fotos e grupos) no modem e na UI.
- [ ] Adicionar pesquisa nas conversas, bloqueio de números e ação rápida "Copiar código" na notificação.
- [ ] Servir `Permission::Texts` no broker `azulejo-system`.
