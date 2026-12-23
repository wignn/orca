use super::{
    panel::{panel, row, rows},
    EconDeskState, Feed,
};
use crate::theme::OrcaTheme;

pub fn render(ui: &mut egui::Ui, t: &OrcaTheme, state: &mut EconDeskState) {
    panel(ui, t, "LEI", "CORPORATE INTELLIGENCE", |ui| {
        ui.small(format!("GLEIF · {}", state.provider_note("gleif")));
        ui.small(format!("Entities · {}", state.feed_note(Feed::Entities)));
        if !state.corporate_entities.is_empty() {
            row(
                ui,
                t,
                [("LEI", 0.4), ("LEGAL NAME", 0.45), ("ISO", 0.15)],
                true,
            );
            rows(ui, "entities", &state.corporate_entities, |ui, ent| {
                row(
                    ui,
                    t,
                    [
                        (&ent.lei, 0.4),
                        (&ent.legal_name, 0.45),
                        (ent.country_iso2.as_deref().unwrap_or("N/A"), 0.15),
                    ],
                    false,
                );
            });
        } else {
            ui.small("No legal entities to display.");
        }
        ui.small(format!(
            "Relationships · {}",
            state.feed_note(Feed::Relationships)
        ));
        if !state.corporate_relationships.is_empty() {
            row(
                ui,
                t,
                [
                    ("CHILD", 0.3),
                    ("TYPE", 0.2),
                    ("PARENT", 0.3),
                    ("STATUS", 0.2),
                ],
                true,
            );
            rows(
                ui,
                "relationships",
                &state.corporate_relationships,
                |ui, r| {
                    row(
                        ui,
                        t,
                        [
                            (&r.child_lei, 0.3),
                            (&r.relationship_type, 0.2),
                            (&r.parent_lei, 0.3),
                            (&r.status, 0.2),
                        ],
                        false,
                    );
                },
            );
            ui.small("Accounting consolidation does not establish beneficial ownership.");
        }
    });
    panel(ui, t, "FOOD", "INDONESIA MARKET PRICES", |ui| {
        ui.small(format!(
            "World Bank 0065637 · {}",
            state.provider_note("indonesia_food_prices")
        ));
        ui.small(state.feed_note(Feed::Food));
        if state.food_prices.is_empty() {
            ui.small("No market price estimates to display.");
            return;
        }
        row(
            ui,
            t,
            [
                ("DATE", 0.2),
                ("MARKET", 0.3),
                ("COMMODITY", 0.23),
                ("PRICE", 0.27),
            ],
            true,
        );
        rows(ui, "food", &state.food_prices, |ui, r| {
            let price = r.price.map_or_else(
                || "N/A".into(),
                |v| format!("{v} {}/{}", r.currency, r.unit),
            );
            row(
                ui,
                t,
                [
                    (&r.observation_date.to_string(), 0.2),
                    (&format!("{}, {}", r.market_name, r.admin1), 0.3),
                    (&r.commodity, 0.23),
                    (&price, 0.27),
                ],
                false,
            );
        });
    });
}
