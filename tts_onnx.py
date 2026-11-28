"""Chatterbox Multilingual w ONNX Runtime — bez torcha, z kwantyzacją Q4.

Wagi: Folx/chatterbox-ONNX-polish (naprawiony polski: właściwy checkpoint t3_mtl23ls_v2,
pełna tablica embeddingów, lower()+NFKD). Język modelu kwantyzujemy sami do Q4
(`python tts_onnx.py quantize`), bo gotowe Q4 w sieci są robione z zepsutego eksportu.

Cztery grafy:
  speech_encoder      — próbka głosu -> warunkowanie (liczone RAZ na głos i cache'owane)
  embed_tokens        — tokeny tekstu/mowy -> embeddingi
  language_model      — T3 (Llama 500M), autoregresja z KV cache -> tokeny mowy
  conditional_decoder — tokeny mowy -> waveform 24 kHz
"""
from __future__ import annotations

import sys
import time
import unicodedata
from pathlib import Path

import numpy as np

MODEL_DIR = Path(__file__).parent / "models" / "chatterbox-onnx-pl"
SR = 24000
START_SPEECH = 6561
STOP_SPEECH = 6562


def _log(msg: str):
    print(f"{time.strftime('%H:%M:%S')} 🗣️ {msg}", flush=True)


def prepare_text(text: str, lang: str = "pl") -> str:
    # poprawka Folx: bez lower()+NFKD tokenizer gubi polskie znaki
    text = unicodedata.normalize("NFKD", text.lower())
    return f"[{lang}]{text}"


class ChatterboxOnnx:
    def __init__(self, model_dir: Path = MODEL_DIR, lm: str = "language_model_q4.onnx",
                 providers: list[str] | None = None, lm_providers: list[str] | None = None,
                 threads: int = 0, voice: str | None = None,
                 exaggeration: float = 0.5, repetition_penalty: float = 2.0, temperature: float = 0.3,
                 min_p: float = 0.05, max_new_tokens: int = 600, seed: int | None = None):
        try:  # DLL-e CUDA/cuDNN z torcha (onnxruntime-gpu 1.22 = CUDA 12, jak torch cu124)
            import torch  # noqa: F401
        except ImportError:
            pass
        import onnxruntime as ort
        from tokenizers import Tokenizer

        self.dir = Path(model_dir)
        onnx = self.dir / "onnx"
        so = ort.SessionOptions()
        so.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
        if threads:
            so.intra_op_num_threads = threads
        prov = providers or ["CPUExecutionProvider"]
        lm_prov = lm_providers or prov
        t0 = time.perf_counter()

        def opts(p: list[str]) -> list:
            # HEURISTIC zamiast EXHAUSTIVE: bez tego CUDA EP stroi konwolucje dekodera ~3 minuty przy starcie
            return [(x, {"cudnn_conv_algo_search": "HEURISTIC"}) if x == "CUDAExecutionProvider" else x for x in p]

        def sess(name: str, p=prov):
            return ort.InferenceSession(str(onnx / name), so, providers=opts(p))

        # jak w referencyjnym test_polish.py od Folx: onnx/embed_tokens (już po poprawce)
        self.embed = sess("embed_tokens.onnx")
        self.lm = sess(lm, lm_prov)
        self.encoder = sess("speech_encoder.onnx")
        self.decoder = sess("conditional_decoder.onnx")
        self.tok = Tokenizer.from_file(str(self.dir / "tokenizer.json"))
        self.exaggeration = exaggeration
        self.rep_penalty = repetition_penalty
        self.temperature = temperature
        self.min_p = min_p
        self.max_new = max_new_tokens
        self.rng = np.random.default_rng(seed)

        self.kv_names = [i.name for i in self.lm.get_inputs() if i.name.startswith("past_key_values")]
        kv0 = next(i for i in self.lm.get_inputs() if i.name.startswith("past_key_values"))
        self.kv_heads, self.kv_dim = kv0.shape[1], kv0.shape[3]
        self.kv_dtype = np.float16 if "float16" in kv0.type else np.float32
        self.lm_out = [o.name for o in self.lm.get_outputs()]
        self.lm_on_gpu = self.lm.get_providers()[0] == "CUDAExecutionProvider"
        self.set_voice(voice or str(self.dir / "default_voice.wav"))
        self.devices = f"LM: {self.lm.get_providers()[0]}, reszta: {self.decoder.get_providers()[0]}"
        _log(f"Chatterbox ONNX ({lm}) — {self.devices}, {time.perf_counter() - t0:.1f} s")

    def set_voice(self, path: str):
        """Warunkowanie głosu liczymy raz — speech_encoder to ~0,6 GB i nie ma sensu go mielić co zdanie."""
        import librosa
        audio, _ = librosa.load(path, sr=SR)
        out = self.encoder.run(None, {self.encoder.get_inputs()[0].name: audio[np.newaxis, :].astype(np.float32)})
        # po kolejności: cond_emb, prompt_token, ref_x_vector, prompt_feat (nazwy w grafie są inne)
        self.cond = dict(zip(["cond_emb", "prompt_token", "ref_x_vector", "prompt_feat"], out))
        self.voice = path

    def _embed(self, ids: np.ndarray, pos: np.ndarray) -> np.ndarray:
        feeds = {"input_ids": ids, "position_ids": pos, "exaggeration": np.array([self.exaggeration], dtype=np.float32)}
        feeds = {k: v for k, v in feeds.items() if k in {i.name for i in self.embed.get_inputs()}}
        return self.embed.run(None, feeds)[0]

    def _sample(self, logits: np.ndarray) -> int:
        """temperatura + min-p (jak u Folx); temperature=0 => zachłannie."""
        if self.temperature <= 0:
            return int(np.argmax(logits))
        z = logits / self.temperature
        p = np.exp(z - z.max())
        p /= p.sum()
        p[p < self.min_p * p.max()] = 0.0
        p /= p.sum()
        return int(self.rng.choice(len(p), p=p))

    def _lm_step_gpu(self, emb: np.ndarray, mask: np.ndarray, past: dict) -> tuple[np.ndarray, dict]:
        """Krok LM z IOBinding: KV cache (60 rosnących tensorów) zostaje na GPU,
        do CPU wracają tylko logity. Bez tego każdy krok kopiuje cały cache tam i z powrotem."""
        import onnxruntime as ort
        io = self.lm.io_binding()
        io.bind_cpu_input("inputs_embeds", emb)
        io.bind_cpu_input("attention_mask", mask)
        for name, v in past.items():
            if isinstance(v, np.ndarray):
                v = ort.OrtValue.ortvalue_from_numpy(v, "cuda", 0)
            io.bind_ortvalue_input(name, v)
        io.bind_output(self.lm_out[0], "cpu")
        for name in self.lm_out[1:]:
            io.bind_output(name, "cuda", 0)
        self.lm.run_with_iobinding(io)
        outs = io.get_outputs()
        logits = outs[0].numpy()[:, -1, :].astype(np.float32)
        new_past = {n.replace("present", "past_key_values"): v for n, v in zip(self.lm_out[1:], outs[1:])}
        return logits, new_past

    def generate(self, text: str) -> np.ndarray:
        # tokenizer sam dokleja [START_SPEECH, START_SPEECH] (szablon post-processora)
        ids = np.array([self.tok.encode(prepare_text(text)).ids], dtype=np.int64)
        pos = np.where(ids >= START_SPEECH, 0, np.arange(ids.shape[1])[np.newaxis, :] - 1).astype(np.int64)
        emb = self._embed(ids, pos)
        emb = np.concatenate([self.cond["cond_emb"].astype(emb.dtype), emb], axis=1)

        past = {n: np.zeros((1, self.kv_heads, 0, self.kv_dim), dtype=self.kv_dtype) for n in self.kv_names}
        mask = np.ones((1, emb.shape[1]), dtype=np.int64)
        generated = [START_SPEECH]
        for step in range(self.max_new):
            emb = emb.astype(np.float16 if self.kv_dtype == np.float16 else np.float32)
            if self.lm_on_gpu:
                logits, past = self._lm_step_gpu(emb, mask, past)
                out = None
            else:
                out = self.lm.run(None, {"inputs_embeds": emb, "attention_mask": mask, **past})
                logits = out[0][:, -1, :].astype(np.float32)
            # kara za powtórzenia (jak w HF): ujemne mnożymy, dodatnie dzielimy
            prev = np.array(sorted(set(generated)))
            sc = logits[0, prev]
            logits[0, prev] = np.where(sc < 0, sc * self.rep_penalty, sc / self.rep_penalty)
            nxt = self._sample(logits[0])
            generated.append(nxt)
            if nxt == STOP_SPEECH:
                break
            if out is not None:
                for name, val in zip(self.lm_out[1:], out[1:]):
                    past[name.replace("present", "past_key_values")] = val
            emb = self._embed(np.array([[nxt]], dtype=np.int64), np.array([[step + 1]], dtype=np.int64))
            mask = np.ones((1, mask.shape[1] + 1), dtype=np.int64)

        speech = np.array([generated[1:-1] if generated[-1] == STOP_SPEECH else generated[1:]], dtype=np.int64)
        speech = np.concatenate([self.cond["prompt_token"].astype(np.int64), speech], axis=1)
        wav = self.decoder.run(None, {
            "speech_tokens": speech,
            "speaker_embeddings": self.cond["ref_x_vector"],
            "speaker_features": self.cond["prompt_feat"],
        })[0]
        self.last_tokens = len(generated) - 1
        return np.squeeze(wav).astype(np.float32)


def quantize(model_dir: Path = MODEL_DIR, block: int = 32):
    """Q4 (MatMulNBits, symetrycznie, blok 32) dla modelu językowego — ~2 GB -> ~0,35 GB."""
    import onnx
    from onnxruntime.quantization.matmul_nbits_quantizer import MatMulNBitsQuantizer
    src = model_dir / "onnx" / "language_model.onnx"
    dst = model_dir / "onnx" / "language_model_q4.onnx"
    t0 = time.perf_counter()
    q = MatMulNBitsQuantizer(onnx.load(str(src)), block_size=block, is_symmetric=True)
    q.process()
    q.model.save_model_to_file(str(dst), use_external_data_format=True)
    _log(f"Q4 gotowy w {time.perf_counter() - t0:.0f} s: {dst}")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    if sys.argv[1:2] == ["quantize"]:
        quantize()
    else:
        import soundfile as sf
        lm = sys.argv[1] if len(sys.argv) > 1 else "language_model_q4.onnx"
        text = sys.argv[2] if len(sys.argv) > 2 else "Jutro w Krakowie pochmurno, około pięciu stopni. Wieczorem może popadać, więc weź parasol."
        eng = ChatterboxOnnx(lm=lm)
        for i in range(2):
            t0 = time.perf_counter()
            wav = eng.generate(text)
            dt = time.perf_counter() - t0
            _log(f"#{i}: {len(wav) / SR:.1f} s audio w {dt:.1f} s (RTF {dt / max(len(wav) / SR, 1e-3):.2f}, {eng.last_tokens} tokenów)")
        out = Path(__file__).parent / "data" / f"tts_onnx_{Path(lm).stem}.wav"
        sf.write(out, wav, SR)
        _log(f"zapisane: {out}")
