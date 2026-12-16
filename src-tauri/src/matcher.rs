//! Alfred-style ranking. Earlier tiers always beat later ones:
//! exact > prefix > word prefix > all query words > initials > substring > fuzzy.
//! Within a tier, shorter names win, so "Mail" outranks "Mailplane" for "ma".

pub fn score(query: &str, target: &str) -> Option<f32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Some(0.0);
    }
    let t = target.to_lowercase();
    let tie = t.chars().count() as f32 * 0.5;

    if t == q {
        return Some(1000.0);
    }
    if t.starts_with(&q) {
        return Some(900.0 - tie);
    }
    let words = words(target);
    if words.iter().any(|w| w.starts_with(&q)) {
        return Some(800.0 - tie);
    }
    let terms: Vec<&str> = q.split_whitespace().collect();
    if terms.len() > 1 && terms.iter().all(|term| words.iter().any(|w| w.starts_with(term))) {
        return Some(760.0 - tie);
    }
    let compact: String = q.split_whitespace().collect();
    let initials: String = words.iter().filter_map(|w| w.chars().next()).collect();
    if compact.chars().count() > 1 && initials.starts_with(&compact) {
        return Some(700.0 - tie);
    }
    if let Some(pos) = t.find(&q) {
        return Some(600.0 - pos as f32 - tie);
    }
    fuzzy(&compact, &t).map(|s| s - tie)
}

/// Lowercased words, split on separators, camelCase ("iTerm" -> i, term) and digits.
pub fn words(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if let Some(&p) = i.checked_sub(1).and_then(|j| chars.get(j)) {
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            let boundary = (p.is_lowercase() && c.is_uppercase())
                || (p.is_uppercase() && c.is_uppercase() && next_lower)
                || (p.is_alphabetic() != c.is_alphabetic() && p.is_alphanumeric());
            if boundary && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
        cur.extend(c.to_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Subsequence match that rewards consecutive runs and word starts. Always < 500.
fn fuzzy(q: &str, t: &str) -> Option<f32> {
    let tc: Vec<char> = t.chars().collect();
    let mut score = 100.0;
    let mut ti = 0;
    let mut last: Option<usize> = None;
    for qc in q.chars() {
        let found = (ti..tc.len()).find(|&i| tc[i] == qc)?;
        let word_start = found == 0 || !tc[found - 1].is_alphanumeric();
        if word_start {
            score += 15.0;
        }
        match last {
            Some(l) if found == l + 1 => score += 10.0,
            Some(l) => score -= (found - l - 1).min(10) as f32,
            None => score -= found.min(10) as f32,
        }
        last = Some(found);
        ti = found + 1;
    }
    Some(score.clamp(1.0, 499.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rank<'a>(q: &str, names: &[&'a str]) -> Vec<&'a str> {
        let mut v: Vec<(f32, &str)> = names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.into_iter().map(|(_, n)| n).collect()
    }

    #[test]
    fn tiers() {
        let apps = ["Visual Studio Code", "Safari", "System Settings", "Slack", "Mail", "Mailplane", "iTerm"];
        assert_eq!(rank("vsc", &apps)[0], "Visual Studio Code");
        assert_eq!(rank("code", &apps)[0], "Visual Studio Code");
        assert_eq!(rank("ma", &apps)[..2], ["Mail", "Mailplane"]);
        assert_eq!(rank("sys set", &apps)[0], "System Settings");
        assert_eq!(rank("term", &apps)[0], "iTerm");
        assert_eq!(rank("sfr", &apps)[0], "Safari");
        assert!(score("zzz", "Safari").is_none());
        assert_eq!(score("", "Safari"), Some(0.0));
    }

    #[test]
    fn word_split() {
        assert_eq!(words("iTerm2"), ["i", "term", "2"]);
        assert_eq!(words("VSCodium"), ["vs", "codium"]);
        assert_eq!(words("Adobe Photoshop 2025"), ["adobe", "photoshop", "2025"]);
    }
}
