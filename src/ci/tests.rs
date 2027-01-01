use super::*;
use serde_json::json;

fn refresh(board: &mut Board, input: &Value) {
    board.begin();
    board.accept(Ok(input.to_string()));
    assert!(board.warning.is_empty(), "{}", board.warning);
}

#[test]
fn multi_job_counts_and_repository_activity() {
    let mut data = fixtures::sample();
    data["runners"][0]["busy"] = false.into();
    let mut board = Board::default();
    refresh(&mut board, &data);
    assert_eq!(counts(&board.data), [1, 1, 3, 1, 1]);
    assert_eq!(runner_state(&data["runners"][0]), "Idle");
    assert_eq!(board.pace(), 12);
    assert_eq!(host(&board.data, &data["runs"][0]["jobs"][0]), Host::Local);
    let j = &mut data["runs"][0]["jobs"][0];
    j["runner"] = "GitHub Actions 2".into();
    j["pool"] = "GitHub Actions".into();
    assert_eq!(host(&board.data, j), Host::Hosted);
    assert!(live(&data));
    assert_eq!(reference(&data["runs"][0]), "PR #214");
}

#[test]
fn offline_and_queue_capacity() {
    let mut v = fixtures::sample();
    let job = v["runs"][0]["jobs"][1].clone();
    assert_eq!(availability(&v, &job), "Matching runner busy");
    v["runners"][0]["status"] = "offline".into();
    assert_eq!(runner_state(&v["runners"][0]), "Offline");
    assert_eq!(availability(&v, &job), "Matching runner offline");
    v["runners"] = Value::Null;
    assert_eq!(availability(&v, &job), "Availability unknown");
}

#[test]
fn refresh_rules_backoff_and_stale_state() {
    let mut b = Board::default();
    refresh(&mut b, &json!({"runs":[]}));
    assert_eq!(b.pace(), 60);
    assert!(!b.ready());
    b.manual = true;
    assert!(b.ready());
    b.begin();
    assert!(!b.ready());
    let last = b.last;
    b.accept(Err("do not display".into()));
    assert!(b.warning.contains("stale") && !b.warning.contains("do not display"));
    let retry1 = b.due;
    b.accept(Ok("truncated".into()));
    assert!(b.due > retry1);
    b.accept(Ok(
        json!({"error":"unavailable","remaining":0,"reset":now()+500}).to_string(),
    ));
    b.manual = true;
    assert!(!b.ready());
    assert!(b.waiting() > 400);
    assert_eq!(b.last, last);
    b.blocked = 0;
    refresh(&mut b, &fixtures::sample());
    assert_eq!(b.attempts, 0);
    assert_eq!(b.pace(), 12);
    assert!(!b.manual);
}

#[test]
fn cached_history_is_scoped_and_live_jobs_are_never_reused() {
    let mut b = Board::default();
    let mut v = fixtures::sample();
    v["runs"][1]["key"] = "stable".into();
    v["runs"][0]["key"] = "changing".into();
    refresh(&mut b, &v);
    assert!(b.cache().split(',').any(|k| k == "stable"));
    assert!(!b.cache().contains("changing"));
    let cached =
        json!({"runs":[{"id":800,"status":"completed","key":"stable","cached":true,"jobs":[]}]});
    refresh(&mut b, &cached);
    assert_eq!(counts(&b.data)[2], 1);
    b.reset();
    b.accept(Ok(cached.to_string()));
    assert!(b.last.is_none() && b.data.is_null());
}

#[test]
fn missing_fields_and_durations() {
    assert_eq!(phase(&json!({"state":"completed"})), State::Unknown);
    assert_eq!(host(&Value::Null, &Value::Null), Host::Unknown);
    assert_eq!(complete(&json!({"jobs":[{"end":11},{}]})), None);
    assert_eq!(elapsed(Some(24), Some(8)), "Unavailable");
    assert_eq!(elapsed(None, Some(1)), "Unavailable");
    assert_eq!(utc(Some(0)), "1 Jan 1970  00:00:00");
    assert_eq!(counts(&json!({"runs":[{"jobs":[null,{}]}]})), [0; 5]);
}

#[test]
fn filters_survive_refresh() {
    let mut b = Board::default();
    refresh(&mut b, &fixtures::sample());
    b.state = State::Failed;
    b.host = Host::Hosted;
    b.query = "Integration".into();
    b.branch = "fix".into();
    refresh(&mut b, &fixtures::sample());
    assert!(b.matches(&b.data["runs"][2], None));
    assert!(!b.matches(&b.data["runs"][1], None));
    assert_eq!(b.limit, 5);
}

#[test]
fn sensitive_metadata_is_omitted() {
    let mut board = Board::default();
    refresh(
        &mut board,
        &json!({"runs":[{"id":1,"name":"Authorization: a secret","jobs":[{"name":"ghp_test_input"}]}]}),
    );
    let output = board.data.to_string();
    assert!(!output.contains("test_input") && !output.contains("secret"));
}
#[test]
fn mixed_hosts_missing_fields_and_queued_time() {
    let board = fixtures::sample();
    let mut run = board["runs"][0].clone();
    run["jobs"][1]["pool"] = "GitHub Actions".into();
    assert_eq!(location(&board, &run), Host::Mixed);
    assert_eq!(elapsed(Some(60), Some(120)), "1m 00s");
    assert_eq!(
        runner_state(&json!({"status":"online","busy":true})),
        "Busy"
    );
    assert_eq!(runner_state(&json!({"status":"online"})), "Online");
    assert_eq!(runner_state(&Value::Null), "Unknown");
    assert!(!live(&json!({"runs":[]})));
}

#[test]
fn pull_cache_has_a_five_minute_lifetime_and_is_never_shared_across_repos() {
    let mut board = Board::default();
    let mut payload = fixtures::sample();
    refresh(&mut board, &payload);
    assert!(board.cache().contains("pr-214"));
    payload["runs"][0]["pull"] = Value::Null;
    refresh(&mut board, &payload);
    assert!(!field(&board.data["runs"][0]["pull"], "title").is_empty());
    board.pulls.get_mut(&214).unwrap().0 = Instant::now() - Duration::from_secs(302);
    assert!(!board.cache().contains("pr-214"));
    refresh(&mut board, &payload);
    assert!(board.data["runs"][0]["pull"].is_null());
    board.reset();
    assert!(board.pulls.is_empty());
}
#[test]
fn untrusted_metadata_never_appears_as_machine_status() {
    let mut v = json!({"name":"\"Lint\"","summary":"null","branch":"{\"private\":true}","head":"0123456789abcdef0123456789abcdef01234567"});
    redact(&mut v);
    assert_eq!(title(&v), "Lint");
    assert!(field(&v, "summary").is_empty());
    assert!(!field(&v, "branch").contains('{'));
    assert!(!field(&v, "head").contains("01234567"));
}
#[test]
fn status_language_and_mixed_execution_are_explicit() {
    assert_eq!(State::parse("in_progress").label(), "Running");
    assert_eq!(State::parse("queued").label(), "Queued");
    assert_eq!(State::parse("unknown").label(), "Unavailable");
    assert_eq!(
        runner_state(&json!({"status":"online","busy":true})),
        "Busy"
    );
    let mut v = fixtures::sample();
    v["runners"][0]["busy"] = false.into();
    assert_eq!(runner_state(&v["runners"][0]), "Idle");
    v["runs"][0]["jobs"][0]["pool"] = "GitHub Actions".into();
    assert_eq!(host(&v, &v["runs"][0]["jobs"][0]), Host::Hosted);
    assert_eq!(counts(&v)[0], 1);
}
