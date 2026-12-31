use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use midir::{Ignore, MidiInput, MidiInputConnection};
use tauri::{AppHandle, Emitter};

use crate::audio::dj::{DjController, DjRtCommand};
use crate::error::{AppError, AppResult};
use crate::models::{DeckId, MidiDeviceInfo, MidiLearnEvent, MidiMapping};

/// Manages USB DJ MIDI controller detection, MIDI Learn capture, and low-latency DJ dispatch.
pub struct MidiManager {
    connection: Mutex<Option<MidiInputConnection<()>>>,
    connected_name: RwLock<Option<String>>,
    learn_active: Arc<AtomicBool>,
    mappings: Arc<RwLock<Vec<MidiMapping>>>,
    dj: Arc<DjController>,
    app: AppHandle,
}

impl MidiManager {
    pub fn new(
        dj: Arc<DjController>,
        initial_mappings: Vec<MidiMapping>,
        app: AppHandle,
    ) -> Self {
        Self {
            connection: Mutex::new(None),
            connected_name: RwLock::new(None),
            learn_active: Arc::new(AtomicBool::new(false)),
            mappings: Arc::new(RwLock::new(initial_mappings)),
            dj,
            app,
        }
    }

    pub fn list_devices(&self) -> AppResult<Vec<MidiDeviceInfo>> {
        let mut midi_in = MidiInput::new("OpenSound-Scan")
            .map_err(|e| AppError::Audio(format!("Falha ao inicializar subsistema MIDI: {e}")))?;
        midi_in.ignore(Ignore::SysexAndTime);

        let ports = midi_in.ports();
        let mut out = Vec::with_capacity(ports.len());
        for (index, port) in ports.iter().enumerate() {
            let name = midi_in
                .port_name(port)
                .unwrap_or_else(|_| format!("Controladora MIDI #{index}"));
            out.push(MidiDeviceInfo { index, name });
        }
        Ok(out)
    }

    pub fn connected_device_name(&self) -> Option<String> {
        self.connected_name.read().ok().and_then(|g| g.clone())
    }

    pub fn set_learn_mode(&self, enabled: bool) {
        self.learn_active.store(enabled, Ordering::Relaxed);
    }

    pub fn update_mappings(&self, next: Vec<MidiMapping>) {
        if let Ok(mut g) = self.mappings.write() {
            *g = next;
        }
    }

    pub fn disconnect(&self) {
        if let Ok(mut conn) = self.connection.lock() {
            *conn = None;
        }
        if let Ok(mut name) = self.connected_name.write() {
            *name = None;
        }
    }

    pub fn connect_by_name(&self, target_name: Option<&str>) -> AppResult<Option<String>> {
        self.disconnect();
        let Some(name_query) = target_name.filter(|s| !s.trim().is_empty()) else {
            return Ok(None);
        };

        let mut midi_in = MidiInput::new("OpenSound-DJ")
            .map_err(|e| AppError::Audio(format!("Falha ao abrir entrada MIDI: {e}")))?;
        midi_in.ignore(Ignore::SysexAndTime);

        let ports = midi_in.ports();
        let mut matched = None;
        for port in ports {
            if let Ok(port_name) = midi_in.port_name(&port) {
                if port_name.eq_ignore_ascii_case(name_query)
                    || port_name
                        .to_ascii_lowercase()
                        .contains(&name_query.to_ascii_lowercase())
                {
                    matched = Some((port, port_name));
                    break;
                }
            }
        }

        let Some((port, resolved_name)) = matched else {
            return Err(AppError::NotFound(format!(
                "Controladora MIDI '{name_query}' não encontrada."
            )));
        };

        let learn_flag = Arc::clone(&self.learn_active);
        let mappings = Arc::clone(&self.mappings);
        let dj = Arc::clone(&self.dj);
        let app = self.app.clone();

        let conn = midi_in
            .connect(
                &port,
                "opensound-dj-input",
                move |_stamp, message, _| {
                    handle_midi_packet(message, &learn_flag, &mappings, &dj, &app);
                },
                (),
            )
            .map_err(|e| AppError::Audio(format!("Falha ao conectar controladora MIDI: {e}")))?;

        if let Ok(mut guard) = self.connection.lock() {
            *guard = Some(conn);
        }
        if let Ok(mut name_g) = self.connected_name.write() {
            *name_g = Some(resolved_name.clone());
        }

        Ok(Some(resolved_name))
    }
}

fn handle_midi_packet(
    message: &[u8],
    learn_flag: &AtomicBool,
    mappings: &RwLock<Vec<MidiMapping>>,
    dj: &DjController,
    app: &AppHandle,
) {
    if message.len() < 3 {
        return;
    }
    let status = message[0];
    let raw_type = status & 0xF0;
    let channel = status & 0x0F;
    let control = message[1] & 0x7F;
    let value = message[2] & 0x7F;

    // Normalize NoteOff (0x80) to NoteOn with velocity 0
    let (status_type, norm_value) = match raw_type {
        0x80 => (0x90, 0),
        0x90 => (0x90, value),
        0xB0 => (0xB0, value),
        _ => return,
    };

    if learn_flag.load(Ordering::Relaxed) {
        // Capture meaningful trigger (CC change or NoteOn press)
        if status_type == 0xB0 || norm_value > 0 {
            let kind_str = if status_type == 0xB0 { "CC" } else { "NOTE" };
            let ev = MidiLearnEvent {
                status_type,
                channel,
                control,
                value: norm_value,
                label: format!("CH{} {} #{}", channel + 1, kind_str, control),
            };
            let _ = app.emit("dj:midi-learn", ev);
        }
        return;
    }

    let action_opt = mappings.read().ok().and_then(|list| {
        list.iter()
            .find(|m| {
                m.status_type == status_type && m.channel == channel && m.control == control
            })
            .map(|m| m.action.clone())
    });

    if let Some(action) = action_opt {
        dispatch_midi_action(&action, norm_value, dj, app);
    }
}

fn dispatch_midi_action(action: &str, value: u8, dj: &DjController, app: &AppHandle) {
    let norm = (f32::from(value)) / 127.0;
    let pressed = value >= 64;

    match action {
        "crossfader" => dj.set_crossfader(norm * 2.0 - 1.0),
        "cue.mix" => {
            let vol = dj.atomics.cue_volume.load(Ordering::Relaxed);
            dj.set_cue_mix(norm, vol);
        }
        "cue.volume" => {
            let mix = dj.atomics.cue_mix.load(Ordering::Relaxed);
            dj.set_cue_mix(mix, norm * 1.5);
        }
        "fx.dryWet" => {
            dj.atomics.fx_dry_wet.store(norm, Ordering::Relaxed);
        }
        "fx.toggle" => {
            if pressed {
                let cur = dj.atomics.fx_enabled.load(Ordering::Relaxed);
                dj.atomics.fx_enabled.store(!cur, Ordering::Relaxed);
            }
        }
        _ => {
            if let Some(rest) = action.strip_prefix("deckA.") {
                dispatch_deck_midi(DeckId::A, rest, norm, pressed, dj, app);
            } else if let Some(rest) = action.strip_prefix("deckB.") {
                dispatch_deck_midi(DeckId::B, rest, norm, pressed, dj, app);
            }
        }
    }
}

fn dispatch_deck_midi(
    deck: DeckId,
    sub: &str,
    norm: f32,
    pressed: bool,
    dj: &DjController,
    app: &AppHandle,
) {
    let d = &dj.atomics.decks[deck.index()];
    match sub {
        "play" => {
            if pressed {
                let cur = d.playing.load(Ordering::Relaxed);
                let _ = dj.send(DjRtCommand::SetPlaying {
                    deck,
                    playing: !cur,
                });
            }
        }
        "sync" => {
            if pressed {
                let _ = dj.send(DjRtCommand::SyncDeck { deck });
            }
        }
        "cueHeadphone" | "phone" => {
            if pressed {
                let cur = d.phone_enabled.load(Ordering::Relaxed);
                d.phone_enabled.store(!cur, Ordering::Relaxed);
            }
        }
        "call" => {
            if pressed {
                let cur = d.call_enabled.load(Ordering::Relaxed);
                d.call_enabled.store(!cur, Ordering::Relaxed);
            }
        }
        "gain" => {
            let db = -60.0 + norm * 66.0; // -60..+6 dB
            d.gain_db.store(db, Ordering::Relaxed);
        }
        "pitch" => {
            let pct = (norm * 2.0 - 1.0) * 16.0;
            d.pitch_percent.store(pct, Ordering::Relaxed);
        }
        "eqLow" => d.eq_low_db.store(-24.0 + norm * 36.0, Ordering::Relaxed),
        "eqMid" => d.eq_mid_db.store(-24.0 + norm * 36.0, Ordering::Relaxed),
        "eqHigh" => d.eq_high_db.store(-24.0 + norm * 36.0, Ordering::Relaxed),
        "filter" => d.filter.store(norm * 2.0 - 1.0, Ordering::Relaxed),
        "beatCut" => {
            let _ = dj.send(DjRtCommand::SetBeatCut {
                deck,
                active: pressed,
            });
        }
        "reverse" => {
            let _ = dj.send(DjRtCommand::SetReverse {
                deck,
                active: pressed,
            });
        }
        "backspin" => {
            if pressed {
                let _ = dj.send(DjRtCommand::TriggerBackspin { deck });
            }
        }
        "brake" => {
            let _ = dj.send(DjRtCommand::SetVinylBrake {
                deck,
                active: pressed,
                duration_ms: 680.0,
            });
        }
        "jog" => {
            // Relative jog encoder (64 = center, >64 forward, <64 backward)
            let delta = ((norm * 127.0) - 64.0) * 0.08;
            let _ = dj.send(DjRtCommand::JogNudge { deck, delta });
        }
        _ => {
            if let Some(cue_idx_str) = sub.strip_prefix("cue.") {
                if pressed {
                    if let Ok(idx) = cue_idx_str.parse::<u8>() {
                        let _ = app.emit("dj:midi-cue-trigger", (deck, idx));
                    }
                }
            }
        }
    }
}
