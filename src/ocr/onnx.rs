//! Runs the networks with ONNX Runtime, the library of Microsoft, which goes inside the program.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use ort::environment::Environment;
use ort::ep;
use ort::session::Session;
use ort::session::builder::{GraphOptimizationLevel, SessionBuilder};
use ort::value::TensorRef;

use crate::ocr::reader::{Batching, Network, NetworkError, PageReader, Tensor};

/// Most sizes open at the same time: each one takes memory of the graphics card.
const MOST_SIZES: usize = 12;

/// The network that reads the diagrams.
const SQUARES: &[u8] = include_bytes!("../../models/squares.onnx");

/// What runs the networks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// The graphics card, of any brand, with DirectML. Only in Windows.
    Graphics,
    /// The processor.
    Processor,
}

/// The only environment that ONNX Runtime allows in a program, kept until the end: it cannot be made again.
static ENVIRONMENT: Mutex<Option<Environment>> = Mutex::new(None);

/// ONNX Runtime, ready to open networks.
pub struct Runtime {
    environment: Environment,
}

impl Runtime {
    /// Starts ONNX Runtime, the first time.
    ///
    /// # Errors
    ///
    /// When it cannot start.
    pub fn start() -> Result<Self, NetworkError> {
        let failed = |e: ort::Error| NetworkError::new(format!("ONNX Runtime cannot start: {e}"));
        let mut started = ENVIRONMENT.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(environment) = &*started {
            return Ok(Self { environment: environment.clone() });
        }
        let environment = ort::init().with_name("chess-pdf-pgn").with_telemetry(false).build().map_err(failed)?;
        *started = Some(environment.clone());
        Ok(Self { environment })
    }

    /// A reader with the network of the text, from its bytes, and the one of the diagrams, which comes with this library.
    ///
    /// # Errors
    ///
    /// When it is not a network or the device cannot run it.
    pub fn reader(&self, text: Vec<u8>, device: Device) -> Result<PageReader, NetworkError> {
        let text = self.network(text, device)?;
        let squares = self.network(SQUARES.to_vec(), device)?;
        let batching = match device {
            Device::Graphics => Batching::GROUPED,
            Device::Processor => Batching::SINGLE,
        };
        Ok(PageReader::new(Box::new(text), Box::new(squares), batching))
    }

    /// Opens a network from its bytes.
    ///
    /// # Errors
    ///
    /// When it is not a network or the device cannot run it.
    pub fn network(&self, bytes: Vec<u8>, device: Device) -> Result<OnnxNetwork, NetworkError> {
        let mut network = OnnxNetwork {
            environment: self.environment.clone(),
            bytes,
            device,
            sessions: HashMap::new(),
            used: Vec::new(),
        };
        let failed = |e: ort::Error| NetworkError::new(format!("the network cannot be opened: {e}"));
        let session = network.open(None).map_err(failed)?;
        if device == Device::Processor {
            network.sessions.insert(None, session);
        }
        Ok(network)
    }
}

#[cfg(windows)]
fn in_graphics_card(builder: SessionBuilder) -> ort::Result<SessionBuilder> {
    use ort::ep::directml::PerformancePreference;

    let card = ep::DirectML::default().with_performance_preference(PerformancePreference::HighPerformance);
    // DirectML does not accept the memory pattern and the parallel execution
    let builder = builder.with_memory_pattern(false)?.with_parallel_execution(false)?;
    Ok(builder.with_execution_providers([card.build().error_on_failure()])?)
}

#[cfg(not(windows))]
fn in_graphics_card(_: SessionBuilder) -> ort::Result<SessionBuilder> {
    Err(ort::Error::new("the graphics card is only used in Windows"))
}

/// Number of lines and width of a group of lines.
type Size = (usize, usize);

/// A network of ONNX Runtime.
pub struct OnnxNetwork {
    environment: Environment,
    bytes: Vec<u8>,
    device: Device,
    /// A graphics card is several times faster when a network is opened for inputs of one size only: one for each.
    sessions: HashMap<Option<Size>, Session>,
    /// The sizes in the order in which they were used, the last one at the end.
    used: Vec<Option<Size>>,
}

impl OnnxNetwork {
    fn open(&self, size: Option<Size>) -> ort::Result<Session> {
        let mut builder =
            Session::builder(&self.environment)?.with_optimization_level(GraphOptimizationLevel::Level3)?;
        if self.device == Device::Graphics {
            builder = in_graphics_card(builder)?;
        } else {
            builder = builder.with_execution_providers([ep::CPU::default().build()])?;
        }
        if let Some((lines, width)) = size {
            builder = builder.with_dimension_override("n", lines as i64)?.with_dimension_override("w", width as i64)?;
        }
        builder.commit_from_memory(&self.bytes)
    }

    fn scores(&mut self, input: &Tensor) -> ort::Result<Tensor> {
        let size = (self.device == Device::Graphics).then(|| (input.shape[0], input.shape[input.shape.len() - 1]));
        self.used.retain(|&s| s != size);
        if !self.sessions.contains_key(&size) {
            while self.used.len() >= MOST_SIZES {
                self.sessions.remove(&self.used.remove(0));
            }
            let session = self.open(size)?;
            self.sessions.insert(size, session);
        }
        self.used.push(size);
        let session = self.sessions.get_mut(&size).expect("just opened");
        let value = TensorRef::from_array_view((input.shape.clone(), input.data.as_slice()))?;
        let outputs = session.run(ort::inputs![value])?;
        let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;
        Ok(Tensor { shape: shape.iter().map(|&n| n as usize).collect(), data: data.to_vec() })
    }
}

impl Network for OnnxNetwork {
    fn run(&mut self, input: Tensor) -> Result<Tensor, NetworkError> {
        let first = self.scores(&input);
        let scores = if first.is_err() && self.used.len() > 1 {
            // most likely there is no memory left: start again with this size only
            self.sessions.clear();
            self.used.clear();
            self.scores(&input)
        } else {
            first
        };
        scores.map_err(|e| NetworkError::new(format!("the network failed: {e}")))
    }
}
