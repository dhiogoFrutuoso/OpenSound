use serde::Serialize;
use thiserror::Error;

/// Unified, strongly-typed error boundary across all OpenSound Rust modules and Tauri IPC commands.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },

    #[error("Erro de configuração: {0}")]
    Config(String),

    #[error("Erro na biblioteca: {0}")]
    Library(String),

    #[error("Erro no motor de áudio: {0}")]
    Audio(String),

    #[error("Erro de atalho global: {0}")]
    Hotkey(String),

    #[error("Erro de download: {0}")]
    Download(String),

    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    Validation(String),

    #[error("Recurso interno temporariamente indisponível ({0}).")]
    LockPoisoned(&'static str),
}

impl AppError {
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::ser::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
