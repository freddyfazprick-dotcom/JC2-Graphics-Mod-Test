//! Console commands that concern the game (JC2FX draws the console and handles the graphics commands itself).
use crate::mods::police as aw;

pub const HELP: &str = "fame               how well Panau knows you, and what that changes\nnemesis            who holds a grudge\nbase               Mother Base\ngear               silencers, rain, plants near\nadrenaline         start an adrenaline burst now\nplaces             what the mod knows of the map\ntime [0-24]        show or set the time of day\ntimespeed [x]      how fast time passes (1 = normal)\nheat               police heat, stars and who is near\nheat clear         end a search (not while they see you)\npolice             the new police tactics on / off\nhidden             how well you are hidden\nstealth            guards need time to notice you, on / off\nreflex             slow motion when spotted, on / off\npeople             everyone around you\nfocus              keep Focus on / off\nunmark             forget marked enemies\nheal               full health\ngod                health stays full on / off\npos                where you are\nstatus             what JC2Mod is running";

fn num(s: Option<&str>) -> Option<f32> { s.and_then(|v| v.replace(',', ".").parse::<f32>().ok()).filter(|v| v.is_finite()) }

/// None = not one of ours.
pub fn run(line: &str) -> Option<String> {
    let low = line.trim().to_ascii_lowercase();
    let mut w = low.split_whitespace();
    let onoff = |b: bool| if b { "on" } else { "off" };
    Some(match w.next()? {
        "time" => { let set = num(w.next()); if set.is_some_and(|v| !(0.0..24.0).contains(&v)) { return Some("a time from 0 to 23.99, for example: time 18.5".into()); }
            match aw::world_time(set.map(|v| (0x20, v))) { Some((t, s)) if (0.0..=24.0).contains(&t) => format!("{:02}:{:02}, speed {s:.2}", t as u32, ((t - t.floor()) * 60.0) as u32), _ => "no game clock yet".into() } }
        "timespeed" => { let set = num(w.next()); if set.is_some_and(|v| !(0.0..=200.0).contains(&v)) { return Some("a speed from 0 to 200".into()); }
            match aw::world_time(set.map(|v| (0x24, v))) { Some((_, s)) => format!("time speed {s:.2}"), None => "no game clock yet".into() } }
        "heat" => match w.next() { Some("clear") => aw::cool().into(), None => aw::describe(), _ => "heat, or: heat clear".into() },
        "police" => format!("police tactics {}", onoff(aw::toggle_tactics())),
        "hidden" => aw::hidden(),
        "stealth" => format!("stealth {}", onoff(aw::toggle_stealth())),
        "reflex" => format!("slow motion when spotted {}", onoff(aw::toggle_reflex())),
        "people" => aw::people(12),
        "focus" => format!("Focus stays {}", onoff(aw::toggle_focus())),
        "unmark" => { aw::clear_marks(); "marks cleared".into() }
        "heal" => aw::heal().map(|_| "full health".to_string()).unwrap_or("no player yet".into()),
        "god" => format!("god mode {}", onoff(aw::toggle_god())),
        "pos" => aw::player_position().map(|p| format!("{:.1}  {:.1}  {:.1}", p[0], p[1], p[2])).unwrap_or("no player yet".into()),
        w @ ("fame" | "nemesis" | "base" | "adrenaline" | "places" | "gear") => crate::mods::ops::text(w),
        "status" => crate::status::text().trim_end().to_string(),
        _ => return None,
    })
}

/// line and out: UTF-8, NUL-terminated. Returns 0 if the command is not known, else the length of the answer.
/// "help" gives the list of commands here.
#[no_mangle]
pub unsafe extern "C" fn jc2mod_console(line: *const core::ffi::c_char, out: *mut u8, cap: u32) -> u32 {
    if line.is_null() || out.is_null() || cap < 2 { return 0; }
    let l = core::ffi::CStr::from_ptr(line).to_string_lossy();
    let a = if l.trim().eq_ignore_ascii_case("help") { Some(HELP.to_string()) } else { run(&l) };
    let Some(a) = a else { return 0 };
    crate::log!("console: {} -> {}", l.trim(), a.replace('\n', " | "));
    let n = a.len().min(cap as usize - 1);
    core::ptr::copy_nonoverlapping(a.as_ptr(), out, n); *out.add(n) = 0;
    n.max(1) as u32
}
