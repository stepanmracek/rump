//! Accent-insensitive text handling for sorting, grouping and searching artist names.

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// Lowercases `s` and strips accents: "Årabrot" → "arabrot", "Čechomor" → "cechomor",
/// "Ólafur" → "olafur". Latin letters that have no decomposed form (ø, æ, ł, ß, …) are
/// mapped by hand. Other scripts are left as they are (only lowercased).
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
    {
        match c {
            'ø' => out.push('o'),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ł' => out.push('l'),
            'đ' | 'ð' => out.push('d'),
            'þ' => out.push_str("th"),
            'ß' => out.push_str("ss"),
            'ı' => out.push('i'),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::fold;

    #[test]
    fn strips_accents_and_lowercases() {
        assert_eq!(fold("Årabrot"), "arabrot");
        assert_eq!(fold("Čechomor"), "cechomor");
        assert_eq!(fold("Ólafur Arnalds"), "olafur arnalds");
        assert_eq!(fold("Mötley Crüe"), "motley crue");
        assert_eq!(fold("Beyoncé"), "beyonce");
    }

    #[test]
    fn maps_letters_without_decomposition() {
        assert_eq!(fold("Øystein Sevåg"), "oystein sevag");
        assert_eq!(fold("Æther"), "aether");
        assert_eq!(fold("Łona"), "lona");
        assert_eq!(fold("Straße"), "strasse");
    }

    #[test]
    fn leaves_other_scripts_alone() {
        assert_eq!(fold("Кино"), "кино");
        assert_eq!(fold("坂本龍一"), "坂本龍一");
    }
}
