//! snowkite-dictation: what is dictated, heard on this computer with the model in the folder DICTATION_MODEL names, by
//! sherpa-onnx. The server starts it when the microphone is opened and ends it once nobody talks.

use std::path::PathBuf;
use std::process::ExitCode;

use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig};

/// The recogniser of the model in `model`, none when it cannot be loaded.
fn recognizer(model: &std::path::Path) -> Option<OfflineRecognizer> {
    let file = |name: &str| Some(model.join(name).to_string_lossy().into_owned());
    let mut config = OfflineRecognizerConfig::default();
    config.feat_config.sample_rate = 16_000;
    config.feat_config.feature_dim = 80;
    let heard = &mut config.model_config;
    heard.transducer.encoder = file("encoder.int8.onnx");
    heard.transducer.decoder = file("decoder.int8.onnx");
    heard.transducer.joiner = file("joiner.int8.onnx");
    heard.tokens = file("tokens.txt");
    let processors = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    heard.num_threads = (processors / 2).clamp(1, 4) as i32;
    heard.provider = Some("cpu".to_owned());
    heard.model_type = Some("nemo_transducer".to_owned());
    OfflineRecognizer::create(&config)
}

fn main() -> ExitCode {
    snowkite_dictation::end_with_stdin();
    let model = PathBuf::from(std::env::var_os("DICTATION_MODEL").unwrap_or_default());
    let Some(recognizer) = recognizer(&model) else {
        eprintln!("snowkite-dictation: cannot load the model in {}", model.display());
        return ExitCode::FAILURE;
    };
    let hear = move |rate, samples: &[f32]| {
        let stream = recognizer.create_stream();
        stream.accept_waveform(rate, samples);
        recognizer.decode(&stream);
        Some(stream.get_result()?.text.trim().to_owned())
    };
    if let Err(error) = snowkite_dictation::run(hear) {
        eprintln!("snowkite-dictation: {error}");
    }
    ExitCode::FAILURE
}
