#![forbid(unsafe_code)]
//! `combattag` — Independent Rust/WASM PvP combat tagger plugin for BeichenMC.
//!
//! Performance gate: 1 Hz HUD timer auto-cancels and `PlayerCommandPreprocess` / `PlayerInteract`
//! listeners mute automatically when 0 players are tagged (0.000 ms/tick when idle).

use std::sync::LazyLock;

use beichen_plugin_bindings::Guest;
use beichen_plugin_bindings::bindings;
use beichen_plugin_bindings::bindings::beichenmc::plugin::bossbar::{
    self, Color as BarColor, Style as BarStyle,
};
use beichen_plugin_bindings::bindings::beichenmc::plugin::commands::{CommandSender, SenderKind};
use beichen_plugin_bindings::bindings::beichenmc::plugin::events::{
    self, EntityRef, Event, EventKind, InteractAction,
};
use beichen_plugin_bindings::bindings::beichenmc::plugin::types::{ChatTarget, Flight, Priority};
use beichen_plugin_bindings::bindings::beichenmc::plugin::{
    clock, inventory, log, player, scheduler, server, storage,
};
use combattag_core::{
    CombatConfig, CombatTracker, DEFAULT_CONFIG, LogoutMode, format_template,
};
use parking_lot::Mutex;

const CONFIG_FILE: &str = "config.yml";
const BOSSBAR_ID: &str = "beichen_combattag";
const PREFIX: &str = "<red>[Combat]</red> <gray>";

struct Runtime {
    config: CombatConfig,
    tracker: CombatTracker,
    timer_task: Option<u32>,
}

impl Runtime {
    fn new() -> Self {
        Self {
            config: CombatConfig::builtin_default(),
            tracker: CombatTracker::default(),
            timer_task: None,
        }
    }

    fn load_config(&mut self) {
        match storage::read_config(CONFIG_FILE) {
            Some(raw) => match CombatConfig::from_yaml(&raw) {
                Ok(cfg) => self.config = cfg,
                Err(err) => {
                    log::log(
                        log::Level::Warn,
                        &format!("failed to parse {CONFIG_FILE}: {err}; using defaults"),
                    );
                    self.config = CombatConfig::builtin_default();
                }
            },
            None => {
                let _ = storage::write_file(CONFIG_FILE, DEFAULT_CONFIG.as_bytes());
                self.config = CombatConfig::builtin_default();
            }
        }
    }

    fn sync_active_hooks(&mut self) {
        let active = !self.tracker.is_empty();
        events::set_listening(EventKind::PlayerCommandPreprocess, active);
        events::set_listening(EventKind::PlayerInteract, active);

        if active && self.timer_task.is_none() {
            let id = scheduler::run_task_timer(20, 20);
            self.timer_task = Some(id);
        } else if !active {
            if let Some(id) = self.timer_task.take() {
                scheduler::cancel_task(id);
            }
        }
    }
}

static STATE: LazyLock<Mutex<Runtime>> = LazyLock::new(|| Mutex::new(Runtime::new()));

fn format_text(input: &str) -> String {
    if input.contains('<') && input.contains('>') {
        beichen_plugin_fmt::minimessage_to_json(input)
    } else if input.contains('&') || input.contains('§') {
        beichen_plugin_fmt::legacy_to_json(input)
    } else {
        beichen_plugin_fmt::minimessage_to_json(input)
    }
}

fn send_mm(target: &ChatTarget, mm: &str) {
    if !mm.is_empty() {
        server::send_chat(target, &format_text(mm));
    }
}

fn parse_bar_color(s: &str) -> BarColor {
    match s.trim().to_ascii_lowercase().as_str() {
        "pink" => BarColor::Pink,
        "blue" => BarColor::Blue,
        "green" => BarColor::Green,
        "yellow" => BarColor::Yellow,
        "purple" => BarColor::Purple,
        "white" => BarColor::White,
        _ => BarColor::Red,
    }
}

fn parse_bar_style(s: &str) -> BarStyle {
    match s.trim().to_ascii_lowercase().as_str() {
        "segmented-6" | "segmented_6" | "6" => BarStyle::Segmented6,
        "segmented-10" | "segmented_10" | "10" => BarStyle::Segmented10,
        "segmented-12" | "segmented_12" | "12" => BarStyle::Segmented12,
        "segmented-20" | "segmented_20" | "20" => BarStyle::Segmented20,
        _ => BarStyle::Solid,
    }
}

fn sender_target(sender: &CommandSender) -> ChatTarget {
    match sender.kind {
        SenderKind::Console => ChatTarget::Console,
        SenderKind::Player => sender
            .player
            .clone()
            .map(ChatTarget::Player)
            .unwrap_or(ChatTarget::Console),
    }
}

fn sender_has_perm(sender: &CommandSender, node: &str) -> bool {
    match sender.kind {
        SenderKind::Console => true,
        SenderKind::Player => sender
            .player
            .as_deref()
            .is_some_and(|uid| player::has_permission(uid, node)),
    }
}

fn eligible_for_tag(cfg: &CombatConfig, uid: &str) -> Option<String> {
    if !cfg.bypass_permission.is_empty() && player::has_permission(uid, &cfg.bypass_permission) {
        return None;
    }
    let info = server::get_player_info(uid)?;
    if cfg.is_world_disabled(&info.world) {
        return None;
    }
    if cfg.should_ignore_gamemode(&info.game_mode) {
        return None;
    }
    Some(info.name)
}

fn apply_tag_to_player(
    rt: &mut Runtime,
    uid: &str,
    player_name: &str,
    opponent_name: Option<String>,
    duration_secs: u32,
    now_ms: i64,
) {
    let newly_tagged = rt
        .tracker
        .tag(uid, now_ms, duration_secs, opponent_name.clone());

    if rt.config.restrictions.disable_fly {
        if let Some(fl) = player::get_flight(uid) {
            if fl.allow || fl.flying {
                player::set_flight(
                    uid,
                    Flight {
                        allow: false,
                        flying: false,
                        fly_speed: fl.fly_speed,
                    },
                );
            }
        }
    }

    if newly_tagged {
        let msg = format_template(
            &rt.config.messages.tagged,
            duration_secs,
            player_name,
            opponent_name.as_deref().unwrap_or("unknown"),
            "",
            "",
        );
        send_mm(&ChatTarget::Player(uid.to_string()), &msg);

        // Immediately show initial HUD so the player gets instant feedback
        if rt.config.hud.actionbar {
            let ab = format_template(
                &rt.config.hud.actionbar_format,
                duration_secs,
                player_name,
                opponent_name.as_deref().unwrap_or("unknown"),
                "",
                "",
            );
            player::send_action_bar(uid, &format_text(&ab));
        }
        if rt.config.hud.bossbar {
            let bb = format_template(
                &rt.config.hud.bossbar_format,
                duration_secs,
                player_name,
                opponent_name.as_deref().unwrap_or("unknown"),
                "",
                "",
            );
            bossbar::show(
                uid,
                BOSSBAR_ID,
                &format_text(&bb),
                parse_bar_color(&rt.config.hud.bossbar_color),
                parse_bar_style(&rt.config.hud.bossbar_style),
                1.0,
            );
        }
    }

    rt.sync_active_hooks();
}

fn clear_player_hud(uid: &str, had_bossbar: bool, cfg: &CombatConfig) {
    if had_bossbar || cfg.hud.bossbar {
        bossbar::hide(uid, BOSSBAR_ID);
    }
    if cfg.hud.actionbar {
        player::send_action_bar(uid, &format_text(""));
    }
}

struct CombatTagPlugin;

impl Guest for CombatTagPlugin {
    fn on_enable() {
        events::register(EventKind::EntityDamage, Priority::Monitor, true);
        events::register(EventKind::PlayerDeath, Priority::Monitor, false);
        events::register(EventKind::PlayerQuit, Priority::Normal, false);
        events::register(EventKind::PlayerJoin, Priority::Monitor, false);
        events::register(EventKind::PlayerCommandPreprocess, Priority::High, true);
        events::register(EventKind::PlayerInteract, Priority::High, true);

        let mut rt = STATE.lock();
        rt.load_config();
        rt.sync_active_hooks();
        log::log(log::Level::Info, "beichen-combattag enabled");
    }

    fn on_disable() {
        let mut rt = STATE.lock();
        if let Some(id) = rt.timer_task.take() {
            scheduler::cancel_task(id);
        }
        let all = rt.tracker.drain_all();
        for (uid, had_bb) in all {
            if had_bb {
                bossbar::hide(&uid, BOSSBAR_ID);
            }
        }
        rt.sync_active_hooks();
    }

    fn on_event(_handler_id: u32, mut event: Event) -> Event {
        match &mut event {
            Event::EntityDamage(ev) => {
                if ev.cancelled || ev.amount <= 0.0 {
                    return event;
                }
                let now_ms = clock::now_millis();
                let mut rt = STATE.lock();
                let dur = rt.config.duration_seconds;

                match (&ev.victim, &ev.damager) {
                    (EntityRef::Player(victim_uid), Some(EntityRef::Player(attacker_uid)))
                        if victim_uid != attacker_uid && rt.config.tag_pvp =>
                    {
                        let v_name = eligible_for_tag(&rt.config, victim_uid);
                        let a_name = eligible_for_tag(&rt.config, attacker_uid);
                        if let Some(vn) = v_name.clone() {
                            let opp = a_name.clone().or_else(|| {
                                server::get_player_info(attacker_uid).map(|i| i.name)
                            });
                            apply_tag_to_player(&mut rt, victim_uid, &vn, opp, dur, now_ms);
                        }
                        if let Some(an) = a_name {
                            let opp = v_name
                                .or_else(|| server::get_player_info(victim_uid).map(|i| i.name));
                            apply_tag_to_player(&mut rt, attacker_uid, &an, opp, dur, now_ms);
                        }
                    }
                    (EntityRef::Player(victim_uid), Some(EntityRef::Entity(_)))
                        if rt.config.tag_mobs =>
                    {
                        if let Some(vn) = eligible_for_tag(&rt.config, victim_uid) {
                            apply_tag_to_player(
                                &mut rt,
                                victim_uid,
                                &vn,
                                Some("mob".to_string()),
                                dur,
                                now_ms,
                            );
                        }
                    }
                    (EntityRef::Entity(_), Some(EntityRef::Player(attacker_uid)))
                        if rt.config.tag_mobs =>
                    {
                        if let Some(an) = eligible_for_tag(&rt.config, attacker_uid) {
                            apply_tag_to_player(
                                &mut rt,
                                attacker_uid,
                                &an,
                                Some(ev.entity_type.clone()),
                                dur,
                                now_ms,
                            );
                        }
                    }
                    _ => {}
                }
            }
            Event::PlayerDeath(ev) => {
                let mut rt = STATE.lock();
                if let Some(entry) = rt.tracker.untag(&ev.player) {
                    clear_player_hud(&ev.player, entry.bossbar_shown, &rt.config);
                    rt.sync_active_hooks();
                }
            }
            Event::PlayerQuit(ev) => {
                let now_ms = clock::now_millis();
                let mut rt = STATE.lock();
                if !rt.tracker.is_tagged(&ev.player, now_ms) {
                    if let Some(entry) = rt.tracker.untag(&ev.player) {
                        if entry.bossbar_shown {
                            bossbar::hide(&ev.player, BOSSBAR_ID);
                        }
                        rt.sync_active_hooks();
                    }
                    return event;
                }

                let player_name = server::get_player_info(&ev.player)
                    .map(|i| i.name)
                    .unwrap_or_else(|| ev.player.clone());
                let mode = rt.config.logout_punishment.mode;
                let broadcast_tpl = rt.config.logout_punishment.broadcast_message.clone();
                let cmds = rt.config.logout_punishment.commands.clone();

                let entry = match mode {
                    LogoutMode::KeepTag => rt.tracker.stash_for_rejoin(&ev.player, now_ms),
                    _ => rt.tracker.untag(&ev.player),
                };
                rt.sync_active_hooks();

                let Some(entry) = entry else {
                    return event;
                };
                if entry.bossbar_shown {
                    bossbar::hide(&ev.player, BOSSBAR_ID);
                }
                let attacker_name = entry
                    .opponent
                    .unwrap_or_else(|| "unknown".to_string());

                // Drop lock before issuing host punishment calls
                drop(rt);

                match mode {
                    LogoutMode::Kill => {
                        player::damage(&ev.player, 10_000.0);
                        if !broadcast_tpl.is_empty() {
                            let msg = format_template(
                                &broadcast_tpl,
                                0,
                                &player_name,
                                &attacker_name,
                                "",
                                "",
                            );
                            send_mm(&ChatTarget::All, &msg);
                        }
                    }
                    LogoutMode::Commands => {
                        for raw_cmd in cmds {
                            let cmd = format_template(
                                &raw_cmd,
                                0,
                                &player_name,
                                &attacker_name,
                                "",
                                "",
                            );
                            let clean = cmd.trim().trim_start_matches('/');
                            if !clean.is_empty() {
                                server::run_command_as_console(clean);
                            }
                        }
                        if !broadcast_tpl.is_empty() {
                            let msg = format_template(
                                &broadcast_tpl,
                                0,
                                &player_name,
                                &attacker_name,
                                "",
                                "",
                            );
                            send_mm(&ChatTarget::All, &msg);
                        }
                    }
                    LogoutMode::KeepTag | LogoutMode::None => {}
                }
            }
            Event::PlayerJoin(ev) => {
                let now_ms = clock::now_millis();
                let mut rt = STATE.lock();
                if let Some(rem_secs) = rt.tracker.restore_on_rejoin(&ev.player, now_ms) {
                    let pname = server::get_player_info(&ev.player)
                        .map(|i| i.name)
                        .unwrap_or_else(|| ev.player.clone());
                    let msg = format_template(
                        &rt.config.messages.tagged,
                        rem_secs,
                        &pname,
                        "combat",
                        "",
                        "",
                    );
                    send_mm(&ChatTarget::Player(ev.player.clone()), &msg);
                    rt.sync_active_hooks();
                }
            }
            Event::PlayerCommandPreprocess(ev) => {
                if ev.cancelled {
                    return event;
                }
                let Some(uid) = ev.player.as_deref() else {
                    return event;
                };
                let now_ms = clock::now_millis();
                let rt = STATE.lock();
                let Some(entry) = rt.tracker.get(uid) else {
                    return event;
                };
                let rem_secs = entry.remaining_secs(now_ms);
                if rem_secs == 0 {
                    return event;
                }
                if rt.config.is_command_blocked(&ev.name) {
                    ev.cancelled = true;
                    let msg = format_template(
                        &rt.config.messages.command_blocked,
                        rem_secs,
                        uid,
                        entry.opponent.as_deref().unwrap_or("unknown"),
                        ev.name.trim_start_matches('/'),
                        "",
                    );
                    send_mm(&ChatTarget::Player(uid.to_string()), &msg);
                }
            }
            Event::PlayerInteract(ev) => {
                if ev.cancelled {
                    return event;
                }
                if !matches!(
                    ev.action,
                    InteractAction::RightClickAir | InteractAction::RightClickBlock
                ) {
                    return event;
                }
                let now_ms = clock::now_millis();
                let rt = STATE.lock();
                if !rt.tracker.is_tagged(&ev.player, now_ms) {
                    return event;
                }
                let Some(item_stack) = &ev.item else {
                    return event;
                };
                let Some(item_name) = inventory::item_name(item_stack) else {
                    return event;
                };
                match item_name.as_str() {
                    "minecraft:firework_rocket" if rt.config.restrictions.block_elytra => {
                        ev.cancelled = true;
                        let msg = format_template(
                            &rt.config.messages.item_blocked,
                            0,
                            &ev.player,
                            "",
                            "",
                            "firework boost",
                        );
                        send_mm(&ChatTarget::Player(ev.player.clone()), &msg);
                    }
                    "minecraft:trident" if rt.config.restrictions.block_riptide => {
                        ev.cancelled = true;
                        let msg = format_template(
                            &rt.config.messages.item_blocked,
                            0,
                            &ev.player,
                            "",
                            "",
                            "trident",
                        );
                        send_mm(&ChatTarget::Player(ev.player.clone()), &msg);
                    }
                    "minecraft:ender_pearl"
                        if rt.config.restrictions.enderpearl_cooldown_seconds > 0 =>
                    {
                        let cd = player::get_item_cooldown(&ev.player, "minecraft:ender_pearl");
                        if cd > 0 {
                            ev.cancelled = true;
                        } else {
                            let ticks =
                                (rt.config.restrictions.enderpearl_cooldown_seconds as i32) * 20;
                            player::set_item_cooldown(&ev.player, "minecraft:ender_pearl", ticks);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        event
    }

    fn on_command(sender: CommandSender, label: String, args: Vec<String>) -> bool {
        let cmd = label.to_ascii_lowercase();
        if !matches!(cmd.as_str(), "combattag" | "ct") {
            return false;
        }
        let target = sender_target(&sender);
        let sub = args
            .first()
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "status".to_string());

        match sub.as_str() {
            "status" => {
                if !sender_has_perm(&sender, "combattag.status") {
                    send_mm(&target, &format!("{PREFIX}<red>No permission.</red>"));
                    return true;
                }
                let lookup = args
                    .get(1)
                    .cloned()
                    .or_else(|| sender.player.clone())
                    .unwrap_or_default();
                let Some(info) = server::get_player_info(&lookup) else {
                    send_mm(&target, &format!("{PREFIX}<red>Player not found.</red>"));
                    return true;
                };
                let now_ms = clock::now_millis();
                let rt = STATE.lock();
                if let Some(entry) = rt.tracker.get(&info.uuid) {
                    let rem = entry.remaining_secs(now_ms);
                    if rem > 0 {
                        send_mm(
                            &target,
                            &format!(
                                "{PREFIX}<white>{}</white> is in combat (<yellow>{rem}s</yellow> left).",
                                info.name
                            ),
                        );
                        return true;
                    }
                }
                send_mm(
                    &target,
                    &format!("{PREFIX}<white>{}</white> is <green>not in combat</green>.", info.name),
                );
                true
            }
            "tag" => {
                if !sender_has_perm(&sender, "combattag.tag")
                    && !sender_has_perm(&sender, "combattag.admin")
                {
                    send_mm(&target, &format!("{PREFIX}<red>No permission.</red>"));
                    return true;
                }
                let Some(who) = args.get(1) else {
                    send_mm(
                        &target,
                        &format!("{PREFIX}Usage: <white>/{cmd} tag <player> [seconds]</white>"),
                    );
                    return true;
                };
                let Some(info) = server::get_player_info(who) else {
                    send_mm(&target, &format!("{PREFIX}<red>Player not found: {who}</red>"));
                    return true;
                };
                let now_ms = clock::now_millis();
                let mut rt = STATE.lock();
                let secs = args
                    .get(2)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(rt.config.duration_seconds)
                    .clamp(1, 600);
                apply_tag_to_player(
                    &mut rt,
                    &info.uuid,
                    &info.name,
                    Some(sender.name.clone()),
                    secs,
                    now_ms,
                );
                send_mm(
                    &target,
                    &format!(
                        "{PREFIX}Tagged <white>{}</white> for <yellow>{secs}s</yellow>.",
                        info.name
                    ),
                );
                true
            }
            "untag" => {
                if !sender_has_perm(&sender, "combattag.untag")
                    && !sender_has_perm(&sender, "combattag.admin")
                {
                    send_mm(&target, &format!("{PREFIX}<red>No permission.</red>"));
                    return true;
                }
                let Some(who) = args.get(1) else {
                    send_mm(
                        &target,
                        &format!("{PREFIX}Usage: <white>/{cmd} untag <player></white>"),
                    );
                    return true;
                };
                let Some(info) = server::get_player_info(who) else {
                    send_mm(&target, &format!("{PREFIX}<red>Player not found: {who}</red>"));
                    return true;
                };
                let mut rt = STATE.lock();
                if let Some(entry) = rt.tracker.untag(&info.uuid) {
                    clear_player_hud(&info.uuid, entry.bossbar_shown, &rt.config);
                    rt.sync_active_hooks();
                    send_mm(
                        &ChatTarget::Player(info.uuid.clone()),
                        &rt.config.messages.untagged,
                    );
                    send_mm(
                        &target,
                        &format!("{PREFIX}<green>Untagged</green> <white>{}</white>.", info.name),
                    );
                } else {
                    send_mm(
                        &target,
                        &format!("{PREFIX}<white>{}</white> is not tagged.", info.name),
                    );
                }
                true
            }
            "reload" => {
                if !sender_has_perm(&sender, "combattag.reload")
                    && !sender_has_perm(&sender, "combattag.admin")
                {
                    send_mm(&target, &format!("{PREFIX}<red>No permission.</red>"));
                    return true;
                }
                let mut rt = STATE.lock();
                rt.load_config();
                send_mm(&target, &format!("{PREFIX}<green>Configuration reloaded.</green>"));
                true
            }
            _ => {
                send_mm(
                    &target,
                    &format!("{PREFIX}Usage: <white>/{cmd} <status|tag|untag|reload></white>"),
                );
                true
            }
        }
    }

    fn on_tab_complete(_sender: CommandSender, label: String, args: Vec<String>) -> Vec<String> {
        if !matches!(label.to_ascii_lowercase().as_str(), "combattag" | "ct") {
            return Vec::new();
        }
        let pfx = args
            .last()
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if args.len() <= 1 {
            ["status", "tag", "untag", "reload"]
                .into_iter()
                .filter(|s| s.starts_with(&pfx))
                .map(str::to_string)
                .collect()
        } else if args.len() == 2
            && matches!(
                args[0].to_ascii_lowercase().as_str(),
                "status" | "tag" | "untag"
            )
        {
            server::online_players()
                .into_iter()
                .map(|p| p.name)
                .filter(|n| n.to_ascii_lowercase().starts_with(&pfx))
                .collect()
        } else {
            Vec::new()
        }
    }

    fn on_task(task_id: u32) {
        let now_ms = clock::now_millis();
        let mut rt = STATE.lock();
        if rt.timer_task != Some(task_id) {
            return;
        }
        let actions = rt.tracker.tick(now_ms);

        for (uid, had_bb) in actions.expired {
            clear_player_hud(&uid, had_bb, &rt.config);
            send_mm(&ChatTarget::Player(uid), &rt.config.messages.untagged);
        }

        for upd in actions.hud_updates {
            let opp = upd.opponent.as_deref().unwrap_or("unknown");
            if rt.config.hud.actionbar {
                let ab = format_template(
                    &rt.config.hud.actionbar_format,
                    upd.remaining_secs,
                    &upd.player_uuid,
                    opp,
                    "",
                    "",
                );
                player::send_action_bar(&upd.player_uuid, &format_text(&ab));
            }
            if rt.config.hud.bossbar {
                let bb = format_template(
                    &rt.config.hud.bossbar_format,
                    upd.remaining_secs,
                    &upd.player_uuid,
                    opp,
                    "",
                    "",
                );
                let title_json = format_text(&bb);
                if upd.first_bossbar_show {
                    bossbar::show(
                        &upd.player_uuid,
                        BOSSBAR_ID,
                        &title_json,
                        parse_bar_color(&rt.config.hud.bossbar_color),
                        parse_bar_style(&rt.config.hud.bossbar_style),
                        upd.progress,
                    );
                } else {
                    bossbar::update(
                        &upd.player_uuid,
                        BOSSBAR_ID,
                        Some(&title_json),
                        Some(upd.progress),
                    );
                }
            }
        }

        rt.sync_active_hooks();
    }
}

bindings::export!(CombatTagPlugin with_types_in bindings);
