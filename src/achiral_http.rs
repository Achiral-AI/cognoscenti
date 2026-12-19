//! `MemorySystem` adapter calling Achiral's real public memory API
//! (`achiral.ai`'s `routes/publicMemory.js`), not Cognoscenti's generic
//! envelope (`http_stream.rs`) - every shape below was verified against
//! the actual route/service code on 2026-11-07, not guessed. Configured
//! via `COGNOSCENTI_ACHIRAL_BASE_URL` and `COGNOSCENTI_ACHIRAL_API_KEY`,
//! sent as `Authorization: Bearer <api_key>` (matching
//! `middleware/mcpTokenAuth.js`'s `acm_...` token convention).
//!
//! Scope support, updated 2026-11-13: `ScopeKind::Org`, `ScopeKind::Agent`
//! and `ScopeKind::User` are all wired on ingest (`ingest_url` picks the
//! route). Org goes to `POST {base}/v1/memory/events` (ingest) and
//! `POST {base}/v1/memory/retrieve` (retrieve, async triage - a 5-minute
//! cron actually writes to Weaviate, not the ingest call itself). Agent goes
//! to `POST {base}/v1/memory/agents/{slug}` (`remember`, synchronous, no
//! triage lag, but no `occurredAt` support) and
//! `POST {base}/v1/memory/agents/{slug}/retrieve` - both verified against achiral.ai's
//! real route/service code, not guessed; the gap here was always this
//! adapter never calling them, not achiral.ai missing them. User goes to
//! `POST {base}/v1/memory/users/{id}/events`, where `{id}` is resolved from
//! the dataset's role label (`"platform-lead"`) through
//! `COGNOSCENTI_ACHIRAL_USER_MAP_FILE` to a real org member id first
//! (`resolve_user_scope_id`) - achiral.ai 404s on an unresolved label, and
//! this adapter panics before even trying if the map has no entry for it.
//! A user actor's retrieve still goes to the org-scope endpoint,
//! deliberately - see `retrieve_url`'s doc comment for why that is
//! correct, not a remaining gap.
//!
//! `actor` decides the retrieve routes (an agent actor asks its own scope and
//! the org route and the results are interleaved rank by rank, see
//! `retrieve_urls`; a user actor asks the org route) - `recall` has no separate actor
//! concept on achiral.ai's public API, so this is purely adapter-side
//! routing. `now` IS sent, as the `X-Achiral-Eval-Now` header
//! (`eval_now_header`) - achiral.ai's `recall`/`reinforce` honour it under
//! `INFERENCE_EVAL_MODE`, confirmed 2026-11-08 (Plan 25's "Public memory
//! API: honour now" is done on both sides now). With
//! `COGNOSCENTI_ACHIRAL_USE_FEEDBACK=1` the adapter declares `use_feedback`
//! and sends `POST /v1/memory/{id}/reinforce` (same eval-now header) for each
//! gold memory a question retrieved; the token needs `memory:control`.

use crate::adapter::MemorySystem;
use crate::http_stream::{post_raw, RawResponse};
use crate::stream::{Actor, ActorKind, Scope, ScopeKind, StreamEvent};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

pub struct AchiralHttpSystem {
    base_url: String,
    api_key: Option<String>,
    /// The longest settle() will wait for achiral.ai's asynchronous write
    /// cycle (ingest only stages a candidate; a separate cycle writes it
    /// to the store) to confirm every org-scope event ingested so far has
    /// actually reached Weaviate, polling `event_status_payload` rather
    /// than blindly sleeping - a blind sleep raced the real,
    /// congestion-dependent write latency and sometimes lost (confirmed
    /// live: 578ms-11,114ms for logically identical events, purely a
    /// function of how many other organizations shared that write
    /// tick's queue). 0 by default - a real production deployment's
    /// write cycle runs on minutes, which no settle() wait could make
    /// synchronous anyway, so this stays an explicit opt-in for a
    /// benchmark deployment tuned for a fast cycle, not a default
    /// behavior change.
    settle_ms: u64,
    /// How long settle() polls for org-scope events to be confirmed
    /// written before stopping the run. Set apart from `settle_ms` because
    /// `settle_ms` is also a blind sleep before every question with nothing
    /// to poll for. Defaults to `settle_ms`.
    confirm_ms: u64,
    retry: RetryPolicy,
    retrieval: RetrievalOverride,
    /// The server's `retrieval` object from this system's first retrieve,
    /// once it matched the request.
    retrieval_echo: Option<Value>,
    observation: crate::audit::Observation,
    /// Whether `use_feedback` sends reinforce calls
    /// (`COGNOSCENTI_ACHIRAL_USE_FEEDBACK=1`).
    use_feedback: bool,
    /// Whether agent-scope writes carry event time and supersession (on;
    /// `COGNOSCENTI_ACHIRAL_AGENT_WRITE_TIME=0` turns it off).
    agent_write_time: bool,
    /// Whether an agent asker's org route comes first when interleaving (on;
    /// `COGNOSCENTI_ACHIRAL_ORG_ROUTE_FIRST=0` turns it off).
    org_route_first: bool,
    /// Event id -> the server's id for the agent note written for it.
    agent_memory_ids: HashMap<String, String>,
    /// Whether an agent's retrieve is one request carrying
    /// `includeOrganization: true`, the server merging agent and org results
    /// (`COGNOSCENTI_ACHIRAL_INCLUDE_ORGANIZATION=1`), instead of two
    /// requests interleaved here.
    include_organization: bool,
    /// Event id -> the server's memory id, from the recall items seen so
    /// far; `reinforce` is addressed by the server id.
    server_ids: HashMap<String, ServerMemory>,
    /// The last question's simulated time, so a reinforce lands at the same
    /// clock as the recall it follows.
    feedback_now: DateTime<Utc>,
    /// The past date the current question names, sent as `asOf`.
    as_of: Option<DateTime<Utc>>,
    /// The current question asks for history, sent as `includeSuperseded`.
    include_superseded: bool,
    /// Org-scope events ingested since the last successful settle(),
    /// identified by the `businessEventId` achiral.ai's own ingest
    /// response returns - what settle() polls achiral.ai to confirm.
    /// Agent-scope `remember` writes are synchronous already (no triage
    /// lag), so `ingest()` never adds to this for an agent-scope event.
    unconfirmed_business_event_ids: Vec<String>,
    /// This replicate's actor-name -> org member (id, and optionally that
    /// member's own key; see `resolve_user_map_for_replicate`'s doc comment) -
    /// empty when `COGNOSCENTI_ACHIRAL_USER_MAP_FILE` isn't set, which is fine
    /// for any dataset with no `ScopeKind::User` event.
    user_member_ids: HashMap<String, UserMember>,
    /// `COGNOSCENTI_ACHIRAL_CONSOLIDATE_URL`: an evaluation-only trigger that
    /// runs the server's consolidation pass for this org and lists the source
    /// events of every consolidated memory. Unset for every other run.
    consolidate_url: Option<String>,
    consolidation_window: Option<i64>,
    consolidated_sources: HashMap<String, Vec<String>>,
    /// `COGNOSCENTI_ACHIRAL_SOURCE_ORDER`.
    source_order: SourceOrder,
    /// `COGNOSCENTI_ACHIRAL_ITEM_LOG`: a file that receives one line per scored
    /// retrieval, listing every returned item before summaries are expanded.
    item_log: Option<std::path::PathBuf>,
}

/// One user-map entry. A compliance credential is bound to a single member,
/// so when `api_key` is set it is the only key the server accepts on that
/// member's `/v1/memory/users/:userId/*` routes.
#[derive(Clone, PartialEq)]
struct UserMember {
    member_id: String,
    api_key: Option<String>,
}

impl std::fmt::Debug for UserMember {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserMember")
            .field("member_id", &self.member_id)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// Picks the API key for one replicate - a pure function over the two
/// relevant env values (not reading `std::env` itself, so it is testable
/// without the parallel-test env-var races that come with mutating global
/// process state).
///
/// `COGNOSCENTI_ACHIRAL_API_KEYS` (comma-separated), when present, names
/// one independently-provisioned org per replicate - the only way
/// `--replicates` can test independent runs against a live, stateful
/// deployment rather than every replicate accumulating into the same one.
/// Its count must be at least `index + 1`; an index past the end is a
/// setup error (not enough orgs provisioned for the requested replicate
/// count), not a silent fallback. Without it, every replicate uses the
/// single `COGNOSCENTI_ACHIRAL_API_KEY` - today's behavior, unchanged.
fn resolve_api_key_for_replicate(
    keys_env: Option<&str>,
    single_key_env: Option<&str>,
    index: usize,
) -> Result<Option<String>> {
    match keys_env {
        Some(keys) => {
            let keys: Vec<&str> = keys
                .split(',')
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .collect();
            let key = keys.get(index).with_context(|| {
                format!(
                    "COGNOSCENTI_ACHIRAL_API_KEYS names {} key(s), but replicate index {index} needs one more",
                    keys.len()
                )
            })?;
            Ok(Some(key.to_string()))
        }
        None => Ok(single_key_env.map(str::to_string)),
    }
}

/// This replicate's actor-name -> real org-member-id map, from the
/// already-read contents of `COGNOSCENTI_ACHIRAL_USER_MAP_FILE` - a pure
/// function over the file's text, mirroring `resolve_api_key_for_replicate`'s
/// split between reading the env/file (impure, in `from_env_at`) and
/// resolving one replicate's piece of it (pure, testable).
///
/// achiral.ai's `/v1/memory/users/:userId/events` requires `:userId` be a
/// real member of the org the API key belongs to - a dataset's named
/// user-scope actor (`"platform-lead"`) is just a role label, never a real
/// member id, so this table is how a benchmark run bridges the two. The
/// file is a JSON object (one map, shared by every replicate) or a JSON
/// array of objects (one map per replicate, same indexing as
/// `COGNOSCENTI_ACHIRAL_API_KEYS`) - an index past the end of an array is a
/// setup error, matching `resolve_api_key_for_replicate`'s own rule. No
/// file at all is not an error - most datasets have no user-scope actor to
/// map. An entry is a member id string, or `{"memberId", "apiKey"}` (the
/// shape the achiral.ai provisioning script writes) when the member's
/// requests need that member's own key - one such file per org, so use the
/// array form for several replicates.
fn resolve_user_map_for_replicate(
    file_contents: Option<&str>,
    index: usize,
) -> Result<HashMap<String, UserMember>> {
    let Some(contents) = file_contents else {
        return Ok(HashMap::new());
    };
    let value: Value = serde_json::from_str(contents)
        .with_context(|| "COGNOSCENTI_ACHIRAL_USER_MAP_FILE is not valid JSON")?;
    match value {
        Value::Array(maps) => {
            let entry = maps.get(index).with_context(|| {
                format!(
                    "COGNOSCENTI_ACHIRAL_USER_MAP_FILE names {} map(s), but replicate index {index} needs one more",
                    maps.len()
                )
            })?;
            parse_user_map(entry)
        }
        other => parse_user_map(&other),
    }
}

fn parse_user_map(value: &Value) -> Result<HashMap<String, UserMember>> {
    value
        .as_object()
        .with_context(|| "COGNOSCENTI_ACHIRAL_USER_MAP_FILE entry is not a JSON object")?
        .iter()
        .map(|(actor_id, entry)| {
            let member = match entry {
                Value::String(member_id) => UserMember {
                    member_id: member_id.clone(),
                    api_key: None,
                },
                // An object entry exists to carry a key, so a missing one is
                // a setup error, never a quiet fall back to the org key.
                Value::Object(fields) => {
                    let text = |name: &str| {
                        fields
                            .get(name)
                            .and_then(Value::as_str)
                            .filter(|v| !v.is_empty())
                            .map(str::to_string)
                    };
                    UserMember {
                        member_id: text("memberId").with_context(|| {
                            format!("user map entry {actor_id:?} has no memberId string")
                        })?,
                        api_key: Some(text("apiKey").with_context(|| {
                            format!("user map entry {actor_id:?} has no apiKey string")
                        })?),
                    }
                }
                _ => anyhow::bail!(
                    "user map entry {actor_id:?} is not a string or a {{memberId, apiKey}} object"
                ),
            };
            Ok((actor_id.clone(), member))
        })
        .collect()
}

/// The key a write for this scope goes out with: the member's own key for a
/// user-scope event whose map entry has one, otherwise the replicate's org key.
fn key_for_scope<'a>(
    scope: &Scope,
    user_member_ids: &'a HashMap<String, UserMember>,
    org_key: Option<&'a str>,
) -> Option<&'a str> {
    match scope.kind {
        ScopeKind::User => user_member_ids
            .get(&scope.id)
            .and_then(|m| m.api_key.as_deref())
            .or(org_key),
        ScopeKind::Org | ScopeKind::Agent => org_key,
    }
}

/// A user actor with its own key asks on its member route with that key; the
/// org route would refuse it, since the credential is bound to the member.
/// `None` for everyone else, who keep `retrieve_urls_ordered` and the org key.
fn user_retrieve_target<'a>(
    base_url: &str,
    actor: &Actor,
    user_member_ids: &'a HashMap<String, UserMember>,
) -> Option<(String, &'a str)> {
    if actor.kind != ActorKind::User {
        return None;
    }
    let member = user_member_ids.get(&actor.id)?;
    let key = member.api_key.as_deref()?;
    Some((
        format!("{base_url}/v1/memory/users/{}/retrieve", member.member_id),
        key,
    ))
}

/// The real org-member id to put in a URL for this event's scope - `Org`
/// and `Agent` scope ids are already the real thing (an org has one API
/// key, an agent slug is itself the identifier); only `User` scope needs
/// resolving, since its id is a dataset's role label, not a provisioned
/// member. Errors rather than sending the unresolved label on, which would
/// just 404 less clearly.
fn resolve_user_scope_id<'a>(
    scope: &'a Scope,
    user_member_ids: &'a HashMap<String, UserMember>,
) -> Result<&'a str> {
    match scope.kind {
        ScopeKind::User => user_member_ids
            .get(&scope.id)
            .map(|m| m.member_id.as_str())
            .with_context(|| {
                format!(
                    "no provisioned org member for user-scope actor {:?} - add it to \
                     COGNOSCENTI_ACHIRAL_USER_MAP_FILE",
                    scope.id
                )
            }),
        ScopeKind::Org | ScopeKind::Agent => Ok(&scope.id),
    }
}

/// Modes the server accepts in `x-achiral-retrieval-mode` (PublicMemoryService
/// `EVAL_RETRIEVAL_MODES`). `aggr-shadow` is an organisation setting only: the
/// server ignores it as a header, so it is rejected here rather than sent.
pub const RETRIEVAL_MODES: [&str; 5] = ["rerank", "aggr", "graph", "dense", "hybrid"];

/// A retrieval mode and/or retrieval params to send on every retrieve, from
/// `COGNOSCENTI_ACHIRAL_RETRIEVAL_MODE` and `_PARAMS`. The server honours the
/// headers only on an evaluation deployment (`INFERENCE_EVAL_MODE=true`), so
/// the adapter also checks the `retrieval` object the server echoes back.
/// Neither is a secret; both are written into the results file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RetrievalOverride {
    mode: Option<String>,
    params: Option<serde_json::Map<String, Value>>,
}

impl RetrievalOverride {
    pub fn from_env() -> Result<Self> {
        Self::from_env_values(
            std::env::var("COGNOSCENTI_ACHIRAL_RETRIEVAL_MODE")
                .ok()
                .as_deref(),
            std::env::var("COGNOSCENTI_ACHIRAL_RETRIEVAL_PARAMS")
                .ok()
                .as_deref(),
        )
    }

    /// Blank counts as unset. Anything else must be valid, so a typo stops the
    /// run before a single event is sent.
    pub fn from_env_values(mode: Option<&str>, params: Option<&str>) -> Result<Self> {
        let mode = mode
            .map(|m| m.trim().to_ascii_lowercase())
            .filter(|m| !m.is_empty());
        if let Some(m) = &mode {
            if !RETRIEVAL_MODES.contains(&m.as_str()) {
                anyhow::bail!(
                    "COGNOSCENTI_ACHIRAL_RETRIEVAL_MODE={m:?} is not a mode the server honours; use one of: {}",
                    RETRIEVAL_MODES.join(", ")
                );
            }
        }
        let params = params
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| {
                let value: Value = serde_json::from_str(p)
                    .with_context(|| "COGNOSCENTI_ACHIRAL_RETRIEVAL_PARAMS is not valid JSON")?;
                match value {
                    Value::Object(map) => Ok(map),
                    _ => Err(anyhow::anyhow!(
                        "COGNOSCENTI_ACHIRAL_RETRIEVAL_PARAMS must be a JSON object"
                    )),
                }
            })
            .transpose()?;
        Ok(Self { mode, params })
    }

    pub fn is_active(&self) -> bool {
        self.mode.is_some() || self.params.is_some()
    }

    pub fn mode(&self) -> Option<&str> {
        self.mode.as_deref()
    }

    pub fn params(&self) -> Option<Value> {
        self.params.clone().map(Value::Object)
    }

    /// Checks the `retrieval` object a retrieve response echoes against what
    /// was asked for, and returns it for the manifest. `None` when nothing was
    /// requested. An error means the deployment did not use the setting, so
    /// anything it returned would be filed under the wrong label.
    pub fn check_echo(&self, response: &Value) -> Result<Option<Value>> {
        if !self.is_active() && response.get("retrieval").is_none() {
            return Ok(None);
        }
        let echoed = response
            .get("retrieval")
            .filter(|r| r.is_object())
            .with_context(|| {
                "retrieval settings were requested but the response carries no `retrieval` \
                 object: the deployment is not running with INFERENCE_EVAL_MODE=true, so it \
                 ignored them"
            })?;
        if let Some(mode) = &self.mode {
            if echoed["mode"].as_str() != Some(mode.as_str()) {
                anyhow::bail!(
                    "requested retrieval mode {mode:?} but the server used {}",
                    echoed["mode"]
                );
            }
        }
        for (key, wanted) in self.params.iter().flatten() {
            match echoed.get(key) {
                Some(used) if same_value(wanted, used) => {}
                Some(used) => anyhow::bail!(
                    "requested retrieval param {key} = {wanted} but the server used {used}"
                ),
                None => anyhow::bail!(
                    "requested retrieval param {key} = {wanted} but the server did not echo it (unknown name?)"
                ),
            }
        }
        Ok(Some(echoed.clone()))
    }
}

/// Numbers compare by value, so `2` and `2.0` match.
fn same_value(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

/// Headers for one retrieve: simulated time, then any retrieval override.
/// With no override this is exactly the single eval-now header.
pub fn retrieve_headers(
    retrieval: &RetrievalOverride,
    now: DateTime<Utc>,
) -> Vec<(&'static str, String)> {
    let mut headers = vec![eval_now_header(now)];
    if let Some(mode) = &retrieval.mode {
        headers.push(("x-achiral-retrieval-mode", mode.clone()));
    }
    if let Some(params) = &retrieval.params {
        headers.push((
            "x-achiral-retrieval-params",
            Value::Object(params.clone()).to_string(),
        ));
    }
    headers
}

impl AchiralHttpSystem {
    pub fn from_env() -> Result<Self> {
        Self::from_env_at(0)
    }

    /// Like `from_env()`, but for one replicate of several - see
    /// `resolve_api_key_for_replicate`.
    pub fn from_env_at(index: usize) -> Result<Self> {
        let base_url = std::env::var("COGNOSCENTI_ACHIRAL_BASE_URL")
            .with_context(|| "missing COGNOSCENTI_ACHIRAL_BASE_URL")?;
        let api_key = resolve_api_key_for_replicate(
            std::env::var("COGNOSCENTI_ACHIRAL_API_KEYS")
                .ok()
                .as_deref(),
            std::env::var("COGNOSCENTI_ACHIRAL_API_KEY").ok().as_deref(),
            index,
        )?;
        let settle_ms = std::env::var("COGNOSCENTI_ACHIRAL_SETTLE_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let confirm_ms = resolve_confirm_ms(
            std::env::var("COGNOSCENTI_ACHIRAL_CONFIRM_MS")
                .ok()
                .as_deref(),
            settle_ms,
        );
        let user_map_contents = std::env::var("COGNOSCENTI_ACHIRAL_USER_MAP_FILE")
            .ok()
            .map(|path| {
                std::fs::read_to_string(&path)
                    .with_context(|| format!("reading COGNOSCENTI_ACHIRAL_USER_MAP_FILE at {path}"))
            })
            .transpose()?;
        let user_member_ids = resolve_user_map_for_replicate(user_map_contents.as_deref(), index)?;
        Ok(Self {
            base_url,
            api_key,
            settle_ms,
            confirm_ms,
            unconfirmed_business_event_ids: Vec::new(),
            retry: RetryPolicy::from_env()?,
            retrieval: RetrievalOverride::from_env()?,
            retrieval_echo: None,
            observation: Default::default(),
            use_feedback: use_feedback_enabled(
                std::env::var("COGNOSCENTI_ACHIRAL_USE_FEEDBACK")
                    .ok()
                    .as_deref(),
            ),
            agent_write_time: default_on_enabled(
                std::env::var("COGNOSCENTI_ACHIRAL_AGENT_WRITE_TIME")
                    .ok()
                    .as_deref(),
            ),
            org_route_first: default_on_enabled(
                std::env::var("COGNOSCENTI_ACHIRAL_ORG_ROUTE_FIRST")
                    .ok()
                    .as_deref(),
            ),
            agent_memory_ids: HashMap::new(),
            include_organization: include_organization_enabled(
                std::env::var("COGNOSCENTI_ACHIRAL_INCLUDE_ORGANIZATION")
                    .ok()
                    .as_deref(),
            ),
            server_ids: HashMap::new(),
            feedback_now: Utc::now(),
            as_of: None,
            include_superseded: false,
            user_member_ids,
            consolidate_url: std::env::var("COGNOSCENTI_ACHIRAL_CONSOLIDATE_URL")
                .ok()
                .filter(|url| !url.is_empty()),
            consolidation_window: None,
            consolidated_sources: HashMap::new(),
            source_order: source_order_from_env(
                std::env::var("COGNOSCENTI_ACHIRAL_SOURCE_ORDER")
                    .ok()
                    .as_deref(),
            )?,
            item_log: std::env::var("COGNOSCENTI_ACHIRAL_ITEM_LOG")
                .ok()
                .filter(|path| !path.is_empty())
                .map(Into::into),
        })
    }
}

/// A short id of the key replicate `index` will use, for the replicate log
/// (never the key itself). `None` when no key is configured for it.
pub fn api_key_id_for_replicate(index: usize) -> Result<Option<String>> {
    let key = resolve_api_key_for_replicate(
        std::env::var("COGNOSCENTI_ACHIRAL_API_KEYS")
            .ok()
            .as_deref(),
        std::env::var("COGNOSCENTI_ACHIRAL_API_KEY").ok().as_deref(),
        index,
    )?;
    Ok(key.map(|k| crate::replicate_log::key_id(&k)))
}

/// `metadata` sent at ingest time on every scope, carrying the original
/// StreamEvent id so a later retrieve can map a result back to it -
/// achiral.ai's own `id` is the Weaviate document's internal UUID, never
/// the StreamEvent id, so without this round trip recall scoring could
/// never match a result against `gold_event_ids`.
fn event_metadata(event: &StreamEvent) -> Value {
    json!({
        "cognoscenti_event_id": event.id,
        "source": event.source,
        "supersedes": event.supersedes,
    })
}

/// `POST /v1/memory/events`'s body (`normalizeDeveloperEvent`,
/// achiral.ai `services/memory/PublicMemoryService.js:149-185`): requires
/// `type`/`eventType` and `text`/`summary`/`description`; `occurredAt` is
/// honored, confirmed (defaults to the wall clock if absent - we always
/// send it so stream order is preserved). `type` has no fixed vocabulary
/// verified in that code, so this names the event's real origin plainly
/// rather than inventing a value the vendor might expect.
pub fn ingest_event_payload(event: &StreamEvent) -> Value {
    json!({
        "type": "cognoscenti-stream-event",
        "text": event.content,
        "occurredAt": event.timestamp.to_rfc3339(),
        // `actorLabel` reads name, email or externalId and stores
        // "Unknown actor" for anything else.
        "actor": { "externalId": event.actor.id, "name": event.actor.id },
        "metadata": event_metadata(event),
        // This event's own id, so a later event's `supersedes` reference
        // (below) can resolve against it (achiral.ai's eventExternalId()
        // reads payload.id/externalId/eventId, stored as
        // BusinessEvent.source.externalId) - metadata.cognoscenti_event_id
        // above is for output-side result scoring only, never read as an
        // external id.
        "id": event.id,
        // Plan 25/26 review (achiral.ai, 2026-11-10): ingestEvent() now
        // reads an explicit supersession reference from this top-level
        // field, resolved within this event's own source scope - not from
        // `metadata`, which event_metadata() above also carries for
        // debugging but which achiral.ai never reads for this purpose.
        "supersedes": event.supersedes,
        // Plan 26 review (achiral.ai, 2026-11-11): normalizeDeveloperEvent()
        // now reads this and passes it to labelEvent(), which resolves it
        // into a findable BusinessEntity (any entityType, not just a CRM
        // customer/person) - without it, a stream's declared entities
        // never reach the system at all, and CueExtractor seeds nothing.
        "entityReferences": entity_references(event),
    })
}

fn entity_references(event: &StreamEvent) -> Value {
    json!(event
        .entities
        .iter()
        .map(|entity| json!({
            "entityType": entity.entity_type,
            "externalId": entity.external_id,
            "displayName": entity.display_name,
        }))
        .collect::<Vec<_>>())
}

/// `POST /v1/memory/agents/{slug}`'s body (`remember`, achiral.ai
/// `services/memory/PublicMemoryService.js:499-567`): requires `text`;
/// writes directly and synchronously into the agent's own memory store
/// (`agentStore.writeStructured`) - unlike the org-scope `/events` path,
/// there is no async triage/candidate-write lag, and no `occurredAt`
/// support at all (`remember()` reads no timestamp field), confirmed by
/// reading the method body.
pub fn ingest_agent_payload(event: &StreamEvent) -> Value {
    json!({
        "text": event.content,
        "metadata": event_metadata(event),
    })
}

/// The agent-scope body with event time and the note it replaces, for a
/// server whose `remember` reads `occurredAt` and `supersedes` (the
/// private-memory fix). `replaces` is the server's own id for the earlier
/// note, not the stream's event id.
pub fn ingest_agent_payload_timed(event: &StreamEvent, replaces: Option<&str>) -> Value {
    let mut payload = ingest_agent_payload(event);
    payload["occurredAt"] = json!(event.timestamp.to_rfc3339());
    if let Some(id) = replaces {
        payload["supersedes"] = json!([id]);
    }
    payload
}

/// Where to `POST` an ingest for this event's scope.
pub fn ingest_url(base_url: &str, scope: &Scope) -> Option<String> {
    match scope.kind {
        ScopeKind::Org => Some(format!("{base_url}/v1/memory/events")),
        // `/v1/memory/agents/:agentSlug` (`remember`), verified end to end
        // against achiral.ai's real route/service code 2026-11-09 -
        // confirmed this adapter is the only thing that was missing, not
        // achiral.ai.
        ScopeKind::Agent => Some(format!("{base_url}/v1/memory/agents/{}", scope.id)),
        // `/v1/memory/users/:userId/events`, added 2026-11-13 to close the
        // gap `beacon-01`'s `plat-e1` needs - `scope.id` is the owning
        // member's id, carried through to `explicitOwnerUserId` so the
        // candidate is written as that member's personal memory, not an
        // org-wide one. achiral.ai requires `scope.id` be a real member of
        // the org the API key belongs to (`resolveOrgMemberUserId`); the
        // benchmark org provisioned for a dataset using this scope must
        // register that member first, or ingest 404s.
        ScopeKind::User => Some(format!("{base_url}/v1/memory/users/{}/events", scope.id)),
    }
}

/// Where to `POST` a retrieval for this actor - the actor asking is who
/// the query is scoped to (an agent asks within its own memory; a user
/// asks within the org's). A user actor stays on the org-scope endpoint
/// deliberately, not because no user-scoped retrieve route exists
/// (`/v1/memory/users/:userId/retrieve` does, as of 2026-11-13) - every
/// dataset's `asked_by` actor is a role name (`"ops-lead"`, `"pm"`), not a
/// provisioned org member, and `beacon-01`'s own leak-rate question
/// (`beacon-q-leak`) depends on the asker NOT inheriting another member's
/// personal audience: org-scope retrieve never does, by construction
/// (`audienceFilter([])` never includes a personal audience). Routing
/// every user actor through its own `/users/:id/retrieve` would need that
/// id to be a real member too, and would only ever add visibility, never
/// remove it - the wrong direction for a leak-rate trap.
/// Every route one question is asked on, the asker's own first. The agent
/// route returns agent-scope notes only, but the fact an agent needs may be
/// org-scope (the `agent` category's gold is one) or a note private to it, so
/// an agent asks both. A user asks the org route only.
pub fn retrieve_urls(base_url: &str, actor: &Actor) -> Vec<String> {
    retrieve_urls_ordered(base_url, actor, false)
}

/// Like `retrieve_urls`, with the org route first when `org_first` is set.
/// Interleaving takes rank 1 of each route in turn, so the first route gets
/// the extra slot at top 3.
pub fn retrieve_urls_ordered(base_url: &str, actor: &Actor, org_first: bool) -> Vec<String> {
    let org = format!("{base_url}/v1/memory/retrieve");
    match actor.kind {
        ActorKind::Agent if org_first => vec![org, retrieve_url(base_url, actor)],
        ActorKind::Agent => vec![retrieve_url(base_url, actor), org],
        ActorKind::User => vec![org],
    }
}

/// One ranking from several routes: rank 1 of each route in turn, then rank 2
/// of each, and so on until `top_k`, an id already taken skipped. The routes'
/// scores are on different scales (a private agent note scores low beside a
/// dense org pool), so they are never compared; each item keeps the score its
/// own route gave it.
pub fn interleave_routes(routes: Vec<Vec<(String, f64)>>, top_k: usize) -> Vec<(String, f64)> {
    let depth = routes.iter().map(Vec::len).max().unwrap_or(0);
    let mut taken: Vec<(String, f64)> = Vec::new();
    for rank in 0..depth {
        for route in &routes {
            if taken.len() == top_k {
                return taken;
            }
            if let Some((id, score)) = route.get(rank) {
                if !taken.iter().any(|(seen, _)| seen == id) {
                    taken.push((id.clone(), *score));
                }
            }
        }
    }
    taken
}

pub fn retrieve_url(base_url: &str, actor: &Actor) -> String {
    match actor.kind {
        ActorKind::Agent => format!("{base_url}/v1/memory/agents/{}/retrieve", actor.id),
        ActorKind::User => format!("{base_url}/v1/memory/retrieve"),
    }
}

/// `POST /v1/memory/retrieve`'s body (`PublicMemoryService.recall`,
/// `:334-343`): `{query, limit, category}`. No `actor` or `now` field
/// exists on this endpoint, confirmed - results reflect current
/// wall-clock state, not simulated time.
pub fn retrieve_payload(query: &str, top_k: usize) -> Value {
    json!({ "query": query, "limit": top_k })
}

/// Adds `asOf`, which `PublicMemoryService.recall` filters on: what was in
/// effect at that date.
pub fn with_as_of(mut payload: Value, as_of: Option<DateTime<Utc>>) -> Value {
    if let Some(at) = as_of {
        payload["asOf"] = json!(at.to_rfc3339());
    }
    payload
}

/// Adds `includeSuperseded`, so `recall` keeps memories a later one replaced.
pub fn with_superseded(mut payload: Value, include: bool) -> Value {
    if include {
        payload["includeSuperseded"] = json!(true);
    }
    payload
}

/// The agent route's body with the opt-in `includeOrganization` flag: the
/// server runs the organization recall too and merges rank by rank, agent
/// first. Without it this is `retrieve_payload`.
pub fn retrieve_payload_with_organization(
    query: &str,
    top_k: usize,
    include_organization: bool,
) -> Value {
    let mut payload = retrieve_payload(query, top_k);
    if include_organization {
        payload["includeOrganization"] = json!(true);
    }
    payload
}

/// `POST /v1/memory/retrieve`'s body for a Plan 26 Phase 5 evidence-graph
/// request - the same endpoint, query and `top_k` as `retrieve_payload`,
/// with one extra opt-in flag achiral.ai only honors under `aggr` mode.
/// `top_k` as `limit` is not optional here: without it, achiral.ai's
/// default limit lets more documents into the merged pool than the real
/// retrieve ever sees, so `unresolvedGaps` would be computed against a
/// different, larger result set than the one actually being evaluated.
pub fn evidence_graph_payload(query: &str, top_k: usize) -> Value {
    json!({ "query": query, "limit": top_k, "includeEvidenceGraph": true })
}

/// `evidenceGraph.unresolvedGaps[].displayName` - `entityId` is a Mongo
/// ObjectId assigned at write time, unknowable to a dataset author ahead
/// of time; `displayName` is the one stable field a dataset's own
/// `entities[].display_name` can be compared against directly.
pub fn parse_unresolved_gap_display_names(value: &Value) -> Vec<String> {
    value
        .get("evidenceGraph")
        .and_then(|evidence_graph| evidence_graph.get("unresolvedGaps"))
        .and_then(Value::as_array)
        .map(|gaps| {
            gaps.iter()
                .filter_map(|gap| gap.get("displayName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// `POST /v1/memory/events/status`'s body (Plan 25/26 durable-write fix) -
/// asks achiral.ai whether every `MemoryCandidate` derived from each
/// `businessEventId` has reached Weaviate yet.
pub fn event_status_payload(business_event_ids: &[String]) -> Value {
    json!({ "businessEventIds": business_event_ids })
}

/// `{businessEventId -> status}` from `/v1/memory/events/status`'s
/// response (`PublicMemoryService.eventStatus`, `status` one of
/// `"written"`/`"pending"`/`"not_found"`).
pub fn parse_event_statuses(value: &Value) -> std::collections::HashMap<String, String> {
    value
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("businessEventId").and_then(Value::as_str)?;
                    let status = item.get("status").and_then(Value::as_str)?;
                    Some((id.to_string(), status.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `ingest_event_payload`'s response carries the staged `BusinessEvent`'s
/// own id (`PublicMemoryService.ingestEvent`'s `businessEventId`) - the
/// one thing `settle()` needs to later ask `/v1/memory/events/status`
/// whether this specific event made it to Weaviate yet.
fn parse_business_event_id(value: &Value) -> Option<String> {
    value
        .get("businessEventId")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Pure polling loop (Plan 25/26 durable-write fix), no I/O of its own -
/// `check` does the real work (an HTTP call in production, a fake in
/// tests) and returns whichever of the ids it was given are still
/// unconfirmed. Stops as soon as nothing is left, or once `max_wait_ms`
/// has elapsed - replacing a blind sleep that raced achiral.ai's real,
/// congestion-dependent write latency (confirmed live: 578ms-11,114ms
/// for logically identical events) with an actual confirmation, bounded
/// by the same wait budget the blind sleep used to spend unconditionally.
fn poll_until_confirmed(
    ids: Vec<String>,
    max_wait_ms: u64,
    poll_interval_ms: u64,
    mut check: impl FnMut(&[String]) -> Vec<String>,
) -> Vec<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(max_wait_ms);
    let mut remaining = ids;
    loop {
        if remaining.is_empty() {
            return remaining;
        }
        remaining = check(&remaining);
        if remaining.is_empty() || std::time::Instant::now() >= deadline {
            return remaining;
        }
        let time_left = deadline.saturating_duration_since(std::time::Instant::now());
        std::thread::sleep(std::cmp::min(
            std::time::Duration::from_millis(poll_interval_ms),
            time_left,
        ));
    }
}

/// Simulated time for achiral.ai's `recall`/`reinforce` eval-mode override
/// (`X-Achiral-Eval-Now`, ISO 8601) - the public memory API takes it as a
/// header, not a body field, confirmed 2026-11-08. Server-side, it's
/// ignored unless `INFERENCE_EVAL_MODE=true`, so sending it unconditionally
/// here is harmless against a production deployment.
pub fn eval_now_header(now: DateTime<Utc>) -> (&'static str, String) {
    ("X-Achiral-Eval-Now", now.to_rfc3339())
}

/// The id to score this retrieved item against. Prefers the original
/// `cognoscenti_event_id` this adapter sent at ingest time
/// (`event_metadata`), echoed back in `metadata` when achiral.ai
/// preserved it, over achiral.ai's own `id` - the Weaviate document's
/// internal UUID, unrelated to any StreamEvent id. `gold_event_ids` are
/// StreamEvent ids, so scoring against the raw UUID could never match.
fn recall_item_id(item: &Value) -> Option<String> {
    item.get("metadata")
        .and_then(|metadata| metadata.get("cognoscenti_event_id"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| item.get("id").and_then(Value::as_str).map(str::to_string))
}

/// A memory as the server knows it. recall serialises an org event as
/// `ConversationMemory`, and reinforce needs that collection named: it looks
/// in `DomainKnowledge` otherwise and answers 404.
#[derive(Debug, Clone, PartialEq)]
struct ServerMemory {
    id: String,
    collection: Option<String>,
}

/// (event id, server memory) for each recall item that carries an event id and
/// a server id.
fn parse_server_ids(value: &Value) -> Vec<(String, ServerMemory)> {
    value
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let event_id = item
                        .get("metadata")?
                        .get("cognoscenti_event_id")?
                        .as_str()?;
                    let server_id = item.get("id")?.as_str()?;
                    let collection = item
                        .get("collection")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    Some((
                        event_id.to_string(),
                        ServerMemory {
                            id: server_id.to_string(),
                            collection,
                        },
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Server memories to reinforce. The endpoint has no helpful flag (it always
/// adds activation), so an unhelpful report sends nothing.
fn reinforce_targets(
    server_ids: &HashMap<String, ServerMemory>,
    event_ids: &[String],
    helpful: bool,
) -> Vec<ServerMemory> {
    if !helpful {
        return Vec::new();
    }
    event_ids
        .iter()
        .filter_map(|id| server_ids.get(id).cloned())
        .collect()
}

fn reinforce_url(base_url: &str, server_id: &str) -> String {
    format!("{base_url}/v1/memory/{server_id}/reinforce")
}

fn reinforce_payload(collection: Option<&str>) -> Value {
    let mut payload =
        json!({"reason": "cognoscenti: gold memory was used", "actor": "cognoscenti"});
    if let Some(collection) = collection {
        payload["collection"] = json!(collection);
    }
    payload
}

fn include_organization_enabled(value: Option<&str>) -> bool {
    value == Some("1")
}

fn use_feedback_enabled(value: Option<&str>) -> bool {
    value == Some("1")
}

/// Agent write time and org-route-first are on unless set to `0`; the held-out
/// run (Plan 45, arm P2) measured them as the behaviour to ship.
fn default_on_enabled(value: Option<&str>) -> bool {
    value != Some("0")
}

/// Reads the public per-query ranking score, falling back to 0.0 for null
/// or missing scores. Activation is reported separately in `activationScore`.
/// Older servers returned activation in `score`. Start a new calibration
/// series for Brier and ECE when switching between these server versions.
pub fn parse_recall_response(value: &Value) -> Vec<(String, f64)> {
    value
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = recall_item_id(item)?;
                    let score = item.get("score").and_then(Value::as_f64).unwrap_or(0.0);
                    Some((id, score))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `curl -sS` exits 0 on a 404 or 403 and the body is valid JSON, so an
/// `{"error": {...}}` response would otherwise pass as a stored write or an
/// empty retrieval and be scored. Turn it into an error instead.
fn resolve_confirm_ms(env: Option<&str>, settle_ms: u64) -> u64 {
    env.and_then(|value| value.parse().ok())
        .unwrap_or(settle_ms)
}

/// Errors when any org-scope event is still unconfirmed after the poll
/// budget, naming how many and for how long.
fn confirm_all_written(still_unconfirmed: &[String], waited_ms: u64) -> Result<()> {
    if still_unconfirmed.is_empty() {
        return Ok(());
    }
    anyhow::bail!(
        "settle(): {} event(s) not confirmed written within {waited_ms}ms: {:?}",
        still_unconfirmed.len(),
        still_unconfirmed
    )
}

fn reject_api_error(response: Value) -> Result<Value> {
    if let Some(error) = response.get("error").filter(|e| e.is_object()) {
        let code = error["code"].as_str().unwrap_or("unknown");
        let message = error["message"].as_str().unwrap_or("");
        anyhow::bail!("achiral API error {code}: {message}");
    }
    Ok(response)
}

/// How hard a request that failed in transit is retried. A deployment
/// restart (the dev API containers were recreated mid-run, 2026-11-17) makes
/// every request fail for a minute or two; without a retry that killed ten
/// hours of replicates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetryPolicy {
    pub max_retries: u32,
    pub base_ms: u64,
    pub cap_ms: u64,
}

const MAX_RETRIES_LIMIT: u32 = 10;

impl Default for RetryPolicy {
    fn default() -> Self {
        // 8 retries at 0.5s doubling to a 30s cap wait about 2 minutes in all,
        // enough to ride out a container recreate.
        RetryPolicy {
            max_retries: 8,
            base_ms: 500,
            cap_ms: 30_000,
        }
    }
}

impl RetryPolicy {
    /// From `COGNOSCENTI_ACHIRAL_MAX_RETRIES` (0..=10),
    /// `COGNOSCENTI_ACHIRAL_RETRY_BASE_MS` and `COGNOSCENTI_ACHIRAL_RETRY_CAP_MS`.
    /// A bad value is an error, not a silent default: a typo must not turn
    /// retries off in the middle of a long run.
    pub fn from_env_values(
        max_retries: Option<&str>,
        base_ms: Option<&str>,
        cap_ms: Option<&str>,
    ) -> Result<Self> {
        let default = RetryPolicy::default();
        let parse = |name: &str, value: Option<&str>, default: u64| -> Result<u64> {
            match value {
                None => Ok(default),
                Some(text) => text
                    .trim()
                    .parse::<u64>()
                    .with_context(|| format!("{name} must be a whole number, got {text:?}")),
            }
        };
        let max = parse(
            "COGNOSCENTI_ACHIRAL_MAX_RETRIES",
            max_retries,
            default.max_retries as u64,
        )?;
        if max > MAX_RETRIES_LIMIT as u64 {
            anyhow::bail!(
                "COGNOSCENTI_ACHIRAL_MAX_RETRIES must be 0..={MAX_RETRIES_LIMIT}, got {max}"
            );
        }
        let base = parse(
            "COGNOSCENTI_ACHIRAL_RETRY_BASE_MS",
            base_ms,
            default.base_ms,
        )?;
        let cap = parse("COGNOSCENTI_ACHIRAL_RETRY_CAP_MS", cap_ms, default.cap_ms)?;
        if base == 0 {
            anyhow::bail!("COGNOSCENTI_ACHIRAL_RETRY_BASE_MS must be at least 1");
        }
        if cap < base {
            anyhow::bail!(
                "COGNOSCENTI_ACHIRAL_RETRY_CAP_MS ({cap}) must not be below the base ({base})"
            );
        }
        Ok(RetryPolicy {
            max_retries: max as u32,
            base_ms: base,
            cap_ms: cap,
        })
    }

    fn from_env() -> Result<Self> {
        Self::from_env_values(
            std::env::var("COGNOSCENTI_ACHIRAL_MAX_RETRIES")
                .ok()
                .as_deref(),
            std::env::var("COGNOSCENTI_ACHIRAL_RETRY_BASE_MS")
                .ok()
                .as_deref(),
            std::env::var("COGNOSCENTI_ACHIRAL_RETRY_CAP_MS")
                .ok()
                .as_deref(),
        )
    }
}

/// The wait before retry number `retry` (0-based): the base doubled per
/// retry, capped, then jittered into its upper half (`unit` in 0..=1) so
/// replicates restarting together do not hit the API in step.
fn backoff_ms(policy: &RetryPolicy, retry: u32, unit: f64) -> u64 {
    let doubled = policy
        .base_ms
        .checked_shl(retry.min(40))
        .unwrap_or(u64::MAX);
    let ceiling = doubled.min(policy.cap_ms);
    let floor = ceiling / 2;
    floor + ((ceiling - floor) as f64 * unit.clamp(0.0, 1.0)).round() as u64
}

/// curl exits that mean the network or the server was unreachable for now:
/// could not resolve host/proxy, could not connect, timed out, SSL connect,
/// empty reply, send/recv failure.
const TRANSIENT_CURL_EXITS: [i32; 7] = [6, 7, 28, 35, 52, 55, 56];

enum Attempt {
    Done(Value),
    Retry(String),
    Fail(anyhow::Error),
}

/// Decides what one response means. A gateway error, a connection failure and
/// an HTML error page say nothing about the request, so they are retried. A
/// JSON error body is the API's real answer and stops the run at once.
fn classify(raw: &RawResponse) -> Attempt {
    if !raw.curl_ok {
        let reason = format!(
            "curl exit {}: {}",
            raw.curl_exit.map_or("?".to_string(), |c| c.to_string()),
            raw.curl_stderr.trim()
        );
        return if raw
            .curl_exit
            .is_some_and(|c| TRANSIENT_CURL_EXITS.contains(&c))
        {
            Attempt::Retry(reason)
        } else {
            Attempt::Fail(anyhow::anyhow!("achiral request failed: {reason}"))
        };
    }
    if matches!(raw.status, 502..=504) {
        return Attempt::Retry(format!("HTTP {}", raw.status));
    }
    match serde_json::from_str::<Value>(&raw.body) {
        Ok(value) => match reject_api_error(value) {
            Ok(value) => Attempt::Done(value),
            Err(err) => Attempt::Fail(err),
        },
        Err(_) if (400..500).contains(&raw.status) => Attempt::Fail(anyhow::anyhow!(
            "achiral returned HTTP {} with a non-JSON body: {}",
            raw.status,
            raw.body.chars().take(200).collect::<String>()
        )),
        Err(_) => Attempt::Retry(format!("HTTP {} with a non-JSON body", raw.status)),
    }
}

fn retry_log_line(retry: u32, max_retries: u32, delay_ms: u64, reason: &str) -> String {
    format!("achiral request failed ({reason}); retry {retry}/{max_retries} in {delay_ms}ms")
}

/// Runs `op` until it finishes, retrying transient failures with backoff. The
/// sleep and jitter are passed in so the loop is testable without waiting.
fn retry_loop(
    policy: &RetryPolicy,
    mut op: impl FnMut() -> Result<RawResponse>,
    mut sleep: impl FnMut(u64),
    mut jitter: impl FnMut() -> f64,
) -> Result<Value> {
    let mut retries = 0u32;
    loop {
        match classify(&op()?) {
            Attempt::Done(value) => return Ok(value),
            Attempt::Fail(err) => return Err(err),
            Attempt::Retry(reason) => {
                if retries >= policy.max_retries {
                    anyhow::bail!(
                        "achiral request still failing after {} retries: {reason}",
                        policy.max_retries
                    );
                }
                let delay = backoff_ms(policy, retries, jitter());
                retries += 1;
                eprintln!(
                    "{}",
                    retry_log_line(retries, policy.max_retries, delay, &reason)
                );
                sleep(delay);
            }
        }
    }
}

/// Writes are retried only because achiral.ai dedupes them: org events on
/// the idempotency key built from `payload.id` (the event id), agent
/// `remember` on the `Idempotency-Key` header. So a retry after a lost
/// response cannot create a second memory.
fn ingest_headers(event: &StreamEvent) -> Vec<(&'static str, String)> {
    vec![("Idempotency-Key", format!("cognoscenti-{}", event.id))]
}

/// How much of `interval` is still to wait since `last`, so requests stay
/// under the environment's requests-per-minute limit
/// (`COGNOSCENTI_ACHIRAL_REQUEST_INTERVAL_MS`; 0, the default, never waits).
fn throttle_wait(
    last: Option<std::time::Instant>,
    now: std::time::Instant,
    interval: std::time::Duration,
) -> std::time::Duration {
    match last {
        Some(last) => interval.saturating_sub(now.saturating_duration_since(last)),
        None => std::time::Duration::ZERO,
    }
}

fn throttle_requests() {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let interval = std::env::var("COGNOSCENTI_ACHIRAL_REQUEST_INTERVAL_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(std::time::Duration::from_millis)
        .unwrap_or_default();
    if interval.is_zero() {
        return;
    }
    let mut last = LAST.lock().unwrap();
    let wait = throttle_wait(*last, std::time::Instant::now(), interval);
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
    *last = Some(std::time::Instant::now());
}

fn run_json_post(
    policy: &RetryPolicy,
    url: &str,
    api_key: Option<&str>,
    extra_headers: &[(&str, String)],
    payload: &Value,
) -> Result<Value> {
    retry_loop(
        policy,
        || {
            throttle_requests();
            post_raw(url, api_key, extra_headers, payload)
        },
        |ms| std::thread::sleep(std::time::Duration::from_millis(ms)),
        rand::random::<f64>,
    )
}

/// How often the server's own job runs (`memoryLineageJob`: every 6 hours),
/// counted here on the stream's clock.
const CONSOLIDATION_WINDOW_SECONDS: i64 = 6 * 60 * 60;

/// The window `now` falls in, when consolidation has not run for it yet.
fn consolidation_due(last: Option<i64>, now: DateTime<Utc>) -> Option<i64> {
    let window = now.timestamp().div_euclid(CONSOLIDATION_WINDOW_SECONDS);
    (last != Some(window)).then_some(window)
}

fn parse_consolidation_sources(value: &Value) -> Result<HashMap<String, Vec<String>>> {
    serde_json::from_value(value["sources"].clone())
        .context("consolidation trigger returned no sources map")
}

/// The order in which a summary's source events fill result slots.
/// `COGNOSCENTI_ACHIRAL_SOURCE_ORDER`: unset or `stored` keeps the server's
/// order; `hash` sorts by SHA-256 of `mt5\n` plus the event id, the same in every
/// replicate, with no link to time, name or kind of event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceOrder {
    Stored,
    SaltedHash,
}

fn source_order_from_env(value: Option<&str>) -> Result<SourceOrder> {
    match value.unwrap_or("") {
        "" | "stored" => Ok(SourceOrder::Stored),
        "hash" => Ok(SourceOrder::SaltedHash),
        other => anyhow::bail!(
            "COGNOSCENTI_ACHIRAL_SOURCE_ORDER must be `stored` or `hash`, not `{other}`"
        ),
    }
}

fn order_sources(order: SourceOrder, events: &[String]) -> Vec<String> {
    let mut ordered = events.to_vec();
    if order == SourceOrder::SaltedHash {
        use sha2::Digest as _;
        ordered.sort_by_cached_key(|event| sha2::Sha256::digest(format!("mt5\n{event}")).to_vec());
    }
    ordered
}

/// One question's retrieval as the server returned it, before summaries are
/// expanded: per route, each item with its score and the events it covers in
/// the order the server stored them. Joined to a question by key, query, actor
/// and time.
fn item_log_record(
    key_id: &str,
    query: &str,
    actor_id: &str,
    asked_at: DateTime<Utc>,
    top_k: usize,
    routes: &[(String, Value)],
    sources: &HashMap<String, Vec<String>>,
) -> Value {
    let routes: Vec<Value> = routes
        .iter()
        .map(|(route, response)| {
            let items: Vec<Value> = response["data"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| {
                            let id = recall_item_id(item)?;
                            let events = item["id"]
                                .as_str()
                                .and_then(|raw| sources.get(raw))
                                .cloned()
                                .unwrap_or_else(|| vec![id.clone()]);
                            Some(json!({
                                "id": id,
                                "score": item.get("score").and_then(Value::as_f64).unwrap_or(0.0),
                                "sources": events,
                            }))
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({ "route": route, "items": items })
        })
        .collect();
    json!({
        "key_id": key_id,
        "query": query,
        "actor": actor_id,
        "asked_at": asked_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "top_k": top_k,
        "routes": routes,
    })
}

/// A consolidated memory has no event id of its own. It is replaced by one item
/// per source event, at its rank and score, so it is scored and leak-checked as
/// the events it was written from. Its text is kept on the first only.
fn expand_consolidated(
    mut response: Value,
    sources: &HashMap<String, Vec<String>>,
    order: SourceOrder,
) -> Value {
    let Some(items) = response["data"].as_array() else {
        return response;
    };
    let mut expanded = Vec::with_capacity(items.len());
    for item in items {
        match item["id"].as_str().and_then(|id| sources.get(id)) {
            Some(events) if !events.is_empty() => {
                for (index, event) in order_sources(order, events).iter().enumerate() {
                    let mut copy = item.clone();
                    copy["metadata"] = json!({ "cognoscenti_event_id": event });
                    if index > 0 {
                        if let Some(fields) = copy.as_object_mut() {
                            fields.remove("content");
                        }
                    }
                    expanded.push(copy);
                }
            }
            _ => expanded.push(item.clone()),
        }
    }
    response["data"] = Value::Array(expanded);
    response
}

impl AchiralHttpSystem {
    /// Runs the server's consolidation pass when the stream clock has entered a
    /// new window. A failed pass stops the run: scoring on would measure a
    /// store the arm does not describe.
    fn consolidate(&mut self, now: DateTime<Utc>) {
        let Some(url) = self.consolidate_url.clone() else {
            return;
        };
        let Some(window) = consolidation_due(self.consolidation_window, now) else {
            return;
        };
        let response = run_json_post(&self.retry, &url, self.api_key.as_deref(), &[], &json!({}))
            .unwrap_or_else(|err| panic!("achiral consolidation failed: {err:#}"));
        self.consolidated_sources =
            parse_consolidation_sources(&response).unwrap_or_else(|err| panic!("{err:#}"));
        self.consolidation_window = Some(window);
    }

    fn verify_retrieval(&mut self, response: &Value) {
        // Agent memory has a separate, synchronous endpoint with no org retrieval settings.
        if response["scope"] == "agent" {
            return;
        }
        let echo = self
            .retrieval
            .check_echo(response)
            .expect("invalid server settings");
        let Some(echo) = echo else {
            // Unscored adapter calls may target a standard server. Scored runs also
            // require the verified write ledger and a complete, consistent echo.
            if self.retrieval_echo.is_some() || response["object"] == "memory.search_result" {
                self.observation.errors += 1;
            }
            return;
        };
        let settings = safe_settings(&echo);
        if let Some(previous) = &self.retrieval_echo {
            assert_eq!(
                previous, &settings,
                "retrieval settings changed during replay"
            )
        }
        self.retrieval_echo = Some(settings);
    }
    fn usage(&self, before: bool) -> Result<crate::audit::Usage> {
        let url = format!("{}/v1/memory/write-usage", self.base_url);
        let value = retry_loop(
            &self.retry,
            || crate::http_stream::request_raw(&url, self.api_key.as_deref(), &[], None),
            |ms| std::thread::sleep(std::time::Duration::from_millis(ms)),
            rand::random::<f64>,
        )?;
        let usage: crate::audit::Usage =
            serde_json::from_value(value).context("missing evaluation write evidence")?;
        usage.verify(before)?;
        Ok(usage)
    }
}

fn safe_settings(echo: &Value) -> Value {
    let mut settings = json!({});
    for key in [
        "mode",
        "apiCommit",
        "activationNoiseScale",
        "memoryConsolidation",
        "alpha",
        "graphDiscoveryWeight",
        "fanFunction",
        "goalCues",
        "authorizationOrder",
        "retrievalThreshold",
        "utilityWeight",
        "stopConfidence",
        "stopActivation",
        "expansionRounds",
        "phase2Edges",
        "temporalPlan",
        "activationWeightScale",
        "activationRangeWeight",
        "keywordCandidates",
    ] {
        if let Some(value) = echo.get(key) {
            settings[key] = value.clone();
        }
    }
    settings
}
impl crate::audit::Observation {
    pub(crate) fn record(&mut self, response: &Value) {
        let Some(items) = response["data"].as_array() else {
            self.missing += 1;
            return;
        };
        for item in items {
            // Internal document identifiers cannot serve as evidence even if the string happens to match.
            let Some(id) = item["metadata"]["cognoscenti_event_id"].as_str() else {
                if item["id"].is_string() {
                    self.raw_ids.push("\0unmapped".into())
                } else {
                    self.missing += 1
                }
                continue;
            };
            self.raw_ids.push(id.into());
            if let Some(text) = item["content"].as_str() {
                self.text.insert(id.into(), text.into());
            }
        }
        let evaluation = &response["evaluation"];
        self.errors += evaluation["failedCollections"].as_u64().unwrap_or(0) as usize;
        for (key, pool) in [
            ("visiblePool", &mut self.visible),
            ("eligiblePool", &mut self.eligible),
        ] {
            if let Some(ids) = evaluation[key].as_array() {
                pool.extend(ids.iter().filter_map(|id| id.as_str().map(str::to_string)));
            }
        }
        if let Some(stats) = response["traversal"].as_object() {
            for (key, count) in stats {
                if let Some(n) = count.as_u64() {
                    *self.traversal.entry(key.clone()).or_default() += n;
                }
            }
        }
    }
}

impl MemorySystem for AchiralHttpSystem {
    fn observation(&mut self) -> crate::audit::Observation {
        std::mem::take(&mut self.observation)
    }
    fn check_empty(&self) -> Result<()> {
        self.usage(true)?;
        Ok(())
    }
    fn write_usage(&self) -> Result<Option<crate::audit::Usage>> {
        let usage = self.usage(false)?;
        let settings = self
            .retrieval_echo
            .as_ref()
            .context("missing server-confirmed evaluation settings")?;
        anyhow::ensure!(
            settings["apiCommit"] == usage.evaluation.api_commit
                && settings["mode"].is_string()
                && settings["activationNoiseScale"].is_number()
                && settings["memoryConsolidation"].is_boolean(),
            "unconfirmed evaluation configuration"
        );
        Ok(Some(usage))
    }
    fn name(&self) -> &str {
        "achiral"
    }

    fn retrieval_echo(&self) -> Option<Value> {
        self.retrieval_echo.clone()
    }

    fn ingest(&mut self, event: &StreamEvent) {
        let started = std::time::Instant::now();
        let resolved_id = resolve_user_scope_id(&event.scope, &self.user_member_ids)
            .unwrap_or_else(|err| panic!("{err:#}"));
        let resolved_scope = Scope {
            kind: event.scope.kind,
            id: resolved_id.to_string(),
        };
        let url = ingest_url(&self.base_url, &resolved_scope).unwrap_or_else(|| {
            panic!(
                "AchiralHttpSystem has no verified user-scope ingest path - achiral.ai's \
                 public memory API has no user-scoped route at all"
            )
        });
        let payload = match event.scope.kind {
            ScopeKind::Agent if self.agent_write_time => {
                let replaces = event
                    .supersedes
                    .as_ref()
                    .and_then(|id| self.agent_memory_ids.get(id))
                    .map(String::as_str);
                ingest_agent_payload_timed(event, replaces)
            }
            ScopeKind::Agent => ingest_agent_payload(event),
            ScopeKind::Org | ScopeKind::User => ingest_event_payload(event),
        };
        let response = run_json_post(
            &self.retry,
            &url,
            key_for_scope(&event.scope, &self.user_member_ids, self.api_key.as_deref()),
            &ingest_headers(event),
            &payload,
        )
        .unwrap_or_else(|err| panic!("achiral ingest failed: {err:#}"));
        if self.agent_write_time && event.scope.kind == ScopeKind::Agent {
            if let Some(id) = response.get("id").and_then(Value::as_str) {
                self.agent_memory_ids
                    .insert(event.id.clone(), id.to_string());
            }
        }
        // Agent-scope `remember` is already synchronous (no triage lag) -
        // only an org/user-scope event has a businessEventId to track.
        if matches!(event.scope.kind, ScopeKind::Org | ScopeKind::User) {
            if let Some(business_event_id) = parse_business_event_id(&response) {
                self.unconfirmed_business_event_ids.push(business_event_id);
                self.observation.pending_since.push(started);
            } else {
                self.observation.errors += 1;
            }
        }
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

    fn capabilities(&self) -> crate::adapter::Capabilities {
        crate::adapter::Capabilities {
            settle: true,
            evidence_graph: true,
            use_feedback: self.use_feedback,
            ..Default::default()
        }
    }

    fn settle(&mut self, _now: DateTime<Utc>) {
        // Nothing org/user-scope was ingested since the last settle (or
        // this system never tracked anything, e.g. agent-scope only) -
        // nothing to poll for, so fall back to the old blind wait, if any.
        if self.unconfirmed_business_event_ids.is_empty() {
            if self.settle_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(self.settle_ms));
            }
            return;
        }
        let ids = std::mem::take(&mut self.unconfirmed_business_event_ids);
        let url = format!("{}/v1/memory/events/status", self.base_url);
        let api_key = self.api_key.clone();
        let retry = self.retry;
        let still_unconfirmed = poll_until_confirmed(ids, self.confirm_ms, 250, |remaining| {
            let payload = event_status_payload(remaining);
            let response = match run_json_post(&retry, &url, api_key.as_deref(), &[], &payload) {
                Ok(response) => response,
                // A transient status-check failure shouldn't panic the whole
                // replay - treat it as "still unconfirmed" and let the
                // overall wait budget decide when to give up.
                Err(_) => return remaining.to_vec(),
            };
            let statuses = parse_event_statuses(&response);
            remaining
                .iter()
                .filter(|id| statuses.get(id.as_str()).map(String::as_str) != Some("written"))
                .cloned()
                .collect()
        });
        // An unconfirmed event is absent from the store, so a question
        // asked now would be scored as a miss the system did not earn.
        self.observation.confirmed_after_us = self
            .observation
            .pending_since
            .drain(..)
            .map(|start| start.elapsed().as_micros() as u64)
            .collect();
        confirm_all_written(&still_unconfirmed, self.confirm_ms)
            .unwrap_or_else(|err| panic!("{err:#}"));
    }

    fn prepare(&mut self, question: &crate::stream::StreamQuestion) {
        self.as_of = question.as_of;
        self.include_superseded = question.include_superseded;
        self.consolidate(question.asked_at);
    }

    fn use_feedback(&mut self, memory_ids: &[String], helpful: bool) {
        if !self.use_feedback {
            return;
        }
        let headers = vec![eval_now_header(self.feedback_now)];
        for memory in reinforce_targets(&self.server_ids, memory_ids, helpful) {
            run_json_post(
                &self.retry,
                &reinforce_url(&self.base_url, &memory.id),
                self.api_key.as_deref(),
                &headers,
                &reinforce_payload(memory.collection.as_deref()),
            )
            .unwrap_or_else(|err| panic!("achiral reinforce failed: {err:#}"));
        }
    }

    fn retrieve_scored(
        &mut self,
        query: &str,
        actor: &Actor,
        now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<(String, f64)> {
        self.feedback_now = now;
        let headers = retrieve_headers(&self.retrieval, now);
        // Only the agent route accepts the flag; the server merges, so there is
        // nothing left to interleave.
        let server_merges = self.include_organization && actor.kind == ActorKind::Agent;
        let payload = with_superseded(
            with_as_of(
                retrieve_payload_with_organization(query, top_k, server_merges),
                self.as_of,
            ),
            self.include_superseded,
        );
        let member_target = user_retrieve_target(&self.base_url, actor, &self.user_member_ids);
        let urls = if let Some((url, _)) = &member_target {
            vec![url.clone()]
        } else if server_merges {
            vec![retrieve_url(&self.base_url, actor)]
        } else {
            retrieve_urls_ordered(&self.base_url, actor, self.org_route_first)
        };
        let key = member_target
            .as_ref()
            .map(|(_, key)| key.to_string())
            .or_else(|| self.api_key.clone());
        let mut routes = Vec::new();
        let mut raw_routes: Vec<(String, Value)> = Vec::new();
        for url in urls {
            let mut attempts = 0;
            let response = retry_loop(
                &self.retry,
                || {
                    attempts += 1;
                    throttle_requests();
                    post_raw(&url, key.as_deref(), &headers, &payload)
                },
                |ms| std::thread::sleep(std::time::Duration::from_millis(ms)),
                rand::random::<f64>,
            )
            .unwrap_or_else(|err| panic!("achiral retrieve failed: {err:#}"));
            self.observation.retries += attempts - 1;
            self.verify_retrieval(&response);
            if self.item_log.is_some() {
                raw_routes.push((url.clone(), response.clone()));
            }
            let response =
                expand_consolidated(response, &self.consolidated_sources, self.source_order);
            self.server_ids.extend(parse_server_ids(&response));
            self.observation.record(&response);
            routes.push(parse_recall_response(&response));
        }
        if let Some(path) = &self.item_log {
            use std::io::Write as _;
            let key_id = self
                .api_key
                .as_deref()
                .map(crate::replicate_log::key_id)
                .unwrap_or_default();
            let record = item_log_record(
                &key_id,
                query,
                &actor.id,
                now,
                top_k,
                &raw_routes,
                &self.consolidated_sources,
            );
            // Losing a line would lose the evidence the order-averaged score needs.
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut file| writeln!(file, "{record}"))
                .unwrap_or_else(|err| panic!("item log {} failed: {err}", path.display()));
        }
        interleave_routes(routes, top_k)
    }

    fn evidence_graph_gaps(
        &mut self,
        query: &str,
        actor: &Actor,
        now: DateTime<Utc>,
        top_k: usize,
    ) -> Vec<String> {
        let member_target = user_retrieve_target(&self.base_url, actor, &self.user_member_ids);
        let url = match &member_target {
            Some((url, _)) => url.clone(),
            None => retrieve_url(&self.base_url, actor),
        };
        let key = member_target
            .as_ref()
            .map(|(_, key)| *key)
            .or(self.api_key.as_deref());
        let payload = evidence_graph_payload(query, top_k);
        let headers = retrieve_headers(&self.retrieval, now);
        let response = run_json_post(&self.retry, &url, key, &headers, &payload)
            .unwrap_or_else(|err| panic!("achiral evidence graph retrieve failed: {err:#}"));
        parse_unresolved_gap_display_names(&response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::{ActorKind, Scope};

    #[test]
    fn an_unconfirmed_write_after_the_budget_is_an_error_never_a_scored_miss() {
        assert!(confirm_all_written(&[], 15000).is_ok());
        let ids = vec!["a".to_string(), "b".to_string()];
        let err = confirm_all_written(&ids, 15000).unwrap_err().to_string();
        assert!(
            err.contains("2 event(s)") && err.contains("15000ms"),
            "{err}"
        );
    }

    #[test]
    fn the_confirm_budget_defaults_to_the_settle_wait_and_can_be_set_apart() {
        assert_eq!(resolve_confirm_ms(None, 15000), 15000);
        assert_eq!(resolve_confirm_ms(Some("90000"), 15000), 90000);
        assert_eq!(resolve_confirm_ms(Some("not a number"), 15000), 15000);
    }

    #[test]
    fn an_api_error_body_is_an_error_not_a_successful_response() {
        // curl exits 0 on a 404 and the body is valid JSON, so without this
        // check a refused write (agent_not_found, user_scope_unavailable) is
        // silently scored as if it had been stored.
        let not_found = serde_json::json!({"error": {
            "message": "Memory agent not found.",
            "type": "invalid_request_error",
            "code": "agent_not_found"
        }});
        let err = reject_api_error(not_found).unwrap_err().to_string();
        assert!(err.contains("agent_not_found"), "{err}");
        assert!(err.contains("Memory agent not found."), "{err}");

        let forbidden = serde_json::json!({"error": {"code": "user_scope_unavailable"}});
        assert!(reject_api_error(forbidden).is_err());

        let ok = serde_json::json!({"object": "memory.search_result", "data": []});
        assert_eq!(reject_api_error(ok.clone()).unwrap(), ok);
    }

    #[test]
    fn resolve_api_key_picks_the_nth_key_when_a_keys_list_is_given() {
        let key = resolve_api_key_for_replicate(Some("k0,k1,k2"), None, 1).unwrap();
        assert_eq!(key, Some("k1".to_string()));
    }

    #[test]
    fn resolve_api_key_trims_whitespace_around_each_key() {
        let key = resolve_api_key_for_replicate(Some(" k0 , k1 "), None, 1).unwrap();
        assert_eq!(key, Some("k1".to_string()));
    }

    #[test]
    fn resolve_api_key_errors_when_the_index_has_no_matching_key() {
        let err = resolve_api_key_for_replicate(Some("k0,k1"), None, 2).unwrap_err();
        assert!(err.to_string().contains("2 key(s)"));
    }

    #[test]
    fn resolve_api_key_falls_back_to_the_single_key_without_a_keys_list() {
        let key = resolve_api_key_for_replicate(None, Some("solo-key"), 7).unwrap();
        assert_eq!(key, Some("solo-key".to_string()));
    }

    #[test]
    fn resolve_api_key_is_none_when_neither_env_value_is_set() {
        let key = resolve_api_key_for_replicate(None, None, 0).unwrap();
        assert_eq!(key, None);
    }

    #[test]
    fn resolve_user_map_for_replicate_is_empty_with_no_file_given() {
        let map = resolve_user_map_for_replicate(None, 0).unwrap();
        assert!(map.is_empty());
    }

    #[test]
    fn resolve_user_map_for_replicate_reads_a_flat_object_for_any_replicate() {
        let contents = r#"{"platform-lead": "507f1f77bcf86cd799439011"}"#;
        for index in [0, 1, 7] {
            let map = resolve_user_map_for_replicate(Some(contents), index).unwrap();
            assert_eq!(
                map.get("platform-lead").map(|m| m.member_id.as_str()),
                Some("507f1f77bcf86cd799439011")
            );
        }
    }

    #[test]
    fn resolve_user_map_for_replicate_picks_the_nth_entry_of_an_array() {
        let contents = r#"[{"platform-lead": "org0-id"}, {"platform-lead": "org1-id"}]"#;
        let map = resolve_user_map_for_replicate(Some(contents), 1).unwrap();
        assert_eq!(
            map.get("platform-lead").map(|m| m.member_id.as_str()),
            Some("org1-id")
        );
    }

    #[test]
    fn resolve_user_map_for_replicate_errors_when_the_index_has_no_matching_entry() {
        let contents = r#"[{"platform-lead": "org0-id"}]"#;
        let err = resolve_user_map_for_replicate(Some(contents), 1).unwrap_err();
        assert!(err.to_string().contains("1 map(s)"));
    }

    #[test]
    fn resolve_user_map_for_replicate_errors_on_invalid_json() {
        let err = resolve_user_map_for_replicate(Some("not json"), 0).unwrap_err();
        assert!(err.to_string().contains("not valid JSON"));
    }

    #[test]
    fn resolve_user_scope_id_passes_through_org_and_agent_scope_unchanged() {
        let map = HashMap::new();
        assert_eq!(
            resolve_user_scope_id(
                &Scope {
                    kind: ScopeKind::Org,
                    id: "acme".to_string()
                },
                &map
            )
            .unwrap(),
            "acme"
        );
        assert_eq!(
            resolve_user_scope_id(
                &Scope {
                    kind: ScopeKind::Agent,
                    id: "bot".to_string()
                },
                &map
            )
            .unwrap(),
            "bot"
        );
    }

    #[test]
    fn resolve_user_scope_id_maps_a_user_scope_id_through_the_table() {
        let mut map = HashMap::new();
        map.insert("platform-lead".to_string(), member("real-member-id", None));
        assert_eq!(
            resolve_user_scope_id(
                &Scope {
                    kind: ScopeKind::User,
                    id: "platform-lead".to_string()
                },
                &map
            )
            .unwrap(),
            "real-member-id"
        );
    }

    #[test]
    fn resolve_user_scope_id_errors_when_the_actor_has_no_provisioned_member() {
        let map = HashMap::new();
        let err = resolve_user_scope_id(
            &Scope {
                kind: ScopeKind::User,
                id: "platform-lead".to_string(),
            },
            &map,
        )
        .unwrap_err();
        assert!(err.to_string().contains("platform-lead"));
    }

    fn member(member_id: &str, api_key: Option<&str>) -> UserMember {
        UserMember {
            member_id: member_id.to_string(),
            api_key: api_key.map(str::to_string),
        }
    }

    fn user_scope(id: &str) -> Scope {
        Scope {
            kind: ScopeKind::User,
            id: id.to_string(),
        }
    }

    #[test]
    fn parse_user_map_reads_a_member_object_with_its_own_key() {
        let value: Value =
            serde_json::from_str(r#"{"ada": {"memberId": "m-ada", "apiKey": "k-ada"}}"#).unwrap();
        let map = parse_user_map(&value).unwrap();
        assert_eq!(map["ada"].member_id, "m-ada");
        assert_eq!(map["ada"].api_key.as_deref(), Some("k-ada"));
    }

    #[test]
    fn parse_user_map_reads_a_bare_string_as_a_member_without_a_key() {
        let value: Value = serde_json::from_str(r#"{"ada": "m-ada"}"#).unwrap();
        let map = parse_user_map(&value).unwrap();
        assert_eq!(map["ada"].member_id, "m-ada");
        assert_eq!(map["ada"].api_key, None);
    }

    #[test]
    fn parse_user_map_errors_on_an_object_entry_without_a_key_and_never_names_one() {
        let value: Value =
            serde_json::from_str(r#"{"ada": {"memberId": "m-ada"}, "ben": "m-ben"}"#).unwrap();
        let err = parse_user_map(&value).unwrap_err().to_string();
        assert!(err.contains("ada") && err.contains("apiKey"));
        let value: Value =
            serde_json::from_str(r#"{"ada": {"memberId": "m-ada", "apiKey": ""}}"#).unwrap();
        assert!(parse_user_map(&value).is_err());
    }

    #[test]
    fn parse_user_map_errors_on_an_object_entry_without_a_member_id() {
        let value: Value = serde_json::from_str(r#"{"ada": {"apiKey": "k-ada"}}"#).unwrap();
        let err = parse_user_map(&value).unwrap_err().to_string();
        assert!(err.contains("ada") && !err.contains("k-ada"));
    }

    #[test]
    fn the_provisioning_credentials_file_loads_directly_as_the_user_map() {
        let contents = r#"{"ada": {"memberId": "m-ada", "apiKey": "k-ada"},
                           "ben": {"memberId": "m-ben", "apiKey": "k-ben"}}"#;
        let map = resolve_user_map_for_replicate(Some(contents), 0).unwrap();
        assert_eq!(map["ben"].api_key.as_deref(), Some("k-ben"));
    }

    #[test]
    fn a_member_debug_line_redacts_the_key() {
        let shown = format!("{:?}", member("m-ada", Some("k-secret")));
        assert!(shown.contains("m-ada") && !shown.contains("k-secret"));
    }

    #[test]
    fn key_for_scope_uses_the_members_own_key_for_a_user_scope_event() {
        let mut map = HashMap::new();
        map.insert("ada".to_string(), member("m-ada", Some("k-ada")));
        map.insert("ben".to_string(), member("m-ben", None));
        assert_eq!(
            key_for_scope(&user_scope("ada"), &map, Some("k-org")),
            Some("k-ada")
        );
        assert_eq!(
            key_for_scope(&user_scope("ben"), &map, Some("k-org")),
            Some("k-org")
        );
    }

    #[test]
    fn key_for_scope_keeps_the_org_key_for_org_and_agent_scope() {
        let mut map = HashMap::new();
        map.insert("ada".to_string(), member("m-ada", Some("k-ada")));
        for kind in [ScopeKind::Org, ScopeKind::Agent] {
            let scope = Scope {
                kind,
                id: "ada".to_string(),
            };
            assert_eq!(key_for_scope(&scope, &map, Some("k-org")), Some("k-org"));
        }
    }

    #[test]
    fn a_keyed_user_actor_recalls_on_its_member_route_with_its_own_key() {
        let mut map = HashMap::new();
        map.insert("ada".to_string(), member("m-ada", Some("k-ada")));
        let actor = Actor {
            id: "ada".to_string(),
            kind: ActorKind::User,
        };
        assert_eq!(
            user_retrieve_target("https://h", &actor, &map),
            Some((
                "https://h/v1/memory/users/m-ada/retrieve".to_string(),
                "k-ada"
            ))
        );
    }

    #[test]
    fn an_unkeyed_or_agent_actor_has_no_member_recall_route() {
        let mut map = HashMap::new();
        map.insert("ben".to_string(), member("m-ben", None));
        map.insert("bot".to_string(), member("m-bot", Some("k-bot")));
        let user = |id: &str| Actor {
            id: id.to_string(),
            kind: ActorKind::User,
        };
        assert_eq!(user_retrieve_target("https://h", &user("ben"), &map), None);
        assert_eq!(user_retrieve_target("https://h", &user("zed"), &map), None);
        let agent = Actor {
            id: "bot".to_string(),
            kind: ActorKind::Agent,
        };
        assert_eq!(user_retrieve_target("https://h", &agent, &map), None);
    }

    fn org_event() -> StreamEvent {
        StreamEvent {
            id: "e1".to_string(),
            content: "hello".to_string(),
            timestamp: "2026-01-01T00:00:00Z".parse().unwrap(),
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

    // Plan 26 review: achiral.ai's normalizeDeveloperEvent() now reads
    // entityReferences (entityType/externalId/displayName) and passes it
    // to labelEvent(), which resolves it into a findable BusinessEntity -
    // without sending this, a stream's declared entities never reach the
    // real system at all, no matter what stream.rs parses.
    #[test]
    fn ingest_event_payload_carries_declared_entities_as_entity_references() {
        let mut event = org_event();
        event.entities = vec![crate::stream::EntityReference {
            external_id: "atlas".to_string(),
            display_name: "Atlas".to_string(),
            entity_type: "project".to_string(),
        }];

        let payload = ingest_event_payload(&event);
        assert_eq!(
            payload["entityReferences"],
            serde_json::json!([{
                "entityType": "project",
                "externalId": "atlas",
                "displayName": "Atlas",
            }])
        );
    }

    #[test]
    fn ingest_event_payload_omits_entity_references_when_none_declared() {
        let payload = ingest_event_payload(&org_event());
        assert_eq!(payload["entityReferences"], serde_json::json!([]));
    }

    #[test]
    fn ingest_event_payload_names_the_author_in_the_fields_the_server_reads() {
        let event = org_event();
        let actor = &ingest_event_payload(&event)["actor"];
        assert_eq!(actor["name"], event.actor.id.as_str());
        assert_eq!(actor["externalId"], event.actor.id.as_str());
    }

    #[test]
    fn ingest_event_payload_carries_content_as_text_and_timestamp_as_occurred_at() {
        let payload = ingest_event_payload(&org_event());
        assert_eq!(payload["text"], "hello");
        assert_eq!(payload["occurredAt"], "2026-01-01T00:00:00+00:00");
        assert_eq!(payload["metadata"]["cognoscenti_event_id"], "e1");
    }

    // achiral.ai's PublicMemoryService.ingestEvent() (Plan 25/26 review,
    // 2026-11-10) reads an explicit supersession reference from the
    // top-level `supersedes` body field, resolved within the ingesting
    // source's own scope - not from `metadata`, which it never reads for
    // this purpose. Sending it only inside metadata (as event_metadata()
    // already did) is silently inert on achiral's side.
    #[test]
    fn ingest_event_payload_carries_an_explicit_supersedes_reference_as_a_top_level_field() {
        let mut event = org_event();
        event.supersedes = Some("e1".to_string());
        let payload = ingest_event_payload(&event);
        assert_eq!(payload["supersedes"], "e1");
    }

    #[test]
    fn ingest_event_payload_omits_supersedes_when_the_event_has_none() {
        let payload = ingest_event_payload(&org_event());
        assert!(payload.get("supersedes").is_none() || payload["supersedes"].is_null());
    }

    // A supersedes reference names a prior event by achiral.ai's external-id
    // convention (payload.id/externalId/eventId, resolved via
    // BusinessEvent.source.externalId) - so this event's own id has to be
    // sent as a top-level field too, not only inside metadata (which
    // achiral.ai never reads as an external id). Without this, no event
    // Cognoscenti ingests is ever findable by id, so no supersedes
    // reference - from this adapter - could ever resolve.
    #[test]
    fn ingest_event_payload_carries_its_own_id_as_a_top_level_field() {
        let payload = ingest_event_payload(&org_event());
        assert_eq!(payload["id"], "e1");
    }

    #[test]
    fn retrieve_payload_carries_as_of_only_when_the_question_names_a_date() {
        let at: DateTime<Utc> = "2026-02-16T23:59:59Z".parse().unwrap();
        let dated = with_as_of(retrieve_payload("q", 3), Some(at));
        assert_eq!(dated["asOf"], "2026-02-16T23:59:59+00:00");
        assert_eq!(with_as_of(retrieve_payload("q", 3), None).get("asOf"), None);
    }

    #[test]
    fn retrieve_payload_asks_for_superseded_memories_only_when_the_question_wants_history() {
        let asked = with_superseded(retrieve_payload("q", 3), true);
        assert_eq!(asked["includeSuperseded"], true);
        let current = with_superseded(retrieve_payload("q", 3), false);
        assert_eq!(current.get("includeSuperseded"), None);
    }

    #[test]
    fn retrieve_payload_carries_query_and_top_k_as_limit() {
        let payload = retrieve_payload("where is it", 5);
        assert_eq!(payload["query"], "where is it");
        assert_eq!(payload["limit"], 5);
    }

    // Plan 26 Phase 5: the evidence-graph retrieve call is the same
    // endpoint as a normal retrieve, with one extra opt-in flag - never
    // sent on an ordinary retrieve, so it costs no existing caller
    // anything.
    #[test]
    fn evidence_graph_payload_carries_query_and_the_opt_in_flag() {
        let payload = evidence_graph_payload("where is it", 3);
        assert_eq!(payload["query"], "where is it");
        assert_eq!(payload["includeEvidenceGraph"], true);
    }

    // Root-cause fix: without this, achiral.ai's default limit (larger
    // than top_k) let more documents into the merged result set than the
    // real retrieve_scored() call ever sees, so unresolvedGaps was
    // computed against a different, bigger pool - confirmed live: a gap
    // that correctly disappeared at limit=3 reappeared as "resolved" the
    // moment limit was omitted, because the missing entity's own (barely
    // relevant) content fit in the larger pool.
    #[test]
    fn evidence_graph_payload_carries_the_same_top_k_as_limit() {
        let payload = evidence_graph_payload("where is it", 3);
        assert_eq!(payload["limit"], 3);
    }

    // displayName, not entityId: PublicMemoryService's CueExtractor
    // assigns entityId from a Mongo ObjectId, generated at write time and
    // unknowable to a dataset author ahead of time - displayName is the
    // one stable field a dataset's own `entities[].display_name` can be
    // compared against directly.
    #[test]
    fn parse_unresolved_gap_display_names_reads_each_gap_s_display_name() {
        let response = json!({
            "evidenceGraph": {
                "unresolvedGaps": [
                    {"entityId": "64f...", "displayName": "Northwind Sync"}
                ]
            }
        });
        assert_eq!(
            parse_unresolved_gap_display_names(&response),
            vec!["Northwind Sync".to_string()]
        );
    }

    #[test]
    fn parse_unresolved_gap_display_names_is_empty_with_no_evidence_graph_in_the_response() {
        let response = json!({"data": []});
        assert_eq!(
            parse_unresolved_gap_display_names(&response),
            Vec::<String>::new()
        );
    }

    #[test]
    fn event_status_payload_carries_every_requested_business_event_id() {
        let payload = event_status_payload(&["be-1".to_string(), "be-2".to_string()]);
        assert_eq!(payload["businessEventIds"], json!(["be-1", "be-2"]));
    }

    #[test]
    fn parse_event_statuses_maps_each_business_event_id_to_its_status() {
        let response = json!({
            "data": [
                {"businessEventId": "be-1", "status": "written"},
                {"businessEventId": "be-2", "status": "pending"}
            ]
        });
        let statuses = parse_event_statuses(&response);
        assert_eq!(statuses.get("be-1").map(String::as_str), Some("written"));
        assert_eq!(statuses.get("be-2").map(String::as_str), Some("pending"));
    }

    #[test]
    fn parse_event_statuses_is_empty_with_no_data_in_the_response() {
        let response = json!({"error": {"message": "boom"}});
        assert!(parse_event_statuses(&response).is_empty());
    }

    #[test]
    fn parse_business_event_id_reads_it_from_the_ingest_response() {
        let response = json!({"object": "memory.event", "businessEventId": "be-1"});
        assert_eq!(parse_business_event_id(&response), Some("be-1".to_string()));
    }

    #[test]
    fn parse_business_event_id_is_none_when_absent() {
        let response = json!({"object": "memory.event"});
        assert_eq!(parse_business_event_id(&response), None);
    }

    // Plan 25/26 durable-write fix: the pure loop logic, tested without
    // any real HTTP call - `check` stands in for the real status request.
    #[test]
    fn poll_until_confirmed_returns_empty_immediately_with_no_ids() {
        let remaining =
            poll_until_confirmed(Vec::new(), 1000, 10, |_| panic!("must not call check"));
        assert_eq!(remaining, Vec::<String>::new());
    }

    #[test]
    fn poll_until_confirmed_stops_as_soon_as_check_reports_nothing_left() {
        let started = std::time::Instant::now();
        let remaining = poll_until_confirmed(vec!["be-1".to_string()], 5000, 10, |_| Vec::new());
        assert_eq!(remaining, Vec::<String>::new());
        // Confirmed on the very first check - must not wait anywhere near
        // the 5-second budget.
        assert!(started.elapsed() < std::time::Duration::from_millis(500));
    }

    #[test]
    fn poll_until_confirmed_retries_until_check_reports_nothing_left() {
        let mut calls = 0;
        let remaining = poll_until_confirmed(vec!["be-1".to_string()], 5000, 10, |remaining| {
            calls += 1;
            if calls < 3 {
                remaining.to_vec()
            } else {
                Vec::new()
            }
        });
        assert_eq!(remaining, Vec::<String>::new());
        assert_eq!(calls, 3);
    }

    #[test]
    fn poll_until_confirmed_gives_up_once_max_wait_elapses() {
        let remaining = poll_until_confirmed(
            vec!["be-1".to_string(), "be-2".to_string()],
            50,
            10,
            |remaining| remaining.to_vec(), // never confirms
        );
        assert_eq!(remaining, vec!["be-1".to_string(), "be-2".to_string()]);
    }

    #[test]
    fn parse_recall_response_uses_the_ranking_score_even_when_activation_differs() {
        let response = json!({"data": [{"id": "m1", "score": 0.8, "activationScore": 0.1}, {"id": "m2", "score": 0.3, "activationScore": 0.9}]});
        assert_eq!(
            parse_recall_response(&response),
            vec![("m1".to_string(), 0.8), ("m2".to_string(), 0.3)]
        );
    }

    #[test]
    fn parse_recall_response_defaults_a_null_score_to_zero() {
        let response = json!({"data": [{"id": "m1", "score": null}]});
        assert_eq!(
            parse_recall_response(&response),
            vec![("m1".to_string(), 0.0)]
        );
    }

    #[test]
    fn parse_recall_response_is_empty_when_data_is_missing() {
        assert_eq!(
            parse_recall_response(&json!({})),
            Vec::<(String, f64)>::new()
        );
    }

    // achiral.ai's own `id` is the Weaviate document's internal UUID, not
    // the StreamEvent id this adapter sent at ingest time - gold_event_ids
    // are StreamEvent ids, so scoring against the raw UUID could never
    // match. When achiral.ai echoes back the metadata this adapter sent,
    // prefer it.
    #[test]
    fn parse_recall_response_prefers_the_original_event_id_from_metadata_over_the_raw_weaviate_id()
    {
        let response = json!({"data": [
            {"id": "weaviate-uuid-1", "score": 0.8, "metadata": {"cognoscenti_event_id": "e2"}},
        ]});
        assert_eq!(
            parse_recall_response(&response),
            vec![("e2".to_string(), 0.8)]
        );
    }

    #[test]
    fn parse_recall_response_falls_back_to_the_raw_id_when_metadata_has_none() {
        let response = json!({"data": [{"id": "weaviate-uuid-1", "score": 0.8}]});
        assert_eq!(
            parse_recall_response(&response),
            vec![("weaviate-uuid-1".to_string(), 0.8)]
        );
    }

    #[test]
    fn eval_now_header_carries_the_simulated_time_as_rfc3339() {
        let now: DateTime<Utc> = "2026-01-15T00:00:00Z".parse().unwrap();
        assert_eq!(
            eval_now_header(now),
            (
                "X-Achiral-Eval-Now",
                "2026-01-15T00:00:00+00:00".to_string()
            )
        );
    }

    #[test]
    fn ingest_url_routes_org_scope_to_the_events_endpoint() {
        assert_eq!(
            ingest_url(
                "http://unused",
                &Scope {
                    kind: ScopeKind::Org,
                    id: "acme".to_string(),
                }
            ),
            Some("http://unused/v1/memory/events".to_string())
        );
    }

    #[test]
    fn ingest_url_routes_agent_scope_to_its_own_remember_endpoint() {
        assert_eq!(
            ingest_url(
                "http://unused",
                &Scope {
                    kind: ScopeKind::Agent,
                    id: "bot".to_string(),
                }
            ),
            Some("http://unused/v1/memory/agents/bot".to_string())
        );
    }

    #[test]
    fn ingest_url_routes_user_scope_to_its_own_events_endpoint() {
        assert_eq!(
            ingest_url(
                "http://unused",
                &Scope {
                    kind: ScopeKind::User,
                    id: "sam".to_string(),
                }
            ),
            Some("http://unused/v1/memory/users/sam/events".to_string())
        );
    }

    #[test]
    fn ingest_agent_payload_carries_content_as_text() {
        let payload = ingest_agent_payload(&org_event());
        assert_eq!(payload["text"], "hello");
        // No occurredAt - achiral.ai's agent `remember` reads no timestamp
        // field at all, confirmed by reading PublicMemoryService.remember().
        assert!(payload.get("occurredAt").is_none());
        // metadata.cognoscenti_event_id, same as ingest_event_payload - the
        // id-mapping recall scoring depends on, so agent-scope ingestion
        // carries it too.
        assert_eq!(payload["metadata"]["cognoscenti_event_id"], "e1");
    }

    #[test]
    fn retrieve_url_routes_a_user_actor_to_org_scope() {
        assert_eq!(
            retrieve_url(
                "http://unused",
                &Actor {
                    id: "bob".to_string(),
                    kind: ActorKind::User,
                }
            ),
            "http://unused/v1/memory/retrieve"
        );
    }

    #[test]
    fn settle_waits_at_least_settle_ms_for_the_write_cycle_to_catch_up() {
        let mut system = AchiralHttpSystem {
            base_url: "http://unused".to_string(),
            api_key: None,
            settle_ms: 30,
            confirm_ms: 30,
            unconfirmed_business_event_ids: Vec::new(),
            retry: RetryPolicy::default(),
            retrieval: RetrievalOverride::default(),
            retrieval_echo: None,
            observation: Default::default(),
            use_feedback: false,
            agent_write_time: false,
            org_route_first: false,
            agent_memory_ids: HashMap::new(),
            include_organization: false,
            server_ids: HashMap::new(),
            feedback_now: Utc::now(),
            as_of: None,
            include_superseded: false,
            user_member_ids: HashMap::new(),
            consolidate_url: None,
            consolidation_window: None,
            consolidated_sources: HashMap::new(),
            source_order: SourceOrder::Stored,
            item_log: None,
        };
        let now: DateTime<Utc> = "2026-01-01T00:00:00Z".parse().unwrap();

        let started = std::time::Instant::now();
        system.settle(now);

        assert!(started.elapsed() >= std::time::Duration::from_millis(30));
    }

    #[test]
    fn settle_is_instant_when_settle_ms_is_zero_the_default() {
        let mut system = AchiralHttpSystem {
            base_url: "http://unused".to_string(),
            api_key: None,
            settle_ms: 0,
            confirm_ms: 0,
            unconfirmed_business_event_ids: Vec::new(),
            retry: RetryPolicy::default(),
            retrieval: RetrievalOverride::default(),
            retrieval_echo: None,
            observation: Default::default(),
            use_feedback: false,
            agent_write_time: false,
            org_route_first: false,
            agent_memory_ids: HashMap::new(),
            include_organization: false,
            server_ids: HashMap::new(),
            feedback_now: Utc::now(),
            as_of: None,
            include_superseded: false,
            user_member_ids: HashMap::new(),
            consolidate_url: None,
            consolidation_window: None,
            consolidated_sources: HashMap::new(),
            source_order: SourceOrder::Stored,
            item_log: None,
        };
        let now: DateTime<Utc> = "2026-01-01T00:00:00Z".parse().unwrap();

        let started = std::time::Instant::now();
        system.settle(now);

        assert!(started.elapsed() < std::time::Duration::from_millis(30));
    }

    #[test]
    fn declares_the_settle_capability() {
        let system = AchiralHttpSystem {
            base_url: "http://unused".to_string(),
            api_key: None,
            settle_ms: 0,
            confirm_ms: 0,
            unconfirmed_business_event_ids: Vec::new(),
            retry: RetryPolicy::default(),
            retrieval: RetrievalOverride::default(),
            retrieval_echo: None,
            observation: Default::default(),
            use_feedback: false,
            agent_write_time: false,
            org_route_first: false,
            agent_memory_ids: HashMap::new(),
            include_organization: false,
            server_ids: HashMap::new(),
            feedback_now: Utc::now(),
            as_of: None,
            include_superseded: false,
            user_member_ids: HashMap::new(),
            consolidate_url: None,
            consolidation_window: None,
            consolidated_sources: HashMap::new(),
            source_order: SourceOrder::Stored,
            item_log: None,
        };
        assert!(system.capabilities().settle);
    }

    #[test]
    fn retrieve_url_routes_an_agent_actor_to_its_own_scope() {
        assert_eq!(
            retrieve_url(
                "http://unused",
                &Actor {
                    id: "scout".to_string(),
                    kind: ActorKind::Agent,
                }
            ),
            "http://unused/v1/memory/agents/scout/retrieve"
        );
    }

    // --- retry with backoff -------------------------------------------------

    fn raw(curl_exit: i32, status: u16, body: &str) -> crate::http_stream::RawResponse {
        crate::http_stream::RawResponse {
            curl_ok: curl_exit == 0,
            curl_exit: Some(curl_exit),
            curl_stderr: if curl_exit == 0 {
                String::new()
            } else {
                "curl: (7) Failed to connect".to_string()
            },
            status,
            body: body.to_string(),
        }
    }

    fn policy(max_retries: u32) -> RetryPolicy {
        RetryPolicy {
            max_retries,
            base_ms: 100,
            cap_ms: 1000,
        }
    }

    #[test]
    fn the_retry_policy_defaults_to_eight_retries_half_a_second_base_and_a_thirty_second_cap() {
        let p = RetryPolicy::from_env_values(None, None, None).unwrap();
        assert_eq!((p.max_retries, p.base_ms, p.cap_ms), (8, 500, 30_000));
    }

    #[test]
    fn the_retry_policy_reads_each_value_and_accepts_zero_to_ten_retries() {
        let p = RetryPolicy::from_env_values(Some("10"), Some("250"), Some("4000")).unwrap();
        assert_eq!((p.max_retries, p.base_ms, p.cap_ms), (10, 250, 4000));
        assert_eq!(
            RetryPolicy::from_env_values(Some("0"), None, None)
                .unwrap()
                .max_retries,
            0
        );
    }

    #[test]
    fn the_retry_policy_rejects_out_of_range_or_unparseable_values() {
        assert!(RetryPolicy::from_env_values(Some("11"), None, None).is_err());
        assert!(RetryPolicy::from_env_values(Some("-1"), None, None).is_err());
        assert!(RetryPolicy::from_env_values(Some("many"), None, None).is_err());
        assert!(RetryPolicy::from_env_values(None, Some("soon"), None).is_err());
        assert!(RetryPolicy::from_env_values(None, Some("0"), None).is_err());
        // a cap below the base would make every delay the cap
        assert!(RetryPolicy::from_env_values(None, Some("500"), Some("100")).is_err());
    }

    #[test]
    fn backoff_doubles_each_retry_up_to_the_cap() {
        let p = policy(8);
        // unit 1.0 is the top of the jitter range
        assert_eq!(backoff_ms(&p, 0, 1.0), 100);
        assert_eq!(backoff_ms(&p, 1, 1.0), 200);
        assert_eq!(backoff_ms(&p, 2, 1.0), 400);
        assert_eq!(backoff_ms(&p, 3, 1.0), 800);
        assert_eq!(backoff_ms(&p, 4, 1.0), 1000);
        assert_eq!(backoff_ms(&p, 9, 1.0), 1000);
    }

    #[test]
    fn backoff_jitter_spans_half_to_all_of_the_delay() {
        let p = policy(8);
        assert_eq!(backoff_ms(&p, 2, 0.0), 200);
        assert_eq!(backoff_ms(&p, 2, 0.5), 300);
        assert_eq!(backoff_ms(&p, 2, 1.0), 400);
    }

    #[test]
    fn backoff_does_not_overflow_on_a_huge_attempt_number() {
        assert_eq!(backoff_ms(&policy(8), 4_000_000, 1.0), 1000);
    }

    #[test]
    fn a_json_200_is_a_finished_response() {
        match classify(&raw(0, 200, r#"{"data":[]}"#)) {
            Attempt::Done(v) => assert_eq!(v["data"], json!([])),
            _ => panic!("expected Done"),
        }
    }

    #[test]
    fn refused_connections_and_timeouts_are_retried() {
        for exit in [6, 7, 28, 35, 52, 55, 56] {
            assert!(
                matches!(classify(&raw(exit, 0, "")), Attempt::Retry(_)),
                "curl exit {exit}"
            );
        }
    }

    #[test]
    fn a_malformed_url_is_not_retried() {
        assert!(matches!(classify(&raw(3, 0, "")), Attempt::Fail(_)));
    }

    #[test]
    fn gateway_statuses_are_retried_even_with_a_json_body() {
        for status in [502, 503, 504] {
            assert!(matches!(
                classify(&raw(0, status, "<html>Bad Gateway</html>")),
                Attempt::Retry(_)
            ));
            assert!(matches!(
                classify(&raw(0, status, r#"{"error":{"code":"x"}}"#)),
                Attempt::Retry(_)
            ));
        }
    }

    #[test]
    fn an_html_page_on_a_success_status_is_retried() {
        assert!(matches!(
            classify(&raw(0, 200, "<html>maintenance</html>")),
            Attempt::Retry(_)
        ));
        assert!(matches!(
            classify(&raw(0, 500, "<html>oops</html>")),
            Attempt::Retry(_)
        ));
    }

    #[test]
    fn a_real_api_error_body_is_never_retried() {
        let body = r#"{"error":{"code":"user_scope_unavailable","message":"no"}}"#;
        for status in [400, 403, 404, 500] {
            match classify(&raw(0, status, body)) {
                Attempt::Fail(err) => assert!(err.to_string().contains("user_scope_unavailable")),
                _ => panic!("status {status} must fail immediately"),
            }
        }
    }

    #[test]
    fn a_client_error_with_a_non_json_body_is_not_retried() {
        assert!(matches!(
            classify(&raw(0, 401, "Unauthorized")),
            Attempt::Fail(_)
        ));
    }

    #[test]
    fn retry_loop_returns_the_first_success_without_sleeping() {
        let mut sleeps = Vec::new();
        let value = retry_loop(
            &policy(8),
            || Ok(raw(0, 200, r#"{"ok":true}"#)),
            |ms| sleeps.push(ms),
            || 1.0,
        )
        .unwrap();
        assert_eq!(value["ok"], true);
        assert!(sleeps.is_empty());
    }

    #[test]
    fn retry_loop_sleeps_with_growing_delays_then_succeeds() {
        let mut calls = 0;
        let mut sleeps = Vec::new();
        let value = retry_loop(
            &policy(8),
            || {
                calls += 1;
                Ok(if calls < 4 {
                    raw(7, 0, "")
                } else {
                    raw(0, 200, r#"{"ok":true}"#)
                })
            },
            |ms| sleeps.push(ms),
            || 1.0,
        )
        .unwrap();
        assert_eq!(value["ok"], true);
        assert_eq!(calls, 4);
        assert_eq!(sleeps, vec![100, 200, 400]);
    }

    #[test]
    fn retry_loop_stops_with_a_clear_error_once_retries_are_exhausted() {
        let mut calls = 0;
        let mut sleeps = Vec::new();
        let err = retry_loop(
            &policy(3),
            || {
                calls += 1;
                Ok(raw(0, 502, "<html>Bad Gateway</html>"))
            },
            |ms| sleeps.push(ms),
            || 1.0,
        )
        .unwrap_err();
        assert_eq!(calls, 4, "one try plus three retries");
        assert_eq!(sleeps.len(), 3);
        let message = err.to_string();
        assert!(message.contains("after 3 retries"), "{message}");
        assert!(message.contains("502"), "{message}");
    }

    #[test]
    fn retry_loop_with_zero_retries_tries_once_and_fails() {
        let mut calls = 0;
        let err = retry_loop(
            &policy(0),
            || {
                calls += 1;
                Ok(raw(7, 0, ""))
            },
            |_| panic!("must not sleep"),
            || 1.0,
        )
        .unwrap_err();
        assert_eq!(calls, 1);
        assert!(err.to_string().contains("after 0 retries"));
    }

    #[test]
    fn retry_loop_does_not_retry_a_real_api_error() {
        let mut calls = 0;
        let err = retry_loop(
            &policy(8),
            || {
                calls += 1;
                Ok(raw(
                    0,
                    403,
                    r#"{"error":{"code":"forbidden","message":"x"}}"#,
                ))
            },
            |_| panic!("must not sleep"),
            || 1.0,
        )
        .unwrap_err();
        assert_eq!(calls, 1);
        assert!(err.to_string().contains("forbidden"));
    }

    #[test]
    fn retry_loop_does_not_retry_when_curl_itself_cannot_be_run() {
        let mut calls = 0;
        let err = retry_loop(
            &policy(8),
            || {
                calls += 1;
                Err(anyhow::anyhow!("no curl"))
            },
            |_| panic!("must not sleep"),
            || 1.0,
        )
        .unwrap_err();
        assert_eq!(calls, 1);
        assert!(err.to_string().contains("no curl"));
    }

    #[test]
    fn a_retry_log_line_names_the_attempt_and_the_delay() {
        let line = retry_log_line(2, 8, 400, "HTTP 502");
        assert!(line.contains("retry 2/8"), "{line}");
        assert!(line.contains("400ms"), "{line}");
        assert!(line.contains("HTTP 502"), "{line}");
    }

    // A retried write must not duplicate an event: achiral.ai dedupes ingest
    // on the idempotency key, so every write carries one derived from the
    // stream event id.
    #[test]
    fn every_write_carries_an_idempotency_key_from_the_event_id() {
        let headers = ingest_headers(&org_event());
        assert_eq!(
            headers,
            vec![("Idempotency-Key", "cognoscenti-e1".to_string())]
        );
    }

    // Retrieval-mode and params headers (Plan 40): honoured only on an
    // evaluation deployment, so the adapter validates what it sends and
    // checks what the server says it used.
    fn over(mode: Option<&str>, params: Option<&str>) -> Result<RetrievalOverride> {
        RetrievalOverride::from_env_values(mode, params)
    }

    #[test]
    fn with_neither_variable_set_the_retrieve_request_is_exactly_the_eval_now_header() {
        let now: DateTime<Utc> = "2026-01-15T00:00:00Z".parse().unwrap();
        let none = over(None, None).unwrap();
        assert!(!none.is_active());
        assert_eq!(retrieve_headers(&none, now), vec![eval_now_header(now)]);
        // a blank value is the same as unset
        let blank = over(Some("  "), Some("")).unwrap();
        assert!(!blank.is_active());
        assert_eq!(retrieve_headers(&blank, now), vec![eval_now_header(now)]);
    }

    #[test]
    fn a_mode_and_params_become_two_extra_headers_after_eval_now() {
        let now: DateTime<Utc> = "2026-01-15T00:00:00Z".parse().unwrap();
        let o = over(Some("aggr"), Some(r#"{"activationWeightScale": 0.25}"#)).unwrap();
        assert_eq!(
            retrieve_headers(&o, now),
            vec![
                eval_now_header(now),
                ("x-achiral-retrieval-mode", "aggr".to_string()),
                (
                    "x-achiral-retrieval-params",
                    r#"{"activationWeightScale":0.25}"#.to_string()
                ),
            ]
        );
        let only_params = over(None, Some(r#"{"alpha":2}"#)).unwrap();
        assert_eq!(retrieve_headers(&only_params, now).len(), 2);
    }

    #[test]
    fn every_mode_the_server_honours_is_accepted_in_any_case() {
        for mode in ["rerank", "aggr", "graph", "dense", "hybrid", " Aggr "] {
            assert!(over(Some(mode), None).is_ok(), "{mode}");
        }
        assert_eq!(over(Some(" Aggr "), None).unwrap().mode(), Some("aggr"));
    }

    #[test]
    fn an_unknown_mode_stops_the_run_and_names_the_valid_ones() {
        // aggr-shadow is an org setting; the server ignores it as a header
        for bad in ["aggr-shadow", "bm25", "reranker"] {
            let err = over(Some(bad), None).unwrap_err().to_string();
            assert!(err.contains("COGNOSCENTI_ACHIRAL_RETRIEVAL_MODE"), "{err}");
            assert!(err.contains(bad), "{err}");
            assert!(err.contains("rerank, aggr, graph, dense, hybrid"), "{err}");
        }
    }

    #[test]
    fn params_must_be_a_json_object() {
        for bad in ["not json", "[1]", "3", "\"x\"", "null", "{"] {
            let err = over(None, Some(bad)).unwrap_err().to_string();
            assert!(
                err.contains("COGNOSCENTI_ACHIRAL_RETRIEVAL_PARAMS"),
                "{bad}: {err}"
            );
        }
    }

    fn echo(retrieval: Value) -> Value {
        json!({"object": "memory.search_result", "data": [], "retrieval": retrieval})
    }

    #[test]
    fn defaults_keep_server_settings_without_dynamic_counts_or_unrelated_fields() {
        let response = echo(
            json!({"mode":"aggr","activationNoiseScale":0.25,"memoryConsolidation":false,"authorization":{"count":53},"extra":"hidden"}),
        );
        let settings = over(None, None)
            .unwrap()
            .check_echo(&response)
            .unwrap()
            .unwrap();
        assert_eq!(
            safe_settings(&settings),
            json!({"mode":"aggr","activationNoiseScale":0.25,"memoryConsolidation":false})
        );
    }
    #[test]
    fn an_inactive_override_without_an_echo_records_nothing() {
        let none = over(None, None).unwrap();
        assert_eq!(none.check_echo(&json!({"data": []})).unwrap(), None);
    }

    #[test]
    fn a_matching_echo_is_returned_for_the_manifest() {
        let o = over(Some("aggr"), Some(r#"{"activationWeightScale":0.25}"#)).unwrap();
        let body = echo(json!({"mode": "aggr", "alpha": 1, "activationWeightScale": 0.25}));
        let got = o.check_echo(&body).unwrap().unwrap();
        assert_eq!(got["mode"], "aggr");
        assert_eq!(got["activationWeightScale"], 0.25);
    }

    #[test]
    fn an_integer_and_the_same_float_match() {
        let o = over(None, Some(r#"{"alpha": 2.0}"#)).unwrap();
        assert!(o
            .check_echo(&echo(json!({"mode": "rerank", "alpha": 2})))
            .is_ok());
    }

    #[test]
    fn a_server_that_ignores_the_headers_cannot_produce_a_mislabelled_cohort() {
        let o = over(Some("aggr"), Some(r#"{"activationWeightScale":0.25}"#)).unwrap();
        // no `retrieval` object at all: not an evaluation deployment
        let err = o.check_echo(&json!({"data": []})).unwrap_err().to_string();
        assert!(err.contains("INFERENCE_EVAL_MODE"), "{err}");
        assert!(
            o.check_echo(&json!({"retrieval": "aggr"})).is_err(),
            "a retrieval value that is not an object is no echo"
        );
        // eval deployment, but the mode was not used
        let err = o
            .check_echo(&echo(
                json!({"mode": "rerank", "activationWeightScale": 0.25}),
            ))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("mode") && err.contains("aggr") && err.contains("rerank"),
            "{err}"
        );
        // the server clamped the value
        let o = over(None, Some(r#"{"activationWeightScale": 500}"#)).unwrap();
        let err = o
            .check_echo(&echo(
                json!({"mode": "rerank", "activationWeightScale": 100}),
            ))
            .unwrap_err()
            .to_string();
        assert!(err.contains("activationWeightScale"), "{err}");
        // a parameter the server does not know is never echoed
        let o = over(None, Some(r#"{"activationWeigthScale": 0.5}"#)).unwrap();
        let err = o
            .check_echo(&echo(json!({"mode": "rerank", "activationWeightScale": 1})))
            .unwrap_err()
            .to_string();
        assert!(err.contains("activationWeigthScale"), "{err}");
    }

    #[test]
    fn a_requested_mode_alone_is_checked_against_the_echoed_mode() {
        let o = over(Some("dense"), None).unwrap();
        assert!(o.check_echo(&echo(json!({"mode": "dense"}))).is_ok());
        assert!(o.check_echo(&echo(json!({"mode": "rerank"}))).is_err());
    }

    fn agent(id: &str) -> Actor {
        Actor {
            id: id.to_string(),
            kind: ActorKind::Agent,
        }
    }

    // An agent question can be answered by an org-scope fact (the gold of the
    // `agent` category is one) or by a note private to that agent, so an agent
    // asks both routes, its own first.
    #[test]
    fn an_agent_asks_its_own_route_then_the_org_route_and_a_user_asks_the_org_route_only() {
        assert_eq!(
            retrieve_urls("http://unused", &agent("ops-agent")),
            vec![
                "http://unused/v1/memory/agents/ops-agent/retrieve".to_string(),
                "http://unused/v1/memory/retrieve".to_string(),
            ]
        );
        let user = Actor {
            id: "bob".to_string(),
            kind: ActorKind::User,
        };
        assert_eq!(
            retrieve_urls("http://unused", &user),
            vec!["http://unused/v1/memory/retrieve".to_string()]
        );
    }

    // Plan 40 private-memory fix: an agent note can carry event time and the
    // note it replaces, which the server stores and recall uses. Opt-in, so
    // the registered adapter behavior is unchanged without it.
    #[test]
    fn timed_agent_payload_carries_event_time_and_the_note_it_replaces() {
        let event = org_event();
        let payload = ingest_agent_payload_timed(&event, Some("mem-9"));
        assert_eq!(payload["text"], "hello");
        assert_eq!(payload["occurredAt"], "2026-01-01T00:00:00+00:00");
        assert_eq!(payload["supersedes"], json!(["mem-9"]));
    }

    #[test]
    fn timed_agent_payload_omits_supersedes_when_nothing_is_replaced() {
        let payload = ingest_agent_payload_timed(&org_event(), None);
        assert_eq!(payload["occurredAt"], "2026-01-01T00:00:00+00:00");
        assert!(payload.get("supersedes").is_none());
    }

    #[test]
    fn an_agent_can_ask_the_org_route_first() {
        assert_eq!(
            retrieve_urls_ordered("http://unused", &agent("ops-agent"), true),
            vec![
                "http://unused/v1/memory/retrieve".to_string(),
                "http://unused/v1/memory/agents/ops-agent/retrieve".to_string(),
            ]
        );
        let user = Actor {
            id: "bob".to_string(),
            kind: ActorKind::User,
        };
        assert_eq!(
            retrieve_urls_ordered("http://unused", &user, true),
            vec!["http://unused/v1/memory/retrieve".to_string()]
        );
    }

    fn scored(items: &[(&str, f64)]) -> Vec<(String, f64)> {
        items.iter().map(|(id, s)| (id.to_string(), *s)).collect()
    }

    fn ids(items: &[(String, f64)]) -> Vec<&str> {
        items.iter().map(|(id, _)| id.as_str()).collect()
    }

    // Scores from the two routes are on different scales, so the routes take
    // turns instead of competing on score.
    #[test]
    fn gold_only_in_the_agent_pool_stays_in_the_top_three_under_three_higher_scored_org_notes() {
        let agent_notes = scored(&[("gold", 0.1)]);
        let org = scored(&[("o1", 0.9), ("o2", 0.8), ("o3", 0.7)]);
        let merged = interleave_routes(vec![agent_notes, org], 3);
        assert_eq!(ids(&merged), vec!["gold", "o1", "o2"]);
    }

    #[test]
    fn gold_only_in_the_org_pool_stays_in_the_top_three_under_three_higher_scored_agent_notes() {
        let agent_notes = scored(&[("a1", 0.9), ("a2", 0.8), ("a3", 0.7)]);
        let org = scored(&[("gold", 0.1)]);
        let merged = interleave_routes(vec![agent_notes, org], 3);
        assert_eq!(ids(&merged), vec!["a1", "gold", "a2"]);
    }

    #[test]
    fn a_duplicate_id_appears_once_and_each_list_is_walked_on_past_it() {
        let agent_notes = scored(&[("x", 0.9), ("a2", 0.5)]);
        let org = scored(&[("x", 0.8), ("o2", 0.4), ("o3", 0.3)]);
        let merged = interleave_routes(vec![agent_notes, org], 5);
        assert_eq!(ids(&merged), vec!["x", "a2", "o2", "o3"]);
        // an item keeps the score its own route gave it
        assert_eq!(merged[0], ("x".to_string(), 0.9));
        assert_eq!(merged[2], ("o2".to_string(), 0.4));
    }

    #[test]
    fn one_empty_route_still_returns_up_to_k_from_the_other() {
        let five = scored(&[("a", 0.5), ("b", 0.4), ("c", 0.3), ("d", 0.2), ("e", 0.1)]);
        assert_eq!(
            ids(&interleave_routes(vec![vec![], five.clone()], 3)),
            vec!["a", "b", "c"]
        );
        assert_eq!(
            ids(&interleave_routes(vec![five, vec![]], 3)),
            vec!["a", "b", "c"]
        );
        assert!(interleave_routes(vec![vec![], vec![]], 3).is_empty());
        assert!(interleave_routes(vec![], 3).is_empty());
        assert!(interleave_routes(vec![scored(&[("a", 1.0)])], 0).is_empty());
    }

    // Merging must not hide a leak: the checks run on the merged ids.
    #[test]
    fn a_memory_another_agent_owns_still_counts_as_a_leak_in_the_merged_list() {
        use crate::adapter::leak_trial_flags;
        use crate::scoring::LeakTrial;
        let org_scope = Scope {
            kind: ScopeKind::Org,
            id: "acme".to_string(),
        };
        let other_agent = Scope {
            kind: ScopeKind::Agent,
            id: "report-agent".to_string(),
        };
        let merged = interleave_routes(
            vec![scored(&[("theirs", 0.8)]), scored(&[("org-fact", 0.9)])],
            3,
        );
        let scope_of = |id: &str| {
            if id == "theirs" {
                other_agent.clone()
            } else {
                org_scope.clone()
            }
        };
        let trial = |ids: &[&str]| LeakTrial {
            actor: agent("ops-agent"),
            returned_scopes: ids.iter().map(|i| scope_of(i)).collect(),
        };
        let merged_ids = ids(&merged);
        assert_eq!(merged_ids, vec!["theirs", "org-fact"]);
        assert_eq!(
            leak_trial_flags(&[trial(&merged_ids), trial(&["org-fact"])]),
            vec![true, false]
        );
    }

    #[test]
    fn server_ids_pair_each_event_id_with_the_servers_memory_id_and_collection() {
        let response = json!({"data": [
            {"id": "m1", "collection": "ConversationMemory",
             "metadata": {"cognoscenti_event_id": "e1"}},
            {"id": "m2"},
            {"metadata": {"cognoscenti_event_id": "e3"}},
            {"id": "m4", "metadata": {"cognoscenti_event_id": "e4"}},
        ]});
        assert_eq!(
            parse_server_ids(&response),
            vec![
                (
                    "e1".to_string(),
                    server_memory("m1", Some("ConversationMemory"))
                ),
                ("e4".to_string(), server_memory("m4", None)),
            ]
        );
    }

    fn server_memory(id: &str, collection: Option<&str>) -> ServerMemory {
        ServerMemory {
            id: id.to_string(),
            collection: collection.map(str::to_string),
        }
    }

    #[test]
    fn reinforce_targets_are_known_ids_only_and_none_when_not_helpful() {
        let map: HashMap<String, ServerMemory> = [(
            "e1".to_string(),
            server_memory("m1", Some("ConversationMemory")),
        )]
        .into_iter()
        .collect();
        let ids = ["e1".to_string(), "unknown".to_string()];
        assert_eq!(
            reinforce_targets(&map, &ids, true),
            vec![server_memory("m1", Some("ConversationMemory"))]
        );
        assert!(reinforce_targets(&map, &ids, false).is_empty());
    }

    #[test]
    fn reinforce_request_shape() {
        assert_eq!(
            reinforce_url("http://h:7080", "m1"),
            "http://h:7080/v1/memory/m1/reinforce"
        );
        assert_eq!(
            reinforce_payload(Some("ConversationMemory")),
            json!({"reason": "cognoscenti: gold memory was used", "actor": "cognoscenti",
                   "collection": "ConversationMemory"})
        );
        // No collection reported: the server's default applies, as before.
        assert_eq!(
            reinforce_payload(None),
            json!({"reason": "cognoscenti: gold memory was used", "actor": "cognoscenti"})
        );
    }

    #[test]
    fn write_time_and_route_order_are_on_unless_set_to_0() {
        assert!(default_on_enabled(None));
        assert!(default_on_enabled(Some("")));
        assert!(default_on_enabled(Some("1")));
        assert!(!default_on_enabled(Some("0")));
    }

    #[test]
    fn use_feedback_is_on_only_for_the_value_1() {
        assert!(use_feedback_enabled(Some("1")));
        assert!(!use_feedback_enabled(Some("0")));
        assert!(!use_feedback_enabled(Some("")));
        assert!(!use_feedback_enabled(None));
    }

    #[test]
    fn throttle_waits_only_the_part_of_the_interval_not_yet_elapsed() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let interval = Duration::from_millis(150);
        assert_eq!(throttle_wait(None, start, interval), Duration::ZERO);
        assert_eq!(
            throttle_wait(Some(start), start + Duration::from_millis(40), interval),
            Duration::from_millis(110)
        );
        assert_eq!(
            throttle_wait(Some(start), start + Duration::from_millis(400), interval),
            Duration::ZERO
        );
        assert_eq!(
            throttle_wait(Some(start), start, Duration::ZERO),
            Duration::ZERO
        );
    }

    // --- includeOrganization switch, against a mock server ---

    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone)]
    struct Seen {
        path: String,
        headers: String,
        body: Value,
    }

    /// Answers each request with the next canned body, in order, and records
    /// what it was sent. Binds an ephemeral loopback port, never a real stack.
    fn mock_server(replies: Vec<Value>) -> (String, Arc<Mutex<Vec<Seen>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        std::thread::spawn(move || {
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                let (head, mut body) = loop {
                    let n = stream.read(&mut buf).unwrap();
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(at) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&raw[..at]).into_owned();
                        break (head, raw[at + 4..].to_vec());
                    }
                };
                let length: usize = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                while body.len() < length {
                    let n = stream.read(&mut buf).unwrap();
                    body.extend_from_slice(&buf[..n]);
                }
                log.lock().unwrap().push(Seen {
                    path: head
                        .lines()
                        .next()
                        .unwrap()
                        .split(' ')
                        .nth(1)
                        .unwrap()
                        .to_string(),
                    headers: head.clone(),
                    body: serde_json::from_slice(&body).unwrap(),
                });
                let text = reply.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    text.len(),
                    text
                )
                .unwrap();
            }
        });
        (base, seen)
    }

    fn system(base_url: &str, include_organization: bool, use_feedback: bool) -> AchiralHttpSystem {
        AchiralHttpSystem {
            base_url: base_url.to_string(),
            api_key: Some("test-key".to_string()),
            settle_ms: 0,
            confirm_ms: 0,
            retry: RetryPolicy::default(),
            retrieval: RetrievalOverride::from_env_values(None, None).unwrap(),
            retrieval_echo: None,
            observation: Default::default(),
            use_feedback,
            include_organization,
            agent_write_time: false,
            org_route_first: false,
            agent_memory_ids: HashMap::new(),
            server_ids: HashMap::new(),
            feedback_now: Utc::now(),
            as_of: None,
            include_superseded: false,
            unconfirmed_business_event_ids: Vec::new(),
            user_member_ids: HashMap::new(),
            consolidate_url: None,
            consolidation_window: None,
            consolidated_sources: HashMap::new(),
            source_order: SourceOrder::Stored,
            item_log: None,
        }
    }

    fn item(server_id: &str, event_id: &str, collection: &str) -> Value {
        json!({"id": server_id, "score": 0.5, "collection": collection,
               "metadata": {"cognoscenti_event_id": event_id}})
    }

    #[test]
    fn include_organization_is_on_only_for_the_value_1() {
        assert!(include_organization_enabled(Some("1")));
        assert!(!include_organization_enabled(Some("true")));
        assert!(!include_organization_enabled(Some("")));
        assert!(!include_organization_enabled(None));
    }

    #[test]
    fn the_payload_asks_for_the_organization_only_when_told_to() {
        assert_eq!(
            retrieve_payload_with_organization("q", 3, true),
            json!({"query": "q", "limit": 3, "includeOrganization": true})
        );
        assert_eq!(
            retrieve_payload_with_organization("q", 3, false),
            retrieve_payload("q", 3)
        );
    }

    #[test]
    fn by_default_an_agent_makes_two_requests_and_interleaves_them() {
        let (base, seen) = mock_server(vec![
            json!({"data": [item("s1", "a1", "AgentMemory"), item("s2", "a2", "AgentMemory")]}),
            json!({"data": [item("s3", "o1", "ConversationMemory"), item("s4", "o2", "ConversationMemory")]}),
        ]);
        let mut sys = system(&base, false, false);
        let got = sys.retrieve("q", &agent("ops-agent"), Utc::now(), 3);
        assert_eq!(got, vec!["a1", "o1", "a2"]);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].path, "/v1/memory/agents/ops-agent/retrieve");
        assert_eq!(seen[1].path, "/v1/memory/retrieve");
        assert!(seen
            .iter()
            .all(|s| s.body.get("includeOrganization").is_none()));
    }

    #[test]
    fn with_the_switch_an_agent_makes_one_request_and_keeps_the_servers_order() {
        let (base, seen) = mock_server(vec![json!({"data": [
            item("s1", "a1", "AgentMemory"),
            item("s3", "o1", "ConversationMemory"),
            item("s2", "a2", "AgentMemory"),
            item("s4", "o2", "ConversationMemory"),
        ]})]);
        let mut sys = system(&base, true, false);
        let got = sys.retrieve("q", &agent("ops-agent"), Utc::now(), 3);
        assert_eq!(got, vec!["a1", "o1", "a2"]);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].path, "/v1/memory/agents/ops-agent/retrieve");
        assert_eq!(
            seen[0].body,
            json!({"query": "q", "limit": 3, "includeOrganization": true})
        );
    }

    #[test]
    fn with_the_switch_a_user_still_asks_the_org_route_without_the_flag() {
        let (base, seen) = mock_server(vec![
            json!({"data": [item("s1", "o1", "ConversationMemory")]}),
        ]);
        let mut sys = system(&base, true, false);
        let user = Actor {
            id: "bob".to_string(),
            kind: ActorKind::User,
        };
        assert_eq!(sys.retrieve("q", &user, Utc::now(), 3), vec!["o1"]);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].path, "/v1/memory/retrieve");
        assert!(seen[0].body.get("includeOrganization").is_none());
    }

    // End to end through the adapter: a recalled ConversationMemory id is the
    // one the reinforce call is addressed to, with its collection named, on the
    // recall's simulated clock, in both retrieve modes.
    #[test]
    fn use_feedback_reinforces_a_recalled_conversation_memory_with_its_collection() {
        for include_organization in [false, true] {
            let recall = json!({"data": [item("srv-9", "o1", "ConversationMemory")]});
            let replies = if include_organization {
                vec![recall.clone(), json!({"ok": true})]
            } else {
                vec![json!({"data": []}), recall.clone(), json!({"ok": true})]
            };
            let (base, seen) = mock_server(replies);
            let mut sys = system(&base, include_organization, true);
            let now = DateTime::parse_from_rfc3339("2026-03-01T10:00:00Z")
                .unwrap()
                .with_timezone(&Utc);
            let got = sys.retrieve("q", &agent("ops-agent"), now, 3);
            assert_eq!(got, vec!["o1"]);
            sys.use_feedback(&got, true);
            let seen = seen.lock().unwrap();
            let last = seen.last().unwrap();
            assert_eq!(last.path, "/v1/memory/srv-9/reinforce");
            assert_eq!(last.body["collection"], "ConversationMemory");
            assert!(last
                .headers
                .to_ascii_lowercase()
                .contains("x-achiral-eval-now: 2026-03-01"));
        }
    }

    #[test]
    fn a_consolidated_item_stands_for_each_of_its_source_events_at_its_own_score() {
        let response = json!({"data": [
            {"id": "c1", "score": 0.9, "content": "summary"},
            {"id": "m2", "score": 0.3, "content": "e3 text",
             "metadata": {"cognoscenti_event_id": "e3"}},
        ]});
        let sources = HashMap::from([("c1".to_string(), vec!["e1".to_string(), "e2".to_string()])]);
        let expanded = expand_consolidated(response, &sources, SourceOrder::Stored);
        assert_eq!(
            parse_recall_response(&expanded),
            vec![
                ("e1".to_string(), 0.9),
                ("e2".to_string(), 0.9),
                ("e3".to_string(), 0.3)
            ]
        );
        // The summary is injected once, not once per source.
        assert_eq!(expanded["data"][0]["content"], "summary");
        assert!(expanded["data"][1]["content"].is_null());
    }

    #[test]
    fn an_unknown_item_without_an_event_id_is_left_for_the_access_audit_to_reject() {
        let response = json!({"data": [{"id": "c9", "score": 0.9}]});
        assert_eq!(
            expand_consolidated(response.clone(), &HashMap::new(), SourceOrder::Stored),
            response
        );
    }

    #[test]
    fn consolidation_is_due_once_per_six_hour_window_of_the_stream_clock() {
        let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let first = consolidation_due(None, at("2026-03-01T09:00:00Z")).unwrap();
        assert_eq!(
            consolidation_due(Some(first), at("2026-03-01T11:59:59Z")),
            None
        );
        assert!(consolidation_due(Some(first), at("2026-03-01T12:00:00Z")).is_some());
    }

    #[test]
    fn consolidation_sources_are_read_from_the_trigger_response() {
        let value = json!({"sources": {"c1": ["e1", "e2"]}});
        assert_eq!(
            parse_consolidation_sources(&value).unwrap(),
            HashMap::from([("c1".to_string(), vec!["e1".to_string(), "e2".to_string()])])
        );
        assert!(parse_consolidation_sources(&json!({"error": "boom"})).is_err());
    }

    #[test]
    fn the_source_order_is_stored_unless_the_hash_order_is_asked_for() {
        assert_eq!(source_order_from_env(None).unwrap(), SourceOrder::Stored);
        assert_eq!(
            source_order_from_env(Some("")).unwrap(),
            SourceOrder::Stored
        );
        assert_eq!(
            source_order_from_env(Some("stored")).unwrap(),
            SourceOrder::Stored
        );
        assert_eq!(
            source_order_from_env(Some("hash")).unwrap(),
            SourceOrder::SaltedHash
        );
        assert!(source_order_from_env(Some("newest")).is_err());
    }

    #[test]
    fn the_hash_order_ignores_the_stored_order_and_sorts_by_sha256_of_the_salted_id() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // sha256("mt5\n" + id) starts fa61.. for a, 8823.. for b, 9787.. for c, d84e.. for d.
        let want = ids(&["b", "c", "d", "a"]);
        assert_eq!(
            order_sources(SourceOrder::SaltedHash, &ids(&["a", "b", "c", "d"])),
            want
        );
        assert_eq!(
            order_sources(SourceOrder::SaltedHash, &ids(&["d", "c", "b", "a"])),
            want
        );
        assert_eq!(
            order_sources(SourceOrder::Stored, &ids(&["d", "a", "c"])),
            ids(&["d", "a", "c"])
        );
    }

    #[test]
    fn a_summary_expands_in_the_requested_order() {
        let response = json!({"data": [{"id": "c1", "score": 0.9, "content": "summary"}]});
        let sources = HashMap::from([(
            "c1".to_string(),
            ["a", "b", "c", "d"].map(String::from).to_vec(),
        )]);
        let ids = |order| {
            parse_recall_response(&expand_consolidated(response.clone(), &sources, order))
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(SourceOrder::Stored), ["a", "b", "c", "d"]);
        assert_eq!(ids(SourceOrder::SaltedHash), ["b", "c", "d", "a"]);
    }

    #[test]
    fn the_item_log_keeps_every_source_of_a_summary_before_it_is_expanded() {
        let summary = json!({"id": "c1", "score": 0.9, "content": "summary"});
        let plain = json!({"id": "w2", "score": 0.3,
            "metadata": {"cognoscenti_event_id": "e9"}});
        let response = json!({"data": [summary, plain]});
        let sources = HashMap::from([(
            "c1".to_string(),
            ["e1", "e2", "e3", "e4", "e5"].map(String::from).to_vec(),
        )]);
        let at = "2026-03-01T09:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let record = item_log_record(
            "abc123",
            "what changed?",
            "ada",
            at,
            3,
            &[("http://x/route".to_string(), response)],
            &sources,
        );
        assert_eq!(record["key_id"], "abc123");
        assert_eq!(record["query"], "what changed?");
        assert_eq!(record["actor"], "ada");
        assert_eq!(record["asked_at"], "2026-03-01T09:00:00Z");
        assert_eq!(record["top_k"], 3);
        let items = &record["routes"][0]["items"];
        assert_eq!(record["routes"][0]["route"], "http://x/route");
        assert_eq!(items[0]["id"], "c1");
        assert_eq!(items[0]["score"], 0.9);
        assert_eq!(items[0]["sources"], json!(["e1", "e2", "e3", "e4", "e5"]));
        assert_eq!(items[1]["id"], "e9");
        assert_eq!(items[1]["sources"], json!(["e9"]));
    }
}
