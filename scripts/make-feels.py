#!/usr/bin/env python3
"""Make crates/core/data/feels.bin from feels.tsv.

Each description becomes a vector in the same space as the songs, so the DJ
can rank songs by how well they fit it. The text model (800 MB) is only
needed here; eSync ships the finished vectors.

Usage: pip install onnxruntime "tokenizers<1" numpy
       scripts/make-feels.py <folder with the text/ files of the model>

The model is https://huggingface.co/Divi19/vibe-embed (Apache-2.0), version
v1.2, commit 85ea0ccbce16e6c89a69b2f4f04825f3f9e72f7c.
"""
import json
import sys
from pathlib import Path

import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

SIZE = 256  # the model's vectors can be cut short and normalised again

model = Path(sys.argv[1])
data = Path(__file__).resolve().parent.parent / "crates/core/data"
prompt = json.loads((model / "config.json").read_text())["text"]["prompt"]
tok = Tokenizer.from_file(str(model / "text/tokenizer/tokenizer.json"))
session = ort.InferenceSession(str(model / "text/text_encoder_int8.onnx"))


def unit(v):
    return v / np.linalg.norm(v)


def embed(text):
    ids = np.array([tok.encode(prompt + text).ids], np.int64)
    return unit(session.run(None, {"input_ids": ids, "attention_mask": np.ones_like(ids)})[0][0])


for t in json.loads((model / "parity.json").read_text())["texts"]:
    assert embed(t["query"]) @ unit(np.array(t["vector"], np.float32)) > 0.98, t["query"]

out = bytearray()
for line in (data / "feels.tsv").read_text().splitlines():
    if line and not line.startswith("#"):
        name, says = line.split("\t")
        v = unit(np.mean([embed(s.strip()) for s in says.split(";")], axis=0))
        out += np.round(unit(v[:SIZE]) * 127 * 4).clip(-127, 127).astype(np.int8).tobytes()
(data / "feels.bin").write_bytes(out)
print(len(out) // SIZE, "descriptions")
