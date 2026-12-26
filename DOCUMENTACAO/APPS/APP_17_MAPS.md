# APP 17 — Maps (`azulejo.maps`)

## A. Identificação

| Campo | Detalhe |
|---|---|
| **Nome da aplicação** | Maps / Mapas (`azulejo.maps`) |
| **Binário** | `azulejo-maps` |
| **Objetivo** | Aplicação de mapas baseada em OpenStreetMap orientada à privacidade (localização apenas com consentimento explícito), com pesquisa de locais, favoritos, rotas passo-a-passo e cache de áreas offline. |
| **Público-alvo** | Utilizador final do AzulejoOS. |
| **Responsabilidade no ecossistema** | Aplicação nativa de mapas e navegação. |
| **Tecnologias utilizadas** | Rust, Slint (`ui/main.slint`), `azulejo` SDK (`Storage`, `Tile`, `paths`, `bytes`, `tr`), `serde`/`serde_json`, `curl` (Nominatim, OSRM, tiles OSM). |

---

## B. Estrutura de Pastas e Ficheiros

```text
apps/maps/
├── azulejo.json         # Manifesto (id: azulejo.maps, names: apenas "pt", permissions: ["internet"])
├── Cargo.toml
├── build.rs
├── icon.svg
├── lang/
│   └── pt.po            # Apenas português (faltam 8 idiomas)
├── src/
│   ├── main.rs
│   ├── lib.rs           # Controlador Slint, projeção de marcadores, consentimento, pesquisa, rotas, cache offline
│   ├── geo.rs           # Matemática Web Mercator (slippy tiles z/x/y), haversine, bbox, escala, testes unitários
│   └── model.rs         # Gazetteer offline (21 locais), parsers Nominatim & OSRM, download tiles via curl, persistência
├── ui/
│   └── main.slint       # UI Pivot (Map / Directions / Saved / Offline)
└── tests/
    └── app.rs           # Testes de integração UI
```

---

## C. Funcionalidades Existentes e Estado Real

| Funcionalidade | Estado | Evidência no Código |
|---|---|---|
| Matemática geográfica Web Mercator, zoom 2–18, pan, barra de escala | **Implementada e validada** | `src/geo.rs` (`lat_lon_to_tile`, `project_normalized`, `scale_bar_label`, testes unitários) |
| Renderização visual de mapa (tiles PNG OpenStreetMap no canvas) | `[!]` **Implementada, mas necessita de correção** | `src/lib.rs` apenas projeta **marcadores sobre uma grelha abstrata** (`grid_offset_x/y`, `markers`); **não renderiza os ficheiros PNG de tiles OSM no ecrã** (mesmo após descarregá-los para `tiles/{z}/{x}/{y}.png`)! |
| Pesquisa local (21 locais pré-definidos) + fallback Nominatim OSM online | `[!]` **Implementada, mas necessita de correção** | `src/lib.rs:283` chama `fetch_nominatim()` **de forma síncrona na thread principal da UI** (bloqueia a UI até 5 segundos se a rede estiver lenta) |
| Direções / Rotas (Walk/Drive/Cycle) via OSRM + fallback offline haversine | `[!]` **Implementada, mas necessita de correção** | `src/lib.rs:380` chama `compute_route()` -> `fetch_osrm_route()` **síncrono na thread da UI**; além disso `compute_route` só resolve origem/destino via `search_local` (não usa Nominatim para moradas fora dos 21 locais/favoritos) |
| Favoritos (guardar/remover com undo) + persistência `places.json` | **Implementada e validada** | `src/model.rs` (`save_place`, `remove_saved_place`, `undo_remove_place`) |
| Gestão de áreas offline (`offline.json`, estimativa de tiles/MB, download em thread, limpar cache) | `[!]` **Implementada, mas necessita de correção** | `src/lib.rs:424` descarrega até 64 tiles PNG em background via `curl`, mas o canvas nunca os carrega nem desenha |
| Fluxo de consentimento explícito de localização | **Implementada e validada** | `src/lib.rs` (`on_request_location`, `PendingDialog::LocationConsent`), `Storage` |
| Localização GNSS real (GPS/Galileo) | **Por implementar** | `model.rs:514`: `request_location()` devolve sempre `LocationOutcome::HardwareUnavailable` porque o daemon/HAL GNSS ainda não existe no sistema |
| Navegação turn-by-turn em tempo real com voz e recálculo | **Por implementar** | Apenas lista estática de passos de texto |
| Live Tile com último local guardado/selecionado | **Implementada e validada** | `src/lib.rs` (`update_live_tile`) |
| Tradução para os 10 idiomas obrigatórios | `[!]` **Implementada, mas necessita de correção** | Apenas `lang/pt.po` existe |

---

## D. APIs, Integrações, Persistência e Permissões

- **APIs externas (via `curl`):**
  - OpenStreetMap Nominatim (`nominatim.openstreetmap.org`)
  - OSRM (`router.project-osrm.org`)
  - OpenStreetMap Raster Tiles (`tile.openstreetmap.org/{z}/{x}/{y}.png`) com `User-Agent` próprio.
- **Persistência:**
  - `$XDG_DATA_HOME/azulejo.maps/places.json`
  - `$XDG_DATA_HOME/azulejo.maps/offline.json`
  - `$XDG_DATA_HOME/azulejo.maps/tiles/{z}/{x}/{y}.png`
  - `azulejo::Storage::open("azulejo.maps")` (viewport e `location_allowed`).
- **Permissões no manifesto:** `["internet"]` (nota: falta `"position"` para quando o serviço GNSS subir).

---

## E. Erros e Problemas Identificados

1. **Mapa sem renderização real de tiles (`src/lib.rs`):** O utilizador vê apenas uma grelha geométrica com pontos de marcadores, não um mapa real com ruas/terreno, apesar de `geo.rs` e `download_tile()` já gerarem e descarregarem os PNGs em `tiles/{z}/{x}/{y}.png`.
2. **Chamadas de rede síncronas na UI (`on_search_places`, `on_compute_directions`, `on_select_travel_mode`):** Chamam `curl` na thread principal do Slint (`--max-time 5`), congelando o toque e animações até 5 segundos.
3. **Rotas só aceitam locais do gazetteer local/favoritos (`resolve_place`):** Se o utilizador escrever uma rua ou cidade que não está nos 21 locais fixos nem nos favoritos, o cálculo de rota falha com `"Couldn't find one of those places"`.
4. **Dependência do binário externo `curl`** e **falta de 8 ficheiros `.po`**.
5. **Ausência de `position` no manifesto e daemon GNSS no sistema:** Botão de localização devolve sempre hardware indisponível.

---

## F. Melhorias Recomendadas e Checklist

- [ ] Renderizar os tiles PNG (da cache local ou descarregados em background) diretamente no canvas Slint (ex.: `slint::Image` composto de uma grelha de tiles).
- [ ] Mover `fetch_nominatim()` e `fetch_osrm_route()` para threads assíncronas (como já feito em `apps/weather`) e substituir `curl` por cliente HTTP Rust.
- [ ] Permitir geocoding online em `resolve_place()` para cálculo de rotas entre quaisquer dois endereços.
- [ ] Integrar com o futuro daemon GNSS (`azulejo-locationd` / permissão `position` no broker) quando o hardware GNSS do Pixel 7 Pro subir.
- [ ] Adicionar os 8 ficheiros `.po` em falta e entradas `names` em `azulejo.json`.
