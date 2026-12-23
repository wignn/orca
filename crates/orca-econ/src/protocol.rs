use std::io::{Read, Write};

use brotli::enc::BrotliEncoderParams;
use chrono::{DateTime, Utc};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::error::EconError;
use crate::models::{
    CompactObservation, CompactSeriesBatch, DatasetDelta, EconomicAnomaly, ProviderStatusInfo,
};

pub const PROTOCOL_VERSION: u16 = 1;
pub const ENVELOPE_MAGIC: &[u8; 4] = b"ORCA";
/// Skip compression for tiny payloads where framing header overhead exceeds savings.
pub const COMPRESS_MIN_BYTES: usize = 512;
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_DECOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
const ENVELOPE_HEADER_BYTES: usize = 4 + 2 + 1 + 1 + 8 + 8 + 8 + 4; // 36 bytes

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireFormat {
    Json,
    Binary,
    Columnar,
}

impl WireFormat {
    pub fn content_type(&self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Binary => "application/vnd.orca.binary",
            Self::Columnar => "application/vnd.orca.columnar",
        }
    }

    pub fn to_tag(self) -> u8 {
        match self {
            Self::Json => 0,
            Self::Binary => 1,
            Self::Columnar => 2,
        }
    }

    pub fn from_tag(tag: u8) -> Result<Self, EconError> {
        match tag {
            0 => Ok(Self::Json),
            1 => Ok(Self::Binary),
            2 => Ok(Self::Columnar),
            other => Err(EconError::UnsupportedFormat(format!(
                "unknown wire format tag {other}"
            ))),
        }
    }

    pub fn parse_hint(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("binary")
            | Some("postcard")
            | Some("application/vnd.orca.binary")
            | Some("application/vnd.orca.postcard") => Self::Binary,
            Some("columnar")
            | Some("arrow")
            | Some("arrow_ipc")
            | Some("application/vnd.orca.columnar")
            | Some("application/vnd.apache.arrow.stream") => Self::Columnar,
            _ => Self::Json,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompressionCodec {
    None,
    Gzip,
    Brotli,
}

impl CompressionCodec {
    pub fn to_tag(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Gzip => 1,
            Self::Brotli => 2,
        }
    }

    pub fn from_tag(tag: u8) -> Result<Self, EconError> {
        match tag {
            0 => Ok(Self::None),
            1 => Ok(Self::Gzip),
            2 => Ok(Self::Brotli),
            other => Err(EconError::UnsupportedFormat(format!(
                "unknown compression codec tag {other}"
            ))),
        }
    }

    pub fn http_encoding(&self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Gzip => Some("gzip"),
            Self::Brotli => Some("br"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireEnvelope {
    pub version: u16,
    pub request_id: u64,
    pub sequence: u64,
    pub format: WireFormat,
    pub compression: CompressionCodec,
    pub dataset_version: u64,
    pub payload: Vec<u8>,
}

/// Compresses `raw` with gzip only when >= `COMPRESS_MIN_BYTES` and output is strictly smaller.
pub fn maybe_compress_gzip(raw: &[u8]) -> Result<(CompressionCodec, Vec<u8>), EconError> {
    if raw.len() > MAX_DECOMPRESSED_BYTES {
        return Err(EconError::PayloadTooLarge {
            size: raw.len(),
            limit: MAX_DECOMPRESSED_BYTES,
        });
    }
    if raw.len() < COMPRESS_MIN_BYTES {
        return Ok((CompressionCodec::None, raw.to_vec()));
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder
        .write_all(raw)
        .map_err(|e| EconError::Compression(e.to_string()))?;
    let compressed = encoder
        .finish()
        .map_err(|e| EconError::Compression(e.to_string()))?;
    if compressed.len() < raw.len() {
        Ok((CompressionCodec::Gzip, compressed))
    } else {
        Ok((CompressionCodec::None, raw.to_vec()))
    }
}

/// Compresses `raw` with Brotli (quality 4) only when >= `COMPRESS_MIN_BYTES` and strictly smaller.
pub fn maybe_compress_brotli(raw: &[u8]) -> Result<(CompressionCodec, Vec<u8>), EconError> {
    if raw.len() > MAX_DECOMPRESSED_BYTES {
        return Err(EconError::PayloadTooLarge {
            size: raw.len(),
            limit: MAX_DECOMPRESSED_BYTES,
        });
    }
    if raw.len() < COMPRESS_MIN_BYTES {
        return Ok((CompressionCodec::None, raw.to_vec()));
    }
    let params = BrotliEncoderParams {
        quality: 4,
        ..Default::default()
    };
    let mut compressed = Vec::new();
    let mut reader = raw;
    brotli::BrotliCompress(&mut reader, &mut compressed, &params)
        .map_err(|e| EconError::Compression(format!("brotli compress failed: {e}")))?;
    if compressed.len() < raw.len() {
        Ok((CompressionCodec::Brotli, compressed))
    } else {
        Ok((CompressionCodec::None, raw.to_vec()))
    }
}

/// Bounded decompression guarding against zip bombs before unbounded memory allocation.
pub fn decompress_bounded(
    codec: CompressionCodec,
    compressed: &[u8],
    limit: usize,
) -> Result<Vec<u8>, EconError> {
    if compressed.len() > MAX_MESSAGE_BYTES {
        return Err(EconError::PayloadTooLarge {
            size: compressed.len(),
            limit: MAX_MESSAGE_BYTES,
        });
    }
    match codec {
        CompressionCodec::None => {
            if compressed.len() > limit {
                return Err(EconError::DecompressedTooLarge { limit });
            }
            Ok(compressed.to_vec())
        }
        CompressionCodec::Gzip => {
            let decoder = GzDecoder::new(compressed);
            let mut out = Vec::new();
            let mut limited = decoder.take(limit as u64 + 1);
            limited
                .read_to_end(&mut out)
                .map_err(|e| EconError::Compression(format!("gzip decode failed: {e}")))?;
            if out.len() > limit {
                return Err(EconError::DecompressedTooLarge { limit });
            }
            Ok(out)
        }
        CompressionCodec::Brotli => {
            let decoder = brotli::Decompressor::new(compressed, 4096);
            let mut out = Vec::new();
            let mut limited = decoder.take(limit as u64 + 1);
            limited
                .read_to_end(&mut out)
                .map_err(|e| EconError::Compression(format!("brotli decode failed: {e}")))?;
            if out.len() > limit {
                return Err(EconError::DecompressedTooLarge { limit });
            }
            Ok(out)
        }
    }
}

/// Compact pure-Rust safe binary encoding for dictionary-encoded `CompactSeriesBatch`.
pub fn encode_compact_binary(batch: &CompactSeriesBatch) -> Result<Vec<u8>, EconError> {
    fn write_dict(buf: &mut Vec<u8>, entries: &[String]) -> Result<(), EconError> {
        let count = u32::try_from(entries.len())
            .map_err(|_| EconError::Serialization("dictionary too large".into()))?;
        buf.extend_from_slice(&count.to_le_bytes());
        for s in entries {
            let b = s.as_bytes();
            let len = u16::try_from(b.len())
                .map_err(|_| EconError::Serialization("dictionary entry too long".into()))?;
            buf.extend_from_slice(&len.to_le_bytes());
            buf.extend_from_slice(b);
        }
        Ok(())
    }

    let mut buf = Vec::with_capacity(64 + batch.rows.len() * 29);
    buf.extend_from_slice(b"OCB1");
    write_dict(&mut buf, &batch.datasets.entries)?;
    write_dict(&mut buf, &batch.countries.entries)?;
    write_dict(&mut buf, &batch.indicators.entries)?;
    write_dict(&mut buf, &batch.units.entries)?;
    write_dict(&mut buf, &batch.sources.entries)?;

    let row_count = u32::try_from(batch.rows.len())
        .map_err(|_| EconError::Serialization("too many rows".into()))?;
    buf.extend_from_slice(&row_count.to_le_bytes());
    for r in &batch.rows {
        buf.extend_from_slice(&r.dataset_idx.to_le_bytes());
        buf.extend_from_slice(&r.country_idx.to_le_bytes());
        buf.extend_from_slice(&r.indicator_idx.to_le_bytes());
        buf.extend_from_slice(&r.unit_idx.to_le_bytes());
        buf.extend_from_slice(&r.source_idx.to_le_bytes());
        buf.extend_from_slice(&r.obs_epoch_days.to_le_bytes());
        let mut flags = 0u8;
        if r.pub_epoch_days.is_some() {
            flags |= 1;
        }
        if r.value.is_some() {
            flags |= 2;
        }
        buf.push(flags);
        if let Some(pd) = r.pub_epoch_days {
            buf.extend_from_slice(&pd.to_le_bytes());
        }
        if let Some(v) = r.value {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        buf.push(r.frequency);
        buf.push(r.quality);
        buf.extend_from_slice(&r.dataset_version.to_le_bytes());
    }
    Ok(buf)
}

/// Safe bounds-checked decoder for `encode_compact_binary` (zero `unsafe`).
pub fn decode_compact_binary(bytes: &[u8]) -> Result<CompactSeriesBatch, EconError> {
    struct Cursor<'a> {
        data: &'a [u8],
        pos: usize,
    }
    impl<'a> Cursor<'a> {
        fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], EconError> {
            let end = self
                .pos
                .checked_add(len)
                .ok_or_else(|| EconError::ParseError("binary cursor overflow".into()))?;
            if end > self.data.len() {
                return Err(EconError::ParseError(
                    "unexpected EOF in compact binary".into(),
                ));
            }
            let slice = &self.data[self.pos..end];
            self.pos = end;
            Ok(slice)
        }
        fn read_u8(&mut self) -> Result<u8, EconError> {
            Ok(self.read_bytes(1)?[0])
        }
        fn read_u16(&mut self) -> Result<u16, EconError> {
            let b = self.read_bytes(2)?;
            Ok(u16::from_le_bytes([b[0], b[1]]))
        }
        fn read_u32(&mut self) -> Result<u32, EconError> {
            let b = self.read_bytes(4)?;
            Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        fn read_i32(&mut self) -> Result<i32, EconError> {
            let b = self.read_bytes(4)?;
            Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        fn read_u64(&mut self) -> Result<u64, EconError> {
            let b = self.read_bytes(8)?;
            Ok(u64::from_le_bytes(b.try_into().unwrap()))
        }
        fn read_f64(&mut self) -> Result<f64, EconError> {
            let b = self.read_bytes(8)?;
            Ok(f64::from_le_bytes(b.try_into().unwrap()))
        }
        fn read_dict(&mut self) -> Result<crate::models::StringDictionary, EconError> {
            let count = self.read_u32()? as usize;
            if count > 100_000 {
                return Err(EconError::ParseError(
                    "dictionary count exceeds limit".into(),
                ));
            }
            let mut entries = Vec::with_capacity(count.min(4096));
            for _ in 0..count {
                let len = self.read_u16()? as usize;
                let raw = self.read_bytes(len)?;
                let s = std::str::from_utf8(raw)
                    .map_err(|e| EconError::ParseError(format!("invalid UTF-8 in dict: {e}")))?;
                entries.push(s.to_string());
            }
            Ok(crate::models::StringDictionary::from_entries(entries))
        }
    }

    if bytes.len() > MAX_DECOMPRESSED_BYTES {
        return Err(EconError::PayloadTooLarge {
            size: bytes.len(),
            limit: MAX_DECOMPRESSED_BYTES,
        });
    }
    let mut cur = Cursor {
        data: bytes,
        pos: 0,
    };
    if cur.read_bytes(4)? != b"OCB1" {
        return Err(EconError::ParseError("invalid compact binary magic".into()));
    }
    let datasets = cur.read_dict()?;
    let countries = cur.read_dict()?;
    let indicators = cur.read_dict()?;
    let units = cur.read_dict()?;
    let sources = cur.read_dict()?;
    let row_count = cur.read_u32()? as usize;
    if row_count > 2_000_000 {
        return Err(EconError::ParseError(
            "compact binary row count exceeds limit".into(),
        ));
    }
    let mut rows = Vec::with_capacity(row_count.min(65_536));
    for _ in 0..row_count {
        let dataset_idx = cur.read_u16()?;
        let country_idx = cur.read_u16()?;
        let indicator_idx = cur.read_u16()?;
        let unit_idx = cur.read_u16()?;
        let source_idx = cur.read_u16()?;
        let obs_epoch_days = cur.read_i32()?;
        let flags = cur.read_u8()?;
        let pub_epoch_days = if (flags & 1) != 0 {
            Some(cur.read_i32()?)
        } else {
            None
        };
        let value = if (flags & 2) != 0 {
            let v = cur.read_f64()?;
            v.is_finite().then_some(v)
        } else {
            None
        };
        let frequency = cur.read_u8()?;
        let quality = cur.read_u8()?;
        let dataset_version = cur.read_u64()?;
        rows.push(CompactObservation {
            dataset_idx,
            country_idx,
            indicator_idx,
            unit_idx,
            source_idx,
            obs_epoch_days,
            pub_epoch_days,
            value,
            frequency,
            quality,
            dataset_version,
        });
    }
    Ok(CompactSeriesBatch {
        datasets,
        countries,
        indicators,
        units,
        sources,
        rows,
    })
}

pub fn encode_raw_envelope(
    raw: Vec<u8>,
    format: WireFormat,
    request_id: u64,
    sequence: u64,
    dataset_version: u64,
    codec: CompressionCodec,
) -> Result<WireEnvelope, EconError> {
    let (final_codec, payload) = match codec {
        CompressionCodec::None => (CompressionCodec::None, raw),
        CompressionCodec::Gzip => maybe_compress_gzip(&raw)?,
        CompressionCodec::Brotli => maybe_compress_brotli(&raw)?,
    };
    if payload.len() > MAX_MESSAGE_BYTES {
        return Err(EconError::PayloadTooLarge {
            size: payload.len(),
            limit: MAX_MESSAGE_BYTES,
        });
    }
    Ok(WireEnvelope {
        version: PROTOCOL_VERSION,
        request_id,
        sequence,
        format,
        compression: final_codec,
        dataset_version,
        payload,
    })
}

pub fn encode_envelope<T: Serialize>(
    value: &T,
    format: WireFormat,
    request_id: u64,
    sequence: u64,
    dataset_version: u64,
    codec: CompressionCodec,
) -> Result<WireEnvelope, EconError> {
    let raw = serde_json::to_vec(value).map_err(|e| EconError::Serialization(e.to_string()))?;
    encode_raw_envelope(raw, format, request_id, sequence, dataset_version, codec)
}

pub fn decode_envelope<T: DeserializeOwned>(env: &WireEnvelope) -> Result<T, EconError> {
    if env.version != PROTOCOL_VERSION {
        return Err(EconError::ProtocolMismatch {
            got: env.version,
            expected: PROTOCOL_VERSION,
        });
    }
    let raw = decompress_bounded(env.compression, &env.payload, MAX_DECOMPRESSED_BYTES)?;
    serde_json::from_slice(&raw).map_err(|e| EconError::Serialization(e.to_string()))
}

pub fn encode_envelope_bytes(env: &WireEnvelope) -> Result<Vec<u8>, EconError> {
    if env.payload.len() > MAX_MESSAGE_BYTES {
        return Err(EconError::PayloadTooLarge {
            size: env.payload.len(),
            limit: MAX_MESSAGE_BYTES,
        });
    }
    let payload_len = u32::try_from(env.payload.len()).map_err(|_| EconError::PayloadTooLarge {
        size: env.payload.len(),
        limit: MAX_MESSAGE_BYTES,
    })?;
    let mut out = Vec::with_capacity(ENVELOPE_HEADER_BYTES + env.payload.len());
    out.extend_from_slice(ENVELOPE_MAGIC);
    out.extend_from_slice(&env.version.to_le_bytes());
    out.push(env.format.to_tag());
    out.push(env.compression.to_tag());
    out.extend_from_slice(&env.request_id.to_le_bytes());
    out.extend_from_slice(&env.sequence.to_le_bytes());
    out.extend_from_slice(&env.dataset_version.to_le_bytes());
    out.extend_from_slice(&payload_len.to_le_bytes());
    out.extend_from_slice(&env.payload);
    Ok(out)
}

pub fn decode_envelope_bytes(bytes: &[u8]) -> Result<WireEnvelope, EconError> {
    if bytes.len() > MAX_MESSAGE_BYTES + ENVELOPE_HEADER_BYTES {
        return Err(EconError::PayloadTooLarge {
            size: bytes.len(),
            limit: MAX_MESSAGE_BYTES,
        });
    }
    if bytes.len() < ENVELOPE_HEADER_BYTES {
        return Err(EconError::ParseError(
            "wire envelope shorter than header".into(),
        ));
    }
    if &bytes[0..4] != ENVELOPE_MAGIC {
        return Err(EconError::ParseError("invalid wire envelope magic".into()));
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != PROTOCOL_VERSION {
        return Err(EconError::ProtocolMismatch {
            got: version,
            expected: PROTOCOL_VERSION,
        });
    }
    let format = WireFormat::from_tag(bytes[6])?;
    let compression = CompressionCodec::from_tag(bytes[7])?;
    let request_id = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
    let sequence = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
    let dataset_version = u64::from_le_bytes(bytes[24..32].try_into().unwrap());
    let payload_len = u32::from_le_bytes(bytes[32..36].try_into().unwrap()) as usize;
    if payload_len > MAX_MESSAGE_BYTES {
        return Err(EconError::PayloadTooLarge {
            size: payload_len,
            limit: MAX_MESSAGE_BYTES,
        });
    }
    if bytes.len() != ENVELOPE_HEADER_BYTES + payload_len {
        return Err(EconError::ParseError(
            "wire envelope length mismatch".into(),
        ));
    }
    Ok(WireEnvelope {
        version,
        request_id,
        sequence,
        format,
        compression,
        dataset_version,
        payload: bytes[ENVELOPE_HEADER_BYTES..].to_vec(),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientMessage {
    Subscribe {
        request_id: u64,
        dataset_ids: Vec<String>,
    },
    Unsubscribe {
        request_id: u64,
        dataset_ids: Vec<String>,
    },
    Heartbeat {
        client_ts_ms: i64,
    },
    ReplaySince {
        request_id: u64,
        dataset_id: String,
        last_seq: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsServerMessage {
    Welcome {
        protocol_version: u16,
        server_time: DateTime<Utc>,
    },
    Pong {
        client_ts_ms: i64,
        server_ts_ms: i64,
    },
    DatasetInvalidated {
        seq: u64,
        dataset_id: String,
        dataset_version: u64,
        latest_seq: u64,
    },
    DeltaBatch {
        seq: u64,
        delta: DatasetDelta,
    },
    AnomalyAlert {
        seq: u64,
        anomaly: EconomicAnomaly,
    },
    ProviderStatus {
        seq: u64,
        status: ProviderStatusInfo,
    },
    SequenceGap {
        dataset_id: String,
        expected_from_seq: u64,
        oldest_available_seq: u64,
        require_full_snapshot: bool,
    },
    Error {
        request_id: Option<u64>,
        message: String,
    },
}
