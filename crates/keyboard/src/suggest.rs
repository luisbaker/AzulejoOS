// SPDX-License-Identifier: MIT
//! Compact offline word-suggestion and autocorrect engine.
//!
//! Supports English and European Portuguese starter dictionaries, accent-folded
//! matching (`nao` -> `não`, `definicoes` -> `definições`), Damerau-Levenshtein
//! distance-1 typo correction, frequency ranking, and session-learned words.

use std::collections::HashMap;

/// Active dictionary language preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Portuguese,
    Bilingual,
}

/// A single candidate returned for the suggestion bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub word: String,
    pub is_autocorrect: bool,
}

/// Text edit required to replace the current word with a chosen suggestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub delete_bytes: usize,
    pub commit_text: String,
}

#[derive(Debug, Clone)]
struct Entry {
    word: String,
    folded: String,
    freq: u32,
}

/// Offline suggestion and autocorrect engine.
#[derive(Debug, Clone)]
pub struct Suggester {
    entries: Vec<Entry>,
    learned: HashMap<String, u32>,
}

impl Default for Suggester {
    fn default() -> Self {
        Self::new(Language::Bilingual)
    }
}

impl Suggester {
    pub fn new(language: Language) -> Self {
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut entries: Vec<Entry> = Vec::new();

        let mut add_list = |words: &[&str], base_freq: u32| {
            let total = words.len() as u32;
            for (idx, &w) in words.iter().enumerate() {
                let freq = base_freq + (total.saturating_sub(idx as u32)) * 2;
                let key = w.to_lowercase();
                if let Some(&pos) = seen.get(&key) {
                    entries[pos].freq = entries[pos].freq.max(freq);
                } else {
                    seen.insert(key, entries.len());
                    entries.push(Entry {
                        word: w.to_string(),
                        folded: fold_accents(w),
                        freq,
                    });
                }
            }
        };

        match language {
            Language::English => add_list(ENGLISH_WORDS, 100),
            Language::Portuguese => add_list(PORTUGUESE_WORDS, 100),
            Language::Bilingual => {
                add_list(ENGLISH_WORDS, 100);
                add_list(PORTUGUESE_WORDS, 100);
            }
        }

        Self {
            entries,
            learned: HashMap::new(),
        }
    }

    /// Record a committed word so it ranks higher in future suggestions.
    pub fn learn(&mut self, word: &str) {
        let trimmed = word.trim();
        if trimmed.chars().count() < 2 || !trimmed.chars().all(|c| c.is_alphabetic() || c == '\'' || c == '-') {
            return;
        }
        let lower = trimmed.to_lowercase();
        let count = self.learned.entry(lower.clone()).or_insert(0);
        *count = count.saturating_add(1);

        if !self.entries.iter().any(|e| e.word.eq_ignore_ascii_case(&lower) || e.word == lower) {
            self.entries.push(Entry {
                folded: fold_accents(&lower),
                word: lower,
                freq: 250,
            });
        }
    }

    /// Iterate over all dictionary words and their frequencies (used by swipe typing).
    pub(crate) fn dictionary(&self) -> impl Iterator<Item = (&str, &str, u32)> {
        self.entries.iter().map(|e| {
            let boost = self.learned.get(&e.word).copied().unwrap_or(0) * 120;
            (e.word.as_str(), e.folded.as_str(), e.freq + boost)
        })
    }

    /// Return up to `max_results` ranked suggestions for the current word prefix.
    pub fn suggest(&self, prefix: &str, max_results: usize) -> Vec<Suggestion> {
        let trimmed = prefix.trim();
        if trimmed.is_empty() || max_results == 0 {
            return Vec::new();
        }
        let folded_input = fold_accents(trimmed);
        let input_len = folded_input.chars().count();

        // (score, is_autocorrect, word)
        let mut scored: Vec<(i64, bool, String)> = Vec::new();

        for (word, folded, freq) in self.dictionary() {
            let word_len = folded.chars().count();
            if folded == folded_input {
                // Exact (or accent-corrected) match.
                let is_accent_fix = word != trimmed.to_lowercase();
                let score = 100_000 + freq as i64 + if is_accent_fix { 500 } else { 0 };
                scored.push((score, is_accent_fix, apply_case(trimmed, word)));
            } else if folded.starts_with(&folded_input) {
                // Prefix completion: prefer high frequency and shorter completions.
                let extra = word_len.saturating_sub(input_len) as i64;
                let score = 50_000 + freq as i64 - extra * 35;
                scored.push((score, false, apply_case(trimmed, word)));
            } else if input_len >= 2
                && word_len.abs_diff(input_len) <= 1
                && damerau_levenshtein_is_one(&folded_input, folded)
            {
                // Single-edit typo correction (substitution, omission, insertion, transposition).
                let score = 20_000 + freq as i64;
                scored.push((score, true, apply_case(trimmed, word)));
            }
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));

        let mut out = Vec::with_capacity(max_results);
        for (_, is_autocorrect, word) in scored {
            if out.iter().any(|s: &Suggestion| s.word == word) {
                continue;
            }
            out.push(Suggestion {
                word,
                is_autocorrect,
            });
            if out.len() == max_results {
                break;
            }
        }
        out
    }

    /// If `word` is misspelled or missing accents, return the best automatic correction.
    pub fn autocorrect_on_space(&self, word: &str) -> Option<String> {
        let trimmed = word.trim();
        if trimmed.chars().count() < 2 {
            return None;
        }
        let lower = trimmed.to_lowercase();
        if self.entries.iter().any(|e| e.word == lower) {
            return None;
        }
        self.suggest(trimmed, 1)
            .into_iter()
            .find(|s| s.is_autocorrect)
            .map(|s| s.word)
    }
}

/// Compute the byte deletion and text commit needed to replace `current_word`
/// with `candidate` and insert a trailing space.
pub fn apply_suggestion(current_word: &str, candidate: &str) -> Replacement {
    Replacement {
        delete_bytes: current_word.len(),
        commit_text: format!("{candidate} "),
    }
}

/// Extract the trailing word currently being typed before the cursor.
pub fn current_word_before_cursor(text_before_cursor: &str) -> &str {
    let bytes = text_before_cursor.as_bytes();
    let mut start = bytes.len();
    for (idx, ch) in text_before_cursor.char_indices().rev() {
        if ch.is_alphabetic() || ch == '\'' || ch == '-' {
            start = idx;
        } else {
            break;
        }
    }
    &text_before_cursor[start..]
}

/// Lowercase and fold Latin diacritics to ASCII base letters for matching.
pub fn fold_accents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.to_lowercase().chars() {
        let base = match ch {
            'á' | 'à' | 'ã' | 'â' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'õ' | 'ô' | 'ö' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' | 'ć' | 'č' => 'c',
            'ñ' | 'ń' => 'n',
            'ý' | 'ÿ' => 'y',
            'ś' | 'š' => 's',
            'ž' | 'ź' => 'z',
            _ => ch,
        };
        out.push(base);
    }
    out
}

/// Preserve user's capitalization style (Title Case or ALL CAPS).
fn apply_case(typed: &str, candidate: &str) -> String {
    let mut chars = typed.chars();
    let Some(first) = chars.next() else {
        return candidate.to_string();
    };
    if first.is_uppercase() {
        let rest: Vec<char> = chars.collect();
        if !rest.is_empty() && rest.iter().all(|c| c.is_uppercase()) {
            return candidate.to_uppercase();
        }
        let mut cand_chars = candidate.chars();
        if let Some(c0) = cand_chars.next() {
            let mut out = c0.to_uppercase().to_string();
            out.push_str(cand_chars.as_str());
            return out;
        }
    }
    candidate.to_string()
}

/// Fast check whether optimal string alignment (Damerau-Levenshtein) distance is exactly 1.
fn damerau_levenshtein_is_one(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (la, lb) = (a.len(), b.len());
    if la.abs_diff(lb) > 1 {
        return false;
    }

    if la == lb {
        let mut diffs = Vec::new();
        for i in 0..la {
            if a[i] != b[i] {
                diffs.push(i);
                if diffs.len() > 2 {
                    return false;
                }
            }
        }
        return match diffs.as_slice() {
            [_] => true, // single substitution
            [i, j] => *j == *i + 1 && a[*i] == b[*j] && a[*j] == b[*i], // adjacent transposition
            _ => false,
        };
    }

    // Single insertion or deletion.
    let (short, long) = if la < lb { (&a, &b) } else { (&b, &a) };
    let (mut i, mut j) = (0, 0);
    let mut skipped = false;
    while i < short.len() && j < long.len() {
        if short[i] == long[j] {
            i += 1;
            j += 1;
        } else if !skipped {
            skipped = true;
            j += 1;
        } else {
            return false;
        }
    }
    true
}

const ENGLISH_WORDS: &[&str] = &[
    "the", "be", "to", "of", "and", "in", "that", "have", "it", "for", "not", "on", "with", "he",
    "as", "you", "do", "at", "this", "but", "his", "by", "from", "they", "we", "say", "her", "she",
    "or", "an", "will", "my", "one", "all", "would", "there", "their", "what", "so", "up", "out",
    "if", "about", "who", "get", "which", "go", "me", "when", "make", "can", "like", "time", "no",
    "just", "him", "know", "take", "people", "into", "year", "your", "good", "some", "could",
    "them", "see", "other", "than", "then", "now", "look", "only", "come", "its", "over", "think",
    "also", "back", "after", "use", "two", "how", "our", "work", "first", "well", "way", "even",
    "new", "want", "because", "any", "these", "give", "day", "most", "us", "hello", "world",
    "thanks", "thank", "please", "sorry", "yes", "okay", "sure", "great", "nice", "fine", "today",
    "tomorrow", "yesterday", "morning", "evening", "night", "soon", "later", "here", "where",
    "home", "house", "phone", "call", "message", "text", "send", "sent", "read", "write", "note",
    "notes", "photo", "photos", "camera", "battery", "screen", "settings", "update", "wifi",
    "network", "signal", "sound", "volume", "bright", "brightness", "dark", "light", "colour",
    "color", "accent", "start", "search", "open", "close", "save", "delete", "undo", "cancel",
    "done", "next", "previous", "email", "address", "number", "contact", "contacts", "friend",
    "family", "meeting", "schedule", "calendar", "alarm", "clock", "weather", "rain", "sunny",
    "coffee", "lunch", "dinner", "water", "train", "bus", "car", "airport", "flight", "hotel",
    "street", "city", "music", "video", "play", "pause", "stop", "fast", "slow", "quick", "easy",
    "hard", "ready", "waiting", "working", "running", "moving", "typing", "keyboard", "swipe",
    "cursor", "touch", "press", "hold", "tap", "button", "switch", "check", "confirm", "password",
    "security", "private", "public", "system", "device", "storage", "memory", "folder", "file",
    "files", "share", "copy", "paste", "edit", "rename", "create", "build", "test", "release",
    "happy", "love", "best", "better", "much", "many", "very", "really", "always", "never",
    "maybe", "still", "already", "almost", "enough", "right", "left", "down", "around", "before",
    "between", "during", "without", "through", "should", "must", "might", "need", "help", "find",
    "found", "keep", "kept", "leave", "leaving", "bring", "brought", "start", "started", "finish",
    "finished", "change", "changed", "remember", "forget", "understand", "question", "answer",
];

const PORTUGUESE_WORDS: &[&str] = &[
    "que", "não", "com", "para", "uma", "por", "mais", "como", "mas", "foi", "está", "seu", "sua",
    "muito", "bem", "também", "quando", "muito", "sem", "mesmo", "aos", "ter", "seus", "quem",
    "nas", "esse", "eles", "estão", "você", "tinha", "foram", "essa", "num", "nem", "suas", "meu",
    "minha", "têm", "numa", "pelos", "elas", "havia", "seja", "qual", "será", "nós", "tenho",
    "lhe", "deles", "essas", "esses", "pelas", "este", "fosse", "dele", "tu", "te", "vocês", "vos",
    "lhes", "meus", "minhas", "teu", "tua", "teus", "tuas", "nosso", "nossa", "nossos", "nossas",
    "olá", "bom", "boa", "dia", "tarde", "noite", "obrigado", "obrigada", "desculpa", "sim",
    "talvez", "claro", "certo", "ótimo", "hoje", "amanhã", "ontem", "agora", "depois", "antes",
    "sempre", "nunca", "ainda", "já", "só", "até", "após", "além", "então", "porque", "porquê",
    "onde", "aqui", "ali", "casa", "trabalho", "tempo", "hora", "horas", "minuto", "minutos",
    "semana", "mês", "ano", "vida", "mundo", "gente", "pessoa", "pessoas", "amigo", "amiga",
    "família", "mãe", "pai", "irmão", "irmã", "filho", "filha", "coração", "mão", "pão", "cão",
    "chão", "razão", "país", "cidade", "lisboa", "porto", "portugal", "português", "telemóvel",
    "ecrã", "definições", "mensagem", "mensagens", "chamada", "chamadas", "contacto", "contactos",
    "nota", "notas", "ficheiro", "ficheiros", "pasta", "fotografia", "câmara", "bateria", "rede",
    "sinal", "som", "volume", "brilho", "escuro", "claro", "cor", "cores", "início", "pesquisar",
    "abrir", "fechar", "guardar", "apagar", "anular", "cancelar", "concluir", "seguinte", "enviar",
    "escrever", "ler", "falar", "ligar", "atender", "desligar", "reiniciar", "atualizar",
    "palavra-passe", "segurança", "sistema", "armazenamento", "teclado", "espaço", "cursor",
    "número", "morada", "correio", "horário", "reunião", "almoço", "jantar", "café", "água",
    "comboio", "autocarro", "carro", "avião", "viagem", "férias", "praia", "sol", "chuva",
    "rápido", "fácil", "difícil", "possível", "impossível", "informação", "atenção", "solução",
    "saúde", "saída", "último", "próximo", "sábado", "domingo", "segunda", "terça", "quarta",
    "quinta", "sexta", "março", "álbum", "página", "música", "vídeo", "ninguém", "alguém",
    "tudo", "nada", "coisa", "coisas", "novo", "nova", "grande", "pequeno", "melhor", "pior",
    "quero", "posso", "preciso", "ajuda", "encontrar", "lembrar", "esquecer", "perceber",
    "pergunta", "resposta", "chegar", "voltar", "ficar", "passar", "saber", "ver", "dar", "fazer",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_matching_and_frequency_ranking() {
        let s = Suggester::new(Language::Bilingual);
        let res = s.suggest("hel", 4);
        assert!(res.iter().any(|c| c.word == "hello"));
        assert!(res.iter().any(|c| c.word == "help"));
        assert!(res.len() <= 4);
    }

    #[test]
    fn accent_folding_suggests_portuguese_accents() {
        let s = Suggester::new(Language::Bilingual);
        let res = s.suggest("nao", 3);
        assert_eq!(res[0].word, "não");
        assert!(res[0].is_autocorrect);

        let res2 = s.suggest("definicoes", 3);
        assert_eq!(res2[0].word, "definições");

        assert_eq!(s.autocorrect_on_space("ola").as_deref(), Some("olá"));
    }

    #[test]
    fn edit_distance_one_typo_correction() {
        let s = Suggester::new(Language::Bilingual);
        // Transposition: "teh" -> "the"
        let res = s.suggest("teh", 3);
        assert_eq!(res[0].word, "the");
        assert!(res[0].is_autocorrect);

        // Omission: "helo" -> "hello"
        assert_eq!(s.autocorrect_on_space("helo").as_deref(), Some("hello"));

        // Omission in Portuguese: "obrigdo" -> "obrigado"
        assert_eq!(
            s.autocorrect_on_space("obrigdo").as_deref(),
            Some("obrigado")
        );
    }

    #[test]
    fn preserves_case_and_learns_session_words() {
        let mut s = Suggester::new(Language::Bilingual);
        let res = s.suggest("Hel", 3);
        assert!(res.iter().any(|c| c.word == "Hello"));

        let res_caps = s.suggest("HEL", 3);
        assert!(res_caps.iter().any(|c| c.word == "HELLO"));

        s.learn("azulejo");
        s.learn("azulejo");
        let learned = s.suggest("azul", 3);
        assert_eq!(learned[0].word, "azulejo");
    }

    #[test]
    fn replacement_calculates_exact_utf8_bytes() {
        let rep = apply_suggestion("definicoes", "definições");
        assert_eq!(rep.delete_bytes, 10);
        assert_eq!(rep.commit_text, "definições ");

        assert_eq!(current_word_before_cursor("Olá mundo"), "mundo");
        assert_eq!(current_word_before_cursor("Olá "), "");
    }
}
