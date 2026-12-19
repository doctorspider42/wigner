"""Cohere na zdalnym GPU. Ten sam protokół i cykl życia co Whisper."""
import argparse
from pathlib import Path

from whisper_worker import serve


def load_cohere(full=False):
    import torch
    from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor

    if torch.backends.mps.is_available():
        device = "mps"
    elif torch.cuda.is_available():
        device = "cuda"
    else:
        raise RuntimeError("Cohere wymaga MPS lub CUDA")
    path = Path(__file__).resolve().with_name("cohere-full" if full else "cohere-nano")
    processor = AutoProcessor.from_pretrained(path, local_files_only=True)
    model = AutoModelForSpeechSeq2Seq.from_pretrained(
        path, dtype=torch.float16, local_files_only=True).to(device).eval()

    @torch.inference_mode()
    def recognize(audio, language="pl", context=None, word_times=False, quick=False):
        if not len(audio):
            return []
        inputs = processor.apply_transcription_request(
            [audio], language=language, transcript_mode="verbatim").to(device, dtype=torch.float16)
        output = model.generate(**inputs, return_dict_in_generate=True, output_scores=True)
        kwargs = {"audio_chunk_index": inputs["audio_chunk_index"]} if "audio_chunk_index" in inputs else {}
        text = processor.decode(output.sequences, skip_special_tokens=True, **kwargs)[0].strip()
        if not text:
            return []
        score = 0.0
        if output.scores:
            values = model.compute_transition_scores(output.sequences, output.scores, normalize_logits=True)[0]
            values = values[torch.isfinite(values)]
            if values.numel():
                score = float(values.mean())
        return [[0, len(audio) / 16000, text, 0.0, score, []]]

    return recognize, device


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--full", action="store_true")
    full = parser.parse_args().full
    serve("cohere-transcribe-2" if full else "cohere-transcribe-2-nano", lambda: load_cohere(full))
