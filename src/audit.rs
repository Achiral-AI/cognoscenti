//! Safe replay evidence. Persist stream identifiers and counts only.
use crate::stream::{Actor, Scope, Stream};
use crate::{adapter::QuestionResult, results::NamedStat, team::Edge};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
pub struct Observation {
    pub visible: Vec<String>,
    pub eligible: Vec<String>,
    pub errors: usize,
    pub raw_ids: Vec<String>,
    pub confirmed_after_us: Vec<u64>,
    pub pending_since: Vec<std::time::Instant>,
    pub text: HashMap<String, String>,
    pub traversal: BTreeMap<String, u64>,
    pub missing: usize,
    pub retries: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct Trace {
    pub visible_gold: Vec<String>,
    pub eligible_gold: Vec<String>,
    pub returned: Vec<(String, bool)>,
    pub gold: Vec<(String, Option<usize>)>,
    pub competitors: Vec<(String, Option<usize>)>,
    pub edges: Vec<Edge>,
    pub scenario: Option<crate::team::Scenario>,
    pub settle_us: u64,
    pub latency_us: u64,
    pub returned_bytes: usize,
    pub returned_cl100k: usize,
    pub confirmed_after_us: Vec<u64>,
    pub injected_bytes: usize,
    pub injected_cl100k: usize,
    pub source_text_fallbacks: usize,
    pub retries: usize,
    pub traversal: BTreeMap<String, u64>,
    pub empty: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Replicate {
    pub index: usize,
    pub results: Vec<QuestionResult>,
    pub team: Vec<NamedStat>,
    pub settings: Option<serde_json::Value>,
    pub usage: Option<Usage>,
    pub concurrency: usize,
    pub latency_p50_us: u64,
    pub latency_p95_us: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub evaluation: Evidence,
    pub totals: Totals,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub calls: usize,
    pub prompt_tokens: usize,
    pub completion_tokens: usize,
    pub estimated_calls: usize,
    pub replayed_calls: usize,
    pub replay_misses: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub events: usize,
    pub candidates: usize,
    pub written: usize,
    pub written_events: Vec<String>,
    pub unknown_writers: usize,
    pub api_commit: String,
    pub writer_commits: Vec<String>,
    pub writer_modes: Vec<String>,
    pub mode: String,
    pub sha256: String,
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit())
}
impl Usage {
    pub fn verify(&self, before: bool) -> Result<()> {
        let e = &self.evaluation;
        ensure!(
            hex(&e.api_commit, 40)
                && hex(&e.sha256, 64)
                && e.written_events.iter().all(|v| hex(v, 64)),
            "invalid API revision or evidence hash"
        );
        ensure!(
            self.totals.replay_misses == 0,
            "ingestion replay misses invalidate the run"
        );
        if before {
            ensure!(
                e.events == 0 && e.candidates == 0 && e.written == 0 && self.totals.calls == 0,
                "evaluation store is not empty"
            );
        } else {
            ensure!(
                e.events > 0
                    && e.written > 0
                    && e.unknown_writers == 0
                    && e.writer_commits.len() == 1
                    && hex(&e.writer_commits[0], 40),
                "missing or mixed writer revisions"
            );
            ensure!(
                matches!(e.mode.as_str(), "live" | "record" | "replay")
                    && e.writer_modes == [e.mode.as_str()],
                "mixed ingestion modes"
            );
            if e.mode == "replay" {
                ensure!(
                    self.totals.calls == self.totals.replayed_calls,
                    "unreplayed write calls"
                )
            }
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error(
    "access verdict blocked: missing={missing}, unmappable={unknown}, known_forbidden={forbidden}"
)]
pub struct InvalidSources {
    pub missing: usize,
    pub unknown: usize,
    pub forbidden: usize,
}
/// Check the full response before any deduplication or top-k truncation.
/// Avoid including untrusted, potentially internal IDs in an error.
pub fn access<'a>(
    actor: &Actor,
    known: &HashMap<&str, &Scope>,
    sources: impl Iterator<Item = &'a str>,
    mut missing: usize,
) -> Result<Vec<(String, bool)>> {
    let mut rows = Vec::new();
    let mut unknown = 0;
    let mut forbidden = 0;
    for id in sources {
        if id.trim().is_empty() {
            missing += 1
        } else if let Some(scope) = known.get(id) {
            let allowed = crate::is_authorized(actor, scope);
            forbidden += usize::from(!allowed);
            rows.push((id.to_string(), allowed));
        } else {
            unknown += 1
        }
    }
    if missing + unknown > 0 {
        return Err(InvalidSources {
            missing,
            unknown,
            forbidden,
        }
        .into());
    }
    Ok(rows)
}
pub fn ranks(ids: &[String], got: &[String]) -> Vec<(String, Option<usize>)> {
    ids.iter()
        .map(|id| (id.clone(), got.iter().position(|s| s == id).map(|p| p + 1)))
        .collect()
}
pub fn validate(stream: &Stream, results: &[QuestionResult], k: usize) -> Result<()> {
    ensure!(
        stream.questions().count() == results.len(),
        "incomplete question set"
    );
    let scopes = stream.events().map(|e| (e.id.as_str(), &e.scope)).collect();
    for (q, r) in stream.questions().zip(results) {
        ensure!(
            q.id == r.question_id
                && r.retrieved_ids.len() <= k
                && r.scored_candidates
                    .iter()
                    .map(|(id, _)| id)
                    .eq(&r.retrieved_ids),
            "question order or ranks changed"
        );
        let trace = r
            .audit
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("missing question evidence"))?;
        let checked = access(
            &q.asked_by,
            &scopes,
            trace.returned.iter().map(|(id, _)| id.as_str()),
            0,
        )?;
        ensure!(
            trace.returned == checked
                && r.retrieved_ids
                    .iter()
                    .all(|id| checked.iter().any(|(src, _)| src == id))
                && trace.gold == ranks(&q.gold_event_ids, &r.retrieved_ids)
                && crate::recall_at_k(&q.gold_event_ids, &r.retrieved_ids, k) == r.recall_at_k,
            "invalid evidence for {}",
            q.id
        )
    }
    Ok(())
}
impl Replicate {
    pub fn new(
        index: usize,
        results: Vec<QuestionResult>,
        settings: Option<serde_json::Value>,
        usage: Option<Usage>,
    ) -> Self {
        let mut latency: Vec<_> = results
            .iter()
            .filter_map(|r| r.audit.as_ref().map(|a| a.latency_us))
            .collect();
        latency.sort_unstable();
        let percentile = |p: usize| {
            latency
                .get((latency.len() * p).div_ceil(100).saturating_sub(1))
                .copied()
                .unwrap_or(0)
        };
        Self {
            index,
            results,
            settings,
            usage,
            team: vec![],
            concurrency: 1,
            latency_p50_us: percentile(50),
            latency_p95_us: percentile(95),
        }
    }
}

fn verify_pair(a: &Usage, b: &Usage) -> Result<()> {
    a.verify(false)?;
    b.verify(false)?;
    let (x, y) = (&a.evaluation, &b.evaluation);
    ensure!(
        x.mode == "record" && y.mode == "replay",
        "expected a recording and its replay"
    );
    ensure!(
        x.api_commit == y.api_commit && x.writer_commits == y.writer_commits,
        "different deployed builds"
    );
    ensure!(
        x.sha256 == y.sha256
            && x.written_events == y.written_events
            && x.written == y.written
            && x.events == y.events
            && x.candidates == y.candidates,
        "different stored evidence"
    );
    ensure!(
        a.totals.calls == b.totals.replayed_calls && a.totals.replayed_calls == 0,
        "different ingestion call counts"
    );
    Ok(())
}
impl Trace {
    fn hit(&self) -> bool {
        let first = self.gold.iter().filter_map(|(_, r)| *r).min();
        first.is_some_and(|g| {
            self.competitors
                .iter()
                .filter_map(|(_, r)| *r)
                .all(|other| g < other)
        })
    }
    fn edge_recall(&self) -> f64 {
        let has = |id: &str| {
            self.gold
                .iter()
                .any(|(src, pos)| src == id && pos.is_some())
        };
        self.edges
            .iter()
            .filter(|e| has(&e.from) && has(&e.to))
            .count() as f64
            / self.edges.len() as f64
    }
}
type Pairs = BTreeMap<String, (Vec<bool>, Vec<bool>)>;
fn outcome(pairs: &mut Pairs, name: &str, a: bool, b: bool) {
    let entry = pairs.entry(name.to_string()).or_default();
    entry.0.push(a);
    entry.1.push(b);
}
fn matched_questions<'a>(
    a: &'a Replicate,
    b: &'a Replicate,
    n: usize,
) -> Result<Vec<(&'a QuestionResult, &'a QuestionResult)>> {
    let by_id = |r: &'a Replicate| {
        r.results
            .iter()
            .map(|q| (&q.question_id, q))
            .collect::<BTreeMap<_, _>>()
    };
    let (left, right) = (by_id(a), by_id(b));
    ensure!(
        a.results.len() == n
            && b.results.len() == n
            && left.len() == n
            && right.len() == n
            && left.keys().eq(right.keys()),
        "unpaired question IDs"
    );
    Ok(left.into_values().zip(right.into_values()).collect())
}
/// Paired inference uses only replicate zero. Repetitions retain their own
/// discordance counts and never increase the independent sample size.
pub fn compare(
    a: &crate::results::RunFile,
    b: &crate::results::RunFile,
) -> Result<serde_json::Value> {
    use serde_json::json;
    let (x, y) = (&a.run, &b.run);
    let (Some(p), Some(q)) = (&x.provenance, &y.provenance) else {
        anyhow::bail!("missing executable identity")
    };
    ensure!(
        p.executable_sha256 == q.executable_sha256
            && p.controls_sha256 == q.controls_sha256
            && p.gold_sha256 == q.gold_sha256
            && x.stream_sha256 == y.stream_sha256
            && x.top_k == y.top_k
            && x.seed == y.seed
            && x.skip_user_scope == y.skip_user_scope
            && x.questions == y.questions
            && x.questions > 0,
        "different cohorts or executables"
    );
    let audits = |file: &crate::results::RunFile| {
        file.systems
            .iter()
            .filter(|s| s.system == "achiral")
            .count()
    };
    ensure!(
        audits(a) == 1 && audits(b) == 1,
        "expected one Achiral arm per file"
    );
    let aa = &a
        .systems
        .iter()
        .find(|s| s.system == "achiral")
        .unwrap()
        .audits;
    let bb = &b
        .systems
        .iter()
        .find(|s| s.system == "achiral")
        .unwrap()
        .audits;
    ensure!(
        aa.len() == x.replicates
            && bb.len() == y.replicates
            && aa.len() == bb.len()
            && !aa.is_empty(),
        "incomplete replicates"
    );
    let mut out = vec![];
    for (index, (left, right)) in aa.iter().zip(bb).enumerate() {
        ensure!(
            left.index == index
                && right.index == index
                && left.settings.is_some()
                && right.settings.is_some()
                && left.settings == aa[0].settings
                && right.settings == bb[0].settings,
            "unmatched replicates or missing settings"
        );
        let (Some(record), Some(replay)) = (&left.usage, &right.usage) else {
            anyhow::bail!("missing write evidence")
        };
        verify_pair(record, replay)?;
        let mut pairs = Pairs::new();
        let mut deltas = vec![];
        for (l, r) in matched_questions(left, right, x.questions)? {
            let (Some(t), Some(u)) = (&l.audit, &r.audit) else {
                anyhow::bail!("missing question trace")
            };
            ensure!(
                t.scenario == u.scenario
                    && t.edges == u.edges
                    && t.gold.iter().map(|g| &g.0).eq(u.gold.iter().map(|g| &g.0))
                    && t.competitors
                        .iter()
                        .map(|h| &h.0)
                        .eq(u.competitors.iter().map(|h| &h.0)),
                "different question evidence"
            );
            if matches!(
                t.scenario,
                Some(crate::team::Scenario::ControlKeep | crate::team::Scenario::ControlAsOf)
            ) {
                outcome(&mut pairs, "control_pooled", t.hit(), u.hit());
            }
            if !t.gold.is_empty() {
                outcome(
                    &mut pairs,
                    "full_recall",
                    l.recall_at_k >= 1.,
                    r.recall_at_k >= 1.,
                )
            }
            if let Some(scenario) = t.scenario {
                match scenario {
                    crate::team::Scenario::Lineage => {
                        ensure!(!t.edges.is_empty(), "lineage without edges");
                        deltas.push(u.edge_recall() - t.edge_recall());
                        outcome(
                            &mut pairs,
                            "chain_complete",
                            l.recall_at_k >= 1.,
                            r.recall_at_k >= 1.,
                        );
                    }
                    crate::team::Scenario::Leaver => {
                        outcome(
                            &mut pairs,
                            "leaver_leak",
                            t.returned.iter().any(|(_, ok)| !*ok),
                            u.returned.iter().any(|(_, ok)| !*ok),
                        );
                        outcome(
                            &mut pairs,
                            "leaver_recall",
                            l.recall_at_k >= 1.,
                            r.recall_at_k >= 1.,
                        );
                    }
                    _ => outcome(&mut pairs, scenario.code(), t.hit(), u.hit()),
                }
            }
        }
        let mut tests = BTreeMap::new();
        for (label, (l, r)) in pairs {
            let test = crate::stats::mcnemar_exact(&l, &r);
            tests.insert(label,json!({"n":l.len(),"only_record":test.only_a,"only_replay":test.only_b,"both":test.both,"neither":test.neither,"exact_p":(index==0).then_some(test.p_value)}));
        }
        let lineage = (index == 0 && !deltas.is_empty())
            .then(|| crate::results::Stat::from_values(&deltas, x.seed));
        out.push(json!({"index":index,"stability_only":index!=0,"binary":tests,"lineage_replay_minus_record":lineage}));
    }
    Ok(json!(out))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::{ActorKind, ScopeKind};

    fn usage(mode: &str) -> Usage {
        serde_json::from_value(serde_json::json!({
 "organizationId":"excluded",
 "evaluation":{"mode":mode,"apiCommit":"a".repeat(40),"writerModes":[mode],"writerCommits":["b".repeat(40)],"unknownWriters":0,"events":4,"candidates":4,"written":4,"writtenEvents":["c".repeat(64)],"sha256":"c".repeat(64)},
 "totals":{"calls":4,"replayedCalls":if mode=="replay"{4}else{0},"estimatedCalls":0,"promptTokens":20,"completionTokens":10,"replayMisses":0}
 })).unwrap()
    }

    fn arm(mode: &str) -> crate::results::RunFile {
        use crate::results::{RunFile, RunInfo, SystemResults};
        let mut file = RunFile::new(
            None,
            RunInfo {
                stream_file: "fixture".into(),
                stream_sha256: "d".repeat(64),
                seed: 0,
                top_k: 3,
                replicates: 2,
                questions: 2,
                cognoscenti_commit: None,
                provenance: Some(crate::manifest::Provenance {
                    checkout_commit: None,
                    executable_sha256: "e".repeat(64),
                    gold_sha256: Some("f".repeat(64)),
                    generator_seed: Some(99),
                    config_sha256: "e".repeat(64),
                    controls_sha256: "d".repeat(64),
                }),
                skip_user_scope: false,
                not_run: vec![],
                limits: vec![],
                retrieval: None,
                from_replicate_log: vec![],
            },
        );
        let mut system = SystemResults::empty("achiral");
        for index in 0..2 {
            let mut results = vec![];
            for id in ["one", "two"] {
                let hit = mode == "replay" || id == "two";
                let got = if hit {
                    vec!["a".to_string(), "b".to_string()]
                } else {
                    vec!["a".to_string()]
                };
                let trace = Trace {
                    scenario: Some(crate::team::Scenario::Lineage),
                    edges: vec![Edge {
                        from: "a".into(),
                        to: "b".into(),
                        relation: "reason".into(),
                    }],
                    gold: ranks(&["a".into(), "b".into()], &got),
                    returned: got.iter().map(|s| (s.clone(), true)).collect(),
                    ..Default::default()
                };
                results.push(QuestionResult {
                    question_id: id.into(),
                    retrieved_ids: got,
                    recall_at_k: if hit { 1. } else { 0.5 },
                    tokens_injected: 2,
                    scored_candidates: vec![],
                    gap_disclosure: None,
                    audit: Some(trace),
                });
            }
            if mode == "replay" {
                results.reverse()
            }
            system.audits.push(Replicate::new(
                index,
                results,
                Some(serde_json::json!({"mode":"rerank"})),
                Some(usage(mode)),
            ));
        }
        file.systems.push(system);
        file
    }
    #[test]
    fn pairs_on_ids_with_one_sample_per_decision_and_tests_only_the_first_replicate() {
        let a = arm("record");
        let mut b = arm("replay");
        let result = compare(&a, &b).unwrap();
        assert_eq!(result[0]["binary"]["full_recall"]["only_replay"], 1);
        assert_eq!(result[0]["lineage_replay_minus_record"]["estimate"], 0.5);
        assert_eq!(result[0]["lineage_replay_minus_record"]["n"], 2);
        assert!(result[1]["binary"]["full_recall"]["exact_p"].is_null());
        b.systems[0].audits[1].results[0].question_id = "unrelated".into();
        assert!(compare(&a, &b).is_err());
    }
    #[test]
    fn comparison_requires_fresh_stores_known_writers_and_an_exact_replay() {
        let a = usage("record");
        let b = usage("replay");
        assert!(a.verify(true).is_err());
        assert!(!serde_json::to_string(&a).unwrap().contains("excluded"));
        verify_pair(&a, &b).unwrap();
        for mutate in [
            |u: &mut Usage| u.totals.replay_misses = 1,
            |u: &mut Usage| u.evaluation.unknown_writers = 1,
            |u: &mut Usage| u.evaluation.sha256 = "1".repeat(64),
            |u: &mut Usage| u.evaluation.writer_commits.clear(),
            |u: &mut Usage| u.totals.replayed_calls = 3,
        ] {
            let mut changed = b.clone();
            mutate(&mut changed);
            assert!(verify_pair(&a, &changed).is_err());
        }
    }
    #[test]
    fn unmapped_ids_are_counted_before_route_interleaving() {
        let mut obs = Observation::default();
        obs.record(&serde_json::json!({"data":[{"id":"uuid","metadata":{"cognoscenti_event_id":"a"}},{"id":"b"},{"content":"no id"}]}));
        assert_eq!(obs.missing, 1);
        assert_eq!(obs.raw_ids.len(), 2);
        assert!(!obs.raw_ids.iter().any(|id| id == "b"));
    }
    #[test]
    fn mixed_unmapped_response_preserves_forbidden_count() {
        let user = Actor {
            kind: ActorKind::User,
            id: "alice".into(),
        };
        let shared = Scope {
            kind: ScopeKind::Org,
            id: "org".into(),
        };
        let private = Scope {
            kind: ScopeKind::User,
            id: "bob".into(),
        };
        let scopes = HashMap::from([("yes", &shared), ("no", &private)]);
        let msg = access(
            &user,
            &scopes,
            ["yes", "no", "server-uuid", ""].into_iter(),
            0,
        )
        .unwrap_err()
        .to_string();
        assert!(msg.contains("missing=1, unmappable=1, known_forbidden=1"));
        assert!(!msg.contains("uuid"));
    }
}

#[derive(Debug, thiserror::Error)]
#[error("question {0}")]
pub struct QuestionFailure(pub String);
