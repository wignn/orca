use std::collections::HashMap;
use std::path::Path;

use chrono::NaiveDate;
use sha2::{Digest, Sha256};

use crate::error::EconError;
use crate::models::{
    stable_obs_id, DataQualityFlag, Frequency, Observation, SeasonalAdjustment, Unit,
};
use crate::protocol::{
    decompress_bounded, maybe_compress_brotli, CompressionCodec, MAX_DECOMPRESSED_BYTES,
};

const COLUMNAR_MAGIC: &[u8; 8] = b"ORCACOL1";

fn epoch_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()
}

fn intern(entries: &mut Vec<String>, map: &mut HashMap<String, u16>, s: &str) -> u16 {
    if let Some(&id) = map.get(s) {
        return id;
    }
    let id = entries.len().min(u16::MAX as usize) as u16;
    if (id as usize) == entries.len() {
        entries.push(s.to_string());
        map.insert(s.to_string(), id);
    }
    id
}

fn write_dict(buf: &mut Vec<u8>, entries: &[String]) -> Result<(), EconError> {
    let count = u32::try_from(entries.len())
        .map_err(|_| EconError::Serialization("columnar dict overflow".into()))?;
    buf.extend_from_slice(&count.to_le_bytes());
    for s in entries {
        let raw = s.as_bytes();
        let len = u16::try_from(raw.len())
            .map_err(|_| EconError::Serialization("columnar dict entry too long".into()))?;
        buf.extend_from_slice(&len.to_le_bytes());
        buf.extend_from_slice(raw);
    }
    Ok(())
}

/// Pure-Rust Structure-of-Arrays (SoA) columnar encoding with dictionary tables,
/// validity bitmasks (missing values stay `None`), and a trailing SHA-256 checksum.
pub fn encode_columnar_ipc(obs: &[Observation]) -> Result<Vec<u8>, EconError> {
    let n = obs.len();
    let epoch = epoch_date();

    let (mut ds_dict, mut ds_map) = (Vec::new(), HashMap::new());
    let (mut c_dict, mut c_map) = (Vec::new(), HashMap::new());
    let (mut i_dict, mut i_map) = (Vec::new(), HashMap::new());
    let (mut u_dict, mut u_map) = (Vec::new(), HashMap::new());
    let (mut s_dict, mut s_map) = (Vec::new(), HashMap::new());

    let mut ds_col = Vec::with_capacity(n);
    let mut c_col = Vec::with_capacity(n);
    let mut i_col = Vec::with_capacity(n);
    let mut u_col = Vec::with_capacity(n);
    let mut s_col = Vec::with_capacity(n);
    let mut obs_days = Vec::with_capacity(n);
    let mut pub_valid = vec![0u8; n.div_ceil(8)];
    let mut pub_days = Vec::with_capacity(n);
    let mut val_valid = vec![0u8; n.div_ceil(8)];
    let mut values = Vec::with_capacity(n);
    let mut freq_col = Vec::with_capacity(n);
    let mut qual_col = Vec::with_capacity(n);
    let mut ver_col = Vec::with_capacity(n);

    for (idx, o) in obs.iter().enumerate() {
        ds_col.push(intern(&mut ds_dict, &mut ds_map, &o.dataset_id));
        c_col.push(intern(&mut c_dict, &mut c_map, &o.country_iso3));
        i_col.push(intern(&mut i_dict, &mut i_map, &o.indicator_code));
        u_col.push(intern(&mut u_dict, &mut u_map, o.unit.as_str()));
        s_col.push(intern(&mut s_dict, &mut s_map, &o.source_attribution));
        obs_days.push(o.observation_date.signed_duration_since(epoch).num_days() as i32);

        if let Some(pd) = o.publication_date {
            pub_valid[idx / 8] |= 1 << (idx % 8);
            pub_days.push(pd.signed_duration_since(epoch).num_days() as i32);
        } else {
            pub_days.push(0);
        }
        if let Some(v) = o.value.filter(|v| v.is_finite()) {
            val_valid[idx / 8] |= 1 << (idx % 8);
            values.push(v);
        } else {
            values.push(0.0);
        }
        freq_col.push(match o.frequency {
            Frequency::Daily => 0,
            Frequency::Weekly => 1,
            Frequency::Monthly => 2,
            Frequency::Quarterly => 3,
            Frequency::Annual => 4,
            Frequency::Irregular => 5,
        });
        qual_col.push(match o.quality {
            DataQualityFlag::Observed => 0,
            DataQualityFlag::Estimated => 1,
            DataQualityFlag::Provisional => 2,
            DataQualityFlag::Revised => 3,
            DataQualityFlag::Missing => 4,
            DataQualityFlag::Proxy => 5,
            DataQualityFlag::Simulated => 6,
        });
        ver_col.push(o.dataset_version);
    }

    let mut body = Vec::with_capacity(128 + n * 38);
    body.extend_from_slice(COLUMNAR_MAGIC);
    let n_u32 =
        u32::try_from(n).map_err(|_| EconError::Serialization("row count overflow".into()))?;
    body.extend_from_slice(&n_u32.to_le_bytes());

    write_dict(&mut body, &ds_dict)?;
    write_dict(&mut body, &c_dict)?;
    write_dict(&mut body, &i_dict)?;
    write_dict(&mut body, &u_dict)?;
    write_dict(&mut body, &s_dict)?;

    for col in [&ds_col, &c_col, &i_col, &u_col, &s_col] {
        for &v in col {
            body.extend_from_slice(&v.to_le_bytes());
        }
    }
    for &d in &obs_days {
        body.extend_from_slice(&d.to_le_bytes());
    }
    body.extend_from_slice(&pub_valid);
    for &d in &pub_days {
        body.extend_from_slice(&d.to_le_bytes());
    }
    body.extend_from_slice(&val_valid);
    for &v in &values {
        body.extend_from_slice(&v.to_le_bytes());
    }
    body.extend_from_slice(&freq_col);
    body.extend_from_slice(&qual_col);
    for &ver in &ver_col {
        body.extend_from_slice(&ver.to_le_bytes());
    }

    let digest = Sha256::digest(&body);
    body.extend_from_slice(&digest);
    Ok(body)
}

/// Decodes and SHA-256-verifies a columnar SoA batch emitted by `encode_columnar_ipc`.
pub fn decode_columnar_ipc(bytes: &[u8]) -> Result<Vec<Observation>, EconError> {
    if bytes.len() > MAX_DECOMPRESSED_BYTES {
        return Err(EconError::PayloadTooLarge {
            size: bytes.len(),
            limit: MAX_DECOMPRESSED_BYTES,
        });
    }
    if bytes.len() < 44 {
        return Err(EconError::ParseError("columnar payload too short".into()));
    }
    let split = bytes.len() - 32;
    let (body, footer) = bytes.split_at(split);
    let actual_digest = Sha256::digest(body);
    if actual_digest.as_slice() != footer {
        return Err(EconError::ChecksumMismatch {
            expected: hex::encode(footer),
            actual: hex::encode(actual_digest),
        });
    }

    struct Cur<'a> {
        b: &'a [u8],
        p: usize,
    }
    impl<'a> Cur<'a> {
        fn take(&mut self, len: usize) -> Result<&'a [u8], EconError> {
            let end = self
                .p
                .checked_add(len)
                .ok_or_else(|| EconError::ParseError("columnar cursor overflow".into()))?;
            if end > self.b.len() {
                return Err(EconError::ParseError(
                    "unexpected EOF in columnar batch".into(),
                ));
            }
            let s = &self.b[self.p..end];
            self.p = end;
            Ok(s)
        }
        fn u16(&mut self) -> Result<u16, EconError> {
            let s = self.take(2)?;
            Ok(u16::from_le_bytes([s[0], s[1]]))
        }
        fn u32(&mut self) -> Result<u32, EconError> {
            let s = self.take(4)?;
            Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        }
        fn i32(&mut self) -> Result<i32, EconError> {
            let s = self.take(4)?;
            Ok(i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        }
        fn u64(&mut self) -> Result<u64, EconError> {
            let s = self.take(8)?;
            Ok(u64::from_le_bytes(s.try_into().unwrap()))
        }
        fn f64(&mut self) -> Result<f64, EconError> {
            let s = self.take(8)?;
            Ok(f64::from_le_bytes(s.try_into().unwrap()))
        }
        fn dict(&mut self) -> Result<Vec<String>, EconError> {
            let cnt = self.u32()? as usize;
            if cnt > 100_000 {
                return Err(EconError::ParseError("columnar dict too large".into()));
            }
            let mut out = Vec::with_capacity(cnt.min(4096));
            for _ in 0..cnt {
                let len = self.u16()? as usize;
                let raw = self.take(len)?;
                let s = std::str::from_utf8(raw).map_err(|e| {
                    EconError::ParseError(format!("invalid UTF-8 in columnar dict: {e}"))
                })?;
                out.push(s.to_string());
            }
            Ok(out)
        }
        fn u16_col(&mut self, n: usize) -> Result<Vec<u16>, EconError> {
            let mut out = Vec::with_capacity(n.min(65_536));
            for _ in 0..n {
                out.push(self.u16()?);
            }
            Ok(out)
        }
    }

    let mut cur = Cur { b: body, p: 0 };
    if cur.take(8)? != COLUMNAR_MAGIC {
        return Err(EconError::ParseError("invalid columnar magic".into()));
    }
    let n = cur.u32()? as usize;
    if n > 2_000_000 {
        return Err(EconError::ParseError(
            "columnar row count exceeds limit".into(),
        ));
    }

    let ds_dict = cur.dict()?;
    let c_dict = cur.dict()?;
    let i_dict = cur.dict()?;
    let u_dict = cur.dict()?;
    let s_dict = cur.dict()?;

    let ds_col = cur.u16_col(n)?;
    let c_col = cur.u16_col(n)?;
    let i_col = cur.u16_col(n)?;
    let u_col = cur.u16_col(n)?;
    let s_col = cur.u16_col(n)?;

    let mut obs_days = Vec::with_capacity(n);
    for _ in 0..n {
        obs_days.push(cur.i32()?);
    }
    let pub_valid = cur.take(n.div_ceil(8))?.to_vec();
    let mut pub_days = Vec::with_capacity(n);
    for _ in 0..n {
        pub_days.push(cur.i32()?);
    }
    let val_valid = cur.take(n.div_ceil(8))?.to_vec();
    let mut values = Vec::with_capacity(n);
    for _ in 0..n {
        values.push(cur.f64()?);
    }
    let freq_col = cur.take(n)?.to_vec();
    let qual_col = cur.take(n)?.to_vec();
    let mut ver_col = Vec::with_capacity(n);
    for _ in 0..n {
        ver_col.push(cur.u64()?);
    }

    let epoch = epoch_date();
    let resolve = |dict: &[String], idx: u16| -> Result<String, EconError> {
        dict.get(idx as usize)
            .cloned()
            .ok_or_else(|| EconError::ParseError(format!("dict index {idx} out of bounds")))
    };

    let mut out = Vec::with_capacity(n);
    for idx in 0..n {
        let dataset_id = resolve(&ds_dict, ds_col[idx])?;
        let country_iso3 = resolve(&c_dict, c_col[idx])?;
        let indicator_code = resolve(&i_dict, i_col[idx])?;
        let unit = Unit::from_label(&resolve(&u_dict, u_col[idx])?);
        let source_attribution = resolve(&s_dict, s_col[idx])?;
        let observation_date = epoch + chrono::Duration::days(obs_days[idx] as i64);
        let publication_date = ((pub_valid[idx / 8] & (1 << (idx % 8))) != 0)
            .then(|| epoch + chrono::Duration::days(pub_days[idx] as i64));
        let value = ((val_valid[idx / 8] & (1 << (idx % 8))) != 0)
            .then_some(values[idx])
            .filter(|v| v.is_finite());
        let frequency = match freq_col[idx] {
            0 => Frequency::Daily,
            1 => Frequency::Weekly,
            2 => Frequency::Monthly,
            3 => Frequency::Quarterly,
            4 => Frequency::Annual,
            _ => Frequency::Irregular,
        };
        let quality = match qual_col[idx] {
            0 => DataQualityFlag::Observed,
            1 => DataQualityFlag::Estimated,
            2 => DataQualityFlag::Provisional,
            3 => DataQualityFlag::Revised,
            4 => DataQualityFlag::Missing,
            5 => DataQualityFlag::Proxy,
            6 => DataQualityFlag::Simulated,
            _ => DataQualityFlag::Observed,
        };
        let obs_id = stable_obs_id(
            &dataset_id,
            &country_iso3,
            None,
            &indicator_code,
            observation_date,
            frequency,
        );
        out.push(Observation {
            obs_id,
            dataset_id,
            country_iso3,
            region_code: None,
            indicator_code,
            observation_date,
            publication_date,
            revision_date: None,
            value,
            exact_value: None,
            currency: None,
            unit,
            frequency,
            seasonal_adjustment: SeasonalAdjustment::Unknown,
            quality,
            confidence_low: None,
            confidence_high: None,
            source_attribution,
            dataset_version: ver_col[idx],
        });
    }
    Ok(out)
}

/// Atomically writes a Brotli-compressed SoA columnar partition file (`.ocf`).
pub fn write_columnar_compressed(path: &Path, obs: &[Observation]) -> Result<u64, EconError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| EconError::Io(format!("create columnar dir {}: {e}", parent.display())))?;
    }
    let raw = encode_columnar_ipc(obs)?;
    let (codec, payload) = maybe_compress_brotli(&raw)?;
    let mut file_bytes = Vec::with_capacity(5 + payload.len());
    file_bytes.extend_from_slice(b"OCF1");
    file_bytes.push(codec.to_tag());
    file_bytes.extend_from_slice(&payload);

    let tmp_path = path.with_extension("ocf.tmp");
    std::fs::write(&tmp_path, &file_bytes)
        .map_err(|e| EconError::Io(format!("write temp columnar {}: {e}", tmp_path.display())))?;
    std::fs::rename(&tmp_path, path)
        .map_err(|e| EconError::Io(format!("atomic columnar rename failed: {e}")))?;
    Ok(file_bytes.len() as u64)
}

pub fn read_columnar_compressed(path: &Path) -> Result<Vec<Observation>, EconError> {
    let bytes = std::fs::read(path)
        .map_err(|e| EconError::Io(format!("read columnar {}: {e}", path.display())))?;
    if bytes.len() < 5 || &bytes[0..4] != b"OCF1" {
        return Err(EconError::ParseError("invalid columnar file header".into()));
    }
    let codec = CompressionCodec::from_tag(bytes[4])?;
    let raw = decompress_bounded(codec, &bytes[5..], MAX_DECOMPRESSED_BYTES)?;
    decode_columnar_ipc(&raw)
}
