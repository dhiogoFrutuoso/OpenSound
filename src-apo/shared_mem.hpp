#pragma once

#include <atomic>
#include <cstdint>

namespace opensound::apo {

// Shared memory layout contract shared identically with Rust `src-tauri/src/audio/apo_bridge.rs`.
constexpr uint32_t SHARED_MEM_MAGIC = 0x4F534150u; // "OSAP"
constexpr uint32_t SHARED_MEM_VERSION = 1u;
constexpr uint32_t RING_CAPACITY_FRAMES = 16384u; // ~341 ms @ 48 kHz (power of 2)
constexpr uint32_t RING_FRAME_MASK = RING_CAPACITY_FRAMES - 1u;
constexpr uint32_t RING_CHANNELS = 2u;
constexpr uint32_t RING_CAPACITY_SAMPLES = RING_CAPACITY_FRAMES * RING_CHANNELS;
constexpr uint64_t HEARTBEAT_TIMEOUT_MS = 500u;

constexpr wchar_t SHARED_MEM_NAME_GLOBAL[] = L"Global\\OpenSoundApoSharedMem";
constexpr wchar_t SHARED_MEM_NAME_LOCAL[] = L"Local\\OpenSoundApoSharedMem";

enum class InjectionMode : uint32_t {
    PassThrough = 0,
    MixAdditive = 1,
    ReplaceWithBus = 2,
};

// Strictly lock-free IPC ring buffer + heartbeat header mapped into both OpenSound and audiodg.exe.
// Alignment and padding are explicit so C++ and Rust `#[repr(C)]` match byte-for-byte.
struct alignas(64) OpenSoundApoSharedMem {
    uint32_t magic;
    uint32_t version;
    std::atomic<uint64_t> heartbeat_ms;       // GetTickCount64() updated every ~100 ms by OpenSound
    std::atomic<uint32_t> mode;               // 0 = PassThrough, 1 = MixAdditive, 2 = ReplaceWithBus
    std::atomic<uint32_t> sample_rate;        // 48000
    std::atomic<uint32_t> channels;           // 2 (interleaved stereo f32)
    uint32_t ring_capacity_frames;            // 16384
    std::atomic<uint64_t> write_pos;          // Monotonic stereo frame write cursor (Producer: OpenSound)
    std::atomic<uint64_t> read_pos;           // Monotonic stereo frame read cursor (Consumer: APO)
    std::atomic<uint64_t> apo_active_ms;      // GetTickCount64() updated by APOProcess when live
    std::atomic<uint32_t> apo_mic_sample_rate;// Mic capture sample rate observed by APO
    std::atomic<uint32_t> apo_mic_channels;   // Mic capture channel count observed by APO
    uint64_t reserved[2];                     // Pad header to 96 bytes (aligned to 16)
    float ring_samples[RING_CAPACITY_SAMPLES];// Interleaved f32 stereo ring buffer (128 KB)
};

static_assert(sizeof(std::atomic<uint32_t>) == 4, "atomic<uint32_t> must be 4 bytes");
static_assert(sizeof(std::atomic<uint64_t>) == 8, "atomic<uint64_t> must be 8 bytes");
static_assert(offsetof(OpenSoundApoSharedMem, ring_samples) == 80, "Header layout must be 80 bytes");

} // namespace opensound::apo
