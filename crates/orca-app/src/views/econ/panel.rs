use crate::theme::OrcaTheme;
use egui::{vec2, Align, Frame, Label, Layout, Margin, RichText, Stroke, Ui};

// Same flush code/title strip as F1. Unlike a fixed-height chart pane, a
// dataset panel follows its rows so the wheel always belongs to the page.
pub(super) fn panel(
    ui: &mut Ui,
    t: &OrcaTheme,
    code: &str,
    title: &str,
    body: impl FnOnce(&mut Ui),
) {
    ui.push_id(code, |ui| {
        Frame::NONE
            .fill(t.panel())
            .stroke(Stroke::new(1., t.line()))
            .corner_radius(2)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(0., 0.);
                let header = Frame::NONE
                    .fill(t.bar_2())
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.set_min_height(26.);
                            Frame::NONE
                                .fill(t.code_bg())
                                .inner_margin(Margin::symmetric(8, 0))
                                .show(ui, |ui| {
                                    ui.set_min_height(26.);
                                    ui.label(
                                        RichText::new(code)
                                            .monospace()
                                            .size(10.5)
                                            .strong()
                                            .color(t.accent()),
                                    );
                                });
                            ui.separator();
                            ui.add_space(6.);
                            ui.add(
                                Label::new(
                                    RichText::new(title).size(11.).strong().color(t.text_2()),
                                )
                                .truncate(),
                            )
                            .on_hover_text(title);
                        });
                    })
                    .response
                    .rect;
                ui.painter().line_segment(
                    [header.left_bottom(), header.right_bottom()],
                    Stroke::new(1., t.line()),
                );
                Frame::NONE
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing = vec2(5., 3.);
                        body(ui);
                    });
            });
    });
}

// Short lists expand completely. Large feeds can contain thousands of rows;
// use explicit pages instead of trapping scroll or growing the page unbounded.
pub(super) fn rows<T>(ui: &mut Ui, id: &str, data: &[T], mut draw: impl FnMut(&mut Ui, &T)) {
    const PAGE: usize = 24;
    let key = ui.make_persistent_id(id);
    let mut page = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or_default();
    let pages = data.len().div_ceil(PAGE);
    page = page.min(pages.saturating_sub(1));
    if pages > 1 {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(page > 0, egui::Button::new("Prev"))
                .clicked()
            {
                page -= 1;
            }
            if ui
                .add_enabled(page + 1 < pages, egui::Button::new("Next"))
                .clicked()
            {
                page += 1;
            }
            ui.small(format!(
                "{}-{} / {}",
                page * PAGE + 1,
                ((page + 1) * PAGE).min(data.len()),
                data.len()
            ));
        });
        ui.data_mut(|d| d.insert_temp(key, page));
    }
    for item in data.iter().skip(page * PAGE).take(PAGE) {
        draw(ui, item);
    }
}

pub(super) fn row<const N: usize>(
    ui: &mut Ui,
    t: &OrcaTheme,
    fields: [(&str, f32); N],
    header: bool,
) {
    let width = ui.available_width();
    let h = 19.;
    let response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            for (i, (text, fraction)) in fields.iter().enumerate() {
                let w = if i + 1 == N {
                    ui.available_width()
                } else {
                    (width * fraction).floor()
                };
                let layout = if i + 1 == N {
                    Layout::right_to_left(Align::Center)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                ui.allocate_ui_with_layout(vec2(w, h), layout, |ui| {
                    ui.set_width(w);
                    let label = RichText::new(*text)
                        .size(if header { 10. } else { 11. })
                        .monospace()
                        .color(if header { t.muted() } else { t.text() });
                    ui.add(Label::new(label).truncate()).on_hover_text(*text);
                });
            }
        })
        .response
        .rect;
    ui.painter().line_segment(
        [response.left_bottom(), response.right_bottom()],
        Stroke::new(1., if header { t.line() } else { t.line_2() }),
    );
}
