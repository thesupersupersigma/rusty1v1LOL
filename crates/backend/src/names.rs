//! Display names: cleaned like a name in the game (`clean_name`: no control characters, trimmed), cut to the
//! [`MAX_NAME`] characters (21, a deliberate deviation from the original's 12), then through the original's profanity filter (`ProfanityHandler.CheckForProfanity`,
//! `DEC/ProfanityHandler.cs`, used by `EnterNameScreen` and `ProfilePanelHandler`): look-alike symbols become
//! letters (`_profanitySymbols` in `MainMenu.unity`: 0→o, @→a, !→i, 9→g), the text is lowercased, and every
//! listed word in it becomes asterisks; if any asterisk results, **that** text is the name (the original keeps
//! a masked name rather than refusing it). Uniqueness is the database's (case-insensitive).
//!
//! The word list is the original's `TextAsset` (`base-list-of-bad-words_text-file_2018_07_30.txt` in the rip),
//! read at start from a path (`--profanity`, a read-only mount in the container): game data, not ours to commit.
use rusty1v1_protocol::clean_name;
#[cfg(doc)]
use rusty1v1_protocol::MAX_NAME;
use std::path::Path;

const SYMBOLS: [(&str, &str); 4] = [("0", "o"), ("@", "a"), ("!", "i"), ("9", "g")];

#[derive(Debug, Default)]
pub struct Filter {
    words: Vec<String>,
}

impl Filter {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self::new(&text))
    }

    /// One word per line (`_profanityText.text.Split('\n')`, each trimmed).
    pub fn new(list: &str) -> Self {
        Self {
            words: list
                .split('\n')
                .map(|w| w.trim().to_owned())
                .filter(|w| !w.is_empty())
                .collect(),
        }
    }

    /// The name as it will be kept, or why it cannot be.
    pub fn check(&self, name: &str) -> Result<String, String> {
        let name = clean_name(name).ok_or("an empty name")?;
        let mut text = name.clone();
        for (symbol, letter) in SYMBOLS {
            text = text.replace(symbol, letter);
        }
        let mut text = text.to_lowercase();
        for w in &self.words {
            text = text.replace(w.as_str(), &"*".repeat(w.chars().count()));
        }
        Ok(if text.contains('*') { text } else { name })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_masked_like_the_original() {
        let f = Filter::new("bad\r\nworse\n\n");
        assert_eq!(f.check("  Super\u{7} ").unwrap(), "Super");
        assert_eq!(
            f.check("B0b").unwrap(),
            "B0b",
            "symbols only matter for a match"
        );
        assert_eq!(f.check("Very B@D").unwrap(), "very ***");
        assert_eq!(f.check("w0rse9uy").unwrap(), "*****guy");
        assert!(f.check(" \t").is_err());
        assert_eq!(Filter::default().check("bad").unwrap(), "bad");
        // 21 characters (Super's decision; the original's 12 refused his names).
        assert_eq!(f.check("thesupersupersigma").unwrap(), "thesupersupersigma");
        assert_eq!(
            f.check("thesupersupersigma123xyz").unwrap(),
            "thesupersupersigma123"
        );
        assert_eq!(
            f.check("twenty chars long ab bad").unwrap(),
            "twenty chars long ab",
            "cut, then trimmed"
        );
    }
}
