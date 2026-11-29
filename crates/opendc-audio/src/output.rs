//! The sound device. Where there is none, or it cannot be opened, the game
//! goes on without sound.

#[cfg(not(target_arch = "wasm32"))]
mod device {
    use std::sync::{Arc, Mutex, PoisonError};

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};

    use crate::Mixer;

    pub struct Output {
        mixer: Arc<Mutex<Mixer>>,
        _stream: cpal::Stream,
    }

    fn stream<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: StreamConfig,
        mixer: Arc<Mutex<Mixer>>,
    ) -> Result<cpal::Stream, String> {
        let channels = usize::from(config.channels);
        let mut made = Vec::new();
        device
            .build_output_stream(
                config,
                move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
                    made.resize(out.len(), 0.0);
                    mixer
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .fill(&mut made, channels);
                    for (out, &sample) in out.iter_mut().zip(&made) {
                        *out = T::from_sample(sample);
                    }
                },
                |error| log::debug!("sound: {error}"),
                None,
            )
            .map_err(|e| e.to_string())
    }

    impl Output {
        /// Opens the usual device and plays what the mixer makes, which is
        /// made for the device's sample rate.
        pub fn open(make: impl FnOnce(f32) -> Mixer) -> Result<Self, String> {
            let device = cpal::default_host()
                .default_output_device()
                .ok_or("there is no sound device")?;
            let supported = device.default_output_config().map_err(|e| e.to_string())?;
            let format = supported.sample_format();
            let config: StreamConfig = supported.into();
            let mixer = Arc::new(Mutex::new(make(config.sample_rate as f32)));
            let shared = mixer.clone();
            let stream = match format {
                SampleFormat::F32 => stream::<f32>(&device, config, shared),
                SampleFormat::I16 => stream::<i16>(&device, config, shared),
                SampleFormat::U16 => stream::<u16>(&device, config, shared),
                SampleFormat::I32 => stream::<i32>(&device, config, shared),
                other => Err(format!("the device wants samples of kind {other}")),
            }?;
            stream.play().map_err(|e| e.to_string())?;
            Ok(Self {
                mixer,
                _stream: stream,
            })
        }

        pub fn with<T>(&self, work: impl FnOnce(&mut Mixer) -> T) -> T {
            work(&mut self.mixer.lock().unwrap_or_else(PoisonError::into_inner))
        }
    }
}

/// The browser demo has no sound.
#[cfg(target_arch = "wasm32")]
mod device {
    use crate::Mixer;

    pub struct Output {
        mixer: std::cell::RefCell<Mixer>,
    }

    impl Output {
        pub fn open(_make: impl FnOnce(f32) -> Mixer) -> Result<Self, String> {
            Err("this build has no sound".into())
        }

        pub fn with<T>(&self, work: impl FnOnce(&mut Mixer) -> T) -> T {
            work(&mut self.mixer.borrow_mut())
        }
    }
}

pub use device::Output;
