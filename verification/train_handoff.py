"""Rebuild the tiny public-note channel. Synthetic examples only, no journal access."""
import json
from pathlib import Path
import re
import numpy as np

# Each category contains example phrasings, not a list of commands.
examples = {
    'change': [
        'I changed the parser', 'we updated the handler', 'I added the guard', 'we removed the import',
        'renamed the function', 'I patched the path', 'implemented the fix', 'we replaced the default',
        'I edited the source', 'moved the function', 'I restored the original path', 'I fixed the handler',
    ],
    'check': [
        'I tested the parser', 'we verified the fix', 'I checked the result', 'I confirmed the behavior',
        'I reproduced the bug', 'we ran the suite', 'the test passed', 'all tests passed',
        'I measured the result', 'I validated the change', 'the benchmark passed', 'I observed a slowdown',
    ],
    'risk': [
        'the patch breaks the build', 'this still fails on startup', 'we are blocked', 'the test failed',
        'this is a regression', 'the check timed out', 'the result is wrong', 'there is a blocker',
        'the failure persists', 'the fix is incomplete', 'the error remains', 'this crashes on reload',
        'the result was rejected', 'the request hangs', 'the build is broken', 'the issue is unresolved',
    ],
    'next': [
        'next inspect the log', 'we should rerun the suite', 'please retry the request', 'we need to verify',
        'remaining work is to retest', 'follow up with a check', 'the next step is to check',
        'I recommend tracing the handler', 'we still need to test', 'pending work includes the migration',
    ],
    'progress': [
        'I am checking the files', 'I am looking at the code', 'we are inspecting the source',
        'I am reviewing the implementation', 'I am reading the relevant files', 'I am working on this',
        'I will inspect the code', 'I will check the details', 'we will review the source',
        'I am going through the files', 'I will take a look', 'I am investigating the issue',
    ],
    'detail': [
        'the parser is in this directory', 'the files contain code', 'the issue appears here',
        'the handler is a function', 'we have a source file', 'the default value is a number',
        'the path is in the code', 'the log includes the result', 'the request is a string',
        'a check is available', 'the suite contains one test', 'the details are in the implementation',
    ],
}

# Train both sides of a four-scalar bottleneck by backpropagation. The receiver
# sees only the quantized message. Use a straight-through gradient for rounding.
rng = np.random.default_rng(173)
pairs = [(re.findall('[a-z]+', s)[:10], i) for i, sentences in enumerate(examples.values())
         for s in sentences]
vocab = sorted(set(w for words, _ in pairs for w in words))
x = np.array([[float(w in words) for w in vocab] for words, _ in pairs])
y = np.eye(len(examples))[[i for _, i in pairs]]
a = rng.normal(0, .12, (len(vocab), 4))
b = rng.normal(0, .12, (4, y.shape[1]))
for _ in range(1800):
    h = np.tanh(x @ a)
    msg = np.rint(127 * h) / 127
    logits = msg @ b
    prob = np.exp(logits - logits.max(axis=1, keepdims=True))
    err = prob / prob.sum(axis=1, keepdims=True) - y
    a -= .035 * x.T @ ((err @ b.T) * (1 - h*h))
    b -= .035 * msg.T @ err
assert (logits.argmax(axis=1) == y.argmax(axis=1)).all()
path = Path(__file__).resolve().parents[1] / 'crates/clelie-core/src/handoff/weights.json'
with path.open('w') as f:
    f.write('{\n  "sender": {\n')
    f.write(',\n'.join('    ' + json.dumps(w) + ': ' + json.dumps(v)
                       for w, v in zip(vocab, a.round(5).tolist())))
    f.write('\n  },\n  "receiver": ' + json.dumps(b.T.round(5).tolist()) + '\n}\n')
print(len(pairs), 'training phrases,', a.size+b.size, 'parameters,', path.stat().st_size, 'bytes')
