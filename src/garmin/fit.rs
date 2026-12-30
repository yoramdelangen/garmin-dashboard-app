//! Minimal reader for Garmin FIT activity files. Only the `lap` messages (global message 19)
//! are decoded; everything else is skipped. No FIT crate: the format is small and this keeps
//! the Pi build light. Written from the public FIT file-structure description; checked with
//! files built in the tests below, NOT yet against a real Garmin download.
use anyhow::{bail, Result};
use serde_json::{json, Value};

const MSG_LAP: u16 = 19;
/// Upper bound for an unzipped activity file (a long run is well under 2 MB).
const MAX_FIT_BYTES: usize = 20 * 1024 * 1024;

struct Def {
    global: u16,
    big: bool,
    fields: Vec<(u8, usize, u8)>, // (field number, size, base type)
    dev_size: usize,
}

/// One integer field; `None` for FIT's "invalid" marker or an unsupported type/size.
fn int(b: &[u8], big: bool, base: u8) -> Option<i64> {
    let t = base & 0x1F;
    let want = match t {
        0 | 1 | 2 | 0x0A => 1,
        3 | 4 | 0x0B => 2,
        5 | 6 | 0x0C => 4,
        _ => return None,
    };
    if b.len() != want {
        return None;
    }
    let raw: u64 = match want {
        1 => b[0] as u64,
        2 => {
            let a = [b[0], b[1]];
            (if big { u16::from_be_bytes(a) } else { u16::from_le_bytes(a) }) as u64
        }
        _ => {
            let a = [b[0], b[1], b[2], b[3]];
            (if big { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) }) as u64
        }
    };
    let bits = want * 8;
    if matches!(t, 0x0A | 0x0B | 0x0C) {
        return (raw != 0).then_some(raw as i64); // "z" types: 0 is invalid
    }
    if matches!(t, 1 | 3 | 5) {
        if raw == (1u64 << (bits - 1)) - 1 {
            return None; // signed invalid = max value
        }
        let sh = 64 - bits;
        return Some(((raw << sh) as i64) >> sh);
    }
    (raw != (1u64 << bits) - 1).then_some(raw as i64)
}

fn kind_of(intensity: Option<i64>) -> &'static str {
    match intensity {
        Some(0) => "active",
        Some(1) => "rest",
        Some(2) => "warmup",
        Some(3) => "cooldown",
        Some(4) => "recovery",
        Some(5) => "interval",
        _ => "lap",
    }
}

fn lap_json(f: &std::collections::HashMap<u8, i64>) -> Option<Value> {
    let g = |k: u8| f.get(&k).copied();
    let dist = g(9)? as f64 / 100.0;
    let dur = g(8).or_else(|| g(7))? as f64 / 1000.0;
    if dist <= 0.0 || dur <= 0.0 {
        return None;
    }
    Some(json!({
        "kind": kind_of(g(23)),
        "distance_m": dist,
        "duration_s": dur,
        "avg_hr": g(15).map(|x| x as f64),
        "max_hr": g(16).map(|x| x as f64),
        // the file stores strides per minute for running; the app shows steps per minute
        "cadence": g(17).map(|x| (x * 2) as f64),
        "elev_gain": g(21).map(|x| x as f64),
        "step": g(71),
    }))
}

fn parse(data: &[u8], laps: &mut Vec<Value>) -> Result<()> {
    if data.len() < 14 || &data[8..12] != b".FIT" {
        bail!("not a FIT file");
    }
    let hs = data[0] as usize;
    if hs != 12 && hs != 14 {
        bail!("unexpected FIT header size {hs}");
    }
    let size = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
    let end = (hs + size).min(data.len());
    let mut defs: [Option<Def>; 16] = std::array::from_fn(|_| None);
    let mut pos = hs;
    while pos < end {
        let h = data[pos];
        pos += 1;
        let (local, is_def, dev) = if h & 0x80 != 0 {
            (((h >> 5) & 3) as usize, false, false) // compressed-timestamp data message
        } else {
            ((h & 0x0F) as usize, h & 0x40 != 0, h & 0x20 != 0)
        };
        if is_def {
            if pos + 5 > end {
                bail!("truncated definition");
            }
            let big = data[pos + 1] == 1;
            let global = if big { u16::from_be_bytes([data[pos + 2], data[pos + 3]]) } else { u16::from_le_bytes([data[pos + 2], data[pos + 3]]) };
            let n = data[pos + 4] as usize;
            pos += 5;
            if pos + n * 3 > end {
                bail!("truncated definition");
            }
            let fields = (0..n).map(|i| (data[pos + i * 3], data[pos + i * 3 + 1] as usize, data[pos + i * 3 + 2])).collect();
            pos += n * 3;
            let mut dev_size = 0;
            if dev {
                if pos >= end {
                    bail!("truncated definition");
                }
                let nd = data[pos] as usize;
                pos += 1;
                if pos + nd * 3 > end {
                    bail!("truncated definition");
                }
                dev_size = (0..nd).map(|i| data[pos + i * 3 + 1] as usize).sum();
                pos += nd * 3;
            }
            defs[local] = Some(Def { global, big, fields, dev_size });
        } else {
            let Some(d) = defs[local].as_ref() else { bail!("data message without definition") };
            let total: usize = d.fields.iter().map(|f| f.1).sum::<usize>() + d.dev_size;
            if pos + total > end {
                bail!("truncated data message");
            }
            if d.global == MSG_LAP {
                let mut vals = std::collections::HashMap::new();
                let mut at = pos;
                for &(num, sz, base) in &d.fields {
                    if let Some(v) = int(&data[at..at + sz], d.big, base) {
                        vals.insert(num, v);
                    }
                    at += sz;
                }
                // enhanced speed etc. are not needed: pace is computed from distance and time
                if let Some(l) = lap_json(&vals) {
                    laps.push(l);
                }
            }
            pos += total;
        }
    }
    Ok(())
}

/// The laps of a FIT file, in order. A damaged file still gives the laps read before the damage.
pub fn laps(data: &[u8]) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    match parse(data, &mut out) {
        Ok(()) => Ok(out),
        Err(_) if !out.is_empty() => Ok(out),
        Err(e) => Err(e),
    }
}

/// Garmin serves an activity download as a ZIP holding one `.fit`; accept a bare FIT file too.
pub fn unwrap_download(b: &[u8]) -> Result<Vec<u8>> {
    if b.len() >= 12 && &b[8..12] == b".FIT" {
        return Ok(b.to_vec());
    }
    if b.len() < 30 || b[..4] != [0x50, 0x4B, 0x03, 0x04] {
        bail!("the download is neither a FIT file nor a ZIP");
    }
    let u16at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let u32at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
    let (flags, method, csize) = (u16at(6), u16at(8), u32at(18));
    let start = 30 + u16at(26) + u16at(28);
    if start > b.len() {
        bail!("damaged ZIP");
    }
    let known = flags & 8 == 0 && csize > 0; // otherwise the size follows the data
    let body = if known { b.get(start..start + csize).ok_or_else(|| anyhow::anyhow!("damaged ZIP"))? } else { &b[start..] };
    let out = match method {
        0 if known => body.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(body, MAX_FIT_BYTES).map_err(|e| anyhow::anyhow!("cannot unzip the activity file: {:?}", e.status))?,
        m => bail!("unsupported ZIP method {m}"),
    };
    if out.len() < 12 || &out[8..12] != b".FIT" {
        bail!("the ZIP does not hold a FIT file");
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn header(size: usize) -> Vec<u8> {
        let mut v = vec![14, 0x20, 0, 0];
        v.extend((size as u32).to_le_bytes());
        v.extend(b".FIT");
        v.extend([0, 0]);
        v
    }
    fn finish(mut body: Vec<u8>) -> Vec<u8> {
        let mut f = header(body.len());
        f.append(&mut body);
        f.extend([0, 0]); // CRC (not checked)
        f
    }
    /// Definition for a lap message, local type 1: start_time, elapsed, timer, distance, avg_hr, max_hr, cadence, ascent, intensity.
    fn lap_def(big: bool, dev: bool) -> Vec<u8> {
        let mut d = vec![0x41 | if dev { 0x20 } else { 0 }, 0, big as u8];
        d.extend(if big { 19u16.to_be_bytes() } else { 19u16.to_le_bytes() });
        let f: &[(u8, u8, u8)] = &[(2, 4, 0x86), (7, 4, 0x86), (8, 4, 0x86), (9, 4, 0x86), (15, 1, 2), (16, 1, 2), (17, 1, 2), (21, 2, 0x84), (23, 1, 0)];
        d.push(f.len() as u8);
        for x in f {
            d.extend([x.0, x.1, x.2]);
        }
        if dev {
            d.extend([1, 7, 3, 0]); // one developer field of 3 bytes
        }
        d
    }
    #[allow(clippy::too_many_arguments)]
    fn lap_data(big: bool, dev: bool, elapsed: u32, timer: u32, dist: u32, hr: u8, maxhr: u8, cad: u8, asc: u16, inten: u8) -> Vec<u8> {
        let w32 = |x: u32| if big { x.to_be_bytes() } else { x.to_le_bytes() };
        let mut d = vec![0x01];
        d.extend(w32(1000));
        d.extend(w32(elapsed));
        d.extend(w32(timer));
        d.extend(w32(dist));
        d.extend([hr, maxhr, cad]);
        d.extend(if big { asc.to_be_bytes() } else { asc.to_le_bytes() });
        d.push(inten);
        if dev {
            d.extend([9, 9, 9]);
        }
        d
    }

    /// A Garmin-style download (ZIP holding a FIT file) with a warm-up and an interval lap.
    pub(crate) fn sample_zip() -> Vec<u8> {
        let mut b = lap_def(false, false);
        b.extend(lap_data(false, false, 305_000, 300_000, 100_000, 150, 160, 80, 12, 2));
        b.extend(lap_data(false, false, 250_000, 250_000, 100_000, 170, 178, 90, 3, 5));
        let fit = finish(b);
        let packed = miniz_oxide::deflate::compress_to_vec(&fit, 6);
        let mut z = vec![0x50, 0x4B, 3, 4, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        z.extend((packed.len() as u32).to_le_bytes());
        z.extend((fit.len() as u32).to_le_bytes());
        z.extend([5, 0, 0, 0]);
        z.extend(b"a.fit");
        z.extend(packed);
        z
    }

    #[test]
    fn reads_laps_between_other_messages() {
        let mut b = vec![0x40, 0, 0, 20, 0, 1, 3, 4, 0x86]; // definition of message 20 (record), 1 field
        b.extend([0x00, 1, 2, 3, 4]); // a record data message: skipped
        b.extend(lap_def(false, false));
        b.extend(lap_data(false, false, 305_000, 300_000, 100_000, 150, 160, 80, 12, 2)); // 1 km warm-up
        b.extend([0xA0]); // compressed-timestamp header, local type 1 ...
        let mut d = lap_data(false, false, 250_000, 250_000, 100_000, 170, 178, 90, 3, 5);
        d.remove(0); // ... which has no header byte of its own
        b.extend(d);
        let l = laps(&finish(b)).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!((l[0]["kind"].as_str(), l[0]["distance_m"].as_f64(), l[0]["duration_s"].as_f64()), (Some("warmup"), Some(1000.0), Some(300.0)));
        assert_eq!((l[0]["avg_hr"].as_f64(), l[0]["cadence"].as_f64(), l[0]["elev_gain"].as_f64()), (Some(150.0), Some(160.0), Some(12.0)));
        assert_eq!((l[1]["kind"].as_str(), l[1]["avg_hr"].as_f64(), l[1]["max_hr"].as_f64()), (Some("interval"), Some(170.0), Some(178.0)));
    }

    #[test]
    fn big_endian_and_developer_fields() {
        let mut b = lap_def(true, true);
        b.extend(lap_data(true, true, 360_000, 355_000, 100_000, 140, 150, 82, 5, 0));
        let l = laps(&finish(b)).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!((l[0]["distance_m"].as_f64(), l[0]["duration_s"].as_f64(), l[0]["kind"].as_str()), (Some(1000.0), Some(355.0), Some("active")));
    }

    #[test]
    fn invalid_values_become_none_and_empty_laps_are_skipped() {
        let mut b = lap_def(false, false);
        b.extend(lap_data(false, false, 300_000, 300_000, 100_000, 0xFF, 0xFF, 0xFF, 0xFFFF, 0xFF)); // all optional fields invalid
        b.extend(lap_data(false, false, 0, 0, 0, 100, 110, 70, 0, 0)); // empty lap
        let l = laps(&finish(b)).unwrap();
        assert_eq!(l.len(), 1);
        assert!(l[0]["avg_hr"].is_null() && l[0]["cadence"].is_null() && l[0]["elev_gain"].is_null());
        assert_eq!(l[0]["kind"], "lap");
    }

    #[test]
    fn damaged_file_keeps_what_was_read() {
        let mut b = lap_def(false, false);
        b.extend(lap_data(false, false, 300_000, 300_000, 100_000, 150, 160, 80, 1, 0));
        let mut second = lap_data(false, false, 300_000, 300_000, 100_000, 150, 160, 80, 1, 0);
        second.truncate(10);
        b.extend(second);
        let mut f = header(b.len());
        f.extend(b);
        assert_eq!(laps(&f).unwrap().len(), 1);
        assert!(laps(b"not a fit file at all, just text").is_err());
        assert!(laps(&[]).is_err());
    }

    #[test]
    fn zip_wrapping_is_removed() {
        let mut b = lap_def(false, false);
        b.extend(lap_data(false, false, 300_000, 300_000, 100_000, 150, 160, 80, 1, 0));
        let fit = finish(b);
        assert_eq!(unwrap_download(&fit).unwrap(), fit); // bare file passes through
        let zip = |method: u16, flags: u16, data: &[u8], csize: u32| {
            let mut z = vec![0x50, 0x4B, 3, 4, 20, 0];
            z.extend(flags.to_le_bytes());
            z.extend(method.to_le_bytes());
            z.extend([0; 4]); // time, date
            z.extend([0; 4]); // crc
            z.extend(csize.to_le_bytes());
            z.extend((fit.len() as u32).to_le_bytes());
            z.extend(8u16.to_le_bytes());
            z.extend(0u16.to_le_bytes());
            z.extend(b"a.fit\0\0\0");
            z.extend(data);
            z
        };
        let stored = zip(0, 0, &fit, fit.len() as u32);
        assert_eq!(unwrap_download(&stored).unwrap(), fit);
        let packed = miniz_oxide::deflate::compress_to_vec(&fit, 6);
        assert_eq!(unwrap_download(&zip(8, 0, &packed, packed.len() as u32)).unwrap(), fit);
        // sizes after the data (flag bit 3): the deflate stream ends by itself
        let mut tail = packed.clone();
        tail.extend([0x50, 0x4B, 7, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(unwrap_download(&zip(8, 8, &tail, 0)).unwrap(), fit);
        assert!(unwrap_download(b"<html>forbidden</html> and more text here").is_err());
        assert!(unwrap_download(&zip(9, 0, &packed, packed.len() as u32)).is_err());
    }
}
