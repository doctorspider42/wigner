use std::io::{self, BufRead, Write};

use ptts::checkpoint::{Checkpoint, ResolveOptions};
use ptts::preprocess::Lang;
use ptts::synth::{DeviceKind, Quant, SpeechOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("missing checkpoint directory")?;
    let checkpoint = Checkpoint::locate(&path, ResolveOptions { quant: Quant::Q80, weights: None })?;
    let cuda = std::env::args().nth(2).as_deref() == Some("cuda");
    let device = if cuda { DeviceKind::Cuda } else { DeviceKind::Cpu };
    let mut synth = checkpoint.builder(Lang::Pl).device(device).build()?;
    checkpoint.register_voices(&mut synth);
    let mut output = io::BufWriter::new(io::stdout().lock());
    if cuda {
        writeln!(output, "{}", serde_json::to_string(&(synth.sample_rate(), synth.voices(), synth.device_name()))?)?;
    } else {
        writeln!(output, "{}", serde_json::to_string(&(synth.sample_rate(), synth.voices()))?)?;
    }
    output.flush()?;
    // Each [text, voice] produces a length in bytes followed by mono little-endian f32 PCM.
    for line in io::stdin().lock().lines() {
        let (text, voice): (String, String) = serde_json::from_str(&line?)?;
        match synth.say_with(&text, &SpeechOptions::default().voice(voice)) {
            Ok(samples) => {
                writeln!(output, "{}", samples.len() * 4)?;
                for sample in samples {
                    output.write_all(&sample.to_le_bytes())?;
                }
            }
            Err(error) => writeln!(output, "{}", serde_json::to_string(&error.to_string())?)?,
        }
        output.flush()?;
    }
    Ok(())
}
