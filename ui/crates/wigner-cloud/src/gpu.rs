//! Renderer chmury na wgpu. Niezależny od egui: dostaje device/queue/encoder
//! i render pass do wpięcia kompozytu, więc można go podpiąć pod dowolne okno
//! (egui w trybie debug, gołe winit z przezroczystością jako widget).
//!
//! Pipeline na klatkę:
//!   1. compute `sim`      — krok fizyki wszystkich cząsteczek (storage buffer)
//!   2. render do HDR      — wygaszenie poprzedniej klatki (smugi) + addytywne billboardy
//!   3. `paint` (kompozyt) — tonemapping + glow do docelowego passa, premultiplied alpha

use std::time::Instant;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::director::CloudFrame;

const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const WORKGROUP: u32 = 256;

/// Ustawienia „techniczne” — co user kręci suwakami, a nie co wynika z nastroju.
#[derive(Clone, Debug, PartialEq)]
pub struct CloudSettings {
    pub particle_count: u32,
    /// Promień billboardu w jednostkach świata (chmura ma promień ~1).
    pub point_size: f32,
    pub brightness: f32,
    /// 0 = brak smug, 0.95 = długie smugi.
    pub trail: f32,
    pub exposure: f32,
    pub camera_distance: f32,
    pub fov_deg: f32,
    /// Obrót kamery [rad/s].
    pub spin: f32,
    /// Prędkość czasu symulacji (1 = normalnie).
    pub time_scale: f32,
    /// Zatrzymaj symulację (render dalej idzie).
    pub paused: bool,
    /// Styl animacji: 0 chmura, 1 Knight Rider, 2 orb, 3 halo, 4 fala, 5 galaktyka, 6 czarna dziura (patrz [`STYLES`]).
    pub style: u32,
}

/// Nazwy stylów (indeks = `CloudSettings::style`).
pub const STYLES: [&str; 7] = ["chmura", "knight rider", "orb", "halo", "fala", "galaktyka", "czarna dziura"];
/// Promień cienia czarnej dziury w jednostkach świata — MUSI się zgadzać z BH_SHADOW w sim.wgsl.
const BH_SHADOW: f32 = 0.34;

impl Default for CloudSettings {
    fn default() -> Self {
        Self {
            particle_count: 65_536,
            point_size: 0.011,
            brightness: 0.35,
            trail: 0.6,
            exposure: 1.1,
            camera_distance: 4.6,
            fov_deg: 40.0,
            spin: 0.12,
            time_scale: 1.0,
            paused: false,
            style: 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RenderStats {
    pub particles: u32,
    pub hdr_size: [u32; 2],
    pub frames: u64,
    pub prepare_cpu_us: f32,
    pub gpu_bytes: u64,
    pub reallocations: u32,
    pub workgroups: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    tick: [f32; 4],
    weights: [f32; 4],
    dyn0: [f32; 4],
    dyn1: [f32; 4],
    color_a: [f32; 4],
    color_b: [f32; 4],
    viewport: [f32; 4],
    style: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CompositeUniform {
    params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Particle {
    pos: [f32; 4],
    vel: [f32; 4],
}

struct HdrTarget {
    size: [u32; 2],
    view: wgpu::TextureView,
    composite_bg: wgpu::BindGroup,
}

pub struct CloudRenderer {
    globals_buf: wgpu::Buffer,
    composite_buf: wgpu::Buffer,
    particles: wgpu::Buffer,
    count: u32,
    sim_bgl: wgpu::BindGroupLayout,
    draw_bgl: wgpu::BindGroupLayout,
    composite_bgl: wgpu::BindGroupLayout,
    sim_bg: wgpu::BindGroup,
    draw_bg: wgpu::BindGroup,
    sim_pipeline: wgpu::ComputePipeline,
    particle_pipeline: wgpu::RenderPipeline,
    fade_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    hdr: Option<HdrTarget>,
    output_is_srgb: bool,
    needs_clear: bool,
    sim_time: f32,
    stats: RenderStats,
}

fn shader(device: &wgpu::Device, label: &str, body: &str) -> wgpu::ShaderModule {
    let src = format!("{}\n{}", include_str!("shaders/common.wgsl"), body);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    })
}

fn uniform_entry(binding: u32, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn storage_entry(binding: u32, vis: wgpu::ShaderStages, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl CloudRenderer {
    /// `output_format` / `sample_count` — format i MSAA passa, do którego trafi kompozyt.
    pub fn new(
        device: &wgpu::Device,
        output_format: wgpu::TextureFormat,
        sample_count: u32,
        settings: &CloudSettings,
    ) -> Self {
        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cloud.globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let composite_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cloud.composite"),
            size: std::mem::size_of::<CompositeUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let cs = wgpu::ShaderStages::COMPUTE;
        let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let sim_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cloud.sim.bgl"),
            entries: &[uniform_entry(0, cs), storage_entry(1, cs, false)],
        });
        let draw_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cloud.draw.bgl"),
            entries: &[uniform_entry(0, vf), storage_entry(1, wgpu::ShaderStages::VERTEX, true)],
        });
        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cloud.composite.bgl"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let sim_mod = shader(device, "cloud.sim", include_str!("shaders/sim.wgsl"));
        let draw_mod = shader(device, "cloud.draw", include_str!("shaders/draw.wgsl"));
        let comp_mod = shader(device, "cloud.composite", include_str!("shaders/composite.wgsl"));

        let layout = |label: &str, bgl: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(bgl)],
                immediate_size: 0,
            })
        };
        let sim_layout = layout("cloud.sim.layout", &sim_bgl);
        let draw_layout = layout("cloud.draw.layout", &draw_bgl);
        let comp_layout = layout("cloud.composite.layout", &composite_bgl);

        let sim_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("cloud.sim"),
            layout: Some(&sim_layout),
            module: &sim_mod,
            entry_point: Some("sim"),
            compilation_options: Default::default(),
            cache: None,
        });

        let render_pipeline = |label: &str,
                               layout: &wgpu::PipelineLayout,
                               module: &wgpu::ShaderModule,
                               vs: &str,
                               fs: &str,
                               format: wgpu::TextureFormat,
                               blend: wgpu::BlendState,
                               samples: u32| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let additive = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let fade = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let particle_pipeline = render_pipeline(
            "cloud.particles",
            &draw_layout,
            &draw_mod,
            "vs_particle",
            "fs_particle",
            HDR_FORMAT,
            wgpu::BlendState { color: additive, alpha: additive },
            1,
        );
        let fade_pipeline = render_pipeline(
            "cloud.fade",
            &draw_layout,
            &draw_mod,
            "vs_fade",
            "fs_fade",
            HDR_FORMAT,
            wgpu::BlendState { color: fade, alpha: fade },
            1,
        );
        let composite_pipeline = render_pipeline(
            "cloud.composite",
            &comp_layout,
            &comp_mod,
            "vs_composite",
            "fs_composite",
            output_format,
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            sample_count.max(1),
        );

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cloud.sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let (particles, sim_bg, draw_bg) =
            Self::make_particles(device, &globals_buf, &sim_bgl, &draw_bgl, settings.particle_count);

        let mut stats = RenderStats::default();
        stats.particles = settings.particle_count;
        Self {
            globals_buf,
            composite_buf,
            particles,
            count: settings.particle_count,
            sim_bgl,
            draw_bgl,
            composite_bgl,
            sim_bg,
            draw_bg,
            sim_pipeline,
            particle_pipeline,
            fade_pipeline,
            composite_pipeline,
            sampler,
            hdr: None,
            output_is_srgb: output_format.is_srgb(),
            needs_clear: true,
            sim_time: 0.0,
            stats,
        }
    }

    fn make_particles(
        device: &wgpu::Device,
        globals: &wgpu::Buffer,
        sim_bgl: &wgpu::BindGroupLayout,
        draw_bgl: &wgpu::BindGroupLayout,
        count: u32,
    ) -> (wgpu::Buffer, wgpu::BindGroup, wgpu::BindGroup) {
        // deterministyczny xorshift — nie potrzebujemy crate'a `rand` do rozsypania kropek
        let mut s: u32 = 0x9E37_79B9;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s as f32) / (u32::MAX as f32)
        };
        let data: Vec<Particle> = (0..count.max(1))
            .map(|_| {
                let (x, y, z) = loop {
                    let v = (rnd() * 2.0 - 1.0, rnd() * 2.0 - 1.0, rnd() * 2.0 - 1.0);
                    if v.0 * v.0 + v.1 * v.1 + v.2 * v.2 <= 1.0 {
                        break v;
                    }
                };
                Particle {
                    pos: [x * 1.6, y * 1.6, z * 1.6, rnd()],
                    vel: [0.0; 4],
                }
            })
            .collect();
        let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cloud.particles"),
            contents: bytemuck::cast_slice(&data),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let bg = |label: &str, bgl: &wgpu::BindGroupLayout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: buf.as_entire_binding() },
                ],
            })
        };
        let sim_bg = bg("cloud.sim.bg", sim_bgl);
        let draw_bg = bg("cloud.draw.bg", draw_bgl);
        (buf, sim_bg, draw_bg)
    }

    fn ensure_hdr(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if self.hdr.as_ref().is_some_and(|h| h.size == size) {
            return;
        }
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cloud.hdr"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let composite_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cloud.composite.bg"),
            layout: &self.composite_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.composite_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.hdr = Some(HdrTarget { size, view, composite_bg });
        self.needs_clear = true;
        self.stats.reallocations += 1;
    }

    /// Przed głównym passem: symulacja + render do tekstury HDR o rozmiarze `size_px`.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        size_px: [u32; 2],
        frame: &CloudFrame,
        s: &CloudSettings,
    ) {
        let t0 = Instant::now();
        let max_dim = device.limits().max_texture_dimension_2d;
        let size = [size_px[0].clamp(1, max_dim), size_px[1].clamp(1, max_dim)];

        let wanted = s.particle_count.clamp(1, 4 * 1024 * 1024);
        if wanted != self.count {
            let (p, a, b) = Self::make_particles(device, &self.globals_buf, &self.sim_bgl, &self.draw_bgl, wanted);
            self.particles = p;
            self.sim_bg = a;
            self.draw_bg = b;
            self.count = wanted;
            self.needs_clear = true;
            self.stats.reallocations += 1;
        }
        self.ensure_hdr(device, size);

        let dt = if s.paused { 0.0 } else { frame.dt * s.time_scale };
        self.sim_time += dt;

        // --- kamera krąży powoli wokół chmury
        let aspect = size[0] as f32 / size[1] as f32;
        // płaskie style (skaner, halo, fala) patrzą prosto w kamerę; galaktyka z góry pod kątem
        let (ang, el): (f32, f32) = match s.style {
            1 | 3 | 4 => (0.0, 0.0),
            5 => (frame.time * s.spin * 0.5, 0.62),
            // czarna dziura: prawie z boku, jak na zdjęciach z symulacji — dysk jako cienka elipsa
            6 => (0.0, 0.06),
            _ => (frame.time * s.spin, 0.28),
        };
        let eye = Vec3::new(ang.sin() * el.cos(), el.sin(), ang.cos() * el.cos()) * s.camera_distance;
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        // przy wąskim panelu pilnujemy, żeby chmura mieściła się w poziomie
        let fov_y = if aspect < 1.0 {
            2.0 * ((s.fov_deg.to_radians() * 0.5).tan() / aspect).atan()
        } else {
            s.fov_deg.to_radians()
        };
        let proj = Mat4::perspective_rh(fov_y, aspect, 0.05, 50.0);
        let fwd = (-eye).normalize();
        let right = fwd.cross(Vec3::Y).normalize();
        let up = right.cross(fwd);

        let l = &frame.look;
        // addytywnie: więcej cząsteczek = jaśniej. Normalizujemy do 64k, żeby suwak
        // liczby cząsteczek zmieniał gęstość, a nie prześwietlenie. Smugi też sumują
        // klatki (szereg geometryczny 1/(1-trail)), więc je też kompensujemy.
        let trail = s.trail.clamp(0.0, 0.99);
        let norm = (65_536.0 / self.count as f32) * (1.0 - trail) * 0.4;
        let globals = Globals {
            view_proj: (proj * view).to_cols_array_2d(),
            cam_right: right.extend(0.0).to_array(),
            cam_up: up.extend(0.0).to_array(),
            tick: [self.sim_time, dt, self.count as f32, s.point_size],
            weights: l.weights,
            dyn0: [l.energy, l.turbulence, l.swirl, frame.audio],
            dyn1: [frame.pulse, l.brightness * s.brightness * norm, if self.needs_clear { 0.0 } else { trail }, l.spread],
            color_a: if s.style == 1 { [0.95, 0.0, 0.0, 1.0] } else { [l.color_a[0], l.color_a[1], l.color_a[2], 1.0] },
            color_b: if s.style == 1 { [1.0, 0.1, 0.03, 1.0] } else { [l.color_b[0], l.color_b[1], l.color_b[2], 1.0] },
            viewport: [size[0] as f32, size[1] as f32, 1.0 / size[0] as f32, 1.0 / size[1] as f32],
            style: [s.style as f32, frame.talk, l.weights[2], 0.0],
        };
        queue.write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&globals));
        queue.write_buffer(
            &self.composite_buf,
            0,
            bytemuck::bytes_of(&CompositeUniform {
                params: [
                    s.exposure,
                    if self.output_is_srgb { 1.0 } else { 0.0 },
                    1.0,
                    // promień cienia na ekranie (ułamek wysokości): r / (odległość · tg(fov/2)) / 2
                    if s.style == 6 { BH_SHADOW / (s.camera_distance * (fov_y * 0.5).tan()) * 0.5 } else { 0.0 },
                ],
            }),
        );

        let groups = self.count.div_ceil(WORKGROUP);
        if dt > 0.0 {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("cloud.sim"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.sim_pipeline);
            cpass.set_bind_group(0, &self.sim_bg, &[]);
            cpass.dispatch_workgroups(groups, 1, 1);
        }

        let hdr = self.hdr.as_ref().expect("hdr target");
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cloud.hdr"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &hdr.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if self.needs_clear {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rpass.set_bind_group(0, &self.draw_bg, &[]);
            rpass.set_pipeline(&self.fade_pipeline);
            rpass.draw(0..3, 0..1);
            rpass.set_pipeline(&self.particle_pipeline);
            rpass.draw(0..6, 0..self.count);
        }
        self.needs_clear = false;

        let hdr_bytes = size[0] as u64 * size[1] as u64 * 8;
        self.stats.particles = self.count;
        self.stats.hdr_size = size;
        self.stats.frames += 1;
        self.stats.workgroups = groups;
        self.stats.gpu_bytes = self.count as u64 * std::mem::size_of::<Particle>() as u64 + hdr_bytes;
        self.stats.prepare_cpu_us = t0.elapsed().as_secs_f32() * 1e6;
    }

    /// W docelowym passie (viewport ustawiony na prostokąt chmury): tonemap + glow.
    pub fn paint(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(hdr) = &self.hdr {
            pass.set_pipeline(&self.composite_pipeline);
            pass.set_bind_group(0, &hdr.composite_bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    pub fn stats(&self) -> &RenderStats {
        &self.stats
    }
}
