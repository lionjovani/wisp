//! Learns from what you pick. The result chosen last time for an exact query comes
//! first next time, and frequently used items get a small, lasting boost.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Default, Serialize, Deserialize)]
pub struct Knowledge {
    links: HashMap<String, String>,
    uses: HashMap<String, Use>,
}

#[derive(Default, Clone, Copy, Serialize, Deserialize)]
struct Use {
    count: u32,
    last: i64,
}

impl Knowledge {
    pub fn record(&mut self, query: &str, id: &str, now: i64) {
        let q = query.trim().to_lowercase();
        if !q.is_empty() {
            self.links.insert(q, id.to_string());
        }
        let u = self.uses.entry(id.to_string()).or_default();
        u.count = u.count.saturating_add(1);
        u.last = now;
    }

    pub fn boost(&self, query: &str, id: &str, now: i64) -> f32 {
        let q = query.trim().to_lowercase();
        let mut b = 0.0;
        if self.links.get(&q).is_some_and(|l| l == id) {
            b += 500.0;
        }
        if let Some(u) = self.uses.get(id) {
            b += (u.count as f32).ln_1p() * 12.0;
            if now - u.last < 86_400_000 {
                b += 8.0;
            }
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns() {
        let mut k = Knowledge::default();
        assert_eq!(k.boost("s", "app:slack", 0), 0.0);
        k.record("S ", "app:slack", 0);
        assert!(k.boost("s", "app:slack", 1) > 500.0);
        assert!(k.boost("sl", "app:slack", 1) < 100.0);
        assert_eq!(k.boost("s", "app:safari", 1), 0.0);
    }
}
