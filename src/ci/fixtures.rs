//! Synthetic inputs compiled exclusively for tests and opt-in frame capture.
use super::now;
use serde_json::{Value, json};
pub fn sample() -> Value {
    let t = now();
    let mut runs = vec![
        json!({"name":"Windows CI","id":90,"pr":214,"pull":{"title":"Make runner status easier to read","description":"Separate active checks from completed builds so the next release is easier to review."},"summary":"Verify the Windows dashboard on each change","branch":"feature/dashboard","status":"in_progress","jobs":[
        {"id":901,"name":"Build and test","state":"in_progress","runner":"Studio-01","pool":"Default","start":t-378,"steps":[{"name":"Checkout","status":"completed","conclusion":"success"},{"name":"Restore packages","status":"completed","conclusion":"success"},{"name":"Run integration tests","status":"in_progress"},{"name":"Upload results","status":"queued"}]},
        {"id":902,"name":"Package installer","state":"queued","labels":["self-hosted","Windows","X64"],"reason":"Waiting for a compatible runner.","created":t-174}
        ]}),
    ];
    for (i, (name, branch, conclusion)) in [
        ("Release checks", "main", "success"),
        ("Integration tests", "fix/runner-health", "failure"),
        ("Windows CI", "develop", "success"),
        ("Code review", "docs/quickstart", "cancelled"),
        ("Package installer", "main", "success"),
    ]
    .iter()
    .enumerate()
    {
        let end = t - 900 * (i as u64 + 1);
        runs.push(json!({"id":800+i,"name":name,"status":"completed","conclusion":conclusion,"branch":branch,"start":end-191,"updated":end,"event":"push","jobs":[{
"id":200+i,"name":"Windows x64","runner":"GitHub Actions 8","pool":"GitHub Actions","state":"completed","result":conclusion,"exit":if *conclusion=="failure"{Some(1)}else{None},"end":end,"steps":[{"name":"Compile","status":"completed","conclusion":conclusion}]
}]}))
    }
    json!({"runs":runs,"remaining":4730,"write":true,"local":"Studio-01","runners":[{"name":"Studio-01","status":"online","busy":true,"labels":["self-hosted","Windows","X64"]}]})
}
