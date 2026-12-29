use super::*;

#[inline]
pub(super) fn search_next_frame<T>(
    frames: &[T],
    target: f32,
    frame_time: impl Fn(&T) -> f32,
) -> usize {
    for (idx, frame) in frames.iter().enumerate().skip(1) {
        if frame_time(frame) > target {
            return idx;
        }
    }
    frames.len()
}

#[inline]
pub(super) fn search_frame_index<T>(
    frames: &[T],
    target: f32,
    frame_time: impl Fn(&T) -> f32,
) -> usize {
    search_next_frame(frames, target, frame_time).saturating_sub(1)
}

// Source order is observable for unsorted timelines. Find the first later
// key in that order and hold the last key when there is no following span.
#[inline]
fn frame_span<T>(
    frames: &[T],
    time: f32,
    frame_time: impl Fn(&T) -> f32,
) -> (usize, &T, Option<&T>) {
    let index = search_frame_index(frames, time, frame_time);
    (index, &frames[index], frames.get(index + 1))
}

pub(super) fn sample_float(frames: &[FloatFrame], time: f32) -> f32 {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return prev.value;
    };
    curve_value(
        prev.curve, time, prev.time, prev.value, next.time, next.value,
    )
}

pub(super) fn sample_rotate(frames: &[RotateFrame], time: f32) -> f32 {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return prev.angle;
    };
    curve_value(
        prev.curve, time, prev.time, prev.angle, next.time, next.angle,
    )
}

pub(super) fn sample_vec2(frames: &[Vec2Frame], time: f32) -> (f32, f32) {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return (prev.x, prev.y);
    };
    (
        curve_value(prev.curve[0], time, prev.time, prev.x, next.time, next.x),
        curve_value(prev.curve[1], time, prev.time, prev.y, next.time, next.y),
    )
}

pub(super) fn sample_color(frames: &[crate::ColorFrame], time: f32) -> [f32; 4] {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return prev.color;
    };
    [
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.color[0],
            next.time,
            next.color[0],
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.color[1],
            next.time,
            next.color[1],
        ),
        curve_value(
            prev.curve[2],
            time,
            prev.time,
            prev.color[2],
            next.time,
            next.color[2],
        ),
        curve_value(
            prev.curve[3],
            time,
            prev.time,
            prev.color[3],
            next.time,
            next.color[3],
        ),
    ]
}

pub(super) fn sample_rgb(frames: &[crate::RgbFrame], time: f32) -> [f32; 3] {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return prev.color;
    };
    [
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.color[0],
            next.time,
            next.color[0],
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.color[1],
            next.time,
            next.color[1],
        ),
        curve_value(
            prev.curve[2],
            time,
            prev.time,
            prev.color[2],
            next.time,
            next.color[2],
        ),
    ]
}

pub(super) fn sample_alpha(frames: &[crate::AlphaFrame], time: f32) -> f32 {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return prev.alpha;
    };
    curve_value(
        prev.curve, time, prev.time, prev.alpha, next.time, next.alpha,
    )
}

pub(super) fn sample_rgba2(frames: &[crate::Rgba2Frame], time: f32) -> ([f32; 4], [f32; 3]) {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return (prev.light, prev.dark);
    };
    (
        [
            curve_value(
                prev.curve[0],
                time,
                prev.time,
                prev.light[0],
                next.time,
                next.light[0],
            ),
            curve_value(
                prev.curve[1],
                time,
                prev.time,
                prev.light[1],
                next.time,
                next.light[1],
            ),
            curve_value(
                prev.curve[2],
                time,
                prev.time,
                prev.light[2],
                next.time,
                next.light[2],
            ),
            curve_value(
                prev.curve[3],
                time,
                prev.time,
                prev.light[3],
                next.time,
                next.light[3],
            ),
        ],
        [
            curve_value(
                prev.curve[4],
                time,
                prev.time,
                prev.dark[0],
                next.time,
                next.dark[0],
            ),
            curve_value(
                prev.curve[5],
                time,
                prev.time,
                prev.dark[1],
                next.time,
                next.dark[1],
            ),
            curve_value(
                prev.curve[6],
                time,
                prev.time,
                prev.dark[2],
                next.time,
                next.dark[2],
            ),
        ],
    )
}

pub(super) fn sample_rgb2(frames: &[crate::Rgb2Frame], time: f32) -> ([f32; 3], [f32; 3]) {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return (prev.light, prev.dark);
    };
    (
        [
            curve_value(
                prev.curve[0],
                time,
                prev.time,
                prev.light[0],
                next.time,
                next.light[0],
            ),
            curve_value(
                prev.curve[1],
                time,
                prev.time,
                prev.light[1],
                next.time,
                next.light[1],
            ),
            curve_value(
                prev.curve[2],
                time,
                prev.time,
                prev.light[2],
                next.time,
                next.light[2],
            ),
        ],
        [
            curve_value(
                prev.curve[3],
                time,
                prev.time,
                prev.dark[0],
                next.time,
                next.dark[0],
            ),
            curve_value(
                prev.curve[4],
                time,
                prev.time,
                prev.dark[1],
                next.time,
                next.dark[1],
            ),
            curve_value(
                prev.curve[5],
                time,
                prev.time,
                prev.dark[2],
                next.time,
                next.dark[2],
            ),
        ],
    )
}

pub(super) fn sample_ik(frames: &[crate::IkFrame], time: f32) -> (f32, f32, usize) {
    let (frame_index, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return (prev.mix, prev.softness, frame_index);
    };
    (
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.mix,
            next.time,
            next.mix,
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.softness,
            next.time,
            next.softness,
        ),
        frame_index,
    )
}

pub(super) fn sample_transform_mix(
    frames: &[crate::TransformFrame],
    time: f32,
) -> (f32, f32, f32, f32, f32, f32) {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return (
            prev.mix_rotate,
            prev.mix_x,
            prev.mix_y,
            prev.mix_scale_x,
            prev.mix_scale_y,
            prev.mix_shear_y,
        );
    };
    (
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.mix_rotate,
            next.time,
            next.mix_rotate,
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.mix_x,
            next.time,
            next.mix_x,
        ),
        curve_value(
            prev.curve[2],
            time,
            prev.time,
            prev.mix_y,
            next.time,
            next.mix_y,
        ),
        curve_value(
            prev.curve[3],
            time,
            prev.time,
            prev.mix_scale_x,
            next.time,
            next.mix_scale_x,
        ),
        curve_value(
            prev.curve[4],
            time,
            prev.time,
            prev.mix_scale_y,
            next.time,
            next.mix_scale_y,
        ),
        curve_value(
            prev.curve[5],
            time,
            prev.time,
            prev.mix_shear_y,
            next.time,
            next.mix_shear_y,
        ),
    )
}

pub(super) fn sample_path_mix(frames: &[crate::PathMixFrame], time: f32) -> (f32, f32, f32) {
    let (_, prev, next) = frame_span(frames, time, |f| f.time);
    let Some(next) = next else {
        return (prev.mix_rotate, prev.mix_x, prev.mix_y);
    };
    (
        curve_value(
            prev.curve[0],
            time,
            prev.time,
            prev.mix_rotate,
            next.time,
            next.mix_rotate,
        ),
        curve_value(
            prev.curve[1],
            time,
            prev.time,
            prev.mix_x,
            next.time,
            next.mix_x,
        ),
        curve_value(
            prev.curve[2],
            time,
            prev.time,
            prev.mix_y,
            next.time,
            next.mix_y,
        ),
    )
}

pub(super) fn curve_value(
    curve: Curve,
    time: f32,
    time1: f32,
    value1: f32,
    time2: f32,
    value2: f32,
) -> f32 {
    let denom = time2 - time1;
    if denom.abs() <= 1.0e-12 {
        return value2;
    }

    match curve {
        Curve::Linear => {
            let t = (time - time1) / denom;
            value1 + (value2 - value1) * t
        }
        Curve::Stepped => value1,
        Curve::Bezier { cx1, cy1, cx2, cy2 } => {
            bezier_value(time, time1, value1, cx1, cy1, cx2, cy2, time2, value2)
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "matches upstream CurveTimeline::getBezierValue formula"
)]
fn bezier_value(
    time: f32,
    time1: f32,
    value1: f32,
    cx1: f32,
    cy1: f32,
    cx2: f32,
    cy2: f32,
    time2: f32,
    value2: f32,
) -> f32 {
    const BEZIER_SIZE: usize = 18;

    let tmpx = (time1 - cx1 * 2.0 + cx2) * 0.03;
    let tmpy = (value1 - cy1 * 2.0 + cy2) * 0.03;
    let dddx = ((cx1 - cx2) * 3.0 - time1 + time2) * 0.006;
    let dddy = ((cy1 - cy2) * 3.0 - value1 + value2) * 0.006;
    let mut ddx = tmpx * 2.0 + dddx;
    let mut ddy = tmpy * 2.0 + dddy;
    let mut dx = (cx1 - time1) * 0.3 + tmpx + dddx * 0.16666667;
    let mut dy = (cy1 - value1) * 0.3 + tmpy + dddy * 0.16666667;

    let mut x = time1 + dx;
    let mut y = value1 + dy;

    let mut points = [0.0f32; BEZIER_SIZE];
    for i in (0..BEZIER_SIZE).step_by(2) {
        points[i] = x;
        points[i + 1] = y;
        dx += ddx;
        dy += ddy;
        ddx += dddx;
        ddy += dddy;
        x += dx;
        y += dy;
    }

    if points[0] > time {
        let denom = points[0] - time1;
        if denom.abs() <= 1.0e-12 {
            return value1;
        }
        return value1 + (time - time1) / denom * (points[1] - value1);
    }

    for i in (2..BEZIER_SIZE).step_by(2) {
        if points[i] >= time {
            let px = points[i - 2];
            let py = points[i - 1];
            let denom = points[i] - px;
            if denom.abs() <= 1.0e-12 {
                return py;
            }
            return py + (time - px) / denom * (points[i + 1] - py);
        }
    }

    let px = points[BEZIER_SIZE - 2];
    let py = points[BEZIER_SIZE - 1];
    let denom = time2 - px;
    if denom.abs() <= 1.0e-12 {
        return py;
    }
    py + (time - px) / denom * (value2 - py)
}
