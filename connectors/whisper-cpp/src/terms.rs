pub const PROMPT_BUDGET: u64 = 223;

pub fn estimate_tokens(text: &str) -> u64 {
    let halves: u64 = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c.is_ascii() { 1 } else { 4 })
        .sum();
    halves.div_ceil(2)
}

#[derive(Debug, PartialEq)]
pub struct SelectedTerms {
    pub prompt: String,
    pub used: usize,
}

pub fn select(terms: &[String]) -> SelectedTerms {
    select_within(terms, PROMPT_BUDGET)
}

pub fn select_within(terms: &[String], budget: u64) -> SelectedTerms {
    let mut used = 0usize;
    let mut total = 0u64;
    let mut picked: Vec<&str> = Vec::new();
    for term in terms.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let cost = estimate_tokens(term) + u64::from(!picked.is_empty());
        if total + cost > budget {
            break;
        }
        total += cost;
        picked.push(term);
        used += 1;
    }
    SelectedTerms { prompt: picked.join(", "), used }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn hangul_counts_double() {
        assert_eq!(estimate_tokens("배포"), 4);
        assert_eq!(estimate_tokens("abcd"), 2);
        assert_eq!(estimate_tokens(" "), 0);
    }

    #[test]
    fn empty_list() {
        assert_eq!(select(&[]), SelectedTerms { prompt: String::new(), used: 0 });
    }

    #[test]
    fn short_list_is_used_whole() {
        let s = select(&v(&["배포", "kiroku", "  ", "whisper"]));
        assert_eq!(s.used, 3);
        assert_eq!(s.prompt, "배포, kiroku, whisper");
    }

    #[test]
    fn long_list_drops_tail_and_stays_within_budget() {
        let terms: Vec<String> = (0..1000).map(|i| format!("고유명사{i}")).collect();
        let s = select(&terms);
        assert!(s.used > 0 && s.used < 1000);
        assert_eq!(s.prompt.split(", ").count(), s.used);
        assert!(s.prompt.starts_with("고유명사0, 고유명사1, "));
        let total: u64 = s.prompt.split(", ").map(estimate_tokens).sum::<u64>() + s.used as u64 - 1;
        assert!(total <= PROMPT_BUDGET);
    }

    #[test]
    fn smaller_budget_keeps_a_shorter_prefix() {
        let terms: Vec<String> = (0..10).map(|i| format!("용어{i}")).collect();
        let full = select(&terms);
        let small = select_within(&terms, 10);
        assert_eq!(full.used, 10);
        assert!(small.used > 0 && small.used < 10);
        assert!(full.prompt.starts_with(&small.prompt));
        assert_eq!(select_within(&terms, 0).used, 0);
    }

    #[test]
    fn oversized_first_term_yields_none() {
        let big = "가".repeat(200);
        let s = select(&[big, "짧음".to_string()]);
        assert_eq!(s.used, 0);
        assert_eq!(s.prompt, "");
    }
}
