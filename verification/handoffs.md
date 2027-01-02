# Public handoff experiment

Clelie transfers public findings between speakers as readable text. In this prototype, two tiny local neural components also communicate through a four-byte message per line. Hosted providers still receive text and ordinary tool schemas. This work does not exchange private activations or key-value caches with a provider.

## Implementation

The sender sums learned embeddings for distinct known words in the first ten ASCII words of a line. It applies tanh and rounds each of four values to a signed byte. The receiver has only those bytes and six sets of weights. It estimates whether the line reports a change, check, risk, next action, progress or other detail. A small gap between the two highest scores makes it abstain. The scores are uncalibrated.

The [training script](train_handoff.py) fits both components together on 74 synthetic phrases. [Fixed weights](../crates/clelie-core/src/handoff/weights.json) contain 556 parameters in about 7.4 KB. Inference uses ordinary Rust with no additional package, installed model, service or per-agent state. There is no online learning or change to ephemeral identities. The three-model ranking pack in this PR is a separate, optional experiment.

The [host](../crates/clelie-core/src/handoff.rs) controls the excerpt.

- Each public peer keeps its original allocation and attribution. The host can remove simple emphasis delimiters on headings and blank separators, then use the savings to complete cut lines. Lists, inline code and links retain their wording. Fenced code and recognized diffs take the existing path.
- On plain reports, only interior progress sentences matching a closed grammar and the progress classification may be omitted inside the original window. The host retains the other visible lines. It can use remaining room for complete later lines, prioritizing explicit headings and local predictions and restoring source order. Gaps are marked in that view. Detected conflicts in the omitted tail trigger fallback.
- Predicted labels never enter the provider prompt. A negation probe found that the network could tag a denial as a completed change. Rust now uses predictions only for selection. Even a high score cannot create an instruction, receipt, approval, tool grant or verification result.
- Team requests, transfer instructions and failure responses bypass projection. Original public traces, reservation checks and external-input restrictions remain separate. Short previous results may use the same compact view. Longer standing results keep the earlier 1,200-character checkpoint path. Scoped journal reads still return the originals.

## Reproduce

From the repository root, run the compiled production selection code on synthetic messages. The board check creates a fresh temporary home and scripted loopback provider.

```sh
cargo build --locked -p clelie-core --example handoff_probe
cargo build --locked -p clelie-cli
python3 verification/handoff_eval.py
node tests/handoff.e2e.cjs
```

For actual model inference, supply the port of an isolated local OpenAI-compatible chat endpoint serving a single instruction model. The optional fixture key is read from `CLELIE_FIXTURE_KEY`. These tests target IPv4 loopback and use synthetic text. The evaluation accepts `--model` for endpoints requiring an explicit model name. The board fixture uses the alias `local`.

```sh
python3 verification/handoff_eval.py --port "$PORT"
node tests/handoff.e2e.cjs "$PORT"
```

To reproduce the training artifact, run `python3 verification/train_handoff.py` in an environment with NumPy. Check the resulting diff. The comparison probe is an offline example, with no policy selection exposed to a crew member.

## Measured outcomes

On Apple Silicon with a local Qwen 3.8 27B Q4_K_M model in llama.cpp, each of 12 synthetic pagination tasks ran under five projections in seeded random order. The recipient had to supply the numeric replacement for a broken upper bound. The evaluator checked the proposed number against six input counts, without executing model-generated code. Four reports were controls, four contained redundant process updates, and four had diagnostics beyond the relay cutoff.

| Projection | Evidence present | Repairs passing | Input tokens | Total request time |
| --- | ---: | ---: | ---: | ---: |
| Existing prefix | 8/12 | 8/12 | 3,537 | 6.75 s |
| Structured rules | 10/12 | 10/12 | 3,146 | 3.72 s |
| Learned ranking with host guards | 12/12 | 12/12 | 3,162 | 4.55 s |
| Hybrid with signals shifted one line | 10/12 | 10/12 | 3,190 | 6.00 s |
| Hybrid | 12/12 | 12/12 | 3,162 | 3.85 s |

Each time is a single cumulative wall-clock observation with a warm server. Caching, ordering and hardware can change timing. The learned and hybrid paths produced the same aggregate results here. The controlled comparison shows that the position of signals can matter on deliberately difficult cutoffs. It does not establish a production advantage or a general coding success rate.

The separate server test observed two scripted peer reports and a real presenter recovering an otherwise clipped test result. A second task generated both peer replies and the presenter's answer with the same local model. That checks the multi-speaker integration while leaving cross-provider effectiveness open. A candidate for rollout must demonstrate improvements on representative independent tasks, with no loss of evidence or delivery quality.
