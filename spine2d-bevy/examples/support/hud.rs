use bevy::prelude::*;

#[derive(Component)]
pub(super) struct Status;

pub(super) fn spawn(commands: &mut Commands, title: &str, status: &str, controls: &str) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(14),
                left: px(14),
                max_width: percent(90),
                padding: UiRect::axes(px(14), px(10)),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                border_radius: BorderRadius::all(px(12)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.04, 0.06, 0.08, 0.91)),
        ))
        .with_children(|panel| {
            panel.spawn(label(title, 17.0, Color::srgb(0.94, 0.97, 1.0)));
            panel.spawn((label(status, 15.0, Color::srgb(0.83, 0.89, 0.94)), Status));
            panel.spawn(label(controls, 13.0, Color::srgb(0.64, 0.76, 0.84)));
        });
}

fn label(text: &str, font_size: f32, color: Color) -> (Text, TextFont, TextColor) {
    (
        Text::new(text),
        TextFont::from_font_size(font_size),
        TextColor(color),
    )
}
