//! The coach agent: system prompt + memory context + tool loop over the user's own data.
use crate::{
    ai::{Msg, ToolDef},
    predict,
    state::AppState,
};
use anyhow::{bail, Result};
use serde_json::{json, Value};

mod edit;
pub mod trainplan;

const MAX_STEPS: usize = 8;

pub fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "run_script",
            description: "Code Mode: run a short Rhai script that calls the other tools in one go, e.g. `let d = tool(\"get_daily_metrics\", #{days: 14}); let s = 0.0; for r in d { s += r.sleep_hours; } s / d.len()`. Returns the value of the last expression as JSON. Use it to combine or aggregate many reads without many round trips. No file, network or clock access; limited steps and time.",
            schema: json!({"type":"object","properties":{"code":{"type":"string","maxLength":4000}},"required":["code"]}),
        },
        ToolDef {
            name: "get_daily_metrics",
            description: "Daily health rows (sleep_hours, sleep_score, hrv_last_night, resting_hr, sleep_avg_hr (average heart rate during sleep), stress_avg, body_battery_high/low, steps) for the last N days, oldest first.",
            schema: json!({"type":"object","properties":{"days":{"type":"integer","minimum":1,"maximum":180}},"required":["days"]}),
        },
        ToolDef {
            name: "get_activities",
            description: "Most recent workouts (type, start, distance_m, duration_s, avg_hr, calories).",
            schema: json!({"type":"object","properties":{"limit":{"type":"integer","minimum":1,"maximum":100}},"required":["limit"]}),
        },
        ToolDef {
            name: "get_running_summary",
            description: "Running analytics for the last N days compared with the previous N days: runs, km, time, pace, HR, longest run, elevation, training load, cadence/stride/ground contact, VO2max, HR-zone minutes, easy share (Z1-Z2), efficiency (m per heartbeat), plus weekly km for 12 weeks, ramp rate and personal bests.",
            schema: json!({"type":"object","properties":{"days":{"type":"integer","minimum":7,"maximum":180}},"required":["days"]}),
        },
        ToolDef {
            name: "get_run_detail",
            description: "One run with its laps/splits (kind, distance_m, duration_s, avg_hr, cadence) and, when it is an interval session, a rep summary (reps, avg/best pace, fade). Use garmin_id from get_activities.",
            schema: json!({"type":"object","properties":{"garmin_id":{"type":"integer"}},"required":["garmin_id"]}),
        },
        ToolDef {
            name: "get_readiness",
            description: "Today's readiness score (0-100) with the reasons, computed from HRV, resting HR, sleep and body battery vs. the athlete's 14-day baseline.",
            schema: json!({"type":"object","properties":{}}),
        },
        ToolDef {
            name: "get_goals",
            description: "The user's active goals (name, metric, target, deadline).",
            schema: json!({"type":"object","properties":{}}),
        },
        ToolDef {
            name: "predict_metric",
            description: "Linear trend projection of a daily metric over the last 60 days toward a target. Returns slope/day, current value and estimated days to reach the target.",
            schema: json!({"type":"object","properties":{"metric":{"type":"string","enum":["resting_hr","hrv_last_night","sleep_hours","steps","stress_avg"]},"target":{"type":"number"},"deadline_in_days":{"type":"number"}},"required":["metric","target"]}),
        },
        ToolDef {
            name: "get_events",
            description: "Life events (injuries, baby, puppy, night shifts) with severity, phase, impact and the pain-free workout streak. Open events affect training.",
            schema: json!({"type":"object","properties":{}}),
        },
        ToolDef {
            name: "log_event",
            description: "Record a life event the user told you about. For injuries give body_part and severity 1-3. Impact values 0-3 are your best inference (they are marked as model-inferred).",
            schema: json!({"type":"object","properties":{"kind":{"type":"string","enum":["injury","baby","puppy","shifts","other"]},"title":{"type":"string"},"body_part":{"type":"string"},"severity":{"type":"integer","minimum":1,"maximum":3},"start_date":{"type":"string"},"impact_sleep":{"type":"integer"},"impact_energy":{"type":"integer"},"impact_time":{"type":"integer"}},"required":["kind","title"]}),
        },
        ToolDef {
            name: "get_aims",
            description: "The user's goals with current progress (race times, weight, daily targets, zone 2 share).",
            schema: json!({"type":"object","properties":{}}),
        },
        ToolDef {
            name: "get_schedule",
            description: "The combined weekly schedule (all active schedules): weekday 1=Mon..7=Sun, workout name, kind, minutes.",
            schema: json!({"type":"object","properties":{}}),
        },
        ToolDef {
            name: "get_sleep_feel",
            description: "How rested the user said they felt each morning (1 wrecked .. 5 great, plus tags and legs), paired with that night's sleep numbers, and the computed read on what goes with feeling rested. Use for 'why do I feel rested after a short night' questions. Never guess the reasons: report what this returns and say when there are too few check-ins.",
            schema: json!({"type":"object","properties":{"days":{"type":"integer","minimum":7,"maximum":180}}}),
        },
        ToolDef {
            name: "get_gear",
            description: "Gear with kilometres worn and the replace limit.",
            schema: json!({"type":"object","properties":{}}),
        },
        ToolDef {
            name: "recommend_change",
            description: "Propose changing today's workout. This does NOT change anything: the user must approve it in the app. Always use this instead of claiming a change was made.",
            schema: json!({"type":"object","properties":{"title":{"type":"string"},"from_workout":{"type":"string"},"to_workout":{"type":"string"},"reasons":{"type":"array","items":{"type":"string"}}},"required":["title","to_workout","reasons"]}),
        },
        ToolDef {
            name: "add_goal",
            description: "Add a goal to the athlete's goals (they can have several). ONLY when the athlete asked for it or agreed to it in this chat; then tell them exactly what was added. kind race: target is the finishing time (\"45:00\", \"1:45:00\") and distance_km is required; weight: target in kg; daily: target per day and metric (default steps); zone2: target is a percentage. deadline is YYYY-MM-DD (optional).",
            schema: json!({"type":"object","properties":{"kind":{"type":"string","enum":["race","weight","daily","zone2"]},"target":{"type":["string","number"]},"distance_km":{"type":"number"},"metric":{"type":"string"},"name":{"type":"string"},"deadline":{"type":"string"}},"required":["kind","target"]}),
        },
        ToolDef {
            name: "finish_goal",
            description: "Mark a goal as done (it leaves the active goals). Only when the athlete says so. id comes from get_aims.",
            schema: json!({"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}),
        },
        ToolDef {
            name: "add_to_schedule",
            description: "Put workouts on the weekly training schedule (creates the schedule and the workouts if they do not exist). ONLY when the athlete asked for a schedule or agreed to your proposal; then list exactly what you added. weekday 1=Mon..7=Sun (or a day name). kind: running, exercise or mobility. Check get_schedule first so you do not duplicate or clash with existing days, and check get_events for injuries. To change today's workout use recommend_change instead.",
            schema: json!({"type":"object","properties":{"schedule_name":{"type":"string"},"slots":{"type":"array","maxItems":21,"items":{"type":"object","properties":{"weekday":{"type":["integer","string"]},"workout_name":{"type":"string"},"kind":{"type":"string","enum":["running","exercise","mobility"]},"minutes":{"type":"integer"},"details":{"type":"string"}},"required":["weekday","workout_name"]}}},"required":["slots"]}),
        },
        ToolDef {
            name: "remove_from_schedule",
            description: "Take one workout off the weekly schedule. Only when the athlete asks. slot_id is the id from get_schedule.",
            schema: json!({"type":"object","properties":{"slot_id":{"type":"integer"}},"required":["slot_id"]}),
        },
        ToolDef {
            name: "create_training_plan",
            description: "Save a DATED multi-week plan (8-12 weeks, every session on a real date) as a DRAFT in ONE call: the whole plan at once. It changes nothing until the athlete activates it. Rules enforced: <=10% weekly volume increase, no hard days back to back, a lighter week at least every 4th week, taper before the goal, no sessions on blocked days, ends on or before the goal date. If it returns problems, fix them and send the whole plan again. aim_id (from get_aims) links it to a goal. Only when the athlete asked for a plan.",
            schema: json!({"type":"object","properties":{"title":{"type":"string"},"aim_id":{"type":"integer"},"start_date":{"type":"string"},"end_date":{"type":"string"},"summary":{"type":"string"},"sessions":{"type":"array","maxItems":100,"items":{"type":"object","properties":{"date":{"type":"string","description":"YYYY-MM-DD"},"name":{"type":"string"},"kind":{"type":"string","enum":["running","exercise","mobility"]},"intensity":{"type":"string","enum":["easy","moderate","hard"]},"minutes":{"type":"integer"},"distance_km":{"type":"number"},"details":{"type":"string"},"zone":{"type":"integer","minimum":1,"maximum":5,"description":"main heart-rate zone 1-5 (required for running)"},"pace":{"type":"string","description":"target pace, e.g. 5:30-5:50/km"},"structure":{"type":"string","description":"e.g. 10 min Z1 warm-up, 4x4 min Z4 with 3 min Z1, 10 min Z1 cool-down"}},"required":["date","name"]}}},"required":["title","start_date","end_date","sessions"]}),
        },
        ToolDef {
            name: "get_training_plan",
            description: "Read the active dated plan (or a specific plan_id, or the latest draft) with its sessions and their status.",
            schema: json!({"type":"object","properties":{"plan_id":{"type":"integer"}}}),
        },
        ToolDef {
            name: "activate_training_plan",
            description: "Activate a draft plan (or an adjustment proposal). It then replaces the weekly schedule on the dates it covers. ONLY when the athlete told you to activate it or approved it in this chat.",
            schema: json!({"type":"object","properties":{"plan_id":{"type":"integer"}},"required":["plan_id"]}),
        },
        ToolDef {
            name: "adjust_training_plan",
            description: "Propose new sessions from from_date to the end of the ACTIVE plan (full replacement list for that period) as a proposal. The active plan stays unchanged until the athlete approves the before/after on the Training page. Use after the athlete asked for a change or agreed to your recommendation.",
            schema: json!({"type":"object","properties":{"plan_id":{"type":"integer"},"from_date":{"type":"string"},"reason":{"type":"string"},"sessions":{"type":"array","maxItems":100,"items":{"type":"object","properties":{"date":{"type":"string","description":"YYYY-MM-DD"},"name":{"type":"string"},"kind":{"type":"string","enum":["running","exercise","mobility"]},"intensity":{"type":"string","enum":["easy","moderate","hard"]},"minutes":{"type":"integer"},"distance_km":{"type":"number"},"details":{"type":"string"},"zone":{"type":"integer","minimum":1,"maximum":5,"description":"main heart-rate zone 1-5 (required for running)"},"pace":{"type":"string","description":"target pace, e.g. 5:30-5:50/km"},"structure":{"type":"string","description":"e.g. 10 min Z1 warm-up, 4x4 min Z4 with 3 min Z1, 10 min Z1 cool-down"}},"required":["date","name"]}}},"required":["plan_id","sessions"]}),
        },
        ToolDef {
            name: "recommend_replan",
            description: "Proactively suggest adjusting the active plan (e.g. after a run of bad nights, low readiness, an injury, missed sessions). It only shows the athlete a suggestion with your reason; nothing changes. Never more than once per situation.",
            schema: json!({"type":"object","properties":{"reason":{"type":"string","description":"short, with the numbers"}},"required":["reason"]}),
        },
        ToolDef {
            name: "cancel_training_plan",
            description: "Cancel the active plan or discard a draft. Only when the athlete asks.",
            schema: json!({"type":"object","properties":{"plan_id":{"type":"integer"}},"required":["plan_id"]}),
        },
        ToolDef {
            name: "remember",
            description: "Store a durable fact about the user (preference, injury, constraint, decision, insight) in long-term memory.",
            schema: json!({"type":"object","properties":{"kind":{"type":"string","enum":["preference","injury","constraint","decision","insight"]},"content":{"type":"string"}},"required":["kind","content"]}),
        },
        ToolDef {
            name: "recall",
            description: "Search long-term memory by keyword (empty query = most recent).",
            schema: json!({"type":"object","properties":{"query":{"type":"string"}}}),
        },
    ]
}

pub async fn system_prompt(st: &AppState) -> String {
    let memories = st.db.recall("", 15).await.unwrap_or_default();
    let goals = st.db.goals().await.unwrap_or_default();
    let mut aims = vec![];
    for a in st.db.aims().await.unwrap_or_default() { aims.push(crate::insights::aim_view(st, &a).await); }
    let today = chrono::Local::now().format("%A %Y-%m-%d");
    let days = st.db.plan_days().await.unwrap_or_default();
    let days_line = if days.is_empty() { String::new() } else { format!("\n\nTRAINING DAYS the athlete prefers: {}. Plan sessions ONLY on these days; the rest are rest days.", crate::plan::day_list(&days)) };
    let prompt = format!(
        "You are a personal running/fitness coach and data analyst for ONE athlete, backed by their Garmin data.\n\
         Today is {today}. Be concise, specific and motivating; cite numbers from the data. \
         ALWAYS fetch data with tools before making claims about the athlete's state; never invent metrics. \
         When you learn a durable fact (injury, preference, schedule constraint, a decision), call `remember`. \
         When asked for a training plan, build it from recent load and recovery and the athlete's goal (`get_aims`, `get_events`, `get_schedule`): an 8-12 week DATED plan with every session on a real date, saved in ONE call with `create_training_plan` (it is a draft; tell the athlete to review and activate it on the Training page, or activate it with `activate_training_plan` when they tell you to). Prescribe every running session in HEART-RATE ZONES: `zone` 1-5 (easy runs and the long run Z2, tempo Z3-Z4, intervals Z4-Z5, about 80% of the time easy), a `structure` for any quality session (warm-up, work blocks in a zone, recovery, cool-down) and, when recent runs allow it (`get_running_stats`), a target `pace` range. The athlete's zones in bpm are listed below. Progression: <=10% weekly volume increase, easy/hard alternation, a lighter week every 3-4 weeks, a taper before a race. If the tool returns problems, fix and resend the whole plan. An active plan replaces the weekly schedule on its dates. To change a running plan use `adjust_training_plan` (a proposal the athlete approves). When data shows a reason (a streak of bad nights, low readiness, injury, missed sessions) you may proactively call `recommend_replan`, but NEVER change the plan yourself without agreement. \
         You are not a doctor: for pain, dizziness or illness advise rest and professional care. \
         To change TODAY's workout call `recommend_change`: it only proposes, and you tell the user it waits for their approval. \
         You CAN add goals (`add_goal`, `finish_goal`) and put workouts on the weekly schedule (`add_to_schedule`, `remove_from_schedule`), but only when the athlete asked for it or agreed to your proposal in this chat. \
         Before scheduling, read `get_schedule` and `get_events`, never double-book a day, and keep hard days apart. After writing, say exactly what you added (days, workouts, goal) and that they can edit it on the Training and Goals pages. Never claim you changed something unless the tool result says so. \
         Check open life events (injuries, night shifts, baby...) with `get_events` before recommending hard training.\n\n\
         The athlete may have SEVERAL goals at once. When asked what to target first, compare them with `get_aims` (target, current level, deadline, progress), \
         weigh deadlines, realism, injuries and recovery, say which can run in parallel and which conflict, then recommend an order.\n\n\
         LONG-TERM MEMORY (most recent first):\n{}\n\nACTIVE GOALS (trend):\n{}\n\nACTIVE AIMS (race times, weight, steps, zone 2):\n{}",
        serde_json::to_string(&memories).unwrap_or_default(),
        serde_json::to_string(&goals).unwrap_or_default(),
        serde_json::to_string(&aims).unwrap_or_default(),
    );
    let zl = trainplan::zones_line(st).await;
    format!("{prompt}{days_line}{zl}")
}

/// One user turn -> run the tool loop -> final assistant text. Persists the exchange.
pub async fn ask(st: &std::sync::Arc<AppState>, question: &str) -> Result<String> {
    ask_in(st, question, None).await
}

/// Same, but inside a chat session (history and log live in that session).
pub async fn ask_in(st: &std::sync::Arc<AppState>, question: &str, session: Option<i64>) -> Result<String> {
    ask_inner(st, question, session, true, &|_| {}).await
}

/// For the live chat: the question is already saved in the session, and `progress` is told what the coach is doing.
pub async fn ask_stream(st: &std::sync::Arc<AppState>, session: i64, progress: &(dyn Fn(&str) + Send + Sync)) -> Result<String> {
    ask_inner(st, "", Some(session), false, progress).await
}

/// The athlete's own notes for the tags on this chat (a chat can have several; the notes are combined).
async fn session_context(st: &std::sync::Arc<AppState>, session: i64) -> String {
    context_text(&st.db.session_tags(session).await.unwrap_or_default())
}

fn context_text(tags: &[Value]) -> String {
    if tags.is_empty() {
        return String::new();
    }
    let names: Vec<&str> = tags.iter().filter_map(|t| t["name"].as_str()).collect();
    let mut out = format!(
        "\n\nCHAT CONTEXT: this chat is tagged {}. The notes below were written by the athlete for these tags; treat them as background for this chat. \
         When notes from different tags conflict, say so and ask which one applies instead of guessing.\n",
        names.join(", ")
    );
    let mut left = 4000usize;
    for t in tags {
        let ctx = t["context"].as_str().unwrap_or("").trim();
        if ctx.is_empty() || left == 0 {
            continue;
        }
        let take: String = ctx.chars().take(1500.min(left)).collect();
        left -= take.chars().count();
        out.push_str(&format!("[{}] {}\n", t["name"].as_str().unwrap_or(""), take));
    }
    out
}

/// "get_daily_metrics" -> "Checking daily metrics…"
fn step_label(tool: &str) -> String {
    if tool == "run_script" {
        return "Crunching your numbers…".into();
    }
    if tool == "recommend_change" {
        return "Preparing a recommendation…".into();
    }
    let t = tool.trim_start_matches("get_").replace('_', " ");
    format!("Checking {t}…")
}

async fn ask_inner(st: &std::sync::Arc<AppState>, question: &str, session: Option<i64>, log_question: bool, progress: &(dyn Fn(&str) + Send + Sync)) -> Result<String> {
    let Some(llm) = st.llm() else {
        bail!("AI coach is not set up yet. Add an AI key in Settings (optional).");
    };
    let mut system = system_prompt(st).await;
    if let Some(id) = session {
        system.push_str(&session_context(st, id).await);
        if let Ok(Some(focus)) = st.db.session_focus(id).await {
            system.push_str(&trainplan::chat_context(st, &focus).await);
        }
    }
    let mut msgs: Vec<Msg> = vec![];
    let history = match session {
        Some(id) => st.db.session_msgs(id, 12).await.unwrap_or_default(),
        None => st.db.recent_chat(12).await.unwrap_or_default(),
    };
    // photos: only the newest few go to the model (they cost tokens)
    let mut photo_budget = 4usize;
    let mut photos: std::collections::HashMap<i64, Vec<crate::ai::Image>> = Default::default();
    if crate::ai::supports_images(st.cfg().ai_provider.as_deref().unwrap_or("anthropic")) {
        use base64::Engine as _;
        for row in history.iter().rev() {
            let (Some(id), Some("user")) = (row["id"].as_i64(), row["role"].as_str()) else { continue };
            if photo_budget == 0 { break; }
            let data = st.db.msg_image_data(id).await.unwrap_or_default();
            let imgs: Vec<crate::ai::Image> = data.into_iter().take(photo_budget).map(|(mime, d)| crate::ai::Image { mime, b64: base64::engine::general_purpose::STANDARD.encode(d) }).collect();
            photo_budget -= imgs.len();
            if !imgs.is_empty() { photos.insert(id, imgs); }
        }
    }
    for row in history {
        let content = row["content"].as_str().unwrap_or("").to_string();
        match row["role"].as_str() {
            Some("user") => match row["id"].as_i64().and_then(|id| photos.remove(&id)) {
                Some(images) => msgs.push(Msg::UserImages { text: content, images }),
                None => msgs.push(Msg::User(content)),
            },
            Some("assistant") => msgs.push(Msg::Assistant { text: content, calls: vec![] }),
            _ => {}
        }
    }
    if log_question {
        msgs.push(Msg::User(question.to_string()));
        match session { Some(id) => st.db.session_log(id, "user", question).await.ok(), None => st.db.log_chat("user", question).await.ok() };
    }

    let defs = tools();
    for step in 0..MAX_STEPS {
        progress(if step == 0 { "Thinking…" } else { "Writing the answer…" });
        let reply = llm.complete(&system, &msgs, &defs).await?;
        if reply.calls.is_empty() {
            match session { Some(id) => st.db.session_log(id, "assistant", &reply.text).await.ok(), None => st.db.log_chat("assistant", &reply.text).await.ok() };
            return Ok(reply.text);
        }
        msgs.push(Msg::Assistant { text: reply.text.clone(), calls: reply.calls.clone() });
        for c in reply.calls {
            progress(&step_label(&c.name));
            let out = match run_tool_pub(st, &c.name, &c.args, true).await {
                Ok(v) => v.to_string(),
                Err(e) => json!({"error": format!("{e:#}")}).to_string(),
            };
            msgs.push(Msg::ToolResult { id: c.id, content: out });
        }
    }
    bail!("coach exceeded {MAX_STEPS} tool steps")
}

/// Day-indexed series for a daily metric (for trend/prediction).
pub fn series(rows: &[Value], metric: &str) -> Vec<(f64, f64)> {
    let Some(first) = rows.first().and_then(|r| r["date"].as_str()).and_then(parse_date) else {
        return vec![];
    };
    rows.iter()
        .filter_map(|r| {
            let d = parse_date(r["date"].as_str()?)?;
            Some(((d - first).num_days() as f64, r[metric].as_f64()?))
        })
        .collect()
}
fn parse_date(s: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

pub async fn run_tool_pub(st: &std::sync::Arc<AppState>, name: &str, a: &Value, internal: bool) -> Result<Value> {
    if name == "run_script" {
        return run_script(st.clone(), a["code"].as_str().unwrap_or(""), internal).await;
    }
    run_tool(st, name, a).await
}

/// Code Mode. The script runs in a Rhai sandbox (no I/O, no clock, op/time/size limits) and can only call
/// tools that this caller may call anyway (an outside client gets the read tools and recommend_change).
pub async fn run_script(st: std::sync::Arc<AppState>, code: &str, internal: bool) -> Result<Value> {
    if code.len() > 4000 { bail!("script too long (max 4000 characters)"); }
    let code = code.to_string();
    let handle = tokio::runtime::Handle::current();
    let allowed: Vec<String> = mcp_tool_list(internal).iter().filter_map(|t| t["name"].as_str().map(String::from)).filter(|n| n != "run_script").collect();
    let out = tokio::task::spawn_blocking(move || -> Result<Value> {
        let mut e = rhai::Engine::new_raw();
        { use rhai::packages::Package; e.register_global_module(rhai::packages::StandardPackage::new().as_shared_module()); }
        e.set_max_operations(300_000);
        e.set_max_call_levels(24);
        e.set_max_expr_depths(48, 24);
        e.set_max_string_size(20_000);
        e.set_max_array_size(5_000);
        e.set_max_map_size(2_000);
        let t0 = std::time::Instant::now();
        e.on_progress(move |_| if t0.elapsed() > std::time::Duration::from_secs(5) { Some("time limit".into()) } else { None });
        let calls = std::cell::Cell::new(0u32);
        let calls = std::rc::Rc::new(calls);
        e.register_fn("tool", move |name: &str, args: rhai::Map| -> Result<rhai::Dynamic, Box<rhai::EvalAltResult>> {
            calls.set(calls.get() + 1);
            if calls.get() > 30 { return Err("too many tool calls (max 30)".into()); }
            if !allowed.iter().any(|a| a == name) { return Err(format!("tool '{name}' is not available here").into()); }
            let args: Value = rhai::serde::from_dynamic(&rhai::Dynamic::from(args)).map_err(|e| e.to_string())?;
            let v = handle.block_on(run_tool(&st, name, &args)).map_err(|e| format!("{e:#}"))?;
            rhai::serde::to_dynamic(v).map_err(|e| e.to_string().into())
        });
        let res: rhai::Dynamic = e.eval(&code).map_err(|e| anyhow::anyhow!("script error: {e}"))?;
        let v: Value = rhai::serde::from_dynamic(&res).map_err(|e| anyhow::anyhow!("result not serialisable: {e}"))?;
        Ok(v)
    }).await??;
    let s = out.to_string();
    if s.len() > 20_000 { bail!("result too large ({} bytes); aggregate inside the script", s.len()); }
    Ok(out)
}

async fn run_tool(st: &AppState, name: &str, a: &Value) -> Result<Value> {
    Ok(match name {
        "get_daily_metrics" => Value::Array(st.db.recent_daily(a["days"].as_i64().unwrap_or(14).clamp(1, 180)).await?),
        "get_running_summary" => {
            let days = a["days"].as_i64().unwrap_or(30).clamp(7, 180);
            let today = chrono::Local::now().date_naive();
            let since = (today - chrono::Duration::days(days.max(84) * 2)).to_string();
            crate::running::summary_json(&st.db.runs_since(&since).await?, days, today)
        }
        "get_run_detail" => {
            let id = a["garmin_id"].as_i64().unwrap_or(0);
            match st.db.run_by_id(id).await? {
                Some(run) => {
                    let splits = st.db.splits(id).await?;
                    json!({"run": run, "laps": splits, "intervals": crate::running::intervals(&splits)})
                }
                None => json!({"error": "no such activity"}),
            }
        }
        "get_activities" => Value::Array(st.db.recent_activities(a["limit"].as_i64().unwrap_or(10).clamp(1, 100)).await?),
        "get_readiness" => match crate::readiness::compute(&st.db.recent_daily(15).await?) {
            Some(r) => serde_json::to_value(r)?,
            None => json!({"error": "not enough data"}),
        },
        "get_goals" => Value::Array(st.db.goals().await?),
        "predict_metric" => {
            let rows = st.db.recent_daily(60).await?;
            let metric = a["metric"].as_str().unwrap_or("resting_hr");
            let s = series(&rows, metric);
            match predict::project(&s, a["target"].as_f64().unwrap_or(0.0), a["deadline_in_days"].as_f64()) {
                Some(p) => serde_json::to_value(p)?,
                None => json!({"error": "not enough data points (need >= 3)"}),
            }
        }
        "get_events" => {
            let mut ev = st.db.events(true).await?;
            for e in ev.iter_mut() {
                let id = e["id"].as_i64().unwrap_or(0);
                e["pain_free_streak"] = json!(st.db.pain_free_streak(id).await?);
            }
            Value::Array(ev)
        }
        "log_event" => {
            let today = chrono::Local::now().date_naive().to_string();
            let start = a["start_date"].as_str().filter(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()).unwrap_or(&today).to_string();
            let id = st.db.event_add(
                a["kind"].as_str().unwrap_or("other"), a["title"].as_str().unwrap_or("Event"), a["body_part"].as_str().unwrap_or(""),
                a["severity"].as_i64().unwrap_or(0), &start, "",
                (a["impact_sleep"].as_i64().unwrap_or(0), a["impact_energy"].as_i64().unwrap_or(0), a["impact_time"].as_i64().unwrap_or(0)), "model").await?;
            json!({"saved": true, "id": id})
        }
        "get_aims" => {
            let mut out = vec![];
            for g in st.db.aims().await? { out.push(crate::insights::aim_view(st, &g).await); }
            Value::Array(out)
        }
        "get_schedule" => Value::Array(st.db.week_slots().await?),
        "get_sleep_feel" => {
            let days = a["days"].as_i64().unwrap_or(90).clamp(7, 180);
            let daily = st.db.recent_daily(days).await?;
            let cis = st.db.checkins(days).await?;
            let details = st.db.sleep_details(days).await?;
            let ps = crate::feel::pairs_with(&daily, &cis, &details);
            json!({"pairs": ps, "read": crate::feel::read(&ps)})
        }
        "get_gear" => Value::Array(st.db.gear().await?),
        "recommend_change" => {
            let reasons: Vec<String> = a["reasons"].as_array().map(|r| r.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            let today = chrono::Local::now().date_naive().to_string();
            let id = st.db.rec_add(&today, a["title"].as_str().unwrap_or("Change today's workout"), "", a["from_workout"].as_str().unwrap_or(""), a["to_workout"].as_str().unwrap_or(""), &reasons, "ai").await?;
            st.notify("recommendation", "Recommendation", a["title"].as_str().unwrap_or(""), &format!("/recommendation/{id}")).await?;
            json!({"proposed": true, "id": id, "note": "waiting for the user's approval; nothing was changed"})
        }
        "remember" => {
            st.db.remember(a["kind"].as_str().unwrap_or("insight"), a["content"].as_str().unwrap_or("")).await?;
            json!({"remembered": true})
        }
        "recall" => Value::Array(st.db.recall(a["query"].as_str().unwrap_or(""), 10).await?),
        "add_goal" => edit::add_goal(st, a).await?,
        "finish_goal" => edit::finish_goal(st, a).await?,
        "add_to_schedule" => edit::add_to_schedule(st, a).await?,
        "remove_from_schedule" => edit::remove_from_schedule(st, a).await?,
        "create_training_plan" => trainplan::create(st, a).await?,
        "get_training_plan" => trainplan::get(st, a).await?,
        "activate_training_plan" => trainplan::activate(st, a).await?,
        "adjust_training_plan" => trainplan::adjust(st, a).await?,
        "recommend_replan" => trainplan::recommend_replan(st, a).await?,
        "cancel_training_plan" => trainplan::cancel(st, a).await?,
        other => bail!("unknown tool {other}"),
    })
}

/// Tools an OUTSIDE client may call over MCP: read data and recommend. Nothing that writes (except a pending recommendation).
pub const OUTSIDE_TOOLS: [&str; 13] = [
    "run_script", "get_daily_metrics", "get_activities", "get_running_summary", "get_run_detail", "get_readiness", "get_goals",
    "get_events", "get_aims", "get_schedule", "get_gear", "get_sleep_feel", "recommend_change",
];
pub fn mcp_tool_list(internal: bool) -> Vec<Value> {
    tools().into_iter().filter(|t| internal || OUTSIDE_TOOLS.contains(&t.name))
        .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.schema})).collect()
}

#[cfg(test)]
mod chat_context_tests {
    use super::context_text;
    use serde_json::json;
    #[test]
    fn several_tags_are_combined_and_capped() {
        assert_eq!(context_text(&[]), "");
        let t = vec![
            json!({"name": "Marathon", "context": "Goal: sub 3:30 in April."}),
            json!({"name": "Left calf", "context": "x".repeat(5000)}),
            json!({"name": "Empty", "context": "  "}),
        ];
        let c = context_text(&t);
        assert!(c.contains("tagged Marathon, Left calf, Empty"));
        assert!(c.contains("[Marathon] Goal: sub 3:30 in April."));
        assert!(c.contains("[Left calf] xxx"));
        assert!(!c.contains("[Empty]"), "a tag without context adds no note");
        assert!(c.matches('x').count() <= 1500, "one note is capped at 1500 characters");
        assert!(c.chars().count() < 4600);
    }
}

#[cfg(test)]
mod plan_tool_tests {
    use super::*;
    #[test]
    fn outside_clients_cannot_touch_plans() {
        let names = ["create_training_plan", "activate_training_plan", "adjust_training_plan", "recommend_replan", "cancel_training_plan"];
        let out: Vec<String> = mcp_tool_list(false).iter().map(|t| t["name"].as_str().unwrap_or("").to_string()).collect();
        for n in names {
            assert!(!out.contains(&n.to_string()), "{n} must not be reachable by outside MCP clients");
            assert!(mcp_tool_list(true).iter().any(|t| t["name"] == n), "{n} must exist for the app's own coach");
        }
    }
}
