#pragma once

#include <atomic>
#include <cstddef>
#include <cstdint>

namespace opensound::apo {

// Shared memory layout contract shared identically with Rust `src-tauri/src/audio/apo_bridge.rs`.
constexpr uint32_t SHARED_MEM_MAGIC = 0x4F534150u; // "OSAP"
constexpr uint32_t SHARED_MEM_VERSION = 2u;
constexpr uint32_t RING_CAPACITY_FRAMES = 16384u; // ~341 ms @ 48 kHz (power of 2)
constexpr uint32_t RING_FRAME_MASK = RING_CAPACITY_FRAMES - 1u;
constexpr uint32_t RING_CHANNELS = 2u;
constexpr uint32_t RING_CAPACITY_SAMPLES = RING_CAPACITY_FRAMES * RING_CHANNELS;
constexpr uint64_t HEARTBEAT_TIMEOUT_MS = 600u;

// Fixed file-backed shared memory path accessible to both Session 0 (audiodg.exe / LOCAL SERVICE)
// and Session 1 (OpenSound.exe / standard user) without requiring SeCreateGlobalPrivilege.
constexpr wchar_t SHARED_MEM_REL_SUBPATH[] = L"\\OpenSound\\apo_bridge.shm";
constexpr wchar_t SHARED_MEM_FALLBACK_PATH[] = L"C:\\ProgramData\\OpenSound\\apo_bridge.shm";
constexpr wchar_t APO_DEBUG_LOG_FALLBACK_PATH[] = L"C:\\ProgramData\\OpenSound\\apo_debug.log";

enum class InjectionMode : uint32_t {
    PassThrough = 0,
    MixAdditive = 1,
    ReplaceWithBus = 2,
};

// Strictly lock-free SPMC IPC ring buffer + dual heartbeat header mapped into both OpenSound
// (Session 1) and audiodg.exe (Session 0) via an anonymous mapping over `apo_bridge.shm`.
// Alignment and padding are explicit so C++ and Rust `#[repr(C, align(64))]` match byte-for-byte.
struct alignas(64) OpenSoundApoSharedMem {
    uint32_t magic;                               // offset 0
    uint32_t version;                             // offset 4
    std::atomic<uint64_t> app_heartbeat_ms;       // offset 8:  GetTickCount64() updated every ~100 ms by Rust
    std::atomic<uint32_t> mode;                   // offset 16: 0 = PassThrough, 1 = MixAdditive, 2 = ReplaceWithBus
    std::atomic<uint32_t> sample_rate;            // offset 20: 48000
    std::atomic<uint32_t> channels;               // offset 24: 2 (interleaved stereo f32)
    uint32_t ring_capacity_frames;                // offset 28: 16384
    std::atomic<uint64_t> write_pos;              // offset 32: Monotonic stereo frame write cursor (Producer: Rust)
    std::atomic<uint64_t> read_pos;               // offset 40: Latest stereo frame read cursor reported by APO
    std::atomic<uint64_t> apo_heartbeat_ms;       // offset 48: GetTickCount64() updated inside APOProcess
    std::atomic<uint64_t> apo_frames_processed;   // offset 56: Monotonic frame count processed by APOProcess
    std::atomic<uint32_t> apo_mic_sample_rate;    // offset 64: Mic capture sample rate observed by APO
    std::atomic<uint32_t> apo_mic_channels;       // offset 68: Mic capture channel count observed by APO
    uint64_t reserved[7];                         // offset 72..128: Pad header cleanly to 128 bytes (2 cache lines)
    float ring_samples[RING_CAPACITY_SAMPLES];    // offset 128..131200: Interleaved f32 stereo ring buffer (128 KB)
};

static_assert(sizeof(std::atomic<uint32_t>) == 4, "atomic<uint32_t> must be 4 bytes");
static_assert(sizeof(std::atomic<uint64_t>) == 8, "atomic<uint64_t> must be 8 bytes");
static_assert(offsetof(OpenSoundApoSharedMem, app_heartbeat_ms) == 8, "app_heartbeat_ms offset");
static_assert(offsetof(OpenSoundApoSharedMem, apo_heartbeat_ms) == 48, "apo_heartbeat_ms offset");
static_assert(offsetof(OpenSoundApoSharedMem, apo_frames_processed) == 56, "apo_frames_processed offset");
static_assert(offsetof(OpenSoundApoSharedMem, apo_mic_sample_rate) == 64, "apo_mic_sample_rate offset");
static_assert(offsetof(OpenSoundApoSharedMem, apo_mic_channels) == 68, "apo_mic_channels offset");
static_assert(offsetof(OpenSoundApoSharedMem, ring_samples) == 128, "Header layout must be 128 bytes");
static_assert(sizeof(OpenSoundApoSharedMem) == 131200, "Total shared memory size must be 131200 bytes");

} // namespace opensound::apo
