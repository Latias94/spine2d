use thiserror::Error;

/// Error type returned by `spine2d` loaders, validators, and runtime state operations.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// A value is outside the range or domain accepted by the operation.
    #[error("invalid value: {message}")]
    InvalidValue {
        /// Details of the invalid value and its expected domain.
        message: String,
    },

    /// An animation mix duration is negative or non-finite.
    #[error("invalid mix duration {value}: must be finite and >= 0")]
    InvalidMixDuration {
        /// Rejected duration in seconds.
        value: f32,
    },

    /// A loader exceeded a configured resource budget.
    #[error("load limit '{limit}' exceeded in {context}: {actual} > {max}")]
    LimitExceeded {
        /// Name of the [`crate::LoadLimits`] field that was exceeded.
        limit: &'static str,
        /// Observed size or count in the units of the limit.
        actual: usize,
        /// Configured upper bound in the same units as `actual`.
        max: usize,
        /// Asset section or object where the loader exceeded the limit.
        context: String,
    },

    /// Loaded or edited skeleton data violates a structural invariant.
    #[error("skeleton validation failed: {message}")]
    Validation {
        /// Description of the failed invariant.
        message: String,
    },

    /// An animation, skin, or skeleton belongs to a different data asset.
    #[error("skeleton data mismatch in {context}: asset belongs to a different SkeletonData")]
    SkeletonDataMismatch {
        /// Operation that detected the mismatch.
        context: &'static str,
    },

    /// No animation matches the requested name.
    #[error("unknown animation '{name}'")]
    UnknownAnimation {
        /// Requested animation name.
        name: String,
    },

    /// No skin matches the requested name.
    #[error("unknown skin '{name}'")]
    UnknownSkin {
        /// Requested skin name.
        name: String,
    },

    /// No slot matches the requested name.
    #[error("unknown slot '{name}'")]
    UnknownSlot {
        /// Requested slot name.
        name: String,
    },

    /// No bone matches the requested name.
    #[error("unknown bone '{name}'")]
    UnknownBone {
        /// Requested bone name.
        name: String,
    },

    /// An atlas document contains malformed metadata.
    #[error("failed to parse Spine atlas: {message}")]
    AtlasParse {
        /// Details of the parse failure.
        message: String,
    },

    /// A JSON skeleton is syntactically invalid or contains unsupported data.
    #[cfg(feature = "json")]
    #[error("failed to parse Spine JSON: {message}")]
    JsonParse {
        /// Parser or loader diagnostic.
        message: String,
    },

    /// A JSON color could not be decoded as hexadecimal RGB or RGBA.
    #[cfg(feature = "json")]
    #[error("invalid color '{value}' for {context}")]
    JsonInvalidColor {
        /// Field or object containing the color.
        context: String,
        /// Input color string.
        value: String,
    },

    /// A JSON timeline contains invalid interpolation data.
    #[cfg(feature = "json")]
    #[error("invalid curve for {context}: {message}")]
    JsonInvalidCurve {
        /// Timeline or key containing the curve.
        context: String,
        /// Reason the curve was rejected.
        message: String,
    },

    /// A JSON skeleton header has a missing or unsupported Spine version.
    #[cfg(feature = "json")]
    #[error("unsupported or invalid Spine version string: {value}")]
    JsonSpineVersion {
        /// Rejected version string from the export.
        value: String,
    },

    /// A binary skeleton is truncated, malformed, or contains unsupported data.
    #[cfg(feature = "binary")]
    #[error("failed to parse Spine binary: {message}")]
    BinaryParse {
        /// Decoder diagnostic.
        message: String,
    },

    /// A skeleton cannot be represented in the Spine 4.3 binary `.skel` format.
    #[cfg(feature = "binary")]
    #[error("failed to encode Spine binary: {message}")]
    BinaryEncode {
        /// Encoder diagnostic explaining which wire-format constraint was violated.
        message: String,
    },

    /// A binary skeleton header has a missing or unsupported Spine version.
    #[cfg(feature = "binary")]
    #[error("unsupported or invalid Spine version string: {value}")]
    BinarySpineVersion {
        /// Rejected version string from the export.
        value: String,
    },
}
