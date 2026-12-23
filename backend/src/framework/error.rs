use axum::http::StatusCode;
use std::fmt;

pub const BUSY_MESSAGE: &str = "已有客户端测试或实例操作正在执行，请等待完成后重试。";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    NotFound,
    Conflict,
    InvalidInput,
}

impl ErrorKind {
    pub fn status(self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Conflict => StatusCode::CONFLICT,
            Self::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        }
    }
}

#[derive(Debug)]
pub struct Failure {
    pub kind: ErrorKind,
    pub message: String,
}

impl Failure {
    pub fn not_found(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self {
            kind: ErrorKind::NotFound,
            message: message.into(),
        })
    }

    pub fn conflict(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self {
            kind: ErrorKind::Conflict,
            message: message.into(),
        })
    }

    pub fn invalid_input(message: impl Into<String>) -> anyhow::Error {
        anyhow::Error::new(Self {
            kind: ErrorKind::InvalidInput,
            message: message.into(),
        })
    }

    pub fn busy() -> anyhow::Error {
        Self::conflict(BUSY_MESSAGE)
    }

    pub fn status(&self) -> StatusCode {
        self.kind.status()
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}
