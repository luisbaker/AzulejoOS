# APP 14 — Music (`azulejo.music`)

## A. Identificação

| Campo | Detalhe |
|---|---|
| **Nome da aplicação** | Music / Música (`azulejo.music`) |
| **Binário** | `azulejo-music` |
| **Objetivo** | Leitor de música offline com indexação da pasta local `~/Music`, vistas por Faixas/Artistas/Álbuns/Playlists, controlo de fila (shuffle/repeat) e Live Tile. |
| **Público-alvo** | Utilizador final do AzulejoOS. |
| **Responsabilidade no ecossistema** | Aplicação nativa de reprodução de áudio local. |
| **Tecnologias utilizadas** | Rust, Slint (`ui/main.slint`, `Timer` 1s), `azulejo` SDK (`Tile`, `paths`, `tr`), `serde`/`serde_json`, processos externos de áudio (`pw-play` / `ffplay` / `aplay`). |

---

## B. Estrutura de Pastas e Ficheiros

```text
apps/music/
├── azulejo.json         # Manifesto (id: azulejo.music, names: apenas "pt", permissions: ["files"])
├── Cargo.toml
├── build.rs
├── icon.svg
├── lang/
│   └── pt.po            # Apenas português (faltam 8 idiomas)
├── src/
│   ├── main.rs
│   ├── lib.rs           # Controlador Slint, timer 1s, navegação de detalhe/playlists
│   └── library.rs       # Scanner de ficheiros, parser de metadados por caminho, fila, playlists, AudioBackend, testes
├── ui/
│   └── main.slint       # UI Pivot (Now Playing / Songs / Artists / Albums / Playlists) + páginas secundárias
└── tests/
    └── app.rs           # Testes de integração UI
```

---

## C. Funcionalidades Existentes e Estado Real

| Funcionalidade | Estado | Evidência no Código |
|---|---|---|
| Scan recursivo de `~/Music` (`mp3, flac, ogg, opus, wav, m4a`) | **Implementada e validada** | `src/library.rs` (`scan_dir`, `walk_dir`, `AUDIO_EXTENSIONS`) |
| Extração de metadados (artista/álbum/título/faixa) | `[!]` **Implementada, mas necessita de correção** | `src/library.rs` (`parse_track`): **não lê tags ID3/Vorbis/FLAC/MP4** — infere apenas pelo caminho `Artista/Álbum/01 - Título.ext`; duração é hardcoded a `180s` (`DEFAULT_DURATION_SECS`) para tudo exceto `.wav`! |
| Reprodução de áudio (Play/Pause/Next/Prev) | `[!]` **Implementada, mas necessita de correção** | `src/library.rs` (`AudioBackend::start`): lança `pw-play` / `ffplay` / `aplay` como processo filho; **Pause mata o processo (`stop()`) e Resume reinicia a faixa do segundo 0** (sem pausa real nem seek)! |
| Barra de progresso e tempo decorrido | `[!]` **Implementada, mas necessita de correção** | `src/lib.rs` (`tick_timer`): conta segundos localmente com base nos `180s` estimados, sem sincronização com o processo real de áudio e sem seek interativo |
| Shuffle e Repeat (`Off` / `All` / `One`) | **Implementada e validada** | `src/library.rs` (`toggle_shuffle`, `cycle_repeat`, `apply_shuffle_order`) |
| Gestão de Playlists (criar, apagar, adicionar faixa, abrir) | **Implementada e validada** | `src/library.rs` (`create_playlist`, `delete_playlist`, `add_to_playlist`), `src/lib.rs` |
| Persistência de playlists, shuffle, repeat e última faixa (`library.json`) | **Implementada e validada** | `src/library.rs` (`PersistedLibrary`, `save`) |
| Live Tile com faixa atual | **Implementada e validada** | `src/library.rs` (`sync_tile`) |
| Controlo de reprodução no ecrã de bloqueio / MediaSession / Audio Focus | **Por implementar** | Sem integração com `azulejo-audiod`, MPRIS ou controlos de lockscreen no `shell` |
| Reprodução em background quando a app fecha / é suspensa | **Por implementar** | `AudioBackend::drop` mata o processo filho ao sair da app |
| Capas de álbum (embedded art / `cover.jpg`) | **Por implementar** | Não há leitura nem exibição de artwork |
| Remover faixa de uma playlist / reordenar fila | **Por implementar** | Apenas adicionar faixa ou apagar playlist inteira |
| Tradução para os 10 idiomas obrigatórios | `[!]` **Implementada, mas necessita de correção** | Apenas `lang/pt.po` existe |

---

## D. APIs, Integrações, Persistência e Permissões

- **Persistência:** `$XDG_DATA_HOME/azulejo.music/library.json`.
- **Leitura de ficheiros:** `AZULEJO_MUSIC_DIR` / `XDG_MUSIC_DIR` / `~/Music`.
- **Áudio:** Spawns `pw-play`, `ffplay` ou `aplay` diretamente; **não comunica com `azulejo-audiod`**.
- **Permissões no manifesto:** `["files"]` (não existe ainda `audio-playback` ou MediaSession no broker).

---

## E. Erros e Problemas Identificados

1. **Pausa destrutiva (Bug funcional grave):** Em `library.rs` (`toggle_play`), pausar chama `self.audio.stop()` (que faz `child.kill()`), e retomar chama `self.audio.start(&track.path)` que recomeça o áudio do início `0:00`, enquanto `elapsed_secs` continua de onde parou — causando dessincronização imediata entre o áudio ouvido e a barra de progresso.
2. **Duração hardcoded a 3:00 (`180s`):** Qualquer ficheiro `.mp3`, `.flac`, `.ogg`, `.opus`, `.m4a` tem duração fixa de 180 segundos (`DEFAULT_DURATION_SECS`), fazendo o timer saltar para a faixa seguinte aos 3 minutos mesmo que a música tenha 5 minutos (ou ficar em silêncio se tiver 2 minutos).
3. **Sem leitura de tags reais (ID3/Vorbis/FLAC):** Ficheiros planos sem estrutura de pastas `Artista/Álbum/` aparecem como "Unknown artist".
4. **Sem integração com `azulejo-audiod` / Audio Focus:** Não pausa quando entra uma chamada telefónica nem respeita volume de media/auriculares BT de forma coordenada.
5. **Codificação/i18n:** Faltam 8 ficheiros `.po` e `names` no `azulejo.json`.

---

## F. Melhorias Recomendadas e Checklist

- [ ] Substituir `pw-play`/`ffplay`/`aplay` por um motor de áudio embutido (ex.: `symphonia` + `cpal`/PipeWire ou GStreamer) com pausa real, seek e duração exata.
- [ ] Ler metadados reais (ID3v2, Vorbis Comments, FLAC, MP4) e capas de álbum (ex.: `lofty`).
- [ ] Integrar com `azulejo-audiod` para Audio Focus (pausar em chamadas/alarmes) e publicar estado MediaSession para controlos no ecrã de bloqueio do `shell`.
- [ ] Permitir remover faixas individuais de uma playlist e pesquisar na biblioteca.
- [ ] Adicionar os 8 ficheiros `.po` em falta e entradas `names` em `azulejo.json`.
