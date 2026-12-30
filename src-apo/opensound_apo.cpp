#include "opensound_apo.hpp"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <cwchar>
#include <new>

namespace opensound::apo {

std::atomic<long> g_dll_ref_count{0};
HMODULE g_dll_module{nullptr};

namespace {

constexpr wchar_t APO_FRIENDLY_NAME[] = L"OpenSound Direct Mic Injection APO";
constexpr wchar_t APO_COPYRIGHT[] = L"OpenSound Contributors (MIT License)";
constexpr DWORD APO_MAJOR_VERSION = 1;
constexpr DWORD APO_MINOR_VERSION = 0;

// Custom effect GUID reported by IAudioSystemEffects2::GetEffectsList
static const GUID AUDIO_EFFECT_TYPE_OPENSOUND_INJECT = {
    0x3a6f9c12, 0x8b44, 0x4e71, {0x9d, 0x22, 0x51, 0x7a, 0xe8, 0x10, 0xc3, 0x4b}
};

// KSDATAFORMAT_SUBTYPE_IEEE_FLOAT ({00000003-0000-0010-8000-00aa00389b71})
static const GUID kSubtypeIeeeFloat = {
    0x00000003, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}
};

constexpr uint64_t DRIFT_HIGH_FRAMES = 4096u;
constexpr uint64_t DRIFT_TARGET_FRAMES = 512u;
constexpr uint64_t MAP_RETRY_INTERVAL_MS = 500u;

HRESULT write_reg_sz(HKEY root, const wchar_t* subkey, const wchar_t* value_name, const wchar_t* data) {
    HKEY key = nullptr;
    LONG rc = RegCreateKeyExW(
        root,
        subkey,
        0,
        nullptr,
        REG_OPTION_NON_VOLATILE,
        KEY_WRITE,
        nullptr,
        &key,
        nullptr);
    if (rc != ERROR_SUCCESS) {
        return HRESULT_FROM_WIN32(static_cast<DWORD>(rc));
    }
    const DWORD bytes = static_cast<DWORD>((std::wcslen(data) + 1) * sizeof(wchar_t));
    rc = RegSetValueExW(key, value_name, 0, REG_SZ, reinterpret_cast<const BYTE*>(data), bytes);
    RegCloseKey(key);
    return (rc == ERROR_SUCCESS) ? S_OK : HRESULT_FROM_WIN32(static_cast<DWORD>(rc));
}

HRESULT write_reg_dword(HKEY root, const wchar_t* subkey, const wchar_t* value_name, DWORD data) {
    HKEY key = nullptr;
    LONG rc = RegCreateKeyExW(
        root,
        subkey,
        0,
        nullptr,
        REG_OPTION_NON_VOLATILE,
        KEY_WRITE,
        nullptr,
        &key,
        nullptr);
    if (rc != ERROR_SUCCESS) {
        return HRESULT_FROM_WIN32(static_cast<DWORD>(rc));
    }
    rc = RegSetValueExW(key, value_name, 0, REG_DWORD, reinterpret_cast<const BYTE*>(&data), sizeof(DWORD));
    RegCloseKey(key);
    return (rc == ERROR_SUCCESS) ? S_OK : HRESULT_FROM_WIN32(static_cast<DWORD>(rc));
}

} // namespace

// =============================================================================
// COpenSoundAPO Implementation
// =============================================================================

COpenSoundAPO::COpenSoundAPO() {
    g_dll_ref_count.fetch_add(1, std::memory_order_relaxed);
}

COpenSoundAPO::~COpenSoundAPO() {
    unmap_shared_memory();
    g_dll_ref_count.fetch_sub(1, std::memory_order_relaxed);
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::QueryInterface(REFIID riid, void** ppvObject) {
    if (!ppvObject) {
        return E_POINTER;
    }
    *ppvObject = nullptr;

    if (IsEqualIID(riid, IID_IUnknown) || IsEqualIID(riid, IID_IAudioProcessingObject)) {
        *ppvObject = static_cast<IAudioProcessingObject*>(this);
    } else if (IsEqualIID(riid, IID_IAudioProcessingObjectRT)) {
        *ppvObject = static_cast<IAudioProcessingObjectRT*>(this);
    } else if (IsEqualIID(riid, IID_IAudioProcessingObjectConfiguration)) {
        *ppvObject = static_cast<IAudioProcessingObjectConfiguration*>(this);
    } else if (IsEqualIID(riid, IID_IAudioSystemEffects)) {
        *ppvObject = static_cast<IAudioSystemEffects*>(this);
    } else if (IsEqualIID(riid, IID_IAudioSystemEffects2)) {
        *ppvObject = static_cast<IAudioSystemEffects2*>(this);
    } else {
        return E_NOINTERFACE;
    }

    AddRef();
    return S_OK;
}

ULONG STDMETHODCALLTYPE COpenSoundAPO::AddRef() {
    return m_ref_count.fetch_add(1, std::memory_order_relaxed) + 1;
}

ULONG STDMETHODCALLTYPE COpenSoundAPO::Release() {
    const ULONG count = m_ref_count.fetch_sub(1, std::memory_order_acq_rel) - 1;
    if (count == 0) {
        delete this;
    }
    return count;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::Reset() {
    m_resample_phase = 0.0;
    m_prev_l = 0.0f;
    m_prev_r = 0.0f;
    m_curr_l = 0.0f;
    m_curr_r = 0.0f;
    m_has_resampled_seed = false;
    return S_OK;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::GetLatency(HNSTIME* pTime) {
    if (!pTime) {
        return E_POINTER;
    }
    // Zero algorithmic lookahead delay inside APOProcess
    *pTime = 0;
    return S_OK;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::GetRegistrationProperties(APO_REG_PROPERTIES** ppRegProps) {
    if (!ppRegProps) {
        return E_POINTER;
    }
    *ppRegProps = nullptr;

    constexpr UINT32 kNumInterfaces = 4;
    const SIZE_T total_size =
        sizeof(APO_REG_PROPERTIES) + (kNumInterfaces - 1) * sizeof(IID);

    auto* props = static_cast<APO_REG_PROPERTIES*>(CoTaskMemAlloc(total_size));
    if (!props) {
        return E_OUTOFMEMORY;
    }
    std::memset(props, 0, total_size);

    props->clsid = CLSID_OpenSoundCaptureAPO;
    props->Flags = static_cast<APO_FLAG>(APO_FLAG_DEFAULT | APO_FLAG_INPLACE);
    std::wcsncpy(props->szFriendlyName, APO_FRIENDLY_NAME, 255);
    std::wcsncpy(props->szCopyrightInfo, APO_COPYRIGHT, 255);
    props->u32MajorVersion = APO_MAJOR_VERSION;
    props->u32MinorVersion = APO_MINOR_VERSION;
    props->u32MinInputConnections = 1;
    props->u32MaxInputConnections = 1;
    props->u32MinOutputConnections = 1;
    props->u32MaxOutputConnections = 1;
    props->u32MaxInstances = 0xFFFFFFFFu;
    props->u32NumAPOInterfaces = kNumInterfaces;
    props->iidAPOInterfaceList[0] = IID_IAudioProcessingObject;
    props->iidAPOInterfaceList[1] = IID_IAudioProcessingObjectRT;
    props->iidAPOInterfaceList[2] = IID_IAudioProcessingObjectConfiguration;
    props->iidAPOInterfaceList[3] = IID_IAudioSystemEffects2;

    *ppRegProps = props;
    return S_OK;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::Initialize(UINT32 /*cbDataSize*/, BYTE* /*pbyData*/) {
    if (m_initialized) {
        return APOERR_ALREADY_INITIALIZED;
    }
    m_initialized = true;
    return S_OK;
}

bool COpenSoundAPO::is_supported_uncompressed_format(const UNCOMPRESSEDAUDIOFORMAT& fmt) {
    // Windows Audio Engine delivers 32-bit IEEE float PCM to APOs
    if (!IsEqualGUID(fmt.guidFormatType, kSubtypeIeeeFloat)) {
        return false;
    }
    if (fmt.dwBytesPerSampleContainer != 4 || fmt.dwValidBitsPerSample != 32) {
        return false;
    }
    if (fmt.dwSamplesPerFrame < 1 || fmt.dwSamplesPerFrame > 8) {
        return false;
    }
    if (fmt.fFramesPerSecond < 8000.0f || fmt.fFramesPerSecond > 192000.0f) {
        return false;
    }
    return true;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::IsInputFormatSupported(
    IAudioMediaType* pOppositeFormat,
    IAudioMediaType* pRequestedInputFormat,
    IAudioMediaType** ppSupportedInputFormat) {
    if (!pRequestedInputFormat || !ppSupportedInputFormat) {
        return E_POINTER;
    }
    *ppSupportedInputFormat = nullptr;

    UNCOMPRESSEDAUDIOFORMAT req_fmt{};
    HRESULT hr = pRequestedInputFormat->GetUncompressedAudioFormat(&req_fmt);
    if (FAILED(hr) || !is_supported_uncompressed_format(req_fmt)) {
        return APOERR_FORMAT_NOT_SUPPORTED;
    }

    if (pOppositeFormat) {
        UNCOMPRESSEDAUDIOFORMAT opp_fmt{};
        if (SUCCEEDED(pOppositeFormat->GetUncompressedAudioFormat(&opp_fmt))) {
            if (opp_fmt.dwSamplesPerFrame != req_fmt.dwSamplesPerFrame ||
                std::fabs(opp_fmt.fFramesPerSecond - req_fmt.fFramesPerSecond) > 1.0f) {
                return APOERR_FORMAT_NOT_SUPPORTED;
            }
        }
    }

    pRequestedInputFormat->AddRef();
    *ppSupportedInputFormat = pRequestedInputFormat;
    return S_OK;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::IsOutputFormatSupported(
    IAudioMediaType* pOppositeFormat,
    IAudioMediaType* pRequestedOutputFormat,
    IAudioMediaType** ppSupportedOutputFormat) {
    return IsInputFormatSupported(
        pOppositeFormat, pRequestedOutputFormat, ppSupportedOutputFormat);
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::GetInputChannelCount(UINT32* pu32ChannelCount) {
    if (!pu32ChannelCount) {
        return E_POINTER;
    }
    *pu32ChannelCount = m_channels;
    return S_OK;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::LockForProcess(
    UINT32 u32NumInputConnections,
    APO_CONNECTION_DESCRIPTOR** ppInputConnections,
    UINT32 u32NumOutputConnections,
    APO_CONNECTION_DESCRIPTOR** ppOutputConnections) {
    if (m_locked) {
        return APOERR_APO_LOCKED;
    }
    if (u32NumInputConnections != 1 || u32NumOutputConnections != 1 ||
        !ppInputConnections || !ppOutputConnections ||
        !ppInputConnections[0] || !ppOutputConnections[0]) {
        return APOERR_NUM_CONNECTIONS_INVALID;
    }

    IAudioMediaType* in_type = ppInputConnections[0]->pFormat;
    IAudioMediaType* out_type = ppOutputConnections[0]->pFormat;
    if (!in_type || !out_type) {
        return APOERR_INVALID_CONNECTION_FORMAT;
    }

    UNCOMPRESSEDAUDIOFORMAT in_fmt{};
    UNCOMPRESSEDAUDIOFORMAT out_fmt{};
    if (FAILED(in_type->GetUncompressedAudioFormat(&in_fmt)) ||
        FAILED(out_type->GetUncompressedAudioFormat(&out_fmt))) {
        return APOERR_INVALID_CONNECTION_FORMAT;
    }
    if (!is_supported_uncompressed_format(in_fmt) ||
        in_fmt.dwSamplesPerFrame != out_fmt.dwSamplesPerFrame ||
        std::fabs(in_fmt.fFramesPerSecond - out_fmt.fFramesPerSecond) > 1.0f) {
        return APOERR_INVALID_CONNECTION_FORMAT;
    }

    m_channels = in_fmt.dwSamplesPerFrame;
    m_sample_rate = in_fmt.fFramesPerSecond;
    Reset();

    try_map_shared_memory();
    if (m_shm && m_shm->magic == SHARED_MEM_MAGIC && m_shm->version == SHARED_MEM_VERSION) {
        m_shm->apo_mic_sample_rate.store(static_cast<uint32_t>(m_sample_rate), std::memory_order_relaxed);
        m_shm->apo_mic_channels.store(m_channels, std::memory_order_relaxed);
    }

    m_locked = true;
    return S_OK;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::UnlockForProcess() {
    if (!m_locked) {
        return APOERR_ALREADY_UNLOCKED;
    }
    m_locked = false;
    unmap_shared_memory();
    return S_OK;
}

void COpenSoundAPO::try_map_shared_memory() noexcept {
    if (m_shm != nullptr) {
        return;
    }
    HANDLE mapping = OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, FALSE, SHARED_MEM_NAME_GLOBAL);
    if (!mapping) {
        mapping = OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, FALSE, SHARED_MEM_NAME_LOCAL);
    }
    if (!mapping) {
        return;
    }
    void* view = MapViewOfFile(mapping, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, sizeof(OpenSoundApoSharedMem));
    if (!view) {
        CloseHandle(mapping);
        return;
    }
    m_shm_handle = mapping;
    m_shm = static_cast<OpenSoundApoSharedMem*>(view);
}

void COpenSoundAPO::unmap_shared_memory() noexcept {
    if (m_shm) {
        UnmapViewOfFile(m_shm);
        m_shm = nullptr;
    }
    if (m_shm_handle) {
        CloseHandle(m_shm_handle);
        m_shm_handle = nullptr;
    }
}

float COpenSoundAPO::soft_limit(float x) noexcept {
    if (!std::isfinite(x)) {
        return 0.0f;
    }
    constexpr float kKnee = 0.88f;
    constexpr float kHeadroom = 0.11f;
    const float abs_x = std::fabs(x);
    if (abs_x <= kKnee) {
        return x;
    }
    const float excess = (abs_x - kKnee) / kHeadroom;
    const float limited = kKnee + kHeadroom * std::tanh(excess);
    return (x >= 0.0f) ? limited : -limited;
}

bool COpenSoundAPO::pop_resampled_stereo_frame(
    OpenSoundApoSharedMem* shm,
    float& out_l,
    float& out_r) noexcept {
    const uint32_t src_rate = shm->sample_rate.load(std::memory_order_relaxed);
    const double ratio = (src_rate >= 8000u && m_sample_rate >= 8000.0f)
        ? (static_cast<double>(src_rate) / static_cast<double>(m_sample_rate))
        : 1.0;

    uint64_t rpos = shm->read_pos.load(std::memory_order_relaxed);
    const uint64_t wpos = shm->write_pos.load(std::memory_order_acquire);

    if (wpos <= rpos) {
        out_l = 0.0f;
        out_r = 0.0f;
        return false;
    }

    // Drift guard: keep latency bounded if ring buffer fills up
    const uint64_t available = wpos - rpos;
    if (available > DRIFT_HIGH_FRAMES) {
        rpos = wpos - DRIFT_TARGET_FRAMES;
        shm->read_pos.store(rpos, std::memory_order_release);
        m_has_resampled_seed = false;
    }

    // Fast path: 1:1 48 kHz direct read (no resampling math needed)
    if (std::fabs(ratio - 1.0) < 1e-4) {
        const size_t idx = static_cast<size_t>(rpos & RING_FRAME_MASK) * RING_CHANNELS;
        out_l = shm->ring_samples[idx];
        out_r = shm->ring_samples[idx + 1];
        shm->read_pos.store(rpos + 1, std::memory_order_release);
        return true;
    }

    // Linear resampling path (e.g., mic running at 44.1 kHz, OpenSound ring at 48 kHz)
    if (!m_has_resampled_seed) {
        const size_t idx = static_cast<size_t>(rpos & RING_FRAME_MASK) * RING_CHANNELS;
        m_prev_l = shm->ring_samples[idx];
        m_prev_r = shm->ring_samples[idx + 1];
        m_curr_l = m_prev_l;
        m_curr_r = m_prev_r;
        m_resample_phase = 0.0;
        m_has_resampled_seed = true;
        rpos += 1;
        shm->read_pos.store(rpos, std::memory_order_release);
    }

    while (m_resample_phase >= 1.0) {
        if (rpos >= wpos) {
            break;
        }
        const size_t idx = static_cast<size_t>(rpos & RING_FRAME_MASK) * RING_CHANNELS;
        m_prev_l = m_curr_l;
        m_prev_r = m_curr_r;
        m_curr_l = shm->ring_samples[idx];
        m_curr_r = shm->ring_samples[idx + 1];
        rpos += 1;
        m_resample_phase -= 1.0;
    }
    shm->read_pos.store(rpos, std::memory_order_release);

    const float frac = static_cast<float>(std::clamp(m_resample_phase, 0.0, 1.0));
    out_l = m_prev_l + (m_curr_l - m_prev_l) * frac;
    out_r = m_prev_r + (m_curr_r - m_prev_r) * frac;
    m_resample_phase += ratio;
    return true;
}

void STDMETHODCALLTYPE COpenSoundAPO::APOProcess(
    UINT32 u32NumInputConnections,
    APO_CONNECTION_PROPERTY** ppInputConnections,
    UINT32 u32NumOutputConnections,
    APO_CONNECTION_PROPERTY** ppOutputConnections) {
    if (u32NumInputConnections < 1 || u32NumOutputConnections < 1 ||
        !ppInputConnections || !ppOutputConnections ||
        !ppInputConnections[0] || !ppOutputConnections[0]) {
        return;
    }

    APO_CONNECTION_PROPERTY* in_conn = ppInputConnections[0];
    APO_CONNECTION_PROPERTY* out_conn = ppOutputConnections[0];

    const UINT32 frames = in_conn->u32ValidFrameCount;
    const UINT32 channels = (m_channels >= 1) ? m_channels : 1;
    const size_t total_samples = static_cast<size_t>(frames) * static_cast<size_t>(channels);

    const auto* in_buf = reinterpret_cast<const float*>(in_conn->pBuffer);
    auto* out_buf = reinterpret_cast<float*>(out_conn->pBuffer);

    out_conn->u32ValidFrameCount = frames;

    if (!out_buf || frames == 0) {
        out_conn->u32BufferFlags = in_conn->u32BufferFlags;
        return;
    }

    const bool input_silent = (in_conn->u32BufferFlags == BUFFER_SILENT) || (in_buf == nullptr);
    const uint64_t now_ms = GetTickCount64();

    // Throttled lazy reconnect if OpenSound started after audiodg.exe locked this APO
    if (!m_shm && (now_ms - m_last_map_attempt_ms) >= MAP_RETRY_INTERVAL_MS) {
        m_last_map_attempt_ms = now_ms;
        try_map_shared_memory();
        if (m_shm && m_shm->magic == SHARED_MEM_MAGIC && m_shm->version == SHARED_MEM_VERSION) {
            m_shm->apo_mic_sample_rate.store(static_cast<uint32_t>(m_sample_rate), std::memory_order_relaxed);
            m_shm->apo_mic_channels.store(channels, std::memory_order_relaxed);
        }
    }

    // SAFETY PASS-THROUGH CHECK:
    // If OpenSound is closed, frozen (>500 ms heartbeat gap), invalid header, or PassThrough mode,
    // copy microphone audio directly to output unmodified so the user's mic NEVER goes mute.
    bool should_inject = false;
    uint32_t mode_raw = 0;
    if (m_shm && m_shm->magic == SHARED_MEM_MAGIC && m_shm->version == SHARED_MEM_VERSION) {
        m_shm->apo_active_ms.store(now_ms, std::memory_order_relaxed);
        const uint64_t hb = m_shm->heartbeat_ms.load(std::memory_order_relaxed);
        mode_raw = m_shm->mode.load(std::memory_order_relaxed);
        const bool heartbeat_alive = (hb != 0) && (now_ms >= hb ? (now_ms - hb) <= HEARTBEAT_TIMEOUT_MS : true);
        should_inject = heartbeat_alive &&
            (mode_raw == static_cast<uint32_t>(InjectionMode::MixAdditive) ||
             mode_raw == static_cast<uint32_t>(InjectionMode::ReplaceWithBus));
    }

    if (!should_inject) {
        if (input_silent) {
            std::memset(out_buf, 0, total_samples * sizeof(float));
            out_conn->u32BufferFlags = BUFFER_SILENT;
        } else {
            if (out_buf != in_buf) {
                std::memcpy(out_buf, in_buf, total_samples * sizeof(float));
            }
            out_conn->u32BufferFlags = BUFFER_VALID;
        }
        return;
    }

    const bool replace_mode = (mode_raw == static_cast<uint32_t>(InjectionMode::ReplaceWithBus));
    bool any_non_silent = !input_silent && !replace_mode;

    for (UINT32 f = 0; f < frames; ++f) {
        float inj_l = 0.0f;
        float inj_r = 0.0f;
        const bool got_frame = pop_resampled_stereo_frame(m_shm, inj_l, inj_r);
        if (got_frame && (std::fabs(inj_l) > 1e-7f || std::fabs(inj_r) > 1e-7f)) {
            any_non_silent = true;
        }

        const size_t base = static_cast<size_t>(f) * static_cast<size_t>(channels);
        if (channels == 1) {
            const float inj_mono = (inj_l + inj_r) * 0.5f;
            const float mic = input_silent ? 0.0f : in_buf[base];
            out_buf[base] = replace_mode
                ? soft_limit(inj_mono)
                : soft_limit(mic + inj_mono);
        } else {
            const float mic_l = input_silent ? 0.0f : in_buf[base];
            const float mic_r = input_silent ? 0.0f : in_buf[base + 1];
            out_buf[base] = replace_mode ? soft_limit(inj_l) : soft_limit(mic_l + inj_l);
            out_buf[base + 1] = replace_mode ? soft_limit(inj_r) : soft_limit(mic_r + inj_r);
            for (UINT32 ch = 2; ch < channels; ++ch) {
                const float mic_c = input_silent ? 0.0f : in_buf[base + ch];
                out_buf[base + ch] = replace_mode ? 0.0f : mic_c;
            }
        }
    }

    out_conn->u32BufferFlags = any_non_silent ? BUFFER_VALID : BUFFER_SILENT;
}

UINT32 STDMETHODCALLTYPE COpenSoundAPO::CalcInputFrames(UINT32 u32OutputFrameCount) {
    return u32OutputFrameCount;
}

UINT32 STDMETHODCALLTYPE COpenSoundAPO::CalcOutputFrames(UINT32 u32InputFrameCount) {
    return u32InputFrameCount;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPO::GetEffectsList(
    LPGUID* ppEffectsIds,
    UINT* pcEffects,
    HANDLE /*Event*/) {
    if (!ppEffectsIds || !pcEffects) {
        return E_POINTER;
    }
    auto* list = static_cast<GUID*>(CoTaskMemAlloc(sizeof(GUID)));
    if (!list) {
        *ppEffectsIds = nullptr;
        *pcEffects = 0;
        return E_OUTOFMEMORY;
    }
    list[0] = AUDIO_EFFECT_TYPE_OPENSOUND_INJECT;
    *ppEffectsIds = list;
    *pcEffects = 1;
    return S_OK;
}

// =============================================================================
// COpenSoundAPOClassFactory Implementation
// =============================================================================

COpenSoundAPOClassFactory::COpenSoundAPOClassFactory() {
    g_dll_ref_count.fetch_add(1, std::memory_order_relaxed);
}

COpenSoundAPOClassFactory::~COpenSoundAPOClassFactory() {
    g_dll_ref_count.fetch_sub(1, std::memory_order_relaxed);
}

HRESULT STDMETHODCALLTYPE COpenSoundAPOClassFactory::QueryInterface(REFIID riid, void** ppvObject) {
    if (!ppvObject) {
        return E_POINTER;
    }
    *ppvObject = nullptr;
    if (IsEqualIID(riid, IID_IUnknown) || IsEqualIID(riid, IID_IClassFactory)) {
        *ppvObject = static_cast<IClassFactory*>(this);
        AddRef();
        return S_OK;
    }
    return E_NOINTERFACE;
}

ULONG STDMETHODCALLTYPE COpenSoundAPOClassFactory::AddRef() {
    return m_ref_count.fetch_add(1, std::memory_order_relaxed) + 1;
}

ULONG STDMETHODCALLTYPE COpenSoundAPOClassFactory::Release() {
    const ULONG count = m_ref_count.fetch_sub(1, std::memory_order_acq_rel) - 1;
    if (count == 0) {
        delete this;
    }
    return count;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPOClassFactory::CreateInstance(
    IUnknown* pUnkOuter,
    REFIID riid,
    void** ppvObject) {
    if (!ppvObject) {
        return E_POINTER;
    }
    *ppvObject = nullptr;
    if (pUnkOuter != nullptr) {
        return CLASS_E_NOAGGREGATION;
    }

    auto* instance = new (std::nothrow) COpenSoundAPO();
    if (!instance) {
        return E_OUTOFMEMORY;
    }
    const HRESULT hr = instance->QueryInterface(riid, ppvObject);
    instance->Release();
    return hr;
}

HRESULT STDMETHODCALLTYPE COpenSoundAPOClassFactory::LockServer(BOOL fLock) {
    if (fLock) {
        g_dll_ref_count.fetch_add(1, std::memory_order_relaxed);
    } else {
        g_dll_ref_count.fetch_sub(1, std::memory_order_relaxed);
    }
    return S_OK;
}

} // namespace opensound::apo

// =============================================================================
// Standard COM DLL Entry Points
// =============================================================================

extern "C" BOOL WINAPI DllMain(HINSTANCE hInstance, DWORD dwReason, LPVOID /*lpReserved*/) {
    if (dwReason == DLL_PROCESS_ATTACH) {
        opensound::apo::g_dll_module = hInstance;
        DisableThreadLibraryCalls(hInstance);
    }
    return TRUE;
}

extern "C" HRESULT __stdcall DllCanUnloadNow() {
    return (opensound::apo::g_dll_ref_count.load(std::memory_order_acquire) == 0) ? S_OK : S_FALSE;
}

extern "C" HRESULT __stdcall DllGetClassObject(REFCLSID rclsid, REFIID riid, LPVOID* ppv) {
    if (!ppv) {
        return E_POINTER;
    }
    *ppv = nullptr;
    if (!IsEqualCLSID(rclsid, CLSID_OpenSoundCaptureAPO)) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }

    auto* factory = new (std::nothrow) opensound::apo::COpenSoundAPOClassFactory();
    if (!factory) {
        return E_OUTOFMEMORY;
    }
    const HRESULT hr = factory->QueryInterface(riid, ppv);
    factory->Release();
    return hr;
}

extern "C" HRESULT __stdcall DllRegisterServer() {
    using namespace opensound::apo;

    wchar_t dll_path[MAX_PATH] = {};
    if (GetModuleFileNameW(g_dll_module, dll_path, MAX_PATH) == 0) {
        return HRESULT_FROM_WIN32(GetLastError());
    }

    wchar_t clsid_key[256] = {};
    wchar_t inproc_key[256] = {};
    wchar_t apo_key[256] = {};

    std::swprintf(clsid_key, 256, L"SOFTWARE\\Classes\\CLSID\\%ls", OPENSOUND_APO_CLSID_STR);
    std::swprintf(inproc_key, 256, L"SOFTWARE\\Classes\\CLSID\\%ls\\InprocServer32", OPENSOUND_APO_CLSID_STR);
    std::swprintf(
        apo_key,
        256,
        L"SOFTWARE\\Classes\\AudioEngine\\AudioProcessingObjects\\%ls",
        OPENSOUND_APO_CLSID_STR);

    HRESULT hr = write_reg_sz(HKEY_LOCAL_MACHINE, clsid_key, nullptr, APO_FRIENDLY_NAME);
    if (FAILED(hr)) return hr;
    hr = write_reg_sz(HKEY_LOCAL_MACHINE, inproc_key, nullptr, dll_path);
    if (FAILED(hr)) return hr;
    hr = write_reg_sz(HKEY_LOCAL_MACHINE, inproc_key, L"ThreadingModel", L"Both");
    if (FAILED(hr)) return hr;

    // Register AudioEngine APO properties so audiodg.exe accepts OpenSoundAPO.dll on Capture endpoints
    hr = write_reg_sz(HKEY_LOCAL_MACHINE, apo_key, L"FriendlyName", APO_FRIENDLY_NAME);
    if (FAILED(hr)) return hr;
    hr = write_reg_sz(HKEY_LOCAL_MACHINE, apo_key, L"Copyright", APO_COPYRIGHT);
    if (FAILED(hr)) return hr;
    hr = write_reg_dword(HKEY_LOCAL_MACHINE, apo_key, L"MajorVersion", APO_MAJOR_VERSION);
    if (FAILED(hr)) return hr;
    hr = write_reg_dword(HKEY_LOCAL_MACHINE, apo_key, L"MinorVersion", APO_MINOR_VERSION);
    if (FAILED(hr)) return hr;
    hr = write_reg_dword(HKEY_LOCAL_MACHINE, apo_key, L"Flags", APO_FLAG_DEFAULT | APO_FLAG_INPLACE);
    if (FAILED(hr)) return hr;
    hr = write_reg_dword(HKEY_LOCAL_MACHINE, apo_key, L"MinInputConnections", 1);
    if (FAILED(hr)) return hr;
    hr = write_reg_dword(HKEY_LOCAL_MACHINE, apo_key, L"MaxInputConnections", 1);
    if (FAILED(hr)) return hr;
    hr = write_reg_dword(HKEY_LOCAL_MACHINE, apo_key, L"MinOutputConnections", 1);
    if (FAILED(hr)) return hr;
    hr = write_reg_dword(HKEY_LOCAL_MACHINE, apo_key, L"MaxOutputConnections", 1);
    if (FAILED(hr)) return hr;
    hr = write_reg_dword(HKEY_LOCAL_MACHINE, apo_key, L"MaxInstances", 0xFFFFFFFFu);
    if (FAILED(hr)) return hr;
    hr = write_reg_dword(HKEY_LOCAL_MACHINE, apo_key, L"NumAPOInterfaces", 4);
    if (FAILED(hr)) return hr;
    hr = write_reg_sz(HKEY_LOCAL_MACHINE, apo_key, L"APOInterface0", L"{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}");
    if (FAILED(hr)) return hr;
    hr = write_reg_sz(HKEY_LOCAL_MACHINE, apo_key, L"APOInterface1", L"{9E1D6A6D-DDBC-4E95-A4C7-AD64BA37846C}");
    if (FAILED(hr)) return hr;
    hr = write_reg_sz(HKEY_LOCAL_MACHINE, apo_key, L"APOInterface2", L"{0E5ED805-ABA6-49C3-8F9A-2B8C889C4FA8}");
    if (FAILED(hr)) return hr;
    hr = write_reg_sz(HKEY_LOCAL_MACHINE, apo_key, L"APOInterface3", L"{BAFE99D2-7436-44CE-9E0E-4D89AFBFFF56}");
    return hr;
}

extern "C" HRESULT __stdcall DllUnregisterServer() {
    wchar_t clsid_key[256] = {};
    wchar_t apo_key[256] = {};
    std::swprintf(clsid_key, 256, L"SOFTWARE\\Classes\\CLSID\\%ls", OPENSOUND_APO_CLSID_STR);
    std::swprintf(
        apo_key,
        256,
        L"SOFTWARE\\Classes\\AudioEngine\\AudioProcessingObjects\\%ls",
        OPENSOUND_APO_CLSID_STR);

    RegDeleteTreeW(HKEY_LOCAL_MACHINE, clsid_key);
    RegDeleteTreeW(HKEY_LOCAL_MACHINE, apo_key);
    return S_OK;
}
