//! Startup self-test used by the Android emulator CI job. It writes a small
//! report to app storage and logcat; normal phone launches are unaffected.

use cpal::{FromSample, SizedSample};
use std::{
    fs,
    sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering}},
    time::Duration,
};

fn test_audio() -> (bool, String) {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let host_name = host.id().name().to_owned();
    let Some(device) = host.default_output_device() else {
        return (false, format!("no default output device (host {host_name})"));
    };
    let device_name = device.to_string();
    let supported = match device.default_output_config() {
        Ok(config) => config,
        Err(error) => {
            return (false, format!("device {device_name} ({host_name}): no default config: {error}"));
        }
    };
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let channels = usize::from(config.channels);
    let sample_rate = config.sample_rate as f32;
    let logged_channels = config.channels;
    let logged_rate = config.sample_rate;
    let frames = Arc::new(AtomicUsize::new(0));
    let errors = Arc::new(Mutex::new(Vec::<String>::new()));

    fn build<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        channels: usize,
        sample_rate: f32,
        frames: Arc<AtomicUsize>,
        errors: Arc<Mutex<Vec<String>>>,
    ) -> Result<cpal::Stream, String> {
        let error_sink = Arc::clone(&errors);
        let stream = device
            .build_output_stream(
                config,
                move |output: &mut [T], _| {
                    let base = frames.fetch_add(output.len(), Ordering::Relaxed);
                    for (index, sample) in output.iter_mut().enumerate() {
                        let frame = ((base + index) / channels) as f32;
                        let value = (std::f32::consts::TAU * 440.0 * frame / sample_rate).sin() * 0.05;
                        *sample = T::from_sample(value);
                    }
                },
                move |error| {
                    if let Ok(mut guard) = error_sink.lock() {
                        guard.push(error.to_string());
                    }
                },
                None,
            )
            .map_err(|error| error.to_string())?;
        stream.play().map_err(|error| error.to_string())?;
        Ok(stream)
    }

    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, config.clone(), channels, sample_rate, Arc::clone(&frames), Arc::clone(&errors)),
        cpal::SampleFormat::I16 => build::<i16>(&device, config.clone(), channels, sample_rate, Arc::clone(&frames), Arc::clone(&errors)),
        cpal::SampleFormat::U16 => build::<u16>(&device, config, channels, sample_rate, Arc::clone(&frames), Arc::clone(&errors)),
        other => Err(format!("unsupported output format {other}")),
    };
    let stream = match stream {
        Ok(stream) => stream,
        Err(error) => {
            return (false, format!("device {device_name} ({host_name}), format {format}: {error}"));
        }
    };
    for _ in 0..150 {
        if frames.load(Ordering::Relaxed) > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let count = frames.load(Ordering::Relaxed);
    drop(stream);
    let errors = errors.lock().map(|guard| guard.clone()).unwrap_or_default();
    let ok = count > 0 && errors.is_empty();
    let message = format!(
        "device={device_name} host={host_name} format={format} channels={} rate={} frames={count} errors={errors:?}",
        logged_channels, logged_rate
    );
    (ok, message)
}

fn timestamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "?".into())
}

fn write_report(report: &str) {
    let mut targets = Vec::new();
    if let Ok(directory) = crate::platform::config_directory() {
        let _ = fs::create_dir_all(&directory);
        targets.push(directory.join("selftest-report.txt"));
    }
    if let Some(directory) = crate::platform::android_storage_directory() {
        let _ = fs::create_dir_all(&directory);
        targets.push(directory.join("selftest-report.txt"));
    }
    for target in targets {
        let _ = fs::write(&target, report);
        eprintln!("VokalEditSelftest: report written to {}", target.display());
    }
}

pub(crate) fn start() {
    let _ = std::thread::Builder::new().name("vokaledit-selftest".into()).spawn(|| {
        std::thread::sleep(Duration::from_secs(3));
        let mut lines = vec![format!("VokalEdit Android self-test at {}", timestamp())];
        lines.push(format!(
            "paths: internal={:?} external={:?}",
            crate::platform::android_storage_directory(),
            crate::platform::config_directory()
        ));
        let (audio_ok, audio) = test_audio();
        lines.push(format!("AUDIO {}: {audio}", if audio_ok { "PASS" } else { "FAIL" }));
        let (r1_ok, r1) = match crate::synthesis::r1_std::selftest_native() {
            Ok(message) => (true, message),
            Err(error) => (false, error),
        };
        lines.push(format!("R1_NATIVE {}: {r1}", if r1_ok { "PASS" } else { "FAIL" }));
        lines.push(
            "R1_VOICE_BANK BLOCKED: no R1 voice bank or std-resources language pack is available in CI; only the native renderer can be exercised.".into(),
        );
        lines.push(
            "FLAT BLOCKED: no Flat voice bank or DNNI model files are available in CI; real Flat voice synthesis needs user-supplied bank/models.".into(),
        );
        let report = lines.join("\n") + "\n";
        for line in report.lines() {
            eprintln!("VokalEditSelftest: {line}");
        }
        write_report(&report);
    });
}
