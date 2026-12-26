# APP_04 — Contacts / Contactos (`azulejo.contacts`)

## 1. Identificação
- **Nome da aplicação:** Contacts (`azulejo.contacts`, binário `azulejo-contacts`)
- **Objetivo:** Gerir a agenda de contactos local partilhada com Telefone e Mensagens, com base em cartões vCard (`.vcf`).
- **Público-alvo:** Utilizador final.
- **Responsabilidade no ecossistema:** Repositório único de contactos do sistema (`~/.local/share/azulejo/contacts/`), futuro embrião do People Hub.
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo/src/contacts.rs`.

## 2. Estrutura de pastas e ficheiros
- `apps/contacts/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs}`, `ui/main.slint`, `tests/app.rs`, `lang/{ar,bn,es,fr,hi,id,pt,ru,zh}.po` (10 idiomas completos).

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Listagem alfabética e pesquisa de contactos em tempo real | Implementada e validada | `apps/contacts/src/lib.rs`, `apps/contacts/tests/app.rs` |
| Criar, editar e eliminar contactos com desfazer (undo) | Implementada e validada | Persistência vCard em `crates/azulejo/src/contacts.rs` |
| Partilha imediata com Phone e Messages (mesmo diretório vCard) | Implementada e validada | Testado em `crates/azulejo/tests/stores.rs` |
| Atalhos diretos para Ligar e Enviar Mensagem | Implementada e validada | Via `azulejo::open_app` |
| Importar/exportar ficheiros `.vcf` via File Picker | Por implementar | Depende do File Picker (`SCM_RIGHTS`) |
| Sincronização CardDAV (Nextcloud / Fastmail / iCloud) | Por implementar | Depende do serviço de Contas (`AccountManager`) |
| Foto do contacto, favoritos, fusão de duplicados e campos extra (email, morada, aniversário) | Por implementar | Modelo atual focado em nome + telefone |
| Vista People Hub (histórico de chamadas + SMS por contacto + mosaico Live Tile) | Por implementar | Planeado no `docs/APPS.md` |

## 4. APIs, integrações, persistência e permissões
- **Permissões declaradas (`azulejo.json`):** `["contacts"]`.
- **Persistência:** Ficheiros `.vcf` em `~/.local/share/azulejo/contacts/`.
- **Broker:** `azulejo-system` já serve leitura (`contacts`), mas **ainda não serve escrita nem picker de contacto único**.

## 5. Erros e problemas identificados
- Sem escrita via broker (`azulejo-system`), a app ainda não pode correr dentro da sandbox com permissão controlada.
- Falta preservação completa de campos vCard arbitrários ao editar cartões importados com campos extra (`EMAIL`, `PHOTO`, `ADR`).

## 6. Dependências
`crates/azulejo` (`contacts.rs`, `phone.rs`), `apps/phone`, `apps/messages`, `azulejo-system`.

## 7. Checklist para conclusão
- [ ] Adicionar campos completos (email, notas, foto, favoritos) preservando campos vCard desconhecidos.
- [ ] Adicionar importação/exportação `.vcf` via File Picker.
- [ ] Integrar sincronização CardDAV.
- [ ] Evoluir para People Hub (histórico de chamadas/SMS + mosaico Live Tile).
