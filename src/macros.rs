//! macros. a macro is a list of steps (switch to a hotbar slot, attack, use, press a key, wait).
//! presets ship with the app as examples: every part of one can be changed, and Reset puts the
//! shipped one back. one nobody touched follows the shipped preset, so its wording can improve in
//! an update. custom macros are the user's own. both are built step by step or written as a
//! script, and both views edit the same steps.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Group {
    Combat,
    Movement,
    Custom,
}

/// a hotbar slot a macro needs, e.g. "Axe" in slot 2
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Role {
    pub name: String,
    pub slot: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Step {
    /// press the hotbar key of `role`. only configs from before presets could be edited hold it;
    /// loading turns it into `Hotbar`
    Slot { role: usize, label: String },
    Attack { label: String },
    Use { label: String },
    /// wait somewhere between min and max ms, counted from the previous press
    Wait {
        label: String,
        #[serde(alias = "ms")]
        min: f32,
        #[serde(default)]
        max: f32,
    },
    /// a run of attacks: `count` presses, each min..max ms after the one before
    Spam { label: String, count: u32, min: f32, max: f32 },
    /// press the hotbar key of slot 1-9. `back` only changes the wording: "Back to weapon" for the
    /// switch that returns to where the macro started
    Hotbar {
        slot: u8,
        #[serde(default)]
        back: bool,
    },
    /// press any key or mouse button by name
    Key { key: String },
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub group: Group,
    pub enabled: bool,
    pub key: String,
    pub only_ingame: bool,
    /// presets: the slots the macro needs, by role. custom macros: names the user gave slots
    pub roles: Vec<Role>,
    pub steps: Vec<Step>,
    /// the script as the user wrote it, comments and all. visual edits rewrite it from the steps;
    /// a script edit that parses replaces the steps.
    #[serde(default)]
    pub script: String,
    /// presets only: changed from the shipped one, so it keeps its own steps from then on
    #[serde(default)]
    pub edited: bool,
}

/// the longest wait a step may hold, in ms
pub const MAX_WAIT: f32 = 2000.0;
/// the most presses one spam step fires
pub const MAX_SPAM: u32 = 100;
/// the longest gap between two spam presses, in ms
pub const MAX_SPAM_GAP: f32 = 500.0;
/// the longest a slot name can be
pub const MAX_SLOT_NAME: usize = 24;
/// the longest note a step can carry
pub const MAX_NOTE: usize = 40;

impl Step {
    pub fn attack() -> Self {
        Step::Attack { label: "Attack".into() }
    }
    pub fn use_item() -> Self {
        Step::Use { label: "Use".into() }
    }
    pub fn wait_range(min: f32, max: f32) -> Self {
        Step::Wait { label: "Wait".into(), min, max }
    }
    pub fn spam(count: u32, min: f32, max: f32) -> Self {
        Step::Spam { label: "Spam".into(), count, min, max }
    }

    /// what the step says about itself beyond its kind, like "Before the mace". a script carries
    /// it as the comment on the step's line.
    pub fn note(&self) -> Option<&str> {
        let (label, plain) = match self {
            Step::Attack { label } => (label, "Attack"),
            Step::Use { label } => (label, "Use"),
            Step::Wait { label, .. } => (label, "Wait"),
            Step::Spam { label, .. } => (label, "Spam"),
            _ => return None,
        };
        (!label.trim().is_empty() && label != plain).then_some(label.as_str())
    }

    /// give the step a note; steps that can't carry one ignore it
    fn set_note(&mut self, note: &str) {
        let note: String = note.trim().chars().take(MAX_NOTE).collect();
        if note.is_empty() {
            return;
        }
        if let Step::Attack { label } | Step::Use { label } | Step::Wait { label, .. } | Step::Spam { label, .. } = self {
            *label = note;
        }
    }
}

/// a script line cut into its code and the comment after it
fn split_comment(raw: &str) -> (&str, &str) {
    match [raw.find('#'), raw.find("//")].into_iter().flatten().min() {
        Some(i) => (&raw[..i], raw[i..].trim_start_matches(['#', '/']).trim()),
        None => (raw, ""),
    }
}

/// "50" or "50-80" (optionally with "ms"), as a sorted pair inside `top`
fn parse_ms(arg: &str, top: f32) -> Option<(f32, f32)> {
    let num = arg.trim().trim_end_matches("ms").trim();
    let (a, b) = match num.split_once('-') {
        Some((a, b)) => (a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?),
        None => {
            let v = num.parse::<f32>().ok()?;
            (v, v)
        }
    };
    if !a.is_finite() || !b.is_finite() || !(0.0..=top).contains(&a) || !(0.0..=top).contains(&b) {
        return None;
    }
    Some((a.min(b), a.max(b)))
}

/// "50" or "50-80" for a script line
fn fmt_ms(min: f32, max: f32) -> String {
    if (min - max).abs() < 0.5 {
        format!("{}", min.round() as i64)
    } else {
        format!("{}-{}", min.round() as i64, max.round() as i64)
    }
}

/// a new, empty custom macro with an id no other macro has
pub fn new_custom(existing: &[Macro]) -> Macro {
    let n = (1..).find(|n| !existing.iter().any(|m| m.id == format!("custom-{n}"))).unwrap_or(1);
    let steps = vec![to(2), Step::attack(), Step::wait_range(60.0, 70.0), back(1)];
    Macro {
        id: format!("custom-{n}"),
        name: format!("Macro {n}"),
        desc: String::new(),
        group: Group::Custom,
        enabled: false,
        key: "None".into(),
        only_ingame: true,
        roles: Vec::new(),
        script: to_script(&steps),
        steps,
        edited: false,
    }
}

/// a custom macro that starts as a copy of a preset, slot names and all
pub fn copy_of(preset: &Macro, existing: &[Macro]) -> Macro {
    let mut m = new_custom(existing);
    m.name = format!("{} copy", preset.name);
    m.steps = preset.steps.clone();
    m.roles = preset.roles.clone();
    m.script = to_script(&m.steps);
    m
}

/// a slot's name as it reads mid-sentence, "Switch to wind charge": a capitalised word goes lower
/// case, anything else (TNT, OP sword) stays as typed
pub fn item_name(name: &str) -> String {
    name.split(' ')
        .map(|w| {
            let mut rest = w.chars();
            match rest.next() {
                Some(first) if first.is_uppercase() && !rest.clone().any(char::is_uppercase) => {
                    first.to_lowercase().chain(rest).collect()
                }
                _ => w.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// the name a custom macro gave a slot, if any
pub fn slot_name(m: &Macro, slot: u8) -> Option<&str> {
    m.roles.iter().find(|r| r.slot == slot).map(|r| r.name.as_str())
}

/// name a slot in a custom macro; an empty name forgets it
pub fn set_slot_name(m: &mut Macro, slot: u8, name: &str) {
    let name: String = name.trim().chars().take(MAX_SLOT_NAME).collect();
    m.roles.retain(|r| r.slot != slot);
    if !name.is_empty() {
        m.roles.push(Role { name, slot });
    }
}

/// the script form of a list of steps, one per line
pub fn to_script(steps: &[Step]) -> String {
    let mut out = String::new();
    for s in steps {
        let mut line = match s {
            Step::Slot { .. } => continue, // old configs only, gone once loaded
            Step::Hotbar { slot, back: false } => format!("slot {slot}"),
            Step::Hotbar { slot, back: true } => format!("back {slot}"),
            Step::Attack { .. } => "attack".into(),
            Step::Use { .. } => "use".into(),
            Step::Wait { min, max, .. } => format!("wait {}", fmt_ms(*min, *max)),
            Step::Spam { count, min, max, .. } => format!("spam {count} {}", fmt_ms(*min, *max)),
            Step::Key { key } => format!("key {key}"),
        };
        if let Some(note) = s.note() {
            line = format!("{line}  # {note}");
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// read a script into steps. one step per line; `#` or `//` starts a comment, and a comment after
/// an attack, use, wait or spam becomes that step's note. the first bad line is reported with its
/// number.
///
/// ```text
/// slot 2       switch to hotbar slot 2
/// back 1       the same for slot 1, worded as going back to it
/// attack       left click
/// use          right click
/// wait 50      wait 50 ms, counted from the previous press
/// wait 50-80   wait somewhere between 50 and 80 ms
/// spam 20 40   20 attacks, 40 ms apart (or 40-60 for a random gap)
/// key F        press any key: F, Space, Shift, Mouse 4, ...
/// ```
///
/// steps with no wait between them go out together, in the same game tick, so `slot 2` followed by
/// `attack` hits with slot 2's item the way a quick hand does.
pub fn parse_script(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let (line, note) = split_comment(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (cmd, arg) = match line.split_once(char::is_whitespace) {
            Some((c, a)) => (c.to_ascii_lowercase(), a.trim()),
            None => (line.to_ascii_lowercase(), ""),
        };
        let no_arg = |s: Step| if arg.is_empty() { Ok(s) } else { Err(format!("Line {n}: {cmd} takes nothing after it")) };
        let mut step = match cmd.as_str() {
            "slot" | "hotbar" | "back" => match arg.parse::<u8>() {
                Ok(s) if (1..=9).contains(&s) => Step::Hotbar { slot: s, back: cmd == "back" },
                _ => return Err(format!("Line {n}: {cmd} needs a number from 1 to 9")),
            },
            "attack" | "hit" | "click" => no_arg(Step::attack())?,
            "use" | "rightclick" => no_arg(Step::use_item())?,
            "wait" | "delay" | "sleep" => match parse_ms(arg, MAX_WAIT) {
                Some((min, max)) => Step::wait_range(min, max),
                None => {
                    return Err(format!(
                        "Line {n}: wait needs a time from 0 to {} ms, like wait 50 or wait 50-80",
                        MAX_WAIT as i32
                    ));
                }
            },
            "spam" | "burst" => {
                let (count, gap) = arg.split_once(char::is_whitespace).unwrap_or((arg, ""));
                let count = match count.trim().parse::<u32>() {
                    Ok(c) if (1..=MAX_SPAM).contains(&c) => c,
                    _ => return Err(format!("Line {n}: spam needs a count from 1 to {MAX_SPAM}, like spam 20 40")),
                };
                match parse_ms(gap, MAX_SPAM_GAP) {
                    Some((min, max)) => Step::spam(count, min, max),
                    None => {
                        return Err(format!(
                            "Line {n}: spam needs a gap from 0 to {} ms after the count, like spam 20 40 or spam 20 40-60",
                            MAX_SPAM_GAP as i32
                        ));
                    }
                }
            }
            "key" | "press" => {
                if arg.is_empty() {
                    return Err(format!("Line {n}: key needs a key name, like key F"));
                }
                let name = canonical_key(arg).ok_or_else(|| format!("Line {n}: unknown key \"{arg}\""))?;
                Step::Key { key: name }
            }
            _ => return Err(format!("Line {n}: unknown step \"{cmd}\". Use slot, back, attack, use, wait, spam or key")),
        };
        step.set_note(note);
        steps.push(step);
    }
    Ok(steps)
}

/// the app's spelling of a key name typed in any case ("space" -> "Space"), or None if unknown
pub fn canonical_key(k: &str) -> Option<String> {
    let k = k.trim();
    let named = [
        "Space", "Tab", "Insert", "Shift", "Ctrl", "Alt", "Caps Lock", "Left Click", "Right Click",
        "Middle Click", "Mouse 4", "Mouse 5",
    ];
    if let Some(n) = named.iter().find(|n| n.eq_ignore_ascii_case(k)) {
        return Some((*n).to_string());
    }
    if k.chars().count() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(k.to_ascii_uppercase());
    }
    let upper = k.to_ascii_uppercase();
    if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(upper);
    }
    None
}

pub fn default_hotbar() -> [String; 9] {
    std::array::from_fn(|i| (i + 1).to_string())
}

fn to(slot: u8) -> Step {
    Step::Hotbar { slot, back: false }
}
fn back(slot: u8) -> Step {
    Step::Hotbar { slot, back: true }
}
fn attack(label: &str) -> Step {
    Step::Attack { label: label.into() }
}
fn use_(label: &str) -> Step {
    Step::Use { label: label.into() }
}
fn wait(label: &str, ms: f32) -> Step {
    Step::Wait { label: label.into(), min: ms, max: ms }
}
fn wait_range(label: &str, min: f32, max: f32) -> Step {
    Step::Wait { label: label.into(), min, max }
}
fn spam(label: &str, count: u32, min: f32, max: f32) -> Step {
    Step::Spam { label: label.into(), count, min, max }
}

/// a preset. `roles` names the slots it uses; no two share a slot.
fn mk(id: &str, name: &str, group: Group, desc: &str, roles: &[(&str, u8)], steps: Vec<Step>) -> Macro {
    Macro {
        id: id.into(),
        name: name.into(),
        desc: desc.into(),
        group,
        enabled: false,
        key: "None".into(),
        only_ingame: true,
        roles: roles.iter().map(|(n, s)| Role { name: (*n).into(), slot: *s }).collect(),
        script: to_script(&steps),
        steps,
        edited: false,
    }
}

/// the swap-and-come-back shape most presets share: switch, act, wait, return to the weapon
fn swap(id: &str, name: &str, group: Group, desc: &str, item: &str, item_slot: u8, act: Step, back_ms: f32) -> Macro {
    mk(
        id,
        name,
        group,
        desc,
        &[(item, item_slot), ("Weapon", 1)],
        vec![to(item_slot), act, wait("Before switching back", back_ms), back(1)],
    )
}

pub fn presets() -> Vec<Macro> {
    use Group::*;
    vec![
        // the axe and its click go out together so the hit is the axe's, then the mace a game tick
        // later: a blocked hit leaves the target on a zero-damage cooldown, so the mace lands in
        // full. 50 ms is one tick; a little over it so the two never share one.
        mk(
            "stun",
            "Stun Slam",
            Combat,
            "The axe knocks the shield down, then the mace lands on the open guard. Trigger it while you fall.",
            &[("Axe", 2), ("Mace", 3), ("Weapon", 1)],
            vec![
                to(2),
                attack("Attack"),
                wait_range("Before the mace", 60.0, 70.0),
                to(3),
                attack("Attack"),
                wait("Before switching back", 100.0),
                back(1),
            ],
        ),
        mk(
            "breaker",
            "Shield Breaker",
            Combat,
            "The axe knocks the shield down, then your weapon hits before they can raise it again.",
            &[("Axe", 2), ("Weapon", 1)],
            vec![to(2), attack("Attack"), wait_range("Before the hit", 60.0, 70.0), back(1), attack("Attack")],
        ),
        // every blocked hit costs the shield 1 + the blocked damage in durability, even while the
        // target is immune, and a blocked hit doesn't end the fall. hits spread over a dive wear it
        // down, each harder than the last, until it breaks and the next one is a real smash.
        mk(
            "drain",
            "Shield Drain",
            Combat,
            "Rains mace hits on a raised shield while you fall. Each blocked hit wears it down until it breaks.",
            &[("Mace", 3), ("Weapon", 1)],
            vec![to(3), spam("Hits on the shield", 20, 40.0, 50.0), wait("Before switching back", 60.0), back(1)],
        ),
        swap(
            "breach",
            "Breach Swap",
            Combat,
            "Lands the hit with your Breach mace to cut through armour, then puts your weapon back.",
            "Mace",
            3,
            attack("Attack"),
            50.0,
        ),
        swap(
            "spear",
            "Spear Lunge",
            Combat,
            "Jabs with your Lunge spear to close the gap, then switches back.",
            "Spear",
            4,
            attack("Jab"),
            100.0,
        ),
        swap(
            "elytra",
            "Elytra Swap",
            Movement,
            "Equips the elytra from your hotbar in place of your chestplate, or back again.",
            "Elytra",
            8,
            use_("Equip"),
            50.0,
        ),
        swap(
            "rocket",
            "Rocket Boost",
            Movement,
            "Fires a rocket while you glide and returns to your weapon.",
            "Rocket",
            7,
            use_("Fire"),
            50.0,
        ),
        swap(
            "pearl",
            "Pearl",
            Movement,
            "Throws an ender pearl where you're looking and returns to your weapon.",
            "Pearl",
            5,
            use_("Throw"),
            50.0,
        ),
        swap(
            "wind",
            "Wind Charge",
            Movement,
            "Throws a wind charge where you're looking, for a quick launch.",
            "Wind charge",
            6,
            use_("Throw"),
            50.0,
        ),
    ]
}

/// the shipped preset with this id
pub fn preset(id: &str) -> Option<Macro> {
    presets().into_iter().find(|p| p.id == id)
}

/// the same macro, leaving out how it's triggered (key, on, only in minecraft) and the script's
/// spelling
fn same_content(a: &Macro, b: &Macro) -> bool {
    let slots = |m: &Macro| {
        let mut r = m.roles.clone();
        r.sort_by_key(|r| r.slot);
        r
    };
    a.name == b.name && a.steps == b.steps && slots(a) == slots(b)
}

/// a preset still the way it shipped
pub fn is_shipped(m: &Macro) -> bool {
    preset(&m.id).is_some_and(|p| same_content(m, &p))
}

/// put a preset back the way it shipped. the key, the switch and "only in minecraft" stay: they
/// say how it's used, not what it does.
pub fn reset(m: &mut Macro) {
    if let Some(p) = preset(&m.id) {
        let (enabled, key, only_ingame) = (m.enabled, std::mem::take(&mut m.key), m.only_ingame);
        *m = p;
        (m.enabled, m.key, m.only_ingame) = (enabled, key, only_ingame);
    }
}

/// the macros list from a saved config: every preset, as saved if it was edited and as shipped if
/// not, then the user's own
pub fn merge(saved: &[Macro]) -> Vec<Macro> {
    presets()
        .into_iter()
        .map(|p| {
            let Some(s) = saved.iter().find(|s| s.id == p.id) else { return p };
            let mut m = if s.steps.iter().any(|st| matches!(st, Step::Slot { .. })) {
                from_old_preset(&p, s)
            } else if s.edited {
                sanitize(s, &p.name)
            } else {
                p.clone()
            };
            if same_content(&m, &p) {
                m = p.clone();
            } else {
                // what it says about itself and where it's listed stay the shipped preset's
                m.edited = true;
                (m.id, m.group, m.desc) = (p.id.clone(), p.group, p.desc.clone());
            }
            (m.enabled, m.key, m.only_ingame) = (s.enabled, s.key.clone(), s.only_ingame);
            m
        })
        .chain(saved.iter().filter(|m| m.group == Group::Custom).map(|m| sanitize(m, "Macro")))
        .collect()
}

/// a preset saved before presets could be edited. it named its slots by role, and only the slot
/// numbers and the times were the user's, so those go onto today's preset where the shapes line up.
fn from_old_preset(p: &Macro, s: &Macro) -> Macro {
    let mut m = p.clone();
    if s.roles.len() == p.roles.len() {
        // the shipped slots of a preset never repeat, so each one stands for one role
        let moved: Vec<(u8, u8)> = p.roles.iter().zip(&s.roles).map(|(a, b)| (a.slot, b.slot.clamp(1, 9))).collect();
        let to = |from: u8| moved.iter().find(|(f, _)| *f == from).map_or(from, |(_, t)| *t);
        for st in &mut m.steps {
            if let Step::Hotbar { slot, .. } = st {
                *slot = to(*slot);
            }
        }
        for r in &mut m.roles {
            r.slot = to(r.slot);
        }
    }
    if s.steps.len() == m.steps.len() {
        for (st, ss) in m.steps.iter_mut().zip(&s.steps) {
            match (st, ss) {
                (Step::Wait { min, max, .. }, Step::Wait { min: a, max: b, .. }) => {
                    (*min, *max) = ms_pair(*a, *b, MAX_WAIT);
                }
                (Step::Spam { count, min, max, .. }, Step::Spam { count: c, min: a, max: b, .. }) => {
                    *count = (*c).clamp(1, MAX_SPAM);
                    (*min, *max) = ms_pair(*a, *b, MAX_SPAM_GAP);
                }
                _ => {}
            }
        }
    }
    sanitize(&m, &p.name)
}

/// a saved ms pair put back in range and in order. a config from before waits had a range has no
/// max, which lands as 0: that means the same as min.
fn ms_pair(a: f32, b: f32, top: f32) -> (f32, f32) {
    let fix = |v: f32| if v.is_finite() { v.clamp(0.0, top) } else { 0.0 };
    let (a, b) = (fix(a), fix(b));
    if b < a { (a, a) } else { (a, b) }
}

/// a saved macro, with anything a hand-edited config could break put back in range. `fallback`
/// names it when the name is blank.
fn sanitize(m: &Macro, fallback: &str) -> Macro {
    let mut m = m.clone();
    // slot names: one per slot, in range, not empty
    let names = std::mem::take(&mut m.roles);
    for r in names {
        if (1..=9).contains(&r.slot) && slot_name(&m, r.slot).is_none() {
            set_slot_name(&mut m, r.slot, &r.name);
        }
    }
    m.steps.retain(|s| !matches!(s, Step::Slot { .. }));
    for s in &mut m.steps {
        match s {
            Step::Hotbar { slot, .. } => *slot = (*slot).clamp(1, 9),
            Step::Wait { min, max, .. } => (*min, *max) = ms_pair(*min, *max, MAX_WAIT),
            Step::Spam { count, min, max, .. } => {
                *count = (*count).clamp(1, MAX_SPAM);
                (*min, *max) = ms_pair(*min, *max, MAX_SPAM_GAP);
            }
            _ => {}
        }
    }
    if m.name.trim().is_empty() {
        m.name = fallback.into();
    }
    if parse_script(&m.script).ok().as_ref() != Some(&m.steps) {
        m.script = to_script(&m.steps);
    }
    m
}

/// the hotbar keys the player actually uses, read from minecraft's options.txt
/// (`key_key.hotbar.1:key.keyboard.1`). none found, or a key we can't press: None for that slot.
pub fn hotbar_from_options(path: &std::path::Path) -> Option<[Option<String>; 9]> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut out: [Option<String>; 9] = Default::default();
    let mut any = false;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("key_key.hotbar.") else { continue };
        let Some((n, key)) = rest.split_once(':') else { continue };
        let Ok(n) = n.trim().parse::<usize>() else { continue };
        if (1..=9).contains(&n) {
            out[n - 1] = key_from_mc(key.trim());
            any = true;
        }
    }
    any.then_some(out)
}

/// the movement keys from minecraft's options.txt, forward, back, left, right
/// (`key_key.forward:key.keyboard.w`). a key we can't name stays None.
pub fn movement_from_options(path: &std::path::Path) -> Option<[Option<String>; 4]> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut out: [Option<String>; 4] = Default::default();
    let mut any = false;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("key_key.") else { continue };
        let Some((name, key)) = rest.split_once(':') else { continue };
        let i = match name.trim() {
            "forward" => 0,
            "back" => 1,
            "left" => 2,
            "right" => 3,
            _ => continue,
        };
        out[i] = key_from_mc(key.trim());
        any = true;
    }
    any.then_some(out)
}

/// bedrock's options.txt (`keyboard_type_0_key.hotbar.1:49`): windows virtual-key codes, mouse
/// buttons as small negatives
pub fn hotbar_from_bedrock(path: &std::path::Path) -> Option<[Option<String>; 9]> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut out: [Option<String>; 9] = Default::default();
    let mut any = false;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("keyboard_type_0_key.hotbar.") else { continue };
        let Some((n, code)) = rest.split_once(':') else { continue };
        let Ok(n) = n.trim().parse::<usize>() else { continue };
        // a comma list binds several keys; the first is the one to press
        let code = code.split(',').next().unwrap_or("").trim().parse::<i32>().ok();
        if (1..=9).contains(&n) {
            out[n - 1] = code.and_then(key_from_bedrock);
            any = true;
        }
    }
    any.then_some(out)
}

fn key_from_bedrock(code: i32) -> Option<String> {
    Some(
        match code {
            -99 => "Left Click".into(),
            -98 => "Right Click".into(),
            -97 => "Middle Click".into(),
            -95 => "Mouse 4".into(),
            -94 => "Mouse 5".into(),
            48..=57 | 65..=90 => char::from(code as u8).to_string(),
            0x70..=0x87 => format!("F{}", code - 0x70 + 1),
            32 => "Space".into(),
            9 => "Tab".into(),
            16 => "Shift".into(),
            17 => "Ctrl".into(),
            18 => "Alt".into(),
            20 => "Caps Lock".into(),
            45 => "Insert".into(),
            _ => return None,
        },
    )
}

/// the value after `flag` in a windows command line, quoted or not
pub fn arg_after(cmd: &str, flag: &str) -> Option<String> {
    let mut args: Vec<String> = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for ch in cmd.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    args.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        args.push(cur);
    }
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).filter(|v| !v.is_empty() && !v.starts_with("--")).cloned()
}

/// where the game keeps its keys: java launchers each have their own .minecraft
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Java,
    Bedrock,
}

/// every options.txt a launcher of this edition might have written, newest first, with the
/// launcher's name. only files that hold hotbar keys count.
pub fn options_candidates(edition: Edition) -> Vec<(std::path::PathBuf, String)> {
    use std::path::PathBuf;
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let (appdata, local, home) = (var("APPDATA"), var("LOCALAPPDATA"), var("USERPROFILE"));
    let mut found: Vec<(PathBuf, String, std::time::SystemTime)> = Vec::new();
    // (base, path pattern with one `*` level at most, label)
    let mut probe = |base: &Option<PathBuf>, parts: &[&str], label: &str| {
        let Some(base) = base else { return };
        let mut dirs = vec![base.clone()];
        for part in parts {
            let mut next = Vec::new();
            for d in &dirs {
                if *part == "*" {
                    if let Ok(rd) = std::fs::read_dir(d) {
                        next.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
                    }
                } else {
                    next.push(d.join(part));
                }
            }
            dirs = next;
        }
        for p in dirs {
            let Ok(meta) = std::fs::metadata(&p) else { continue };
            let Ok(modified) = meta.modified() else { continue };
            let has_keys = match edition {
                Edition::Java => hotbar_from_options(&p).is_some(),
                Edition::Bedrock => hotbar_from_bedrock(&p).is_some(),
            };
            if has_keys {
                found.push((p, label.to_string(), modified));
            }
        }
    };
    match edition {
        Edition::Java => {
            probe(&appdata, &[".minecraft", "options.txt"], "Minecraft Launcher");
            // hmcl and pcl keep each version in its own folder
            probe(&appdata, &[".minecraft", "versions", "*", "options.txt"], "Minecraft");
            probe(&appdata, &["Polyfrost", "OneClient", ".minecraft", "options.txt"], "OneClient");
            probe(&appdata, &["Polyfrost", "OneClient", "clusters", "*", "options.txt"], "OneClient");
            probe(&appdata, &["PrismLauncher", "instances", "*", ".minecraft", "options.txt"], "Prism Launcher");
            probe(&appdata, &["PrismLauncher", "instances", "*", "minecraft", "options.txt"], "Prism Launcher");
            probe(&appdata, &["PolyMC", "instances", "*", ".minecraft", "options.txt"], "PolyMC");
            probe(&appdata, &["ModrinthApp", "profiles", "*", "options.txt"], "Modrinth");
            probe(&appdata, &["com.modrinth.theseus", "profiles", "*", "options.txt"], "Modrinth");
            probe(&appdata, &["ATLauncher", "instances", "*", ".minecraft", "options.txt"], "ATLauncher");
            probe(&appdata, &["gdlauncher_next", "instances", "*", "options.txt"], "GDLauncher");
            probe(&appdata, &[".tlauncher", "legacy", "Minecraft", "game", "options.txt"], "TLauncher");
            probe(&appdata, &[".feather", "options.txt"], "Feather");
            probe(&home, &["curseforge", "minecraft", "Instances", "*", "options.txt"], "CurseForge");
            probe(&home, &[".lunarclient", "profiles", "*", "*", "options.txt"], "Lunar Client");
            probe(&home, &["MultiMC", "instances", "*", ".minecraft", "options.txt"], "MultiMC");
        }
        Edition::Bedrock => {
            probe(&appdata, &["Minecraft Bedrock", "Users", "*", "games", "com.mojang", "minecraftpe", "options.txt"], "Bedrock");
            probe(
                &local,
                &["Packages", "Microsoft.MinecraftUWP_8wekyb3d8bbwe", "LocalState", "games", "com.mojang", "minecraftpe", "options.txt"],
                "Bedrock",
            );
            probe(
                &local,
                &["Packages", "Microsoft.MinecraftWindowsBeta_8wekyb3d8bbwe", "LocalState", "games", "com.mojang", "minecraftpe", "options.txt"],
                "Bedrock Preview",
            );
        }
    }
    found.sort_by(|a, b| b.2.cmp(&a.2));
    found.into_iter().map(|(p, l, _)| (p, l)).collect()
}

/// minecraft's key id to the names the rest of the app binds by
fn key_from_mc(k: &str) -> Option<String> {
    let k = k.strip_prefix("key.")?;
    if let Some(m) = k.strip_prefix("mouse.") {
        return Some(
            match m {
                "left" => "Left Click",
                "right" => "Right Click",
                "middle" => "Middle Click",
                "4" => "Mouse 4",
                "5" => "Mouse 5",
                _ => return None,
            }
            .into(),
        );
    }
    let k = k.strip_prefix("keyboard.")?;
    if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(k.to_ascii_uppercase());
    }
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then(|| format!("F{n}"));
    }
    Some(
        match k {
            "space" => "Space",
            "tab" => "Tab",
            "caps.lock" => "Caps Lock",
            "left.shift" | "right.shift" => "Shift",
            "left.control" | "right.control" => "Ctrl",
            "left.alt" | "right.alt" => "Alt",
            "insert" => "Insert",
            _ => return None,
        }
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hotbar_keys_from_options() {
        let dir = std::env::temp_dir().join("citron_opts_test");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("options.txt");
        std::fs::write(
            &p,
            "fov:0.0\nkey_key.hotbar.1:key.keyboard.1\nkey_key.hotbar.2:key.keyboard.r\n\
             key_key.hotbar.3:key.mouse.4\nkey_key.hotbar.4:key.keyboard.f2\nkey_key.hotbar.5:key.keyboard.menu\n",
        )
        .unwrap();
        let hb = hotbar_from_options(&p).unwrap();
        assert_eq!(hb[0].as_deref(), Some("1"));
        assert_eq!(hb[1].as_deref(), Some("R"));
        assert_eq!(hb[2].as_deref(), Some("Mouse 4"));
        assert_eq!(hb[3].as_deref(), Some("F2"));
        assert_eq!(hb[4], None, "a key we can't press stays unset");
        assert_eq!(hb[8], None, "missing lines stay unset");
    }

    #[test]
    fn reads_movement_keys_from_options() {
        let dir = std::env::temp_dir().join(format!("citron-move-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("options.txt");
        std::fs::write(
            &p,
            "key_key.forward:key.keyboard.e\nkey_key.back:key.keyboard.d\nkey_key.left:key.keyboard.s\n\
             key_key.right:key.keyboard.f\nkey_key.jump:key.keyboard.space\n",
        )
        .unwrap();
        let keys = movement_from_options(&p).unwrap();
        assert_eq!(keys, [Some("E".into()), Some("D".into()), Some("S".into()), Some("F".into())]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_game_folder_in_a_launch_command() {
        let cmd = r#""C:\jdk\bin\javaw.exe" -Xmx2G net.minecraft.client.main.Main --username Steve --version 1.21.11-Fabric --gameDir C:\Users\a\Music\.minecraft\versions\1.21.11-Fabric --assetsDir C:\x --versionType "HMCL 3.17.3""#;
        assert_eq!(arg_after(cmd, "--gameDir").as_deref(), Some(r"C:\Users\a\Music\.minecraft\versions\1.21.11-Fabric"));
        assert_eq!(arg_after(cmd, "--version").as_deref(), Some("1.21.11-Fabric"));
        assert_eq!(arg_after(cmd, "--versionType").as_deref(), Some("HMCL 3.17.3"));
        let quoted = r#"java --gameDir "C:\Program Files\Game Dir" --width 854"#;
        assert_eq!(arg_after(quoted, "--gameDir").as_deref(), Some(r"C:\Program Files\Game Dir"));
        assert_eq!(arg_after("java --gameDir --width 1", "--gameDir"), None);
        assert_eq!(arg_after("java -jar x.jar", "--gameDir"), None);
    }

    #[test]
    fn reads_bedrock_hotbar_keys() {
        let dir = std::env::temp_dir().join("citron_bedrock_test");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("options.txt");
        std::fs::write(
            &p,
            "gfx_hotbarScale:1\nkeyboard_type_0_key.hotbar.1:49\nkeyboard_type_0_key.hotbar.2:82\n\
             keyboard_type_0_key.hotbar.3:-95\nkeyboard_type_0_key.hotbar.4:116,52\nkeyboard_type_0_key.hotbar.5:0\n",
        )
        .unwrap();
        let hb = hotbar_from_bedrock(&p).unwrap();
        assert_eq!(hb[0].as_deref(), Some("1"));
        assert_eq!(hb[1].as_deref(), Some("R"));
        assert_eq!(hb[2].as_deref(), Some("Mouse 4"));
        assert_eq!(hb[3].as_deref(), Some("F5"), "the first of a comma list");
        assert_eq!(hb[4], None, "0 is unbound");
        assert!(hotbar_from_options(&p).is_none(), "a bedrock file isn't a java one");
    }

    #[test]
    fn script_round_trips_and_reports_bad_lines() {
        let s = "# stun slam\nslot 2\nATTACK\nwait 50ms\nslot 3  // mace\nhit\nkey space\nkey mouse 4\nuse\n";
        let steps = parse_script(s).unwrap();
        assert_eq!(steps.len(), 8);
        assert!(matches!(steps[2], Step::Wait { min, max, .. } if min == 50.0 && max == 50.0));
        assert!(matches!(&steps[5], Step::Key { key } if key == "Space"));
        assert!(matches!(&steps[6], Step::Key { key } if key == "Mouse 4"));
        assert_eq!(parse_script(&to_script(&steps)).unwrap(), steps);

        assert_eq!(parse_script("slot 0").unwrap_err(), "Line 1: slot needs a number from 1 to 9");
        assert!(parse_script("attack\njump").unwrap_err().starts_with("Line 2: unknown step"));
        assert!(parse_script("key banana").unwrap_err().contains("unknown key"));
        assert!(parse_script("wait 99999").is_err());
        assert!(parse_script("attack now").is_err());
        assert_eq!(parse_script("\n  # only a comment\n").unwrap(), vec![]);

        // ranges and spam
        let steps = parse_script("wait 80-50ms\nspam 20 40\nburst 3 40-60ms").unwrap();
        assert!(matches!(steps[0], Step::Wait { min, max, .. } if min == 50.0 && max == 80.0), "sorted");
        assert!(matches!(steps[1], Step::Spam { count: 20, min, max, .. } if min == 40.0 && max == 40.0));
        assert!(matches!(steps[2], Step::Spam { count: 3, min, max, .. } if min == 40.0 && max == 60.0));
        assert_eq!(to_script(&steps), "wait 50-80\nspam 20 40\nspam 3 40-60\n");
        assert_eq!(parse_script(&to_script(&steps)).unwrap(), steps);
        assert!(parse_script("spam 0 40").is_err());
        assert!(parse_script("spam 20").is_err());
        assert!(parse_script("spam 20 9999").is_err());

        // back, and a comment after a step is its note
        let steps = parse_script("slot 2 # axe\nwait 60-70  # Before the mace\nuse // Throw\nback 1\nattack #\n").unwrap();
        assert_eq!(steps[0], Step::Hotbar { slot: 2, back: false }, "a slot carries no note");
        assert_eq!(steps[1].note(), Some("Before the mace"));
        assert_eq!(steps[2].note(), Some("Throw"));
        assert_eq!(steps[3], Step::Hotbar { slot: 1, back: true });
        assert_eq!(steps[4].note(), None, "an empty comment is no note");
        assert_eq!(to_script(&steps), "slot 2\nwait 60-70  # Before the mace\nuse  # Throw\nback 1\nattack\n");
        assert_eq!(parse_script(&to_script(&steps)).unwrap(), steps);
        assert_eq!(parse_script("back 0").unwrap_err(), "Line 1: back needs a number from 1 to 9");
    }

    #[test]
    fn every_preset_reads_back_from_its_script() {
        for p in presets() {
            assert_eq!(parse_script(&p.script).unwrap(), p.steps, "{}", p.id);
            let mut slots: Vec<u8> = p.roles.iter().map(|r| r.slot).collect();
            slots.sort();
            slots.dedup();
            assert_eq!(slots.len(), p.roles.len(), "{}: two roles on one slot", p.id);
        }
    }

    #[test]
    fn slot_names_read_mid_sentence() {
        assert_eq!(item_name("Axe"), "axe");
        assert_eq!(item_name("Wind charge"), "wind charge");
        assert_eq!(item_name("Golden Apple"), "golden apple");
        assert_eq!(item_name("TNT"), "TNT");
        assert_eq!(item_name("OP sword"), "OP sword");
    }

    #[test]
    fn slot_names_are_per_slot_and_bounded() {
        let mut m = new_custom(&[]);
        set_slot_name(&mut m, 4, "  Webs ");
        set_slot_name(&mut m, 4, "Cobwebs");
        set_slot_name(&mut m, 5, &"x".repeat(60));
        assert_eq!(slot_name(&m, 4), Some("Cobwebs"), "renaming replaces");
        assert_eq!(slot_name(&m, 5).map(|n| n.len()), Some(MAX_SLOT_NAME));
        set_slot_name(&mut m, 4, "   ");
        assert_eq!(slot_name(&m, 4), None, "an empty name forgets the slot");
        // a hand-edited config with a duplicate and an out-of-range slot
        m.roles.push(Role { name: "dupe".into(), slot: 5 });
        m.roles.push(Role { name: "nope".into(), slot: 12 });
        let clean = sanitize(&m, "Macro");
        assert_eq!(clean.roles.len(), 1);
        assert_eq!(slot_name(&clean, 5).map(|n| n.len()), Some(MAX_SLOT_NAME), "the first name wins");
    }

    #[test]
    fn customs_survive_merge_and_get_cleaned() {
        let mut c = new_custom(&presets());
        c.steps.push(Step::Hotbar { slot: 42, back: false });
        c.steps.push(Step::wait_range(f32::NAN, f32::NAN));
        c.script = "nonsense".into();
        let mut saved = presets();
        saved.push(c);
        let m = merge(&saved);
        let back = m.iter().find(|m| m.group == Group::Custom).expect("custom kept");
        assert!(back.steps.iter().any(|s| matches!(s, Step::Hotbar { slot: 9, .. })));
        assert!(back.steps.iter().any(|s| matches!(s, Step::Wait { min, max, .. } if *min == 0.0 && *max == 0.0)));
        assert_eq!(parse_script(&back.script).unwrap(), back.steps, "script rebuilt to match");
        assert_eq!(m.len(), presets().len() + 1);
    }

    /// a preset as configs saved it before presets could be edited: slots by role
    fn as_old(p: &Macro) -> Macro {
        let mut m = p.clone();
        m.steps = p
            .steps
            .iter()
            .map(|s| match s {
                Step::Hotbar { slot, .. } => Step::Slot {
                    role: p.roles.iter().position(|r| r.slot == *slot).unwrap(),
                    label: "Switch".into(),
                },
                o => o.clone(),
            })
            .collect();
        m.script = String::new();
        m
    }

    #[test]
    fn untouched_presets_follow_the_shipped_ones() {
        let mut saved = presets();
        saved[0].enabled = true;
        saved[0].key = "R".into();
        saved[0].only_ingame = false;
        saved[0].name = "an older name".into(); // as if an update reworded it
        let m = merge(&saved);
        assert!(m[0].enabled && !m[0].only_ingame);
        assert_eq!(m[0].key, "R");
        assert_eq!(m[0].name, "Stun Slam");
        assert!(!m[0].edited);
    }

    #[test]
    fn edited_presets_keep_every_change() {
        let mut saved = presets();
        let s = &mut saved[0];
        s.edited = true;
        s.name = "My slam".into();
        s.desc = "not the user's to change".into();
        s.steps.truncate(3);
        s.steps.push(Step::Key { key: "F".into() });
        set_slot_name(s, 2, "Netherite axe");
        let drain = saved.iter().position(|m| m.id == "drain").unwrap();
        saved[drain].edited = true;
        if let Step::Spam { count, .. } = &mut saved[drain].steps[1] {
            *count = 500;
        }
        let m = merge(&saved);
        assert!(m[0].edited);
        assert_eq!(m[0].name, "My slam");
        assert_eq!(m[0].desc, presets()[0].desc);
        assert_eq!(m[0].steps.len(), 4);
        assert_eq!(slot_name(&m[0], 2), Some("Netherite axe"));
        assert_eq!(parse_script(&m[0].script).unwrap(), m[0].steps);
        assert!(matches!(m[drain].steps[1], Step::Spam { count, .. } if count == MAX_SPAM), "kept in range");

        // edited back to the way it shipped: just the preset again
        let mut saved = presets();
        saved[1].edited = true;
        assert!(!merge(&saved)[1].edited);
    }

    #[test]
    fn reset_puts_a_preset_back_but_keeps_its_key() {
        let mut m = presets()[0].clone();
        m.enabled = true;
        m.key = "R".into();
        m.name = "mine".into();
        m.steps.clear();
        m.edited = true;
        assert!(!is_shipped(&m));
        reset(&mut m);
        assert!(is_shipped(&m) && !m.edited);
        assert!(m.enabled);
        assert_eq!(m.key, "R");
    }

    #[test]
    fn old_configs_carry_their_slots_and_times() {
        let p = presets();
        let mut old = as_old(&p[0]);
        old.roles[0].slot = 7; // axe moved to 7
        old.key = "R".into();
        if let Step::Wait { min, max, .. } = &mut old.steps[2] {
            *min = 80.0;
            *max = 0.0; // and from before waits had a range
        }
        let m = merge(&[old]);
        assert!(m[0].edited);
        assert_eq!(m[0].key, "R");
        assert_eq!(m[0].steps[0], Step::Hotbar { slot: 7, back: false });
        assert_eq!(slot_name(&m[0], 7), Some("Axe"));
        assert!(matches!(m[0].steps[2], Step::Wait { min, max, .. } if min == 80.0 && max == 80.0));
        assert!(!m[0].steps.iter().any(|s| matches!(s, Step::Slot { .. })));

        // one nobody changed is just the preset
        let m = merge(&[as_old(&p[3])]);
        assert!(!m[3].edited);
        assert_eq!(m[3].steps, p[3].steps);

        // eframe stores the config as ron; a wait used to be a single `ms`
        let lone: Step = ron::from_str(r#"Wait(label:"Before the mace",ms:50.0)"#).unwrap();
        assert_eq!(lone, Step::Wait { label: "Before the mace".into(), min: 50.0, max: 0.0 });
        let hotbar: Step = ron::from_str("Hotbar(slot:4)").unwrap();
        assert_eq!(hotbar, Step::Hotbar { slot: 4, back: false });
        let mut c = new_custom(&[]);
        c.steps = vec![ron::from_str(r#"Wait(label:"Wait",ms:80.0)"#).unwrap()];
        let m = merge(&[c]);
        let back = m.iter().find(|m| m.group == Group::Custom).unwrap();
        assert!(matches!(back.steps[0], Step::Wait { min, max, .. } if min == 80.0 && max == 80.0));
    }

    #[test]
    fn copying_a_preset_keeps_its_slot_names() {
        let p = presets();
        let c = copy_of(&p[0], &p);
        assert_eq!(slot_name(&c, 2), Some("Axe"));
        assert_eq!(slot_name(&c, 3), Some("Mace"));
        assert!(c.steps.iter().any(|s| matches!(s, Step::Hotbar { slot: 3, .. })));
    }
}
