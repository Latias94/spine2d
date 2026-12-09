/// Keyframe interpolation curve matching Spine 4.3 curve semantics.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub enum Curve {
    /// Interpolates values at a constant rate between adjacent keys.
    #[default]
    Linear,
    /// Holds the earlier value until the next key.
    Stepped,
    /// Uses a cubic B茅zier segment between the two keyframes.
    Bezier {
        /// First control point's time in seconds.
        cx1: f32,
        /// First control point's ordinate in the interpolated channel's units.
        cy1: f32,
        /// Second control point's time in seconds.
        cx2: f32,
        /// Second control point's ordinate in the interpolated channel's units.
        cy2: f32,
    },
}
