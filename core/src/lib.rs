#![forbid(unsafe_code)]
//! `combattag-core` — Pure-Rust combat tag tracker, restriction rules, diffed HUD updates,
//! and logout punishment evaluator for `beichen-combattag`.

use std::collections::HashMap;
use serde::{Deserialize, Serialize};

/// Default `plugins/combattag/config.yml`.
pub const DEFAULT_CONFIG: &str = r#"# beichen-combattag configuration
duration-seconds: 15
tag-pvp: true
tag-mobs: false
ignore-creative: true
ignore-spectator: true
bypass-permission: combattag.bypass
disabled-worlds: []

hud:
  actionbar: true
  actionbar-format: "<red><bold>IN COMBAT</bold></red> <gray>-</gray> <yellow>{time}s</yellow> <gray>remaining</gray>"
  bossbar: true
  bossbar-format: "<red>Combat Tag: <white>{time}s</white></red>"
  bossbar-color: red
  bossbar-style: solid

restrictions:
  blocked-commands:
    - spawn
    - home
    - sethome
    - tpa
    - tpaccept
    - warp
    - back
    - ec
    - enderchest
    - fly
  allowed-commands: []
  disable-fly: true
  block-elytra: true
  block-riptide: true
  enderpearl-cooldown-seconds: 10

logout-punishment:
  mode: kill
  commands:
    - "broadcast {player} logged out in combat with {attacker}!"
  broadcast-message: "<red>{player}</red> <gray>logged out during combat and was punished!</gray>"

messages:
  tagged: "<red>[Combat]</red> <gray>You are now in combat for <yellow>{time}s</yellow>. Do not log out!</gray>"
  untagged: "<green>[Combat]</green> <gray>You are no longer in combat.</gray>"
  command-blocked: "<red>[Combat]</red> <gray>You cannot use <white>/{command}</white> while in combat (<yellow>{time}s</yellow> left).</gray>"
  item-blocked: "<red>[Combat]</red> <gray>You cannot use <white>{item}</white> while in combat.</gray>"
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LogoutMode {
    Kill,
    Commands,
    KeepTag,
    None,
}

impl Default for LogoutMode {
    fn default() -> Self {
        Self::Kill
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct HudConfig {
    pub actionbar: bool,
    pub actionbar_format: String,
    pub bossbar: bool,
    pub bossbar_format: String,
    pub bossbar_color: String,
    pub bossbar_style: String,
}

impl Default for HudConfig {
    fn default() -> Self {
        Self {
            actionbar: true,
            actionbar_format:
                "<red><bold>IN COMBAT</bold></red> <gray>-</gray> <yellow>{time}s</yellow>"
                    .to_string(),
            bossbar: true,
            bossbar_format: "<red>Combat Tag: <white>{time}s</white></red>".to_string(),
            bossbar_color: "red".to_string(),
            bossbar_style: "solid".to_string(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct RestrictionsConfig {
    pub blocked_commands: Vec<String>,
    pub allowed_commands: Vec<String>,
    pub disable_fly: bool,
    pub block_elytra: bool,
    pub block_riptide: bool,
    pub enderpearl_cooldown_seconds: u32,
}

impl Default for RestrictionsConfig {
    fn default() -> Self {
        Self {
            blocked_commands: vec![
                "spawn".into(),
                "home".into(),
                "tpa".into(),
                "warp".into(),
                "back".into(),
            ],
            allowed_commands: Vec::new(),
            disable_fly: true,
            block_elytra: true,
            block_riptide: true,
            enderpearl_cooldown_seconds: 10,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct LogoutPunishmentConfig {
    pub mode: LogoutMode,
    pub commands: Vec<String>,
    pub broadcast_message: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct MessagesConfig {
    pub tagged: String,
    pub untagged: String,
    pub command_blocked: String,
    pub item_blocked: String,
}

impl Default for MessagesConfig {
    fn default() -> Self {
        Self {
            tagged: "<red>[Combat]</red> <gray>You are in combat for <yellow>{time}s</yellow>.</gray>"
                .to_string(),
            untagged: "<green>[Combat]</green> <gray>You are no longer in combat.</gray>"
                .to_string(),
            command_blocked:
                "<red>[Combat]</red> <gray>Command <white>/{command}</white> is blocked in combat.</gray>"
                    .to_string(),
            item_blocked: "<red>[Combat]</red> <gray>You cannot use <white>{item}</white> in combat.</gray>"
                .to_string(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct CombatConfig {
    pub duration_seconds: u32,
    pub tag_pvp: bool,
    pub tag_mobs: bool,
    pub ignore_creative: bool,
    pub ignore_spectator: bool,
    pub bypass_permission: String,
    pub disabled_worlds: Vec<String>,
    pub hud: HudConfig,
    pub restrictions: RestrictionsConfig,
    pub logout_punishment: LogoutPunishmentConfig,
    pub messages: MessagesConfig,
}

impl Default for CombatConfig {
    fn default() -> Self {
        Self {
            duration_seconds: 15,
            tag_pvp: true,
            tag_mobs: false,
            ignore_creative: true,
            ignore_spectator: true,
            bypass_permission: "combattag.bypass".to_string(),
            disabled_worlds: Vec::new(),
            hud: HudConfig::default(),
            restrictions: RestrictionsConfig::default(),
            logout_punishment: LogoutPunishmentConfig::default(),
            messages: MessagesConfig::default(),
        }
    }
}

impl CombatConfig {
    pub fn from_yaml(raw: &str) -> Result<Self, serde_yaml::Error> {
        serde_yaml::from_str(raw)
    }

    pub fn builtin_default() -> Self {
        Self::from_yaml(DEFAULT_CONFIG).unwrap_or_default()
    }

    pub fn is_world_disabled(&self, world_id: &str) -> bool {
        let short = world_id.strip_prefix("minecraft:").unwrap_or(world_id);
        self.disabled_worlds
            .iter()
            .any(|w| w.eq_ignore_ascii_case(world_id) || w.eq_ignore_ascii_case(short))
    }

    pub fn should_ignore_gamemode(&self, gamemode: &str) -> bool {
        let gm = gamemode.trim().to_ascii_lowercase();
        (self.ignore_creative && gm == "creative")
            || (self.ignore_spectator && gm == "spectator")
    }

    /// Evaluate whether `command_name` is blocked while in combat.
    pub fn is_command_blocked(&self, command_name: &str) -> bool {
        let clean = normalize_command_name(command_name);
        if clean.is_empty() {
            return false;
        }
        // Always allow checking combattag status itself
        if clean == "combattag" || clean == "ct" {
            return false;
        }
        if !self.restrictions.allowed_commands.is_empty() {
            return !self
                .restrictions
                .allowed_commands
                .iter()
                .any(|c| normalize_command_name(c) == clean);
        }
        self.restrictions
            .blocked_commands
            .iter()
            .any(|c| normalize_command_name(c) == clean)
    }
}

/// Normalize `/plugin:spawn` or `/SPAWN` -> `"spawn"`.
pub fn normalize_command_name(raw: &str) -> String {
    let stripped = raw.trim().trim_start_matches('/');
    let base = stripped
        .split_once(':')
        .map(|(_, after)| after)
        .unwrap_or(stripped);
    base.to_ascii_lowercase()
}

/// Active tag state for one player.
#[derive(Debug, Clone)]
pub struct TagEntry {
    pub expires_at_ms: i64,
    pub duration_ms: i64,
    pub opponent: Option<String>,
    pub last_displayed_sec: Option<u32>,
    pub bossbar_shown: bool,
}

impl TagEntry {
    pub fn remaining_ms(&self, now_ms: i64) -> i64 {
        (self.expires_at_ms - now_ms).max(0)
    }

    pub fn remaining_secs(&self, now_ms: i64) -> u32 {
        let ms = self.remaining_ms(now_ms);
        if ms <= 0 {
            0
        } else {
            ((ms + 999) / 1000) as u32
        }
    }

    pub fn progress(&self, now_ms: i64) -> f32 {
        if self.duration_ms <= 0 {
            return 0.0;
        }
        (self.remaining_ms(now_ms) as f32 / self.duration_ms as f32).clamp(0.0, 1.0)
    }
}

/// One diffed HUD update emitted by `CombatTracker::tick`.
#[derive(Debug, Clone, PartialEq)]
pub struct HudUpdate {
    pub player_uuid: String,
    pub remaining_secs: u32,
    pub progress: f32,
    pub opponent: Option<String>,
    pub first_bossbar_show: bool,
}

/// Result of a 1 Hz tracker tick.
#[derive(Debug, Default)]
pub struct TickActions {
    pub expired: Vec<(String, bool)>, // (player_uuid, had_bossbar)
    pub hud_updates: Vec<HudUpdate>,
}

/// Pure-Rust combat tag tracker supporting diffed 1 Hz HUD updates and `keep-tag` across relogs.
#[derive(Debug, Default)]
pub struct CombatTracker {
    active: HashMap<String, TagEntry>,
    kept_on_logout: HashMap<String, (i64, Option<String>)>,
}

impl CombatTracker {
    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub fn len(&self) -> usize {
        self.active.len()
    }

    pub fn is_tagged(&self, uuid: &str, now_ms: i64) -> bool {
        self.active
            .get(uuid)
            .is_some_and(|e| e.expires_at_ms > now_ms)
    }

    pub fn get(&self, uuid: &str) -> Option<&TagEntry> {
        self.active.get(uuid)
    }

    /// Tag or refresh `uuid` for `duration_secs`. Returns `true` if newly tagged.
    pub fn tag(
        &mut self,
        uuid: &str,
        now_ms: i64,
        duration_secs: u32,
        opponent: Option<String>,
    ) -> bool {
        let dur_ms = i64::from(duration_secs.max(1)) * 1000;
        let expires = now_ms.saturating_add(dur_ms);
        match self.active.get_mut(uuid) {
            Some(existing) => {
                existing.expires_at_ms = expires;
                existing.duration_ms = dur_ms;
                if opponent.is_some() {
                    existing.opponent = opponent;
                }
                false
            }
            None => {
                self.active.insert(
                    uuid.to_string(),
                    TagEntry {
                        expires_at_ms: expires,
                        duration_ms: dur_ms,
                        opponent,
                        last_displayed_sec: None,
                        bossbar_shown: false,
                    },
                );
                true
            }
        }
    }

    /// Remove a player's tag immediately.
    pub fn untag(&mut self, uuid: &str) -> Option<TagEntry> {
        self.kept_on_logout.remove(uuid);
        self.active.remove(uuid)
    }

    /// Save remaining tag duration on logout (`LogoutMode::KeepTag`).
    pub fn stash_for_rejoin(&mut self, uuid: &str, now_ms: i64) -> Option<TagEntry> {
        let entry = self.active.remove(uuid)?;
        let rem = entry.remaining_ms(now_ms);
        if rem > 0 {
            self.kept_on_logout
                .insert(uuid.to_string(), (rem, entry.opponent.clone()));
        }
        Some(entry)
    }

    /// Restore a stashed tag on rejoin (`LogoutMode::KeepTag`).
    pub fn restore_on_rejoin(&mut self, uuid: &str, now_ms: i64) -> Option<u32> {
        let (rem_ms, opponent) = self.kept_on_logout.remove(uuid)?;
        let secs = ((rem_ms + 999) / 1000).max(1) as u32;
        self.tag(uuid, now_ms, secs, opponent);
        Some(secs)
    }

    /// Advance the tracker at `now_ms`, expiring finished tags and emitting diffed HUD updates.
    pub fn tick(&mut self, now_ms: i64) -> TickActions {
        let mut actions = TickActions::default();
        let mut to_remove = Vec::new();

        for (uuid, entry) in &mut self.active {
            if entry.expires_at_ms <= now_ms {
                to_remove.push((uuid.clone(), entry.bossbar_shown));
                continue;
            }
            let rem_sec = entry.remaining_secs(now_ms);
            if entry.last_displayed_sec != Some(rem_sec) {
                let first_show = !entry.bossbar_shown;
                entry.last_displayed_sec = Some(rem_sec);
                entry.bossbar_shown = true;
                actions.hud_updates.push(HudUpdate {
                    player_uuid: uuid.clone(),
                    remaining_secs: rem_sec,
                    progress: entry.progress(now_ms),
                    opponent: entry.opponent.clone(),
                    first_bossbar_show: first_show,
                });
            }
        }

        for (uuid, had_bb) in to_remove {
            self.active.remove(&uuid);
            actions.expired.push((uuid, had_bb));
        }

        actions
    }

    /// Drain all active player UUIDs (used on plugin disable).
    pub fn drain_all(&mut self) -> Vec<(String, bool)> {
        self.active
            .drain()
            .map(|(k, v)| (k, v.bossbar_shown))
            .collect()
    }
}

/// Expand message template placeholders `{time}`, `{player}`, `{attacker}`, `{command}`, `{item}`.
pub fn format_template(
    template: &str,
    time_secs: u32,
    player_name: &str,
    attacker_name: &str,
    command: &str,
    item: &str,
) -> String {
    template
        .replace("{time}", &time_secs.to_string())
        .replace("{player}", player_name)
        .replace("{attacker}", attacker_name)
        .replace("{command}", command)
        .replace("{item}", item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_parses_cleanly() {
        let cfg = CombatConfig::from_yaml(DEFAULT_CONFIG).expect("default yaml parses");
        assert_eq!(cfg.duration_seconds, 15);
        assert!(cfg.tag_pvp);
        assert!(!cfg.tag_mobs);
        assert_eq!(cfg.logout_punishment.mode, LogoutMode::Kill);
        assert!(cfg.is_command_blocked("/spawn"));
        assert!(cfg.is_command_blocked("essentials:home"));
        assert!(!cfg.is_command_blocked("/ct"));
        assert!(!cfg.is_command_blocked("/msg"));
    }

    #[test]
    fn allowed_commands_whitelist_mode_overrides_blacklist() {
        let mut cfg = CombatConfig::default();
        cfg.restrictions.allowed_commands = vec!["msg".into(), "r".into()];
        assert!(!cfg.is_command_blocked("msg"));
        assert!(!cfg.is_command_blocked("combattag"));
        assert!(cfg.is_command_blocked("spawn"));
        assert!(cfg.is_command_blocked("help"));
    }

    #[test]
    fn disabled_worlds_and_gamemode_checks() {
        let mut cfg = CombatConfig::default();
        cfg.disabled_worlds = vec!["lobby".into()];
        assert!(cfg.is_world_disabled("minecraft:lobby"));
        assert!(cfg.is_world_disabled("lobby"));
        assert!(!cfg.is_world_disabled("minecraft:overworld"));

        assert!(cfg.should_ignore_gamemode("creative"));
        assert!(cfg.should_ignore_gamemode("SPECTATOR"));
        assert!(!cfg.should_ignore_gamemode("survival"));
    }

    #[test]
    fn tracker_tag_refresh_diffed_hud_and_expiry() {
        let mut tr = CombatTracker::default();
        assert!(tr.is_empty());

        // Newly tagged at t = 1000 for 5s
        assert!(tr.tag("u1", 1000, 5, Some("Steve".into())));
        // Refresh returns false
        assert!(!tr.tag("u1", 2000, 5, None));
        assert!(tr.is_tagged("u1", 2000));

        // First tick at t = 2000 emits HUD update (5s)
        let a1 = tr.tick(2000);
        assert_eq!(a1.hud_updates.len(), 1);
        assert_eq!(a1.hud_updates[0].remaining_secs, 5);
        assert!(a1.hud_updates[0].first_bossbar_show);

        // Same second (t = 2200) emits ZERO HUD updates (strict diffing)
        let a2 = tr.tick(2200);
        assert!(a2.hud_updates.is_empty());
        assert!(a2.expired.is_empty());

        // Next second (t = 3000) emits 4s update with first_bossbar_show = false
        let a3 = tr.tick(3000);
        assert_eq!(a3.hud_updates.len(), 1);
        assert_eq!(a3.hud_updates[0].remaining_secs, 4);
        assert!(!a3.hud_updates[0].first_bossbar_show);

        // Expire at t = 7000
        let a4 = tr.tick(7000);
        assert_eq!(a4.expired.len(), 1);
        assert_eq!(a4.expired[0], ("u1".to_string(), true));
        assert!(tr.is_empty());
    }

    #[test]
    fn keep_tag_stashes_and_restores_remaining_time() {
        let mut tr = CombatTracker::default();
        tr.tag("u1", 0, 10, Some("Alex".into()));
        let stashed = tr.stash_for_rejoin("u1", 4000).unwrap();
        assert_eq!(stashed.remaining_secs(4000), 6);
        assert!(tr.is_empty());

        let restored = tr.restore_on_rejoin("u1", 20_000).unwrap();
        assert_eq!(restored, 6);
        assert!(tr.is_tagged("u1", 20_000));
        assert_eq!(tr.get("u1").unwrap().opponent.as_deref(), Some("Alex"));
    }

    #[test]
    fn template_formatting_replaces_all_tokens() {
        let out = format_template(
            "{player} hit by {attacker} ({time}s) cmd={command} item={item}",
            12,
            "Alex",
            "Steve",
            "spawn",
            "elytra",
        );
        assert_eq!(out, "Alex hit by Steve (12s) cmd=spawn item=elytra");
    }
}
