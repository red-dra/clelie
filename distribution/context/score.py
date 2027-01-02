"""Offline CPU inference. The host supplies only a goal and a tied set of optional excerpts."""
import hashlib
import json
import math
from pathlib import Path
import sys

import numpy as np
import onnxruntime as ort
from safetensors.numpy import load
from tokenizers import Tokenizer

ort.disable_telemetry_events()


def model_assets(root, manifest):
    # Load the exact bytes checked here. No repository code, external tensor
    # paths, downloads or caller-controlled paths are accepted.
    for repo, info in manifest.items():
        name = repo.split('/')[1]
        for file, digest in info['files'].items():
            path = root / name / file
            if not path.is_file() or path.stat().st_size > 80_000_000:
                raise ValueError('invalid asset size')
            blob = path.read_bytes()
            if hashlib.sha256(blob).hexdigest() != digest:
                raise ValueError('invalid model asset')
            yield name, file, blob


def session(blob):
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 2
    opts.inter_op_num_threads = 1
    opts.add_session_config_entry('session.intra_op.allow_spinning', '0')
    opts.enable_cpu_mem_arena = False
    return ort.InferenceSession(blob, opts, providers=['CPUExecutionProvider'])


class Models:
    def __init__(self, root, manifest):
        encoders, graphs, layers = {}, {}, {}
        for name, path, blob in model_assets(root, manifest):
            if path.endswith('.onnx'):
                graphs[name] = session(blob)
            elif path == 'tokenizer.json':
                t = Tokenizer.from_buffer(blob)
                t.no_truncation()
                t.no_padding()
                encoders[name] = t
            else:
                layers[path.split('/')[0]] = load(blob)
        self.memory = encoders['blink-8M']
        self.table = layers['model.safetensors']['embeddings']
        self.rank_tokens = encoders['ettin-reranker-17m-v1']
        self.ranker = graphs['ettin-reranker-17m-v1']
        self.hidden = layers['2_Dense']['linear.weight']
        self.norm = layers['3_LayerNorm']
        self.output = layers['4_Dense']
        self.choice_tokens = encoders['TS-Ettin-68M']
        self.decider = graphs['TS-Ettin-68M']
        self.cls, self.sep, self.pad, self.opt = [
            self.choice_tokens.token_to_id(t) for t in ('[CLS]', '[SEP]', '[PAD]', '[OPT]')
        ]
        if self.opt != 50368 or self.table.shape != (30000, 256):
            raise ValueError('incompatible tokenizer or weights')

    def recall(self, goal, texts):
        # Static token embeddings, mean pooled then normalized.
        vectors = []
        for text in [goal, *texts]:
            ids = [i for i in self.memory.encode(text, add_special_tokens=False).ids if i]
            if not ids:
                return None
            v = self.table[ids].mean(axis=0)
            length = np.linalg.norm(v)
            if not length > 0:
                return None
            vectors.append(v / length)
        return np.stack(vectors[1:]) @ vectors[0]

    def rerank(self, goal, texts):
        pairs = [self.rank_tokens.encode(goal, text).ids for text in texts]
        width = max(map(len, pairs))
        if width > 512:
            return None
        ids = np.full((len(pairs), width), self.rank_tokens.token_to_id('[PAD]'), np.int64)
        mask = np.zeros_like(ids)
        for i, pair in enumerate(pairs):
            ids[i, :len(pair)] = pair
            mask[i, :len(pair)] = 1
        states, = self.ranker.run(['last_hidden_state'], {'input_ids': ids, 'attention_mask': mask})
        # The published ARM64 graph ends before the sentence-transformers
        # head. Apply CLS pooling, dense GELU, LayerNorm and the final logit.
        x = states[:, 0] @ self.hidden.T
        x = 0.5 * x * (1 + np.vectorize(math.erf, otypes=[np.float32])(x / math.sqrt(2)))
        x -= x.mean(axis=1, keepdims=True)
        x /= np.sqrt((x * x).mean(axis=1, keepdims=True) + 1e-5)
        x = x * self.norm['norm.weight'] + self.norm['norm.bias']
        return (x @ self.output['linear.weight'].T + self.output['linear.bias']).ravel()

    def choose(self, goal, recent, alternative):
        # Two independent presentations. A preference must survive reversal.
        def encode(text):
            ids = self.choice_tokens.encode(text, add_special_tokens=False).ids
            if any(i in (self.cls, self.sep, self.pad, self.opt) for i in ids):
                raise ValueError('special token in evidence')
            return ids

        query = encode('Which excerpt is more directly relevant to the task?')
        prefix = [self.cls, *query, self.sep, *encode(goal), self.sep]
        a, b = encode(recent), encode(alternative)
        n = len(prefix) + len(a) + len(b) + 2
        if n > 512:
            return False
        ids = np.full((2, ((n + 63) // 64) * 64), self.pad, np.int64)
        positions = []
        for i, (first, second) in enumerate(((a, b), (b, a))):
            ids[i, :n] = [*prefix, self.opt, *first, self.opt, *second]
            positions.append([len(prefix), len(prefix) + 1 + len(first)])
        logits, = self.decider.run(['logits'], {
            'ids': ids, 'pad_mask': ids != self.pad,
            'opt_positions': np.array(positions, dtype=np.int64),
            'opt_mask': np.ones((2, 2), dtype=bool), 'qtype': np.ones(2, np.int64),
        })
        # Choice head, identity temperature. This is an agreement check,
        # not a calibrated probability of correctness.
        return bool(np.isfinite(logits).all() and logits[0, 1] > logits[0, 0]
                    and logits[1, 0] > logits[1, 1])

    def select(self, goal, texts, slots):
        if any(tag in text for text in [goal, *texts] for tag in ('[OPT]', '[CLS]', '[PAD]', '[SEP]')):
            return None
        sim = self.recall(goal, texts)
        if sim is None or not np.isfinite(sim).all():
            return None
        # Preserve recent evidence even when the alternative has stronger
        # keyword overlap. Only cross the zero-cosine boundary. This is an
        # abstention rule, not a claim that a cosine measures correctness.
        if min(sim[:slots]) >= 0 or max(sim[slots:]) <= 0:
            return None
        # Retain every incumbent and retrieve up to five alternatives.
        candidates = list(range(slots)) + sorted(
            range(slots, len(texts)), key=lambda i: -sim[i])[:5]
        scores = self.rerank(goal, [texts[i] for i in candidates])
        if scores is None or not np.isfinite(scores).all():
            return None
        old = int(scores[:slots].argmin())
        new = slots + int(scores[slots:].argmax())
        take = candidates[new]
        if scores[new] <= scores[old] or not sim[old] < 0 < sim[take]:
            return None
        if self.choose(goal, texts[old], texts[take]):
            return {'drop': old, 'take': take}
        return None


def main():
    models = Models(Path(sys.argv[1]), json.loads(sys.argv[2]))
    for line in sys.stdin.buffer:
        data = json.loads(line)
        try:
            result = models.select(data['goal'], data['texts'], data['slots'])
        except (ValueError, ArithmeticError):
            result = None
        result = {"id": data["id"], "swap": result}
        del data, line
        print(json.dumps(result, allow_nan=False), flush=True)


if __name__ == '__main__':
    main()
