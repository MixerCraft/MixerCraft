//! Drawing part of the window bigger or smaller, and keeping it sharp.
//!
//! The part goes on a layer of its own that egui scales, pointer and all. Shapes are scaled before
//! they are turned into pixels, so they stay crisp. Text is the exception: its letters are pictures
//! made at one size, so each piece is laid out again at the size it will be shown.

use eframe::egui::{self, emath::TSTransform, epaint, layers::ShapeIdx};

/// Draw `add` at `scale` times its usual size, taking up that much room in `ui`.
pub(super) fn scaled(ui: &mut egui::Ui, salt: &str, scale: f32, add: impl FnOnce(&mut egui::Ui)) {
    if (scale - 1.0).abs() < 0.005 {
        add(ui);
        return;
    }
    let ctx = ui.ctx().clone();
    let layer = egui::LayerId::new(ui.layer_id().order, egui::Id::unique(salt));
    let origin = ui.next_widget_position();
    // Scales about `origin`, so that corner stays where it is.
    let to_screen = TSTransform::new(origin.to_vec2() * (1.0 - scale), scale);
    ctx.set_sublayer(ui.layer_id(), layer);
    ctx.set_transform_layer(layer, to_screen);

    let room = egui::Rect::from_min_size(origin, ui.available_size() / scale);
    let mut inside = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(salt)
            .layer_id(layer)
            .max_rect(room)
            .layout(*ui.layout()),
    );
    inside.set_clip_rect(to_screen.inverse() * ui.clip_rect());
    let first = ctx.graphics(|g| g.get(layer).map_or(ShapeIdx(0), |list| list.next_idx()));
    add(&mut inside);
    let used = inside.min_rect().size() * scale;
    sharpen(&ctx, layer, first, scale);
    ui.allocate_rect(
        egui::Rect::from_min_size(origin, used),
        egui::Sense::hover(),
    );
}

/// Swap the text drawn on `layer` since `first` for letters made at `scale`.
fn sharpen(ctx: &egui::Context, layer: egui::LayerId, first: ShapeIdx, scale: f32) {
    let texts: Vec<(usize, epaint::TextShape)> = ctx.graphics(|g| {
        let Some(list) = g.get(layer) else {
            return Vec::new();
        };
        list.all_entries()
            .enumerate()
            .skip(first.0)
            .filter_map(|(i, clipped)| match &clipped.shape {
                egui::Shape::Text(text) => Some((i, text.clone())),
                _ => None,
            })
            .collect()
    });
    let sharp: Vec<(usize, epaint::TextShape)> = texts
        .into_iter()
        .filter_map(|(i, text)| Some((i, resized(ctx, text, scale)?)))
        .collect();
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        for (i, text) in sharp {
            list.mutate_shape(ShapeIdx(i), |clipped| clipped.shape = text.into());
        }
    });
}

/// `text` with its letters made `scale` times as big and then shrunk back to the same space, so
/// that scaling the layer shows them dot for dot. `None` leaves it as it is: text with a selection
/// painted into it can't be made again from its words.
fn resized(ctx: &egui::Context, text: epaint::TextShape, scale: f32) -> Option<epaint::TextShape> {
    let plain = ctx.fonts_mut(|f| f.layout_job((*text.galley.job).clone()));
    if !std::sync::Arc::ptr_eq(&plain, &text.galley) {
        return None;
    }
    let mut job = (*text.galley.job).clone();
    job.wrap.max_width *= scale;
    job.first_row_min_height *= scale;
    for section in &mut job.sections {
        section.leading_space *= scale;
        section.format.font_id.size *= scale;
        section.format.extra_letter_spacing *= scale;
        if let Some(height) = &mut section.format.line_height {
            *height *= scale;
        }
    }
    let big = ctx.fonts_mut(|f| f.layout_job(job));
    let mut shrunk = epaint::TextShape::new(egui::Pos2::ZERO, big, egui::Color32::PLACEHOLDER);
    shrunk.transform(TSTransform::from_scaling(1.0 / scale));
    Some(epaint::TextShape {
        galley: shrunk.galley,
        ..text
    })
}
