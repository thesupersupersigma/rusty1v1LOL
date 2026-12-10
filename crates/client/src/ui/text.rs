//! The English texts of the converted screens (`ignored/assets/ui/texts_en.ron`, written by
//! `tools/scripts/ui_assets.py`): string-table entries by table GUID and key id, and each TMP node's
//! authored text by `<scene>#<GameObject>`.
use rusty1v1_data::ui::UiText;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Default, Deserialize)]
pub struct Texts {
    pub tables: HashMap<String, HashMap<u64, String>>,
    pub table_names: HashMap<String, String>,
    pub nodes: HashMap<String, String>,
    /// Mode card names by mode (`ModesMenuSettings`).
    #[serde(default)]
    pub modes: HashMap<String, String>,
    /// `Ability.DisplayName` and `DescriptionFormat` by ability id (Task 16).
    #[serde(default)]
    pub abilities: HashMap<String, (String, String)>,
    /// `ChampionData.UpgradeTexts` by champion id: (`AbilityType` 0 active / 1 passive, long, short) per level.
    #[serde(default)]
    pub champions: HashMap<String, Vec<(u8, String, String)>>,
}

impl Texts {
    /// What a text node shows before any code sets it: its string-table entry, else its authored text.
    /// Rich-text tags are dropped (not drawn here); `style` 16 is TMP's upper case.
    pub fn of(&self, text: &UiText, scene: &str, id: i64) -> String {
        let raw = text
            .key
            .as_ref()
            .and_then(|k| self.tables.get(&k.table)?.get(&k.key))
            .or_else(|| self.nodes.get(&format!("{scene}#{id}")))
            .map_or("", String::as_str);
        let plain = plain(raw);
        if text.style & 16 != 0 {
            plain.to_uppercase()
        } else {
            plain
        }
    }

    /// A string-table entry by table name and key id (for texts the code sets, like "Victory!").
    pub fn entry(&self, table: &str, key: u64) -> Option<&str> {
        let guid = self
            .table_names
            .iter()
            .find(|(_, n)| n.as_str() == table)?
            .0;
        self.tables.get(guid)?.get(&key).map(String::as_str)
    }
}

/// TMP rich text without its tags (`<color=#fff>`, `<size=20>`, `<br>` as a line break), zero-width
/// spaces and the `\n` escapes TMP leaves in authored text.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i..].find('>') {
            Some(j) => {
                if rest[i + 1..i + j].eq_ignore_ascii_case("br") {
                    out.push('\n');
                }
                rest = &rest[i + j + 1..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.replace('\u{200b}', "").replace("\\n", "\n")
}

/// `{0}`-style arguments as `LocalizedString.SetFormatText` fills them.
pub fn format(template: &str, args: &[&str]) -> String {
    let mut s = template.to_owned();
    for (i, a) in args.iter().enumerate() {
        s = s.replace(&format!("{{{i}}}"), a);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_data::ui::TextKey;

    #[test]
    fn tags_go_and_texts_come_from_their_table_or_node() {
        assert_eq!(plain("<color=yellow>#1</color> Place!"), "#1 Place!");
        assert_eq!(plain("0/10 <size=20\\n>wins</size>"), "0/10 wins");
        assert_eq!(plain("a<br>b\u{200b}"), "a\nb");
        assert_eq!(plain("1 < 2"), "1 < 2");
        let mut t = Texts::default();
        t.tables
            .insert("g".into(), HashMap::from([(7, "Victory!".into())]));
        t.table_names.insert("g".into(), "Results screens".into());
        t.nodes.insert("NormalMap#5".into(), "Defeat".into());
        let mut text = UiText {
            key: Some(TextKey {
                table: "g".into(),
                key: 7,
            }),
            font: String::new(),
            size: 10.0,
            auto_size: None,
            color: [1.0; 4],
            align: [1, 256],
            style: 16,
            wrap: false,
            shadow: None,
        };
        assert_eq!(t.of(&text, "NormalMap", 5), "VICTORY!");
        text.key = None;
        text.style = 0;
        assert_eq!(t.of(&text, "NormalMap", 5), "Defeat");
        assert_eq!(t.entry("Results screens", 7), Some("Victory!"));
        assert_eq!(
            format("Eliminated by {0}", &["Super"]),
            "Eliminated by Super"
        );
    }
}
