//! macros. a macro is a list of steps (switch to a hotbar slot, attack, use, press a key, wait).
//! presets ship with the app: the user only changes which slots they use, the waits, the key and
//! whether it's on, so preset names and wording can improve without breaking configs. custom macros
//! are the user's own, built step by step or written as a script; both edit the same steps.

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
    /// press the hotbar key of `role` (presets)
    Slot { role: usize, label: String },
    Attack { label: String },
    Use { label: String },
    Wait { label: String, ms: f32 },
    /// press the hotbar key of slot 1-9 directly (custom macros)
    Hotbar { slot: u8 },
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
    pub roles: Vec<Role>,
    pub steps: Vec<Step>,
    /// custom macros only: the script as the user wrote it, comments and all. visual edits rewrite
    /// it from the steps; a script edit that parses replaces the steps.
    #[serde(default)]
    pub script: String,
}

/// the longest wait a step may hold, in ms
pub const MAX_WAIT: f32 = 2000.0;

impl Step {
    pub fn attack() -> Self {
        Step::Attack { label: "Attack".into() }
    }
    pub fn use_item() -> Self {
        Step::Use { label: "Use".into() }
    }
    pub fn wait(ms: f32) -> Self {
        Step::Wait { label: "Wait".into(), ms }
    }
}

/// a new, empty custom macro with an id no other macro has
pub fn new_custom(existing: &[Macro]) -> Macro {
    let n = (1..).find(|n| !existing.iter().any(|m| m.id == format!("custom-{n}"))).unwrap_or(1);
    let steps = vec![Step::Hotbar { slot: 2 }, Step::attack(), Step::wait(50.0), Step::Hotbar { slot: 1 }];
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
    }
}

/// a custom macro that starts as a copy of a preset, with its slots written out
pub fn copy_of(preset: &Macro, existing: &[Macro]) -> Macro {
    let mut m = new_custom(existing);
    m.name = format!("{} copy", preset.name);
    m.steps = preset
        .steps
        .iter()
        .map(|s| match s {
            Step::Slot { role, .. } => Step::Hotbar { slot: preset.roles.get(*role).map(|r| r.slot).unwrap_or(1) },
            other => other.clone(),
        })
        .collect();
    m.script = to_script(&m.steps);
    m
}

/// the script form of a list of steps, one per line
pub fn to_script(steps: &[Step]) -> String {
    let mut out = String::new();
    for s in steps {
        let line = match s {
            Step::Slot { .. } => continue, // presets only, never in a custom macro
            Step::Hotbar { slot } => format!("slot {slot}"),
            Step::Attack { .. } => "attack".into(),
            Step::Use { .. } => "use".into(),
            Step::Wait { ms, .. } => format!("wait {}", ms.round() as i64),
            Step::Key { key } => format!("key {key}"),
        };
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// read a script into steps. one step per line; `#` or `//` starts a comment. the first bad line is
/// reported with its number.
///
/// ```text
/// slot 2      switch to hotbar slot 2
/// attack      left click
/// use         right click
/// wait 50     wait 50 ms
/// key F       press any key: F, Space, Shift, Mouse 4, ...
/// ```
pub fn parse_script(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.split('#').next().unwrap_or("");
        let line = line.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let (cmd, arg) = match line.split_once(char::is_whitespace) {
            Some((c, a)) => (c.to_ascii_lowercase(), a.trim()),
            None => (line.to_ascii_lowercase(), ""),
        };
        let no_arg = |s: Step| if arg.is_empty() { Ok(s) } else { Err(format!("Line {n}: {cmd} takes nothing after it")) };
        let step = match cmd.as_str() {
            "slot" | "hotbar" => match arg.parse::<u8>() {
                Ok(s) if (1..=9).contains(&s) => Step::Hotbar { slot: s },
                _ => return Err(format!("Line {n}: slot needs a number from 1 to 9")),
            },
            "attack" | "hit" | "click" => no_arg(Step::attack())?,
            "use" | "rightclick" => no_arg(Step::use_item())?,
            "wait" | "delay" | "sleep" => {
                let num = arg.trim_end_matches("ms").trim();
                match num.parse::<f32>() {
                    Ok(ms) if ms.is_finite() && (0.0..=MAX_WAIT).contains(&ms) => Step::wait(ms),
                    _ => return Err(format!("Line {n}: wait needs a time from 0 to {} ms", MAX_WAIT as i32)),
                }
            }
            "key" | "press" => {
                if arg.is_empty() {
                    return Err(format!("Line {n}: key needs a key name, like key F"));
                }
                let name = canonical_key(arg).ok_or_else(|| format!("Line {n}: unknown key \"{arg}\""))?;
                Step::Key { key: name }
            }
            _ => return Err(format!("Line {n}: unknown step \"{cmd}\". Use slot, attack, use, wait or key")),
        };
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

fn slot(role: usize, label: &str) -> Step {
    Step::Slot { role, label: label.into() }
}
fn attack(label: &str) -> Step {
    Step::Attack { label: label.into() }
}
fn use_(label: &str) -> Step {
    Step::Use { label: label.into() }
}
fn wait(label: &str, ms: f32) -> Step {
    Step::Wait { label: label.into(), ms }
}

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
        steps,
        script: String::new(),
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
        vec![
            slot(0, &format!("Switch to {}", item.to_lowercase())),
            act,
            wait("Before switching back", back_ms),
            slot(1, "Back to weapon"),
        ],
    )
}

pub fn presets() -> Vec<Macro> {
    use Group::*;
    vec![
        mk(
            "stun",
            "Stun Slam",
            Combat,
            "The axe knocks the shield down, then the mace lands on the open guard.",
            &[("Axe", 2), ("Mace", 3), ("Weapon", 1)],
            vec![
                slot(0, "Switch to axe"),
                attack("Attack"),
                wait("Before the mace", 50.0),
                slot(1, "Switch to mace"),
                attack("Attack"),
                wait("Before switching back", 100.0),
                slot(2, "Back to weapon"),
            ],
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

/// presets with the user's choices laid over them. text always comes from the shipped preset;
/// only what the user can change (on, key, slots, wait times) is taken from the saved copy, and
/// only where the shapes still line up.
pub fn merge(saved: &[Macro]) -> Vec<Macro> {
    presets()
        .into_iter()
        .map(|mut p| {
            if let Some(s) = saved.iter().find(|s| s.id == p.id) {
                p.enabled = s.enabled;
                p.key = s.key.clone();
                p.only_ingame = s.only_ingame;
                if s.roles.len() == p.roles.len() {
                    for (r, sr) in p.roles.iter_mut().zip(&s.roles) {
                        r.slot = sr.slot.clamp(1, 9);
                    }
                }
                if s.steps.len() == p.steps.len() {
                    for (st, ss) in p.steps.iter_mut().zip(&s.steps) {
                        if let (Step::Wait { ms, .. }, Step::Wait { ms: sm, .. }) = (st, ss) {
                            *ms = sm.clamp(0.0, MAX_WAIT);
                        }
                    }
                }
            }
            p
        })
        .chain(saved.iter().filter(|m| m.group == Group::Custom).map(sanitize_custom))
        .collect()
}

/// a saved custom macro, with anything a hand-edited config could break put back in range
fn sanitize_custom(m: &Macro) -> Macro {
    let mut m = m.clone();
    m.roles.clear();
    m.steps.retain(|s| !matches!(s, Step::Slot { .. }));
    for s in &mut m.steps {
        match s {
            Step::Hotbar { slot } => *slot = (*slot).clamp(1, 9),
            Step::Wait { ms, .. } => *ms = if ms.is_finite() { ms.clamp(0.0, MAX_WAIT) } else { 0.0 },
            _ => {}
        }
    }
    if m.name.trim().is_empty() {
        m.name = "Macro".into();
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

pub fn default_options_path() -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(std::path::PathBuf::from(appdata).join(".minecraft").join("options.txt"))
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
    fn script_round_trips_and_reports_bad_lines() {
        let s = "# stun slam\nslot 2\nATTACK\nwait 50ms\nslot 3  // mace\nhit\nkey space\nkey mouse 4\nuse\n";
        let steps = parse_script(s).unwrap();
        assert_eq!(steps.len(), 8);
        assert!(matches!(steps[2], Step::Wait { ms, .. } if ms == 50.0));
        assert!(matches!(&steps[5], Step::Key { key } if key == "Space"));
        assert!(matches!(&steps[6], Step::Key { key } if key == "Mouse 4"));
        assert_eq!(parse_script(&to_script(&steps)).unwrap(), steps);

        assert_eq!(parse_script("slot 0").unwrap_err(), "Line 1: slot needs a number from 1 to 9");
        assert!(parse_script("attack\njump").unwrap_err().starts_with("Line 2: unknown step"));
        assert!(parse_script("key banana").unwrap_err().contains("unknown key"));
        assert!(parse_script("wait 99999").is_err());
        assert!(parse_script("attack now").is_err());
        assert_eq!(parse_script("\n  # only a comment\n").unwrap(), vec![]);
    }

    #[test]
    fn customs_survive_merge_and_get_cleaned() {
        let mut c = new_custom(&presets());
        c.steps.push(Step::Hotbar { slot: 42 });
        c.steps.push(Step::wait(f32::NAN));
        c.script = "nonsense".into();
        let mut saved = presets();
        saved.push(c);
        let m = merge(&saved);
        let back = m.iter().find(|m| m.group == Group::Custom).expect("custom kept");
        assert!(back.steps.iter().any(|s| matches!(s, Step::Hotbar { slot: 9 })));
        assert!(back.steps.iter().any(|s| matches!(s, Step::Wait { ms, .. } if *ms == 0.0)));
        assert_eq!(parse_script(&back.script).unwrap(), back.steps, "script rebuilt to match");
        assert_eq!(m.len(), presets().len() + 1);
    }

    #[test]
    fn merge_keeps_user_choices_but_not_text() {
        let mut saved = presets();
        saved[0].enabled = true;
        saved[0].key = "R".into();
        saved[0].roles[0].slot = 7;
        saved[0].name = "renamed".into();
        if let Step::Wait { ms, .. } = &mut saved[0].steps[2] {
            *ms = 80.0;
        }
        let m = merge(&saved);
        assert!(m[0].enabled);
        assert_eq!(m[0].key, "R");
        assert_eq!(m[0].roles[0].slot, 7);
        assert_eq!(m[0].name, "Stun Slam");
        assert!(matches!(m[0].steps[2], Step::Wait { ms, .. } if ms == 80.0));
    }
}
