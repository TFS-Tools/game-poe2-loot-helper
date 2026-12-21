//! The calculation engine (Path of Building in LuaJIT, on its own thread) and the saved state.
mod files;
pub mod pobfile;
pub mod store;

use base::types::{Comparison, EffectsPart, EquipRecord, FilledSlots, Overview, SkillChange};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::{
    sync::{mpsc, Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Starting,
    Ready,
    Failed(String),
}

struct Job {
    request: String,
    reply: mpsc::Sender<(Result<String, String>, u64)>,
}

/// Requests are calculated one after the other, in the order they arrive.
#[derive(Clone)]
pub struct Engine {
    jobs: mpsc::Sender<Job>,
    state: Arc<(Mutex<State>, Condvar)>,
    log: Log,
}

/// Longest time for one answer.
const TIMEOUT: Duration = Duration::from_secs(120);
/// PoB's calculation is deeply nested.
const STACK: usize = 16 << 20;

impl Engine {
    /// Returns at once; PoB loads in the background.
    pub fn start(log: Log) -> Self {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let state = Arc::new((Mutex::new(State::Starting), Condvar::new()));
        let engine = Engine { jobs, state: state.clone(), log: log.clone() };
        let set = move |s: State| {
            *state.0.lock().unwrap() = s;
            state.1.notify_all();
        };
        let failed = set.clone();
        let spawned = thread::Builder::new().name("engine".into()).stack_size(STACK).spawn(move || {
            let started = Instant::now();
            let pob = match Pob::load() {
                Ok(p) => p,
                Err(e) => {
                    log(&format!("engine failed: {e}"));
                    return set(State::Failed(e));
                }
            };
            log(&format!("engine ready in {} ms", started.elapsed().as_millis()));
            set(State::Ready);
            let mut kept = 0;
            for job in inbox {
                let t = Instant::now();
                let res = pob.call(&job.request);
                let _ = job.reply.send((res, t.elapsed().as_millis() as u64));
                // Lua cleans up late: do it now, while the user looks at the answer.
                if pob.lua.used_memory() > kept + (100 << 20) {
                    let (t, before) = (Instant::now(), pob.lua.used_memory());
                    let _ = pob.lua.gc_collect();
                    kept = pob.lua.used_memory();
                    log(&format!("memory: {} MB of {} MB kept, {} ms", kept >> 20, before >> 20, t.elapsed().as_millis()));
                }
            }
        });
        if let Err(e) = spawned {
            failed(State::Failed(e.to_string()));
        }
        engine
    }

    pub fn state(&self) -> State {
        self.state.0.lock().unwrap().clone()
    }

    /// Waits until PoB is loaded.
    pub fn wait(&self) -> Result<(), String> {
        let mut s = self.state.0.lock().unwrap();
        while *s == State::Starting {
            s = self.state.1.wait(s).unwrap();
        }
        match &*s {
            State::Failed(e) => Err(e.clone()),
            _ => Ok(()),
        }
    }

    /// One command of bridge.lua: its answer and the time it took in ms. Blocks – never call it from the window's thread.
    pub fn request<T: DeserializeOwned>(&self, cmd: &str, mut args: Value) -> Result<(T, u64), String> {
        self.wait()?;
        args["cmd"] = cmd.into();
        let (reply, answer) = mpsc::channel();
        self.jobs.send(Job { request: args.to_string(), reply }).map_err(|_| "The calculation engine is not running.")?;
        let (res, ms) = answer.recv_timeout(TIMEOUT).map_err(|_| format!("The calculation engine did not answer \"{cmd}\" in time."))?;
        let text = res?;
        #[derive(serde::Deserialize)]
        struct Failure {
            error: String,
        }
        // Only a failed command has "error" at the top.
        if text.len() < 4000 {
            if let Ok(f) = serde_json::from_str::<Failure>(&text) {
                return Err(f.error);
            }
        }
        serde_json::from_str(&text).map(|v| (v, ms)).map_err(|e| format!("The calculation engine gave an unreadable answer to \"{cmd}\": {e}"))
    }

    /// Calculates a build, with the locally equipped items on top.
    pub fn load(&self, xml: &str, equips: &[EquipRecord]) -> Result<(Overview, u64), String> {
        let list: Vec<Value> = equips.iter().map(|e| json!({"slot": e.slot, "itemText": e.item_text})).collect();
        let (mut res, ms) = self.request::<Value>("load", json!({"xml": xml, "equips": list}))?;
        if let Value::Array(results) = res["equips"].take() {
            for (r, e) in results.iter().zip(equips) {
                if let Some(err) = r["error"].as_str() {
                    (self.log)(&format!("saved item \"{}\" could not be equipped: {err}", e.name));
                }
            }
        }
        let ov = serde_json::from_value(res).map_err(|e| format!("The build could not be read: {e}"))?;
        (self.log)(&format!("build loaded in {ms} ms ({} local items)", equips.len()));
        Ok((ov, ms))
    }

    pub fn compare(&self, item_text: &str) -> Result<(Comparison, u64), String> {
        self.request("compare", json!({"itemText": item_text}))
    }

    /// Only in this slot, also in one of the weapon set that is not active.
    pub fn compare_in(&self, item_text: &str, slot: &str) -> Result<(Comparison, u64), String> {
        self.request("compare", json!({"itemText": item_text, "slot": slot}))
    }

    pub fn filled_slots(&self, item_text: &str) -> Result<FilledSlots, String> {
        Ok(self.request("slots", json!({"itemText": item_text}))?.0)
    }

    pub fn equip(&self, slot: &str, item_text: &str) -> Result<Overview, String> {
        Ok(self.request("equip", json!({"slot": slot, "itemText": item_text}))?.0)
    }

    /// side: "gained" for the item, "lost" for the worn one.
    pub fn effects(&self, slot: &str, side: &str, item_text: &str) -> Result<EffectsPart, String> {
        Ok(self.request("effects", json!({"slot": slot, "side": side, "itemText": item_text}))?.0)
    }

    pub fn skill_effects(&self, slot: &str, item_text: &str) -> Result<Vec<SkillChange>, String> {
        #[derive(serde::Deserialize)]
        struct Answer {
            skills: Vec<SkillChange>,
        }
        Ok(self.request::<Answer>("skillEffects", json!({"slot": slot, "itemText": item_text}))?.0.skills)
    }
}

/// Path of Building in its own Lua state.
struct Pob {
    bridge: mlua::Function,
    /// Keeps the Lua state alive.
    lua: mlua::Lua,
    files: std::rc::Rc<files::Files>,
}

impl Pob {
    fn load() -> Result<Self, String> {
        let files = std::rc::Rc::new(files::Files::open()?);
        // PoB needs LuaJIT's full library (bit operations, FFI).
        let lua = unsafe { mlua::Lua::unsafe_new() };
        let start = || -> mlua::Result<mlua::Function> {
            let source = files.clone();
            let get = lua.create_function(move |lua, name: String| source.with(&name, |data| data.map(|d| lua.create_string(d)).transpose()))?;
            lua.load(include_str!("vfs.lua")).set_name("@vfs.lua").call::<()>(get)?;
            lua.load(include_str!("bridge.lua")).set_name("@bridge.lua").exec()?;
            lua.globals().get("__bridge")
        };
        let bridge = start().map_err(|e| e.to_string())?;
        files.release();
        Ok(Pob { bridge, lua, files })
    }

    fn call(&self, request: &str) -> Result<String, String> {
        let res = self.bridge.call::<mlua::LuaString>(request).map(|s| s.to_string_lossy()).map_err(|e| e.to_string());
        self.files.release();
        res
    }
}
