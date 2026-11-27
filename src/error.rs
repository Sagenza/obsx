use serde::Serialize;
use serde_json::{Value, json};

pub type Result<T> = std::result::Result<T, ObsxError>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsxError {
    pub code: String,
    pub message: String,
    pub http_status: u16,
    #[serde(skip_serializing)]
    pub exit_code: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl ObsxError {
    pub fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        http_status: u16,
        exit_code: u8,
    ) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            http_status,
            exit_code,
            details: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("INVALID_INPUT", message, 400, 4)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("NOT_FOUND", message, 404, 3)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new("CONFLICT", message, 409, 9)
    }

    pub fn app_required(message: impl Into<String>) -> Self {
        Self::new("APP_REQUIRED", message, 412, 5)
    }

    pub fn app_unavailable(message: impl Into<String>) -> Self {
        Self::new("APP_UNAVAILABLE", message, 503, 6)
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new("UNSUPPORTED", message, 422, 10)
    }

    pub fn io(action: &str, path: &std::path::Path, error: std::io::Error) -> Self {
        Self::new(
            "IO_ERROR",
            format!("{action} {}: {error}", path.display()),
            500,
            7,
        )
    }

    pub fn as_json(&self) -> Value {
        json!({
            "ok": false,
            "schemaVersion": 1,
            "error": self,
        })
    }
}

impl From<serde_json::Error> for ObsxError {
    fn from(value: serde_json::Error) -> Self {
        Self::invalid(format!("JSON error: {value}"))
    }
}

impl From<serde_yaml::Error> for ObsxError {
    fn from(value: serde_yaml::Error) -> Self {
        Self::invalid(format!("YAML error: {value}"))
    }
}
