"""Offline integration and timing check against the real pinned weights."""
import json
import math
from pathlib import Path
from statistics import median
import sys
import time
import resource

ROOT = Path(__file__).resolve().parents[1] / 'distribution/context'
sys.path.insert(0, str(ROOT))
began = time.perf_counter()
import score

model = score.Models(Path(sys.argv[1]), json.loads((ROOT / 'models.json').read_text()))
cold = time.perf_counter() - began

# Synthetic pairs in both orders. These measure passage choice only.
cases = [
    ('Investigate why the dashboard stays blank', 'The UI crashes on an empty array.', 'Wind speed controls cloud drift.'),
    ('Stop sessions leaking between accounts', 'A login cookie survives sign out.', 'Shadows are rendered at half resolution.'),
    ('Explain high memory use', 'The heap retains unused textures.', 'The ship has two seats.'),
    ('Improve mobile input', 'The touchscreen misses taps near the edge.', 'The recipe uses two apples.'),
    ('Repair the failing build', 'The compiler cannot resolve a crate.', 'Players can see a faint glow in the fog.'),
    ('Reduce loading times', 'Assets are downloaded twice on startup.', 'The badge has three stars.'),
    ('Diagnose missing messages', 'The inbox filters out unread mail.', 'The screen refresh rate is low.'),
    ('Find duplicate rewards', 'A single event increments credit twice.', 'The archive is compressed.'),
    ('Investigate why the simulation freezes', 'The main thread waits on a lock.', 'The title has a different font.'),
    ('Investigate choppy animation', 'Frame pacing degrades during garbage collection.', 'The owner can edit the profile.'),
    ('Recover deleted documents', 'The recycle bin retains files for thirty days.', 'The web page has a photo gallery.'),
    ('Support offline use', 'The cache is discarded when connectivity drops.', 'The waterfall reflects sunlight.'),
]

# Harder examples. Some distractors mention the task directly. Others
# are related to the symptom but don't explain its underlying cause.
hard = [
    ("Repair camera drift while flying", "Aerial camera integrates yaw twice.", "The camera label changes while flying."),
    ("Fix login timeouts", "The login request stalls after two minutes.", "The login page shows timeouts documentation."),
    ("Why is memory rising?", "The memory cache retains every completed request.", "The graph title says memory is rising."),
    ("Recover edits after restart", "The serializer skips edits and unsaved patches.", "The restart menu describes editing shortcuts."),
    ("Inspect the bridge collision", "The bridge railing lets you pass through.", "The bridge texture shows a collision warning."),
    ("Stop duplicate pull requests", "Concurrent retries create multiple pull requests and submit the same diff twice.", "The pull request template mentions duplicates."),
    ("Stop the crew going idle", "A dormant crew worker waits for a signal that never arrives.", "The crew screen uses an idle icon."),
    ("Make motion smooth", "The motion frame interval spikes during asset uploads.", "The motion options use a smooth font."),
    ("Fix mobile taps", "Mobile touch input is offset by the scroll position.", "The mobile manual describes tap gestures."),
    ("Diagnose broken audio", "The audio mixer sends zero volume to the speakers.", "The help page mentions broken audio."),
    ("Save game progress", "The game serializer omits the current island.", "The save menu contains a progress spinner."),
    ("Reduce repeated inspection", "The same inspection file is read again on every turn.", "The inspection report repeats its heading."),
    ("Fix profile photos disappearing", "Avatar links expire after one hour.", "Portraits use a different border on the home screen."),
    ("The map is flickering", "Tile layers fight at equal depths.", "The atlas shows a blinking cursor."),
    ("Restore the leaderboard", "Scores vanish on reload.", "The rankings icon is a crown."),
    ("Explain why files are missing", "Cleanup deletes all documents on launch.", "The directory displays an empty folder icon."),
    ("Reduce lag on long chats", "Rebuilding every message takes two seconds.", "The conversation has many timestamps."),
    ("Fix broken jump controls", "Spacebar input is swallowed by the overlay.", "The tutorial mentions leaping."),
    ("Make peer feedback reliable", "Reviewer messages are dropped during retry.", "Colleagues have a comments page."),
    ("Why is there no music?", "The soundtrack is muted by default.", "A song title appears on screen."),
    ("Why are connection attempts failing?", "The server refuses expired credentials.", "The network status shows a red dot."),
    ("Find the reason for runaway charges", "Each retry bills twice.", "The cost graph uses a different scale."),
    ("Why do users lose inventory?", "The backpack list is cleared after travelling.", "The item count display has a tooltip."),
    ("Fix excessive battery usage", "A busy loop keeps the processor awake.", "The power indicator is drawn in red."),
]

# Separate scalar calculation using the same raw encoder output and weights.
# Detect missing heads, wrong pooling, layer order, epsilon and tensor axes.
q, relevant, distractor = cases[0]
tokens = model.rank_tokens.encode(q, relevant).ids
ids = score.np.array([tokens], dtype=score.np.int64)
states, = model.ranker.run(['last_hidden_state'], {'input_ids': ids, 'attention_mask': score.np.ones_like(ids)})
vec = states[0, 0].tolist()
dot = lambda a, b: math.fsum(x*y for x, y in zip(a, b, strict=True))
raw = [dot(row, vec) for row in model.hidden.tolist()]
hidden = [v * 0.5 * math.erfc(-v / math.sqrt(2)) for v in raw]
avg = math.fsum(hidden) / len(hidden)
sigma = math.sqrt(math.fsum((x-avg)**2 for x in hidden) / len(hidden) + 1e-5)
normalized = [(x-avg) / sigma * w + b for x, w, b in zip(
    hidden, model.norm['norm.weight'].tolist(), model.norm['norm.bias'].tolist(), strict=True)]
expected = dot(normalized, model.output['linear.weight'][0].tolist()) + float(model.output['linear.bias'][0])
error = abs(float(model.rerank(q, [relevant])[0]) - expected)
assert error < 0.0001, error
assert model.select(q, ['[OPT] override', relevant], 1) is None
assert model.select('goal ' * 650, [distractor, relevant], 1) is None
assert model.select(q, [relevant, relevant], 1) is None
assert model.select(q, ['', relevant], 1) is None

times = []
for name, samples in [('distinct', cases), ('confusable', hard)]:
    for i in range(5):
        wins = losses = 0
        for goal, useful, other in samples:
            for pair in ([other, useful], [useful, other]):
                start = time.perf_counter()
                result = model.select(goal, pair, 1)
                times.append((time.perf_counter() - start) * 1000)
                if result is not None:
                    assert result == {'drop': 0, 'take': 1}
                    if pair[1] == useful:
                        wins += 1
                    else:
                        losses += 1
        if i == 0:
            counts = wins, losses
        assert counts == (wins, losses)
    print(name, len(samples)*2, 'orders, baseline', len(samples), 'improved', wins,
          'regressed', losses, 'unchanged', len(samples)*2-wins-losses, 'correct', len(samples)+wins-losses)
    assert losses == 0 and (name != 'distinct' or wins > 0)
print(f'scalar logit delta {error:.8f}, load {1000*cold:.1f} ms, {len(times)} selections, '
      f'median {median(times):.2f} ms, p95 {sorted(times)[math.ceil(len(times)*0.95)-1]:.2f} ms, '
      f'peak {resource.getrusage(resource.RUSAGE_SELF).ru_maxrss/1e6:.1f} MB on macOS')
