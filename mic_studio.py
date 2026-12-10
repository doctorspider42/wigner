"""Local settings preview. JSON lines on stdin/stdout, audio stays in memory."""
import json
import queue
import sys
import threading
from collections import deque
from pathlib import Path

import av
import numpy as np
import sounddevice as sd

from mic_audio import MicPipeline, MicSettings


def render(data, rate, settings):
    pipeline = MicPipeline(rate, settings)
    padding = np.zeros((int(rate * .12), data.shape[1]), np.float32)
    blocks = [full for _, full in pipeline.process(np.concatenate((data, padding)), settings)]
    return np.concatenate(blocks)[:round(len(data) * 48000 / rate)]


def meter(audio):
    buf = np.zeros(2048, np.float32)
    tail = audio[-len(buf):]
    if len(tail):
        buf[-len(tail):] = tail
    spectrum = np.abs(np.fft.rfft(buf * np.hanning(len(buf)))) * 4 / len(buf)
    edges = np.geomspace(60, 16000, 49) * len(buf) / 48000
    bands = [float(spectrum[int(a):max(int(a)+1, int(b))].max()) for a, b in zip(edges, edges[1:])]
    return bands, float(np.max(np.abs(audio), initial=0))


def read_clip(path):
    with av.open(path) as source:
        stream = source.streams.audio[0]
        layout = 'mono' if stream.codec_context.channels == 1 else 'stereo'
        convert = av.AudioResampler(format='fltp', layout=layout, rate=48000)
        parts, length = [], 0
        for frame in source.decode(stream):
            for f in convert.resample(frame):
                parts.append(f.to_ndarray().T)
                length += f.samples
            if length >= 30 * 48000:
                break
        parts.extend(f.to_ndarray().T for f in convert.resample(None))
        if not parts:
            raise ValueError('Plik nie zawiera dźwięku')
        return np.concatenate(parts)[:30 * 48000]


def open_player(callback):
    options = dict(channels=1, samplerate=48000, blocksize=1536,
                   latency=.032, dtype='float32', callback=callback)
    # PortAudio defaults to MME on Windows. Prefer the system's shared-mode endpoint.
    for host in sd.query_hostapis():
        if host['name'] == 'Windows WASAPI' and host['default_output_device'] >= 0:
            try:
                return sd.OutputStream(device=host['default_output_device'], **options)
            except sd.PortAudioError:
                break
    return sd.OutputStream(**options)


def run(device):
    commands = queue.Queue()
    def listen():
        try:
            for line in sys.stdin:
                commands.put(json.loads(line))
        finally:
            commands.put({'action': 'quit'})
    threading.Thread(target=listen, daemon=True).start()
    info = sd.query_devices(device, 'input')
    rate = int(info['default_samplerate'])
    frames = round(rate * .032)
    # Allow bursts from either driver and prime two blocks before consuming samples.
    monitor_blocks = deque(maxlen=8)
    primed = False
    settings = MicSettings()
    pipeline = MicPipeline(rate, settings)
    clip = signal = player = None
    clip_rate, name, cursor = rate, 'Mikrofon na żywo', 0
    view = np.zeros(2048, np.float32)
    error = ''
    def stop():
        nonlocal player, primed
        if player is not None:
            player.abort()
            player.close()
            player = None
        primed = False
        monitor_blocks.clear()
    def output(out, count, timing, flags):
        nonlocal cursor, primed
        if signal is None:
            if not primed:
                primed = len(monitor_blocks) >= 2
            if primed and monitor_blocks:
                out[:, 0] = monitor_blocks.popleft()
            else:
                primed = False
                out.fill(0)
            return
        samples = signal[cursor:cursor+count]
        out.fill(0)
        out[:len(samples), 0] = samples
        cursor += len(samples)
        if len(samples) < count:
            raise sd.CallbackStop
    with sd.InputStream(device=device, channels=min(2, info['max_input_channels']), samplerate=rate, dtype='float32') as mic:
        try:
            while True:
                raw, _ = mic.read(frames)
                if player is not None and not player.active:
                    stop()
                while not commands.empty():
                    cmd = commands.get_nowait()
                    action = cmd['action']
                    try:
                        if action == 'quit':
                            return
                        if action == 'settings':
                            new = MicSettings(**cmd['processing'])
                            settings = MicSettings(channel=new.channel) if cmd['dry'] else new
                            if clip is not None:
                                signal = render(clip, clip_rate, settings)
                        elif action == 'live':
                            stop()
                            clip = signal = None
                            name = 'Mikrofon na żywo'
                        elif action == 'file':
                            imported = read_clip(cmd['path'])
                            rendered = render(imported, 48000, settings)
                            stop()
                            clip, clip_rate, signal = imported, 48000, rendered
                            name, cursor = Path(cmd['path']).name, 0
                        elif action == 'stop':
                            stop()
                        elif action == 'play':
                            stop()
                            cursor = 0
                            player = open_player(output)
                            player.start()
                        error = ''
                    except Exception as exc:
                        error = str(exc)
                if signal is None:
                    blocks = [full for _, full in pipeline.process(raw, settings)]
                    if blocks:
                        view = np.concatenate(blocks)
                        if player is not None:
                            monitor_blocks.extend(blocks)
                else:
                    end = min(len(signal), max(2048, cursor))
                    view = signal[max(0, end-2880):end]
                bands, peak = meter(view)
                print(json.dumps(dict(bands=bands, peak=peak, name=name, playing=player is not None,
                                      fixed=clip is not None, error=error)), flush=True)
        finally:
            stop()


def resolve_input(args):
    if args == ['default']:
        return None
    host, name = args
    hosts = sd.query_hostapis()
    for i, device in enumerate(sd.query_devices()):
        if device['max_input_channels'] and device['name'] == name and hosts[device['hostapi']]['name'] == host:
            return i
    raise ValueError(f'Mikrofon {name} ({host}) jest niedostępny')


if __name__ == '__main__':
    try:
        run(resolve_input(sys.argv[1:]))
    except Exception as exc:
        print(json.dumps({'error': str(exc)}), flush=True)
