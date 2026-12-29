//! Something to capture: a window with moving bars that flashes and beeps once per second.
//! `testgame <seconds> [width] [height] [milliseconds between pictures]`. It stays behind every other window.

use std::time::{Duration, Instant};

use moviola_windows::{gpu::Gpu, wide};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct3D11::*, Dxgi::{Common::*, *}},
        Media::Audio::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::WindowsAndMessaging::*,
    },
    core::{Interface, PCWSTR, w},
};

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, w, l) }
}

fn main() {
    let number = |n: usize, or: u32| std::env::args().nth(n).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (seconds, width, height) = (number(1, 10), number(2, 1280), number(3, 720));
    let pause = Duration::from_millis(number(4, 1) as u64);
    moviola_windows::desktop::use_real_pixels();
    let gpu = Gpu::new().unwrap();
    unsafe {
        let instance = GetModuleHandleW(None).unwrap().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: instance, lpszClassName: w!("MoviolaTestGame"), ..Default::default() });
        let mut frame = RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 };
        AdjustWindowRectEx(&mut frame, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0)).unwrap();
        let title = wide("Moviola test game");
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("MoviolaTestGame"), PCWSTR(title.as_ptr()), WS_OVERLAPPEDWINDOW, 40, 40, frame.right - frame.left, frame.bottom - frame.top, None, None, Some(instance), None).unwrap();
        SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW).unwrap();

        let factory: IDXGIFactory2 = gpu.device.cast::<IDXGIDevice>().unwrap().GetAdapter().unwrap().GetParent().unwrap();
        let description = DXGI_SWAP_CHAIN_DESC1 {
            Width: width, Height: height, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, ..Default::default()
        };
        let chain = factory.CreateSwapChainForHwnd(&gpu.device, window, &description, None, None).unwrap();
        let context: ID3D11DeviceContext1 = gpu.context.cast().unwrap();

        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        let client: IAudioClient = devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap().Activate(CLSCTX_ALL, None).unwrap();
        let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: 48000, nAvgBytesPerSec: 384000, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 500_000, 0, &format, None).unwrap();
        let render: IAudioRenderClient = client.GetService().unwrap();
        let room = client.GetBufferSize().unwrap();
        client.Start().unwrap();
        let mut played = 0u64;

        let start = Instant::now();
        while start.elapsed().as_secs() < seconds as u64 {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            let time = start.elapsed().as_secs_f32();
            let target: ID3D11Texture2D = chain.GetBuffer(0).unwrap();
            let mut view = None;
            gpu.device.CreateRenderTargetView(&target, None, Some(&mut view)).unwrap();
            let view = view.unwrap();
            let flash = time.fract() < 0.1;
            context.ClearRenderTargetView(&view, &if flash { [1.0, 1.0, 1.0, 1.0] } else { [0.05, 0.1, 0.25, 1.0] });
            for bar in 0..24 {
                let x = ((bar as f32 * 137.0 + time * (200.0 + bar as f32 * 40.0)) % width as f32) as i32;
                let y = bar * height as i32 / 24;
                let color = [bar as f32 / 24.0, 1.0 - bar as f32 / 24.0, 0.5, 1.0];
                context.ClearView(&view, &color, Some(&[RECT { left: x, top: y, right: x + 160, bottom: y + height as i32 / 26 }]));
            }
            chain.Present(1, DXGI_PRESENT(0)).ok().unwrap();

            // The sound that will be heard next goes right after what is already queued.
            let waiting = client.GetCurrentPadding().unwrap();
            let count = (room - waiting).min(2400u32.saturating_sub(waiting));
            if count > 0 {
                let data = std::slice::from_raw_parts_mut(render.GetBuffer(count).unwrap().cast::<[f32; 2]>(), count as usize);
                let base = start.elapsed().as_secs_f64() + waiting as f64 / 48000.0;
                for (n, frame) in data.iter_mut().enumerate() {
                    let at = base + n as f64 / 48000.0;
                    let on = at.fract() < 0.1;
                    let value = if on { ((played as f64 * 1000.0 * std::f64::consts::TAU / 48000.0).sin() * 0.03) as f32 } else { 0.0 };
                    played += 1;
                    *frame = [value; 2];
                }
                render.ReleaseBuffer(count, 0).unwrap();
            }
            std::thread::sleep(pause);
        }
    }
}
