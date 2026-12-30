#pragma once

#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif

#include <windows.h>
#include <unknwn.h>
#include <objbase.h>
#include <mmreg.h>
#include <ks.h>
#include <ksmedia.h>
#include <cstdint>

// Custom CLSID for OpenSound Capture APO: {7C4A2E81-5F3B-4D92-A8E1-6B9C3D0F4E2A}
// Must stay synchronized with `src-tauri/src/audio/apo_installer.rs`.
constexpr wchar_t OPENSOUND_APO_CLSID_STR[] = L"{7C4A2E81-5F3B-4D92-A8E1-6B9C3D0F4E2A}";
static const GUID CLSID_OpenSoundCaptureAPO = {
    0x7c4a2e81, 0x5f3b, 0x4d92, {0xa8, 0xe1, 0x6b, 0x9c, 0x3d, 0x0f, 0x4e, 0x2a}
};

#if defined(_MSC_VER) && __has_include(<audioenginebaseapo.h>)
#include <audioapotypes.h>
#include <audioenginebaseapo.h>
#include <audioengineendpoint.h>
#else
// Binary-compatible Windows 10/11 APO COM interface definitions for MinGW-w64 builds
// (exact Microsoft Windows SDK vtable layouts and IIDs).

#if __has_include(<audioapotypes.h>)
#include <audioapotypes.h>
#else
typedef LONGLONG HNSTIME;
typedef LONGLONG MFTIME;

typedef enum APO_BUFFER_FLAGS {
    BUFFER_INVALID = 0,
    BUFFER_VALID = 1,
    BUFFER_SILENT = 2
} APO_BUFFER_FLAGS;

typedef struct APO_CONNECTION_PROPERTY {
    UINT_PTR pBuffer;
    UINT32 u32ValidFrameCount;
    APO_BUFFER_FLAGS u32BufferFlags;
    UINT32 u32Signature;
} APO_CONNECTION_PROPERTY;
#endif

#ifndef APO_CONNECTION_PROPERTY_SIGNATURE
#define APO_CONNECTION_PROPERTY_SIGNATURE 0x41504F31u
#endif

typedef enum APO_FLAG {
    APO_FLAG_NONE = 0x00000000,
    APO_FLAG_INPLACE = 0x00000001,
    APO_FLAG_SAMPLESPERFRAME_MUST_MATCH = 0x00000002,
    APO_FLAG_FRAMESPERSECOND_MUST_MATCH = 0x00000004,
    APO_FLAG_BITSPERSAMPLE_MUST_MATCH = 0x00000008,
    APO_FLAG_MIXER = 0x00000010,
    APO_FLAG_DEFAULT = (APO_FLAG_SAMPLESPERFRAME_MUST_MATCH |
                        APO_FLAG_FRAMESPERSECOND_MUST_MATCH |
                        APO_FLAG_BITSPERSAMPLE_MUST_MATCH)
} APO_FLAG;

typedef enum APO_CONNECTION_BUFFER_TYPE {
    APO_CONNECTION_BUFFER_TYPE_ALLOCATED = 0,
    APO_CONNECTION_BUFFER_TYPE_EXTERNAL = 1,
    APO_CONNECTION_BUFFER_TYPE_DEPENDANT = 2
} APO_CONNECTION_BUFFER_TYPE;

typedef struct UNCOMPRESSEDAUDIOFORMAT {
    GUID guidFormatType;
    DWORD dwSamplesPerFrame;
    DWORD dwBytesPerSampleContainer;
    DWORD dwValidBitsPerSample;
    FLOAT fFramesPerSecond;
    DWORD dwChannelMask;
} UNCOMPRESSEDAUDIOFORMAT;

typedef struct APO_REG_PROPERTIES {
    CLSID clsid;
    APO_FLAG Flags;
    WCHAR szFriendlyName[256];
    WCHAR szCopyrightInfo[256];
    UINT32 u32MajorVersion;
    UINT32 u32MinorVersion;
    UINT32 u32MinInputConnections;
    UINT32 u32MaxInputConnections;
    UINT32 u32MinOutputConnections;
    UINT32 u32MaxOutputConnections;
    UINT32 u32MaxInstances;
    UINT32 u32NumAPOInterfaces;
    IID iidAPOInterfaceList[1];
} APO_REG_PROPERTIES;

// Exact Microsoft COM IIDs for Windows Audio Engine APO interfaces
static const IID IID_IAudioMediaType = {
    0x4e997f73, 0xb71f, 0x4798, {0x87, 0x3b, 0xed, 0x7d, 0xfc, 0xf1, 0x5b, 0x4d}
};
static const IID IID_IAudioProcessingObject = {
    0xfd7f2b29, 0x24d0, 0x4b5c, {0xb1, 0x77, 0x59, 0x2c, 0x39, 0xf9, 0xca, 0x10}
};
static const IID IID_IAudioProcessingObjectRT = {
    0x9e1d6a6d, 0xddbc, 0x4e95, {0xa4, 0xc7, 0xad, 0x64, 0xba, 0x37, 0x84, 0x6c}
};
static const IID IID_IAudioProcessingObjectConfiguration = {
    0x0e5ed805, 0xaba6, 0x49c3, {0x8f, 0x9a, 0x2b, 0x8c, 0x88, 0x9c, 0x4f, 0xa8}
};
static const IID IID_IAudioSystemEffects = {
    0x5fa00f27, 0xadd6, 0x499a, {0x8a, 0x9d, 0x6b, 0x98, 0x52, 0x1f, 0xa7, 0x5b}
};
static const IID IID_IAudioSystemEffects2 = {
    0xbafe99d2, 0x7436, 0x44ce, {0x9e, 0x0e, 0x4d, 0x89, 0xaf, 0xbf, 0xff, 0x56}
};

struct IAudioMediaType : public IUnknown {
    virtual HRESULT STDMETHODCALLTYPE IsCompressedFormat(BOOL* pfCompressed) = 0;
    virtual HRESULT STDMETHODCALLTYPE IsEqual(IAudioMediaType* pIAudioType, DWORD* pdwFlags) = 0;
    virtual const WAVEFORMATEX* STDMETHODCALLTYPE GetAudioFormat(void) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetUncompressedAudioFormat(
        UNCOMPRESSEDAUDIOFORMAT* pUncompressedAudioFormat) = 0;
};

typedef struct APO_CONNECTION_DESCRIPTOR {
    APO_CONNECTION_BUFFER_TYPE Type;
    UINT_PTR pBuffer;
    UINT32 u32MaxFrameCount;
    IAudioMediaType* pFormat;
    UINT32 u32Signature;
} APO_CONNECTION_DESCRIPTOR;

struct IAudioProcessingObject : public IUnknown {
    virtual HRESULT STDMETHODCALLTYPE Reset(void) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetLatency(HNSTIME* pTime) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetRegistrationProperties(APO_REG_PROPERTIES** ppRegProps) = 0;
    virtual HRESULT STDMETHODCALLTYPE Initialize(UINT32 cbDataSize, BYTE* pbyData) = 0;
    virtual HRESULT STDMETHODCALLTYPE IsInputFormatSupported(
        IAudioMediaType* pOppositeFormat,
        IAudioMediaType* pRequestedInputFormat,
        IAudioMediaType** ppSupportedInputFormat) = 0;
    virtual HRESULT STDMETHODCALLTYPE IsOutputFormatSupported(
        IAudioMediaType* pOppositeFormat,
        IAudioMediaType* pRequestedOutputFormat,
        IAudioMediaType** ppSupportedOutputFormat) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetInputChannelCount(UINT32* pu32ChannelCount) = 0;
};

struct IAudioProcessingObjectRT : public IUnknown {
    virtual void STDMETHODCALLTYPE APOProcess(
        UINT32 u32NumInputConnections,
        APO_CONNECTION_PROPERTY** ppInputConnections,
        UINT32 u32NumOutputConnections,
        APO_CONNECTION_PROPERTY** ppOutputConnections) = 0;
    virtual UINT32 STDMETHODCALLTYPE CalcInputFrames(UINT32 u32OutputFrameCount) = 0;
    virtual UINT32 STDMETHODCALLTYPE CalcOutputFrames(UINT32 u32InputFrameCount) = 0;
};

struct IAudioProcessingObjectConfiguration : public IUnknown {
    virtual HRESULT STDMETHODCALLTYPE LockForProcess(
        UINT32 u32NumInputConnections,
        APO_CONNECTION_DESCRIPTOR** ppInputConnections,
        UINT32 u32NumOutputConnections,
        APO_CONNECTION_DESCRIPTOR** ppOutputConnections) = 0;
    virtual HRESULT STDMETHODCALLTYPE UnlockForProcess(void) = 0;
};

struct IAudioSystemEffects : public IUnknown {};

struct IAudioSystemEffects2 : public IAudioSystemEffects {
    virtual HRESULT STDMETHODCALLTYPE GetEffectsList(
        LPGUID* ppEffectsIds,
        UINT* pcEffects,
        HANDLE Event) = 0;
};

#ifndef APOERR_ALREADY_INITIALIZED
#define APOERR_ALREADY_INITIALIZED static_cast<HRESULT>(0x887D0001L)
#endif
#ifndef APOERR_NOT_INITIALIZED
#define APOERR_NOT_INITIALIZED static_cast<HRESULT>(0x887D0002L)
#endif
#ifndef APOERR_FORMAT_NOT_SUPPORTED
#define APOERR_FORMAT_NOT_SUPPORTED static_cast<HRESULT>(0x887D0003L)
#endif
#ifndef APOERR_INVALID_APO_CLSID
#define APOERR_INVALID_APO_CLSID static_cast<HRESULT>(0x887D0004L)
#endif
#ifndef APOERR_BUFFERS_OVERLAP
#define APOERR_BUFFERS_OVERLAP static_cast<HRESULT>(0x887D0005L)
#endif
#ifndef APOERR_ALREADY_UNLOCKED
#define APOERR_ALREADY_UNLOCKED static_cast<HRESULT>(0x887D0006L)
#endif
#ifndef APOERR_NUM_CONNECTIONS_INVALID
#define APOERR_NUM_CONNECTIONS_INVALID static_cast<HRESULT>(0x887D0007L)
#endif
#ifndef APOERR_INVALID_OUTPUT_MAXFRAMECOUNT
#define APOERR_INVALID_OUTPUT_MAXFRAMECOUNT static_cast<HRESULT>(0x887D0008L)
#endif
#ifndef APOERR_INVALID_CONNECTION_FORMAT
#define APOERR_INVALID_CONNECTION_FORMAT static_cast<HRESULT>(0x887D0009L)
#endif
#ifndef APOERR_APO_LOCKED
#define APOERR_APO_LOCKED static_cast<HRESULT>(0x887D000AL)
#endif
#ifndef APOERR_INVALID_COEFFCOUNT
#define APOERR_INVALID_COEFFCOUNT static_cast<HRESULT>(0x887D000BL)
#endif

#endif // _MSC_VER && __has_include(<audioenginebaseapo.h>)
