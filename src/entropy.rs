//! Shannon entropy of file names, used to spot generated names such as
//! `a8f3k2q9z7x1w4m6.tmp`.

use std::collections::HashMap;
use std::path::Path;

/// Shannon entropy in bits per character over the character frequencies of
/// `s`. Returns 0 for an empty string.
pub fn shannon_entropy(s: &str) -> f64 {
    let mut counts: HashMap<char, usize> = HashMap::new();
    let mut total = 0usize;
    for c in s.chars() {
        *counts.entry(c).or_default() += 1;
        total += 1;
    }
    if total == 0 {
        return 0.0;
    }
    let total = total as f64;
    counts
        .values()
        .map(|&n| {
            let p = n as f64 / total;
            -p * p.log2()
        })
        .sum()
}

/// Entropy of a file name without its extension (`report.final.tmp` → `report.final`).
pub fn name_entropy(file_name: &str) -> f64 {
    let stem = Path::new(file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    shannon_entropy(&stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn known_values() {
        assert!(close(shannon_entropy(""), 0.0));
        assert!(close(shannon_entropy("aaaa"), 0.0));
        assert!(close(shannon_entropy("ab"), 1.0));
        assert!(close(shannon_entropy("abcd"), 2.0));
        assert!(close(shannon_entropy("abcdefgh"), 3.0));
        assert!(close(shannon_entropy("0123456789abcdef"), 4.0));
    }

    #[test]
    fn counts_unicode_characters_not_bytes() {
        assert!(close(shannon_entropy("ăîâșț"), 5f64.log2()));
    }

    #[test]
    fn extension_is_ignored() {
        assert!(close(name_entropy("abcd.tmp"), 2.0));
        assert!(close(name_entropy("abcd"), 2.0));
    }

    #[test]
    fn generated_names_exceed_threshold_human_names_do_not() {
        assert!(name_entropy("a8f3k2q9z7x1w4m6.tmp") > 3.5);
        assert!(name_entropy("3f2a9c1e-7b4d-4e8a-9f61-0c2b5d7e8a91.tmp") > 3.5);
        assert!(name_entropy("raport.docx") < 3.5);
        assert!(name_entropy("setup.log") < 3.5);
    }
}
