//! The pull-style host API: a program on its own thread renders a page and
//! waits for events.
//!
//! ```sh
//! cargo run -p noonoo-winit --example host
//! # the same page rendered off screen by a software adapter, no window:
//! LIBGL_ALWAYS_SOFTWARE=1 cargo run -p noonoo-winit --example host -- --png page.png
//! ```

use std::time::{Duration, Instant};

use noonoo_geometry::Size;
use noonoo_winit::host::{HostEvent, HostHandle, HostWindow, channel};
use vello::peniko::Color;
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions};

const SIZE: (u32, u32) = (420, 290);

fn page(count: u32, name: &str, held: &[String], seconds: u64) -> String {
    let name = name
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;");
    let held = held.join(" + ").replace('<', "&lt;");
    format!(
        r#"<body style="margin: 0; background: #f4f5f9; color: #1c2333; font-size: 16px">
<div style="background: #22335f; color: #fff; padding: 12px 16px">noonoo host API</div>
<div style="padding: 16px">
  <p style="margin: 0 0 12px 0">Count: {count}</p>
  <button id="inc" style="padding: 6px 14px">Add one</button>
  <p style="margin: 12px 0 4px 0">Name</p>
  <input id="name" value="{name}" style="padding: 4px 6px; width: 200px">
  <p style="margin: 12px 0 0 0">Keys held: {held}</p>
  <p style="margin: 4px 0 0 0">Open for {seconds} s</p>
</div></body>"#
    )
}

fn program(ui: &HostHandle) {
    let started = Instant::now();
    let (mut count, mut name, mut held) = (0, String::new(), Vec::new());
    loop {
        ui.render(&page(count, &name, &held, started.elapsed().as_secs()));
        // A timeout, so the clock ticks with no input.
        match ui.next_event_timeout(Duration::from_secs(1)) {
            Some(HostEvent::Click { id }) if id == "inc" => count += 1,
            Some(HostEvent::Input { value, .. }) => name = value,
            Some(HostEvent::KeyDown { key, .. }) if key == "Escape" => ui.close(),
            Some(HostEvent::KeyDown { key, .. }) => held.push(key),
            Some(HostEvent::KeyUp { key, .. }) => held.retain(|k| *k != key),
            Some(HostEvent::Close) => break,
            _ => {}
        }
    }
}

/// Render `window`'s page with Vello on a CPU adapter and write it as a PNG.
/// It refuses any other kind of adapter.
fn write_png(window: &HostWindow, path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (width, height) = SIZE;
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::GL),
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let info = adapter.get_info();
    if info.device_type != wgpu::DeviceType::Cpu {
        return Err(format!("{} is not a software adapter", info.name).into());
    }
    println!("adapter: {} ({:?})", info.name, info.backend);
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))?;
    let mut renderer = Renderer::new(
        &device,
        RendererOptions {
            antialiasing_support: AaSupport::area_only(),
            ..Default::default()
        },
    )?;
    let extent = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    renderer.render_to_texture(
        &device,
        &queue,
        &window.scene(1.0, SIZE),
        &target.create_view(&Default::default()),
        &RenderParams {
            base_color: Color::from_rgba8(255, 255, 255, 255),
            width,
            height,
            antialiasing_method: AaConfig::Area,
        },
    )?;
    // Buffer rows are padded to wgpu's copy alignment.
    let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        extent,
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely())?;
    let pixels: Vec<u8> = slice
        .get_mapped_range()
        .chunks(row as usize)
        .flat_map(|line| &line[..width as usize * 4])
        .copied()
        .collect();
    let mut encoder = png::Encoder::new(std::fs::File::create(path)?, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&pixels)?;
    println!("wrote {path}");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let size = Size::new(SIZE.0 as f32, SIZE.1 as f32);
    let (ui, mut window) = channel("noonoo host", size);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, path] = args.as_slice()
        && flag == "--png"
    {
        ui.render(&page(3, "Ada", &["ArrowUp".into(), "a".into()], 12));
        window.pump();
        return write_png(&window, path);
    }
    let program = std::thread::spawn(move || program(&ui));
    window.run()?;
    program.join().map_err(|_| "the program panicked")?;
    Ok(())
}
