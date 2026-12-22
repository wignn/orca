mod analysis;
mod prompt;
mod provider;
mod runner;
#[cfg(test)]
mod tests;
mod tools;

pub use self::analysis::compute_technical_analysis;
pub use self::prompt::build_institutional_system_prompt;
pub use self::provider::{
    load_config_with_keyring, parse_provider_body, persist_keyring_credentials, provider_endpoint,
    redact_secret, remote_http_origin, serialize_config_without_secret, split_thought_and_content,
    test_ai_connection,
};
pub use self::runner::run_agent_turn;
pub use self::tools::ai_tool_definitions;

use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AgentProtocol {
    #[default]
    Chat,
    Responses,
}

impl AgentProtocol {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Responses => "responses",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat Completions — compatible providers",
            Self::Responses => "Responses — OpenAI / compatible gateways",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiAgentConfig {
    pub base_url: String,
    pub model: String,
    pub protocol: AgentProtocol,
    pub temperature: f32,
    pub insecure_http_origin: Option<String>,
    pub custom_system_prompt: String,
    #[serde(skip)]
    pub api_key: String,
}

impl Default for AiAgentConfig {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".to_string(),
            model: "gpt-4.1".to_string(),
            protocol: AgentProtocol::Chat,
            temperature: 0.1,
            insecure_http_origin: None,
            custom_system_prompt: String::new(),
            api_key: String::new(),
        }
    }
}

pub const AI_PROVIDER_PRESETS: [(&str, &str, &str); 5] = [
    ("OpenAI", "https://api.openai.com/v1", "gpt-4.1"),
    ("DeepSeek", "https://api.deepseek.com/v1", "deepseek-chat"),
    (
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "openai/gpt-4.1",
    ),
    (
        "Groq",
        "https://api.groq.com/openai/v1",
        "llama-3.3-70b-versatile",
    ),
    ("Ollama", "http://localhost:11434/v1", "llama3.1"),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarSnapshot {
    pub timestamp_secs: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentToolCallTrace {
    pub id: String,
    pub name: String,
    pub args: Value,
    pub result: Option<Value>,
    pub is_error: bool,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentChatMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub thought: Option<String>,
    pub calls: Vec<AgentToolCallTrace>,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AiChartCommand {
    HorizontalLevel {
        price: f64,
        kind: String,
        label: Option<String>,
        timestamp_secs: Option<i64>,
        ray: bool,
        color_hex: Option<String>,
        line_style: Option<String>,
    },
    Trendline {
        ts1: i64,
        price1: f64,
        ts2: i64,
        price2: f64,
        mode: String,
        label: Option<String>,
        color_hex: Option<String>,
        line_style: Option<String>,
    },
    Zone {
        ts1: i64,
        price1: f64,
        ts2: i64,
        price2: f64,
        kind: String,
        label: Option<String>,
        color_hex: Option<String>,
        #[serde(default)]
        shape: Option<String>,
        #[serde(default)]
        ts3: Option<i64>,
        #[serde(default)]
        price3: Option<f64>,
    },
    Fibonacci {
        kind: String,
        ts1: i64,
        price1: f64,
        ts2: i64,
        price2: f64,
        ts3: Option<i64>,
        price3: Option<f64>,
        label: Option<String>,
        color_hex: Option<String>,
    },
    Channel {
        kind: String,
        ts1: i64,
        price1: f64,
        ts2: i64,
        price2: f64,
        ts3: i64,
        price3: f64,
        label: Option<String>,
        color_hex: Option<String>,
    },
    PositionRR {
        side: String,
        entry_ts: i64,
        end_ts: i64,
        entry_price: f64,
        stop_loss: f64,
        take_profit: f64,
        label: Option<String>,
    },
    Pattern {
        pattern: String,
        points: Vec<(i64, f64)>,
        label: Option<String>,
        color_hex: Option<String>,
    },
    VolumeAnchor {
        kind: String,
        ts1: i64,
        price1: f64,
        ts2: Option<i64>,
        price2: Option<f64>,
        label: Option<String>,
    },
    Annotation {
        kind: String,
        ts: i64,
        price: f64,
        text: Option<String>,
        target_ts: Option<i64>,
        target_price: Option<f64>,
        color_hex: Option<String>,
        #[serde(default)]
        font_size: Option<f32>,
    },
    GenericDrawing {
        tool: String,
        points: Vec<(i64, f64)>,
        label: Option<String>,
        text: Option<String>,
        color_hex: Option<String>,
        fill_hex: Option<String>,
        line_style: Option<String>,
        stroke_width: Option<f32>,
        font_size: Option<f32>,
        closed: Option<bool>,
    },
    ManageIndicator {
        action: String,
        name: String,
    },
    ClearAiDrawings,
    RunPiaScript {
        script: String,
        initial_capital: f64,
    },
}

#[derive(Debug, Clone)]
pub struct ChartPaneContext {
    /// 1-based visible chart pane number matching the UI pane badge (`#1`..`#4`).
    pub slot: usize,
    pub symbol: String,
    pub timeframe: String,
    pub chart_type: String,
    pub is_active: bool,
    pub bars: Vec<BarSnapshot>,
    pub tick_price: Option<f64>,
    pub bid_ask: Option<(f64, f64)>,
    pub active_indicators: Vec<String>,
    pub drawings_summary: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct AgentTurnContext {
    pub symbol: String,
    pub timeframe: String,
    pub bars: Vec<BarSnapshot>,
    pub tick_price: Option<f64>,
    pub bid_ask: Option<(f64, f64)>,
    pub orderbook_summary: Option<Value>,
    pub news_headlines: Vec<String>,
    pub fear_greed: Option<(f64, String)>,
    pub us_liquidity: Option<Value>,
    pub active_indicators: Vec<String>,
    pub available_indicators: Vec<String>,
    pub drawings_summary: Vec<Value>,
    pub symbols_sample: Vec<String>,
    pub layout_mode: String,
    pub active_slot: usize,
    pub visible_charts: Vec<ChartPaneContext>,
}

impl AgentTurnContext {
    pub fn effective_active_slot(&self) -> usize {
        if self.visible_charts.is_empty() {
            1
        } else {
            self.visible_charts
                .iter()
                .find(|c| c.slot == self.active_slot || c.is_active)
                .map(|c| c.slot)
                .unwrap_or(self.visible_charts[0].slot)
        }
    }

    fn visible_slots_label(&self) -> String {
        if self.visible_charts.is_empty() {
            "#1".to_string()
        } else {
            self.visible_charts
                .iter()
                .map(|c| format!("#{}", c.slot))
                .collect::<Vec<_>>()
                .join(", ")
        }
    }

    fn resolve_slot_arg(&self, args: &Value) -> Result<Option<usize>, String> {
        let Some(raw) = args.get("slot") else {
            return Ok(None);
        };
        if raw.is_null() {
            return Ok(None);
        }
        let parsed = raw
            .as_u64()
            .or_else(|| raw.as_i64().filter(|n| *n > 0).map(|n| n as u64))
            .ok_or_else(|| {
                format!(
                    "Field `slot` must be a 1-based visible chart integer ({})",
                    self.visible_slots_label()
                )
            })? as usize;
        if parsed == 0 {
            return Ok(None);
        }
        if self.visible_charts.is_empty() {
            if parsed == 1 {
                return Ok(Some(1));
            }
            return Err(format!(
                "Chart slot #{parsed} is not visible in layout `{}`; visible slots: #1",
                self.layout_mode
            ));
        }
        if self.visible_charts.iter().any(|c| c.slot == parsed) {
            Ok(Some(parsed))
        } else {
            Err(format!(
                "Chart slot #{parsed} is not visible in layout `{}`; visible slots: {}",
                self.layout_mode,
                self.visible_slots_label()
            ))
        }
    }

    fn resolve_command_slot(&self, args: &Value) -> Result<usize, String> {
        Ok(self
            .resolve_slot_arg(args)?
            .unwrap_or_else(|| self.effective_active_slot()))
    }

    fn find_pane(&self, slot: usize) -> Option<&ChartPaneContext> {
        self.visible_charts.iter().find(|c| c.slot == slot)
    }

    fn find_pane_mut(&mut self, slot: usize) -> Option<&mut ChartPaneContext> {
        self.visible_charts.iter_mut().find(|c| c.slot == slot)
    }

    fn resolve_read_pane(
        &self,
        slot_arg: Option<usize>,
        symbol_arg: Option<&str>,
    ) -> Result<Option<&ChartPaneContext>, String> {
        if self.visible_charts.is_empty() {
            return Ok(None);
        }
        if let Some(slot) = slot_arg {
            return self.find_pane(slot).map(Some).ok_or_else(|| {
                format!(
                    "Chart slot #{slot} is not visible in layout `{}`; visible slots: {}",
                    self.layout_mode,
                    self.visible_slots_label()
                )
            });
        }
        let active_slot = self.effective_active_slot();
        if let Some(sym) = symbol_arg {
            let trimmed = sym.trim();
            if !trimmed.is_empty() {
                if let Some(active) = self
                    .find_pane(active_slot)
                    .filter(|c| c.symbol.eq_ignore_ascii_case(trimmed))
                {
                    return Ok(Some(active));
                }
                if let Some(matched) = self
                    .visible_charts
                    .iter()
                    .find(|c| c.symbol.eq_ignore_ascii_case(trimmed))
                {
                    return Ok(Some(matched));
                }
            }
        }
        Ok(self
            .find_pane(active_slot)
            .or_else(|| self.visible_charts.first()))
    }
}
