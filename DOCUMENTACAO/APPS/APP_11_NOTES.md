# APP_11 — Notes / Notas (`azulejo.notes`)

## 1. Identificação
- **Nome da aplicação:** Notes (`azulejo.notes`, binário `azulejo-notes`)
- **Objetivo:** Bloco de notas rápido offline com Live Tile da nota mais recente.
- **Público-alvo:** Utilizador final.
- **Responsabilidade no ecossistema:** App de notas nativa e modelo de referência simples do SDK `crates/azulejo`.
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo` (`Storage`, `Tile`).

## 2. Estrutura de pastas e ficheiros
- `apps/notes/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs}`, `ui/main.slint`, `tests/app.rs`, `lang/{ar,bn,es,fr,hi,id,pt,ru,zh}.po` (10 idiomas completos).

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Criar, editar, guardar e eliminar notas | Implementada e validada | `apps/notes/src/lib.rs`, `apps/notes/tests/app.rs` |
| Live Tile com a nota mais recente | Implementada e validada | `azulejo::Tile` |
| Tradução nos 10 idiomas | Implementada e validada | Todos os 9 `.po` presentes e validados |
| Pesquisa por conteúdo, listas de verificação (checklists) e desfazer eliminação | Por implementar | Não existem |
| Recuperação automática de rascunho se a app fechar durante edição | Por implementar | Previsto em `docs/APPS.md` |
| Partilhar nota via Share Sheet / exportar texto | Por implementar | Depende do Share Sheet no broker |

## 4. APIs, integrações, persistência e permissões
- **Permissões (`azulejo.json`):** Nenhuma necessária (armazenamento privado via `Storage`).
- **Persistência:** `~/.local/share/azulejo/apps/azulejo.notes/`.

## 5. Erros e melhorias recomendadas
- Sem bugs críticos identificados; é a app mais estável e completa como referência do SDK.

## 6. Dependências
`crates/azulejo`.

## 7. Checklist para conclusão
- [ ] Adicionar auto-save de rascunho, pesquisa por conteúdo, checklists e Partilhar.
