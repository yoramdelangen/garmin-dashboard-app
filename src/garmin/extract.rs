//! Garmin payloads are loosely typed (fields are often null/missing). We store the raw JSON
//! and pull a few normalised numbers out tolerantly. VERIFY key names against real responses
//! (see /debug/raw in the app) and extend the candidate lists.
use serde_json::Value;

/// Depth-limited search for the first numeric value under any of `keys` (priority order).
pub fn find_f64(v: &Value, keys: &[&str]) -> Option<f64> {
    fn walk(v: &Value, key: &str, depth: u8) -> Option<f64> {
        if depth > 5 {
            return None;
        }
        match v {
            Value::Object(m) => {
                if let Some(n) = m.get(key).and_then(|x| x.as_f64()) {
                    return Some(n);
                }
                m.values().find_map(|c| walk(c, key, depth + 1))
            }
            Value::Array(a) => a.iter().find_map(|c| walk(c, key, depth + 1)),
            _ => None,
        }
    }
    keys.iter().find_map(|k| walk(v, k, 0))
}

pub fn find_str(v: &Value, keys: &[&str]) -> Option<String> {
    fn walk(v: &Value, key: &str, depth: u8) -> Option<String> {
        if depth > 4 {
            return None;
        }
        match v {
            Value::Object(m) => {
                if let Some(s) = m.get(key).and_then(|x| x.as_str()) {
                    return Some(s.to_string());
                }
                m.values().find_map(|c| walk(c, key, depth + 1))
            }
            Value::Array(a) => a.iter().find_map(|c| walk(c, key, depth + 1)),
            _ => None,
        }
    }
    keys.iter().find_map(|k| walk(v, k, 0))
}

/// Sleep stage seconds [deep, light, rem, awake] from a dailySleep response, `None` when no stage is present.
/// VERIFY the key names against a real response (see /debug/raw); Garmin Connect uses these in `dailySleepDTO`.
pub fn sleep_stages(v: &Value) -> Option<[Option<f64>; 4]> {
    let g = |k: &str| find_f64(v, &[k]).filter(|x| *x >= 0.0);
    let st = [g("deepSleepSeconds"), g("lightSleepSeconds"), g("remSleepSeconds"), g("awakeSleepSeconds")];
    st.iter().any(Option::is_some).then_some(st)
}

pub fn is_run(type_key: Option<&str>) -> bool {
    type_key.map(|t| t.contains("run")).unwrap_or(false)
}

/// Running metrics from one activity-list item. Key names follow Garmin Connect's activity
/// summary; every field is optional (watch model / activity type decides what exists).
pub fn run_doc(id: i64, a: &Value) -> Value {
    let g = |k: &str| a.get(k).and_then(|x| x.as_f64());
    serde_json::json!({
        "garmin_id": id,
        "avg_speed": g("averageSpeed"),
        "max_hr": g("maxHR"),
        "cadence": g("averageRunningCadenceInStepsPerMinute"),
        "stride_cm": g("avgStrideLength"),
        "gct_ms": g("avgGroundContactTime"),
        "vert_osc_cm": g("avgVerticalOscillation"),
        "vo2max": g("vO2MaxValue"),
        "elev_gain": g("elevationGain"),
        "load": g("activityTrainingLoad"),
        "te_aerobic": g("aerobicTrainingEffect"),
        "te_anaerobic": g("anaerobicTrainingEffect"),
        "z1": g("hrTimeInZone_1"), "z2": g("hrTimeInZone_2"), "z3": g("hrTimeInZone_3"),
        "z4": g("hrTimeInZone_4"), "z5": g("hrTimeInZone_5"),
    })
}

/// Laps from an activity "splits" response. Tolerant: accepts `lapDTOs` or `splits`
/// (top level or nested) and a bare array.
pub fn laps(v: &Value) -> Vec<Value> {
    let arr = ["lapDTOs", "splits", "laps"]
        .iter()
        .find_map(|k| v.get(*k).and_then(|x| x.as_array()))
        .or_else(|| v.as_array());
    let Some(arr) = arr else { return vec![] };
    arr.iter()
        .filter_map(|l| {
            let g = |k: &str| l.get(k).and_then(|x| x.as_f64());
            let dist = g("distance")?;
            let dur = g("duration").or_else(|| g("elapsedDuration"))?;
            Some(serde_json::json!({
                "kind": l.get("intensityType").and_then(|x| x.as_str()).map(|s| s.to_lowercase()).unwrap_or_else(|| "lap".into()),
                "distance_m": dist, "duration_s": dur,
                "avg_hr": g("averageHR"), "max_hr": g("maxHR"),
                "cadence": g("averageRunCadence").or_else(|| g("averageRunningCadenceInStepsPerMinute")),
                "elev_gain": g("elevationGain"),
            }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn laps_parse_and_skip_junk() {
        let v = json!({"lapDTOs":[{"distance":800.0,"duration":200.0,"averageHR":170.0,"intensityType":"INTERVAL"},{"foo":1},{"distance":400.0,"duration":150.0,"intensityType":"RECOVERY"}]});
        let l = laps(&v);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0]["kind"], "interval");
        assert_eq!(laps(&json!({"x": 1})).len(), 0);
        assert!(is_run(Some("trail_running")) && !is_run(Some("cycling")) && !is_run(None));
    }
}

#[cfg(test)]
mod stage_tests {
    use super::*;
    #[test]
    fn stages_are_found_when_present_and_absent_otherwise() {
        let v = serde_json::json!({"dailySleepDTO": {"sleepTimeSeconds": 25000, "deepSleepSeconds": 3600, "lightSleepSeconds": 15000, "remSleepSeconds": 5400, "awakeSleepSeconds": 600}});
        assert_eq!(sleep_stages(&v), Some([Some(3600.0), Some(15000.0), Some(5400.0), Some(600.0)]));
        assert_eq!(sleep_stages(&serde_json::json!({"dailySleepDTO": {"sleepTimeSeconds": 25000}})), None);
        assert_eq!(sleep_stages(&Value::Null), None);
    }
}
