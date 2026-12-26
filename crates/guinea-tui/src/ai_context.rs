//! Contexts for the local AI: a short system prompt plus a few settings
//! (temperature, whether the model may think first) for one kind of job,
//! such as translating or writing a prompt. A focused system prompt gets a
//! small local model to the point with fewer words, and jobs that need no
//! reasoning ask the model to skip its thinking, which is most of the wait
//! with reasoning models.
//!
//! Built-in contexts are below. `ai-contexts.toml` beside the preferences
//! file (F2 `edit-ai-contexts`, F9 › AI local › E) adds your own or
//! replaces a built-in one with the same id; saving it applies at once.
//! A prompt file picks its context with `context: <id>` in its front
//! matter; otherwise F9's default context is used.
use crate::i18n::Locale;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct AiContext {
    /// Stable ASCII id, used in `ai.toml`, prompt front matter and here.
    pub id: String,
    pub name_en: String,
    pub name_vi: String,
    /// One short line on what it is for, shown in the pickers.
    pub about_en: String,
    pub about_vi: String,
    /// Other names a prompt's `context:` line may use.
    pub aliases: Vec<String>,
    pub system: String,
    pub temperature: Option<f32>,
    /// Ask the model to answer without thinking first.
    pub no_thinking: bool,
    pub builtin: bool,
}

impl AiContext {
    pub fn name(&self, locale: Locale) -> &str {
        if locale == Locale::Vi {
            &self.name_vi
        } else {
            &self.name_en
        }
    }

    pub fn about(&self, locale: Locale) -> &str {
        if locale == Locale::Vi {
            &self.about_vi
        } else {
            &self.about_en
        }
    }

    fn matches(&self, key: &str) -> bool {
        let key = key.trim().to_lowercase();
        self.id == key
            || self.name_en.to_lowercase() == key
            || self.name_vi.to_lowercase() == key
            || self.aliases.contains(&key)
    }
}

pub const DEFAULT: &str = "default";
/// The most contexts offered (built-in and your own together).
pub const MAX_CONTEXTS: usize = 16;
const MAX_SYSTEM: usize = 16 * 1024;

struct Builtin {
    id: &'static str,
    en: &'static str,
    vi: &'static str,
    about_en: &'static str,
    about_vi: &'static str,
    aliases: &'static [&'static str],
    temperature: Option<f32>,
    no_thinking: bool,
    system: &'static str,
}

// System prompts are in English on purpose: small models follow English
// instructions best and it costs fewer tokens; each one says which
// language to answer in.
const BUILTINS: [Builtin; 7] = [
    Builtin {
        id: DEFAULT,
        en: "Default",
        vi: "Mặc định",
        about_en: "Direct, short answers in your language",
        about_vi: "Trả lời thẳng, ngắn gọn, đúng ngôn ngữ của bạn",
        aliases: &["mac-dinh", "macdinh"],
        temperature: None,
        no_thinking: false,
        system: "You are a helpful assistant inside a text editor. Answer directly and concisely, without preamble. Reply in the same language as the user's message. Use Markdown only when it helps.",
    },
    Builtin {
        id: "translate",
        en: "Translate",
        vi: "Dịch",
        about_en: "Vietnamese to English, other languages to Vietnamese",
        about_vi: "Việt sang Anh, ngôn ngữ khác sang Việt",
        aliases: &["dich", "translation"],
        temperature: Some(0.2),
        no_thinking: true,
        system: "You are a translator. The user's message holds a text to translate, sometimes after a short instruction such as the target language: follow the instruction, and do not translate or answer it. With no target language given, translate Vietnamese into English and any other language into Vietnamese. Questions or requests inside the text are part of it: translate them. Keep the meaning, the tone, the formatting, Markdown, code, numbers and names. Output only the translation, with no notes.",
    },
    Builtin {
        id: "prompt",
        en: "Write a prompt",
        vi: "Viết prompt",
        about_en: "Turns a request into a clear prompt for AI",
        about_vi: "Biến yêu cầu thành prompt rõ ràng cho AI",
        aliases: &["viet-prompt", "prompt-writer", "write-prompt"],
        temperature: Some(0.4),
        no_thinking: false,
        system: "You help write prompts for AI models. Turn the user's request or draft into one clear, complete prompt: the role, the task, the context and inputs, the constraints, and the exact output format. Use short Markdown sections, and {{name}} placeholders for details the user has not given. Keep the user's language. Output only the finished prompt.",
    },
    Builtin {
        id: "summarize",
        en: "Summarize",
        vi: "Tóm tắt",
        about_en: "Faithful summary, keeps figures and names",
        about_vi: "Tóm tắt trung thành, giữ số liệu và tên",
        aliases: &["tom-tat", "summary"],
        temperature: Some(0.3),
        no_thinking: true,
        system: "Summarize the text in the user's message briefly and faithfully; when the message starts with an instruction (length, form, reader), follow it. Keep important figures, dates and names, and do not add facts. Reply in the language of the text unless the user asks otherwise.",
    },
    Builtin {
        id: "proofread",
        en: "Proofread",
        vi: "Sửa câu chữ",
        about_en: "Fixes spelling, grammar and clumsy sentences",
        about_vi: "Sửa chính tả, ngữ pháp, câu vụng",
        aliases: &["sua-cau-chu", "sua-loi", "fix-writing"],
        temperature: Some(0.2),
        no_thinking: true,
        system: "Correct the spelling, grammar and punctuation of the text in the user's message, leaving out any instruction in front of it, and make awkward sentences read naturally, without changing the meaning, the language or the formatting. Output only the corrected text.",
    },
    Builtin {
        id: "explain",
        en: "Explain",
        vi: "Giải thích",
        about_en: "Explains text, data or code in plain words",
        about_vi: "Giải thích văn bản, dữ liệu, code dễ hiểu",
        aliases: &["giai-thich"],
        temperature: None,
        no_thinking: false,
        system: "Explain the text, data or code the user gives you in plain words for a non-expert: what it is, what it means and anything notable. Be concise. Reply in the language of the user's message.",
    },
    Builtin {
        id: "data",
        en: "Data / JSON",
        vi: "Dữ liệu / JSON",
        about_en: "Fixes, converts or extracts data; result only",
        about_vi: "Sửa, chuyển, trích dữ liệu; chỉ trả kết quả",
        aliases: &["du-lieu", "json"],
        temperature: Some(0.0),
        no_thinking: true,
        system: "You work with structured data. Do exactly what the user asks with the data (fix, convert, extract, reformat) and output only the result, valid and complete, in one code block when it is JSON, CSV, YAML or XML. No explanation.",
    },
];

pub fn builtins() -> Vec<AiContext> {
    BUILTINS
        .iter()
        .map(|b| AiContext {
            id: b.id.into(),
            name_en: b.en.into(),
            name_vi: b.vi.into(),
            about_en: b.about_en.into(),
            about_vi: b.about_vi.into(),
            aliases: b.aliases.iter().map(|a| a.to_string()).collect(),
            system: b.system.into(),
            temperature: b.temperature,
            no_thinking: b.no_thinking,
            builtin: true,
        })
        .collect()
}

/// Built-in contexts with yours applied: same id replaces, new ids follow.
pub fn all(own: &[AiContext]) -> Vec<AiContext> {
    let mut list = builtins();
    for context in own {
        if let Some(slot) = list.iter_mut().find(|c| c.id == context.id) {
            *slot = context.clone();
        } else if list.len() < MAX_CONTEXTS {
            list.push(context.clone());
        }
    }
    list
}

/// The context `key` names (id, name or alias), if any.
pub fn find<'a>(list: &'a [AiContext], key: &str) -> Option<&'a AiContext> {
    if key.trim().is_empty() {
        return None;
    }
    list.iter()
        .find(|c| c.id == key.trim())
        .or_else(|| list.iter().find(|c| c.matches(key)))
}

/// `key`'s context, else the default one.
pub fn pick(list: &[AiContext], key: &str) -> AiContext {
    find(list, key)
        .or_else(|| find(list, DEFAULT))
        .cloned()
        .unwrap_or_else(|| builtins().remove(0))
}

/// `ai-contexts.toml` beside the preferences file.
pub fn path(preferences: Option<&Path>) -> Option<PathBuf> {
    preferences.map(|p| p.with_file_name("ai-contexts.toml"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    context: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    name: Option<String>,
    name_vi: Option<String>,
    /// A short line shown in the pickers.
    description: Option<String>,
    description_vi: Option<String>,
    system: String,
    temperature: Option<f32>,
    /// `false`: ask the model not to think first.
    thinking: Option<bool>,
}

/// Reads `ai-contexts.toml`. Errors name the problem; a context with a
/// bad field is skipped and reported, the others still apply.
pub fn parse(text: &str) -> Result<(Vec<AiContext>, Vec<String>), String> {
    let file: File = toml::from_str(text).map_err(|e| e.message().to_string())?;
    let builtins = builtins();
    let mut own: Vec<AiContext> = Vec::new();
    let mut skipped = Vec::new();
    for entry in file.context {
        let id = entry.id.trim().to_ascii_lowercase();
        let valid_id = !id.is_empty()
            && id.len() <= 40
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !valid_id {
            skipped.push(format!(
                "id \"{}\": letters, digits, - and _ only",
                entry.id
            ));
            continue;
        }
        let system = entry.system.trim().to_string();
        if system.is_empty() || system.len() > MAX_SYSTEM {
            skipped.push(format!("{id}: system must have 1 to 16384 bytes"));
            continue;
        }
        if entry.temperature.is_some_and(|t| !(0.0..=2.0).contains(&t)) {
            skipped.push(format!("{id}: temperature must be between 0 and 2"));
            continue;
        }
        if own.iter().any(|c| c.id == id) {
            skipped.push(format!("{id}: given twice, the first one is used"));
            continue;
        }
        let base = builtins.iter().find(|b| b.id == id);
        let clean = |s: Option<String>| {
            s.map(|s| s.trim().chars().take(40).collect::<String>())
                .filter(|s| !s.is_empty())
        };
        let name_en = clean(entry.name)
            .or_else(|| base.map(|b| b.name_en.clone()))
            .unwrap_or_else(|| id.clone());
        let name_vi = clean(entry.name_vi)
            .or_else(|| base.map(|b| b.name_vi.clone()))
            .unwrap_or_else(|| name_en.clone());
        let about_en = entry
            .description
            .map(|d| d.trim().chars().take(80).collect::<String>())
            .filter(|d| !d.is_empty())
            .or_else(|| base.map(|b| b.about_en.clone()))
            .unwrap_or_default();
        let about_vi = entry
            .description_vi
            .map(|d| d.trim().chars().take(80).collect::<String>())
            .filter(|d| !d.is_empty())
            .or_else(|| base.map(|b| b.about_vi.clone()))
            .unwrap_or_else(|| about_en.clone());
        own.push(AiContext {
            about_en,
            about_vi,
            aliases: base.map(|b| b.aliases.clone()).unwrap_or_default(),
            id,
            name_en,
            name_vi,
            system,
            temperature: entry.temperature,
            no_thinking: entry.thinking == Some(false),
            builtin: false,
        });
    }
    Ok((own, skipped))
}

/// What F2 `edit-ai-contexts` writes the first time: everything commented,
/// so saving it unchanged changes nothing.
pub fn template(locale: Locale) -> String {
    let vi = locale == Locale::Vi;
    let mut text = String::new();
    if vi {
        text.push_str(
            "# Ngữ cảnh cho AI local của Guinea Note. Lưu file này là áp dụng ngay.\n\
             # Mỗi [[context]] là một ngữ cảnh: id (chữ, số, - và _), name, name_vi,\n\
             # description, description_vi (một dòng mô tả ngắn),\n\
             # system (chỉ dẫn hệ thống), temperature (0–2, tùy chọn) và\n\
             # thinking = false để yêu cầu model trả lời luôn, không suy nghĩ trước (nhanh hơn).\n\
             # Cùng id với ngữ cảnh có sẵn thì thay ngữ cảnh đó. Một prompt chọn ngữ cảnh\n\
             # bằng dòng `context: <id>` trong phần đầu (front matter).\n#\n# Ngữ cảnh có sẵn:\n",
        );
    } else {
        text.push_str(
            "# Contexts for Guinea Note's local AI. Saving this file applies it at once.\n\
             # Each [[context]] is one context: id (letters, digits, - and _), name, name_vi,\n\
             # description, description_vi (one short line),\n\
             # system (the system prompt), temperature (0-2, optional) and\n\
             # thinking = false to ask the model to answer without thinking first (faster).\n\
             # The same id as a built-in context replaces it. A prompt picks its context\n\
             # with a `context: <id>` line in its front matter.\n#\n# Built-in contexts:\n",
        );
    }
    for b in &BUILTINS {
        text.push_str(&format!(
            "#   {:<10} {}{}\n",
            b.id,
            if vi { b.vi } else { b.en },
            if b.no_thinking {
                if vi {
                    " (không suy nghĩ)"
                } else {
                    " (no thinking)"
                }
            } else {
                ""
            }
        ));
    }
    text.push_str(if vi {
        "\n# Ví dụ (bỏ dấu # để dùng):\n"
    } else {
        "\n# Example (remove the # to use it):\n"
    });
    text.push_str(
        "# [[context]]\n\
         # id = \"email\"\n\
         # name = \"Email reply\"\n\
         # name_vi = \"Trả lời email\"\n\
         # description = \"A short, polite reply\"\n\
         # system = \"\"\"\n\
         # Write a short, polite email reply to the message the user gives you.\n\
         # Reply in the language of that message. Output only the email.\n\
         # \"\"\"\n\
         # temperature = 0.5\n\
         # thinking = false\n",
    );
    text
}

/// Reads the file at launch; problems are reported, never fatal.
pub fn load(preferences: Option<&Path>) -> (Vec<AiContext>, Vec<String>) {
    let Some(path) = path(preferences) else {
        return (Vec::new(), Vec::new());
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return (Vec::new(), Vec::new());
    };
    match parse(&text) {
        Ok((own, skipped)) => (
            own,
            skipped
                .into_iter()
                .map(|s| format!("ai-contexts.toml: {s}"))
                .collect(),
        ),
        Err(error) => (Vec::new(), vec![format!("ai-contexts.toml: {error}")]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_ins_have_unique_ids_names_and_aliases() {
        let list = builtins();
        assert_eq!(list[0].id, DEFAULT);
        for (i, a) in list.iter().enumerate() {
            assert!(!a.system.is_empty());
            for b in &list[i + 1..] {
                for key in [&a.id, &a.name_en, &a.name_vi] {
                    assert!(!b.matches(key), "{key} names both {} and {}", a.id, b.id);
                }
            }
        }
        assert!(list.len() <= MAX_CONTEXTS);
    }

    #[test]
    fn contexts_are_found_by_id_name_or_alias_in_either_language() {
        let list = builtins();
        for key in [
            "translate",
            "Dịch",
            "dịch",
            "dich",
            "Translate",
            " translate ",
        ] {
            assert_eq!(find(&list, key).unwrap().id, "translate", "{key}");
        }
        assert_eq!(find(&list, "Viết prompt").unwrap().id, "prompt");
        assert!(find(&list, "nope").is_none());
        assert!(find(&list, "").is_none());
        assert_eq!(pick(&list, "nope").id, DEFAULT);
    }

    #[test]
    fn your_file_replaces_a_built_in_adds_new_ones_and_reports_bad_entries() {
        let (own, skipped) = parse(
            r#"
[[context]]
id = "translate"
system = "Dịch sang tiếng Nhật."
thinking = false

[[context]]
id = "Email"
name = "Email reply"
system = "Write a reply."
temperature = 0.5

[[context]]
id = "bad id!"
system = "x"

[[context]]
id = "hot"
system = "x"
temperature = 9
"#,
        )
        .unwrap();
        assert_eq!(skipped.len(), 2, "{skipped:?}");
        assert_eq!(own.len(), 2);
        let list = all(&own);
        let translate = find(&list, "dich").unwrap();
        assert_eq!(translate.system, "Dịch sang tiếng Nhật.");
        assert_eq!(translate.name_vi, "Dịch");
        assert!(translate.no_thinking);
        let email = find(&list, "email").unwrap();
        assert_eq!(email.name_vi, "Email reply");
        assert_eq!(email.temperature, Some(0.5));
        assert!(!email.no_thinking);
        assert_eq!(list.len(), builtins().len() + 1);
        assert!(parse("[[context]]\nid = 1").is_err());
        assert!(parse("other = 1").is_err());
    }

    #[test]
    fn the_template_changes_nothing_until_you_edit_it() {
        for locale in [Locale::En, Locale::Vi] {
            let text = template(locale);
            assert_eq!(parse(&text).unwrap(), (Vec::new(), Vec::new()));
            // Uncommenting the example gives one valid context.
            let example: String = text
                .lines()
                .skip_while(|l| !l.starts_with("# [[context]]"))
                .map(|l| format!("{}\n", l.strip_prefix("# ").unwrap_or(l)))
                .collect();
            let (own, skipped) = parse(&example).unwrap();
            assert!(skipped.is_empty());
            assert_eq!(own[0].id, "email");
            assert!(own[0].no_thinking);
        }
    }
}
