pub fn request_device(required_limits: wgpu::Limits) -> Option<(wgpu::Device, wgpu::Queue)> {
    static DEFAULT: std::sync::OnceLock<Option<Gpu>> = std::sync::OnceLock::new();
    if required_limits == wgpu::Limits::default() {
        let (_, device, queue) = DEFAULT
            .get_or_init(|| open_device(required_limits))
            .as_ref()?;
        Some((device.clone(), queue.clone()))
    } else {
        open_device(required_limits).map(|(_, device, queue)| (device, queue))
    }
}

type Gpu = (wgpu::Adapter, wgpu::Device, wgpu::Queue);

fn open_device(required_limits: wgpu::Limits) -> Option<Gpu> {
    pollster::block_on(async {
        let instance = wgpu::Instance::default();
        let options = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        };
        let adapter = match instance.request_adapter(&options).await {
            Ok(adapter) => adapter,
            Err(hardware) => match instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    force_fallback_adapter: true,
                    ..options
                })
                .await
            {
                Ok(adapter) => adapter,
                Err(software) => {
                    let error =
                        format!("No hardware or software GPU adapter ({hardware}; {software})");
                    assert!(
                        !matches!(
                            std::env::var("SPINE2D_WGPU_REQUIRE_ADAPTER").as_deref(),
                            Ok("1")
                        ),
                        "SPINE2D_WGPU_REQUIRE_ADAPTER=1: {error}"
                    );
                    eprintln!("Skipping GPU test: {error}");
                    return None;
                }
            },
        };
        let info = adapter.get_info();
        eprintln!("GPU test on {:?}: {}", info.backend, info.name);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits,
                ..Default::default()
            })
            .await
            .expect("open the available GPU adapter");
        Some((adapter, device, queue))
    })
}
