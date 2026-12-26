# APP_07 — Photos / Fotos (`azulejo.photos`)

## 1. Identificação
- **Nome da aplicação:** Photos (`azulejo.photos`, binário `azulejo-photos`)
- **Objetivo:** Galeria de fotografias organizada por data e álbuns, visualizador em ecrã inteiro e definição de imagem de fundo do bloqueio/Início.
- **Público-alvo:** Utilizador final.
- **Responsabilidade no ecossistema:** Gestão visual de fotografias em `~/Pictures` sobre `crates/azulejo/src/pictures.rs`.
- **Tecnologias:** Rust + Slint `1.19`, `crates/azulejo` (`feature = "pictures"`).

## 2. Estrutura de pastas e ficheiros
- `apps/photos/`: `Cargo.toml`, `azulejo.json`, `build.rs`, `icon.svg`, `src/{main.rs, lib.rs}`, `ui/{main.slint, viewer.slint}`, `tests/app.rs`, `lang/{ar,bn,es,fr,hi,id,pt,ru,zh}.po` (10 idiomas completos).

## 3. Funcionalidades existentes e estado real

| Funcionalidade | Estado | Evidência / Notas técnicas |
| --- | --- | --- |
| Grelha de fotos por data + vista de Álbuns (pastas) + carregamento assíncrono | Implementada e validada | `apps/photos/src/lib.rs`, `apps/photos/tests/app.rs` |
| Visualizador em ecrã inteiro + detalhes da imagem | Implementada e validada | `apps/photos/ui/viewer.slint` |
| Seleção múltipla + definir imagem atrás do Bloqueio ou Início (`set-behind`) | Implementada e validada | `Behind` em `crates/azulejo/src/pictures.rs` |
| Pinch-to-zoom suave, rodar/recortar imagem e reprodução de vídeo | Por implementar | Não existem |
| Lixo/reciclagem com recuperação (30 dias) e criação/gestão de álbuns | Por implementar | Apagar é permanente ou não tem reciclagem |
| Modo Photo Picker (`SCM_RIGHTS`) para outras apps + Partilhar via Share Sheet | Por implementar | Depende de `azulejo-system` |

## 4. APIs, integrações, persistência e permissões
- **Permissões (`azulejo.json`):** `["photos"]`.
- **Integrações:** `apps/camera` abre fotos capturadas; `azulejo-shell` usa imagens definidas em `set-behind`.

## 5. Erros e melhorias recomendadas
- Corre fora da sandbox; falta modo Picker isolado para outras apps não precisarem de acesso total a `~/Pictures`.
- Validar desempenho com álbuns grandes (milhares de fotos) no Pixel 7 Pro.

## 6. Dependências
`crates/azulejo/src/pictures.rs`, `azulejo-shell`, `apps/camera`.

## 7. Checklist para conclusão
- [ ] Adicionar pinch-to-zoom, rotação/recorte básico e reprodução de vídeo.
- [ ] Adicionar reciclagem (recuperação de apagadas) e Partilhar.
- [ ] Implementar modo Photo Picker (`SCM_RIGHTS`).
