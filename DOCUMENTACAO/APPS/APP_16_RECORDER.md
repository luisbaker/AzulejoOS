# APP 16 — Recorder (`azulejo.recorder`)

## A. Identificação

| Campo | Detalhe |
|---|---|
| **Nome da aplicação** | Recorder / Gravador (`azulejo.recorder`) |
| **Binário** | `azulejo-recorder` |
| **Objetivo** | Gravador de notas de voz em formato WAV (PCM 16 kHz mono 16-bit), com pausa/retoma, reprodução integrada, renomeação, eliminação com undo e Live Tile. |
| **Público-alvo** | Utilizador final do AzulejoOS. |
| **Responsabilidade no ecossistema** | Aplicação nativa de gravação de áudio/voz. |
| **Tecnologias utilizadas** | Rust, Slint (`ui/main.slint`, `Timer` 1s), `azulejo` SDK (`Tile`, `paths`, `bytes`, `when`, `tr`), `serde`/`serde_json`, processos externos (`pw-record`/`arecord`, `pw-play`/`aplay`). |

---

## B. Estrutura de Pastas e Ficheiros

```text
apps/recorder/
├── azulejo.json         # Manifesto (id: azulejo.recorder, names: apenas "pt", permissions: ["microphone"])
├── Cargo.toml
├── build.rs
├── icon.svg
├── lang/
│   └── pt.po            # Apenas português (faltam 8 idiomas; validado por teste unitário)
├── src/
│   ├── main.rs
│   ├── lib.rs           # Controlador Slint, timer 1s, renomear, apagar+undo, Live Tile
│   └── model.rs         # RecorderModel, WAV header builder, spawn pw-record/arecord/pw-play/aplay, testes
├── ui/
│   └── main.slint       # UI principal (gravar/pausar/parar + lista de gravações) + página de edição
└── tests/
    └── app.rs           # Testes de integração UI
```

---

## C. Funcionalidades Existentes e Estado Real

| Funcionalidade | Estado | Evidência no Código |
|---|---|---|
| Iniciar e parar gravação WAV (`rec-<id>.wav`) | `[!]` **Implementada, mas necessita de correção** | `src/model.rs` (`start_recording`, `stop_recording`): lança `pw-record` ou `arecord`; se falhar/não escrever >= 44 bytes, gera silenciosamente um WAV de silêncio sem avisar o utilizador |
| Pausar e retomar gravação | `[!]` **Implementada, mas necessita de correção** | `src/model.rs:254-269`: `pause_recording()` e `resume_recording()` **apenas mudam `self.state` e param o cronómetro UI — NÃO pausam o processo `pw-record`/`arecord`**, que continua a gravar microfone em segundo plano enquanto a UI diz "Pausado"! |
| Reprodução de gravações na lista | **Implementada e validada** | `src/model.rs` (`toggle_play`, `poll_playback`), via `pw-play` / `aplay` |
| Renomear gravação com validação de título vazio | **Implementada e validada** | `src/lib.rs` (`on_open_recording`, `on_save_rename`), `src/model.rs` (`rename`) |
| Eliminar gravação com Undo (restaura metadados e bytes WAV) | **Implementada e validada** | `src/model.rs` (`delete`, `undo_delete`) |
| Persistência atómica de metadados (`recordings.json`) | **Implementada e validada** | `src/model.rs` (`save`) |
| Live Tile com contagem e última gravação | **Implementada e validada** | `src/lib.rs` (`sync_ui`) |
| Indicador de nível de áudio (VU meter / forma de onda) | **Por implementar** | Apenas cronómetro `MM:SS` |
| Partilha / exportação da gravação (Share Sheet / copiar para Ficheiros) | **Por implementar** | Os WAV ficam presos em `$XDG_DATA_HOME/azulejo.recorder/` |
| Compressão de áudio (Opus/OGG/M4A) | **Por implementar** | Apenas WAV PCM sem compressão (~1.9 MB/min) |
| Tradução para os 10 idiomas obrigatórios | `[!]` **Implementada, mas necessita de correção** | Apenas `lang/pt.po` existe |

---

## D. APIs, Integrações, Persistência e Permissões

- **Persistência:** `$XDG_DATA_HOME/azulejo.recorder/recordings.json` + ficheiros `rec-<ts>-<seq>.wav`.
- **Áudio:** Spawns `pw-record` / `arecord` e `pw-play` / `aplay`. Não comunica com `azulejo-audiod`.
- **Permissões no manifesto:** `["microphone"]` (nota: o broker atual não impõe controlo de microfone em apps nativas nem indicador visual de microfone ativo na StatusBar).

---

## E. Erros e Problemas Identificados

1. **Bug de privacidade e funcionalidade na Pausa (`src/model.rs:254-269`):** Carregar em "Pausar" para o contador no ecrã, mas **o processo `pw-record` / `arecord` continua a captar áudio do microfone**! O utilizador julga que a gravação está em pausa quando o microfone continua a gravar tudo para o ficheiro WAV.
2. **Fallback silencioso para WAV vazio (`src/model.rs:290-303`):** Se `pw-record` e `arecord` falharem no dispositivo real (ex.: microfone não configurado no ALSA/PipeWire), `stop_recording` grava um ficheiro WAV de silêncio e guarda-o como se a gravação tivesse tido sucesso, sem reportar erro ao utilizador.
3. **Paragem abrupta por `SIGKILL` (`stop_child`):** `child.kill()` mata `pw-record`/`arecord` com `SIGKILL`, o que frequentemente impede `arecord`/`pw-record` de atualizar o tamanho de dados (`data_len`) no cabeçalho RIFF/WAVE, podendo gerar ficheiros WAV corrompidos ou com duração incorreta. Deveria enviar `SIGINT`/`SIGTERM` primeiro.
4. **Cobertura i18n incompleta:** Faltam 8 ficheiros `.po` e entradas `names` no `azulejo.json`.

---

## F. Melhorias Recomendadas e Checklist

- [ ] **CRÍTICO (Privacidade):** Corrigir `pause_recording()` para parar/pausar efetivamente a captura do microfone (ex.: `SIGSTOP` ou motor PipeWire nativo que fecha/pausa o stream) em vez de continuar a gravar.
- [ ] Enviar `SIGINT`/`SIGTERM` (em vez de `SIGKILL`) ao terminar `pw-record`/`arecord` para fechar o cabeçalho WAV corretamente — ou usar captura nativa em Rust (`pipewire`/`cpal`).
- [ ] Reportar erro claro ao utilizador quando o backend de captura não consegue abrir o microfone, em vez de gravar silêncio silenciosamente.
- [ ] Adicionar indicador de microfone ativo na StatusBar do `shell` (privacidade).
- [ ] Adicionar VU meter em tempo real, exportação/partilha e codificação Opus opcional.
- [ ] Adicionar os 8 ficheiros `.po` em falta e entradas `names` em `azulejo.json`.
