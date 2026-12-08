use thiserror::Error;

/// Error type returned by `spine2d` loaders, validators, and runtime state operations.
#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid value: {message}")]
    InvalidValue { message: String },

    #[error("invalid mix duration {value}: must be finite and >= 0")]
    InvalidMixDuration { value: f32 },

    #[error("load limit '{limit}' exceeded in {context}: {actual} > {max}")]
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
        context: String,
    },

    #[error("skeleton validation failed: {message}")]
    Validation { message: String },

    #[error("skeleton data mismatch in {context}: asset belongs to a different SkeletonData")]
    SkeletonDataMismatch { context: &'static str },

    #[error("unknown animation '{name}'")]
    UnknownAnimation { name: String },

    #[error("unknown skin '{name}'")]
    UnknownSkin { name: String },

    #[error("unknown slot '{name}'")]
    UnknownSlot { name: String },

    #[error("unknown bone '{name}'")]
    UnknownBone { name: String },

    #[error("failed to parse Spine atlas: {message}")]
    AtlasParse { message: String },

    #[cfg(feature = "json")]
    #[error("failed to parse Spine JSON: {message}")]
    JsonParse { message: String },

    #[cfg(feature = "json")]
    #[error("invalid color '{value}' for {context}")]
    JsonInvalidColor { context: String, value: String },

    #[cfg(feature = "json")]
    #[error("invalid curve for {context}: {message}")]
    JsonInvalidCurve { context: String, message: String },

    #[cfg(feature = "json")]
    #[error("unsupported or invalid Spine version string: {value}")]
    JsonSpineVersion { value: String },

    #[cfg(feature = "binary")]
    #[error("failed to parse Spine binary: {message}")]
    BinaryParse { message: String },

    #[cfg(feature = "binary")]
    #[error("unsupported or invalid Spine version string: {value}")]
    BinarySpineVersion { value: String },
}
