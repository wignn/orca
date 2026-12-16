use egui::Color32;
use egui_charts::studies::{
    BollingerBands, Indicator, InputValue, MARibbon, VolProfileVisible, RSI,
};

use crate::theme::{OrcaTheme, ResolvedTheme};

pub(super) fn studies(theme: &OrcaTheme) -> [Box<dyn Indicator>; 4] {
    let dark = theme.resolved() == ResolvedTheme::Dark;
    let (bb, rsi, average, profile_up, profile_down) = if dark {
        (
            Color32::from_rgb(57, 135, 229),
            Color32::from_rgb(161, 105, 230),
            Color32::from_rgb(174, 133, 28),
            [0, 158, 180],
            [194, 30, 83],
        )
    } else {
        (
            Color32::from_rgb(23, 83, 174),
            Color32::from_rgb(105, 45, 161),
            Color32::from_rgb(125, 91, 4),
            [0, 128, 146],
            [156, 21, 67],
        )
    };

    let mut bands = BollingerBands::new(20, 2.0);
    bands.set_colors(vec![theme.down(), bb, theme.up()]);
    let ribbon = MARibbon::exponential();

    let mut strength = RSI::new(14);
    strength
        .set_input("smoothing", InputValue::Choice(1))
        .expect("RSI SMA");
    strength
        .set_input("smoothing_length", InputValue::Length(14))
        .expect("RSI smoothing length");
    strength.set_colors(vec![rsi, average]);

    let mut profile = VolProfileVisible::new(24);
    // Stay on the chart's candles; an optional finer feed must not load just for this preset.
    for name in ["feed_source", "advertised_source", "whole_tick_rows"] {
        profile
            .set_input(name, InputValue::Toggle(false))
            .expect("profile option");
    }
    let tint = |[r, g, b]: [u8; 3], a| Color32::from_rgba_unmultiplied(r, g, b, a);
    profile.set_colors(vec![
        theme.text(),
        tint(profile_up, 143),
        tint(profile_down, 143),
        tint(profile_up, 204),
        tint(profile_down, 204),
    ]);

    [
        Box::new(bands),
        Box::new(ribbon),
        Box::new(profile),
        Box::new(strength),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_charts::data::ProfileSource;
    use egui_charts::model::Bar;

    #[test]
    fn visible_profile_uses_only_viewport_volume() {
        let mut preset = studies(&OrcaTheme::default());
        let profile = &mut preset[2];
        let sample = |minute: i64, volume| {
            Bar::new(
                chrono::DateTime::from_timestamp(minute * 60, 0).unwrap(),
                100.0,
                104.0,
                96.0,
                101.0,
                volume,
            )
        };
        let bars = [sample(0, 200.0), sample(1, 50.0), sample(2, 25.0)];
        profile.calculate(&bars);
        assert!(profile.data_requests().is_empty());
        assert!(profile.volume_profiles(3..3).is_empty());
        let result = profile.volume_profiles(1..3);
        assert_eq!(result[0].bars, 1..3);
        assert_eq!(result[0].profile.source(), ProfileSource::Estimated);
        assert!((result[0].profile.volume().iter().sum::<f64>() - 75.0).abs() < 1e-9);
    }

    #[test]
    fn rsi_smoothing_stays_on_the_rsi_pane() {
        let preset = studies(&OrcaTheme::default());
        let rsi = &preset[3];
        assert!(!rsi.is_overlay());
        assert_eq!(rsi.line_count(), 2);
        assert!(rsi.line_names()[1].contains("RSI"));
    }
}
