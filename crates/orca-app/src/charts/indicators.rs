use egui_charts::{
    model::Timeframe,
    studies::{Indicator, IndicatorFactory, InputValue, StudyTemplate, Volume},
    widget::{SeriesId},
    Chart,
};
#[cfg(test)]
use egui_charts::studies::EMA;
use orca_core::db::StoredIndicator;
use serde_json::{json, Value};

use super::candles::to_egui_charts_theme;
use crate::theme::OrcaTheme;
fn parse_hex_color(raw: &str) -> Option<egui::Color32> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(egui::Color32::from_rgb(r, g, b))
    } else if hex.len() == 8 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
        Some(egui::Color32::from_rgba_unmultiplied(r, g, b, a))
    } else {
        None
    }
}

fn format_hex_color(c: egui::Color32) -> String {
    if c.a() == 255 {
        format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", c.r(), c.g(), c.b(), c.a())
    }
}

fn input_value_to_json(val: &InputValue) -> Value {
    match val {
        InputValue::Length(n) => json!(n),
        InputValue::Integer(n) => json!(n),
        InputValue::Number(n) => json!(n),
        InputValue::Choice(idx) => json!(idx),
        InputValue::Toggle(b) => json!(b),
        InputValue::Color(c) => json!(format_hex_color(*c)),
        InputValue::Timeframe(tf) => json!(tf.map(|t| t.as_str().into_owned())),
        InputValue::TimeOfDay(t) => json!(t.format("%H:%M").to_string()),
        InputValue::Symbol(s) | InputValue::Text(s) | InputValue::TimeZone(s) => json!(s),
        other => serde_json::to_value(other).unwrap_or(Value::Null),
    }
}

fn coerce_input_value(template: &InputValue, raw: &Value) -> Option<InputValue> {
    match template {
        InputValue::Length(_) => raw
            .as_u64()
            .or_else(|| raw.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
            .map(|n| InputValue::Length(n as usize)),
        InputValue::Integer(_) => raw
            .as_i64()
            .or_else(|| raw.as_f64().map(|f| f as i64))
            .map(|n| InputValue::Integer(n as i32)),
        InputValue::Number(_) => raw
            .as_f64()
            .filter(|f| f.is_finite())
            .map(InputValue::Number),
        InputValue::Choice(_) => raw
            .as_u64()
            .or_else(|| raw.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
            .map(|n| InputValue::Choice(n as usize)),
        InputValue::Toggle(_) => raw.as_bool().map(InputValue::Toggle),
        InputValue::Color(_) => raw
            .as_str()
            .and_then(parse_hex_color)
            .map(InputValue::Color),
        InputValue::Symbol(_) => raw.as_str().map(|s| InputValue::Symbol(s.to_string())),
        InputValue::TimeZone(_) => raw.as_str().map(|s| InputValue::TimeZone(s.to_string())),
        InputValue::Text(_) => raw.as_str().map(|s| InputValue::Text(s.to_string())),
        InputValue::TimeOfDay(_) => raw
            .as_str()
            .and_then(|s| chrono::NaiveTime::parse_from_str(s.trim(), "%H:%M").ok())
            .map(InputValue::TimeOfDay),
        InputValue::Timeframe(_) => {
            if raw.is_null() {
                Some(InputValue::Timeframe(None))
            } else {
                raw.as_str()
                    .and_then(|s| Timeframe::from_resolution(s.trim()))
                    .map(|tf| InputValue::Timeframe(Some(tf)))
            }
        }
        _ => None,
    }
}

/// Extracts all non-volume studies configured on `chart` into serializable [`StoredIndicator`] rows
/// for SQLite persistence and automatic synchronization onto F1 Monitor.
#[cfg(test)]
pub fn extract_stored_indicators(chart: &Chart, symbol: &str) -> Vec<StoredIndicator> {
    stored_indicators(
        chart.indicators().filter(|(_, study)| !study.is_volume()),
        symbol,
    )
}

pub(super) fn stored_indicators<'a>(
    studies: impl Iterator<Item = (SeriesId, &'a dyn Indicator)>,
    symbol: &str,
) -> Vec<StoredIndicator> {
    let clean_sym = symbol.trim().to_ascii_uppercase();
    if clean_sym.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (idx, (_, study)) in studies.enumerate() {
        let template = StudyTemplate::from_study(study);
        let reg_name = study.registered_name().trim();
        let study_name = if reg_name.is_empty() {
            study.name().trim()
        } else {
            reg_name
        };
        if study_name.is_empty() {
            continue;
        }

        let mut params_map = serde_json::Map::new();
        for inp in study.inputs() {
            params_map.insert(inp.id, input_value_to_json(&inp.value));
        }
        let calc_params_json = Value::Object(params_map).to_string();

        let colors_hex: Vec<String> = study.colors().into_iter().map(format_hex_color).collect();
        let mut styles_obj = serde_json::Map::new();
        if let Some(first) = colors_hex.first() {
            styles_obj.insert("color".to_string(), json!(first));
        }
        if !colors_hex.is_empty() {
            styles_obj.insert("colors".to_string(), json!(colors_hex));
        }
        if let Ok(tpl_val) = serde_json::to_value(&template) {
            styles_obj.insert("template".to_string(), tpl_val);
        }

        let safe_id: String = study_name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();

        out.push(StoredIndicator {
            id: format!("f2_{clean_sym}_{safe_id}_{idx}"),
            symbol: clean_sym.clone(),
            name: study_name.to_string(),
            pane_id: if study.is_overlay() {
                "main".to_string()
            } else {
                "sub".to_string()
            },
            calc_params_json,
            visible: study.is_visible(),
            styles_json: Some(Value::Object(styles_obj).to_string()),
        });
    }
    out
}

/// Applies persisted [`StoredIndicator`] rows onto `chart`.
/// When `include_hidden` is `false` (F1 Monitor), hidden rows are omitted so Monitor stays clean.
pub fn apply_stored_indicators_to_chart(
    chart: &mut Chart,
    stored: &[StoredIndicator],
    theme: &OrcaTheme,
    include_hidden: bool,
) {
    chart.config_mut().show_volume = true;
    let factory = IndicatorFactory::new();
    if !chart.indicators().any(|(_, s)| s.is_volume()) {
        let chart_theme = to_egui_charts_theme(theme);
        let mut volume = factory
            .create("Volume")
            .unwrap_or_else(|| Box::new(Volume::default()));
        volume.set_colors(vec![
            chart_theme.chart.volume_up(),
            chart_theme.chart.volume_down(),
        ]);
        chart.add_indicator(volume);
    }

    let existing_non_vol: Vec<SeriesId> = chart
        .indicators()
        .filter(|(_, s)| !s.is_volume())
        .map(|(id, _)| id)
        .collect();
    for id in existing_non_vol {
        let _ = chart.remove_series(id);
    }

    let catalog = factory.list();
    for item in stored {
        if !include_hidden && !item.visible {
            continue;
        }
        let trimmed = item.name.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("volume") {
            continue;
        }

        let styles_val = item
            .styles_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok());

        if let Some(tpl_val) = styles_val.as_ref().and_then(|v| v.get("template")) {
            if let Ok(tpl) = serde_json::from_value::<StudyTemplate>(tpl_val.clone()) {
                if let Ok(mut study) = tpl.create_with(&factory) {
                    if !study.is_volume() {
                        study.set_visible(item.visible);
                        chart.add_indicator(study);
                        continue;
                    }
                }
            }
        }

        let Some(canonical_name) = catalog
            .iter()
            .find(|name| name.eq_ignore_ascii_case(trimmed))
            .cloned()
        else {
            continue;
        };
        let Some(mut study) = factory.create(&canonical_name) else {
            continue;
        };

        if let Ok(params_val) = serde_json::from_str::<Value>(&item.calc_params_json) {
            apply_stored_indicator_params(&mut *study, &params_val);
        }
        if let Some(sv) = styles_val.as_ref() {
            if let Some(arr) = sv.get("colors").and_then(Value::as_array) {
                let mut parsed_colors = Vec::new();
                for entry in arr {
                    if let Some(hex) = entry.as_str().and_then(parse_hex_color) {
                        parsed_colors.push(hex);
                    }
                }
                if !parsed_colors.is_empty() {
                    study.set_colors(parsed_colors);
                }
            } else if let Some(hex) = sv.get("color").and_then(Value::as_str) {
                if let Some(color) = parse_hex_color(hex) {
                    study.set_colors(vec![color]);
                }
            }
        }
        study.set_visible(item.visible);
        chart.add_indicator(study);
    }
}

fn apply_stored_indicator_params(study: &mut dyn Indicator, params_val: &Value) {
    let existing: Vec<(String, InputValue)> = study
        .inputs()
        .iter()
        .map(|inp| (inp.id.to_string(), inp.value.clone()))
        .collect();

    match params_val {
        Value::Array(arr) => {
            let numeric_slots: Vec<(String, InputValue)> = existing
                .into_iter()
                .filter(|(_, val)| {
                    matches!(
                        val,
                        InputValue::Length(_) | InputValue::Integer(_) | InputValue::Number(_)
                    )
                })
                .collect();
            for ((id, tpl), val) in numeric_slots.into_iter().zip(arr.iter()) {
                if let Some(coerced) = coerce_input_value(&tpl, val) {
                    let _ = study.set_input(&id, coerced);
                }
            }
        }
        Value::Object(map) => {
            for (id, tpl) in existing {
                if let Some(val) = map.get(&id) {
                    if let Some(coerced) = coerce_input_value(&tpl, val) {
                        let _ = study.set_input(&id, coerced);
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
pub(super) fn build_ema_indicator(
    factory: &IndicatorFactory,
    period: usize,
    color: egui::Color32,
) -> Box<dyn Indicator> {
    let mut ema = factory
        .create("EMA")
        .unwrap_or_else(|| Box::new(EMA::new(period)));
    let _ = ema.set_input("period", InputValue::Length(period));
    ema.set_colors(vec![color]);
    ema
}

#[cfg(test)]
pub(super) fn has_ema_period(chart: &Chart, period: usize) -> bool {
    chart
        .indicators()
        .any(|(_, study)| is_ema_period(study, period))
}

pub(super) fn is_ema_period(study: &dyn Indicator, period: usize) -> bool {
    study.name() == "EMA"
        && study
            .inputs()
            .iter()
            .any(|input| input.id == "period" && input.value == InputValue::Length(period))
}
