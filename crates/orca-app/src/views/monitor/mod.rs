pub mod models;
pub mod orderbook;
pub mod watchlist;

use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke};

use crate::theme::OrcaTheme;

pub(crate) fn render_section_header(
    ui: &mut egui::Ui,
    theme: &OrcaTheme,
    code: &str,
    title: &str,
    right: Option<&str>,
) {
    Frame::NONE
        .fill(theme.bar())
        .stroke(Stroke::new(1.0, theme.line()))
        .inner_margin(Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                Frame::NONE
                    .fill(theme.code_bg())
                    .corner_radius(CornerRadius::same(2))
                    .inner_margin(Margin::symmetric(5, 1))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(code)
                                .size(10.0)
                                .strong()
                                .monospace()
                                .color(theme.amber()),
                        );
                    });
                ui.label(
                    RichText::new(title)
                        .size(11.5)
                        .strong()
                        .color(theme.text()),
                );
                if let Some(right_text) = right {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(right_text)
                                .size(10.0)
                                .monospace()
                                .color(theme.muted()),
                        );
                    });
                }
            });
        });
}
