use std::fmt;

pub type Result<T> = std::result::Result<T, AndromedaError>;

#[derive(Debug)]
pub enum AndromedaError {
    Config(String),
    Guardrail(String),
    SdkNotFound(String),
    Runtime(String),
    Adb(String),
    Process(String),
    Timeout(String),
    Io(std::io::Error),
}

impl fmt::Display for AndromedaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(msg) => write!(f, "Configuration error: {msg}"),
            Self::Guardrail(msg) => write!(f, "Resource guardrail blocked action: {msg}"),
            Self::SdkNotFound(msg) => write!(f, "Android SDK error: {msg}"),
            Self::Runtime(msg) => write!(f, "Runtime error: {msg}"),
            Self::Adb(msg) => write!(f, "ADB error: {msg}"),
            Self::Process(msg) => write!(f, "Process supervision error: {msg}"),
            Self::Timeout(msg) => write!(f, "Timeout: {msg}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl std::error::Error for AndromedaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for AndromedaError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

