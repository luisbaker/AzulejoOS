# APP_08 — Files / Ficheiros (`azulejo.files`)

## 1. Identificação
- **Nome da aplicação:** Files (`azulejo.files`, binário `azulejo-files`)
- **Objetivo:** Gestor de ficheiros local limitado à pasta do utilizador (nunca acima de `~`), com cópia, movimentação, renomeação, eliminação e pesquisa recursiva.
- **Público-alvo:** Utilizador final.
- **Responsabilidade no ecossistema:** Exploração e gestão de ficheiros locais do utilizador.
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo`, `df` (espaço em disco).

## 2. Estrutura de pastas e ficheiros
- `apps/files/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs, work.rs}`, `ui/main.slint`, `tests/app.rs`, `lang/{ar,bn,es,fr,hi,id,pt,ru,zh}.po` (10 idiomas completos).

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Navegação de pastas com breadcrumbs, ordenação e detalhes | Implementada e validada | `apps/files/src/lib.rs`, `ui/main.slint` |
| Criar pasta, renomear, copiar, mover (sem sobrescrever ficheiros existentes), eliminar | Implementada e validada | `apps/files/src/work.rs` + `tests/app.rs` |
| Pesquisa recursiva case-insensitive (ex.: `TRAIN` → `Trip/Tickets/train.pdf`) | Implementada e validada | Corrigido callback stale em `e212c3d` |
| Modo File Picker (`SCM_RIGHTS`) para apps em sandbox | Por implementar | **Essencial para segurança do sistema** |
| Abrir PDFs, vídeos, músicas e ficheiros na app por defeito + Partilhar | [!] Parcial | Só abre tipos suportados por `open_app` fora da sandbox; sem visualizador PDF/Vídeo dedicado |
| Compressão/extração ZIP, Lixo (reciclagem) e armazenamento USB-OTG | Por implementar | Não existem |

## 4. APIs, integrações, persistência e permissões
- **Permissões (`azulejo.json`):** `["files"]`.
- **Integrações:** `df` para quota de disco, `azulejo::packages` e `azulejo::open_app`.

## 5. Erros e melhorias recomendadas
- Eliminar dependência externa de `Command::new("df")` usando `statvfs` direto via `rustix`/`libc` (mais rápido e funciona em sandbox).
- Adicionar modo File Picker seguro via `azulejo-system`.

## 6. Dependências
`crates/azulejo`, `azulejo-system` (futuro Picker).

## 7. Checklist para conclusão
- [ ] Substituir `df` por `statvfs`.
- [ ] Implementar modo File Picker (`SCM_RIGHTS`) + Share Sheet.
- [ ] Adicionar reciclagem, suporte ZIP e deteção de USB-OTG.
