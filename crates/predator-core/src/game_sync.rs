//! Game Sync active-process matcher (mirrors `Scenario.startMonitoring()` 3000ms poll).

use std::path::Path;

use crate::config::profile_pool::ScenarioStore;

/// Default Game Sync polling interval in milliseconds (`re-electron-protocol.md` §6).
pub const GAME_SYNC_POLL_INTERVAL_MS: u64 = 3000;

/// Matches a foreground executable path/name against enabled `ScenarioEntry.app_names`.
pub fn match_scenario_for_process(store: &ScenarioStore, active_exe: &str) -> Option<usize> {
    let active_file = Path::new(active_exe)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(active_exe);

    for (idx, profile) in store.profiles.iter().enumerate() {
        if !profile.enabled {
            continue;
        }
        for app in &profile.app_names {
            let candidate = Path::new(app)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(app);
            if candidate.eq_ignore_ascii_case(active_file) {
                return Some(idx);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::profile_pool::ScenarioEntry;
    use serde_json::Value;
    use std::collections::BTreeMap;

    #[test]
    fn matches_case_insensitive_exe_name() {
        let store = ScenarioStore {
            active: 0,
            select: 0,
            profiles: vec![ScenarioEntry {
                name: "Gaming".to_string(),
                app_names: vec!["C:\\Games\\Cyberpunk2077.exe".to_string()],
                enabled: true,
                op_mode: 5,
                dc_mode: 1,
                last_op_mode: 5,
                fan_control: Value::Null,
                audio_mode: 3,
                lighting: Value::Null,
                enable_eco: false,
                extra: BTreeMap::new(),
            }],
        };

        assert_eq!(
            match_scenario_for_process(&store, "cyberpunk2077.exe"),
            Some(0)
        );
        assert_eq!(match_scenario_for_process(&store, "notepad.exe"), None);
    }
}
