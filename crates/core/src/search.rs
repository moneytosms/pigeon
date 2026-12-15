//! Search terms shared by the owner store and shared rooms. Searching is
//! local only: terms never leave this device.

/// Longest query, in characters.
pub const MAX_QUERY: usize = 200;
/// Most words in one query. Every word must match.
pub const MAX_TERMS: usize = 8;

/// Split a query into lowercase words. `None` for an empty, oversized or
/// control-character query.
pub fn terms(query: &str) -> Option<Vec<String>> {
    if query.chars().count() > MAX_QUERY || query.chars().any(char::is_control) {
        return None;
    }
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() || words.len() > MAX_TERMS {
        return None;
    }
    Some(words)
}

/// A SQL `LIKE` pattern that matches `term` anywhere, with `\` as the escape.
pub fn like(term: &str) -> String {
    let mut out = String::with_capacity(term.len() + 2);
    out.push('%');
    for c in term.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// True when every term appears in one of `fields`, ignoring case. SQL `LIKE`
/// only folds ASCII letters, so callers check rows again with this.
pub fn matches(terms: &[String], fields: &[&str]) -> bool {
    let fields: Vec<String> = fields.iter().map(|f| f.to_lowercase()).collect();
    terms
        .iter()
        .all(|t| fields.iter().any(|f| f.contains(t.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terms_are_bounded_and_lowercased() {
        assert_eq!(
            terms("  Lunch  FRIDAY "),
            Some(vec!["lunch".into(), "friday".into()])
        );
        assert_eq!(terms(""), None);
        assert_eq!(terms("   "), None);
        assert_eq!(terms(&"a".repeat(MAX_QUERY + 1)), None);
        assert_eq!(terms("a b c d e f g h i"), None);
        assert_eq!(terms("bad\u{7}bell"), None);
        assert_eq!(terms("ÉCOLE"), Some(vec!["école".into()]));
    }
    #[test]
    fn like_escapes_wildcards() {
        assert_eq!(like("50%_off\\"), "%50\\%\\_off\\\\%");
    }
    #[test]
    fn every_term_must_match_some_field() {
        let t = terms("école mira").unwrap();
        assert!(matches(&t, &["See you at the ÉCOLE", "Mira"]));
        assert!(!matches(&t, &["See you at the école", "Ravi"]));
    }
}
