use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use crate::error::{AppError, AppResult};
use crate::models::SoundItem;
use crate::storage;
use crate::AppState;

/// Manages Windows-wide global keyboard shortcuts registered via `tauri-plugin-global-shortcut`.
pub struct HotkeyManager {
    /// Maps parsed OS shortcut -> `SoundItem.id`.
    bindings: Mutex<HashMap<Shortcut, String>>,
}

impl Default for HotkeyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl HotkeyManager {
    pub fn new() -> Self {
        Self {
            bindings: Mutex::new(HashMap::new()),
        }
    }

    /// Re-synchronizes all shortcuts from the current library list.
    /// Safe to invoke at startup or whenever the library changes.
    pub fn sync_from_library(&self, app: &AppHandle, items: &[SoundItem]) {
        let _ = app.global_shortcut().unregister_all();

        let mut new_map = HashMap::new();
        for item in items {
            let Some(hotkey_str) = item.hotkey.as_deref() else {
                continue;
            };
            let trimmed = hotkey_str.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(parsed) = trimmed.parse::<Shortcut>() {
                if app.global_shortcut().register(parsed).is_ok() {
                    new_map.insert(parsed, item.id.clone());
                }
            }
        }

        if let Ok(mut guard) = self.bindings.lock() {
            *guard = new_map;
        }
    }

    /// Validates, registers, and binds a global shortcut for a specific sound item.
    /// Rolls back cleanly to the previous binding if Windows rejects registration.
    pub fn set_item_hotkey(
        &self,
        app: &AppHandle,
        item_id: &str,
        new_hotkey: Option<&str>,
    ) -> AppResult<Option<String>> {
        let normalized = new_hotkey
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let parsed_new = match &normalized {
            Some(s) => Some(
                s.parse::<Shortcut>()
                    .map_err(|e| AppError::Hotkey(format!("Atalho inválido '{s}': {e}")))?,
            ),
            None => None,
        };

        let mut guard = self
            .bindings
            .lock()
            .map_err(|_| AppError::LockPoisoned("hotkeys"))?;

        // Check conflict with another sound pad
        if let Some(target_sc) = parsed_new {
            if let Some(owner_id) = guard.get(&target_sc) {
                if owner_id != item_id {
                    return Err(AppError::Hotkey(format!(
                        "O atalho '{}' já está em uso por outro efeito.",
                        normalized.as_deref().unwrap_or_default()
                    )));
                }
            }
        }

        let previous: Option<Shortcut> = guard
            .iter()
            .find_map(|(&sc, id)| if id == item_id { Some(sc) } else { None });

        // Register the new shortcut BEFORE removing the old one (unless identical)
        if let Some(target_sc) = parsed_new {
            if Some(target_sc) != previous && !guard.contains_key(&target_sc) {
                app.global_shortcut().register(target_sc).map_err(|e| {
                    AppError::Hotkey(format!(
                        "Não foi possível registrar o atalho global '{}': {e}",
                        normalized.as_deref().unwrap_or_default()
                    ))
                })?;
                guard.insert(target_sc, item_id.to_string());
            }
        }

        // Remove previous shortcut bound to this item once the new one succeeded
        if let Some(prev_sc) = previous {
            if Some(prev_sc) != parsed_new {
                let _ = app.global_shortcut().unregister(prev_sc);
                guard.remove(&prev_sc);
            }
        }

        Ok(normalized)
    }

    pub fn lookup_item_id(&self, shortcut: &Shortcut) -> Option<String> {
        self.bindings
            .lock()
            .ok()
            .and_then(|g| g.get(shortcut).cloned())
    }
}

/// Callback invoked by `tauri-plugin-global-shortcut` whenever a registered shortcut is pressed
/// anywhere in Windows (minimized, desktop, or fullscreen games).
pub fn handle_shortcut_pressed(app: &AppHandle, shortcut: &Shortcut) {
    let state = app.state::<AppState>();
    let Some(item_id) = state.hotkeys.lookup_item_id(shortcut) else {
        return;
    };

    let (library_dir, item_opt) = {
        let lib_dir = state
            .config
            .read()
            .ok()
            .map(|c| PathBuf::from(&c.library_dir));
        let item = state
            .library
            .read()
            .ok()
            .and_then(|lib| lib.items.iter().find(|i| i.id == item_id).cloned());
        (lib_dir, item)
    };

    if let (Some(lib_dir), Some(item)) = (library_dir, item_opt) {
        let full_path = storage::resolve_item_path(&lib_dir, &item.relative_path);
        let _ = state
            .audio
            .trigger_effect(&item.id, &full_path, item.gain_db);
    }
}
