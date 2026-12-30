#pragma once

#include "apo_interfaces.hpp"
#include "shared_mem.hpp"

#include <atomic>

namespace opensound::apo {

extern std::atomic<long> g_dll_ref_count;
extern HMODULE g_dll_module;

class COpenSoundAPO final
    : public IAudioProcessingObject,
      public IAudioProcessingObjectRT,
      public IAudioProcessingObjectConfiguration,
      public IAudioSystemEffects2 {
public:
    COpenSoundAPO();
    ~COpenSoundAPO();

    COpenSoundAPO(const COpenSoundAPO&) = delete;
    COpenSoundAPO& operator=(const COpenSoundAPO&) = delete;

    // IUnknown
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppvObject) override;
    ULONG STDMETHODCALLTYPE AddRef() override;
    ULONG STDMETHODCALLTYPE Release() override;

    // IAudioProcessingObject
    HRESULT STDMETHODCALLTYPE Reset() override;
    HRESULT STDMETHODCALLTYPE GetLatency(HNSTIME* pTime) override;
    HRESULT STDMETHODCALLTYPE GetRegistrationProperties(APO_REG_PROPERTIES** ppRegProps) override;
    HRESULT STDMETHODCALLTYPE Initialize(UINT32 cbDataSize, BYTE* pbyData) override;
    HRESULT STDMETHODCALLTYPE IsInputFormatSupported(
        IAudioMediaType* pOppositeFormat,
        IAudioMediaType* pRequestedInputFormat,
        IAudioMediaType** ppSupportedInputFormat) override;
    HRESULT STDMETHODCALLTYPE IsOutputFormatSupported(
        IAudioMediaType* pOppositeFormat,
        IAudioMediaType* pRequestedOutputFormat,
        IAudioMediaType** ppSupportedOutputFormat) override;
    HRESULT STDMETHODCALLTYPE GetInputChannelCount(UINT32* pu32ChannelCount) override;

    // IAudioProcessingObjectConfiguration
    HRESULT STDMETHODCALLTYPE LockForProcess(
        UINT32 u32NumInputConnections,
        APO_CONNECTION_DESCRIPTOR** ppInputConnections,
        UINT32 u32NumOutputConnections,
        APO_CONNECTION_DESCRIPTOR** ppOutputConnections) override;
    HRESULT STDMETHODCALLTYPE UnlockForProcess() override;

    // IAudioProcessingObjectRT (real-time audio thread: strictly lock-free, zero allocations)
    void STDMETHODCALLTYPE APOProcess(
        UINT32 u32NumInputConnections,
        APO_CONNECTION_PROPERTY** ppInputConnections,
        UINT32 u32NumOutputConnections,
        APO_CONNECTION_PROPERTY** ppOutputConnections) override;
    UINT32 STDMETHODCALLTYPE CalcInputFrames(UINT32 u32OutputFrameCount) override;
    UINT32 STDMETHODCALLTYPE CalcOutputFrames(UINT32 u32InputFrameCount) override;

    // IAudioSystemEffects2
    HRESULT STDMETHODCALLTYPE GetEffectsList(
        LPGUID* ppEffectsIds,
        UINT* pcEffects,
        HANDLE Event) override;

private:
    static bool is_supported_uncompressed_format(const UNCOMPRESSEDAUDIOFORMAT& fmt);
    static float soft_limit(float x) noexcept;

    void try_map_shared_memory() noexcept;
    void unmap_shared_memory() noexcept;
    bool pop_resampled_stereo_frame(
        OpenSoundApoSharedMem* shm,
        float& out_l,
        float& out_r) noexcept;

    std::atomic<ULONG> m_ref_count{1};
    bool m_initialized{false};
    bool m_locked{false};

    UINT32 m_channels{1};
    FLOAT m_sample_rate{48000.0f};

    // Shared memory handle + mapped view (opened off-RT in LockForProcess or lazily on throttled retry)
    HANDLE m_shm_handle{nullptr};
    OpenSoundApoSharedMem* m_shm{nullptr};
    uint64_t m_last_map_attempt_ms{0};

    // Simple fractional linear resampler state (for non-48 kHz mics like 44.1 kHz)
    double m_resample_phase{0.0};
    float m_prev_l{0.0f};
    float m_prev_r{0.0f};
    float m_curr_l{0.0f};
    float m_curr_r{0.0f};
    bool m_has_resampled_seed{false};
};

class COpenSoundAPOClassFactory final : public IClassFactory {
public:
    COpenSoundAPOClassFactory();
    ~COpenSoundAPOClassFactory();

    // IUnknown
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppvObject) override;
    ULONG STDMETHODCALLTYPE AddRef() override;
    ULONG STDMETHODCALLTYPE Release() override;

    // IClassFactory
    HRESULT STDMETHODCALLTYPE CreateInstance(
        IUnknown* pUnkOuter,
        REFIID riid,
        void** ppvObject) override;
    HRESULT STDMETHODCALLTYPE LockServer(BOOL fLock) override;

private:
    std::atomic<ULONG> m_ref_count{1};
};

} // namespace opensound::apo
