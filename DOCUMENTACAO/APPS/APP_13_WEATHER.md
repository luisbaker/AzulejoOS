# APP 13 — Weather (`azulejo.weather`)

## A. Identificação

| Campo | Detalhe |
|---|---|
| **Nome da aplicação** | Weather / Meteorologia (`azulejo.weather`) |
| **Binário** | `azulejo-weather` |
| **Objetivo** | Consulta de meteorologia atual e previsão a 5 dias com seleção manual de cidade (zero rastreamento de localização), cache offline-first, alternância °C/°F e atualização do Live Tile. |
| **Público-alvo** | Utilizador final do AzulejoOS. |
| **Responsabilidade no ecossistema** | Aplicação nativa de meteorologia orientada à privacidade (sem permissão `position`). |
| **Tecnologias utilizadas** | Rust, Slint (`ui/main.slint`), `azulejo` SDK (`Tile`, `paths`, `dates`, `tr`), `serde`/`serde_json`, `curl` (processo externo para API Open-Meteo). |

---

## B. Estrutura de Pastas e Ficheiros

```text
apps/weather/
├── azulejo.json         # Manifesto (id: azulejo.weather, names: apenas "pt", permissions: ["internet"])
├── Cargo.toml
├── build.rs
├── icon.svg
├── lang/
│   └── pt.po            # Apenas português (faltam 8 idiomas da regra global)
├── src/
│   ├── main.rs          # Entrypoint
│   ├── lib.rs           # Controlador Slint, thread background de refresh, Live Tile
│   └── model.rs         # Modelo, parser Open-Meteo, lista offline de 18 cidades, cache JSON, testes unitários
├── ui/
│   └── main.slint       # UI Pivot (Previsão / Cidades) + página de cidade personalizada
└── tests/
    └── app.rs           # Testes de integração UI
```

---

## C. Funcionalidades Existentes e Estado Real

| Funcionalidade | Estado | Evidência no Código |
|---|---|---|
| Previsão atual (temp, sensação térmica, humidade, vento, máx/mín, código WMO) | **Implementada e validada** | `src/model.rs` (`parse_forecast`, `condition_label`), `src/lib.rs` (`sync_ui`) |
| Previsão diária a 5 dias com probabilidade de precipitação | **Implementada e validada** | `src/model.rs` (`DailyForecast`, `short_day_label`) |
| Pesquisa em lista offline de 18 cidades (Portugal, lusofonia, mundo) | **Implementada e validada** | `src/model.rs` (`starter_cities`, `search_cities`) |
| Adicionar cidade personalizada (nome, região, lat/lon validados) | **Implementada e validada** | `src/lib.rs` (`on_open_custom_city`, `on_save_custom_city`), `validate_coords` |
| Alternância °C / °F com persistência | **Implementada e validada** | `src/model.rs` (`Unit::toggle`, `Unit::format_temp`) |
| Cache offline-first (`weather.json`) com banner de estado offline / cidade em cache | **Implementada e validada** | `src/model.rs` (`WeatherStore`), `src/lib.rs` (`sync_ui`) |
| Atualização do Live Tile (`azulejo.weather`) | **Implementada e validada** | `src/model.rs` (`update_tile`) |
| Pedido HTTP assíncrono em thread separada | `[!]` **Implementada, mas necessita de correção** | `src/model.rs:274` invoca binário externo `curl` via `Command::new("curl")` sem cliente HTTP nativo em Rust; em sandbox restrita sem `curl` no `PATH` falha sempre |
| Pesquisa de cidades online (geocoding por nome) | **Por implementar** | Utilizador tem de introduzir latitude e longitude manualmente se a cidade não estiver nas 18 pré-definidas |
| Previsão horária (próximas 24h) | **Por implementar** | Apenas `current` e `daily` (5 dias) pedidos ao Open-Meteo |
| Múltiplas cidades guardadas com swipe/favoritos e remoção de cidade personalizada | **Por implementar** | `add_custom_city` adiciona à lista, mas não há UI nem callback para remover cidades personalizadas |
| Atualização periódica em background do Live Tile | **Por implementar** | O Live Tile só atualiza quando o utilizador abre a app e carrega em atualizar; falta serviço/permissão `background` |
| Tradução para os 10 idiomas obrigatórios | `[!]` **Implementada, mas necessita de correção** | Apenas `lang/pt.po` existe; faltam `ar`, `bn`, `es`, `fr`, `hi`, `id`, `ru`, `zh` |

---

## D. APIs, Integrações, Persistência e Permissões

- **API externa:** `https://api.open-meteo.com/v1/forecast` (sem chave API, via `curl -fsS --max-time 8`).
- **Persistência:** `$XDG_DATA_HOME/azulejo.weather/weather.json` (escrita atómica via `azulejo::paths::write_atomic`).
- **Live Tile:** `azulejo::Tile::new("azulejo.weather")`.
- **Permissões no manifesto:** `["internet"]` (não pede `position` propositadamente).

---

## E. Erros e Problemas Identificados

1. **Dependência do binário externo `curl` (`src/model.rs:274`):** Ao contrário de um cliente HTTP em Rust (ex.: `ureq`/`reqwest`), depender de `Command::new("curl")` cria uma dependência implícita do sistema base e complica a execução em sandbox (`bubblewrap` / `seccomp`).
2. **Sem botão para remover cidades personalizadas:** Uma cidade adicionada manualmente nunca pode ser apagada pela UI.
3. **Sem geocoding online opcional:** Obrigar o utilizador a saber coordenadas (`lat`/`lon`) para qualquer cidade fora das 18 pré-definidas prejudica a usabilidade.
4. **Cobertura i18n incompleta:** Falta `lang/{ar,bn,es,fr,hi,id,ru,zh}.po` e `names` no `azulejo.json`.
5. **Ausência de refresh automático ao selecionar nova cidade:** `on_select_city` muda a cidade ativa e mostra o banner `"Showing saved forecast for <cidade anterior>"`, mas não dispara automaticamente um `refresh` quando há rede.

---

## F. Melhorias Recomendadas e Checklist

- [ ] Substituir `Command::new("curl")` por cliente HTTP nativo em Rust com TLS verificado.
- [ ] Adicionar geocoding opcional (ex.: Open-Meteo Geocoding API) ao adicionar cidades, mantendo a opção manual de coordenadas.
- [ ] Adicionar remoção de cidades personalizadas e previsão horária (24h).
- [ ] Disparar refresh automático (não-bloqueante) ao selecionar uma cidade diferente quando online.
- [ ] Adicionar os 8 ficheiros `.po` em falta e entradas `names` em `azulejo.json`.
- [ ] Integrar atualização periódica do Live Tile quando existir `background` scheduler no sistema.
