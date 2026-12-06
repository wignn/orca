import { useState } from "react";

interface PresetChannel {
  id: string;
  name: string;
  type: "video" | "channel";
  target: string;
}

// All verified public 24/7 live streams (no "private video" error)
const PRESETS: PresetChannel[] = [
  { id: "sky", name: "SKY NEWS", type: "video", target: "9Auq9mYxFEE" },
  { id: "dw", name: "DW NEWS", type: "video", target: "nv9UOmD9a1s" },
  { id: "yahoo", name: "YAHOO FIN", type: "video", target: "coY5sK1s31c" },
  { id: "lofi", name: "LOFI BEATS", type: "video", target: "jfKfPfyJRdk" },
];

function parseYouTubeInput(input: string): { type: "channel" | "video"; target: string } {
  const clean = input.trim();
  if (!clean) return { type: "video", target: PRESETS[0].target };

  if (clean.includes("/channel/") || clean.includes("channel=")) {
    const match = clean.match(/channel[=/]([a-zA-Z0-9_-]+)/);
    if (match) return { type: "channel", target: match[1] };
  }

  const vMatch = clean.match(/(?:v=|\/live\/|\/embed\/|youtu\.be\/|\/v\/)([a-zA-Z0-9_-]{11})/);
  if (vMatch) return { type: "video", target: vMatch[1] };

  if (/^[a-zA-Z0-9_-]{11}$/.test(clean)) {
    return { type: "video", target: clean };
  }

  return { type: "video", target: clean };
}

export function LiveTVPanel({ active = true }: { active?: boolean }) {
  const [channelId, setChannelId] = useState<string>(() => {
    return localStorage.getItem("orca_tv_channel") || "sky";
  });
  const [customUrl, setCustomUrl] = useState<string>(() => {
    return localStorage.getItem("orca_tv_custom_url") || "";
  });
  const [showInput, setShowInput] = useState(false);
  const [inputVal, setInputVal] = useState(customUrl);
  const [isMuted, setIsMuted] = useState(true);
  const [isStreaming, setIsStreaming] = useState(false);

  const selectChannel = (id: string) => {
    if (id === "custom") {
      setShowInput(true);
    } else {
      setChannelId(id);
      localStorage.setItem("orca_tv_channel", id);
      setShowInput(false);
      setIsStreaming(true);
    }
  };

  const handleApplyCustom = () => {
    if (!inputVal.trim()) return;
    setCustomUrl(inputVal.trim());
    setChannelId("custom");
    localStorage.setItem("orca_tv_channel", "custom");
    localStorage.setItem("orca_tv_custom_url", inputVal.trim());
    setShowInput(false);
    setIsStreaming(true);
  };

  const activePresetName =
    channelId === "custom"
      ? "CUSTOM STREAM"
      : (PRESETS.find((p) => p.id === channelId) || PRESETS[0]).name;
  const mountIframe = isStreaming && (active || !isMuted);

  let embedUrl = "";
  if (channelId === "custom") {
    const parsed = parseYouTubeInput(customUrl);
    if (parsed.type === "channel") {
      embedUrl = `https://www.youtube-nocookie.com/embed/live_stream?channel=${parsed.target}&autoplay=1&mute=${isMuted ? 1 : 0}`;
    } else {
      embedUrl = `https://www.youtube-nocookie.com/embed/${parsed.target}?autoplay=1&mute=${isMuted ? 1 : 0}&enablejsapi=1`;
    }
  } else {
    const cur = PRESETS.find((p) => p.id === channelId) || PRESETS[0];
    embedUrl = `https://www.youtube-nocookie.com/embed/${cur.target}?autoplay=1&mute=${isMuted ? 1 : 0}&enablejsapi=1`;
  }

  return (
    <div className="live-tv-container">
      {/* Header Bar */}
      <div className="ph tv-header">
        <span className="code">TV</span>


        <select
          className="mini tv-channel-select"
          value={channelId}
          onChange={(e) => selectChannel(e.target.value)}
          title="Select Broadcast Channel"
        >
          {PRESETS.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
          <option value="custom">+ CUSTOM URL</option>
        </select>

        <div className="seg tv-ctrl-seg">
          <button
            className={`kbtn ${channelId === "custom" || showInput ? "on" : ""}`}
            onClick={() => setShowInput((prev) => !prev)}
            title="Custom YouTube Stream / URL"
            style={{ padding: "0 5px", fontSize: "10px" }}
          >
            +URL
          </button>
          <button
            className="kbtn"
            onClick={() => setIsMuted((m) => !m)}
            title={isMuted ? "Unmute Audio" : "Mute Audio"}
            style={{ padding: "0 5px", fontSize: "11px" }}
          >
            {isMuted ? "🔇" : "🔊"}
          </button>
          {isStreaming && (
            <button
              type="button"
              className="kbtn"
              onClick={() => setIsStreaming(false)}
              title="Stop Stream & Release Bandwidth"
              style={{ padding: "0 5px", fontSize: "10px" }}
            >
              ■ STOP
            </button>
          )}
        </div>

        <div className="ph-r tv-header-right">
          {isStreaming ? (
            <span className="live">
              <span className="pulse" />
              LIVE
            </span>
          ) : (
            <span className="muted" style={{ fontSize: "10px" }}>
              STANDBY
            </span>
          )}
        </div>
      </div>

      {/* Custom URL Input Bar */}
      {showInput && (
        <div className="tv-input-bar">
          <span className="tv-input-lbl">YT URL:</span>
          <input
            type="text"
            placeholder="Paste YouTube Live URL (e.g. https://youtube.com/watch?v=...)"
            value={inputVal}
            onChange={(e) => setInputVal(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && handleApplyCustom()}
            autoFocus
          />
          <button className="mini on" onClick={handleApplyCustom}>
            PLAY
          </button>
          <button className="mini" onClick={() => setShowInput(false)}>
            ✕
          </button>
        </div>
      )}

      {/* Main Video Body */}
      <div className="tv-player-wrap">
        {mountIframe ? (
          <iframe
            key={embedUrl}
            src={embedUrl}
            className="tv-player-frame"
            allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share"
            allowFullScreen
            title="Live Financial TV"
          />
        ) : (
          <div className="tv-standby">
            <span className="tag amb">{activePresetName}</span>
            <p className="muted">On-demand broadcast · idle to save CPU/RAM</p>
            <button
              type="button"
              className="kbtn amber"
              onClick={() => setIsStreaming(true)}
            >
              ▶ LOAD STREAM
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
