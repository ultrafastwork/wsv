//! Dotted numeric versions such as "8", "8.4" or "8.4.28".

use std::cmp::Ordering;

/// Whether `s` is a dotted numeric version ("8", "8.4", "8.4.28").
pub fn is_valid(s: &str) -> bool {
    !s.is_empty()
        && s.split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn parts(s: &str) -> impl Iterator<Item = u64> + '_ {
    s.split('.').map(|p| p.parse().unwrap_or(0))
}

/// Compare two dotted numeric versions; missing parts count as 0 ("8.4" == "8.4.0").
pub fn compare(a: &str, b: &str) -> Ordering {
    let (mut pa, mut pb) = (parts(a), parts(b));
    loop {
        match (pa.next(), pb.next()) {
            (None, None) => return Ordering::Equal,
            (x, y) => match x.unwrap_or(0).cmp(&y.unwrap_or(0)) {
                Ordering::Equal => {}
                other => return other,
            },
        }
    }
}

/// Whether `version` matches a user-given spec: "8.4" matches any 8.4.x,
/// "8.4.28" matches only itself.
pub fn matches_spec(version: &str, spec: &str) -> bool {
    let v: Vec<u64> = parts(version).collect();
    let s: Vec<u64> = parts(spec).collect();
    s.len() <= v.len() && s.iter().zip(&v).all(|(a, b)| a == b)
}

/// The newest item whose version matches `spec`.
pub fn newest_matching<'a, T>(
    items: impl IntoIterator<Item = &'a T>,
    spec: &str,
    version_of: impl Fn(&T) -> &str,
) -> Option<&'a T> {
    items
        .into_iter()
        .filter(|item| matches_spec(version_of(item), spec))
        .max_by(|a, b| compare(version_of(a), version_of(b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates() {
        assert!(is_valid("8"));
        assert!(is_valid("8.4.28"));
        assert!(!is_valid(""));
        assert!(!is_valid("8."));
        assert!(!is_valid(".8"));
        assert!(!is_valid("8.4-rc1"));
        assert!(!is_valid("v8"));
    }

    #[test]
    fn compares() {
        assert_eq!(compare("8.4.28", "8.4.3"), Ordering::Greater);
        assert_eq!(compare("8.4", "8.4.0"), Ordering::Equal);
        assert_eq!(compare("1.31.8", "1.31.10"), Ordering::Less);
        assert_eq!(compare("10", "9.99"), Ordering::Greater);
    }

    #[test]
    fn matches_specs() {
        assert!(matches_spec("8.4.28", "8.4"));
        assert!(matches_spec("8.4.28", "8"));
        assert!(matches_spec("8.4.28", "8.4.28"));
        assert!(!matches_spec("8.4.28", "8.4.2"));
        assert!(!matches_spec("8.4", "8.4.0"));
        assert!(!matches_spec("8.5.1", "8.4"));
    }

    #[test]
    fn finds_newest() {
        let v = ["8.4.3", "8.4.28", "8.5.1", "8.4.10"];
        assert_eq!(newest_matching(&v, "8.4", |s| s), Some(&"8.4.28"));
        assert_eq!(newest_matching(&v, "8", |s| s), Some(&"8.5.1"));
        assert_eq!(newest_matching(&v, "7", |s| s), None);
    }
}
