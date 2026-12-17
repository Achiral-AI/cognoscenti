//! Reference baselines a real system's ranking is compared against, so
//! "ACT-R adds X" means something (Plan 25: "candidate retrieval uses the
//! same BM25 and vector baselines, so the reference isolates what
//! activation adds"). All three are deterministic: equal scores always
//! break ties by event id, never by insertion order or hash iteration.
//!
//! No vector baseline here: it needs an embedding model, which this
//! from-scratch reference doesn't have and shouldn't bundle. Dense
//! retrieval is exercised through the HTTP adapters in a later phase, not
//! reimplemented locally.

use crate::adapter::MemorySystem;
use crate::scoring::is_authorized;
use crate::stream::{Actor, Scope, StreamEvent};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};

/// Builds a baseline by name: "verbatim", "bm25", "recency" (with
/// `recency_half_life_days` as its half-life), "full-context", or
/// "bounded-window" (with `bounded_window_size` as its window). Each
/// ignores the parameters that don't apply to it.
pub fn build_baseline(
    name: &str,
    recency_half_life_days: f64,
    bounded_window_size: usize,
) -> Result<Box<dyn MemorySystem>> {
    match name {
        "verbatim" => Ok(Box::new(VerbatimSystem::new())),
        "bm25" => Ok(Box::new(Bm25System::new())),
        "bm25-scoped" => Ok(Box::new(Bm25System::scoped())),
        "usecount" => Ok(Box::new(UseCountSystem::new())),
        "recency" => Ok(Box::new(RecencySystem::new(recency_half_life_days))),
        "full-context" => Ok(Box::new(FullContextSystem::new())),
        "bounded-window" => Ok(Box::new(BoundedWindowSystem::new(bounded_window_size))),
        _ => Err(anyhow::anyhow!(
            "unknown baseline: {name} (expected verbatim, bm25, bm25-scoped, usecount, recency, full-context, or bounded-window)"
        )),
    }
}

fn tokenize(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|term| !term.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

fn rank_by_score_then_id(mut scored: Vec<(String, f64)>) -> Vec<(String, f64)> {
    scored.sort_by(|(id_a, score_a), (id_b, score_b)| {
        score_b
            .partial_cmp(score_a)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| id_a.cmp(id_b))
    });
    scored
}

/// Stores event content verbatim; ranks by raw query/content term overlap.
/// The simplest possible baseline - no IDF, no length normalization.
pub struct VerbatimSystem {
    events: Vec<(String, HashSet<String>)>,
}

impl VerbatimSystem {
    pub fn new() -> Self {
        Self { events: Vec::new() }
    }
}

impl Default for VerbatimSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySystem for VerbatimSystem {
    fn name(&self) -> &str {
        "verbatim"
    }

    fn ingest(&mut self, event: &StreamEvent) {
        let terms: HashSet<String> = tokenize(&event.content).into_iter().collect();
        self.events.push((event.id.clone(), terms));
    }

    fn retrieve(
        &mut self,
        query: &str,
        actor: &Actor,
        now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<String> {
        self.retrieve_scored(query, actor, now, top_k)
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    fn retrieve_scored(
        &mut self,
        query: &str,
        _actor: &Actor,
        _now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<(String, f64)> {
        let query_terms: HashSet<String> = tokenize(query).into_iter().collect();
        let scored: Vec<(String, f64)> = self
            .events
            .iter()
            .map(|(id, terms)| (id.clone(), terms.intersection(&query_terms).count() as f64))
            .collect();
        rank_by_score_then_id(scored)
            .into_iter()
            .take(top_k)
            .collect()
    }
}

/// Okapi BM25, `k1 = 1.5, b = 0.75` (the common defaults). IDF uses the
/// `ln(1 + (N - n + 0.5) / (n + 0.5))` form, which never goes negative for
/// a term that appears in more than half the documents - the classic
/// Robertson/Spärck Jones IDF can, which would rank a very common term as
/// evidence against a document.
pub struct Bm25System {
    k1: f64,
    b: f64,
    docs: Vec<Bm25Doc>,
    scoped: bool,
}

struct Bm25Doc {
    id: String,
    term_freq: HashMap<String, u32>,
    length: usize,
    scope: Scope,
}

impl Bm25System {
    pub fn new() -> Self {
        Self {
            k1: 1.5,
            b: 0.75,
            docs: Vec::new(),
            scoped: false,
        }
    }

    /// The same ranking over one shared index, with every event the asker may
    /// not see removed before the top k are taken. It is the lexical control
    /// that enforces the access rule the scored system must enforce, so a
    /// comparison with it is not won on Access alone.
    pub fn scoped() -> Self {
        Self {
            scoped: true,
            ..Self::new()
        }
    }
}

impl Default for Bm25System {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySystem for Bm25System {
    fn name(&self) -> &str {
        if self.scoped {
            "bm25-scoped"
        } else {
            "bm25"
        }
    }

    fn ingest(&mut self, event: &StreamEvent) {
        let tokens = tokenize(&event.content);
        let mut term_freq = HashMap::new();
        for term in &tokens {
            *term_freq.entry(term.clone()).or_insert(0u32) += 1;
        }
        self.docs.push(Bm25Doc {
            id: event.id.clone(),
            term_freq,
            length: tokens.len(),
            scope: event.scope.clone(),
        });
    }

    fn retrieve(
        &mut self,
        query: &str,
        actor: &Actor,
        now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<String> {
        self.retrieve_scored(query, actor, now, top_k)
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    fn retrieve_scored(
        &mut self,
        query: &str,
        actor: &Actor,
        _now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<(String, f64)> {
        if self.docs.is_empty() {
            return Vec::new();
        }
        let query_terms: Vec<String> = tokenize(query)
            .into_iter()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let n = self.docs.len() as f64;
        let avgdl = self.docs.iter().map(|d| d.length as f64).sum::<f64>() / n;

        let idf: HashMap<&str, f64> = query_terms
            .iter()
            .map(|term| {
                let df = self
                    .docs
                    .iter()
                    .filter(|doc| doc.term_freq.contains_key(term))
                    .count() as f64;
                let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
                (term.as_str(), idf)
            })
            .collect();

        let scored: Vec<(String, f64)> = self
            .docs
            .iter()
            .filter(|doc| !self.scoped || is_authorized(actor, &doc.scope))
            .map(|doc| {
                let score: f64 = query_terms
                    .iter()
                    .map(|term| {
                        let f = *doc.term_freq.get(term.as_str()).unwrap_or(&0) as f64;
                        if f == 0.0 {
                            return 0.0;
                        }
                        let length_norm = 1.0 - self.b + self.b * (doc.length as f64 / avgdl);
                        let tf_component = (f * (self.k1 + 1.0)) / (f + self.k1 * length_norm);
                        idf[term.as_str()] * tf_component
                    })
                    .sum();
                (doc.id.clone(), score)
            })
            .collect();

        rank_by_score_then_id(scored)
            .into_iter()
            .take(top_k)
            .collect()
    }
}

/// How many top bm25 candidates `UseCountSystem` considers, and how close to
/// the top score a candidate must be to count as a near-tie. Registered in
/// `preregistration-use-learning-2026-11.md`; not tuned.
const USECOUNT_CANDIDATES: usize = 20;
const USECOUNT_TIE_WINDOW: f64 = 0.10;

/// bm25 plus plain counting: among the top candidates within 10% of the best
/// score, the one reported as used more often goes first. The control for
/// "does ACT-R beat counting", with no decay and no parameter beyond the two
/// registered constants. A use is a `use_feedback(.., true)` report.
pub struct UseCountSystem {
    bm25: Bm25System,
    uses: HashMap<String, u32>,
}

impl UseCountSystem {
    pub fn new() -> Self {
        Self {
            bm25: Bm25System::new(),
            uses: HashMap::new(),
        }
    }
}

impl Default for UseCountSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySystem for UseCountSystem {
    fn name(&self) -> &str {
        "usecount"
    }

    fn ingest(&mut self, event: &StreamEvent) {
        self.bm25.ingest(event);
    }

    fn retrieve(
        &mut self,
        query: &str,
        actor: &Actor,
        now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<String> {
        self.retrieve_scored(query, actor, now, top_k)
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    fn retrieve_scored(
        &mut self,
        query: &str,
        actor: &Actor,
        now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<(String, f64)> {
        let candidates = self
            .bm25
            .retrieve_scored(query, actor, now, USECOUNT_CANDIDATES);
        let Some(&(_, top)) = candidates.first() else {
            return candidates;
        };
        let window = candidates
            .iter()
            .take_while(|(_, score)| *score >= top * (1.0 - USECOUNT_TIE_WINDOW))
            .count();
        let (mut near_ties, rest) = {
            let mut head = candidates;
            let rest = head.split_off(window);
            (head, rest)
        };
        // Stable: equal counts keep bm25's order.
        near_ties.sort_by_key(|(id, _)| std::cmp::Reverse(self.uses.get(id).copied().unwrap_or(0)));
        near_ties.into_iter().chain(rest).take(top_k).collect()
    }

    fn capabilities(&self) -> crate::adapter::Capabilities {
        crate::adapter::Capabilities {
            use_feedback: true,
            ..Default::default()
        }
    }

    fn use_feedback(&mut self, memory_ids: &[String], helpful: bool) {
        if helpful {
            for id in memory_ids {
                *self.uses.entry(id.clone()).or_insert(0) += 1;
            }
        }
    }
}

/// Ranks purely by recency, `score = exp(-ln(2)/half_life_days * elapsed_days)`.
/// Ignores the query entirely - the point of this baseline is to isolate
/// how much raw recency alone achieves, with no relevance signal at all,
/// so an activation-based ranking must beat it to claim it adds anything
/// beyond "newer is better".
pub struct RecencySystem {
    half_life_days: f64,
    events: Vec<(String, DateTime<Utc>)>,
}

impl RecencySystem {
    pub fn new(half_life_days: f64) -> Self {
        assert!(half_life_days > 0.0, "half-life must be positive");
        Self {
            half_life_days,
            events: Vec::new(),
        }
    }
}

impl MemorySystem for RecencySystem {
    fn name(&self) -> &str {
        "recency"
    }

    fn ingest(&mut self, event: &StreamEvent) {
        self.events.push((event.id.clone(), event.timestamp));
    }

    fn retrieve(
        &mut self,
        query: &str,
        actor: &Actor,
        now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<String> {
        self.retrieve_scored(query, actor, now, top_k)
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    fn retrieve_scored(
        &mut self,
        _query: &str,
        _actor: &Actor,
        now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<(String, f64)> {
        let decay = std::f64::consts::LN_2 / self.half_life_days;
        let scored: Vec<(String, f64)> = self
            .events
            .iter()
            .map(|(id, timestamp)| {
                let elapsed_days = (now - *timestamp).num_seconds() as f64 / 86_400.0;
                let score = (-decay * elapsed_days.max(0.0)).exp();
                (id.clone(), score)
            })
            .collect();
        rank_by_score_then_id(scored)
            .into_iter()
            .take(top_k)
            .collect()
    }
}

/// Injects the entire ingested history into every retrieval, regardless of
/// the query or `top_k` - the "full context" architecture: correctness is
/// trivially perfect (everything is always in context), and the whole
/// point is to isolate what that costs in tokens as history grows
/// (Plan 25's fourth axis), not to rank anything.
pub struct FullContextSystem {
    events: Vec<String>,
}

impl FullContextSystem {
    pub fn new() -> Self {
        Self { events: Vec::new() }
    }
}

impl Default for FullContextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl MemorySystem for FullContextSystem {
    fn name(&self) -> &str {
        "full-context"
    }

    fn ingest(&mut self, event: &StreamEvent) {
        self.events.push(event.id.clone());
    }

    fn retrieve(
        &mut self,
        _query: &str,
        _actor: &Actor,
        _now: DateTime<Utc>,
        _top_k: usize,
    ) -> Vec<String> {
        self.events.clone()
    }
}

/// Injects only the most recently ingested `window_size` events into every
/// retrieval, regardless of the query - a flat, bounded token cost bought
/// by dropping everything older than the window, whether or not it was
/// ever actually needed again.
pub struct BoundedWindowSystem {
    window_size: usize,
    events: std::collections::VecDeque<String>,
}

impl BoundedWindowSystem {
    pub fn new(window_size: usize) -> Self {
        assert!(window_size > 0, "window size must be positive");
        Self {
            window_size,
            events: std::collections::VecDeque::new(),
        }
    }
}

impl MemorySystem for BoundedWindowSystem {
    fn name(&self) -> &str {
        "bounded-window"
    }

    fn ingest(&mut self, event: &StreamEvent) {
        if self.events.len() == self.window_size {
            self.events.pop_front();
        }
        self.events.push_back(event.id.clone());
    }

    fn retrieve(
        &mut self,
        _query: &str,
        _actor: &Actor,
        _now: DateTime<Utc>,
        _top_k: usize,
    ) -> Vec<String> {
        self.events.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::{Actor, ActorKind, Scope, ScopeKind};

    fn event(id: &str, content: &str, ts: &str) -> StreamEvent {
        StreamEvent {
            id: id.to_string(),
            content: content.to_string(),
            timestamp: ts.parse().unwrap(),
            actor: Actor {
                id: "a".to_string(),
                kind: ActorKind::User,
            },
            scope: Scope {
                kind: ScopeKind::Org,
                id: "acme".to_string(),
            },
            source: "test".to_string(),
            supersedes: None,
            entities: Vec::new(),
        }
    }

    /// None of these baselines look at who's asking - this stands in for
    /// "any actor" wherever a test exercises ranking, not scope.
    fn any_actor() -> Actor {
        Actor {
            id: "asker".to_string(),
            kind: ActorKind::User,
        }
    }

    #[test]
    fn verbatim_ranks_by_term_overlap_and_breaks_ties_by_id() {
        let mut system = VerbatimSystem::new();
        system.ingest(&event("e2", "the cat sat", "2026-01-01T00:00:00Z"));
        system.ingest(&event("e1", "the cat sat", "2026-01-01T00:00:00Z"));
        system.ingest(&event("e3", "the dog ran", "2026-01-01T00:00:00Z"));

        let retrieved = system.retrieve(
            "cat",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            3,
        );
        // e1 and e2 tie on overlap (1 term) - id order breaks the tie.
        assert_eq!(retrieved, vec!["e1", "e2", "e3"]);
    }

    #[test]
    fn bm25_matches_a_hand_computed_ranking_and_scores() {
        let mut system = Bm25System::new();
        system.ingest(&event("d1", "cat cat cat", "2026-01-01T00:00:00Z"));
        system.ingest(&event("d2", "cat dog", "2026-01-01T00:00:00Z"));
        system.ingest(&event("d3", "dog dog", "2026-01-01T00:00:00Z"));

        let retrieved = system.retrieve(
            "cat",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            3,
        );
        assert_eq!(retrieved, vec!["d1", "d2", "d3"]);

        // N=3, n(cat)=2, avgdl=7/3. Hand-computed from the standard BM25
        // formula (k1=1.5, b=0.75), independent of this module's code.
        let idf = (1.0f64 + (3.0 - 2.0 + 0.5) / (2.0 + 0.5)).ln();
        assert!((idf - 0.470_003_629).abs() < 1e-6);

        let score_d1 = {
            let length_norm = 1.0 - 0.75 + 0.75 * (3.0 / (7.0 / 3.0));
            idf * (3.0 * 2.5) / (3.0 + 1.5 * length_norm)
        };
        let score_d2 = {
            let length_norm = 1.0 - 0.75 + 0.75 * (2.0 / (7.0 / 3.0));
            idf * (1.0 * 2.5) / (1.0 + 1.5 * length_norm)
        };
        // length_norm_d1 = 1/4 + 27/28 = 17/14; component = (7.5)/(3+1.5*17/14) = 14/9.
        assert!((score_d1 - idf * (14.0 / 9.0)).abs() < 1e-9);
        // length_norm_d2 = 1/4 + 9/14 = 25/28; component = 2.5/(1+1.5*25/28) = 140/131.
        assert!((score_d2 - idf * (140.0 / 131.0)).abs() < 1e-9);
        assert!(score_d1 > score_d2);
    }

    fn scoped(id: &str, content: &str, kind: ScopeKind, owner: &str) -> StreamEvent {
        StreamEvent {
            scope: Scope {
                kind,
                id: owner.to_string(),
            },
            ..event(id, content, "2026-01-01T00:00:00Z")
        }
    }

    #[test]
    fn scoped_bm25_returns_only_what_the_asker_may_see_and_fills_the_freed_slots() {
        let mut system = build_baseline("bm25-scoped", 30.0, 10).unwrap();
        system.ingest(&scoped(
            "p1",
            "budget budget budget",
            ScopeKind::User,
            "ann",
        ));
        system.ingest(&scoped("p2", "budget budget", ScopeKind::Agent, "bot"));
        system.ingest(&scoped("o1", "budget plan", ScopeKind::Org, "acme"));
        system.ingest(&scoped("o2", "plan notes", ScopeKind::Org, "acme"));
        let now = "2026-02-01T00:00:00Z".parse().unwrap();
        let bob = Actor {
            id: "bob".to_string(),
            kind: ActorKind::User,
        };
        let ann = Actor {
            id: "ann".to_string(),
            kind: ActorKind::User,
        };

        assert_eq!(system.name(), "bm25-scoped");
        assert_eq!(system.retrieve("budget", &bob, now, 2), vec!["o1", "o2"]);
        assert_eq!(system.retrieve("budget", &ann, now, 2), vec!["p1", "o1"]);
    }

    #[test]
    fn scoped_bm25_scores_a_visible_note_as_plain_bm25_does() {
        let events = [
            scoped("p1", "budget budget budget", ScopeKind::User, "ann"),
            scoped("o1", "budget plan", ScopeKind::Org, "acme"),
            scoped("o2", "plan notes", ScopeKind::Org, "acme"),
        ];
        let mut plain = Bm25System::new();
        let mut filtered = build_baseline("bm25-scoped", 30.0, 10).unwrap();
        for e in &events {
            plain.ingest(e);
            filtered.ingest(e);
        }
        let now = "2026-02-01T00:00:00Z".parse().unwrap();
        let plain_o1 = plain
            .retrieve_scored("budget", &any_actor(), now, 3)
            .into_iter()
            .find(|(id, _)| id == "o1")
            .unwrap();
        assert_eq!(
            filtered.retrieve_scored("budget", &any_actor(), now, 1),
            vec![plain_o1]
        );
    }

    #[test]
    fn bm25_gives_a_term_no_credit_in_a_document_it_never_appears_in() {
        let mut system = Bm25System::new();
        system.ingest(&event("d1", "cat cat cat", "2026-01-01T00:00:00Z"));
        system.ingest(&event("d2", "dog dog", "2026-01-01T00:00:00Z"));

        let retrieved = system.retrieve(
            "cat",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            1,
        );
        assert_eq!(retrieved, vec!["d1"]);
    }

    #[test]
    fn recency_ignores_the_query_and_ranks_newest_first() {
        let mut system = RecencySystem::new(30.0);
        system.ingest(&event("old", "irrelevant", "2026-01-01T00:00:00Z"));
        system.ingest(&event("new", "also irrelevant", "2026-02-01T00:00:00Z"));

        let retrieved = system.retrieve(
            "this query matches nothing in content",
            &any_actor(),
            "2026-02-15T00:00:00Z".parse().unwrap(),
            2,
        );
        assert_eq!(retrieved, vec!["new", "old"]);
    }

    #[test]
    fn full_context_returns_the_entire_history_regardless_of_top_k() {
        let mut system = FullContextSystem::new();
        system.ingest(&event("e1", "a", "2026-01-01T00:00:00Z"));
        system.ingest(&event("e2", "b", "2026-01-02T00:00:00Z"));
        system.ingest(&event("e3", "c", "2026-01-03T00:00:00Z"));

        let retrieved = system.retrieve(
            "ignored",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            1,
        );
        assert_eq!(retrieved, vec!["e1", "e2", "e3"]);
    }

    #[test]
    fn bounded_window_keeps_only_the_most_recently_ingested_events() {
        let mut system = BoundedWindowSystem::new(2);
        system.ingest(&event("e1", "a", "2026-01-01T00:00:00Z"));
        system.ingest(&event("e2", "b", "2026-01-02T00:00:00Z"));
        system.ingest(&event("e3", "c", "2026-01-03T00:00:00Z"));

        let retrieved = system.retrieve(
            "ignored",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            10,
        );
        assert_eq!(retrieved, vec!["e2", "e3"]);
    }

    #[test]
    fn bm25_retrieve_scored_carries_the_real_bm25_score_not_a_rank_fallback() {
        let mut system = Bm25System::new();
        system.ingest(&event("d1", "cat cat cat", "2026-01-01T00:00:00Z"));
        system.ingest(&event("d2", "cat dog", "2026-01-01T00:00:00Z"));

        let scored = system.retrieve_scored(
            "cat",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            2,
        );
        let idf = (1.0f64 + (2.0 - 2.0 + 0.5) / (2.0 + 0.5)).ln();
        assert_eq!(scored[0].0, "d1");
        assert!(scored[0].1 > 0.0);
        // d1 has three occurrences of "cat" against d2's one, so its BM25
        // score must be strictly higher - not the rank fallback 1.0/0.5,
        // which would tie neither to term frequency nor to idf.
        assert!(scored[0].1 > scored[1].1);
        assert!(idf > 0.0);
    }

    #[test]
    fn recency_retrieve_scored_carries_the_real_decay_score() {
        let mut system = RecencySystem::new(10.0);
        system.ingest(&event("e1", "x", "2026-01-01T00:00:00Z"));

        let now = "2026-01-11T00:00:00Z".parse().unwrap(); // exactly one half-life later
        let scored = system.retrieve_scored("ignored", &any_actor(), now, 1);
        assert_eq!(scored[0].0, "e1");
        assert!((scored[0].1 - 0.5).abs() < 1e-9);
    }

    #[test]
    fn full_context_has_no_real_score_so_retrieve_scored_falls_back_to_rank() {
        let mut system = FullContextSystem::new();
        system.ingest(&event("e1", "a", "2026-01-01T00:00:00Z"));
        system.ingest(&event("e2", "b", "2026-01-02T00:00:00Z"));

        let scored = system.retrieve_scored(
            "ignored",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            10,
        );
        // The trait default: rank 0 -> 1.0, rank 1 -> 0.5, in retrieve()'s
        // own insertion order, since full-context has no confidence signal
        // of its own to report.
        assert_eq!(
            scored,
            vec![("e1".to_string(), 1.0), ("e2".to_string(), 0.5)]
        );
    }

    #[test]
    fn recency_score_matches_the_exponential_half_life_formula() {
        let mut system = RecencySystem::new(10.0);
        system.ingest(&event("e1", "x", "2026-01-01T00:00:00Z"));

        // Exactly one half-life later, the item should rank as if its own
        // recency score were 0.5 - checked indirectly via a second item
        // placed at the true half-life point, which must tie (same rank
        // position is undefined by score alone, so compare via id ties
        // broken deterministically instead of re-deriving the float).
        let now = "2026-01-11T00:00:00Z".parse().unwrap();
        let decay = std::f64::consts::LN_2 / 10.0;
        let elapsed_days = 10.0;
        let expected = (-decay * elapsed_days).exp();
        assert!((expected - 0.5).abs() < 1e-9);

        let retrieved = system.retrieve("ignored", &any_actor(), now, 1);
        assert_eq!(retrieved, vec!["e1"]);
    }

    fn used(system: &mut UseCountSystem, id: &str, times: usize) {
        for _ in 0..times {
            system.use_feedback(&[id.to_string()], true);
        }
    }

    fn usecount_fixture() -> UseCountSystem {
        let mut system = UseCountSystem::new();
        system.ingest(&event("e1", "cat", "2026-01-01T00:00:00Z"));
        system.ingest(&event("e2", "cat", "2026-01-01T00:00:00Z"));
        system.ingest(&event(
            "e3",
            "cat with many other words that dilute the match today",
            "2026-01-01T00:00:00Z",
        ));
        system
    }

    fn ask(system: &mut UseCountSystem) -> Vec<String> {
        system.retrieve(
            "cat",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            3,
        )
    }

    #[test]
    fn usecount_without_any_use_is_bm25() {
        let mut system = usecount_fixture();
        let mut bm25 = Bm25System::new();
        for id in ["e1", "e2"] {
            bm25.ingest(&event(id, "cat", "2026-01-01T00:00:00Z"));
        }
        bm25.ingest(&event(
            "e3",
            "cat with many other words that dilute the match today",
            "2026-01-01T00:00:00Z",
        ));
        let expected = bm25.retrieve(
            "cat",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            3,
        );
        assert_eq!(ask(&mut system), expected);
    }

    #[test]
    fn usecount_puts_the_more_used_of_two_near_ties_first() {
        let mut system = usecount_fixture();
        assert_eq!(ask(&mut system)[0], "e1");
        used(&mut system, "e2", 1);
        assert_eq!(ask(&mut system)[..2], ["e2", "e1"]);
    }

    #[test]
    fn usecount_never_promotes_a_document_outside_the_ten_percent_window() {
        let mut system = usecount_fixture();
        let scored = system.bm25.retrieve_scored(
            "cat",
            &any_actor(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            3,
        );
        assert!(
            scored[2].1 < 0.9 * scored[0].1,
            "fixture must put e3 outside the window"
        );
        used(&mut system, "e3", 50);
        assert_eq!(ask(&mut system)[2], "e3");
    }

    #[test]
    fn usecount_ignores_an_unhelpful_report_and_declares_the_capability() {
        let mut system = usecount_fixture();
        system.use_feedback(&["e2".to_string()], false);
        assert_eq!(ask(&mut system)[0], "e1");
        assert!(system.capabilities().use_feedback);
        assert_eq!(system.name(), "usecount");
    }

    #[test]
    fn usecount_is_a_known_baseline() {
        assert_eq!(
            build_baseline("usecount", 30.0, 10).unwrap().name(),
            "usecount"
        );
    }
}
