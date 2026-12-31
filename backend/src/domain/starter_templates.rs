//! The ready templates a new install starts with, so versions work on day one.

use crate::domain::composition::{
    CanvasBackground, CompositionDocument, LayerSpec, SourceVideoLayer,
};

enum Back {
    Blur,
    Color(&'static str),
}

/// "contain" boxes are tall enough that a portrait source is not shrunk to a strip.
/// name, canvas, background, video (width, height, centre y), fit, corner radius
type Starter = (
    &'static str,
    (u32, u32),
    Back,
    (f32, f32, f32),
    &'static str,
    f32,
);

/// Bump when a layout below changes, so untouched copies are refreshed.
pub const LAYOUT_VERSION: u32 = 2;

const STARTERS: [Starter; 6] = [
    (
        "طولي بخلفية مموهة",
        (1080, 1920),
        Back::Blur,
        (1.0, 0.75, 0.5),
        "contain",
        0.0,
    ),
    (
        "طولي مالي الشاشة",
        (1080, 1920),
        Back::Color("#000000"),
        (1.0, 1.0, 0.5),
        "cover",
        0.0,
    ),
    (
        "طولي كارت داكن",
        (1080, 1920),
        Back::Color("#101018"),
        (0.92, 0.45, 0.45),
        "cover",
        0.05,
    ),
    (
        "مربع بخلفية مموهة",
        (1080, 1080),
        Back::Blur,
        (1.0, 0.92, 0.5),
        "contain",
        0.0,
    ),
    (
        "عرضي بإطار",
        (1920, 1080),
        Back::Color("#101018"),
        (0.92, 0.92, 0.5),
        "contain",
        0.04,
    ),
    (
        "عرضي بخلفية مموهة",
        (1920, 1080),
        Back::Blur,
        (0.85, 0.85, 0.5),
        "contain",
        0.03,
    ),
];

pub fn starter_templates(created_at: &str) -> Vec<CompositionDocument> {
    STARTERS
        .iter()
        .enumerate()
        .map(
            |(i, (name, (width, height), back, (w, h, y), fit, radius))| {
                let mut doc = CompositionDocument::neutral();
                doc.template_id = format!("starter-{}", i + 1);
                doc.revision_id = format!("starter-{}-{LAYOUT_VERSION}", i + 1);
                doc.name = (*name).into();
                doc.created_at = created_at.into();
                doc.canvas.width = *width;
                doc.canvas.height = *height;
                doc.canvas.background = match back {
                    Back::Blur => CanvasBackground::BlurredSource { sigma: 20.0 },
                    Back::Color(color) => CanvasBackground::Solid {
                        color: (*color).into(),
                    },
                };
                if let Some(LayerSpec::SourceVideo(SourceVideoLayer {
                    transform,
                    corner_radius,
                    ..
                })) = doc.layers.first_mut()
                {
                    transform.width = *w;
                    transform.height = Some(*h);
                    transform.y = *y;
                    transform.fit = (*fit).into();
                    *corner_radius = *radius;
                }
                doc
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_starter_is_a_valid_template_with_its_own_name() {
        let all = starter_templates("2026-01-01T00:00:00Z");
        let mut names: Vec<_> = all.iter().map(|d| d.name.clone()).collect();
        names.dedup();
        assert_eq!(names.len(), 6);
        for doc in all {
            doc.validate()
                .unwrap_or_else(|e| panic!("{}: {e}", doc.name));
        }
    }
}
